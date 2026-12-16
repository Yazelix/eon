use super::{
    tests::{ManualClock, T0, count_reads, expect_reads, quota_snapshot as snapshot, script},
    *,
};
use crate::test_support::{TempDir, wait_until};
use serde_json::json;
use std::os::unix::fs::{PermissionsExt, symlink};

fn report() -> Value {
    report_from(include_bytes!("../../testdata/agy-usage-1.4.1.json"))
}

/// A fixture without resets, which would expire against the wall-clock read completion.
fn report_from(fixture: &[u8]) -> Value {
    let mut value: Value = serde_json::from_slice(fixture).unwrap();
    for group in value["command"]["data"]["groups"].as_array_mut().unwrap() {
        for bucket in group["buckets"].as_array_mut().unwrap() {
            bucket.as_object_mut().unwrap().remove("reset_time");
        }
    }
    value
}

/// An agy that answers only the usage command: collection runs nothing else.
fn backend(root: &Path, name: &str, body: &str) -> PathBuf {
    let path = root.join(name);
    script(
        &path,
        &format!("[ \"$*\" = '-p /usage --output-format json' ] || exit 8\n{body}"),
    );
    path
}

fn good(root: &Path) -> PathBuf {
    backend(root, "agy", &format!("printf '%s' '{}'", report()))
}

/// A hang watchdog, not a performance bound: a fetch returns at the fake agy's exit, which a
/// loaded 10-core Mac took over 2 s to reach (eon-72uf5), so only a hung agy waits this long.
const HANG: Duration = Duration::from_secs(60);

fn wait(condition: impl Fn() -> bool) {
    wait_until("condition did not become true", HANG, condition);
}

fn widgets() -> Vec<String> {
    vec!["google_quota:Unreported group:7d".into()]
}

fn start_google(program: &Path, unit: Duration, store: Option<PathBuf>) -> Quotas {
    Quotas::start_with_google(
        Path::new("/absent/codexbar"),
        program,
        unit,
        store,
        &widgets(),
    )
}

fn start_google_on(clock: &Arc<ManualClock>, program: &Path, store: PathBuf) -> Quotas {
    Quotas::start_with_clock(
        Path::new("/absent/codexbar"),
        program,
        UNIT,
        Some(store),
        &widgets(),
        Clock::Manual(Arc::clone(clock)),
        false,
    )
}

#[test]
fn google_source_resolves_absolute_executables() {
    let dir = TempDir::new();
    let root = dir.canonicalize().unwrap();
    let absolute = root.join("bin");
    fs::create_dir(&absolute).unwrap();
    let program = good(&absolute);
    let path = std::env::join_paths([
        Path::new(""),
        Path::new("."),
        Path::new("planted"),
        &absolute,
    ])
    .unwrap();
    assert_eq!(google::resolve(Some(&path)), Ok(program.clone()));
    for path in [None, Some(std::ffi::OsStr::new(":.:relative"))] {
        assert_eq!(google::resolve(path), Err(Failure::Start));
    }
    fs::set_permissions(&program, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        google::resolve(Some(absolute.as_os_str())),
        Err(Failure::Start)
    );
    let (stopped, _stop) = std::io::pipe().unwrap();
    assert_eq!(
        google::fetch(&root.join("missing"), Duration::from_secs(1), &stopped),
        Err(Failure::Start)
    );
    let link = root.join("link");
    symlink(good(&root), &link).unwrap();
    assert_eq!(
        google::fetch(&link, HANG, &stopped).unwrap(),
        Some(report().to_string().into_bytes())
    );
}

