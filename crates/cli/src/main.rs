mod cli;
mod commands;
mod style;

use std::env;
use std::process::ExitCode;

use cli::Command;

fn main() -> ExitCode {
    // Skip the first argument: it's the program's own path.
    let args: Vec<String> = env::args().skip(1).collect();

    match cli::parse(&args) {
        Ok(Command::Help) => commands::help(),
        Ok(Command::Version) => commands::version(),
        Err(message) => {
            eprintln!("error: {message}");
            eprintln!("Run '{} --help' for usage.", commands::NAME);
            return ExitCode::FAILURE;
        }
    }

    ExitCode::SUCCESS
}
