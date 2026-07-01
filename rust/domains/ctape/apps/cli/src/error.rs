use std::fmt::{Display, Formatter};
use std::io;

pub(super) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub(super) enum Error {
    AppServer(String),
    Clap(clap::Error),
    InvalidSource(String),
    Io(io::Error),
    Json(serde_json::Error),
    Protocol(String),
    UnsupportedSource(String),
    WebSocket(tungstenite::Error),
}

impl Error {
    pub(super) fn exit_code(&self) -> u8 {
        match self {
            Self::Clap(error) => match error.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => 0,
                _ => 2,
            },
            Self::InvalidSource(_) | Self::UnsupportedSource(_) => 2,
            Self::AppServer(_)
            | Self::Io(_)
            | Self::Json(_)
            | Self::Protocol(_)
            | Self::WebSocket(_) => 1,
        }
    }
}

impl Display for Error {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AppServer(message) => write!(formatter, "app-server error: {message}"),
            Self::Clap(error) => Display::fmt(error, formatter),
            Self::InvalidSource(source) => write!(formatter, "invalid source: {source}"),
            Self::Io(error) => write!(formatter, "io error: {error}"),
            Self::Json(error) => write!(formatter, "json error: {error}"),
            Self::Protocol(message) => write!(formatter, "protocol error: {message}"),
            Self::UnsupportedSource(source) => write!(formatter, "unsupported source: {source}"),
            Self::WebSocket(error) => write!(formatter, "websocket error: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<clap::Error> for Error {
    fn from(error: clap::Error) -> Self {
        Self::Clap(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<tungstenite::Error> for Error {
    fn from(error: tungstenite::Error) -> Self {
        Self::WebSocket(error)
    }
}
