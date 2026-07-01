use std::str::FromStr;

use clap::Parser;

use crate::error::{Error, Result};

#[cfg(test)]
use std::ffi::OsString;

#[derive(Debug, Parser)]
#[command(name = "ctape", version, about = "Stream Codex app-server file diffs")]
pub(super) struct Args {
    #[arg(long)]
    source: Option<Source>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Auto,
    Proxy,
    Stdio,
    Unix(String),
    WebSocket(String),
}

impl Args {
    pub(super) fn parse_process() -> Result<Self> {
        Self::try_parse_from(std::env::args_os()).map_err(Error::from)
    }

    #[cfg(test)]
    pub(super) fn parse_items<I, T>(items: I) -> Result<Self>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        Self::try_parse_from(items).map_err(Error::from)
    }

    pub(super) fn source(&self) -> Source {
        self.source.clone().unwrap_or(Source::Auto)
    }
}

impl FromStr for Source {
    type Err = Error;

    fn from_str(raw: &str) -> Result<Self> {
        if raw == "auto" {
            return Ok(Self::Auto);
        }
        if raw == "proxy" {
            return Ok(Self::Proxy);
        }
        if raw == "stdio" {
            return Ok(Self::Stdio);
        }
        if raw == "unix://" {
            return Ok(Self::Unix(String::new()));
        }
        if let Some(path) = raw.strip_prefix("unix://") {
            return Ok(Self::Unix(path.to_owned()));
        }
        if let Some(address) = raw.strip_prefix("ws://") {
            return Ok(Self::WebSocket(address.to_owned()));
        }
        Err(Error::InvalidSource(raw.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, Source};

    #[test]
    fn parses_stdio_source() {
        let args = Args::parse_items(["ctape", "--source", "stdio"]).expect("stdio parses");

        assert_eq!(args.source(), Source::Stdio);
    }

    #[test]
    fn defaults_to_auto_source() {
        let args = Args::parse_items(["ctape"]).expect("no-arg command parses");

        assert_eq!(args.source(), Source::Auto);
    }
}
