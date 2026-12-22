//! Quick search composed for real (EON-C18, EON-C10): the packaged Files
//! configuration's Yazi and quick-search plugin, fzf and Zoxide, under a real
//! Orbit that this Runtime leases, driven turn by turn as the supervisor
//! drives a pair. eon-test and the eon-tests check name the tools; a run
//! without them fails rather than skips.

use super::*;
use crate::sessions::{
    self, AttachName, RunningSession,
    tests::{hello, leased_orbit_at, orbit_pid, script},
};
use crate::test_support::TempDir;
use eon_test_support::poll_until;
use orbit_protocol::session::{self as orbs, KeyAction, KeyEvent};
use std::{
    fs,
    io::Write,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    sync::atomic::{AtomicBool, Ordering},
};

const WAIT_BOUND: Duration = Duration::from_secs(10);

/// The tool eon-test names in `variable`.
fn tool(variable: &str) -> PathBuf {
    PathBuf::from(
        std::env::var_os(variable)
            .unwrap_or_else(|| panic!("{variable} is unset: run the suites through eon-test")),
    )
}

/// A shown Files pair: real Yazi in a real Orbit run, leased here.
pub(super) struct Pair {
    pub(super) root: PathBuf,
    pub(super) session: RunningSession,
    pub(super) log: Arc<DiagnosticLog>,
    marker: PathBuf,
    id: u64,
    ya: PathBuf,
    dispatches: Dispatches,
}

/// How a test's pair starts.
#[derive(Default)]
pub(super) struct Start {
    /// On quick search, as a pending tab's pair does.
    quick: bool,
    /// Supply the startup header to exercise fzf's tutor action.
    tutor_notice: bool,
    /// Hold fzf before exec until the test releases it.
    hold_fzf: bool,
    /// Hold Yazi's first DDS registration until one real ya command has exited.
    wait_for_first_ya: bool,
    /// Run as terminal 2 in this lifetime directory instead of a new one.
    beside: Option<PathBuf>,
    /// Share this desktop `XDG_RUNTIME_DIR` with another pair.
    desktop: Option<PathBuf>,
    /// Yazi's `YAZI_LOG` level, whose start notice reaches the terminal.
    yazi_log: &'static str,
}

