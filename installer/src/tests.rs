use super::*;

fn archive(entries: &[(&str, tar::EntryType, &str)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, kind, link) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(*kind);
        header.set_mode(0o755);
        header.set_size(0);
        // Deliberately bypass the writer's path validation to exercise the reader.
        header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
        if !link.is_empty() {
            header.set_link_name(link).unwrap();
        }
        header.set_cksum();
        builder.append(&header, io::empty()).unwrap();
    }
    builder.into_inner().unwrap()
}

#[test]
fn extraction_rejects_escapes_and_special_files() {
    use tar::EntryType as T;
    let temp = tempfile::tempdir().unwrap();
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), "user data").unwrap();
    let cases = [
        vec![("../outside/keep", T::Regular, "")],
        vec![("/absolute", T::Regular, "")],
        vec![("other/entry", T::Regular, "")],
        vec![("root/device", T::Char, "")],
        vec![("root/pipe", T::Fifo, "")],
        vec![("root/link", T::Link, "../outside/keep")],
        vec![("root/link", T::Symlink, "../../outside")],
        vec![("root/nix/store/a/link", T::Symlink, "/nix/store/b/file")],
        vec![("root", T::Symlink, "file")],
        vec![
            ("root/duplicate", T::Regular, ""),
            ("root/duplicate", T::Regular, ""),
        ],
    ];
    for entries in cases {
        let destination = tempfile::tempdir_in(temp.path()).unwrap();
        assert!(
            extract(archive(&entries).as_slice(), destination.path(), "root").is_err(),
            "accepted {entries:?}"
        );
        assert_eq!(
            fs::read_to_string(outside.join("keep")).unwrap(),
            "user data"
        );
    }
    let destination = tempfile::tempdir_in(temp.path()).unwrap();
    fs::create_dir(destination.path().join("root")).unwrap();
    symlink(&outside, destination.path().join("root/link")).unwrap();
    assert!(
        extract(
            archive(&[("root/link/keep", T::Regular, "")]).as_slice(),
            destination.path(),
            "root"
        )
        .is_err()
    );
    assert_eq!(
        fs::read_to_string(outside.join("keep")).unwrap(),
        "user data"
    );
}

/// Runs `command` to write a file that a test then executes. Had this process
/// opened the file for writing, a child forked meanwhile by a parallel test
/// would inherit that descriptor, and exec would fail with ETXTBSY.
fn child_writes(command: &mut Command) {
    let status = command.stdin(Stdio::null()).status().unwrap();
    assert!(status.success(), "{status}");
}

