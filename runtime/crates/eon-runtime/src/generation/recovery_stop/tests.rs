use super::*;
use crate::{
    generation::{NamespaceLock, generation_directory},
    supervisor::prepare_runtime,
    test_support::TempDir,
};
use std::{
    os::unix::{fs::symlink, net::UnixListener},
    process::Command,
};

const A: &str = "g1-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "g1-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn only_the_requesting_reservation_can_release_its_evidence() {
    for case in [
        "clear",
        "archive",
        "missing-directory",
        "missing-record",
        "foreign-record",
        "unconfirmed",
        "wrong-byte",
        "extra-byte",
        "foreign-identity",
        "unknown-residue",
        "stale-confirmation",
    ] {
        let root = TempDir::private();
        let runtime = generation_directory(&root, B);
        prepare_runtime(&runtime).unwrap();
        let identity = Identity::initial(B, A, None);
        identity.publish(&runtime).unwrap();
        let record = runtime.join(RESERVATION);
        let endpoint = runtime.join("eon.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        if case == "stale-confirmation" {
            private_file::publish(&record, &[1]).unwrap();
        }
        let cli = Reservation::try_new(&runtime, private_file::object(&endpoint).unwrap().unwrap())
            .unwrap();
        assert_eq!(fs::read(&record).unwrap(), b"", "{case}");
        drop(listener);
        fs::remove_file(endpoint).unwrap();

        if case == "archive" {
            private_file::publish(&runtime.join(archive_name(1)), b"preserved").unwrap();
        }
        if !matches!(case, "unconfirmed" | "stale-confirmation") {
            let _lifecycle = lock_supervisor_lifecycle(&supervisor_lock_path(&root, B)).unwrap();
            clear(&runtime, [None, None]).unwrap();
            assert_eq!(fs::read(&record).unwrap(), [1], "{case}");
            assert_eq!(Identity::read(&runtime).unwrap(), Some(identity.clone()));
        }
        match case {
            "missing-directory" => fs::remove_dir_all(&runtime).unwrap(),
            "missing-record" => fs::remove_file(&record).unwrap(),
            "foreign-record" => private_file::publish(&record, &[1]).unwrap(),
            "wrong-byte" => assert_eq!(cli.lock.write_at(&[2], 0).unwrap(), 1),
            "extra-byte" => assert_eq!(cli.lock.write_at(&[1, 0], 0).unwrap(), 2),
            "foreign-identity" => identity.publish(&runtime).unwrap(),
            "unknown-residue" => fs::write(runtime.join("unknown"), b"keep").unwrap(),
            _ => {}
        }
        let cleared = matches!(case, "clear" | "archive");
        assert_eq!(cli.finish(), cleared, "{case}");
        assert_eq!(record.exists(), case == "foreign-record", "{case}");
        assert_eq!(
            runtime.join("identity").exists(),
            !cleared && case != "missing-directory",
            "{case}",
        );
        match case {
            "clear" => assert!(!runtime.exists()),
            "archive" => assert_eq!(
                fs::read(runtime.join(archive_name(1))).unwrap(),
                b"preserved"
            ),
            "foreign-record" => assert_eq!(fs::read(record).unwrap(), [1]),
            "unknown-residue" => assert_eq!(fs::read(runtime.join("unknown")).unwrap(), b"keep"),
            _ => {}
        }
    }
}

#[test]
fn independent_cleanup_reports_sync_failure_and_releases_identity_last() {
    if let Some(root) = std::env::var_os("EON_TEST_STOP_CLEANUP_ROOT") {
        let root = Path::new(&root);
        let _lifecycle = lock_supervisor_lifecycle(&supervisor_lock_path(root, B)).unwrap();
        let failure = super::super::cleanup_metadata(&generation_directory(root, B)).unwrap_err();
        let expected = if std::env::var_os("EON_TEST_STOP_FAIL_UNLINK_EON").is_some() {
            "injected eon launcher unlink failure"
        } else {
            "injected generation directory sync failure"
        };
        assert!(failure.contains(expected), "{failure}");
        return;
    }
    let root = TempDir::private();
    let runtime = generation_directory(&root, B);
    prepare_runtime(&runtime).unwrap();
    Identity::initial(B, B, None).publish(&runtime).unwrap();
    symlink("/bin/eon", runtime.join("eon")).unwrap();
    let archive = runtime.join(archive_name(1));
    private_file::publish(&archive, b"preserved").unwrap();

    let lookup = || {
        NamespaceLock::acquire(crate::generation::Namespace::standalone(&root))
            .unwrap()
            .select(B)
            .unwrap()
    };
    assert_eq!(lookup().as_deref(), Some(B));
    let inject = |fault| {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "generation::recovery_stop::tests::independent_cleanup_reports_sync_failure_and_releases_identity_last",
            ])
            .env("EON_TEST_STOP_CLEANUP_ROOT", &root)
            .env(fault, &runtime)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    inject("EON_TEST_STOP_FAIL_UNLINK_EON");
    assert_eq!(
        lookup().as_deref(),
        Some(B),
        "identity retained on launcher failure"
    );
    assert!(runtime.join("eon").is_symlink());
    inject("EON_TEST_STOP_FAIL_DIR_SYNC");
    assert!(
        !runtime.join("identity").exists(),
        "sync runs after metadata unlink"
    );
    assert!(
        !runtime.join("eon").is_symlink(),
        "retry removed the launcher"
    );
    assert_eq!(lookup(), None, "archive-only lifetime named B");

    let residue = runtime.join("unknown");
    fs::write(&residue, b"keep").unwrap();
    assert_eq!(lookup(), None, "unknown residue does not identify a build");
    let _lifecycle = lock_supervisor_lifecycle(&supervisor_lock_path(&root, B)).unwrap();
    let cleanup = || super::super::cleanup_metadata(&runtime);
    assert!(cleanup().unwrap_err().contains("unknown"));
    assert_eq!(fs::read(&residue).unwrap(), b"keep");
    fs::remove_file(residue).unwrap();
    cleanup().unwrap();
    assert_eq!(fs::read(archive).unwrap(), b"preserved");
}
