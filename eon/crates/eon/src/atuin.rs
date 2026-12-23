//! Picks the Atuin a managed shell activates and points that Atuin's own init script at it
//! (EON-C9). Eon's shell startup files run this, and its Nix build renders the bundled init.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{self, Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// The status that sends the shell to its bundled init: PATH holds no Atuin but Eon's.
const NO_HOST: u8 = 3;
/// Bounds on a host's `atuin init`, which runs before the first prompt.
const INIT_TIME: Duration = Duration::from_secs(1);
const INIT_OUTPUT: usize = 1 << 20;
/// The first Atuin whose Bash script has a known end.
const OLDEST: &str = "Eon needs Atuin 18.2.0 or later";

/// The calls without which a template cannot record or search history.
const CALLS: [&str; 3] = ["atuin history start", "atuin history end", "atuin search"];
/// Where Bash's template ends and the person's own dotfiles follow, from 18.2 to 18.17.
const BASH_END: &str = "\nfi # (include guard) end of main content\n";
/// The include guard of later templates, which end with the last line that only closes a group.
/// Dotfiles follow that line up to 18.22.
const BASH_GROUP: &str = "\nfi && {\n";
/// Quotes a path for the command string that Atuin's tmux popup hands to `sh`.
const BASH_QUOTE: &str = r#"_eon_sh_quote() {
    local quote="'\\''"
    printf "'%s'" "${1//\'/$quote}"
}
"#;
/// Nushell runs these key binding commands later in another scope, so they embed the path. The
/// job is how Atuin 18.7 to 18.12 end a history entry, with a flag that Nushell 0.111 dropped.
const NU_EDITS: [[&str; 2]; 3] = [
    ["job spawn -t atuin {", "job spawn {"],
    [
        "'let output = (run-external atuin search'",
        r#"$"let output = \(run-external ($_eon_atuin | to nuon) search""#,
    ],
    [
        "'(run-external atuin search'",
        r#"$"\(run-external ($_eon_atuin | to nuon) search""#,
    ],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shell {
    Bash,
    Nu,
}

/// Runs one of the adapter's private modes; `None` leaves any other command line to Eon.
pub(crate) fn dispatch(arguments: &[OsString]) -> Option<u8> {
    let [program, mode, shell, rest @ ..] = arguments else {
        return None;
    };
    let program = Path::new(program).file_name()?;
    if program != "eon" && program != ".eon-wrapped" {
        return None;
    }
    let shell = match shell.to_str()? {
        "bash" => Shell::Bash,
        "nu" => Shell::Nu,
        _ => return None,
    };
    let script = match (mode.to_str()?, rest) {
        ("--eon-atuin-init", [bundled, bind]) if bind == "bind" || bind == "nobind" => {
            host_init(shell, Path::new(bundled), bind == "nobind")
        }
        ("--eon-atuin-render", []) => read_init(io::stdin())
            .and_then(|init| render(shell, &init))
            .map(Some),
        _ => return None,
    };
    let written = match script {
        Ok(Some(script)) => io::stdout()
            .write_all(script.as_bytes())
            .map_err(|error| error.to_string()),
        Ok(None) => return Some(NO_HOST),
        Err(error) => Err(error),
    };
    Some(match written {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(io::stderr(), "eon: cannot initialize Atuin: {error}");
            1
        }
    })
}

/// All of `input`, which is refused rather than cut when it is over the limit.
fn read_init(input: impl Read) -> Result<String, String> {
    let mut init = String::new();
    match input.take(INIT_OUTPUT as u64 + 1).read_to_string(&mut init) {
        Err(error) => Err(format!("cannot read its init script: {error}")),
        Ok(size) if size > INIT_OUTPUT => Err("its init script is over 1 MiB".into()),
        Ok(_) => Ok(init),
    }
}

