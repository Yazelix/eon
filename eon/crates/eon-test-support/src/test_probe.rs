pub fn probe_guard<T>(test: &str, body: impl FnOnce() -> T) {
    if std::env::var_os("EON_TEST_GUARD_PROBE").is_some_and(|v| v == "1") {
        let _ = body();
    } else {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.envs([("EON_TEST_GUARD_PROBE", "1"), ("EON_TERMINAL", "1")]);
        let ok = c.args(["--exact", test, "--nocapture"]).output().unwrap();
        let no = c.env_remove("EON_TEST_SANDBOX").output().unwrap();
        assert!(ok.status.success() && !no.status.success());
        assert!(String::from_utf8_lossy(&no.stderr).contains("nix develop -c eon-test"));
    }
}
