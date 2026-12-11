use super::{
    diagnostics::DiagnosticLog,
    generation::{
        Namespace, RUNNING_PROBE_TIMEOUT, SHORT_PARENT, SupervisorInventory, live_supervisors,
        private_directory_exists,
    },
    supervisor::supervisor_lock_path,
    windows::{canonical_window_id, valid_window_id},
};
use eon_workspace_protocol::v52::{
    MAX_RUNNING_WINDOWS, RunningWindows, Snapshot, WindowEntry, WindowState,
};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant, SystemTime},
};

const REFRESH: Duration = Duration::from_secs(1);
const MAX_WINDOWS: usize = 256;

fn window_roots(base: &Path, log: Option<&DiagnosticLog>) -> Result<(Vec<PathBuf>, bool), String> {
    let mut roots = vec![base.to_path_buf()];
    if !private_directory_exists(base, "runtime directory")? {
        return Ok((roots, false));
    }
    let parent = base.join("w");
    if !private_directory_exists(&parent, "window directory")? {
        return Ok((roots, false));
    }
    let entries = fs::read_dir(&parent)
        .map_err(|error| format!("cannot list {}: {error}", parent.display()))?;
    let mut limited = false;
    for (index, entry) in entries.enumerate() {
        if index == MAX_WINDOWS {
            limited = true;
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                if let Some(log) = log {
                    log.note_once(&format!("skipping unreadable Eon window entry: {error}"));
                }
                continue;
            }
        };
        if entry.file_name().to_str().is_some_and(valid_window_id) {
            match private_directory_exists(&entry.path(), "window directory") {
                Ok(true) => roots.push(entry.path()),
                Ok(false) => {}
                Err(error) => {
                    if let Some(log) = log {
                        log.note_once(&format!("skipping unsafe Eon window entry: {error}"));
                    }
                }
            }
        }
    }
    roots[1..].sort();
    Ok((roots, limited))
}