#[test]
fn google_commands_use_private_cwd_and_sanitized_environment() {
    let root = TempDir::new();
    let seen = root.join("directories");
    let check = format!(
        "[ -z \"$(ls -A)\" ] && [ \"$(stat -c %a .)\" = 700 ] && [ -z \"${{EON_TERMINAL-}}${{EON_TAB-}}${{CLAUDE_CODE_MESSAGING_TOKEN-}}\" ] && ! read line || exit 8\npwd >> '{}'",
        seen.display()
    );
    let program = backend(
        &root,
        "agy",
        &format!("{check}\nprintf '%s' '{}'", report()),
    );
    let (stopped, _stop) = std::io::pipe().unwrap();
    assert!(google::fetch(&program, HANG, &stopped).unwrap().is_some());
    let directories = fs::read_to_string(&seen).unwrap();
    let paths = directories.lines().collect::<Vec<_>>();
    assert_eq!(paths.len(), 1);
    assert_ne!(Path::new(paths[0]), *root);
    assert!(!Path::new(paths[0]).exists());
    for args in [
        &["--version"][..],
        &["-p", "/usage", "--output-format", "json"][..],
    ] {
        let command = google::command(&program, &root, args);
        for name in [
            "EON_TERMINAL",
            "EON_TAB",
            "CLAUDE_CODE_MESSAGING_TOKEN",
            "CODEX_SESSION_ID",
        ] {
            assert!(
                command
                    .get_envs()
                    .any(|(key, value)| key == name && value.is_none()),
                "{name}"
            );
        }
    }
}

