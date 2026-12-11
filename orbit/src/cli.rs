//! Orbit's `serve` command line (consumer compatibility):
//! `serve [SOCKET] [--management-v11 SESSION_ID RUN_ID COMPONENT_GENERATION]
//! [--ansi-palette-v1 RGB,...] [--default-colors-v1 FG,BG] [-- COMMAND ...]`.

use crate::management::Launch;
use libghostty_vt::color::Rgb as RgbColor;
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
};

const ANSI_PALETTE_ARGUMENT: &str = "--ansi-palette-v1";
const DEFAULT_COLORS_ARGUMENT: &str = "--default-colors-v1";
const MANAGEMENT_ARGUMENT: &str = "--management-v11";
const RESUME_STOPS_ARGUMENT: &str = "--resume-stops";
const USAGE: &str = "usage: eon-orbit serve [SOCKET] [--management-v11 SESSION_ID RUN_ID COMPONENT_GENERATION] [--ansi-palette-v1 RGB,...] [--default-colors-v1 FG,BG] [--resume-stops] [-- COMMAND ...]";

/// One session to serve: its socket pathname, its management identities, the
/// terminal's starting colors, and the PTY child's command line.
#[derive(Debug, PartialEq)]
pub(crate) struct Serve {
    pub(crate) socket: PathBuf,
    pub(crate) management: Option<Launch>,
    pub(crate) palette: Option<[RgbColor; 16]>,
    pub(crate) default_colors: Option<[RgbColor; 2]>,
    pub(crate) resume_stops: bool,
    pub(crate) command: Vec<OsString>,
}

/// Parses the arguments after the program name: a
/// missing socket is the private default, and a missing command is `$SHELL`,
/// or `/bin/sh`.
pub(crate) fn parse(arguments: &[OsString]) -> Result<Serve, String> {
    let Some((first, arguments)) = arguments.split_first() else {
        return Err(USAGE.into());
    };
    if first != "serve" {
        return Err(USAGE.into());
    }
    let separator = arguments
        .iter()
        .position(|argument| argument == "--")
        .unwrap_or(arguments.len());
    let (mut prefix, suffix) = arguments.split_at(separator);
    let (mut management, mut palette, mut default_colors, mut resume_stops) =
        (None, None, None, false);
    let mut positional = Vec::new();
    while let Some((argument, rest)) = prefix.split_first() {
        prefix = rest;
        match launch_option(argument) {
            Some(RESUME_STOPS_ARGUMENT) if resume_stops => {
                return Err(format!("duplicate {RESUME_STOPS_ARGUMENT} argument"));
            }
            Some(RESUME_STOPS_ARGUMENT) => resume_stops = true,
            Some(MANAGEMENT_ARGUMENT) => {
                if management.is_some() || rest.iter().take(3).any(|id| id == MANAGEMENT_ARGUMENT) {
                    return Err("duplicate --management-v11 argument".into());
                }
                let (values, remaining) = launch_values(rest)
                    .ok_or("--management-v11 requires Session, run, and component identities")?;
                management = Some(Launch::new(values.each_ref().map(OsString::as_os_str))?);
                prefix = remaining;
            }
            Some(option) => {
                let is_palette = option == ANSI_PALETTE_ARGUMENT;
                if (is_palette && palette.is_some()) || (!is_palette && default_colors.is_some()) {
                    return Err(format!("duplicate {option} argument"));
                }
                let ([value], remaining) =
                    launch_values(rest).ok_or_else(|| format!("{option} requires a value"))?;
                let value = value
                    .to_str()
                    .ok_or_else(|| format!("{option} requires a UTF-8 value"))?;
                if is_palette {
                    palette = Some(parse_colors(value, option)?);
                } else {
                    default_colors = Some(parse_colors(value, option)?);
                }
                prefix = remaining;
            }
            None => positional.push(argument),
        }
    }
    let socket = match positional[..] {
        [] => default_socket_path()?,
        [socket] if !socket.as_encoded_bytes().starts_with(b"-") => PathBuf::from(socket),
        _ => return Err("unexpected argument before the command separator".into()),
    };
    let mut command = suffix.get(1..).unwrap_or_default().to_vec();
    if command.is_empty() {
        command.push(env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    }
    Ok(Serve {
        socket,
        management,
        palette,
        default_colors,
        resume_stops,
        command,
    })
}

fn launch_option(argument: &OsStr) -> Option<&'static str> {
    [
        MANAGEMENT_ARGUMENT,
        ANSI_PALETTE_ARGUMENT,
        DEFAULT_COLORS_ARGUMENT,
        RESUME_STOPS_ARGUMENT,
    ]
    .into_iter()
    .find(|option| argument == *option)
}

