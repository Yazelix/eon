//! Main-thread native device-loss proof against disposable Orbit terminals.

#[cfg(target_os = "macos")]
#[path = "support/app_bundle.rs"]
mod app_bundle;
#[path = "support/child.rs"]
mod child;

use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Owned(Child);

impl Drop for Owned {
    fn drop(&mut self) {
        child::reap(&mut self.0);
    }
}

/// `check`'s first value within `seconds`, or `None` at the deadline.
fn wait<T>(seconds: u64, mut check: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(done) = check() {
            return Some(done);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Asks Launch Services, at most once a second, to activate `client`'s bundle: a bare AppKit
/// activation never takes on macOS CI. An instance it starts has no proof directory and exits.
#[cfg(target_os = "macos")]
fn activate(client: &Path, last: &mut Option<(Instant, Owned)>) {
    if last
        .as_ref()
        .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(1))
    {
        return;
    }
    drop(last.take());
    let open = Command::new("/usr/bin/open")
        .arg("-a")
        .arg(client.ancestors().nth(3).unwrap())
        .args(["--args", "--list"])
        .spawn();
    *last = open.ok().map(|open| (Instant::now(), Owned(open)));
}

fn run(root: &Path, mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    fs::DirBuilder::new().mode(0o700).create(root)?;
    let socket = root.join("o");
    let sentinel = root.join("sentinel");
    let orbit = env::var_os("EON_VENUS_RECOVERY_PROOF_ORBIT").ok_or("Orbit binary required")?;
    let payload = r#"stty -icanon -echo min 1 time 0
while [ "$(stty size)" = "24 80" ]; do sleep 0.02; done
printf '\033_Ga=T,f=24,s=1,v=1,i=1,c=2,r=1,q=2;/wAA\033\\'
dd bs=1 count=1 of="$1" 2>/dev/null
cat >/dev/null"#;
    let mut server = Owned(
        Command::new(orbit)
            .arg("serve")
            .arg(&socket)
            .args(["--", "/bin/sh", "-c", payload, "payload"])
            .arg(&sentinel)
            .spawn()?,
    );
    wait(15, || {
        assert!(server.0.try_wait().unwrap().is_none());
        socket.exists().then_some(())
    })
    .ok_or("Orbit failed to publish the proof socket")?;
    let log = root.join("venus.log");
    let client = env::current_exe()?;
    #[cfg(target_os = "macos")]
    let id = format!("recovery-client.{}-{mode}", std::process::id());
    #[cfg(target_os = "macos")]
    let client = app_bundle::worker(root, &client, "rune_recovery_native-client", &id)?;
    let mut venus = Owned(
        Command::new(&client)
            .args(["--rows", "20"])
            .arg(&socket)
            .stdin(Stdio::piped())
            .stderr(fs::File::create(&log)?)
            .env("RUST_BACKTRACE", "1")
            .env("EON_VENUS_RECOVERY_PROOF_DIR", root)
            .env("EON_VENUS_RECOVERY_PROOF_WORKER", mode)
            .env("EON_VENUS_PRESENTATION_CONTROL", "stdin-focus-v2")
            .spawn()?,
    );
    #[cfg(target_os = "macos")]
    let mut opened = None;
    // The client's own log comes first in every failure below.
    let mut early = None;
    if mode != "exhaust" {
        let ready = if mode == "eof" {
            root.join("lost")
        } else {
            sentinel.clone()
        };
        let reached = wait(30, || {
            let exited = venus.0.try_wait().unwrap().map(Err);
            #[cfg(target_os = "macos")]
            if exited.is_none() {
                activate(&client, &mut opened);
            }
            exited.or_else(|| {
                fs::read(&ready)
                    .ok()
                    .filter(|b| !b.is_empty())
                    .map(|_| Ok(()))
            })
        });
        early = match reached {
            Some(Ok(())) => None,
            Some(Err(status)) => Some(format!("{mode} exited early ({status})")),
            None => Some(format!("{mode} timed out")),
        };
        drop(venus.0.stdin.take());
    }
    let status = wait(if mode == "exhaust" { 30 } else { 5 }, || {
        let exited = venus.0.try_wait().unwrap();
        #[cfg(target_os = "macos")]
        if exited.is_none() && mode == "exhaust" {
            activate(&client, &mut opened);
        }
        exited
    });
    let log = fs::read_to_string(log)?;
    eprint!("{log}");
    if let Some(early) = early {
        return Err(early.into());
    }
    let status = status.ok_or("client exit timed out")?;
    assert_eq!(status.code(), Some(i32::from(mode == "exhaust")));
    if mode == "exhaust" {
        assert_eq!(log.matches(", current draw").count(), 2);
        assert!(log.contains("lost 3 times; giving up"));
    }
    assert_eq!(
        fs::read(&sentinel).unwrap_or_default(),
        if mode == "recover" {
            b"R".as_slice()
        } else {
            b""
        }
    );
    assert!(
        server.0.try_wait()?.is_none(),
        "the Orbit terminal must stay alive"
    );
    eprintln!("rune-recovery-native: {mode} passed");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(root) = env::var_os("EON_VENUS_RECOVERY_PROOF_DIR") else {
        return Ok(());
    };
    if env::args_os().any(|arg| arg == "--list") {
        return Ok(());
    }
    if env::var_os("EON_VENUS_RECOVERY_PROOF_WORKER").is_some() {
        return yazelix_venus::run_rune_candidate();
    }
    let root = std::path::PathBuf::from(root);
    #[cfg(target_os = "linux")]
    if !std::path::PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default())
        .starts_with(&root)
    {
        return Err("the recovery probe requires a private Wayland runtime".into());
    }
    for (index, mode) in ["recover", "eof", "exhaust"].into_iter().enumerate() {
        run(&root.join(index.to_string()), mode)?;
    }
    Ok(())
}