impl Pair {
    pub(super) fn start(name: &str, start: Start) -> Self {
        let root = crate::supervisor::temporary_directory();
        let number = if start.beside.is_some() { 2 } else { 1 };
        let runtime = start.beside.unwrap_or_else(|| root.clone());
        assert!(
            crate::platform::socket_path_fits(&root.join("terminal-2.sock.management")),
            "pair fixture needs a shorter TMPDIR than {}",
            root.display()
        );
        fs::write(root.join("test"), name).unwrap();
        let endpoint = crate::workspace::terminal_endpoint(&runtime, number);
        let marker = marker(&endpoint);
        let id = client_id(&endpoint);
        let bin = root.join("bin");
        // Yazi lists the parent folder too, so the files sit two levels below
        // the run's own files, the marker among them.
        let files = root.join("w/files");
        for directory in [
            bin.clone(),
            files.join("alpha/a-inside"),
            files.join("beta/b-inside"),
            root.join("zoxide"),
            root.join("tmp"),
        ] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(files.join("note.txt"), "a note\n").unwrap();
        fs::write(root.join("ambient-fzf-options"), "--listen\n").unwrap();
        let fzf = tool("EON_TEST_QUICK_FZF");
        let hold_fzf = root.join("hold-fzf");
        if start.hold_fzf {
            crate::fixtures::make_fifo(&hold_fzf);
        }
        script(
            &bin.join("fzf"),
            &format!(
                "#!/bin/sh\n\
                 printf '%s' \"$FZF_DEFAULT_OPTS_FILE\" > '{root}/fzf-options-file'\n\
                 printf '%s\\n' \"$FZF_DEFAULT_OPTS\" \"$@\" > '{root}/fzf-invocation'\n\
                 printf '%s\\n' $$ >> '{root}/fzf-pids'\n\
                 if [ -p '{gate}' ]; then IFS= read -r _ < '{gate}' || exit 1; fi\n\
                 exec '{fzf}' \"$@\"\n",
                root = root.display(),
                gate = hold_fzf.display(),
                fzf = fzf.display(),
            ),
        );
        let zoxide = tool("EON_TEST_QUICK_ZOXIDE");
        std::os::unix::fs::symlink(&zoxide, bin.join("zoxide")).unwrap();
        for folder in ["alpha", "beta"] {
            let status = Command::new(&zoxide)
                .args(["add", "--"])
                .arg(files.join(folder))
                .env("_ZO_DATA_DIR", root.join("zoxide"))
                .status()
                .unwrap();
            assert!(status.success(), "zoxide add: {status}");
        }
        // Eon's CLI as the tab-folder plugin calls it: its snapshot lists
        // this terminal as popup u1 of tab t1, and every call is logged last.
        script(
            &bin.join("eon"),
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$XDG_RUNTIME_DIR\" \"$TMPDIR\" > '{}'\n\
                 printf '%s\\n' \"$*\" >> '{}'\n\
                 if [ \"$1\" = --eon-initial-picker-header ]; then\n\
                   IFS= read -r token < \"$EON_QUICK_MARKER\"\n\
                   [ \"$2\" = initial ] && [ \"$token\" = initial ] && printf 'Tutor header fixture\\n'\n\
                   exit\n\
                 fi\n\
                 [ \"$1\" = session ] && \
                 printf '{{\"tabs\":[{{\"id\":\"t1\",\"popups\":[{{\"id\":\"u1\",\"terminal\":\"terminal-1\"}}]}}]}}\\n'\n\
                 exit 0\n",
                root.join("child-environment").display(),
                root.join("eon.log").display(),
            ),
        );
        fs::write(root.join("fzf-args"), fzf_arguments().join("\n")).unwrap();
        let yazi = tool("EON_TEST_QUICK_YAZI");
        // Upstream's shared DDS path is under it, so nothing of Eon's may be.
        let bus = start.desktop.unwrap_or_else(|| root.join("r"));
        fs::create_dir_all(&bus).unwrap();
        let gate = root.join("hold-yazi");
        if start.wait_for_first_ya {
            crate::fixtures::make_fifo(&gate);
        }
        script(
            &bin.join("ya"),
            &format!(
                "#!/bin/sh\n\
                 export XDG_RUNTIME_DIR='{bus}'\n\
                 if [ -p '{gate}' ]; then\n\
                   '{ya}' \"$@\" 2> '{error}'\n\
                   code=$?\n\
                   printf '%s\\n' \"$code\" > '{status}'\n\
                   printf '%s\\n' release > '{gate}'\n\
                   rm -f '{gate}'\n\
                   exit \"$code\"\n\
                 fi\n\
                 exec '{ya}' \"$@\"\n",
                bus = bus.display(),
                gate = gate.display(),
                status = root.join("first-ya-status").display(),
                error = root.join("first-ya-error").display(),
                ya = yazi.with_file_name("ya").display()
            ),
        );
        let launch = root.join("launch");
        script(
            &launch,
            &format!(
                "#!/bin/sh\n\
                 export XDG_RUNTIME_DIR='{bus}' YAZI_CONFIG_HOME='{config}' _ZO_DATA_DIR='{root}/zoxide'\n\
                 export PATH='{root}/bin':\"$PATH\" TMPDIR='{root}/tmp'\n\
                 export EON_YAZI_DDS_DIR='{runtime}' XDG_STATE_HOME='{root}/state' YAZI_LOG='{yazi_log}'\n\
                 export FZF_DEFAULT_OPTS_FILE='{root}/ambient-fzf-options'\n\
                 export {marker_var}='{marker}' {fzf_args_var}=\"$(cat '{root}/fzf-args')\" {leave_status_var}='{leave_status}'\n\
                 export EON_FILES_CLI='{root}/bin/eon' EON_TAB=t1 EON_TERMINAL=terminal-1.g1\n\
                 {quick}{notice}\
                 if [ -p '{gate}' ]; then IFS= read -r _ < '{gate}' || exit 1; fi\n\
                 cd '{files}' && exec '{yazi}' --client-id {id} '{files}'\n",
                root = root.display(),
                bus = bus.display(),
                runtime = runtime.display(),
                yazi_log = start.yazi_log,
                gate = gate.display(),
                config = tool("EON_TEST_QUICK_FILES_CONFIG").display(),
                marker_var = crate::managed_environment::QUICK_MARKER_VARIABLE,
                fzf_args_var = crate::managed_environment::QUICK_FZF_ARGS_VARIABLE,
                leave_status_var = crate::managed_environment::QUICK_LEAVE_STATUS_VARIABLE,
                leave_status = LEAVE_STATUS,
                marker = marker.display(),
                files = files.display(),
                yazi = yazi.display(),
                quick = if start.quick {
                    "export EON_FILES_START=quick\n"
                } else {
                    ""
                },
                notice = if start.tutor_notice {
                    "export EON_FILES_NOTICE=''\n"
                } else {
                    ""
                },
            ),
        );
        if start.quick {
            quick_search_requested(&marker, INITIAL_REQUEST, None).unwrap();
        }
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let session = leased_orbit_at(
            &runtime,
            number,
            &format!("exec '{}'", launch.display()),
            Duration::from_secs(5),
        );
        if start.quick {
            quick_search_admitted(&marker, Instant::now());
        }
        Self {
            ya: bin.join("ya"),
            root,
            session,
            log,
            marker,
            id,
            dispatches: Dispatches::default(),
        }
    }

    fn screen(&mut self) -> String {
        sessions::read_visible(&mut self.session, &self.log)
            .unwrap()
            .text
    }

    /// Reads the screen until `wanted` holds of it, a supervisor turn
    /// between reads.
    pub(super) fn until(&mut self, what: &str, wanted: impl Fn(&str) -> bool) -> String {
        self.wait_for(wanted)
            .unwrap_or_else(|observed| self.fail(what, &observed, None))
    }

    fn wait_for(&mut self, wanted: impl Fn(&str) -> bool) -> Result<String, String> {
        self.poll(Self::screen, |text| wanted(text))
    }

    /// Looks at the pair until `done` holds of what it sees, a supervisor
    /// turn before each look, for at most 10 s; the error is the last look.
    fn poll<T>(
        &mut self,
        observe: impl Fn(&mut Self) -> T,
        done: impl Fn(&T) -> bool,
    ) -> Result<T, T> {
        let mut last = None;
        poll_until("pair observation", WAIT_BOUND, |remaining| {
            if !remaining.is_zero() {
                self.turn();
                let seen = observe(self);
                if done(&seen) {
                    return Ok(seen);
                }
                last = Some(seen);
            }
            Err("not settled")
        })
        .map_err(|error| last.unwrap_or_else(|| panic!("{error}\n{}", self.diagnostics())))
    }

    /// Polls something other than the screen until `done` holds of it, or
    /// fails naming `what` and the last thing seen.
    pub(super) fn turns_until<T: std::fmt::Debug>(
        &mut self,
        what: &str,
        observe: impl Fn(&mut Self) -> T,
        done: impl Fn(&T) -> bool,
    ) -> T {
        self.poll(observe, done).unwrap_or_else(|seen| {
            panic!(
                "Expected {what}\nLast seen: {seen:?}\n{}",
                self.diagnostics()
            )
        })
    }

    fn fail(&self, expected: &str, observed: &str, baseline: Option<&str>) -> ! {
        let difference = baseline.map_or_else(String::new, |baseline| {
            let mut expected_rows = baseline.lines();
            let mut observed_rows = observed.lines();
            let mut rows = Vec::new();
            for row in 1.. {
                let lines = (expected_rows.next(), observed_rows.next());
                match lines {
                    (None, None) => break,
                    (before, after) if before != after => {
                        rows.push(format!("{row}: {before:?} -> {after:?}"));
                    }
                    _ => {}
                }
            }
            format!(
                "\nExpected Files:\n{baseline}\nChanged rows:\n{}",
                rows.join("\n")
            )
        });
        panic!(
            "Expected {expected}\nObserved screen:\n{observed}{difference}\n{}",
            self.diagnostics()
        );
    }

    fn diagnostics(&self) -> String {
        let markers: Vec<_> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| marker_endpoint(&entry.path()).map(|_| entry.file_name()))
            .collect();
        let mut text = format!(
            "pair markers: {markers:?}\neon calls: {:?}\n",
            self.eon_calls()
        );
        for entry in fs::read_dir(self.root.join("logs")).into_iter().flatten() {
            text += &fs::read_to_string(entry.unwrap().path()).unwrap_or_default();
        }
        text
    }

    /// Files settled in the fixture's folder. Yazi draws the parent column,
    /// the listing and the hovered folder's preview on turns of their own, so
    /// all three must be on the first entry row (alpha, previewing
    /// a-inside), and no plugin task may still count as running ("1 left").
    pub(super) fn files_shown(&mut self) -> String {
        self.until("settled Files with the alpha preview", Self::files_settled)
    }

    pub(super) fn files_settled(text: &str) -> bool {
        text.lines()
            .find(|line| line.matches('│').count() == 2)
            .is_some_and(|row| {
                let columns: Vec<&str> = row.split('│').collect();
                columns[0].contains("files")
                    && columns[1].contains("alpha")
                    && columns[2].contains("a-inside")
            })
            && text.contains("Tab Search")
            && text.contains("note.txt")
            && !text.contains("Loading...")
            && !text.contains("Quick search >")
            && !text.trim_end().ends_with(" left")
    }

    /// Quick search up for its keys: this search's fzf has written the ready
    /// marker, and its rows are exactly `folders`. The marker tells this
    /// search from the last one's kept frame (`--no-clear`); the rows, from
    /// a prompt fzf draws before it has read the history.
    pub(super) fn quick_search_shown(&mut self, folders: &[&str]) {
        let shown = self.poll(
            |pair| {
                let ready = pair.marker.is_file() && !pairs().starting.contains_key(&pair.marker);
                (ready, pair.screen())
            },
            |(ready, text)| *ready && Self::quick_search_lists(text, folders),
        );
        if let Err((_, text)) = shown {
            self.fail(&format!("quick search listing {folders:?}"), &text, None);
        }
    }

    /// A query typed into quick search, once fzf has narrowed its rows to
    /// `folders`, so Enter and Tab act on the matching row.
    fn queried(&mut self, query: &str, folders: &[&str]) {
        self.until(&format!("the query {query} listing {folders:?}"), |text| {
            text.contains(&format!("> {query}")) && Self::quick_search_lists(text, folders)
        });
    }

    /// Whether the rows below quick search's prompt name exactly `folders`,
    /// in any order, since Zoxide's order for the fixture's equal entries is
    /// not fixed. A row keeps
    /// its right end under `--keep-right`, so its folder is what follows
    /// the last `/w/files/`.
    fn quick_search_lists(text: &str, folders: &[&str]) -> bool {
        let mut rows: Vec<_> = text
            .lines()
            .skip_while(|line| !line.contains("Quick search >"))
            .skip(1)
            .filter_map(|line| Some(line.trim_end().rsplit_once("/w/files/")?.1))
            .collect();
        let mut folders = folders.to_vec();
        rows.sort_unstable();
        folders.sort_unstable();
        !folders.is_empty() && rows == folders
    }

    /// One supervisor turn for this shown pair.
    fn turn(&mut self) -> Option<LeaveStep> {
        drive_leave(&mut self.session, Instant::now(), &self.log)
    }

    /// Alt+Z on Files: `ya emit-to` asks the pair's Yazi for quick search.
    fn show_quick_search(&mut self) {
        self.dispatches.run(
            Switch::ShowQuickSearch,
            Some(&self.ya),
            self.id,
            self.marker.clone(),
            &self.log,
        );
    }

    fn request_leave(&mut self) {
        self.dispatches.run(
            Switch::LeaveQuickSearch,
            None,
            self.id,
            self.marker.clone(),
            &self.log,
        );
    }

    /// Alt+Shift+Y on quick search, then the supervisor's turns until the
    /// leave is over; returns the copies of the key it wrote.
    fn leave(&mut self, what: &str, baseline: Option<&str>) -> u32 {
        self.request_leave();
        self.finish_leave(what, baseline)
    }

    fn finish_leave(&mut self, what: &str, baseline: Option<&str>) -> u32 {
        let mut copies = 0;
        let done = poll_until(what, WAIT_BOUND, |remaining| {
            if remaining.is_zero() {
                return Err("leave still pending");
            }
            match self.turn() {
                Some(LeaveStep::Send) => {
                    copies += 1;
                    Err("leave key sent")
                }
                Some(LeaveStep::Wait) => Err("waiting for fzf"),
                Some(LeaveStep::Done | LeaveStep::Reopen) => Ok(Ok(copies)),
                Some(LeaveStep::Expired(detail)) => Ok(Err(detail)),
                None => Ok(Err("leave disappeared before completion".into())),
            }
        })
        .unwrap_or_else(|error| Err(error.to_string()));
        done.unwrap_or_else(|detail| {
            let observed = self.screen();
            self.fail(&format!("{what}: {detail}"), &observed, baseline)
        })
    }

    /// Reads the screen until it is `screen` again.
    fn back_to(&mut self, what: &str, screen: &str) {
        self.wait_for(|text| Self::files_settled(text) && text == screen)
            .unwrap_or_else(|observed| self.fail(what, &observed, Some(screen)));
    }

    /// The leave key, written as a stale or forged copy would be, outside any
    /// leave.
    fn stray_key(&mut self) {
        assert!(!self.input(leave_input()));
    }

    fn input(&mut self, input: LeaseInput) -> bool {
        sessions::send_input(&mut self.session, input, 0, &self.log).unwrap()
    }

    pub(super) fn key(&mut self, key: PhysicalKey, modifiers: Modifiers) {
        assert!(!self.input(LeaseInput::key(key, modifiers)));
    }

    fn files_unchanged_after_keys(&mut self, baseline: &str) {
        // This frame acknowledges the earlier keys in the same PTY input queue.
        self.key(PhysicalKey::F1, Modifiers::empty());
        self.until("Files help", |text| text.contains("mgr.help"));
        self.key(PhysicalKey::C, Modifiers::CTRL);
        self.unchanged_after_ack(baseline);
    }

    fn unchanged_after_ack(&mut self, baseline: &str) {
        self.wait_for(|text| text == baseline)
            .unwrap_or_else(|observed| {
                self.fail("unchanged after leave keys", &observed, Some(baseline))
            });
        assert!(!pairs().leaving.contains_key(&self.marker));
        let calls = self.eon_calls();
        assert!(calls.is_empty(), "{calls:?}");
    }

    /// An attached client, which types as a person does.
    fn keyboard(&mut self) -> Keyboard {
        sessions::name_presentation(
            std::slice::from_mut(&mut self.session),
            Some(AttachName::of(std::process::id()).unwrap()),
            true,
            &self.log,
        );
        let (answer, stream) = hello(&self.session);
        assert_eq!(answer, orbs::ServerMessage::Attached);
        let mut reader = stream.try_clone().unwrap();
        // Drain frames until shutdown, including across idle read timeouts.
        let drain = thread::spawn(move || {
            while let Err(error) = io::copy(&mut reader, &mut io::sink()) {
                if !matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) {
                    break;
                }
            }
        });
        Keyboard {
            stream,
            drain: Some(drain),
        }
    }

    /// Reveals a new file reading `preview`, which its lowercase name never
    /// shows, and waits for this pair to show it.
    fn reveal_new_file(&mut self, fresh: bool, preview: &str) {
        let name = preview.to_lowercase().replace(' ', "-");
        let file = self.root.join(format!("w/files/alpha/z-{name}.txt"));
        fs::write(&file, preview).unwrap();
        reveal(
            &mut self.session,
            &RevealPath::validate(file.to_str().unwrap()).unwrap(),
            fresh,
            &self.ya,
            &mut StartPump::default(),
            &self.log,
        )
        .unwrap_or_else(|error| panic!("{error}\n{}", self.diagnostics()));
        self.until("the requested preview", |text| text.contains(preview));
    }

    pub(super) fn eon_calls(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("eon.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        drop(std::mem::take(&mut self.dispatches));
        if let Err(error) = sessions::stop_managed_sessions(
            std::slice::from_mut(&mut self.session),
            Duration::from_secs(5),
        ) {
            self.log.note(&error);
        }
        forget(&self.marker);
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Keyboard {
    stream: UnixStream,
    drain: Option<thread::JoinHandle<()>>,
}

impl Keyboard {
    fn key(&mut self, key: PhysicalKey, modifiers: Modifiers, text: Option<char>) {
        for action in [KeyAction::Press, KeyAction::Release] {
            let event = KeyEvent {
                action,
                key,
                modifiers,
                consumed_modifiers: Modifiers::empty(),
                composing: false,
                text: text
                    .filter(|_| action == KeyAction::Press)
                    .map(String::from),
                unshifted_codepoint: text,
            };
            self.stream
                .write_all(&orbs::encode_client_message(&orbs::ClientMessage::Key(event)).unwrap())
                .unwrap();
        }
    }

    /// Types lowercase letters.
    fn text(&mut self, text: &str) {
        for letter in text.chars() {
            let key =
                PhysicalKey::from_raw(PhysicalKey::A.raw() + (letter as u16 - u16::from(b'a')))
                    .unwrap();
            self.key(key, Modifiers::empty(), Some(letter));
        }
    }

    fn press(&mut self, key: PhysicalKey) {
        self.key(key, Modifiers::empty(), None);
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        if let Some(drain) = self.drain.take() {
            let _ = drain.join();
        }
    }
}

/// Busy threads that keep the machine loaded while they live.
struct Load(Arc<AtomicBool>, Vec<thread::JoinHandle<()>>);

impl Load {
    fn start(threads: usize) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let workers = (0..threads)
            .map(|_| {
                let done = Arc::clone(&done);
                thread::spawn(move || {
                    let mut x = 0u64;
                    while !done.load(Ordering::Relaxed) {
                        x = std::hint::black_box(
                            x.wrapping_mul(6364136223846793005).wrapping_add(1),
                        );
                    }
                })
            })
            .collect();
        Self(done, workers)
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        for worker in self.1.drain(..) {
            let _ = worker.join();
        }
    }
}

/// Alt+Shift+Y right after quick search is asked for, in a pair that starts
/// on it and then 200 times under load, always reaches Files, with Yazi's
/// own reader stopping as fzf takes the terminal: the key never reaches Yazi
/// for anything to change, and Files is as it was each time. Its busy threads
/// would starve the parallel suites' timed tests, so the ignored pass runs it
/// alone.
#[test]
#[ignore = "loads the machine, so it runs alone"]
fn a_leave_right_after_open_reaches_files_every_time_under_load() {
    let mut pair = Pair::start(
        "immediate",
        Start {
            quick: true,
            ..Start::default()
        },
    );
    assert!(pair.leave("initial quick search", None) >= 1);
    let files = pair.files_shown();
    assert!(!pair.marker.exists());
    let _load = Load::start(2);
    for iteration in 0..200 {
        pair.show_quick_search();
        let what = format!("iteration {iteration}: Files as it was");
        let copies = pair.leave(&what, Some(&files));
        if copies == 0 {
            let observed = pair.screen();
            pair.fail(
                &format!("{what}: at least one leave key"),
                &observed,
                Some(&files),
            );
        }
        pair.back_to(&what, &files);
        assert!(!pair.marker.exists(), "iteration {iteration}");
    }
    assert!(pair.eon_calls().is_empty(), "{:?}", pair.eon_calls());
}

/// A leave asked for before fzf has started waits for fzf to mark itself up,
/// writes nothing meanwhile, and then reaches Files; a failure while it waits
/// leaves neither Orbit nor the held fzf behind.
#[test]
fn a_leave_waits_for_a_slow_fzf() {
    let mut pair = Pair::start(
        "slow",
        Start {
            hold_fzf: true,
            ..Start::default()
        },
    );
    let files = pair.files_shown();
    // The held fzf's pid and, once it waits for the gate, the gate's writer:
    // fzf stays held until the writer writes or closes.
    let hold = |pair: &mut Pair, invocations: usize| {
        pair.show_quick_search();
        let pids = pair.turns_until(
            "the held fzf invocation",
            |pair| fs::read_to_string(pair.root.join("fzf-pids")).unwrap_or_default(),
            |pids| pids.lines().count() == invocations,
        );
        pair.request_leave();
        assert!(!pair.marker.exists());
        assert_eq!(pair.turn(), Some(LeaveStep::Wait));
        let gate = pair.root.join("hold-fzf");
        let writer = poll_until(
            "fzf FIFO reader",
            WAIT_BOUND,
            |_| match fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&gate)
            {
                Err(error) if error.raw_os_error() == Some(libc::ENXIO) => Err(error),
                opened => Ok(opened),
            },
        );
        let pid = pids.lines().last().unwrap().parse::<u32>().unwrap();
        (pid, writer.unwrap().unwrap())
    };
    // The writer closes at the end of this statement.
    writeln!(hold(&mut pair, 1).1, "release").unwrap();
    let copies = pair.finish_leave("held fzf", Some(&files));
    assert!(copies >= 1);
    pair.back_to("Files as it was", &files);

    let (fzf, writer) = hold(&mut pair, 2);
    // A running process's start, which tells it from a later one on its pid.
    let running = |pid| crate::platform::process(pid).unwrap().filter(|p| !p.ended);
    let held = [orbit_pid(&pair.session).cast_unsigned(), fzf].map(|pid| (pid, running(pid)));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        // Unwinding stops the pair first, then closes the gate.
        let _gate = writer;
        let _pair = pair;
        panic!("a forced failure while the leave waits");
    }));
    assert!(failed.is_err());
    for (pid, process) in held {
        let start = process.expect("a held process").start;
        let gone = || (!running(pid).is_some_and(|p| p.start == start)).then_some(());
        let what = format!("pid {pid} (Orbit, then the held fzf) outlived the forced failure");
        poll_until(&what, WAIT_BOUND, |_| gone().ok_or("running")).unwrap();
    }
}