/// The host Atuin's init script pinned to that executable, or `None` without a host Atuin.
fn host_init(shell: Shell, bundled: &Path, nobind: bool) -> Result<Option<String>, String> {
    let Some(atuin) = host_atuin(bundled, &env::var_os("PATH").unwrap_or_default())? else {
        return Ok(None);
    };
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", atuin.display());
    let program = atuin
        .to_str()
        .ok_or_else(|| failed(&"its path is not valid UTF-8"))?;
    let start = Instant::now();
    let run = |flags: &[&str]| {
        let mut command = Command::new(&atuin);
        command
            .arg("init")
            .arg(match shell {
                Shell::Bash => "bash",
                Shell::Nu => "nu",
            })
            .args(flags)
            .env_remove("ATUIN_NOBIND")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if nobind {
            command.env("ATUIN_NOBIND", "1");
        }
        let time = INIT_TIME.saturating_sub(start.elapsed());
        let mut limits = eon_process::Limits::new(time, INIT_OUTPUT);
        limits.eof = true;
        eon_process::run(&mut command, &limits).map_err(|error| match error {
            eon_process::Error::Spawn(error) | eon_process::Error::Io(error) => failed(&error),
            eon_process::Error::Timeout => failed(&"init did not finish within 1 second"),
            eon_process::Error::TooLarge => failed(&"init printed more than 1 MiB"),
            eon_process::Error::Cancelled => failed(&"init was cancelled"),
        })
    };
    let mut output = run(&["--disable-up-arrow", "--disable-ai"])?;
    let refused = String::from_utf8_lossy(&output.stderr).contains("--disable-ai");
    if refused && !output.status.success() {
        // Atuin before 18.13 has no AI keys and refuses the flag for them.
        output = run(&["--disable-up-arrow"])?;
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.lines().next().unwrap_or_default();
        let status = output.status;
        return Err(failed(&format!(
            "init failed ({status}) {reason} ({OLDEST})"
        )));
    }
    let init = String::from_utf8(output.stdout).map_err(|error| failed(&error))?;
    let script = render(shell, &init).map_err(|error| failed(&error))?;
    let program = match shell {
        Shell::Bash => format!("_eon_atuin='{}'", program.replace('\'', r"'\''")),
        Shell::Nu => format!(
            "const _eon_atuin = \"{}\"",
            program.replace('\\', r"\\").replace('"', "\\\"")
        ),
    };
    Ok(Some(format!("{program}\n{script}")))
}

/// What keeps a host from starting its PTY proxy, which would replace the managed shell with a
/// plain one (EON-C9). Atuin starts none after a failed start. A host that starts no proxy is left
/// alone, and so is a person's own non-empty value. No child process sees Eon's.
fn proxy_guard(shell: Shell, template: &str) -> Result<&'static str, String> {
    if !code(template).any(|line| line.contains("atuin pty-proxy")) {
        return Ok("");
    }
    // Atuin 18.19 to 18.21 start it whatever this variable says.
    if !code(template).any(|line| line.contains("ATUIN_PTY_PROXY_FAILED")) {
        return Err(
            "it starts a PTY proxy that Eon cannot stop: turn off pty_proxy.enabled".into(),
        );
    }
    Ok(match shell {
        Shell::Bash => {
            "[[ -n ${ATUIN_PTY_PROXY_FAILED-} ]] || \
             { ATUIN_PTY_PROXY_FAILED=1; export -n ATUIN_PTY_PROXY_FAILED; }\n"
        }
        Shell::Nu => {
            "if 'ATUIN_PTY_PROXY_FAILED' not-in $env { $env.ATUIN_PTY_PROXY_FAILED = [] }\n"
        }
    })
}

/// The lines of a script that are not comments.
fn code(script: &str) -> impl Iterator<Item = &str> {
    script
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
}

