use super::*;
use crate::{
    generation::{Identity, NamespaceLock, generation_directory},
    supervisor::prepare_runtime,
    test_support::TempDir,
};
use std::{os::unix::net::UnixListener, process::Command};

const A: &str = "g1-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "g1-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn only_the_requesting_reservation_can_release_its_evidence() {
    for case in [
        "missing-directory",
        "missing-record",
        "foreign-record",
        "unknown-residue",
    ] {
        let root = TempDir::private();
        let runtime = generation_directory(&root, B);
        prepare_runtime(&runtime).unwrap();
        let endpoint = runtime.join("eon.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let cli = Reservation::try_new(&runtime, private_file::object(&endpoint).unwrap().unwrap())
            .unwrap();
        let record = runtime.join(RESERVATION);
        drop(listener);
        fs::remove_file(endpoint).unwrap();
        match case {
            "missing-directory" => fs::remove_dir_all(&runtime).unwrap(),
            "missing-record" => fs::remove_file(&record).unwrap(),
            "foreign-record" => {
                fs::remove_file(&record).unwrap();
                private_file::create(&record).unwrap();
            }
            "unknown-residue" => fs::write(runtime.join("unknown"), b"keep").unwrap(),
            _ => unreachable!(),
        }
        assert!(!cli.finish(), "{case}");
        assert_eq!(record.exists(), case == "foreign-record", "{case}");
    }
}

#[test]
fn build_lookup_does_not_lose_an_independent_sync_failure() {
    if let Some(root) = std::env::var_os("EON_TEST_STOP_LOOKUP_ROOT") {
        let failure = NamespaceLock::acquire(Path::new(&root))
            .unwrap()
            .require_available(B, A)
            .unwrap_err();
        assert!(
            failure.contains("already occupies another lifetime"),
            "{failure}"
        );
        return;
    }
    let root = TempDir::private();
    let runtime = generation_directory(&root, B);
    prepare_runtime(&runtime).unwrap();
    Identity::initial(B, B, None).publish(&runtime).unwrap();
    let lookup = || {
        NamespaceLock::acquire(&root)
            .unwrap()
            .require_available(B, A)
    };
    assert!(lookup().is_err(), "occupied build B");
    let archive = runtime.join(archive_name(1));
    private_file::publish(&archive, b"preserved").unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "generation::recovery_stop::tests::build_lookup_does_not_lose_an_independent_sync_failure", "--nocapture"])
        .env("EON_TEST_STOP_LOOKUP_ROOT",&root)
        .env("EON_TEST_STOP_FAIL_DIR_SYNC",&runtime)
        .output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(
        String::from_utf8_lossy(&result.stdout)
            .contains("injected generation directory sync failure")
            || String::from_utf8_lossy(&result.stderr)
                .contains("injected generation directory sync failure"),
        "{result:?}"
    );
    assert!(
        !runtime.join("identity").exists(),
        "fault occurs after metadata unlink"
    );
    let residue = runtime.join("unknown");
    fs::write(&residue, b"keep").unwrap();
    assert!(
        lookup().is_err(),
        "identity-less B with residue must remain occupied"
    );
    let unrelated = NamespaceLock::acquire(&root).unwrap().select(A).unwrap();
    assert!(unrelated.is_none(), "B residue must not occupy build A");
    fs::remove_file(residue).unwrap();
    lookup().unwrap();
    assert_eq!(fs::read(archive).unwrap(), b"preserved");
}