/// An inspection never creates, protects or removes a lifecycle lock.
pub(super) fn supervisor_held(path: &Path) -> Result<bool, String> {
    use crate::private_file::{Access, PrivateLock};
    match PrivateLock::acquire(path, Access::Read, false, Instant::now()) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(true),
        Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fingerprint {
    directories: Vec<DirectoryStamp>,
    locks: Vec<(PathBuf, Option<bool>)>,
    limited: bool,
}

type DirectoryStamp = (PathBuf, Option<(u32, u32, SystemTime)>);

impl Fingerprint {
    pub(super) fn read(
        base: &Path,
        peers: &[(PathBuf, String, PathBuf)],
        rejected: &[PathBuf],
        previous: Option<&Self>,
    ) -> Result<Self, String> {
        let (_, mut fingerprint) = Self::read_roots(base, None)?;
        fingerprint.read_peers(base, peers, rejected, previous)?;
        Ok(fingerprint)
    }

    pub(super) fn read_roots(
        base: &Path,
        log: Option<&DiagnosticLog>,
    ) -> Result<(Vec<PathBuf>, Self), String> {
        let (roots, limited) = window_roots(base, log)?;
        let directories = std::iter::once(base.join("w"))
            .chain(roots.iter().map(|root| root.join("generations")))
            .chain(roots.iter().skip(1).map(|root| root.join(SHORT_PARENT)))
            .map(Self::directory_stamp)
            .collect::<Result<_, _>>()?;
        let fingerprint = Self {
            directories,
            locks: Vec::new(),
            limited,
        };
        Ok((roots, fingerprint))
    }

    pub(super) fn read_peers(
        &mut self,
        base: &Path,
        peers: &[(PathBuf, String, PathBuf)],
        rejected: &[PathBuf],
        previous: Option<&Self>,
    ) -> Result<(), String> {
        for path in peers.iter().map(|(_, _, path)| path).chain(rejected) {
            self.directories.push(Self::directory_stamp(path.clone())?);
        }
        if previous.is_some_and(|previous| {
            previous.directories != self.directories
                || (!peers.is_empty() && previous.locks.is_empty())
        }) {
            return Ok(());
        }
        for (root, generation, directory) in peers {
            let namespace = Namespace { base, root };
            if namespace.window().is_some() && !namespace.admits_lifetime(directory) {
                continue;
            }
            let lock = supervisor_lock_path(root, generation);
            let held = supervisor_held(&lock).ok();
            self.locks.push((lock, held));
        }
        Ok(())
    }

    fn directory_stamp(path: PathBuf) -> Result<DirectoryStamp, String> {
        let stamp = match fs::symlink_metadata(&path) {
            Ok(metadata) => Some((
                metadata.mode(),
                metadata.uid(),
                metadata.modified().map_err(|error| error.to_string())?,
            )),
            Err(_) => None,
        };
        Ok((path, stamp))
    }
}

#[derive(Default)]
struct Cache {
    inventory: Option<SupervisorInventory>,
    fingerprint: Option<Fingerprint>,
}

fn complete_scan(
    cache: &Mutex<Cache>,
    log: &DiagnosticLog,
    result: Result<(SupervisorInventory, Fingerprint), String>,
) {
    match result {
        Ok((inventory, fingerprint)) => {
            *cache.lock().unwrap_or_else(|p| p.into_inner()) = Cache {
                inventory: Some(inventory),
                fingerprint: Some(fingerprint),
            }
        }
        Err(error) => {
            cache.lock().unwrap_or_else(|p| p.into_inner()).fingerprint = None;
            log.note_once(&format!("cannot refresh running Eon windows: {error}"));
        }
    }
}

/// How text for a person names a running window: its EON-C23 name, else its
/// typed window ID.
pub(super) fn window_label(entry: &WindowEntry) -> String {
    entry
        .name
        .clone()
        .unwrap_or_else(|| canonical_window_id(entry.window.as_deref(), &entry.generation))
}

pub(super) fn running_notice(others: &[WindowEntry], omitted: u16) -> Option<String> {
    let count = others.len() + usize::from(omitted);
    if count == 0 {
        return None;
    }
    let mut labels = others
        .iter()
        .take(3)
        .map(|entry| match (&entry.name, entry.state) {
            (Some(name), _) => {
                let mut chars = name.chars();
                let mut label: String = chars.by_ref().take(24).collect();
                if chars.next().is_some() {
                    label.push('…');
                }
                label
            }
            (None, WindowState::Incompatible) => "another Eon build".into(),
            (None, WindowState::Unreachable) => "not answering".into(),
            (None, _) => window_label(entry),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let more = count - others.len().min(3);
    if more != 0 {
        if !labels.is_empty() {
            labels.push(' ');
        }
        labels.push_str(&format!("and {more} more"));
    }
    let windows = if count == 1 {
        "window is"
    } else {
        "windows are"
    };
    Some(format!(
        "{count} other Eon {windows} still running:\n{labels}\nSee them or quit one: Window menu (Eon icon, top left)\nCLI: eon window ls · eon window stop ID"
    ))
}

pub(super) struct Running {
    base: PathBuf,
    runtime: PathBuf,
    next: Instant,
    last_tick: Instant,
    published: Option<(String, u16)>,
    sender: mpsc::SyncSender<Arc<()>>,
    scans: Arc<()>,
    cache: Arc<Mutex<Cache>>,
    log: Arc<DiagnosticLog>,
}

impl Running {
    pub(super) fn start(
        base: PathBuf,
        runtime: &Path,
        generation: &str,
        log: Arc<DiagnosticLog>,
    ) -> Result<Self, String> {
        #[cfg(test)]
        {
            tests::STARTS.with(|starts| starts.set(starts.get() + 1));
            if tests::FAIL_NEXT_START.with(|fail| fail.replace(false)) {
                return Err("injected running window worker failure".into());
            }
        }
        let cache = Arc::new(Mutex::new(Cache {
            inventory: None,
            fingerprint: Fingerprint::read(&base, &[], &[], None).ok(),
        }));
        let (sender, receiver) = mpsc::sync_channel(1);
        let result = Arc::clone(&cache);
        let scan_base = base.clone();
        let scan_root = runtime
            .parent()
            .and_then(Path::parent)
            .expect("generation runtime has a root")
            .to_path_buf();
        let scan_generation = generation.to_owned();
        let scan_log = Arc::clone(&log);
        thread::Builder::new()
            .name("eon-running-windows".into())
            .spawn(move || {
                while let Ok(scan) = receiver.recv() {
                    complete_scan(
                        &result,
                        &scan_log,
                        live_supervisors(&scan_base, &scan_root, &scan_generation, &scan_log),
                    );
                    drop(scan);
                }
            })
            .map_err(|error| format!("cannot start running Eon window worker: {error}"))?;
        let running = Self {
            base,
            runtime: runtime.to_path_buf(),
            next: Instant::now() + REFRESH,
            last_tick: Instant::now(),
            published: None,
            sender,
            scans: Arc::default(),
            cache,
            log,
        };
        let _ = running.sender.try_send(Arc::clone(&running.scans));
        Ok(running)
    }

    pub(super) fn tick(&mut self, now: Instant, metadata: impl FnOnce() -> (String, u16)) {
        let resumed = now.saturating_duration_since(self.last_tick) >= RUNNING_PROBE_TIMEOUT;
        self.last_tick = now;
        if now < self.next {
            return;
        }
        self.next = now + REFRESH;
        let metadata = metadata();
        // Publish both metadata changes and readiness after a control operation blocked probes.
        if resumed || self.published.as_ref() != Some(&metadata) {
            match fs::File::open(&self.runtime)
                .and_then(|file| file.set_modified(SystemTime::now()))
            {
                Ok(()) => self.published = Some(metadata),
                Err(error) => self
                    .log
                    .note_once(&format!("cannot publish Eon window metadata: {error}")),
            }
        }
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        match Fingerprint::read(
            &self.base,
            cache
                .inventory
                .as_ref()
                .map_or(&[][..], |inventory| inventory.observed.as_slice()),
            cache
                .inventory
                .as_ref()
                .map_or(&[][..], |inventory| inventory.rejected_paths.as_slice()),
            cache.fingerprint.as_ref(),
        ) {
            Ok(fingerprint) => {
                if fingerprint.limited {
                    self.log.note_once(
                        "running Eon window discovery is limited to 256 window directories",
                    );
                }
                if resumed || cache.fingerprint.as_ref() != Some(&fingerprint) {
                    let _ = self.sender.try_send(Arc::clone(&self.scans));
                    cache.fingerprint = Some(fingerprint);
                }
            }
            Err(error) => {
                cache.fingerprint = None;
                self.log
                    .note_once(&format!("cannot fingerprint running Eon windows: {error}"));
            }
        }
    }

    /// Only the supervisor schedules scans. Between turns this accounts for
    /// both the queued scan and the active scan, including its scoped probes.
    pub(super) fn is_idle(&mut self) -> bool {
        Arc::get_mut(&mut self.scans).is_some()
    }

    pub(super) fn apply(&self, snapshot: &mut Snapshot, this: WindowEntry) {
        let cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        snapshot.running = Some(RunningWindows {
            this,
            others: cache.inventory.as_ref().map(|inventory| {
                inventory
                    .entries
                    .iter()
                    .take(MAX_RUNNING_WINDOWS)
                    .cloned()
                    .collect()
            }),
            omitted: cache.inventory.as_ref().map_or(0, |entries| {
                entries
                    .entries
                    .len()
                    .saturating_sub(MAX_RUNNING_WINDOWS)
                    .min(u16::MAX as usize) as u16
            }),
        });
    }
}

#[cfg(test)]
pub(super) mod tests {
    thread_local! {
        /// `Running::start` calls on this thread, counted on entry.
        pub(super) static STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        pub(super) static FAIL_NEXT_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// Called with each peer lock a scan on this thread finds held.
        static FOUND_HELD: std::cell::RefCell<Option<Hook>> = Default::default();
        static AFTER_LISTING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = Default::default();
    }

    type Hook = Box<dyn FnMut(&Path)>;

    pub(crate) fn found_held(lock: &Path) {
        FOUND_HELD.with(|hook| hook.borrow_mut().as_mut().map(|hook| hook(lock)));
    }

    pub(crate) fn after_listing() {
        if let Some(hook) = AFTER_LISTING.with(|hook| hook.borrow_mut().take()) {
            hook();
        }
    }

    /// How often this thread entered `Running::start`.
    pub(crate) fn starts() -> usize {
        STARTS.with(std::cell::Cell::get)
    }

    /// Makes this thread's next `Running::start` fail before it spawns.
    pub(crate) fn fail_next_start() {
        FAIL_NEXT_START.with(|fail| fail.set(true));
    }

    use super::*;
    use crate::generation::generation_directory;
    use crate::supervisor::{lock_supervisor_lifecycle, prepare_runtime};
    use crate::test_support::TempDir;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};

    /// A peer that ends while a scan checks its lock, alone or beside a live
    /// peer, is rescanned at the next gate and then left out (EON-C23).
    #[test]
    fn a_peer_ending_during_a_scan_is_rescanned() {
        for peers in [1, 2] {
            let base = TempDir::private();
            let log = DiagnosticLog::open_in(Ok(base.join("logs")), "test", "test");
            let id = "g1-11111111111111111111111111111111";
            let mut locks: Vec<_> = (0..peers)
                .map(|index| {
                    let root = base.join(format!("w/{index:08x}"));
                    let runtime = root
                        .join(if index == 0 { "g" } else { "generations" })
                        .join(id);
                    prepare_runtime(&runtime).unwrap();
                    let lock = supervisor_lock_path(&root, id);
                    (
                        Some(lock_supervisor_lifecycle(&lock).unwrap()),
                        lock,
                        runtime,
                    )
                })
                .collect();
            let (mut held, ending, runtime) = locks.pop().unwrap();
            FOUND_HELD.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move |lock: &Path| {
                    if lock == ending
                        && let Some(held) = held.take()
                    {
                        held.unlock().unwrap();
                        fs::remove_dir(&runtime).unwrap();
                    }
                }))
            });
            let scan = || {
                live_supervisors(&base, &base, "g1-00000000000000000000000000000001", &log).unwrap()
            };
            let (raced, fingerprint) = scan();
            FOUND_HELD.with(|hook| hook.borrow_mut().take());
            assert_eq!(raced.entries.len(), peers);
            // `Running::tick` rescans when the cached fingerprint differs.
            let now =
                Fingerprint::read(&base, &raced.observed, &raced.rejected_paths, None).unwrap();
            assert_ne!(fingerprint, now, "{peers}: no rescan after a peer ended");
            assert_eq!(scan().0.entries.len(), peers - 1);
        }
    }

    #[test]
    fn window_directory_scan_is_bounded_and_reports_truncation() {
        let base = TempDir::private();
        for index in 0..=MAX_WINDOWS {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(base.join("w").join(format!("{index:08x}")))
                .unwrap();
        }
        let (roots, limited) = window_roots(&base, None).unwrap();
        assert_eq!(roots.len(), 257);
        assert!(limited);
    }

    #[test]
    fn running_notice_counts_labels_and_bounds() {
        let entry = WindowEntry {
            created_build: Some("g1-00000000000000000000000000000001".into()),
            active_build: Some("g1-00000000000000000000000000000001".into()),
            window: Some("w-0a1b2c3d".into()),
            generation: "g1-00000000000000000000000000000001".into(),
            name: Some("refs".into()),
            started_at: None,
            live_terminals: None,
            state: WindowState::Live,
        };
        let hint = "See them or quit one: Window menu (Eon icon, top left)\nCLI: eon window ls · eon window stop ID";
        assert_eq!(running_notice(&[], 0), None);
        assert_eq!(
            running_notice(std::slice::from_ref(&entry), 0).unwrap(),
            format!("1 other Eon window is still running:\nrefs\n{hint}")
        );
        let incompatible = WindowEntry {
            name: None,
            state: WindowState::Incompatible,
            ..entry.clone()
        };
        let unreachable = WindowEntry {
            state: WindowState::Unreachable,
            ..incompatible.clone()
        };
        assert_eq!(
            running_notice(&[entry.clone(), incompatible, unreachable], 0).unwrap(),
            format!(
                "3 other Eon windows are still running:\nrefs, another Eon build, not answering\n{hint}"
            )
        );
        let long = WindowEntry {
            name: Some("é".repeat(25)),
            ..entry.clone()
        };
        assert_eq!(
            running_notice(&[long, entry.clone(), entry.clone(), entry.clone()], 2).unwrap(),
            format!(
                "6 other Eon windows are still running:\n{}…, refs, refs and 3 more\n{hint}",
                "é".repeat(24)
            )
        );
        let fallback = WindowEntry {
            name: None,
            ..entry
        };
        assert_eq!(
            running_notice(&[fallback], 0).unwrap(),
            format!("1 other Eon window is still running:\nw-0a1b2c3d\n{hint}")
        );
        assert_eq!(
            running_notice(&[], 2).unwrap(),
            format!("2 other Eon windows are still running:\nand 2 more\n{hint}")
        );
    }

    #[test]
    fn window_label_prefers_name_then_window_then_generation() {
        let mut entry = WindowEntry {
            created_build: None,
            active_build: None,
            window: Some("w-0a1b2c3d".into()),
            generation: "g1-00000000000000000000000000000001".into(),
            name: Some("refs".into()),
            started_at: None,
            live_terminals: None,
            state: WindowState::Unreachable,
        };
        assert_eq!(window_label(&entry), "refs");
        entry.name = None;
        assert_eq!(window_label(&entry), "w-0a1b2c3d");
        entry.window = None;
        assert_eq!(window_label(&entry), format!("w-{}", entry.generation));
    }

    #[test]
    fn cached_summary_bounds_peers_and_unchanged_ticks_send_nothing() {
        let base = TempDir::private();
        let log = DiagnosticLog::open_in(Ok(base.join("logs")), "test", "test");
        let this = WindowEntry {
            created_build: Some("g1-00000000000000000000000000000001".into()),
            active_build: Some("g1-00000000000000000000000000000001".into()),
            window: None,
            generation: "g1-00000000000000000000000000000001".into(),
            name: Some("test".into()),
            started_at: Some(1),
            live_terminals: Some(1),
            state: WindowState::Live,
        };
        let entries: Vec<_> = (0..40)
            .map(|index| WindowEntry {
                window: Some(format!("{index:08x}")),
                ..this.clone()
            })
            .collect();
        let observed: Vec<_> = entries
            .iter()
            .map(|entry| {
                (
                    base.join("w").join(entry.window.as_ref().unwrap()),
                    entry.generation.clone(),
                    generation_directory(
                        &base.join("w").join(entry.window.as_ref().unwrap()),
                        &entry.generation,
                    ),
                )
            })
            .collect();
        let fingerprint = Fingerprint::read(&base, &observed, &[], None).unwrap();
        let (sender, receiver) = mpsc::sync_channel(1);
        let now = Instant::now();
        let mut running = Running {
            base: base.clone(),
            runtime: base.clone(),
            next: now,
            last_tick: now,
            published: Some(("test".into(), 1)),
            sender,
            scans: Arc::default(),
            cache: Arc::new(Mutex::new(Cache {
                inventory: Some(SupervisorInventory {
                    entries,
                    observed,
                    rejected_paths: Vec::new(),
                }),
                fingerprint: Some(fingerprint),
            })),
            log,
        };
        let mut snapshot = crate::workspace::WorkspaceSet::with_recovered_sessions(
            base.clone(),
            "/".into(),
            None,
            vec![(
                1,
                crate::workspace::Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            crate::fixtures::inputs().defaults.popups,
        )
        .unwrap()
        .snapshot();
        running.apply(&mut snapshot, this);
        let summary = snapshot.running.unwrap();
        assert_eq!(summary.others.unwrap().len(), MAX_RUNNING_WINDOWS);
        assert_eq!(summary.omitted, 8);
        fs::File::open(&base)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
            .unwrap();
        let modified = fs::metadata(&base).unwrap().modified().unwrap();
        let mut calls = 0;
        for tick in 0..100 {
            running.tick(now + Duration::from_millis(tick * 25), || {
                calls += 1;
                ("test".into(), 1)
            });
        }
        assert_eq!(calls, 3, "metadata work escaped the one-second gate");
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert_eq!(fs::metadata(&base).unwrap().modified().unwrap(), modified);
        complete_scan(
            &running.cache,
            &running.log,
            Err("temporary scan failure".into()),
        );
        assert_eq!(
            running
                .cache
                .lock()
                .unwrap()
                .inventory
                .as_ref()
                .unwrap()
                .entries
                .len(),
            40
        );
        running.tick(now + Duration::from_secs(3), || ("test".into(), 1));
        assert!(
            receiver.try_recv().is_ok(),
            "failed scan was not retried at the next gate"
        );
        running.tick(now + Duration::from_secs(5), || ("test".into(), 1));
        assert!(
            receiver.try_recv().is_ok(),
            "resuming the control loop did not refresh stale peer health"
        );
        assert_ne!(fs::metadata(&base).unwrap().modified().unwrap(), modified);
    }

    #[test]
    fn a_peer_starting_during_a_scan_is_rescanned() {
        let base = TempDir::private();
        let log = DiagnosticLog::open_in(Ok(base.join("logs")), "test", "test");
        let root = base.join("w/1234abcd");
        let id = "g1-11111111111111111111111111111111";
        let directory = generation_directory(&root, id);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root.join("generations"))
            .unwrap();
        let _held = lock_supervisor_lifecycle(&supervisor_lock_path(&root, id)).unwrap();
        let parent = fs::File::open(root.join("generations")).unwrap();
        parent
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
            .unwrap();
        AFTER_LISTING.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                fs::DirBuilder::new().mode(0o700).create(directory).unwrap();
                parent
                    .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(2))
                    .unwrap();
            }));
        });
        let scan = || live_supervisors(&base, &base, "self", &log).unwrap();
        let (raced, fingerprint) = scan();
        assert!(raced.entries.is_empty());
        assert!(raced.observed.is_empty());
        let now = Fingerprint::read(&base, &raced.observed, &raced.rejected_paths, None).unwrap();
        assert_ne!(fingerprint, now, "no rescan after a peer started");
        assert!(matches!(&scan().0.entries[..], [peer] if peer.generation == id));
    }

    #[test]
    fn fingerprint_changes_on_window_start_end_terminal_churn_and_released_lock_only() {
        let base = TempDir::private();
        let before = Fingerprint::read(&base, &[], &[], None).unwrap();
        let root = base.join("w/1234abcd");
        prepare_runtime(&root.join("generations")).unwrap();
        let started = Fingerprint::read(&base, &[], &[], None).unwrap();
        assert_ne!(before, started);
        let generation = "g1-11111111111111111111111111111111";
        let directory = generation_directory(&root, generation);
        prepare_runtime(&directory).unwrap();
        let lock = lock_supervisor_lifecycle(&supervisor_lock_path(&root, generation)).unwrap();
        let peers = [(root.clone(), generation.to_owned(), directory.clone())];
        let read = || Fingerprint::read(&base, &peers, &[], None).unwrap();
        let stamp = |second| {
            fs::File::open(&directory)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(second))
                .unwrap();
        };
        let held = read();
        assert_eq!(held, read());
        fs::write(directory.join("terminal-1.sock"), b"one").unwrap();
        stamp(1);
        let churn = read();
        assert_ne!(held, churn);
        fs::write(directory.join("terminal-1.sock"), b"two").unwrap();
        assert_eq!(churn, read());
        fs::remove_file(directory.join("terminal-1.sock")).unwrap();
        stamp(2);
        let ended_terminal = read();
        assert_ne!(churn, ended_terminal);
        lock.unlock().unwrap();
        let released = read();
        assert_ne!(ended_terminal, released);
        assert_eq!(released, read());
        let reject = || {
            let scan = Fingerprint::read(&base, &peers, &[], Some(&released)).unwrap();
            assert_ne!(released.directories, scan.directories);
            assert!(scan.locks.is_empty());
        };
        let alternate = root.join("g");
        for target in [&root, &directory] {
            fs::set_permissions(target, PermissionsExt::from_mode(0o1700)).unwrap();
            reject();
            fs::set_permissions(target, PermissionsExt::from_mode(0o700)).unwrap();
        }
        symlink(&directory, &alternate).unwrap();
        reject();
        fs::remove_file(alternate).unwrap();
        assert_eq!(released, read());
        fs::remove_dir(&directory).unwrap();
        assert_ne!(released, read());
    }
}
