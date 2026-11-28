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

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|&v| v.into()).collect()
    }

    #[test]
    fn parses_help_version_and_detect() {
        assert!(matches!(parse(&[]), Ok(Command::Help)));
        assert!(matches!(parse(&s(&["--help"])), Ok(Command::Help)));
        assert!(matches!(parse(&s(&["-v"])), Ok(Command::Version)));
        match parse(&s(&["detect", "clip.mp4"])).unwrap() {
            Command::Detect { video } => assert_eq!(video, PathBuf::from("clip.mp4")),
            _ => panic!("expected Detect"),
        }
        assert!(parse(&s(&["detect"])).is_err());
        assert!(parse(&s(&["detect", "a.mp4", "b.mp4"])).is_err());
    }

    #[test]
    fn parses_remove_flags_and_rejects_bad_args() {
        match parse(&s(&["remove", "clip.mp4", "--only", "logo1, subs", "--keep", "a3f9", "-o", "out.mp4", "-y"])).unwrap() {
            Command::Remove(r) => {
                assert_eq!(r.video, PathBuf::from("clip.mp4"));
                assert_eq!(r.only, vec!["logo1", "subs"]);
                assert_eq!(r.keep, vec!["a3f9"]);
                assert_eq!(r.output, Some(PathBuf::from("out.mp4")));
                assert!(r.yes);
                assert!(!r.worker);
            }
            _ => panic!("expected Remove"),
        }
        assert!(parse(&s(&["remove", "--only"])).is_err());
        assert!(parse(&s(&["remove", "--bogus", "clip.mp4"])).is_err());
    }
}
