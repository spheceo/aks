/// What the user asked `aks` to do.
pub enum Command {
    Help,
    Version,
}

/// Turn the raw command-line arguments into a `Command`.
///
/// This only *decides* what to do; it never prints anything.
pub fn parse(args: &[String]) -> Result<Command, String> {
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help") => Ok(Command::Help),
        Some("-v" | "--version") => Ok(Command::Version),
        Some(other) => Err(format!("unrecognized argument '{other}'")),
    }
}
