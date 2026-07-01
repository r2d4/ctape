use std::io::{self, Write};
use std::process::ExitCode;

use crate::app;
use crate::args::Args;
use crate::error::{Error, Result};
use crate::terminal;

#[must_use]
pub fn run() -> ExitCode {
    let mut stderr = io::stderr().lock();

    match run_process(&mut stderr) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let code = error.exit_code();
            write_error(&mut stderr, &error);
            ExitCode::from(code)
        }
    }
}

fn run_process(_stderr: &mut dyn Write) -> Result<()> {
    let args = Args::parse_process()?;
    let mode = terminal::mode();
    app::run(&args.source(), mode)
}

fn write_error(stderr: &mut dyn Write, error: &Error) {
    if let Error::Clap(clap_error) = error {
        let _ignored = write!(stderr, "{clap_error}");
        return;
    }

    let _ignored = writeln!(stderr, "{error}");
}