#[test]
fn google_worker_classifies_object_reports_and_nonzero_exits() {
    let root = TempDir::new();
    let (stopped, _stop) = std::io::pipe().unwrap();
    // The successful object is the red sentinel; every error case is independently checked.
    let program = good(&root);
    assert!(google::fetch(&program, HANG, &stopped).unwrap().is_some());
    for (index, (body, exit, expected)) in [
        (
            json!({"status":"ERROR"}).to_string(),
            3,
            Failure::ProviderError,
        ),
        (report().to_string(), 3, Failure::ExitStatus),
        ("[]".into(), 3, Failure::ExitStatus),
        ("not json".into(), 3, Failure::ExitStatus),
        (
            json!({"status":"ERROR"}).to_string(),
            0,
            Failure::ProviderError,
        ),
        ("[]".into(), 0, Failure::Malformed),
        ("not json".into(), 0, Failure::Malformed),
        (
            {
                let mut r = report();
                r["command"]["name"] = json!("inference");
                r.to_string()
            },
            0,
            Failure::ProviderError,
        ),
        (
            {
                let mut r = report();
                r["num_turns"] = json!(1);
                r.to_string()
            },
            0,
            Failure::ProviderError,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let program = backend(
            &root,
            &format!("case-{index}"),
            &format!("printf '%s' '{body}'; exit {exit}"),
        );
        let fetched = google::fetch(&program, HANG, &stopped).and_then(|bytes| {
            google::normalize(&bytes.unwrap(), epoch_seconds().unwrap()).map(|_| ())
        });
        assert_eq!(fetched, Err(expected), "case {index}");
    }
}

#[test]
fn google_read_bounds_cover_the_usage_command() {
    let root = TempDir::new();
    let (stopped, _stop) = std::io::pipe().unwrap();
    // Real processes can reach either bound first; the fetch unit pins the byte limit.
    let bounded_errors = &[Failure::Deadline, Failure::OutputLimit][..];
    for (name, body, expected) in [
        ("slow-usage", "sleep 2", &[Failure::Deadline][..]),
        (
            "flood-usage",
            "while :; do printf '%01024d' 0; done",
            bounded_errors,
        ),
    ] {
        let program = backend(&root, name, body);
        let fetched = google::fetch(&program, Duration::from_millis(250), &stopped)
            .map(|bytes| bytes.map(|bytes| bytes.len()));
        assert!(
            fetched
                .as_ref()
                .is_err_and(|failure| expected.contains(failure)),
            "{name}: expected {expected:?}, got {fetched:?}"
        );
    }
}

#[test]
fn agy_reports_reach_the_session_whatever_the_version() {
    let root = TempDir::new();
    let asked = root.join("asked-version");
    let broken = root.join("broken");
    let v1_5_17 = report_from(include_bytes!("../../testdata/agy-usage-1.5.17.json"));
    let mut missing = v1_5_17.clone();
    missing["usage"]
        .as_object_mut()
        .unwrap()
        .remove("total_tokens");
    // Each agy would print its version if asked; collection must not ask.
    for (version, report, windows) in [
        ("1.4.1", report(), 4),
        (
            "1.5.6",
            report_from(include_bytes!("../../testdata/agy-usage-1.5.6.json")),
            5,
        ),
        ("1.5.17", v1_5_17.clone(), 4),
        ("2.0.0", v1_5_17.clone(), 4),
        ("nightly", v1_5_17.clone(), 4),
    ] {
        let program = root.join(version);
        script(
            &program,
            &format!(
                "if [ \"$1\" = --version ]; then : > '{}'; printf '{version}\\n'; exit; fi\n[ \"$*\" = '-p /usage --output-format json' ] || exit 8\nif [ -e '{}' ]; then printf '%s' '{missing}'; else printf '%s' '{report}'; fi",
                asked.display(),
                broken.display(),
            ),
        );
        let store = root.join(format!("{version}-quota"));
        let quotas = start_google(&program, Duration::from_millis(1), Some(store.clone()));
        wait(|| snapshot(&quotas).google_quota.is_some());
        let read = snapshot(&quotas);
        assert_eq!(read.google_quota_failure, None, "{version}");
        let first = read.google_quota.unwrap().windows;
        assert_eq!(first.len(), windows, "{version}");
        if version == "nightly" {
            // A report missing a required field fails; the last good reading stays.
            fs::write(&broken, "").unwrap();
            wait(|| snapshot(&quotas).google_quota_failure.is_some());
            let failed = snapshot(&quotas);
            assert_eq!(
                failed.google_quota_failure.unwrap().reason,
                Failure::Malformed
            );
            assert_eq!(failed.google_quota.unwrap().windows, first);
            let stored = load(
                &store.join("google.json"),
                "google",
                epoch_seconds().unwrap(),
            )
            .unwrap();
            assert_eq!(stored.windows, first);
        }
        drop(quotas);
    }
    assert!(!asked.exists(), "collection ran agy --version");
}

#[test]
fn google_collection_projects_all_groups_independently_of_selection() {
    let root = TempDir::new();
    let program = good(&root);
    let quotas = start_google(&program, Duration::from_secs(1), None);
    wait(|| snapshot(&quotas).google_quota.is_some());
    let snapshot = snapshot(&quotas);
    assert!(snapshot.codex_quota.is_none() && snapshot.claude_quota.is_none());
    assert!(quotas.codex.worker.is_none() && quotas.claude.worker.is_none());
    assert_eq!(snapshot.google_quota.as_ref().unwrap().windows.len(), 4);
    let json = crate::workspace::json_text(&crate::workspace::json(&snapshot));
    let json = serde_json::from_str::<serde_json::Value>(&json).unwrap();
    assert_eq!(json["google_quota"]["windows"].as_array().unwrap().len(), 4);
    assert_eq!(
        json["google_quota"]["observed_at"],
        snapshot.google_quota.unwrap().observed_at * 1000
    );
    drop(quotas);
}

#[test]
fn google_success_missing_and_failure_keep_distinct_state() {
    let root = TempDir::new();
    let mode = root.join("mode");
    let program = backend(
        &root,
        "agy",
        &format!(
            "case $(cat '{}') in good) printf '%s' '{}';; empty) printf '%s' '{}';; *) printf '%s' '{{\"status\":\"ERROR\"}}'; exit 3;; esac",
            mode.display(),
            report(),
            {
                let mut r = report();
                r["command"]["data"]["groups"] = json!([]);
                r
            }
        ),
    );
    let store = root.join("quota");
    fs::write(&mode, "good").unwrap();
    let quotas = start_google(&program, Duration::from_millis(1), Some(store.clone()));
    wait(|| snapshot(&quotas).google_quota.is_some());
    let retained = fs::read(store.join("google.json")).unwrap();
    fs::write(&mode, "error").unwrap();
    wait(|| snapshot(&quotas).google_quota_failure.is_some());
    assert_eq!(
        snapshot(&quotas).google_quota_failure.unwrap().reason,
        Failure::ProviderError
    );
    assert!(snapshot(&quotas).google_quota.is_some());
    assert_eq!(fs::read(store.join("google.json")).unwrap(), retained);
    fs::write(&mode, "empty").unwrap();
    wait(|| snapshot(&quotas).google_quota_failure.is_none());
    assert!(snapshot(&quotas).google_quota.is_none());
    assert!(!store.join("google.json").exists());
    drop(quotas);
}

#[test]
fn google_cache_restart_ages_and_validates_each_window() {
    let root = TempDir::new();
    let store = root.join("quota");
    let program = good(&root);
    let quotas = start_google(&program, Duration::from_secs(1), Some(store.clone()));
    wait(|| snapshot(&quotas).google_quota.is_some());
    drop(quotas);
    let path = store.join("google.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let quotas = start_google(
        &root.join("absent"),
        Duration::from_secs(1),
        Some(store.clone()),
    );
    wait(|| snapshot(&quotas).google_quota.is_some());
    drop(quotas);
    let now = epoch_seconds().unwrap();
    let stored = load(&path, "google", now).unwrap();
    assert_eq!(
        present_at(stored.clone(), now + STALE_AFTER + 1)
            .unwrap()
            .state,
        CodexQuotaState::Stale
    );
    assert!(present_at(stored.clone(), now + EXPIRE_AFTER + 1).is_none());
    let valid_at = stored.observed_at;
    assert_eq!(
        present_at(stored.clone(), valid_at + STALE_AFTER)
            .unwrap()
            .state,
        CodexQuotaState::Fresh
    );
    assert!(present_at(stored.clone(), valid_at + EXPIRE_AFTER).is_some());
    let mut resets = stored.clone();
    resets.windows.truncate(1);
    resets.windows[0].resets_at = Some(valid_at + 20);
    assert!(present_at(resets.clone(), valid_at + 19).is_some());
    assert!(present_at(resets, valid_at + 20).is_none());
    let mut bads = vec![];
    for (key, value) in [
        ("version", json!(2)),
        ("observed_at", json!(now + 1)),
        ("observed_at", json!(0)),
        ("windows", json!([])),
        ("identity", json!("forbidden")),
    ] {
        let mut bad = original.clone();
        bad[key] = value;
        bads.push(bad);
    }
    for (key, value) in [
        ("scope", Value::Null),
        ("scope", json!("")),
        ("scope", json!("a\nb")),
        ("scope", json!("x".repeat(33))),
        ("duration_minutes", json!(60)),
        ("remaining_percent", json!(101)),
        ("resets_at", json!(valid_at)),
    ] {
        let mut bad = original.clone();
        bad["windows"][0][key] = value;
        bads.push(bad);
    }
    let mut duplicate = original.clone();
    duplicate["windows"] = json!([original["windows"][0], original["windows"][0]]);
    bads.push(duplicate);
    let mut excessive = original.clone();
    excessive["windows"] = json!(
        (0..7)
            .map(|i| {
                let mut w = original["windows"][0].clone();
                w["scope"] = json!(format!("group-{i}"));
                w
            })
            .collect::<Vec<_>>()
    );
    bads.push(excessive);
    for bad in bads {
        fs::write(&path, bad.to_string()).unwrap();
        assert!(load(&path, "google", now).is_none(), "{bad}");
    }
    for bytes in [b"not json".to_vec(), vec![b' '; MAX_BYTES + 1]] {
        fs::write(&path, bytes).unwrap();
        assert!(load(&path, "google", now).is_none());
    }
}

#[test]
fn google_cache_replacement_is_private_and_atomic() {
    let root = TempDir::new();
    let path = root.join("quota/google.json");
    let reading = google::normalize(report().to_string().as_bytes(), epoch_seconds().unwrap())
        .unwrap()
        .unwrap();
    let reading = CodexQuota {
        state: CodexQuotaState::Fresh,
        observed_at: reading.observed_at,
        windows: reading.windows,
    };
    save(&path, Some(&reading));
    assert!(load(&path, "google", epoch_seconds().unwrap()).is_some());
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let original = fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&original).contains("account"));
    save(&path, Some(&reading));
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o500)).unwrap();
    let mut replacement = reading.clone();
    replacement.windows[0].remaining_percent = 1;
    save(&path, Some(&replacement));
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
    save(&path, None);
    assert!(!path.exists());
}

