use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use tungstenite::client::{client_with_config, connect_with_config};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::args::Source;
use crate::error::{Error, Result};

pub(super) struct Transport {
    inner: Inner,
}

enum Inner {
    Lines {
        child: Option<Child>,
        writer: ChildStdin,
        reader: BufReader<ChildStdout>,
    },
    TcpWebSocket(Box<WebSocket<MaybeTlsStream<TcpStream>>>),
    UnixWebSocket(Box<WebSocket<UnixStream>>),
    ProxyWebSocket {
        child: Child,
        socket: Box<WebSocket<ChildIo>>,
    },
}

struct ChildIo {
    stdin: ChildStdin,
    stdout: ChildStdout,
}

const HANDSHAKE_URL: &str = "ws://localhost/rpc";
const APP_SERVER_FD_LIMIT: &str = "4096";
const MAX_WEBSOCKET_MESSAGE_SIZE: usize = 128 << 20;

impl Read for ChildIo {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stdout.read(buffer)
    }
}

impl Write for ChildIo {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stdin.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stdin.flush()
    }
}

impl Transport {
    pub(super) fn connect(source: &Source) -> Result<Self> {
        if matches!(source, Source::Proxy) {
            return Self::connect_proxy();
        }
        if let Source::WebSocket(address) = source {
            return Self::connect_tcp_websocket(address);
        }
        if let Source::Unix(path) = source {
            return Self::connect_unix_source(path);
        }

        let mut command = match source {
            Source::Auto | Source::Stdio => {
                codex_app_server_command(&["app-server", "--listen", "stdio://"])
            }
            Source::Proxy => unreachable!("proxy sources are handled first"),
            Source::Unix(_) => unreachable!("unix sources are handled before command setup"),
            Source::WebSocket(_) => {
                unreachable!("websocket sources are handled before command setup")
            }
        };

        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Protocol("codex child stdin was not piped".to_owned()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Protocol("codex child stdout was not piped".to_owned()))?;

        Ok(Self {
            inner: Inner::Lines {
                child: Some(child),
                writer: stdin,
                reader: BufReader::new(stdout),
            },
        })
    }

    fn connect_tcp_websocket(address: &str) -> Result<Self> {
        let (socket, _response) =
            connect_with_config(format!("ws://{address}"), Some(websocket_config()), 3)?;
        Ok(Self {
            inner: Inner::TcpWebSocket(Box::new(socket)),
        })
    }

    fn connect_unix_source(path: &str) -> Result<Self> {
        if path.is_empty() {
            let path = default_control_socket_path()
                .ok_or_else(|| Error::UnsupportedSource("unix://".to_owned()))?;
            return Self::connect_unix_websocket(&path);
        }

        Self::connect_unix_websocket(Path::new(path))
    }

    fn connect_unix_websocket(path: &Path) -> Result<Self> {
        let stream = UnixStream::connect(path)?;
        let (socket, _response) =
            client_with_config(HANDSHAKE_URL, stream, Some(websocket_config()))
                .map_err(|error| Error::Protocol(error.to_string()))?;
        Ok(Self {
            inner: Inner::UnixWebSocket(Box::new(socket)),
        })
    }

    fn connect_proxy() -> Result<Self> {
        let mut child = codex_app_server_command(&["app-server", "proxy"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Protocol("codex proxy stdin was not piped".to_owned()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Protocol("codex proxy stdout was not piped".to_owned()))?;
        let stream = ChildIo { stdin, stdout };

        match client_with_config(HANDSHAKE_URL, stream, Some(websocket_config())) {
            Ok((socket, _response)) => Ok(Self {
                inner: Inner::ProxyWebSocket {
                    child,
                    socket: Box::new(socket),
                },
            }),
            Err(error) => {
                stop_child(&mut child);
                Err(Error::Protocol(error.to_string()))
            }
        }
    }

    pub(super) fn write_line(&mut self, line: &str) -> Result<()> {
        match &mut self.inner {
            Inner::Lines { writer, .. } => {
                writer.write_all(line.as_bytes())?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
            Inner::TcpWebSocket(socket) => {
                socket.send(Message::Text(line.to_owned().into()))?;
            }
            Inner::UnixWebSocket(socket) => {
                socket.send(Message::Text(line.to_owned().into()))?;
            }
            Inner::ProxyWebSocket { socket, .. } => {
                socket.send(Message::Text(line.to_owned().into()))?;
            }
        }
        Ok(())
    }

    pub(super) fn read_line(&mut self) -> Result<Option<String>> {
        match &mut self.inner {
            Inner::Lines { reader, .. } => {
                let mut line = String::new();
                let bytes = reader.read_line(&mut line)?;
                if bytes == 0 {
                    return Ok(None);
                }
                Ok(Some(line))
            }
            Inner::TcpWebSocket(socket) => read_websocket_line(socket),
            Inner::UnixWebSocket(socket) => read_websocket_line(socket),
            Inner::ProxyWebSocket { socket, .. } => read_websocket_line(socket),
        }
    }
}

fn codex_app_server_command(args: &[&str]) -> Command {
    let mut command = Command::new("sh");
    let script = format!(
        "ulimit -n {APP_SERVER_FD_LIMIT} 2>/dev/null || true; exec codex {}",
        args.join(" ")
    );
    command.args(["-c", &script]);
    command
}

fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_frame_size(Some(MAX_WEBSOCKET_MESSAGE_SIZE))
        .max_message_size(Some(MAX_WEBSOCKET_MESSAGE_SIZE))
}

fn read_websocket_line<Stream>(socket: &mut WebSocket<Stream>) -> Result<Option<String>>
where
    Stream: Read + Write,
{
    loop {
        match socket.read()? {
            Message::Text(text) => return Ok(Some(text.to_string())),
            Message::Binary(bytes) => {
                return String::from_utf8(bytes.to_vec())
                    .map(Some)
                    .map_err(|error| Error::Protocol(error.to_string()));
            }
            Message::Close(_) => return Ok(None),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
}

fn default_control_socket_path() -> Option<PathBuf> {
    let codex_home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".codex")))?;
    let path = codex_home.join("app-server-control/app-server-control.sock");
    path.exists().then_some(path)
}

impl Drop for Transport {
    fn drop(&mut self) {
        match &mut self.inner {
            Inner::Lines {
                child: Some(child), ..
            }
            | Inner::ProxyWebSocket { child, .. } => stop_child(child),
            Inner::Lines { child: None, .. } | Inner::TcpWebSocket(_) | Inner::UnixWebSocket(_) => {
            }
        }
    }
}

fn stop_child(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ignored = child.kill();
        let _ignored = child.wait();
    }
}