fn fixture_script(path: &Path, body: &str) {
    let shell = Command::new("sh")
        .args(["-c", "command -v sh"])
        .output()
        .unwrap();
    assert!(shell.status.success());
    let shell = String::from_utf8(shell.stdout).unwrap();
    child_writes(
        Command::new("sh")
            .args(["-c", "printf '%s' \"$1\" > \"$0\""])
            .arg(path)
            .arg(format!("#!{}\n{body}", shell.trim())),
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn fixture_version(prefix: &Path, hash: &str) -> PathBuf {
    let root = prefix.join("versions").join(hash);
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(root.join("nix")).unwrap();
    child_writes(
        Command::new("cp")
            .arg(env::current_exe().unwrap())
            .arg(root.join("nix/eon")),
    );
    symlink("nix/eon", root.join("eon")).unwrap();
    fs::write(
        root.join(".eon-source"),
        format!("{MARKER}{hash}\nhttps://proof.invalid/rc/eon-0.1.21-x86_64-linux.tar.zst\n"),
    )
    .unwrap();
    root
}

#[test]
fn selection_and_removal_preserve_payloads_and_unrelated_files() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("space and apostrophe's prefix");
    let _lock = prefix_lock(&prefix, true).unwrap();
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let old = fixture_version(&prefix, &a);
    fixture_version(&prefix, &b);
    let inode = fs::metadata(&old).unwrap().ino();
    fs::write(temp.path().join("user-config"), "keep").unwrap();
    select(&prefix, &a, None, None).unwrap();
    select(&prefix, &b, None, None).unwrap();
    assert_eq!(selected(&prefix).unwrap().as_deref(), Some(b.as_str()));
    select(&prefix, &a, None, None).unwrap();
    assert_eq!(fs::metadata(&old).unwrap().ino(), inode);
    fs::remove_file(prefix.join("bin/eon")).unwrap();
    symlink("/unrelated/eon", prefix.join("bin/eon")).unwrap();
    remove(&prefix).unwrap();
    assert_eq!(
        fs::read_link(prefix.join("bin/eon")).unwrap(),
        Path::new("/unrelated/eon")
    );
    assert!(selected(&prefix).unwrap().is_none());
    assert!(version(&prefix, &a).is_ok() && version(&prefix, &b).is_ok());
    assert_eq!(
        fs::read_to_string(temp.path().join("user-config")).unwrap(),
        "keep"
    );
}

#[test]
fn failed_selection_and_locking_leave_current_usable() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("owned");
    assert!(prefix_lock(&prefix, false).is_err());
    assert!(!prefix.exists());
    let _lock = prefix_lock(&prefix, true).unwrap();
    assert!(prefix_lock(&prefix, false).is_err());
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    fixture_version(&prefix, &a);
    let bad = fixture_version(&prefix, &b);
    let receipt = fs::read(bad.join(".eon-source")).unwrap();
    select(&prefix, &a, None, None).unwrap();
    fs::write(bad.join("eon"), "invalid executable").unwrap();
    assert!(select(&prefix, &b, None, Some("https://proof.invalid/stable")).is_err());
    // A working executable is not an entrypoint unless it is the link into the tree.
    fs::remove_file(bad.join("eon")).unwrap();
    fs::copy(env::current_exe().unwrap(), bad.join("eon")).unwrap();
    assert!(select(&prefix, &b, None, Some("https://proof.invalid/stable")).is_err());
    assert_eq!(fs::read(bad.join(".eon-source")).unwrap(), receipt);
    assert_eq!(selected(&prefix).unwrap().as_deref(), Some(a.as_str()));
    fs::remove_file(prefix.join("bin/eon")).unwrap();
    fs::write(prefix.join("bin/eon"), "user command").unwrap();
    assert!(select(&prefix, &a, None, None).is_err());
    assert_eq!(selected(&prefix).unwrap().as_deref(), Some(a.as_str()));
    assert_eq!(
        fs::read_to_string(prefix.join("bin/eon")).unwrap(),
        "user command"
    );
    let unrelated = temp.path().join("unrelated");
    fs::create_dir(&unrelated).unwrap();
    fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        prefix_lock(&unrelated, true).unwrap_err().to_string(),
        "prefix is not owned by eon-install"
    );
    assert!(unrelated.read_dir().unwrap().next().is_none());
}

#[test]
fn checksums_reject_ambiguous_bindings_and_arguments_reject_invalid_requests() {
    let a = "a".repeat(64);
    assert_eq!(checksum(&format!("{a}  exact\n"), "exact").unwrap(), a);
    for text in [
        format!("{a}  other\n"),
        format!("{a}  exact\n{a}  exact\n"),
        format!("wrong  exact\n{a}  exact\n"),
    ] {
        assert!(checksum(&text, "exact").is_err());
    }
    for args in [
        vec!["remove", "unexpected"],
        vec!["rollback", "invalid", "--dry-run"],
        vec!["remove", "--prefix", "relative"],
        vec!["install", "http://host/a.tar.zst", "--signers", "keys"],
        vec![
            "install",
            "https://host/eon-0.1.21-x86_64-linux.tar.zst",
            "--signers",
            "relative",
        ],
    ] {
        assert!(options(args.into_iter().map(Into::into)).is_err());
    }
}

