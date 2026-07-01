mod crossterm;

use crate::args::Source;
use crate::error::Result;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    Stream,
    Interactive,
}

pub(super) fn mode() -> Mode {
    crossterm::mode()
}

pub(super) fn run(source: Source) -> Result<()> {
    crossterm::run(source)
}