/// The first executable `atuin` in a nonempty entry of `path`, outside the bundled Atuin's
/// directory and the session bin beside it, under whatever names `path` reaches them.
fn host_atuin(bundled: &Path, path: &OsStr) -> Result<Option<PathBuf>, String> {
    let identity =
        |directory: &Path| fs::metadata(directory).map(|metadata| (metadata.dev(), metadata.ino()));
    let fallback = bundled.parent().unwrap_or(bundled);
    let own = [identity(fallback), identity(&fallback.join("../bin"))];
    let [Ok(fallback), Ok(session_bin)] = own else {
        return Err(format!(
            "cannot find Eon's directories from {}",
            bundled.display()
        ));
    };
    let host = env::split_paths(path)
        .filter(|entry| !entry.as_os_str().is_empty())
        .filter(|entry| identity(entry).is_ok_and(|id| id != fallback && id != session_bin))
        .map(|entry| entry.join("atuin"))
        .find(|atuin| {
            atuin.is_file()
                && rustix::fs::accessat(
                    rustix::fs::CWD,
                    atuin,
                    rustix::fs::Access::EXEC_OK,
                    rustix::fs::AtFlags::EACCESS,
                )
                .is_ok()
        });
    // The entry's own spelling stays: a wrapper may look at its name or its siblings.
    host.map(path::absolute)
        .transpose()
        .map_err(|error| format!("cannot find the working directory: {error}"))
}

/// Points every `atuin` command in Atuin's own template at `$_eon_atuin`, and refuses a script
/// whose template or later-parsed commands it does not recognize.
fn render(shell: Shell, init: &str) -> Result<String, String> {
    let unsupported =
        |what: &str| format!("Eon does not support this init script: {what} ({OLDEST})");
    let end = match (init.find(BASH_END), init.rfind("\n}\n")) {
        (Some(start), _) => start + BASH_END.len(),
        _ if shell == Shell::Nu => init.len(),
        (None, Some(brace)) if init.contains(BASH_GROUP) => brace + "\n}\n".len(),
        _ => return Err(unsupported("its include guard has no known end")),
    };
    let (template, dotfiles) = init.split_at(end);
    let guard = proxy_guard(shell, template.split(BASH_GROUP).next().unwrap_or(template))?;
    for call in CALLS {
        if !code(template).any(|line| line.contains(call)) {
            return Err(unsupported(&format!("it never runs {call}")));
        }
    }
    let mut popup_runs_atuin = !template.contains("display-popup");
    let (mut script, template) = match shell {
        Shell::Bash => (format!("{guard}{BASH_QUOTE}"), template.to_owned()),
        Shell::Nu => (
            guard.to_owned(),
            NU_EDITS
                .iter()
                .fold(template.to_owned(), |text, [from, to]| {
                    text.replace(from, to)
                }),
        ),
    };
    for line in template.split_inclusive('\n') {
        let popup = line.contains("sh -c \"");
        let line = match popup {
            true => line.replace("PATH='$PATH'", "PATH=$(_eon_sh_quote \"$PATH\")"),
            false => line.to_owned(),
        };
        let mut rest = line.as_str();
        while let Some(at) = rest.find("atuin ") {
            let (before, call) = rest.split_at(at);
            rest = &call["atuin ".len()..];
            let part_of_word = before
                .ends_with(|last: char| last.is_ascii_alphanumeric() || "_-./$".contains(last));
            if part_of_word || line.trim_start().starts_with('#') {
                script.push_str(before);
                script.push_str("atuin ");
                continue;
            }
            // Atuin 18.27 and later search in a command of their own. Anything else is a key
            // binding in a shape NU_EDITS lacks, where a variable would mean nothing.
            if shell == Shell::Nu && before.ends_with("run-external ") {
                if before.trim() != "run-external" {
                    return Err(unsupported(line.trim()));
                }
                script.push_str(before);
                script.push_str("$_eon_atuin ");
                continue;
            }
            popup_runs_atuin |= popup;
            script.push_str(match shell {
                Shell::Bash => before,
                Shell::Nu => before.strip_suffix('^').unwrap_or(before),
            });
            script.push_str(match shell {
                Shell::Bash if popup => "$(_eon_sh_quote \"$_eon_atuin\") ",
                Shell::Bash => "\"$_eon_atuin\" ",
                Shell::Nu => "^$_eon_atuin ",
            });
        }
        script.push_str(rest);
    }
    if !popup_runs_atuin {
        return Err(unsupported("its tmux popup has an unknown shape"));
    }
    script.push_str(dotfiles);
    Ok(script)
}

