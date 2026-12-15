use crate::{management_lease::*, management_record::suffixed, support::*};
use orbit_protocol::{
    management::{self, Foreground, ProcessOutcome, TerminationReason},
    session::{ClientMessage, KeyAction, KeyEvent, Modifiers, PhysicalKey, ServerMessage},
};
use std::{ffi::OsStr, io, path::Path, time::*};

pub fn run() {
    shell_less_sigtstp_resumes_with_usable_terminal();
    sigttin_hands_terminal_back_before_resume();
    outside_sigterm_reaches_command_as_sigterm();
    stop_behind_subjob(false, false);
    stop_behind_subjob(true, false);
    stop_behind_subjob(true, true);
    shell_job_control_ctrl_z_bg_fg_unchanged();
}

fn send_until(client: &mut Peer, message: &ClientMessage, want: &str) {
    client.send(message);
    let (mut accepted, mut matched) = (false, want.is_empty());
    while !(accepted && matched) {
        match client.receive() {
            ServerMessage::Accepted => accepted = true,
            ServerMessage::Frame(f) => {
                matched |= f.title == want || f.working_directory.ends_with(want);
            }
            other => panic!("expected Accepted or {want:?}, got {}", brief(&other)),
        }
    }
}

fn managed(dir: &TempDir, script: &str, env: &[(&str, &Path)]) -> (Server, Manager, Peer) {
    let b = bash();
    let argv = [b.as_os_str(), "-c".as_ref(), script.as_ref()];
    let opts = [
        "--management-v11",
        "terminal-1",
        "run-jc",
        "jc",
        "--resume-stops",
    ];
    let server = Server::launch(dir, &argv, env, &[], &opts);
    let record = suffixed(&server.path, ".record");
    wait_for(&record);
    let mut lease = leased(&record);
    lease.allow_self();
    let client = Peer::attach(&server.path, 10.0);
    (server, lease, client)
}

fn proc_info(pid: u32) -> Option<eon_process::ProcessInfo> {
    eon_process::process_info(pid).ok().flatten()
}

fn wait_stopped(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !proc_info(pid).is_some_and(|p| p.stopped) {
        assert!(Instant::now() < deadline, "process {pid} never stopped");
        sleep(0.01);
    }
}

fn shell_less_sigtstp_resumes_with_usable_terminal() {
    let dir = TempDir::new();
    let sock = dir.join("missing.sock");
    let no_exe = [OsStr::new("/does/not/exist")];
    let cmd = server_command(&sock, &no_exe, &["--resume-stops"]);
    let missing = run_command(&cmd, &[], 5.0);
    missing.assert_refused();
    let stderr = String::from_utf8_lossy(&missing.stderr);
    let enoent = io::Error::from_raw_os_error(libc::ENOENT).to_string();
    assert!(stderr.contains(&enoent), "{stderr:?}");
    assert!(!sock.exists());

    let bin = std::path::PathBuf::from(std::env::var_os("ORBIT_BIN").expect("ORBIT_BIN"));
    let b = bash();
    for setup in ["exec 3>&-", "exec 3>/dev/null"] {
        let sh = format!("{setup}; exec \"$ORBIT_BIN\" --job-parent -- true");
        let argv = [b.as_os_str().into(), "-c".into(), sh.into()];
        let bad = run_command(&argv, &[("ORBIT_BIN", &bin)], 5.0);
        bad.assert_refused();
        let err = String::from_utf8_lossy(&bad.stderr);
        assert!(
            err.contains("orbit: ") && err.contains("fd 3"),
            "{setup}: {err:?}"
        );
    }

    let script = "trap 'printf \"\\033]0;CONT\\007\"' CONT; \
                  printf '\\033]7501;state=working\\007\\033]0;READY\\007'; kill -TSTP $$; \
                  IFS= read -r line; printf '\\033]0;LINE:%s\\007' \"$line\"; exit 7";
    let (mut server, mut lease, mut client) = managed(&dir, script, &[]);
    client.frame_titled("CONT");
    match lease.send(&management::ClientMessage::ProgramStatus) {
        Reply::Message(management::ServerMessage::ProgramStatus(status)) => {
            assert_eq!(status.foreground, Foreground::Child, "{status:?}");
            assert_eq!(status.background, 0, "{status:?}");
            let fg = status.processes.foreground.expect("foreground leader");
            assert_ne!(fg.pid, server.child as u32, "{status:?}");
        }
        other => panic!("expected ProgramStatus, got {other:?}"),
    }
    send_until(&mut client, &paste(b"ok\n"), "LINE:ok");
    client.exited(7);
    drop((client, lease));
    server.passed(7, 10.0);
}

fn sigttin_hands_terminal_back_before_resume() {
    let dir = TempDir::new();
    let sub_pid_file = dir.join("sub.pid");
    let bash = bash();
    let script = "\"$ORBIT_BASH\" -c 'set -m; p=$$; \
                  \"$ORBIT_BASH\" -c \"printf \\\"%s\\n\\\" \\\"\\$\\$\\\" > \\\"$SUB_PID\\\"; \
                  printf \\\"\\033]0;BG_READY\\007\\\"; kill -9 $p; exec sleep 60\"'; \
                  IFS= read -r line; printf '\\033]0;TTIN:%s\\007' \"$line\"; exit 0";
    let env = [("ORBIT_BASH", bash.as_path()), ("SUB_PID", &sub_pid_file)];
    let (mut server, lease, mut client) = managed(&dir, script, &env);
    client.frame_titled("BG_READY");
    let sub_pid = read_pid(&sub_pid_file);
    send_until(&mut client, &paste(b"ok\n"), "TTIN:ok");
    let _ = try_signal_group(sub_pid, libc::SIGKILL);
    client.exited(0);
    drop((client, lease));
    server.passed(0, 10.0);
}

