//! Runtime's semantic pane labels and read-only Orbit metadata observations.

use super::sessions::bound_io;
use eon_workspace_protocol::v52::{MAX_PANE_NAME_CHARS, pane_label_character};
use orbit_protocol::session::{self, ClientMessage, ServerMessage};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{ffi::OsStringExt, net::UnixStream},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

// Match existing bounded negotiation/status budgets; retries stay off the request path.
const NEGOTIATION: Duration = Duration::from_millis(250);
const RETRY: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Labels {
    observations: HashMap<(String, PathBuf), Observation>,
    retiring: Vec<thread::JoinHandle<()>>,
}

impl Labels {
    pub(super) fn reconcile(&mut self, panes: &[super::workspace::Session]) {
        let targets = panes
            .iter()
            .map(|pane| (pane.id.clone(), pane.endpoint.clone()))
            .collect::<HashSet<_>>();
        self.retiring.retain(|worker| !worker.is_finished());
        self.observations.retain(|key, observer| {
            if targets.contains(key) {
                return true;
            }
            observer.cancel();
            if let Some(worker) = observer.worker.take()
                && !worker.is_finished()
            {
                self.retiring.push(worker);
            }
            false
        });
        for (id, endpoint) in targets {
            let observer = self
                .observations
                .entry((id, endpoint.clone()))
                .or_insert_with(|| {
                    Observation::start(endpoint.clone(), Arc::new(Mutex::new(Metadata::Connecting)))
                });
            // The next normal turn after a refused Update resumes observation.
            if observer.control.cancelled.load(Ordering::Acquire) && observer.finished() {
                *observer = Observation::start(endpoint, Arc::clone(&observer.metadata));
            }
        }
    }

    pub(super) fn park(&self) {
        for observer in self.observations.values() {
            observer.cancel();
        }
    }

    pub(super) fn parked(&self) -> bool {
        self.observations.values().all(Observation::finished)
            && self.retiring.iter().all(thread::JoinHandle::is_finished)
    }

    pub(super) fn present(
        &self,
        snapshot: &mut eon_workspace_protocol::v52::Snapshot,
        home: Option<&Path>,
    ) {
        for tab in &mut snapshot.tabs {
            let directory = PathBuf::from(OsString::from_vec(tab.directory.clone()));
            for pane in tab.columns.iter_mut().flat_map(|column| &mut column.panes) {
                let key = (
                    pane.session.clone(),
                    PathBuf::from(OsString::from_vec(pane.endpoint.clone())),
                );
                let metadata =
                    self.observations
                        .get(&key)
                        .map_or(Metadata::Connecting, |observer| {
                            observer
                                .metadata
                                .lock()
                                .expect("pane metadata lock poisoned")
                                .clone()
                        });
                pane.label = compose(
                    &pane.id,
                    pane.live,
                    pane.pinned_name.as_deref(),
                    &metadata,
                    &directory,
                    home,
                );
            }
        }
    }
}

struct Observation {
    metadata: Arc<Mutex<Metadata>>,
    control: Arc<Control>,
    worker: Option<thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Control {
    cancelled: AtomicBool,
    stream: Mutex<Option<UnixStream>>,
}

impl Observation {
    fn start(endpoint: PathBuf, metadata: Arc<Mutex<Metadata>>) -> Self {
        let control = Arc::new(Control::default());
        let result = thread::Builder::new()
            .name("eon-pane-metadata".into())
            .spawn({
                let metadata = Arc::clone(&metadata);
                let control = Arc::clone(&control);
                move || {
                    while !control.cancelled.load(Ordering::Acquire) {
                        let _ = observe_within(&endpoint, &control, &metadata, NEGOTIATION);
                        control
                            .stream
                            .lock()
                            .expect("pane metadata control poisoned")
                            .take();
                        if control.cancelled.load(Ordering::Acquire) {
                            break;
                        }
                        *metadata.lock().expect("pane metadata lock poisoned") =
                            Metadata::Unavailable;
                        for _ in 0..RETRY.as_millis() / 25 {
                            if control.cancelled.load(Ordering::Acquire) {
                                return;
                            }
                            thread::sleep(Duration::from_millis(25));
                        }
                    }
                }
            });
        if result.is_err() {
            *metadata.lock().expect("pane metadata lock poisoned") = Metadata::Unavailable;
        }
        Self {
            metadata,
            control,
            worker: result.ok(),
        }
    }