#[cfg(test)]
mod tests {
    use super::{INIT_OUTPUT, Shell, dispatch, host_atuin, proxy_guard, read_init, render};
    use std::{ffi::OsString, fs, os::unix::fs::PermissionsExt, path::Path};

    #[test]
    fn host_atuin_is_the_first_executable_outside_eons_directories() {
        let root = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(root.path()).unwrap();
        let place = |directory: &str, mode| {
            fs::create_dir_all(root.join(directory)).unwrap();
            let program = root.join(directory).join("atuin");
            fs::write(&program, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(mode)).unwrap();
        };
        place("eon/bin", 0o755);
        place("eon/atuin-fallback", 0o755);
        place("plain file", 0o644);
        place("it's a host", 0o755);
        place("later", 0o755);
        fs::create_dir_all(root.join("a directory/atuin")).unwrap();
        for (directory, alias) in [("bin", "bin alias"), ("atuin-fallback", "tail alias")] {
            std::os::unix::fs::symlink(root.join("eon").join(directory), root.join(alias)).unwrap();
        }
        let bundled = root.join("eon/shell/../atuin-fallback/atuin");
        fs::create_dir(root.join("eon/shell")).unwrap();
        let eon = "eon/bin:eon/atuin-fallback:bin alias:tail alias:later/../eon/bin";
        let host = Some("it's a host/atuin");
        for (path, expected) in [
            ("", None),
            (eon, None),
            ("missing:plain file:a directory", None),
            ("eon/bin:it's a host:later", host),
            (&format!("{eon}:missing:plain file:it's a host:later"), host),
            ("later:it's a host", Some("later/atuin")),
        ] {
            let entries = path.split(':').filter(|entry| !entry.is_empty());
            let path = std::env::join_paths(entries.map(|entry| root.join(entry))).unwrap();
            assert_eq!(
                host_atuin(&bundled, &path).unwrap(),
                expected.map(|expected| root.join(expected)),
                "{path:?}"
            );
        }
        let depth = std::env::current_dir().unwrap().components().count() - 1;
        let relative = root.join("later/atuin");
        let relative = Path::new(&"../".repeat(depth)).join(relative.strip_prefix("/").unwrap());
        assert_eq!(
            host_atuin(&bundled, relative.parent().unwrap().as_os_str()).unwrap(),
            Some(std::path::absolute(&relative).unwrap())
        );
        assert!(host_atuin(Path::new("/missing/tail/atuin"), "".as_ref()).is_err());
    }

    #[test]
    fn only_a_proxy_that_eon_can_stop_is_guarded() {
        let guard = |init: &str| proxy_guard(Shell::Bash, init);
        let start = "  exec atuin pty-proxy --shell \"$BASH\"\n";
        let check = "elif [[ -n ${ATUIN_PTY_PROXY_FAILED-} ]]; then\n";
        assert_eq!(guard(&format!("# {start}{check}")), Ok(""));
        let stopped = guard(&format!("{check}{start}")).unwrap();
        assert!(stopped.contains("export -n"));
        assert!(guard(&format!("# {check}{start}")).is_err());
    }