fn outside_sigterm_reaches_command_as_sigterm() {
    let dir = TempDir::new();
    let script = "trap 'printf \"\\033]0;GOT_TERM\\007\"; exit 0' TERM; \
                  printf '\\033]0;TERM_READY\\007'; while :; do sleep 0.05; done";
    let (mut server, lease, mut client) = managed(&dir, script, &[]);
    client.frame_titled("TERM_READY");
    signal(server.child, libc::SIGTERM);
    client.frame_titled("GOT_TERM");
    client.exited(0);
    drop((client, lease));
    server.passed(0, 10.0);
}

fn stop_behind_subjob(ignore_hup: bool, stop_helper: bool) {
    let dir = TempDir::new();
    let (cmd_file, sub_file) = (dir.join("cmd.pid"), dir.join("sub.pid"));
    let bash = bash();
    let trap = if ignore_hup { "trap '' HUP; " } else { "" };
    let script = format!(
        "{trap}printf '%s\\n' \"$$\" > \"$CMD_PID\"; \
         \"$ORBIT_BASH\" -c 'set -m; p=$$; \"$ORBIT_BASH\" -c \"trap \\\"\\\" HUP; \
         printf \\\"%s\\n\\\" \\\"\\$\\$\\\" > \\\"$SUB_PID\\\"; \
         printf \\\"\\033]0;FG_SUB\\007\\\"; kill -9 $p; exec sleep 60\"'; exec sleep 60"
    );
    let env = [
        ("ORBIT_BASH", bash.as_path()),
        ("CMD_PID", &cmd_file),
        ("SUB_PID", &sub_file),
    ];
    let (mut server, mut lease, mut client) = managed(&dir, &script, &env);
    client.frame_titled("FG_SUB");
    let (cmd_pid, sub_pid) = (read_pid(&cmd_file), read_pid(&sub_file));
    if stop_helper {
        signal(server.child, libc::SIGSTOP);
        wait_stopped(server.child as u32);
    }
    lease.set_timeout(STOP_ANSWER);
    let reply = lease.send(&management::ClientMessage::Stop);
    let cmd_alive = proc_info(cmd_pid as u32).is_some_and(|p| !p.ended);
    let sub_alive = proc_info(sub_pid as u32).is_some_and(|p| !p.ended);
    let _ = try_signal_group(cmd_pid, libc::SIGKILL);
    let _ = try_signal_group(sub_pid, libc::SIGKILL);
    let Reply::Message(management::ServerMessage::Stopped(s)) = reply else {
        panic!("expected Stopped, got {reply:?}");
    };
    let expect = if ignore_hup {
        libc::SIGKILL
    } else {
        libc::SIGHUP
    };
    assert_eq!(s.reason, TerminationReason::ExplicitStop, "{s:?}");
    assert_eq!(s.outcome, ProcessOutcome::Signal(expect), "{s:?}");
    assert!(
        !cmd_alive,
        "command {cmd_pid} survived Stop (ignore_hup={ignore_hup}, stop_helper={stop_helper})"
    );
    if ignore_hup {
        assert!(!sub_alive, "foreground subjob {sub_pid} survived Stop");
    }
    drop((client, lease));
    server.communicate(10.0).assert_silent(0);
}

fn shell_job_control_ctrl_z_bg_fg_unchanged() {
    let bash = bash();
    let ctrl_z = ClientMessage::Key(KeyEvent {
        action: KeyAction::Press,
        key: PhysicalKey::Z,
        modifiers: Modifiers::CTRL,
        consumed_modifiers: Modifiers::empty(),
        composing: false,
        text: None,
        unshifted_codepoint: Some('z'),
    });
    let job = format!(
        "{} -c 'n=0; trap \"n=\\$((n+1)); printf \\\"\\\\033]0;CONT%d\\\\007\\\" \\\"\\$n\\\"\" CONT; \
         printf \"%s\\n\" \"$$\" > \"$JOB_PID\"; printf \"\\033]0;JOB_READY\\007\"; \
         IFS= read -r line; printf \"\\033]0;FG_DONE:%s\\007\" \"$line\"'\n",
        bash.display()
    );
    let b = bash.as_os_str();
    let argv = [b, "--norc".as_ref(), "--noprofile".as_ref(), "-i".as_ref()];
    let pcmd = Path::new("printf '\\033]7;file:///P%d\\007' $((++p))");
    for options in [&[][..], &["--resume-stops"][..]] {
        let dir = TempDir::new();
        let job_pid_file = dir.join("job.pid");
        let env = [
            ("PS1", Path::new("")),
            ("PROMPT_COMMAND", pcmd),
            ("JOB_PID", &job_pid_file),
        ];
        let mut server = Server::launch(&dir, &argv, &env, &[], options);
        let mut client = Peer::attach(&server.path, 10.0);
        client.frame_with("/P1");
        send_until(&mut client, &paste(job.as_bytes()), "JOB_READY");
        let job_pid = read_pid(&job_pid_file) as u32;
        send_until(&mut client, &ctrl_z, "/P2");
        send_until(
            &mut client,
            &paste(b"printf '\\033]0;SHELL_BACK\\007'\n"),
            "SHELL_BACK",
        );
        send_until(&mut client, &paste(b"bg %1\n"), "CONT1");
        wait_stopped(job_pid);
        send_until(&mut client, &paste(b"fg %1\n"), "CONT2");
        send_until(&mut client, &paste(b"ok\n"), "FG_DONE:ok");
        send_until(&mut client, &paste(b"exit 0\n"), "");
        client.exited(0);
        drop(client);
        server.passed(0, 10.0);
    }
}
