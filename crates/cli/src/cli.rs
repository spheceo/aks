use std::path::PathBuf;

use aks::{Method, RemoveOptions, parse_override, parse_range_override};

/// What the user asked `aks` to do.
pub enum Command {
    Help,
    Version,
    Detect { video: PathBuf, json: bool },
    Remove(Box<Remove>),
}

pub struct Remove {
    pub video: PathBuf,
    pub output: Option<PathBuf>,
    /// Shared SDK options — 1-to-1 parity between CLI flags and `aks::RemoveOptions`.
    pub options: RemoveOptions,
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
            let mut json = false;
            for arg in args {
                match arg {
                    "--json" => json = true,
                    flag if flag.starts_with('-') => return Err(format!("unrecognized flag '{flag}'")),
                    path if video_arg.is_none() => video_arg = Some(path),
                    extra => return Err(format!("unexpected argument '{extra}'")),
                }
            }
            Ok(Command::Detect { video: video(video_arg)?, json })
        }
        Some("remove") => {
            let mut r = Remove {
                video: PathBuf::new(),
                output: None,
                options: RemoveOptions::default(),
                worker: false,
            };
            let mut video_arg = None;
            while let Some(arg) = args.next() {
                let mut value = || args.next().ok_or(format!("'{arg}' needs a value"));
                match arg {
                    "--only" => r.options.only.extend(list(value()?)),
                    "--keep" => r.options.keep.extend(list(value()?)),
                    "--method" => r.options.method = value()?.parse::<Method>()?,
                    "--use" => {
                        for item in list(value()?) {
                            r.options.method_overrides.push(parse_override(&item)?);
                        }
                    }
                    "--range" => {
                        for item in list(value()?) {
                            r.options.range_overrides.push(parse_range_override(&item)?);
                        }
                    }
                    "--model" => r.options.model = Some(PathBuf::from(value()?)),
                    "--smooth-expand" => r.options.smooth.expand = parse_usize(arg, value()?)?,
                    "--smooth-feather" => r.options.smooth.feather = parse_usize(arg, value()?)?,
                    "--smooth-border-blur" => r.options.smooth.border_blur = parse_usize(arg, value()?)?,
                    "--smooth-temporal" => r.options.smooth.temporal_radius = parse_usize(arg, value()?)?,
                    "--texture-radius" => r.options.smooth.texture_radius = parse_usize(arg, value()?)?,
                    "--texture-strength" => {
                        let v = parse_usize(arg, value()?)?;
                        if v > 100 {
                            return Err(format!("'{arg}' must be between 0 and 100"));
                        }
                        r.options.smooth.texture_strength = v as u8;
                    }
                    "--threads" => r.options.threads = parse_usize(arg, value()?)?,
                    "-o" | "--output" => r.output = Some(value()?.into()),
                    "-y" | "--yes" => r.options.overwrite = true,
                    "--worker" => r.worker = true,
                    flag if flag.starts_with('-') => return Err(format!("unrecognized flag '{flag}'")),
                    path if video_arg.is_none() => video_arg = Some(path),
                    extra => return Err(format!("unexpected argument '{extra}'")),
                }
            }
            r.video = video(video_arg)?;
            Ok(Command::Remove(Box::new(r)))
        }
        Some(other) => Err(format!("unrecognized argument '{other}'")),
    }
}

fn video(arg: Option<&str>) -> Result<PathBuf, String> {
    arg.map(PathBuf::from).ok_or("missing <video>".into())
}

fn parse_usize(flag: &str, raw: &str) -> Result<usize, String> {
    raw.parse::<usize>().map_err(|_| format!("invalid integer '{raw}' for '{flag}'"))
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
            Command::Detect { video, json } => {
                assert_eq!(video, PathBuf::from("clip.mp4"));
                assert!(!json);
            }
            _ => panic!("expected Detect"),
        }
        match parse(&s(&["detect", "clip.mp4", "--json"])).unwrap() {
            Command::Detect { video, json } => {
                assert_eq!(video, PathBuf::from("clip.mp4"));
                assert!(json);
            }
            _ => panic!("expected Detect"),
        }
        assert!(parse(&s(&["detect"])).is_err());
        assert!(parse(&s(&["detect", "a.mp4", "b.mp4"])).is_err());
    }

    #[test]
    fn parses_remove_flags_methods_ranges_and_smooth_options() {
        let cmd = parse(&s(&[
            "remove",
            "clip.mp4",
            "--only",
            "logo1, subs",
            "--keep",
            "a3f9",
            "--method",
            "texture",
            "--use",
            "logo:math,subs1:inpaint",
            "--range",
            "0:00-1:00=inpaint",
            "--range",
            "subs@1:00-end=smooth",
            "--model",
            "a1-lumen",
            "--smooth-expand",
            "4",
            "--smooth-feather",
            "12",
            "--smooth-border-blur",
            "3",
            "--smooth-temporal",
            "2",
            "--texture-radius",
            "6",
            "--texture-strength",
            "85",
            "--threads",
            "8",
            "-o",
            "out.mp4",
            "-y",
        ]))
        .unwrap();

        match cmd {
            Command::Remove(r) => {
                assert_eq!(r.video, PathBuf::from("clip.mp4"));
                assert_eq!(r.output, Some(PathBuf::from("out.mp4")));
                assert_eq!(r.options.only, vec!["logo1", "subs"]);
                assert_eq!(r.options.keep, vec!["a3f9"]);
                assert_eq!(r.options.method, Method::Texture);
                assert_eq!(
                    r.options.method_overrides,
                    vec![("logo".into(), Method::Math), ("subs1".into(), Method::Inpaint)]
                );
                assert_eq!(r.options.range_overrides.len(), 2);
                assert_eq!(r.options.range_overrides[0].start, 0.0);
                assert_eq!(r.options.range_overrides[0].end, 60.0);
                assert_eq!(r.options.range_overrides[0].method, Method::Inpaint);
                assert_eq!(r.options.range_overrides[1].selector.as_deref(), Some("subs"));
                assert!(r.options.range_overrides[1].end.is_infinite());
                assert_eq!(r.options.model, Some(PathBuf::from("a1-lumen")));
                assert_eq!(r.options.smooth.expand, 4);
                assert_eq!(r.options.smooth.feather, 12);
                assert_eq!(r.options.smooth.border_blur, 3);
                assert_eq!(r.options.smooth.temporal_radius, 2);
                assert_eq!(r.options.smooth.texture_radius, 6);
                assert_eq!(r.options.smooth.texture_strength, 85);
                assert_eq!(r.options.threads, 8);
                assert!(r.options.overwrite);
                assert!(!r.worker);
            }
            _ => panic!("expected Remove"),
        }

        assert!(parse(&s(&["remove", "--only"])).is_err());
        assert!(parse(&s(&["remove", "clip.mp4", "--method", "bogus"])).is_err());
        assert!(parse(&s(&["remove", "clip.mp4", "--use", "subs"])).is_err());
        assert!(parse(&s(&["remove", "clip.mp4", "--range", "1:00-0:30=smooth"])).is_err());
        assert!(parse(&s(&["remove", "--bogus", "clip.mp4"])).is_err());
    }
}