    const BASH: &str = "export ATUIN_TMUX_POPUP=false
    # after $(atuin search) in a comment
    id=$(atuin history start -- \"$1\")
    (ATUIN_LOG=error atuin history end --exit 0 &)
    ATUIN_QUERY=x atuin search -i
    tmux display-popup -E -E -- \\
        sh -c \"PATH='$PATH' ATUIN_QUERY='$escaped_query' atuin search $escaped_args\"
    atuin-bind -m emacs '\\C-r' atuin-search-emacs
fi # (include guard) end of main content
";

    #[test]
    fn render_pins_the_templates_calls_and_nothing_else() {
        let dotfiles = "alias proxy='atuin pty-proxy'\nexport NOTE='two\natuin sync'\n";
        let script = render(Shell::Bash, &format!("{BASH}{dotfiles}")).unwrap();
        for expected in [
            "# after $(atuin search) in a comment",
            "id=$(\"$_eon_atuin\" history start -- \"$1\")",
            "error \"$_eon_atuin\" history end --exit 0",
            "=x \"$_eon_atuin\" search -i",
            "\"PATH=$(_eon_sh_quote \"$PATH\") ATUIN_QUERY='$escaped_query' \
             $(_eon_sh_quote \"$_eon_atuin\") search $escaped_args\"",
            "atuin-bind -m emacs '\\C-r' atuin-search-emacs",
        ] {
            assert!(script.contains(expected), "{expected}: {script}");
        }
        assert!(script.ends_with(&format!("end of main content\n{dotfiles}")));

        let nu = "atuin history start -- $cmd\njob spawn -t atuin {^atuin history end -- $id\n\
            'let output = (run-external atuin search',\n'(run-external atuin search',\n\
            run-external atuin search ...$flags \"--interactive\" e>| str trim\n";
        let output = "run-external ($_eon_atuin | to nuon) search\"";
        assert_eq!(
            render(Shell::Nu, nu).unwrap(),
            format!(
                "^$_eon_atuin history start -- $cmd\njob spawn {{^$_eon_atuin history end -- $id\n\
                 $\"let output = \\({output},\n$\"\\({output},\n\
                 run-external $_eon_atuin search ...$flags \"--interactive\" e>| str trim\n"
            )
        );

        // Atuin 18.18 and later guard with a group and add calls.
        let guard = "fi # (include guard) end of main content\n";
        let grouped = BASH.replace(guard, "(atuin __internal prepare-search-index &)\n}\n");
        let grouped = grouped.replacen('\n', "\nfi && {\n", 1);
        let script = render(Shell::Bash, &format!("{grouped}{dotfiles}")).unwrap();
        let end = "(\"$_eon_atuin\" __internal prepare-search-index &)\n}\n";
        assert!(script.ends_with(&format!("{end}{dotfiles}")));
        let brace = format!("{grouped}{dotfiles}alias n='run-external atuin s'\nX='a\n}}\n'\n");
        assert!(render(Shell::Bash, &brace).is_ok());

        for (shell, init) in [
            (Shell::Bash, String::new()),
            (Shell::Bash, BASH.replace(guard, "fi\n")),
            (Shell::Bash, BASH.replace("history end", "history stop")),
            (Shell::Bash, BASH.replace("sh -c \"PATH", "sh -ec \"PATH")),
            (
                Shell::Nu,
                nu.replace("atuin history start", "# atuin history start"),
            ),
            (Shell::Nu, nu.replace("'(run-external", "'x (run-external")),
        ] {
            assert!(render(shell, &init).is_err(), "{init}");
        }
        // A script over the limit is refused, never cut.
        for (size, fits) in [(INIT_OUTPUT, true), (INIT_OUTPUT + 1, false)] {
            assert_eq!(read_init(&*vec![b'\n'; size]).is_ok(), fits);
        }
    }

    #[test]
    fn only_eons_own_executable_runs_the_adapter() {
        let status = |arguments: &[&str]| {
            dispatch(&arguments.iter().map(OsString::from).collect::<Vec<_>>())
        };
        let init = ["--eon-atuin-init", "bash", "/missing/tail/atuin", "bind"];
        assert_eq!(
            status(&[&["/x/bin/.eon-wrapped"], &init[..]].concat()),
            Some(1)
        );
        assert_eq!(status(&[&["eonbase"], &init[..]].concat()), None);
        assert_eq!(
            status(&["eon", "--eon-atuin-init", "zsh", "/a", "bind"]),
            None
        );
        assert_eq!(
            status(&["eon", "--eon-atuin-init", "nu", "/a", "maybe"]),
            None
        );
        assert_eq!(status(&["eon", "versions"]), None);
    }
}