#[test]
fn google_unlisting_cancels_without_erasing_last_good() {
    let root = TempDir::new();
    let store = root.join("quota");
    let program = good(&root);
    let mut quotas = start_google(&program, Duration::from_secs(1), Some(store.clone()));
    wait(|| snapshot(&quotas).google_quota.is_some());
    let retained = fs::read(store.join("google.json")).unwrap();
    quotas.show(&[]);
    assert!(snapshot(&quotas).google_quota.is_none());
    assert!(snapshot(&quotas).google_quota_failure.is_none());
    assert_eq!(fs::read(store.join("google.json")).unwrap(), retained);
    for widget in ["google_quota", "google_quota::5h", "google_quota:bad:1h"] {
        quotas.show(&[widget.into()]);
        assert!(snapshot(&quotas).google_quota.is_none());
    }
    quotas.show(&widgets());
    wait(|| snapshot(&quotas).google_quota.is_some());
    drop(quotas);
}

#[test]
fn google_supervisors_share_schedule_and_backoff() {
    let root = TempDir::private();
    let log = root.join("reads");
    let mode = root.join("mode");
    fs::write(&mode, "good").unwrap();
    let program = backend(
        &root,
        "agy",
        &format!(
            "echo x >> '{log}'; if [ \"$(cat '{mode}')\" = error ]; then printf '%s' '{{\"status\":\"ERROR\"}}'; exit 3; fi; printf '%s' '{report}'",
            mode = mode.display(),
            log = log.display(),
            report = report()
        ),
    );
    let store = root.join("quota");
    let clock = ManualClock::starting_at(T0);
    let supervisors = (0..2)
        .map(|_| start_google_on(&clock, &program, store.clone()))
        .collect::<Vec<_>>();
    let reads = || count_reads(&log);
    let path = store.join("google.schedule");
    let schedule = || serde_json::from_slice::<Schedule>(&fs::read(&path).unwrap()).unwrap();
    expect_reads(&clock, &reads, &[(0, 1), (10, 1)]);
    assert!(
        supervisors
            .iter()
            .all(|q| snapshot(q).google_quota.is_some())
    );
    expect_reads(&clock, &reads, &[(299, 1), (300, 2)]);

    fs::write(&mode, "error").unwrap();
    for (failures, before, due) in [
        (1, 599, 600),
        (2, 899, 960),
        (3, 2759, 2760),
        (4, 6359, 6360),
    ] {
        let before_count = failures as usize + 1;
        expect_reads(
            &clock,
            &reads,
            &[(before, before_count), (due, before_count + 1)],
        );
        let scheduled = schedule();
        assert_eq!(scheduled.failures, failures);
        assert_eq!(scheduled.failure.unwrap().reason, Failure::ProviderError);
        if failures == 1 {
            // A peer may have seen only the reservation at 600 s.
            expect_reads(&clock, &reads, &[(610, 3)]);
            assert!(supervisors.iter().all(|q| {
                let observed = snapshot(q);
                observed.google_quota.is_some()
                    && observed
                        .google_quota_failure
                        .is_some_and(|f| f.reason == Failure::ProviderError)
            }));
        }
    }

    fs::write(&mode, "good").unwrap();
    expect_reads(&clock, &reads, &[(13559, 6), (13560, 7), (13570, 7)]);
    let recovered = schedule();
    assert_eq!(recovered.failures, 0);
    assert!(recovered.failure.is_none());
    assert!(supervisors.iter().all(|q| {
        let observed = snapshot(q);
        observed.google_quota_failure.is_none() && observed.google_quota.is_some()
    }));
    expect_reads(&clock, &reads, &[(13859, 7), (13860, 8)]);
    assert!(!store.join("claude.schedule").exists());
}