/// The leave key reaching Files after fzf has ended, or written by anyone
/// while Files is shown, changes nothing there.
#[test]
fn a_stray_leave_key_changes_nothing_in_files() {
    let mut pair = Pair::start("stray", Start::default());
    let files = pair.files_shown();
    assert!(files.contains("a-inside"), "{files}");
    for _ in 0..3 {
        pair.stray_key();
    }
    pair.files_unchanged_after_keys(&files);
}

/// An open filter's input box keeps its text when the leave key reaches it.
#[test]
fn a_stray_leave_key_keeps_a_filters_text() {
    let mut pair = Pair::start("filter", Start::default());
    pair.files_shown();
    pair.key(PhysicalKey::F, Modifiers::empty());
    pair.until("the filter input", |text| text.contains("Filter:"));
    pair.input(LeaseInput::Paste("alp".into()));
    let filtering = pair.until("the applied filter and open input", |text| {
        text.contains("Filter:") && text.contains("(filter: alp)")
    });
    pair.stray_key();
    pair.input(LeaseInput::Paste("h".into()));
    pair.until("the open filter acknowledges the appended h", |text| {
        text.contains("Filter:") && text.contains("(filter: alph)")
    });
    pair.key(PhysicalKey::BACKSPACE, Modifiers::empty());
    pair.unchanged_after_ack(&filtering);
}