#[test]
fn missing_signer_refuses_before_download_or_prefix_creation() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("prefix");
    let mut invalid = vec![temp.path().join("missing"), temp.path().to_path_buf()];
    for (name, text) in [
        ("empty", ""),
        ("garbage", "garbage\n"),
        ("invalid-key", "eon-release ssh-ed25519 garbage\n"),
    ] {
        let signers = temp.path().join(name);
        fs::write(&signers, text).unwrap();
        invalid.push(signers);
    }
    if fs::metadata("/proc/self").unwrap().uid() != 0 {
        let signers = temp.path().join("unreadable");
        fs::write(&signers, "eon-release ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIBMTxGb8xY/l3DZByI/WsCKqDrCqpmbdbA+WnNoPkbdW test\n").unwrap();
        assert!(
            Command::new("ssh-keygen")
                .args(["-Y", "match-principals", "-I", "eon-release", "-f"])
                .arg(&signers)
                .status()
                .unwrap()
                .success()
        );
        fs::set_permissions(&signers, fs::Permissions::from_mode(0o000)).unwrap();
        invalid.push(signers);
    }
    for signers in invalid {
        let error = install(
            &prefix,
            "https://proof.invalid/eon-0.1.21-x86_64-linux.tar.zst",
            &signers,
            false,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("independently trusted"),
            "{error}"
        );
        assert!(!prefix.exists());
    }
    let error = options(
        [
            "install",
            "https://proof.invalid/eon-0.1.21-x86_64-linux.tar.zst",
        ]
        .into_iter()
        .map(Into::into),
    )
    .err()
    .unwrap();
    assert!(error.to_string().contains("--signers"), "{error}");
}

#[test]
fn curl_argv_enforces_the_shared_https_policy() {
    let command = download_command(
        "https://proof.invalid/eon-0.1.21-x86_64-linux.tar.zst",
        Path::new("/tmp/out"),
    );
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args.first().map(String::as_str), Some("--disable"));
    for flag in ["--globoff", "--tlsv1.2"] {
        assert!(args.iter().any(|arg| arg == flag), "{args:?}");
    }
    let pairs: Vec<_> = args
        .windows(2)
        .map(|window| (window[0].as_str(), window[1].as_str()))
        .collect();
    assert!(pairs.contains(&("--proto", "=https")), "{args:?}");
    assert!(pairs.contains(&("--proto-redir", "=https")), "{args:?}");
}

#[test]
fn extraction_preserves_relative_links_and_hardlinks() {
    use tar::EntryType as T;
    let temp = tempfile::tempdir().unwrap();
    let entries = [
        ("root", T::Directory, "ignored-link-name"),
        ("root/file", T::Regular, "../../ignored-link-name"),
        ("root/hard", T::Link, "root/file"),
        ("root/eon", T::Symlink, "nix/store/component/bin/eon"),
        ("root/nix/store/component/link", T::Symlink, "../other/file"),
    ];
    extract(archive(&entries).as_slice(), temp.path(), "root").unwrap();
    assert!(temp.path().join("root/file").is_file());
    assert!(temp.path().join("root/hard").is_file());
    assert_eq!(
        fs::read_link(temp.path().join("root/eon")).unwrap(),
        Path::new("nix/store/component/bin/eon")
    );
    assert_eq!(
        fs::read_link(temp.path().join("root/nix/store/component/link")).unwrap(),
        Path::new("../other/file")
    );
}

#[test]
fn smoke_timeout_stops_wrapper_and_child() {
    let root = tempfile::tempdir().unwrap();
    fixture_script(
        &root.path().join("eon"),
        "sleep 300 &\necho $! > \"$0.pid\"\nwait\n",
    );
    std::thread::scope(|scope| {
        let check = scope.spawn(|| smoke(root.path(), None));
        let receipt = root.path().join("eon.pid");
        let deadline = Instant::now() + Duration::from_secs(5);
        while fs::read_to_string(&receipt)
            .unwrap_or_default()
            .trim()
            .is_empty()
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let pid = fs::read_to_string(receipt).unwrap();
        let process = PathBuf::from("/proc").join(pid.trim());
        let start = fs::read_to_string(process.join("stat")).unwrap();
        let start = start
            .rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .nth(19)
            .unwrap();
        assert!(check.join().unwrap().is_err());
        let same_child = || {
            fs::read_to_string(process.join("stat")).is_ok_and(|stat| {
                stat.rsplit_once(')').unwrap().1.split_whitespace().nth(19) == Some(start)
            }) && fs::read_link(process.join("exe")).is_ok()
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        while same_child() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let leaked = same_child();
        if leaked {
            Command::new("sh")
                .args(["-c", "kill -KILL \"$1\"", "--", pid.trim()])
                .status()
                .unwrap();
        }
        assert!(!leaked, "timed-out preflight left its child running");
    });
}

#[test]
fn smoke_reads_the_version_without_waiting_for_inherited_stdout_to_close() {
    let root = tempfile::tempdir().unwrap();
    fixture_script(
        &root.path().join("eon"),
        "sleep 60 &\necho $! > \"$0.pid\"\nprintf 'eon 0.1.21 g1-test\\n'\n",
    );
    std::thread::scope(|scope| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let root_path = root.path();
        scope.spawn(move || sender.send(smoke(root_path, Some("0.1.21"))).unwrap());
        let result = receiver.recv_timeout(Duration::from_secs(5));
        let pid_file = root.path().join("eon.pid");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !pid_file.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let pid = fs::read_to_string(pid_file).unwrap();
        Command::new("sh")
            .args(["-c", "kill -KILL \"$1\"", "--", pid.trim()])
            .status()
            .unwrap();
        assert!(result.expect("inherited stdout kept smoke waiting").is_ok());
    });
}