fn launch_values<const N: usize>(arguments: &[OsString]) -> Option<(&[OsString; N], &[OsString])> {
    let (values, remaining) = arguments.split_first_chunk()?;
    values
        .iter()
        .all(|value| launch_option(value).is_none())
        .then_some((values, remaining))
}

fn parse_colors<const N: usize>(value: &str, option: &str) -> Result<[RgbColor; N], String> {
    let mut entries = value.split(',');
    let count_error = || format!("{option} must contain exactly {N} colors");
    let mut colors = [RgbColor::default(); N];
    for color in &mut colors {
        let entry = entries.next().ok_or_else(count_error)?;
        if entry.len() != 6 || !entry.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!("{option} colors must be six hexadecimal digits"));
        }
        let channel = |range| u8::from_str_radix(&entry[range], 16).map_err(|e| e.to_string());
        *color = RgbColor {
            r: channel(0..2)?,
            g: channel(2..4)?,
            b: channel(4..6)?,
        };
    }
    if entries.next().is_some() {
        return Err(count_error());
    }
    Ok(colors)
}

/// The default socket: `orbit.sock` in the private `default_socket_directory`. The listener
/// refuses a live server's pathname, so the two never share one.
fn default_socket_path() -> Result<PathBuf, String> {
    let uid = crate::platform::effective_uid();
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR");
    let directory =
        orbit_protocol::session::default_socket_directory(runtime_dir, || Ok::<_, String>(uid))?;
    if !directory.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    let metadata = fs::symlink_metadata(&directory).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o7777 != 0o700 {
        return Err(format!(
            "runtime directory {} is not private",
            directory.display()
        ));
    }
    Ok(directory.join("orbit.sock"))
}