/// A pending chord's hint is the one thing the leave key changes: it is
/// dismissed, and the chord works when typed again.
#[test]
fn a_stray_leave_key_dismisses_only_a_pending_chords_hint() {
    let mut pair = Pair::start("chord", Start::default());
    pair.files_shown();
    pair.key(PhysicalKey::ARROW_DOWN, Modifiers::empty());
    let on_beta = pair.until("beta hovered", |text| text.contains("b-inside"));
    pair.key(PhysicalKey::G, Modifiers::empty());
    pair.until("the chord's hint", |text| text.contains("Go to top"));
    pair.stray_key();
    pair.until("the hint dismissed", |text| text == on_beta);
    for _ in 0..2 {
        pair.key(PhysicalKey::G, Modifiers::empty());
    }
    pair.until("alpha hovered", |text| text.contains("a-inside"));
}

/// A delayed leave key reaching a fresh unarmed real fzf started by Files'
/// Tab binding is ignored; only an armed leave ends it.
#[test]
fn a_delayed_leave_key_is_ignored_by_a_fresh_unarmed_fzf_and_an_armed_fzf_leaves() {
    let mut pair = Pair::start("delayed", Start::default());
    pair.files_shown();
    let arm = pair.marker.with_extension("quick.leave");
    arm_leave(&pair.marker).unwrap();
    pair.key(PhysicalKey::TAB, Modifiers::empty());
    pair.quick_search_shown(&["alpha", "beta"]);
    assert!(!arm.exists(), "the fresh fzf start cleared the stale arm");
    assert!(pair.marker.is_file());
    pair.stray_key();
    assert!(pair.marker.is_file());
    pair.input(LeaseInput::Paste("bet".into()));
    pair.queried("bet", &["beta"]);
    assert!(pair.leave("the fresh search stayed up", None) >= 1);
    assert!(!pair.marker.exists());
    pair.files_shown();
}