#[test]
fn google_schedule_fallback_preserves_local_spacing() {
    let root = TempDir::new();
    let log = root.join("reads");
    let blocked = root.join("blocked");
    fs::write(&blocked, "file").unwrap();
    let program = backend(
        &root,
        "agy",
        &format!(
            "echo x >> '{}'; printf '%s' '{{\"status\":\"ERROR\"}}'; exit 3",
            log.display()
        ),
    );
    let clock = ManualClock::starting_at(T0);
    let mut quotas = start_google_on(&clock, &program, blocked);
    let reads = || count_reads(&log);
    expect_reads(&clock, &reads, &[(0, 1)]);
    assert_eq!(
        snapshot(&quotas).google_quota_failure.unwrap().reason,
        Failure::ProviderError
    );
    quotas.show(&[]);
    quotas.show(&widgets());
    expect_reads(
        &clock,
        &reads,
        &[(0, 1), (299, 1), (360, 2), (2159, 2), (2160, 3)],
    );
    drop(quotas);
    let program = backend(
        &root,
        "success",
        &format!("echo x >> '{}'; printf '%s' '{}'", log.display(), report()),
    );
    let assert_immediate = |store, expected| {
        let quotas = start_google_on(&clock, &program, store);
        clock.settle();
        assert_eq!(reads(), expected);
        assert!(snapshot(&quotas).google_quota.is_some());
    };
    for (index, invalid) in [
        "not json".to_owned(),
        json!({"version":2,"next_at":0,"failures":0,"failure":null}).to_string(),
        json!({"version":1,"next_at":u64::MAX,"failures":0,"failure":null}).to_string(),
    ]
    .into_iter()
    .enumerate()
    {
        let store = root.join(format!("invalid-{index}"));
        fs::create_dir(&store).unwrap();
        fs::write(store.join("google.schedule"), invalid).unwrap();
        assert_immediate(store, index + 4);
    }
    let store = root.join("locked");
    let _lock = open_schedule(&store.join("google.schedule"), true).unwrap();
    assert_immediate(store, 7);
}