#[test]
fn preflight_refusals_preserve_current() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("prefix");
    let _lock = prefix_lock(&prefix, true).unwrap();
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let current = fixture_version(&prefix, &a).join("nix/eon");
    fixture_script(&current, "printf 'eon 0.1.21 g1-test\\n'\n");
    select(&prefix, &a, Some("0.1.21"), None).unwrap();
    let target = fixture_version(&prefix, &b);
    let candidate = target.join("nix/eon");
    let receipt = fs::read(target.join(".eon-source")).unwrap();
    let cases = [
        ("printf 'eon 0.1.21 g1-test'\n", Some("0.1.21"), 11, true),
        ("printf 'eon'\n", Some("0.1.21"), 11, true),
        ("printf 'eon 0.1.21 g1-test'\n", None, 11, true),
        (
            "printf '%-1024s' 'eon 0.1.21 g1-test'\n",
            Some("0.1.21"),
            11,
            false,
        ),
        (
            "printf 'eon 0.1.21 g1-test\\n'\n",
            Some("0.1.22"),
            10,
            false,
        ),
    ];
    for (body, expected, expected_status, prompt) in cases {
        fixture_script(&candidate, body);
        let url = expected.map(|_| "https://proof.invalid/stable");
        let started = Instant::now();
        let result = select(&prefix, &b, expected, url);
        let elapsed = started.elapsed();
        if prompt {
            assert!(
                elapsed < Duration::from_secs(20),
                "{body:?} took {elapsed:?}"
            );
        }
        assert_eq!(
            selected(&prefix).unwrap().as_deref(),
            Some(a.as_str()),
            "{body:?}"
        );
        let error = result.unwrap_err();
        let status = error
            .get_ref()
            .unwrap()
            .downcast_ref::<Failure>()
            .unwrap()
            .status;
        assert_eq!(status, expected_status, "{body:?}: {error}");
        assert_eq!(fs::read(target.join(".eon-source")).unwrap(), receipt);
    }
}

#[test]
fn reinstall_refreshes_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("prefix");
    let _lock = prefix_lock(&prefix, true).unwrap();
    let hash = "a".repeat(64);
    let root = fixture_version(&prefix, &hash);
    let eon = root.join("nix/eon");
    fixture_script(&eon, "printf 'eon 0.1.21 g1-test\\n'\n");
    let before = fs::read(&eon).unwrap();
    let receipt = root.join(".eon-source");
    let prerelease = fs::read_to_string(&receipt).unwrap();
    let old = File::open(&receipt).unwrap();
    let url = "https://proof.invalid/v0.1.21/eon-0.1.21-x86_64-linux.tar.zst";
    select(&prefix, &hash, Some("0.1.21"), Some(url)).unwrap();
    let stable = format!("{MARKER}{hash}\n{url}\n");
    assert_eq!(fs::read_to_string(&receipt).unwrap(), stable);
    assert_eq!(io::read_to_string(old).unwrap(), prerelease);
    assert_eq!(fs::metadata(receipt).unwrap().mode() & 0o777, 0o600);
    assert_eq!(fs::read(eon).unwrap(), before);
}
