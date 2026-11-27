use std::path::PathBuf;

/// What the user asked `aks` to do.
pub enum Command {
    Help,
    Version,
    Detect { video: PathBuf },
    Remove(Remove),
}

pub struct Remove {
    pub video: PathBuf,
    /// Remove only detections matching these selectors (ids, hashes or kinds).
    pub only: Vec<String>,
    /// Remove everything except detections matching these.
    pub keep: Vec<String>,
    pub output: Option<PathBuf>,
    /// Overwrite the output if it exists.
    pub yes: bool,
    /// Internal: run as the supervised worker (`remove` starts itself with this).
    pub worker: bool,
}

/// Turn the raw command-line arguments into a `Command`.
///
/// This only *decides* what to do; it never prints anything.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut args = args.iter().map(String::as_str);
    match args.next() {
        None | Some("-h" | "--help") => Ok(Command::Help),
        Some("-v" | "--version") => Ok(Command::Version),
        Some("detect") => {
            let mut video_arg = None;
            for arg in args {
                match arg {
                    flag if flag.starts_with('-') => return Err(format!("unrecognized flag '{flag}'")),
                    path if video_arg.is_none() => video_arg = Some(path),
                    extra => return Err(format!("unexpected argument '{extra}'")),
                }
            }
            Ok(Command::Detect { video: video(video_arg)? })
        }
        Some("remove") => {
            let mut r = Remove { video: PathBuf::new(), only: vec![], keep: vec![], output: None, yes: false, worker: false };
            let mut video_arg = None;
            while let Some(arg) = args.next() {
                let mut value = || args.next().ok_or(format!("'{arg}' needs a value"));
                match arg {
                    "--only" => r.only.extend(list(value()?)),
                    "--keep" => r.keep.extend(list(value()?)),
                    "-o" | "--output" => r.output = Some(value()?.into()),
                    "-y" | "--yes" => r.yes = true,
                    "--worker" => r.worker = true,
                    flag if flag.starts_with('-') => return Err(format!("unrecognized flag '{flag}'")),
                    path if video_arg.is_none() => video_arg = Some(path),
                    extra => return Err(format!("unexpected argument '{extra}'")),
                }
            }
            r.video = video(video_arg)?;
            Ok(Command::Remove(r))
        }
        Some(other) => Err(format!("unrecognized argument '{other}'")),
    }
}

fn video(arg: Option<&str>) -> Result<PathBuf, String> {
    arg.map(PathBuf::from).ok_or("missing <video>".into())
}

/// `logo1,subs` → ["logo1", "subs"]
fn list(value: &str) -> impl Iterator<Item = String> + '_ {
    value.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}