#[test]
fn google_unlisting_cancels_the_usage_command() {
    let root = TempDir::new();
    let started = root.join("started");
    let directory = root.join("directory");
    let pid = root.join("pid");
    let slow = format!(
        "pwd > '{}'; sleep 120 & echo $! > '{}'; touch '{}'; wait",
        directory.display(),
        pid.display(),
        started.display()
    );
    let program = backend(&root, "agy", &slow);
    let mut quotas = start_google(&program, Duration::from_secs(1), None);
    wait(|| started.exists());
    let cwd = fs::read_to_string(&directory).unwrap();
    let descendant: u32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    let failure = Arc::clone(&quotas.google.worker.as_ref().unwrap().failure);
    let began = Instant::now();
    quotas.show(&[]);
    assert!(began.elapsed() < Duration::from_secs(15));
    assert!(!Path::new(cwd.trim()).exists());
    // A killed descendant can briefly remain a zombie under the sandbox's init.
    wait(|| {
        crate::platform::process(descendant)
            .is_ok_and(|process| process.is_none_or(|process| process.ended))
    });
    assert!(
        failure.lock().unwrap().is_none(),
        "the read was not cancelled"
    );
    assert!(snapshot(&quotas).google_quota.is_none());
    assert!(snapshot(&quotas).google_quota_failure.is_none());
}