    fn finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_none_or(thread::JoinHandle::is_finished)
    }

    fn cancel(&self) {
        self.control.cancelled.store(true, Ordering::Release);
        if let Some(stream) = self
            .control
            .stream
            .lock()
            .expect("pane metadata control poisoned")
            .take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn observe_within(
    endpoint: &Path,
    control: &Control,
    metadata: &Mutex<Metadata>,
    negotiation: Duration,
) -> io::Result<()> {
    #[cfg(test)]
    if crate::update::fault("observer-cloexec")
        && endpoint
            .file_name()
            .is_some_and(|name| name == "orbit.sock")
    {
        pause_before_cloexec()?;
    }
    let mut stream = super::sessions::connect_unix_stream(endpoint)?;
    let deadline = std::time::Instant::now() + negotiation;
    {
        let mut active = control
            .stream
            .lock()
            .expect("pane metadata control poisoned");
        if control.cancelled.load(Ordering::Acquire) {
            return Ok(());
        }
        *active = Some(stream.try_clone()?);
    }
    let request = session::encode_client_message(&ClientMessage::ObserveMetadata)
        .map_err(io::Error::other)?;
    let mut pending = request.as_slice();
    while !pending.is_empty() {
        let left = deadline
            .checked_duration_since(std::time::Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
        bound_io(&stream, stream.set_write_timeout(Some(left)))?;
        match stream.write(pending) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => pending = &pending[written..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    if !matches!(
        read_metadata_message(&mut stream, Some(deadline))?,
        ServerMessage::ObservingMetadata
    ) {
        return Err(io::Error::other("metadata observation refused"));
    }
    let mut revision = None;
    loop {
        let ServerMessage::Metadata(next) =
            read_metadata_message(&mut stream, revision.is_none().then_some(deadline))?
        else {
            return Err(io::Error::other("unexpected metadata reply"));
        };
        if revision.is_some_and(|previous| next.revision <= previous) {
            return Err(io::Error::other("metadata revision did not advance"));
        }
        if revision.replace(next.revision).is_none() {
            bound_io(&stream, stream.set_read_timeout(None))?;
        }
        *metadata.lock().expect("pane metadata lock poisoned") = Metadata::Available {
            title: next.title,
            directory: next.working_directory,
        };
    }
}

#[cfg(test)]
fn pause_before_cloexec() -> io::Result<()> {
    // Hold the socket2 Darwin creation window open until after a Commit
    // attempt. Use the same two steps on Linux so its fixture exercises it too.
    use socket2::{Domain, Socket, Type};
    let root = PathBuf::from(std::env::var_os("EON_TEST_HANDOFF_ROOT").unwrap());
    if root.join("observer-release").exists() {
        return Ok(());
    }
    let socket = Socket::new_raw(Domain::UNIX, Type::STREAM, None)?;
    std::fs::write(root.join("observer-in-connect"), b"")?;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !root.join("observer-release").exists() {
        if std::time::Instant::now() >= deadline {
            return Err(io::Error::other("fixture did not release socket creation"));
        }
        thread::sleep(Duration::from_millis(5));
    }
    rustix::io::fcntl_setfd(socket, rustix::io::FdFlags::CLOEXEC).map_err(Into::into)
}

fn read_metadata_message(
    stream: &mut UnixStream,
    deadline: Option<std::time::Instant>,
) -> io::Result<ServerMessage> {
    let mut read = |buf: &mut [u8]| match deadline {
        Some(deadline) => {
            super::control::read_exact_before(stream, buf, deadline, std::time::Instant::now)
        }
        None => stream.read_exact(buf),
    };
    let mut header = [0; session::HEADER_BYTES];
    read(&mut header)?;
    let length = session::server_message_len(&header)
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::other("incomplete metadata header"))?;
    // Only observation messages are admitted; the canonical decoder bounds their payload.
    if length > session::MAX_METADATA_BYTES + session::HEADER_BYTES {
        return Err(io::Error::other("oversized metadata message"));
    }
    let mut bytes = Vec::from(header);
    bytes.resize(length, 0);
    read(&mut bytes[session::HEADER_BYTES..])?;
    session::decode_server_message(&bytes).map_err(io::Error::other)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Metadata {
    Connecting,
    Available {
        title: String,
        directory: String,
    },
    #[default]
    Unavailable,
}

pub(super) fn compose(
    id: &str,
    live: bool,
    pin: Option<&str>,
    metadata: &Metadata,
    tab_directory: &Path,
    home: Option<&Path>,
) -> String {
    let state_label = |state: &str| {
        pin.map_or_else(
            || format!("{id}  {state}"),
            |pin| {
                let room = MAX_PANE_NAME_CHARS - state.len() - 3;
                format!("{id}  {} · {state}", bounded(pin, room))
            },
        )
    };
    let (title, directory) = match (live, metadata) {
        (false, _) => return state_label("offline"),
        (true, Metadata::Connecting) => return state_label("connecting"),
        (true, Metadata::Unavailable) => return state_label("unavailable"),
        (true, Metadata::Available { title, directory }) => (title, directory),
    };
    let title = clean(title);
    let directory = local_directory(directory).map(lexical);
    let compact = directory.as_deref().map(|path| compact(path, home));
    let name = pin
        .filter(|pin| !pin.is_empty())
        .or_else(|| (!title.is_empty()).then_some(title.as_str()));
    let name_directory = name.map(
        |name| match home.filter(|home| !home.as_os_str().is_empty()) {
            Some(home) if name == "~" => home.to_path_buf(),
            Some(home) if name.starts_with("~/") => home.join(name[2..].trim_start_matches('/')),
            _ => tab_directory.join(name),
        },
    );
    let name = name.or(compact.as_deref()).unwrap_or("");
    let mut body = name.to_owned();
    // Sanitizing may make distinct paths display identically.
    if let (Some(directory), Some(compact)) = (&directory, &compact)
        && *directory != lexical(tab_directory)
        && name != compact
        && name_directory.is_some_and(|name| lexical(&name) != *directory)
    {
        let relative = relative(directory, &lexical(tab_directory));
        let relative = relative.to_string_lossy();
        let context = if relative.chars().count() < compact.chars().count() {
            clean(&relative)
        } else {
            compact.clone()
        };
        if !context.is_empty() && context != name {
            body.push_str(" · ");
            body.push_str(&context);
        }
    }
    if body.is_empty() {
        id.to_owned()
    } else {
        format!("{id}  {}", bounded(&body, MAX_PANE_NAME_CHARS))
    }
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|&character| pane_label_character(character))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn bounded(text: &str, maximum: usize) -> String {
    let chars = text.chars().collect::<Vec<_>>();
    if chars.len() <= maximum {
        return text.to_owned();
    }
    let left = maximum / 2;
    chars[..left]
        .iter()
        .chain(std::iter::once(&'…'))
        .chain(&chars[chars.len() - (maximum - left - 1)..])
        .collect()
}

fn local_directory(value: &str) -> Option<&Path> {
    let value = value
        .strip_prefix("file://")
        .and_then(|path| path.find('/').map(|slash| &path[slash..]))
        .unwrap_or(value);
    (!value.trim().is_empty() && Path::new(value).is_absolute()).then(|| Path::new(value))
}

fn lexical(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            _ => result.push(component.as_os_str()),
        }
    }
    result
}

fn compact(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home.filter(|home| !home.as_os_str().is_empty()) {
        if path == home {
            return "~".into();
        }
        if let Ok(tail) = path.strip_prefix(home) {
            return clean(&format!("~/{}", tail.display()));
        }
    }
    clean(&path.to_string_lossy())
}

fn relative(path: &Path, base: &Path) -> PathBuf {
    let path = path.components().collect::<Vec<_>>();
    let base = base.components().collect::<Vec<_>>();
    let common = path.iter().zip(&base).take_while(|(a, b)| a == b).count();
    let mut relative = PathBuf::new();
    for _ in common..base.len() {
        relative.push("..");
    }
    for component in &path[common..] {
        relative.push(component.as_os_str());
    }
    relative
}

#[cfg(test)]
mod tests {
    use super::*;

    fn available(title: &str, directory: &str) -> Metadata {
        Metadata::Available {
            title: title.into(),
            directory: directory.into(),
        }
    }

    fn meta_frame(revision: u64, title: &str, dir: &str) -> Vec<u8> {
        session::encode_server_message(&ServerMessage::Metadata(session::Metadata {
            revision,
            title: title.into(),
            working_directory: dir.into(),
        }))
        .unwrap()
    }

    #[test]
    fn observer_retries_admission_keeps_latest_and_releases_its_slot() {
        use std::os::unix::net::UnixListener;
        let root = crate::test_support::TempDir::new();
        let endpoint = root.join("pane.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let server = thread::spawn(move || {
            let (mut busy, _) = listener.accept().unwrap();
            busy.write_all(&session::encode_server_message(&ServerMessage::Busy).unwrap())
                .unwrap();
            drop(busy);
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = [0; session::HEADER_BYTES];
            stream.read_exact(&mut request).unwrap();
            assert_eq!(
                session::decode_client_message(&request).unwrap(),
                ClientMessage::ObserveMetadata
            );
            for frame in [
                session::encode_server_message(&ServerMessage::ObservingMetadata).unwrap(),
                meta_frame(7, "working", "/tmp/one"),
                meta_frame(8, "ready", "/tmp/two"),
            ] {
                stream.write_all(&frame).unwrap();
            }
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        });
        let observer = Observation::start(endpoint, Arc::new(Mutex::new(Metadata::Connecting)));
        let expected = available("ready", "/tmp/two");
        let converged = || *observer.metadata.lock().unwrap() == expected;
        let what = "metadata did not converge after Busy";
        crate::test_support::wait_until(what, Duration::from_secs(5), converged);
        drop(observer);
        server.join().unwrap();
    }

    #[test]
    fn observer_negotiation_obeys_one_total_deadline() {
        use crate::control::read_exact_before;
        use io::ErrorKind::{TimedOut, UnexpectedEof, WouldBlock};
        use std::{sync::mpsc::sync_channel, time::Instant};

        let root = crate::test_support::TempDir::new();
        let endpoint = root.join("slow.sock");
        let listener = std::os::unix::net::UnixListener::bind(&endpoint).unwrap();
        let observing = session::encode_server_message(&ServerMessage::ObservingMetadata).unwrap();
        let (ready, serving) = sync_channel(0);
        let startup = Duration::from_secs(5);
        let read = |stream: &mut UnixStream, bytes: &mut [u8], wait| {
            read_exact_before(stream, bytes, Instant::now() + wait, Instant::now)
        };
        let server = thread::spawn(move || {
            // Each delay fits in the first client's budget. Together they exceed it.
            let delay = Duration::from_millis(1250);
            ready.send(()).unwrap();
            let (mut s, _) = listener.accept().unwrap();
            read(&mut s, &mut [0; session::HEADER_BYTES], startup).unwrap();
            assert_eq!(read(&mut s, &mut [0], delay).unwrap_err().kind(), TimedOut);
            s.write_all(&observing).unwrap();
            match read(&mut s, &mut [0], delay).unwrap_err().kind() {
                UnexpectedEof => {}
                TimedOut => {
                    let _ = s.write_all(&meta_frame(1, "s", "/tmp"));
                }
                kind => panic!("unexpected first observer read error: {kind:?}"),
            }
            drop(s);

            ready.send(()).unwrap();
            let (mut s, _) = listener.accept().unwrap();
            read(&mut s, &mut [0; session::HEADER_BYTES], startup).unwrap();
            s.write_all(&observing).unwrap();
            s.write_all(&meta_frame(1, "one", "/tmp")).unwrap();
            let peer = read(&mut s, &mut [0], 2 * NEGOTIATION);
            assert_eq!(peer.unwrap_err().kind(), TimedOut);
            s.write_all(&meta_frame(2, "two", "/var")).unwrap();
        });
        let metadata = Mutex::new(Metadata::Connecting);
        serving.recv_timeout(startup).unwrap();
        let budget = Duration::from_secs(2);
        let err = observe_within(&endpoint, &Control::default(), &metadata, budget).unwrap_err();
        assert!(matches!(err.kind(), TimedOut | WouldBlock), "{err:?}");
        assert_eq!(*metadata.lock().unwrap(), Metadata::Connecting);

        serving.recv_timeout(startup).unwrap();
        let eof =
            observe_within(&endpoint, &Control::default(), &metadata, NEGOTIATION).unwrap_err();
        assert_eq!(eof.kind(), UnexpectedEof, "{eof:?}");
        server.join().unwrap();
        assert_eq!(*metadata.lock().unwrap(), available("two", "/var"));
    }

    fn label(pin: Option<&str>, title: &str, directory: &str) -> String {
        compose(
            "p1",
            true,
            pin,
            &available(title, directory),
            Path::new("/home/u/projects/eon"),
            Some(Path::new("/home/u")),
        )
    }

    #[test]
    fn precedence_and_lexical_directory_context() {
        let available = available("cargo test", "/opt/x");
        for (live, metadata, pin, expected) in [
            (false, &available, Some("Review"), "p1  Review · offline"),
            (false, &Metadata::Connecting, None, "p1  offline"),
            (true, &Metadata::Connecting, None, "p1  connecting"),
            (true, &Metadata::Unavailable, None, "p1  unavailable"),
        ] {
            let label = compose("p1", live, pin, metadata, Path::new("/"), None);
            assert_eq!(label, expected);
        }
        assert_eq!(
            label(Some("Review"), "cargo test", "/home/u/projects/eon"),
            "p1  Review"
        );
        assert_eq!(
            label(None, "cargo test", "file://host/home/u/projects/other"),
            "p1  cargo test · ../other"
        );
        assert_eq!(
            label(Some("Review"), "cargo test", "/home/u/projects/eon/src"),
            "p1  Review · src"
        );
        assert_eq!(
            label(None, "", "/home/u/projects/other"),
            "p1  ~/projects/other"
        );
        assert_eq!(label(None, "shell", "/home/u"), "p1  shell · ~");
        assert_eq!(label(None, "test", "/opt/x"), "p1  test · /opt/x");
        assert_eq!(
            label(None, "test", "/home/u/projects/eon/src/.."),
            "p1  test"
        );
        assert_eq!(label(None, "", ""), "p1");
        assert_eq!(
            label(Some("~/projects/other"), "", "/home/u/projects/other"),
            "p1  ~/projects/other"
        );
    }

    #[test]
    fn directory_names_do_not_repeat_equivalent_context() {
        for (name, directory) in [
            ("/home/u/projects/other", "/home/u/projects/other"),
            ("/home/u/projects/eon/../other/./", "/home/u/projects/other"),
            ("~/projects/other", "/home/u/projects/other"),
            ("~/projects/other", "/home/u/projects/other "),
            ("~/projects/other", "/home/u/projects/oth\u{202e}er"),
            ("~//projects/other", "/home/u/projects/other"),
            ("~/projects/eon/../other/", "/home/u/projects/other/./"),
            ("../other", "/home/u/projects/other"),
            ("../eon/../other/", "/home/u/projects/other"),
            ("./src/../src", "/home/u/projects/eon/src"),
            ("/home/u", "/home/u"),
            ("~", "/home/u"),
            ("../..", "/home/u"),
            ("/opt/x/../x", "/opt/x"),
        ] {
            assert_eq!(label(None, name, directory), format!("p1  {name}"));
            assert_eq!(
                label(Some(name), "cargo test", directory),
                format!("p1  {name}")
            );
        }
        assert_eq!(
            label(None, "../other2", "/home/u/projects/other"),
            "p1  ../other2 · ../other"
        );
        assert_eq!(
            label(Some("~//opt/x"), "", "/opt/x"),
            "p1  ~//opt/x · /opt/x"
        );
    }

    #[test]
    fn untrusted_text_is_disarmed_and_visibly_bounded() {
        assert_eq!(label(None, "\u{202e}cargo\u{200b}\n", ""), "p1  cargo");
        assert_eq!(
            label(None, "\u{202e}\n", "/home/u/projects/eon"),
            "p1  ~/projects/eon"
        );
        let full = label(Some(&"界".repeat(80)), "", "/home/u/projects/other");
        assert_eq!(full.strip_prefix("p1  ").unwrap().chars().count(), 80);
        assert!(full.contains('…'));
        assert!(full.len() <= 450);
        assert!(label(None, &"界".repeat(1000), "").contains('…'));
    }

    #[test]
    fn pane_label_character_matches_orbit_cleaner() {
        for character in '\0'..=char::MAX {
            let invisible = orbit_protocol::management::invisible_character(character);
            if character.is_control() {
                assert!(!invisible, "U+{:04X}", u32::from(character));
            }
            assert_eq!(
                pane_label_character(character),
                !character.is_control() && !invisible,
                "U+{:04X}",
                u32::from(character)
            );
        }
    }
}