/// The containment check's fault: Bend fails as soon as the child starts. It
/// is an environment variable, outside Orbit's command line, because no
/// client message can make the proved policy fail.
pub(crate) fn guardian_fault() -> bool {
    env::var_os("ORBIT_GUARDIAN_FAULT").as_deref() == Some(OsStr::new("1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    const PALETTE: &str = "000102,101112,202122,303132,404142,505152,606162,707172,808182,909192,a0a1a2,b0b1b2,c0c1c2,d0d1d2,e0e1e2,f0f1f2";

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn serve_takes_the_command_line_arguments() {
        let serve = parse(&args(&[
            "serve",
            "/tmp/orbit.sock",
            ANSI_PALETTE_ARGUMENT,
            PALETTE,
            "--",
            "/bin/sh",
            "-c",
            "exit 3",
        ]))
        .unwrap();
        assert_eq!(serve.socket, PathBuf::from("/tmp/orbit.sock"));
        assert_eq!(serve.command, args(&["/bin/sh", "-c", "exit 3"]));
        let palette = serve.palette.unwrap();
        assert_eq!(
            (palette[0], palette[15]),
            (
                RgbColor { r: 0, g: 1, b: 2 },
                RgbColor {
                    r: 0xf0,
                    g: 0xf1,
                    b: 0xf2
                }
            )
        );

        for bad in [
            &["client"][..],
            &[],
            &["serve", MANAGEMENT_ARGUMENT, "", "r", "c"],
            // A command needs the separator, and an earlier management generation's flag or any
            // other unknown flag is a stray argument, even where SOCKET is omitted.
            &["serve", "/tmp/orbit.sock", "/bin/sh"],
            &["serve", "s", "--management-v10", "terminal-1", "run-1", "c"],
            &["serve", "--unknown", "--", "/bin/sh"],
            &["serve", "--management-v4"],
            &[
                "serve",
                RESUME_STOPS_ARGUMENT,
                RESUME_STOPS_ARGUMENT,
                "--",
                "/bin/sh",
            ],
        ] {
            assert!(parse(&args(bad)).is_err(), "accepted {bad:?}");
        }
        assert!(
            parse(&args(&[
                "serve",
                "/tmp/orbit.sock",
                RESUME_STOPS_ARGUMENT,
                "--",
                "/bin/sh"
            ]))
            .unwrap()
            .resume_stops
        );
    }

    #[test]
    fn palettes_are_exactly_sixteen_hex_colors() {
        assert!(parse_colors::<16>(PALETTE, ANSI_PALETTE_ARGUMENT).is_ok());
        for value in [
            "",
            "000000",
            "00000g",
            "000000,",
            PALETTE.trim_end_matches(",f0f1f2"),
            &format!("{PALETTE},000000"),
        ] {
            assert!(
                parse_colors::<16>(value, ANSI_PALETTE_ARGUMENT).is_err(),
                "accepted {value:?}"
            );
        }
    }

    /// Complete option blocks commute around the socket; a truncated, duplicate or malformed block
    /// refuses with its own message; the argv after `--` survives byte for byte (eon-k77x4).
    #[test]
    fn launch_blocks_commute_and_only_complete_adjacent_blocks_parse() {
        let blocks = [
            args(&[MANAGEMENT_ARGUMENT, "terminal-1", "run-1", "c"]),
            args(&[ANSI_PALETTE_ARGUMENT, PALETTE]),
            args(&[DEFAULT_COLORS_ARGUMENT, "012345,aBcDeF"]),
        ];
        let non_utf8 = || OsString::from_vec(vec![0xff]);
        let mut options_child = vec![non_utf8()];
        options_child.extend(args(&[
            "--",
            MANAGEMENT_ARGUMENT,
            ANSI_PALETTE_ARGUMENT,
            DEFAULT_COLORS_ARGUMENT,
        ]));
        let run = |segments: &[Vec<OsString>], child: &[OsString]| {
            let mut argv = args(&["serve"]);
            argv.extend(segments.iter().flatten().cloned());
            argv.push("--".into());
            argv.extend_from_slice(child);
            parse(&argv)
        };
        let mut orders = Vec::new();
        for a in 0..3 {
            orders.push(vec![a]);
            for b in (0..3).filter(|b| *b != a) {
                orders.push(vec![a, b]);
                orders.extend(
                    (0..3)
                        .filter(|c| ![a, b].contains(c))
                        .map(|c| vec![a, b, c]),
                );
            }
        }
        let defaults = [(1, 0x23, 0x45), (0xab, 0xcd, 0xef)].map(|(r, g, b)| RgbColor { r, g, b });
        let mut cases = 0;
        for order in &orders {
            for child in [args(&["child"]), options_child.clone()] {
                let expected = Serve {
                    socket: PathBuf::from("/tmp/orbit.sock"),
                    management: order.contains(&0).then(|| Launch {
                        session_id: "terminal-1".into(),
                        run_id: "run-1".into(),
                        component_generation: "c".into(),
                    }),
                    palette: order
                        .contains(&1)
                        .then(|| parse_colors(PALETTE, ANSI_PALETTE_ARGUMENT).unwrap()),
                    default_colors: order.contains(&2).then_some(defaults),
                    resume_stops: false,
                    command: child.clone(),
                };
                let segments: Vec<_> = order.iter().map(|&block| blocks[block].clone()).collect();
                for socket in 0..=order.len() {
                    let mut placed = segments.clone();
                    placed.insert(socket, args(&["/tmp/orbit.sock"]));
                    assert_eq!(run(&placed, &child).as_ref(), Ok(&expected), "{placed:?}");
                    cases += 1;
                }
                // Mutants keep the socket first, so none reaches the default socket path.
                let mut mutants = Vec::new();
                for (at, &block) in order.iter().enumerate() {
                    let option = blocks[block][0].to_str().unwrap();
                    for keep in 1..blocks[block].len() {
                        let mut cut = segments.clone();
                        cut[at].truncate(keep);
                        mutants.push((
                            cut,
                            Some(if block == 0 {
                                "--management-v11 requires Session, run, and component identities"
                                    .into()
                            } else {
                                format!("{option} requires a value")
                            }),
                        ));
                    }
                    for to in 0..=order.len() {
                        let mut twice = segments.clone();
                        twice.insert(to, blocks[block].clone());
                        mutants.push((twice, Some(format!("duplicate {option} argument"))));
                    }
                    let invalid: &[&str] = match block {
                        0 => &[""],
                        1 => &["", "000000"],
                        _ => &["", "012345", "012345,abcdeg", "012345,abcdef,000000"],
                    };
                    let values = invalid.iter().map(OsString::from);
                    for value in values.chain((block > 0).then(non_utf8)) {
                        let message = value
                            .to_str()
                            .is_none()
                            .then(|| format!("{option} requires a UTF-8 value"));
                        let mut wrong = segments.clone();
                        wrong[at][1] = value;
                        mutants.push((wrong, message));
                    }
                }
                let mut extra = segments.clone();
                extra.insert(0, args(&["extra"]));
                let message = "unexpected argument before the command separator";
                mutants.push((extra, Some(message.into())));
                for (mut mutant, message) in mutants {
                    mutant.insert(0, args(&["/tmp/orbit.sock"]));
                    let Err(error) = run(&mutant, &child) else {
                        panic!("accepted {mutant:?}");
                    };
                    if let Some(message) = message {
                        assert_eq!(error, message, "{mutant:?}");
                    }
                    cases += 1;
                }
            }
        }
        // Per child: 48 placements + 283 mutants over the 15 ordered block subsets.
        assert_eq!(cases, 662, "frontier");
    }
}