/// A marker no fzf made draws the leave's copies into Yazi for the bound,
/// all inert, then the leave stops and says it gave up.
#[test]
fn a_forged_marker_draws_inert_copies_for_the_bound() {
    let mut pair = Pair::start("forged", Start::default());
    let files = pair.files_shown();
    fs::write(&pair.marker, b"0-0-0").unwrap();
    pair.request_leave();
    let detail = poll_until(
        "the forged marker bound",
        WAIT_BOUND,
        |_| match drive_leave(&mut pair.session, Instant::now(), &pair.log) {
            Some(LeaveStep::Send) => Err("leave key sent"),
            Some(LeaveStep::Wait) => Err("waiting for the leave reply"),
            Some(LeaveStep::Expired(detail)) => Ok(detail),
            other => panic!("unexpected forged leave step {other:?}"),
        },
    )
    .unwrap();
    assert!(detail.contains("Orbit wrote its key "), "{detail}");
    assert!(pair.diagnostics().contains("did not leave within 2 s"));
    pair.files_unchanged_after_keys(&files);
}

#[test]
fn reveal_navigates_the_live_pair_from_project_to_a_cold_file() {
    let mut pair = Pair::start(
        "reveal",
        Start {
            quick: true,
            ..Start::default()
        },
    );
    pair.quick_search_shown(&["alpha", "beta"]);
    leave_requested(&pair.marker);
    let cold = pair.root.join("w/unvisited/cold");
    fs::create_dir_all(&cold).unwrap();
    fs::write(cold.join("0-first.txt"), "WRONG").unwrap();
    let file = cold.join("z-hé ' \" $HOME\n.txt");
    fs::write(&file, "REVEALED").unwrap();
    let mut pump = StartPump::default();
    reveal(
        &mut pair.session,
        &RevealPath::validate(file.to_str().unwrap()).unwrap(),
        false,
        &pair.ya,
        &mut pump,
        &pair.log,
    )
    .unwrap_or_else(|error| panic!("{error}\n{}", pair.diagnostics()));
    assert!(!pairs().leaving.contains_key(&pair.marker));
    pair.until("the exact file preview in Files", |text| {
        text.contains("REVEALED") && !text.contains("Quick search >")
    });
    assert!(!pair.marker.exists());
    assert!(pair.eon_calls().is_empty());

    let directory = pair.root.join("w/unvisited/$HOME");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("directory.txt"), "DIRECTORY").unwrap();
    reveal(
        &mut pair.session,
        &RevealPath::validate(directory.to_str().unwrap()).unwrap(),
        true,
        &pair.ya,
        &mut pump,
        &pair.log,
    )
    .unwrap();
    pair.until("the literal directory and its listing", |text| {
        text.contains("directory.txt") && text.contains("$HOME")
    });
    let dotfile = directory.join(".hidden.txt");
    fs::write(&dotfile, "DOTFILE").unwrap();
    reveal(
        &mut pair.session,
        &RevealPath::validate(dotfile.to_str().unwrap()).unwrap(),
        false,
        &pair.ya,
        &mut pump,
        &pair.log,
    )
    .unwrap();
    pair.until("the hidden target preview", |text| text.contains("DOTFILE"));
}

