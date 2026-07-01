use crate::args::Source;
use crate::error::{Error, Result};
use crate::terminal::{self, Mode};

pub(super) fn run(source: &Source, mode: Mode) -> Result<()> {
    match mode {
        Mode::Interactive => terminal::run(source.clone()),
        Mode::Stream => Err(Error::Protocol(
            "ctape requires an interactive terminal".to_owned(),
        )),
    }
}
