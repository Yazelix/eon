use super::*;
use std::cell::Cell;
use std::io::Write;
use std::process::{ChildStdout, Stdio};
use std::sync::atomic::Ordering;

fn sh(script: &str) -> Command {
    eon_test_support::require_test_sandbox();
    let mut command = Command::new("sh");
    command.args(["-c", script]).stdin(Stdio::null());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

#[test]
fn soak_sh_guard() {
    eon_test_support::probe_guard("tests::soak_sh_guard", || sh("true"));
}

fn spawned(script: &str) -> (Child, Pid) {
    let child = sh(script).process_group(0).spawn().unwrap();
    let group = Pid::from_child(&child);
    (child, group)
}

/// Fails when a member of `group` outlives the call: a killed descendant is reaped by its new
/// parent soon after.
fn gone(group: Pid) {
    eon_test_support::poll_until("group gone", Duration::from_secs(5), |_| {
        rustix::process::test_kill_process_group(group)
            .err()
            .ok_or("alive")
    })
    .unwrap();
}

fn limits(deadline: u64, max_output: usize) -> Limits<'static> {
    Limits::new(Duration::from_millis(deadline), max_output)
}

/// The OS boundary: real `sh` children on Linux and macOS.
#[test]
fn a_child_is_bounded_by_its_exit_deadline_cap_and_cancel_and_leaves_no_group() {
    // Fails when output waits for EOF: a descendant holding both pipes holds the call to its
    // deadline. The leader's output is kept and the descendant is stopped.
    let (child, group) = spawned("sleep 30 & echo out; echo err >&2");
    let started = Instant::now();
    let output = collect(child, &limits(20_000, 1024)).unwrap();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(output.status.success());
    assert_eq!([output.stdout, output.stderr], [b"out\n", b"err\n"]);
    gone(group);
    // Fails when `eof` still returns at the exit: a descendant's later output is kept, and one
    // that holds a pipe to the deadline is a timeout, its group stopped (eon-57t2p.20).
    let eof = |deadline| Limits {
        eof: true,
        ..limits(deadline, 1024)
    };
    let output = run(
        &mut sh("echo early; (sleep 0.2; echo late) &"),
        &eof(20_000),
    );
    assert_eq!(output.unwrap().stdout, b"early\nlate\n");
    let (child, group) = spawned("sleep 30 & echo early");
    assert!(matches!(collect(child, &eof(300)), Err(Error::Timeout)));
    gone(group);
    // Bytes read before a pipe's end are kept when the child exits later.
    let output = run(&mut sh("printf ok; exec >&-; sleep 0.2"), &limits(9_000, 9));
    assert_eq!(output.unwrap().stdout, b"ok");

    // Fails when a pipe at EOF stays polled: closed pipes must not spin until the deadline.
    let (child, group) = spawned("exec >&- 2>&-; exec sleep 30");
    POLLS.store(0, Ordering::Relaxed);
    let started = Instant::now();
    let result = collect(child, &limits(300, 1024));
    assert!(matches!(result, Err(Error::Timeout)));
    assert!(started.elapsed() < Duration::from_secs(5));
    let ticks = (started.elapsed().as_millis() / LAST_TICK.as_millis()) as usize;
    assert!(POLLS.load(Ordering::Relaxed) <= 12 + ticks);
    gone(group);

    // Fails when output is read only after the exit: past the pipe's capacity the child would
    // block until the deadline.
    let mut command = sh("yes FILLER | head -c 1048576");
    let output = run(&mut command, &limits(20_000, 1 << 21)).unwrap();
    assert_eq!(output.stdout.len(), 1 << 20);

    // The cap is inclusive and joint: each stream under it, both over it, stops the child.
    let output = run(&mut sh("printf 1234; printf 56 >&2"), &limits(20_000, 6)).unwrap();
    assert_eq!((output.stdout.len(), output.stderr.len()), (4, 2));
    let joint = run(&mut sh("printf 1234; printf 567 >&2"), &limits(20_000, 6));
    assert!(matches!(joint, Err(Error::TooLarge)));
    let (child, group) = spawned("yes FILLER");
    let result = collect(child, &limits(20_000, 4096));
    assert!(matches!(result, Err(Error::TooLarge)));
    gone(group);

    // Fails when output that never runs dry keeps the loop from asking to stop: it would read
    // `/dev/zero` to the cap instead.
    let asked = Cell::new(0);
    let cancel = || asked.replace(asked.get() + 1) >= 3;
    let (mut child, group) = spawned("exec sleep 30");
    child.stdout = Some(ChildStdout::from(OwnedFd::from(
        File::open("/dev/zero").unwrap(),
    )));
    let bounds = Limits {
        cancel: &cancel,
        ..limits(20_000, 64 << 20)
    };
    assert!(matches!(collect(child, &bounds), Err(Error::Cancelled)));
    gone(group);

    // A child that ignores SIGTERM gets its grace, then SIGKILL. The deadline starts once the
    // trap is set, so a loaded host cannot send TERM first (eon-qpnwy).
    let (mut child, group) = spawned("trap '' TERM; echo ready; exec sleep 30");
    let ready = child.stdout.as_mut().unwrap();
    ready.read_exact(&mut [0; 6]).unwrap();
    let grace = Duration::from_millis(300);
    let started = Instant::now();
    let bounds = Limits {
        grace: Some(grace),
        ..limits(100, 1024)
    };
    assert!(matches!(collect(child, &bounds), Err(Error::Timeout)));
    assert!(started.elapsed() >= grace);
    gone(group);

    let missing = run(&mut Command::new("/nonexistent"), &limits(1_000, 0));
    assert!(matches!(missing, Err(Error::Spawn(e)) if e.kind() == io::ErrorKind::NotFound));
    let failed = run(&mut sh("exit 3"), &limits(20_000, 0)).unwrap();
    assert_eq!(failed.status.code(), Some(3));

    // Fails when a failed read leaves the group to its deadline: a directory is never a
    // readable pipe, and the call stops the group at once.
    let (mut child, group) = spawned("exec sleep 30");
    let directory = File::open(env!("CARGO_MANIFEST_DIR")).unwrap();
    child.stdout = Some(ChildStdout::from(OwnedFd::from(directory)));
    let started = Instant::now();
    let result = collect(child, &limits(20_000, 1024));
    assert!(matches!(result, Err(Error::Io(_))));
    assert!(started.elapsed() < Duration::from_secs(5));
    gone(group);
}