#[test]
fn reveal_waits_for_the_exact_pair_on_an_empty_and_a_shared_dds_bus() {
    // `ya` finds no server, then the first pair's, which lacks the receiver.
    let mut first = Pair::start(
        "first cold Files pair",
        Start {
            wait_for_first_ya: true,
            ..Start::default()
        },
    );
    reveal_before_yazi_starts(&mut first, false, "FIRST REVEAL", "os error 2");
    let socket = first.root.join("dds.sock");
    let served = crate::private_file::object(&socket).unwrap().unwrap();

    let mut second = Pair::start(
        "second cold Files pair",
        Start {
            wait_for_first_ya: true,
            beside: Some(first.root.clone()),
            ..Start::default()
        },
    );
    assert_ne!(second.id, first.id);
    let refusal = format!("Receiver `{}` not found", second.id);
    reveal_before_yazi_starts(&mut second, true, "SECOND REVEAL", &refusal);
    assert!(first.screen().contains("FIRST REVEAL"));
    first.reveal_new_file(false, "FIRST AGAIN");
    assert!(second.screen().contains("SECOND REVEAL"));
    let still_served = crate::private_file::object(&socket).unwrap().unwrap();
    assert_eq!(still_served, served);
}

fn reveal_before_yazi_starts(pair: &mut Pair, fresh: bool, preview: &str, refusal: &str) {
    assert!(pair.root.join("hold-yazi").exists());
    pair.reveal_new_file(fresh, preview);
    assert_eq!(
        fs::read_to_string(pair.root.join("first-ya-status")).unwrap(),
        "1\n",
        "an unrelated DDS peer must not acknowledge the requested instance"
    );
    let error = fs::read_to_string(pair.root.join("first-ya-error")).unwrap();
    assert!(error.contains(refusal), "{error}");
}

