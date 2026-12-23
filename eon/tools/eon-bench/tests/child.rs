//! The child's grid report stays current across a setup-time PTY resize.
#![cfg(unix)]
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    termios::{Winsize, tcsetwinsize},
};

fn wait_for_query(master: &mut File) {
    let mut seen = Vec::new();
    let mut buffer = [0u8; 64];
    loop {
        let timeout = Timespec::try_from(Duration::from_secs(10)).unwrap();
        let mut fds = [PollFd::new(&*master, PollFlags::IN)];
        match poll(&mut fds, Some(&timeout)) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => panic!("poll: {error}"),
            Ok(0) => panic!("no setup query within 10s"),
            Ok(_) => {}
        }
        match master.read(&mut buffer) {
            Ok(0) => panic!("PTY closed before the setup query"),
            Ok(count) => {
                seen.extend_from_slice(&buffer[..count]);
                if seen.ends_with(b"\x1b[5n") {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("PTY master: {error}"),
        }
    }
}

fn start_child_resized_across_setup(dir: &Path, setup: &Path) -> (Child, File, File) {
    let (mut master, slave) = eon_bench::pty::open(24, 80).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_eon-bench"));
    command
        .arg("child")
        .arg(dir)
        .args(["--rows", "24", "--cols", "80", "--setup"])
        .arg(setup)
        .arg("--grid-report")
        .arg(dir.join("grid"))
        .args(["--release-wait", "0", "--"])
        .arg("true")
        .stdin(Stdio::from(slave.try_clone().unwrap()))
        .stdout(Stdio::from(slave.try_clone().unwrap()))
        .stderr(Stdio::null());
    let child = command.spawn().unwrap();
    wait_for_query(&mut master);
    let size = Winsize {
        ws_row: 22,
        ws_col: 81,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    tcsetwinsize(&slave, size).unwrap();
    master.write_all(b"\x1b[0n").unwrap();
    (child, master, slave)
}

#[test]
fn soak_setup_resize_publishes_grid_before_ready() {
    let root = std::env::temp_dir().join(format!("eon-bench-child-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir(&root).unwrap();
    let setup = root.join("setup.vt");
    fs::write(&setup, b"x").unwrap();
    let blocked = root.join("blocked");
    fs::create_dir(&blocked).unwrap();
    fs::create_dir(blocked.join("ready.partial")).unwrap();
    let (mut child, _master, _slave) = start_child_resized_across_setup(&blocked, &setup);
    assert!(!child.wait().unwrap().success());
    assert_eq!(
        fs::read_to_string(blocked.join("grid")).unwrap(),
        "Some((22, 81))"
    );
    fs::remove_dir_all(&root).unwrap();
}