/// The OS boundary: a descendant left by a clean exit outlives the call only with
/// `keep_group`, and a failure or non-zero exit still stops it. It copies a line of stdin to the
/// stderr pipe the test holds, so whether it lived shows in what comes back, with no clock.
#[test]
fn soak_a_clean_exit_spares_the_group_only_when_asked() {
    let rows: [(bool, i32, bool, usize, &[u8]); 5] = [
        (false, 0, false, 1, b""), // the control: the default stops this fixture
        (true, 0, false, 1, b"x"),
        (true, 3, false, 1, b""),
        (true, 0, true, 1, b""),
        (true, 0, false, 0, b""), // the leader's one byte is over the cap
    ];
    for (keep_group, code, cancelled, max_output, echoed) in rows {
        // Two builtins, so two system calls: once killed, the relay cannot still echo.
        let relay = "exec 3<&0; (read -r x <&3; printf %s \"$x\" >&2) & echo";
        let mut command = sh(&format!("{relay}; exit {code}"));
        command.stdin(Stdio::piped());
        let mut child = command.process_group(0).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut echo = child.stderr.take().unwrap();
        // Once the leader has exited, unreaped, the fork and its output are there too.
        let leader = Pid::from_child(&child);
        let flags = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        let exit = rustix::io::retry_on_intr(|| waitid(WaitId::Pid(leader), flags));
        assert_eq!(exit.unwrap().unwrap().exit_status(), Some(code));
        let bounds = Limits {
            deadline: None,
            max_output,
            grace: None,
            cancel: &|| cancelled,
            eof: false,
            keep_group,
        };
        match collect(child, &bounds) {
            Ok(output) => assert_eq!(
                (output.status.code(), cancelled, max_output),
                (Some(code), false, 1)
            ),
            Err(Error::Cancelled) => assert!(cancelled),
            Err(error) => assert!(matches!(error, Error::TooLarge) && max_output == 0),
        }
        // A live relay copies this and exits.
        let _ = input.write_all(b"x\n");
        drop(input);
        let mut out = Vec::new();
        echo.read_to_end(&mut out).unwrap();
        assert_eq!(
            out, echoed,
            "keep_group {keep_group}, exit {code}, cancel {cancelled}, cap {max_output}"
        );
    }
}