/// A listener at upstream's shared DDS path under `desktop`, standing in for
/// a Yazi of any other version.
fn foreign_server(desktop: &Path) -> (PathBuf, UnixListener) {
    let directory = desktop.join(format!("yazi+{}", crate::supervisor::effective_uid()));
    fs::create_dir(&directory).unwrap();
    let path = directory.join(".dds.sock");
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    (path, listener)
}

fn assert_never_reached(listener: &UnixListener) {
    let refused = listener.accept().map(drop).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn soak_a_foreign_dds_server_never_sees_either_windows_files() {
    let desktop = TempDir::private();
    let (path, listener) = foreign_server(&desktop);
    let before = crate::private_file::object(&path).unwrap();
    let mut pairs = ["first window", "second window"].map(|name| {
        Pair::start(
            name,
            Start {
                desktop: Some(desktop.to_path_buf()),
                ..Start::default()
            },
        )
    });
    for pair in &mut pairs {
        pair.files_shown();
        pair.reveal_new_file(false, "ISOLATED");
        let beta = pair.root.join("w/files/beta");
        let beta = RevealPath::validate_directory(&beta).unwrap();
        // One move is bounded to 1 s in production, which a loaded machine can miss.
        pair.turns_until(
            "a completed move to beta",
            |pair| {
                let moved = move_to(&pair.session, &beta, &pair.ya, &mut StartPump::default());
                (moved.err(), pair.screen())
            },
            |(error, text)| error.is_none() && text.contains("b-inside"),
        );
        pair.show_quick_search();
        pair.quick_search_shown(&["alpha"]);
    }
    assert_eq!(crate::private_file::object(&path).unwrap(), before);
    assert_never_reached(&listener);
    let sockets = pairs.each_ref().map(|pair| {
        let socket = pair.root.join("dds.sock");
        crate::private_file::object(&socket).unwrap().unwrap()
    });
    assert_ne!(sockets[0], sockets[1]);
}

#[test]
fn soak_ya_fails_closed_on_an_unusable_dds_directory() {
    let desktop = TempDir::private();
    let (_, listener) = foreign_server(&desktop);
    let root = TempDir::private();
    for (name, mode) in [("private", 0o700), ("open", 0o755), ("sealed", 0o500)] {
        fs::create_dir(root.join(name)).unwrap();
        fs::set_permissions(root.join(name), fs::Permissions::from_mode(mode)).unwrap();
    }
    fs::write(root.join("file"), "").unwrap();
    std::os::unix::fs::symlink(root.join("private"), root.join("link")).unwrap();
    std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
    let unsafe_socket = "unsafe Eon DDS socket";
    for (directory, refusal) in [
        (root.join("missing"), "os error 2"),
        (PathBuf::new(), "os error 2"),
        (PathBuf::from("."), unsafe_socket),
        (root.join("link"), unsafe_socket),
        (root.join("loop"), unsafe_socket),
        (root.join("file"), unsafe_socket),
        (root.join("open"), unsafe_socket),
        (root.join("sealed"), unsafe_socket),
    ] {
        let mut ya = Command::new(tool("EON_TEST_QUICK_YAZI").with_file_name("ya"));
        ya.args(["emit-to", "1", "plugin", "quick-search"])
            .current_dir(root.join("private"))
            .env("XDG_RUNTIME_DIR", &*desktop)
            .env("EON_YAZI_DDS_DIR", &directory)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // A `ya` that fell back would wait for the listener's reply forever.
        let output = eon_process::run(&mut ya, &eon_process::Limits::new(WAIT_BOUND, 1 << 16))
            .unwrap_or_else(|error| panic!("{directory:?}: {error:?}"));
        assert_never_reached(&listener);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{directory:?}: {error}");
        assert!(error.contains(refusal), "{directory:?}: {error}");
    }
    assert!(!root.join("missing").exists());
}

#[test]
fn soak_yazi_never_unlinks_a_foreign_object_at_its_dds_path() {
    let runtime = TempDir::private();
    let socket = runtime.join("dds.sock");
    fs::write(&socket, "kept").unwrap();
    let mut pair = Pair::start(
        "unsafe socket",
        Start {
            beside: Some(runtime.to_path_buf()),
            yazi_log: "error",
            ..Start::default()
        },
    );
    let refusals = |pair: &mut Pair| {
        fs::read_to_string(pair.root.join("state/yazi/yazi.log"))
            .unwrap_or_default()
            .matches("unsafe Eon DDS socket")
            .count()
    };
    pair.turns_until("a refused file", refusals, |&count| count > 0);
    assert_eq!(fs::read_to_string(&socket).unwrap(), "kept");

    let (target, listener) = foreign_server(&runtime);
    std::os::unix::fs::symlink(&target, runtime.join("link")).unwrap();
    fs::rename(runtime.join("link"), &socket).unwrap();
    // The next refusal may have looked before the rename. The one after cannot.
    let seen = refusals(&mut pair);
    pair.turns_until("a refused link", refusals, |&count| count > seen + 1);
    assert_eq!(fs::read_link(&socket).unwrap(), target);
    assert_never_reached(&listener);

    fs::remove_file(&socket).unwrap();
    pair.reveal_new_file(false, "RECOVERED");
}

/// Quick search's own keys behave as before (EON-C18): Enter picks the
/// highlighted folder for the tab, Tab moves Files there, Esc closes Files,
/// and a leave with a query typed reaches Files unchanged. No fzf listens.
#[test]
fn quick_search_keys_pick_browse_close_and_leave_with_a_query() {
    let mut pair = Pair::start(
        "keys",
        Start {
            quick: true,
            tutor_notice: true,
            ..Start::default()
        },
    );
    pair.quick_search_shown(&["alpha", "beta"]);
    pair.until("the tutor header after readiness", |text| {
        text.contains("Tutor header fixture")
    });
    let mut keyboard = pair.keyboard();
    let quick = fs::read_dir(&pair.root)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name());
    let quick: Vec<_> = quick
        .filter(|name| name.to_string_lossy().contains("quick"))
        .collect();
    assert_eq!(quick, ["orbit.quick"]);
    assert!(fs::symlink_metadata(&pair.marker).unwrap().is_file());
    let invocation = fs::read_to_string(pair.root.join("fzf-invocation")).unwrap();
    assert!(invocation.lines().any(|arg| arg == fzf_arguments()[2]));
    assert!(!invocation.contains("--listen"), "{invocation}");
    assert!(
        fs::read(pair.root.join("fzf-options-file"))
            .unwrap()
            .is_empty()
    );

    // A query typed, then Alt+Shift+Y.
    keyboard.text("bet");
    pair.queried("bet", &["beta"]);
    assert!(pair.leave("quick search with a query", None) >= 1);
    pair.files_shown();

    // Enter picks the highlighted folder.
    pair.show_quick_search();
    pair.quick_search_shown(&["alpha", "beta"]);
    keyboard.text("bet");
    pair.queried("bet", &["beta"]);
    keyboard.press(PhysicalKey::ENTER);
    pair.turns_until(
        "the tab's directory set to beta",
        |pair| pair.eon_calls(),
        |calls| {
            calls.iter().any(|call| {
                call.starts_with("tab directory t1 -- ") && call.ends_with("/w/files/beta")
            })
        },
    );
    // What Files starts keeps the desktop's own directories.
    assert_eq!(
        fs::read_to_string(pair.root.join("child-environment")).unwrap(),
        format!("{0}/r\n{0}/tmp\n", pair.root.display())
    );
    pair.files_shown();
    assert!(!pair.marker.exists());

    // Tab moves Files to the highlighted folder.
    pair.show_quick_search();
    pair.quick_search_shown(&["alpha", "beta"]);
    keyboard.text("alp");
    pair.queried("alp", &["alpha"]);
    keyboard.press(PhysicalKey::TAB);
    pair.until("Files in alpha", |text| {
        text.contains("Tab Search") && text.contains("files/alpha")
    });
    assert!(!pair.marker.exists());

    // Esc closes Files.
    pair.show_quick_search();
    // Tab left Files in alpha, which quick search leaves out.
    pair.quick_search_shown(&["beta"]);
    keyboard.press(PhysicalKey::ESCAPE);
    pair.turns_until(
        "Files hidden",
        |pair| pair.eon_calls(),
        |calls| calls.iter().any(|call| call == "popup hide u1"),
    );
    pair.until("Files in alpha again", |text| {
        text.contains("Tab Search") && text.contains("files/alpha")
    });
    assert!(!pair.marker.exists());
}