#[test]
fn soak_exact_output_read_bound() {
    let (live, exited, max) = (true, false, usize::MAX);
    let closed = [false, false];
    for (running, eof, open, cap, len, late, unread) in [
        (live, false, closed, 6, [10, 4], 0, [3, 4]),
        (live, false, [true, false], 6, [4, 8], 0, [0, 5]),
        (live, false, [true, true], 6, [4, 0], 8, [0, 5]),
        (exited, false, closed, 6, [10, 4], 0, [3, 4]),
        (exited, false, closed, 6, [4, 8], 0, [0, 5]),
        (exited, true, [true, false], 6, [4, 8], 0, [0, 5]),
        (exited, false, closed, 6, [4, 2], 0, [0, 0]),
        (exited, true, closed, 6, [4, 2], 0, [0, 0]),
        (exited, true, closed, 6, [6, 0], 0, [0, 0]),
        (exited, false, closed, 6, [4, 3], 0, [0, 0]),
        (exited, false, closed, 0, [0, 0], 0, [0, 0]),
        (exited, true, closed, 0, [0, 0], 0, [0, 0]),
        (exited, false, closed, 0, [4, 4], 0, [3, 4]),
        (exited, true, closed, 0, [4, 4], 0, [3, 4]),
        (exited, false, closed, max, [4, 2], 0, [0, 0]),
    ] {
        let pipe = |i: usize, byte| {
            let (reader, mut writer) = io::pipe().unwrap();
            writer.write_all(&vec![byte; len[i]]).unwrap();
            let fd = OwnedFd::from(reader.try_clone().unwrap());
            (reader, open[i].then_some(writer), fd)
        };
        let (out, _out_writer, stdout) = pipe(0, b'o');
        let (err, err_writer, stderr) = pipe(1, b'e');
        let mut child = sh(if running { "read _" } else { "exit 0" })
            .stdin(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        child.stdout = Some(stdout.into());
        child.stderr = Some(stderr.into());
        let group = Pid::from_child(&child);
        if !running {
            let flags = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
            let exit = rustix::io::retry_on_intr(|| waitid(WaitId::Pid(group), flags));
            assert!(matches!(exit, Ok(Some(_))));
        }

        // A second pass must still account for bytes read before WouldBlock.
        let passes = Cell::new(0);
        let cancel = || {
            if passes.replace(passes.get() + 1) == 1 && late > 0 {
                let mut writer = err_writer.as_ref().unwrap();
                writer.write_all(&vec![b'e'; late]).unwrap();
            }
            false
        };
        let bounds = Limits {
            eof,
            cancel: &cancel,
            ..limits(20_000, cap)
        };
        let result = collect(child, &bounds);
        gone(group);
        if len[0] + len[1] + late <= cap {
            let output = result.unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout, vec![b'o'; len[0]]);
            assert_eq!(output.stderr, vec![b'e'; len[1] + late]);
        } else {
            assert!(matches!(result, Err(Error::TooLarge)), "{result:?}");
        }
        let left = [out, err].map(|pipe| rustix::io::ioctl_fionread(pipe).unwrap());
        assert_eq!(
            left, unread,
            "live={running} eof={eof} cap={cap} len={len:?} late={late}"
        );
    }
}

#[test]
fn peer_credentials_and_process_info() {
    let (s, _p) = std::os::unix::net::UnixStream::pair().unwrap();
    let (uid, pid) = (rustix::process::geteuid().as_raw(), std::process::id());
    let v = platform::peer_pid_value;
    assert_eq!((peer_uid(&s).unwrap(), peer_pid(&s).unwrap()), (uid, pid));
    assert_eq!(peer_credentials(&s).unwrap(), (pid as libc::pid_t, uid));
    for bad in [0, -1, i32::MIN] {
        assert_eq!(v(bad).unwrap_err().raw_os_error(), Some(libc::EPROTO));
    }
    assert_eq!((v(1).unwrap(), v(i32::MAX).unwrap()), (1, i32::MAX as u32));
    let info = process_info(pid).unwrap().unwrap();
    assert!(info.start > 0 && !info.stopped && !info.ended && process_info(0).unwrap().is_none());
    let parsed = parse_linux_stat(b"1 (a)b) T 7 9 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 55").unwrap();
    assert_eq!(
        parsed,
        ProcessInfo {
            start: 55,
            parent: 7,
            group: 9,
            stopped: true,
            ended: false,
        }
    );
    let dead = parse_linux_stat(b"1 (a)b) X 0 -1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 55").unwrap();
    assert!(dead.ended && dead.group == 0 && dead.start == 55);
    assert!(parse_linux_stat(b"1 (bad").is_err());
    #[cfg(target_os = "linux")]
    {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let stat_path = format!("/proc/{}/stat", child.id());
        let live = process_info(child.id()).unwrap().unwrap();
        child.kill().unwrap();
        let flags = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        let cpid = Pid::from_child(&child);
        while waitid(WaitId::Pid(cpid), flags).err() == Some(rustix::io::Errno::INTR) {}
        let (opened, ps) = (File::open(&stat_path).unwrap(), platform::process_stat);
        let zombie = ps(File::open(&stat_path)).unwrap().unwrap();
        child.wait().unwrap();
        assert!(!live.ended && zombie.ended && zombie.start == live.start);
        assert!(ps(Ok(opened)).unwrap().is_none() && ps(File::open("/proc/self")).is_err());
    }
}
