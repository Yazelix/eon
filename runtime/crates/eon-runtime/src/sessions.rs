use super::{
    cli::Inputs,
    control::failure,
    diagnostics::{self, DiagnosticLog},
    managed_environment, platform,
    private_file::{self, Access, Kind, PrivateLock, owned},
    supervisor::{
        LaunchMode, SESSION_CLEANUP_TIMEOUT, effective_uid, status_code, stop,
        validate_private_directory,
    },
};
use eon_workspace_protocol::v53::{
    Failure, MAX_APP_BYTES, MAX_HISTORY_TEXT_BYTES, MAX_NAME_BYTES, MAX_OTHER_RECORDS,
    MAX_PASTE_BYTES, MAX_SESSIONS, MAX_STATUS_MESSAGE_BYTES, MAX_TERMINAL_METADATA_BYTES,
    MAX_TERMINAL_TEXT_BYTES, MAX_TITLE_BYTES,
};
use orbit_protocol::management::{
    self as management, ClientMessage as ManagementClientMessage, EndpointIdentity, HistoryText,
    LeaseInput, LiveIdentity, ObjectIdentity, ProcessOutcome, ProgramStatus,
    Record as ManagementRecord, Refusal, ServerMessage as ManagementServerMessage,
    TerminationReason, Tombstone, VisibleText,
};
use std::io::ErrorKind::{BrokenPipe, ConnectionReset, Interrupted, WouldBlock};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        net::UnixStream,
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

pub(super) fn session_number(value: &str) -> Option<usize> {
    management::terminal_number(value)?.try_into().ok()
}

fn managed_session_number(value: &str) -> Result<usize, String> {
    session_number(value).ok_or_else(|| format!("invalid terminal identity {value:?}"))
}

struct RecordSnapshot {
    object: ObjectIdentity,
    record: ManagementRecord,
}

struct ReadyClaim {
    file: fs::File,
    path: PathBuf,
    object: ObjectIdentity,
}

impl ReadyClaim {
    fn create(path: &Path) -> Result<Self, String> {
        let parent = path
            .parent()
            .ok_or_else(|| format!("terminal record {} has no parent", path.display()))?;
        validate_private_directory(parent)?;
        let file =
            private_file::create(path).map_err(|error| format!("terminal Ready claim: {error}"))?;
        let metadata = file.metadata().map_err(|error| {
            format!(
                "cannot inspect terminal Ready claim {}: {error}",
                path.display()
            )
        })?;
        let claim = Self {
            object: object_identity(&metadata),
            file,
            path: path.to_path_buf(),
        };
        if !claim.exact_path_is_empty()? {
            return Err(format!(
                "terminal Ready claim {} changed while it was created",
                path.display()
            ));
        }
        Ok(claim)
    }

    fn retains_path(&self) -> Result<bool, String> {
        let current = match fs::symlink_metadata(&self.path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => {
                return Err(format!(
                    "cannot revalidate terminal Ready claim {}: {error}",
                    self.path.display()
                ));
            }
        };
        Ok(owned(&current, Kind::File) && object_identity(&current) == self.object)
    }

    fn exact_path_is_empty(&self) -> Result<bool, String> {
        let metadata = self.file.metadata().map_err(|error| {
            format!(
                "cannot inspect terminal Ready claim {}: {error}",
                self.path.display()
            )
        })?;
        if !owned(&metadata, Kind::File) || object_identity(&metadata) != self.object {
            return Err(format!(
                "terminal Ready claim {} changed while retained",
                self.path.display()
            ));
        }
        Ok(metadata.len() == 0 && self.retains_path()?)
    }

    fn lock_for_rollback(
        &self,
        deadline: Instant,
        wait: &mut dyn FnMut(Instant),
    ) -> Result<bool, String> {
        let busy = |error: &_| matches!(error, fs::TryLockError::WouldBlock);
        let pause = |_| wait(poll_step(deadline));
        platform::retry_pausing(deadline, busy, || self.file.try_lock(), Instant::now, pause)
            .map_err(|error| match error {
                fs::TryLockError::WouldBlock => {
                    format!("terminal Ready claim {} remained busy", self.path.display())
                }
                fs::TryLockError::Error(error) => format!(
                    "cannot lock terminal Ready claim {}: {error}",
                    self.path.display()
                ),
            })?;
        self.exact_path_is_empty()
    }

    fn remove_empty(&self) -> Result<(), String> {
        if !self.lock_for_rollback(Instant::now(), &mut |_| {})? {
            return Err(format!(
                "terminal Ready claim {} changed before cleanup",
                self.path.display()
            ));
        }
        fs::remove_file(&self.path).map_err(|error| {
            format!(
                "cannot remove terminal Ready claim {}: {error}",
                self.path.display()
            )
        })
    }
}

impl Drop for ReadyClaim {
    fn drop(&mut self) {
        let _ = self.remove_empty();
    }
}

pub(super) struct ManagedCandidate {
    number: usize,
    endpoint: PathBuf,
    record_path: PathBuf,
    record: ObjectIdentity,
    pub(super) identity: LiveIdentity,
}

fn artifact_path(endpoint: &Path, suffix: &str) -> PathBuf {
    let mut path = endpoint.as_os_str().to_os_string();
    path.push(suffix);
    path.into()
}

fn object_identity(metadata: &fs::Metadata) -> ObjectIdentity {
    ObjectIdentity {
        device: metadata.dev(),
        inode: metadata.ino(),
    }
}

fn read_management_record(path: &Path) -> Result<Option<RecordSnapshot>, String> {
    let Some((bytes, (device, inode, ..))) =
        private_file::read(path, management::MAX_RECORD_BYTES)?
    else {
        return Ok(None);
    };
    let record = management::decode_record(&bytes)
        .map_err(|error| format!("invalid terminal record {}: {error}", path.display()))?;
    let object = ObjectIdentity { device, inode };
    Ok(Some(RecordSnapshot { object, record }))
}

fn endpoint_matches(path: &Path, expected: &EndpointIdentity) -> Result<(), String> {
    if expected.path != path.as_os_str().as_bytes() {
        return Err(format!(
            "terminal identity names endpoint {}, expected {}",
            Path::new(OsStr::from_bytes(&expected.path)).display(),
            path.display()
        ));
    }
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        format!(
            "cannot inspect terminal endpoint {}: {error}",
            path.display()
        )
    })?;
    if !owned(&metadata, Kind::Socket) || object_identity(&metadata) != expected.object {
        return Err(format!(
            "terminal endpoint {} does not match its owned mode-0600 socket identity",
            path.display()
        ));
    }
    Ok(())
}

fn validate_management_identity(
    identity: &LiveIdentity,
    component_generation: &str,
    expected_run: Option<&str>,
    require_live_endpoints: bool,
) -> Result<(usize, PathBuf), String> {
    let number = managed_session_number(&identity.session_id)?;
    if expected_run.is_some_and(|expected| identity.run_id != expected) {
        return Err("terminal record reports a different run identity".into());
    }
    if identity.component_generation != component_generation {
        return Err(format!(
            "terminal record reports component generation {}, expected {component_generation}",
            identity.component_generation
        ));
    }
    if identity.record_generation != management::RECORD_GENERATION
        || identity.management_generation != management::VERSION
    {
        return Err("terminal record reports an unsupported management generation".into());
    }
    if identity.uid != effective_uid() {
        return Err(format!(
            "terminal record reports UID {}, expected {}",
            identity.uid,
            effective_uid()
        ));
    }
    let presentation = PathBuf::from(OsStr::from_bytes(&identity.presentation.path));
    let runtime = presentation
        .parent()
        .ok_or_else(|| "terminal presentation endpoint has no parent".to_string())?;
    if presentation != super::workspace::terminal_endpoint(runtime, number) {
        return Err(format!(
            "terminal identity {} uses unexpected presentation endpoint {}",
            identity.session_id,
            presentation.display()
        ));
    }
    let management_path = artifact_path(&presentation, ".management");
    if identity.management.path != management_path.as_os_str().as_bytes() {
        return Err(format!(
            "terminal identity {} uses an unexpected management endpoint",
            identity.session_id
        ));
    }
    if require_live_endpoints {
        endpoint_matches(&presentation, &identity.presentation)?;
        endpoint_matches(&management_path, &identity.management)?;
    }
    Ok((number, presentation))
}

fn operation_timeout(deadline: Instant, operation: &str) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| format!("{operation} exceeded its deadline"))
}

enum WaitError {
    Pending(String),
    Failed(String),
}

impl From<String> for WaitError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl From<&str> for WaitError {
    fn from(error: &str) -> Self {
        Self::Failed(error.into())
    }
}

fn wait_error(error: WaitError) -> String {
    match error {
        WaitError::Pending(error) | WaitError::Failed(error) => error,
    }
}

fn wait_timeout(deadline: Instant, operation: &str) -> Result<Duration, WaitError> {
    operation_timeout(deadline, operation).map_err(WaitError::Pending)
}

/// How long one startup poll waits, never past `deadline`.
fn poll_step(deadline: Instant) -> Instant {
    (Instant::now() + Duration::from_millis(25)).min(deadline)
}

/// A `wait` for a start or rollback that serves nothing meanwhile.
pub(super) fn sleep_until(until: Instant) {
    if let Some(left) = until.checked_duration_since(Instant::now()) {
        thread::sleep(left);
    }
}

pub(super) use eon_process::socket::{bound_io, connect_unix_stream};

fn read_management_response(
    stream: &mut UnixStream,
    deadline: Instant,
    operation: &str,
) -> Result<Option<ManagementServerMessage>, String> {
    let mut started = false;
    let mut read_exact = |mut bytes: &mut [u8], context: &str| -> Result<bool, String> {
        while !bytes.is_empty() {
            let timeout = operation_timeout(deadline, operation)?;
            bound_io(stream, stream.set_read_timeout(Some(timeout)))
                .map_err(|error| format!("cannot bound {operation}: {error}"))?;
            match stream.read(bytes) {
                // The peer closed first: `None`. Linux resets a lease whose request went unread.
                Ok(0) if !started => return Ok(false),
                Err(error) if !started && error.kind() == ConnectionReset => return Ok(false),
                Ok(0) => return Err(format!("{context}: unexpected end of file")),
                Ok(read) => (bytes, started) = (&mut bytes[read..], true),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(format!("{context}: {error}")),
            }
        }
        Ok(true)
    };
    let mut bytes = vec![0; management::HEADER_BYTES];
    if !read_exact(&mut bytes, "cannot read terminal management result")? {
        return Ok(None);
    }
    let length = management::server_message_len(&bytes)
        .map_err(|error| format!("invalid terminal management result: {error}"))?
        .ok_or("incomplete terminal management header")?;
    bytes.resize(length, 0);
    read_exact(
        &mut bytes[management::HEADER_BYTES..],
        "cannot read complete terminal management result",
    )?;
    management::decode_server_message(&bytes)
        .map(Some)
        .map_err(|error| format!("invalid terminal management result: {error}"))
}

fn validate_management_peer(
    (process_id, uid): (libc::pid_t, libc::uid_t),
    identity: &LiveIdentity,
) -> Result<(), String> {
    if u32::try_from(process_id).ok() != Some(identity.process_id) || uid != identity.uid {
        return Err("terminal management peer differs from its Ready process identity".into());
    }
    let process = platform::process(identity.process_id)?
        .ok_or("cannot validate terminal process identity: no such process")?;
    if process.start != identity.process_start {
        return Err("terminal process start differs from its Ready identity".into());
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum LeaseAcquisition {
    Acquired,
    Busy,
}

/// Validates and acquires one stream, after the record and endpoints were checked.
fn acquire_management_lease(
    stream: &mut UnixStream,
    expected: &LiveIdentity,
    record: ObjectIdentity,
    deadline: Instant,
) -> Result<LeaseAcquisition, String> {
    let unavailable = "cannot validate terminal management peer credentials";
    let sent = match platform::peer_identity(&*stream) {
        Ok(peer) => {
            validate_management_peer(peer, expected)?;
            let timeout = operation_timeout(deadline, "terminal lease acquisition")?;
            bound_io(stream, stream.set_write_timeout(Some(timeout)))
                .map_err(|error| format!("cannot bound terminal lease acquisition: {error}"))?;
            let request = management::encode_client_message(&ManagementClientMessage::Acquire {
                expected: expected.clone(),
                record,
            })
            .map_err(|error| format!("cannot encode terminal lease request: {error}"))?;
            stream
                .write_all(&request)
                .map_err(|error| format!("cannot send terminal lease request: {error}"))
        }
        #[cfg(target_os = "macos")]
        Err(error) if error.raw_os_error() == Some(libc::ENOTCONN) => Err(unavailable.into()),
        Err(_) => return Err(unavailable.into()),
    };
    // Busy can precede peer validation or Acquire: Darwin loses LOCAL_PEERPID on close.
    let reply = read_management_response(stream, deadline, "terminal lease acquisition");
    if matches!(&reply, Ok(Some(ManagementServerMessage::Busy))) {
        return Ok(LeaseAcquisition::Busy);
    }
    sent?;
    match reply?.ok_or("cannot read terminal management result: unexpected end of file")? {
        ManagementServerMessage::Lease(identity) if &identity == expected => {}
        ManagementServerMessage::Failure(failure) => {
            return Err(format!(
                "terminal rejected lease acquisition: {}",
                failure.detail
            ));
        }
        _ => return Err("terminal returned the wrong lease result".into()),
    }
    Ok(LeaseAcquisition::Acquired)
}

/// Leases `candidate`, whose Orbit log is found in `orbit_logs` when given.
fn acquire_management(
    candidate: ManagedCandidate,
    orbit_logs: Option<&Path>,
    deadline: Instant,
) -> Result<RunningSession, String> {
    #[cfg(test)]
    crate::fixtures::assert_not_update_validator("an Orbit lease");
    let mut retried = false;
    let stream = loop {
        let current = read_management_record(&candidate.record_path)?.ok_or_else(|| {
            format!(
                "terminal record {} disappeared",
                candidate.record_path.display()
            )
        })?;
        if current.object != candidate.record
            || current.record != ManagementRecord::Live(candidate.identity.clone())
        {
            return Err(format!(
                "terminal record {} changed before lease acquisition",
                candidate.record_path.display()
            ));
        }
        let management_path = Path::new(OsStr::from_bytes(&candidate.identity.management.path));
        endpoint_matches(management_path, &candidate.identity.management)?;
        let _ = operation_timeout(deadline, "terminal lease acquisition")?;
        let mut stream = connect_unix_stream(management_path).map_err(|error| {
            format!(
                "cannot connect to terminal management endpoint {}: {error}",
                management_path.display()
            )
        })?;
        match acquire_management_lease(
            &mut stream,
            &candidate.identity,
            candidate.record,
            deadline,
        )? {
            LeaseAcquisition::Acquired => break stream,
            LeaseAcquisition::Busy if !retried => {
                // Orbit's host loop reaches our old lease's EOF before it accepts the retry.
                drop(stream);
                retried = true;
            }
            LeaseAcquisition::Busy => {
                return Err(format!(
                    "terminal run {} is already managed",
                    candidate.identity.run_id
                ));
            }
        }
    };
    bound_io(&stream, stream.set_read_timeout(None))
        .and_then(|()| bound_io(&stream, stream.set_write_timeout(None)))
        .and_then(|()| stream.set_nonblocking(true))
        .map_err(|error| format!("cannot configure terminal management lease: {error}"))?;
    Ok(candidate.with_lease(stream, orbit_logs))
}

impl ManagedCandidate {
    fn with_lease(self, stream: UnixStream, orbit_logs: Option<&Path>) -> RunningSession {
        let orbit_log = orbit_logs.map(|directory| {
            diagnostics::orbit_log_path(
                directory,
                &self.identity.component_generation,
                &self.identity.session_id,
                &self.identity.run_id,
            )
        });
        RunningSession {
            number: self.number,
            id: self.identity.session_id.clone(),
            endpoint: self.endpoint,
            record: self.record_path,
            record_object: self.record,
            identity: self.identity,
            orbit_log,
            origin_build: None,
            presentation_protocols: None,
            lease: stream,
            request: None,
            clock: Clock(None),
            answered_status: None,
            answered_status_observed: None,
            answered_leave: None,
            naming: None,
            stop_sent: false,
            reap: Reap::Idle,
            default_shell: false,
            child: None,
            finished: None,
        }
    }
}

/// Marks a pending tab's pair, whose terminal `endpoint` names, until its tab
/// commits: a recovery stops a marked pair instead of adopting it as a pane
/// (EON-C18).
pub(super) fn pending_pair_marker(endpoint: &Path) -> PathBuf {
    artifact_path(endpoint, ".pending")
}

pub(super) fn mark_pending_pair(endpoint: &Path) -> Result<(), String> {
    let marker = pending_pair_marker(endpoint);
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&marker)
        .map(drop)
        .map_err(|error| format!("cannot mark pending pair {}: {error}", marker.display()))
}

/// Whether a launch at `endpoint` still has its management record. A failed
/// start whose rollback could not confirm cleanup keeps it, and its terminal
/// may still be running.
pub(super) fn launch_record_remains(endpoint: &Path) -> bool {
    fs::symlink_metadata(artifact_path(endpoint, ".record")).is_ok()
}

/// Whether a launch at `endpoint` still holds its terminal number: its
/// management record, presentation endpoint or management endpoint remains.
/// A retained start's Orbit keeps its sockets even without a record.
pub(super) fn launch_holds_number(endpoint: &Path) -> io::Result<bool> {
    for path in [
        artifact_path(endpoint, ".record"),
        endpoint.to_path_buf(),
        artifact_path(endpoint, ".management"),
    ] {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => return result.map(|_| true),
        }
    }
    Ok(false)
}

pub(super) fn settle_pending_pair(endpoint: &Path) -> Result<(), String> {
    let marker = pending_pair_marker(endpoint);
    match fs::remove_file(&marker) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!(
            "cannot clear pending pair marker {}: {error}",
            marker.display()
        )),
        _ => Ok(()),
    }
}

#[derive(Clone, Copy)]
enum PairCleanup {
    WithRecord,
    RecoverySweep,
}
fn cleanup_record(
    path: &Path,
    expected: ObjectIdentity,
    pair_cleanup: PairCleanup,
) -> Result<(), String> {
    cleanup_record_with(path, expected, false, pair_cleanup, || {})
}

fn cleanup_record_with(
    path: &Path,
    expected: ObjectIdentity,
    locked: bool,
    pair_cleanup: PairCleanup,
    before_unlink: impl FnOnce(),
) -> Result<(), String> {
    let shown = path.display();
    let lock = (!locked)
        .then(|| PrivateLock::acquire(path, Access::Write, false, Instant::now()))
        .transpose()
        .map_err(|e| format!("cannot lock ended terminal record {shown}: {e}"))?;
    let metadata = fs::symlink_metadata(path)
        .map_err(|e| format!("cannot inspect ended terminal record {shown}: {e}"))?;
    let locked_other = lock
        .as_ref()
        .is_some_and(|l| l.metadata().ok().as_ref().map(object_identity) != Some(expected));
    if locked_other || !owned(&metadata, Kind::File) || object_identity(&metadata) != expected {
        return Err(format!(
            "ended terminal record {shown} changed before cleanup"
        ));
    }
    // Remove ancillary pair artifacts before deleting the record so a retry
    // after a cleanup failure never loses a known terminal outcome.
    if let PairCleanup::WithRecord = pair_cleanup
        && let Some(endpoint) = path.as_os_str().as_bytes().strip_suffix(b".record")
    {
        let endpoint = Path::new(OsStr::from_bytes(endpoint));
        super::pair::terminal_ended(endpoint)?;
        settle_pending_pair(endpoint)?;
    }
    before_unlink();
    fs::remove_file(path).map_err(|e| format!("cannot remove ended terminal record {shown}: {e}"))
}

fn recorded_process_is_dead(identity: &LiveIdentity) -> Result<bool, String> {
    let Some(process) = platform::process(identity.process_id)? else {
        return Ok(true);
    };
    if process.start != identity.process_start {
        return Err("terminal process start differs from its Ready identity".into());
    }
    Ok(process.ended)
}

fn remove_dead_endpoint(expected: &EndpointIdentity) -> Result<(), String> {
    let path = Path::new(OsStr::from_bytes(&expected.path));
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "cannot inspect dead terminal endpoint {}: {error}",
                path.display()
            ));
        }
    };
    if !owned(&metadata, Kind::Socket) || object_identity(&metadata) != expected.object {
        return Err(format!(
            "dead terminal endpoint {} changed before cleanup",
            path.display()
        ));
    }
    fs::remove_file(path).map_err(|error| {
        format!(
            "cannot remove dead terminal endpoint {}: {error}",
            path.display()
        )
    })
}

fn retire_dead_run(
    record: &Path,
    object: ObjectIdentity,
    identity: &LiveIdentity,
    child: Option<&mut Child>,
    deadline: Instant,
    pair_cleanup: PairCleanup,
) -> Result<Option<ProcessOutcome>, WaitError> {
    remove_dead_endpoints(identity)?;
    let host_outcome = reap_child_process(child, identity, deadline)?;
    cleanup_record(record, object, pair_cleanup)?;
    Ok(host_outcome)
}

fn remove_dead_endpoints(identity: &LiveIdentity) -> Result<(), String> {
    remove_dead_endpoint(&identity.presentation)?;
    remove_dead_endpoint(&identity.management)
}

#[cfg(test)]
pub(super) fn recover_sessions(
    runtime: &Path,
    mode: LaunchMode,
    component_generation: &str,
    orbit_logs: Option<&Path>,
    deadline: Instant,
) -> Result<(Vec<RunningSession>, bool), String> {
    let sessions = acquire_runs(
        startup_candidates(runtime, mode, component_generation, deadline)?,
        orbit_logs,
        deadline,
    )?;
    settle_recovered_sessions(runtime, sessions, deadline, false)
}

pub(super) fn settle_recovered_sessions(
    runtime: &Path,
    sessions: Vec<RunningSession>,
    deadline: Instant,
    retain_picker: bool,
) -> Result<(Vec<RunningSession>, bool), String> {
    // A pending tab's pair is stopped, never adopted as a pane (EON-C18); a
    // committed tab's Files carries no marker and recovers as a pane.
    let (pairs, sessions): (Vec<_>, Vec<_>) = sessions.into_iter().partition(|session| {
        !retain_picker
            && fs::symlink_metadata(pending_pair_marker(&session.endpoint))
                .is_ok_and(|metadata| owned(&metadata, Kind::File))
    });
    let recovered_pair = !pairs.is_empty();
    for mut pair in pairs {
        stop_managed_sessions(
            std::slice::from_mut(&mut pair),
            operation_timeout(deadline, "stale pending pair cleanup")?,
        )?;
    }
    // Keep the ready marker of a live fzf. Startup requests belong to the
    // previous supervisor and expire even when their terminal is adopted; a
    // tokenless Files Tab search's `.quick.<token>.pending` ticket is removed
    // too, so a search still starting on adoption exits back to Files.
    let live = sessions
        .iter()
        .map(|session| session.endpoint.clone())
        .collect::<HashSet<_>>();
    for entry in fs::read_dir(runtime).map_err(|error| {
        format!(
            "cannot list terminal runtime {}: {error}",
            runtime.display()
        )
    })? {
        let path = entry
            .map_err(|error| format!("cannot inspect terminal runtime entry: {error}"))?
            .path();
        let canonical = |endpoint: &Path| {
            endpoint.extension() == Some(OsStr::new("sock"))
                && endpoint
                    .file_stem()
                    .and_then(OsStr::to_str)
                    .is_some_and(|stem| {
                        session_number(stem).is_some() || (!retain_picker && stem == "orbit")
                    })
        };
        if let Some(endpoint) = path.as_os_str().as_bytes().strip_suffix(b".pending")
            && canonical(Path::new(OsStr::from_bytes(endpoint)))
        {
            if fs::symlink_metadata(&path).is_ok_and(|metadata| owned(&metadata, Kind::File)) {
                settle_pending_pair(Path::new(OsStr::from_bytes(endpoint)))?;
            }
        } else if let Some((endpoint, kind)) = crate::pair::marker_endpoint(&path)
            && canonical(&endpoint)
            && (kind == crate::pair::MarkerKind::Pending || !live.contains(&endpoint))
            // The quick-search producer uses the ordinary file creation mode and umask.
            && fs::symlink_metadata(&path)
                .is_ok_and(|metadata| metadata.is_file() && metadata.uid() == effective_uid())
        {
            crate::pair::remove_marker(&path)?;
        }
    }
    Ok((sessions, recovered_pair))
}

pub(super) fn acquire_generation_sessions(
    runtime: &Path,
    mode: LaunchMode,
    component_generation: &str,
    owned: &[RunningSession],
    orbit_logs: Option<&Path>,
    deadline: Instant,
) -> Result<Vec<RunningSession>, String> {
    acquire_runs(
        untracked_runs(runtime, mode, component_generation, owned, deadline)?,
        orbit_logs,
        deadline,
    )
}

/// Discovers untracked runs without leasing them; listing never consents to stop.
pub(super) fn untracked_runs(
    runtime: &Path,
    mode: LaunchMode,
    component_generation: &str,
    owned: &[RunningSession],
    deadline: Instant,
) -> Result<Vec<ManagedCandidate>, String> {
    discover_untracked_runs(
        runtime,
        mode,
        component_generation,
        owned,
        deadline,
        PairCleanup::WithRecord,
        |_| {},
    )
}

/// Discovery may inspect an additional tombstone. Count only surviving live
/// candidates, before taking any lease or interpreting a damaged checkpoint.
pub(super) fn check_live_bound(count: usize) -> Result<(), String> {
    let limit = MAX_SESSIONS;
    if count > limit {
        return Err(format!(
            "capacity: recovery discovered {count} live terminals; limit is {limit}"
        ));
    }
    Ok(())
}

pub(super) fn startup_candidates(
    runtime: &Path,
    mode: LaunchMode,
    component_generation: &str,
    deadline: Instant,
) -> Result<Vec<ManagedCandidate>, String> {
    // Workspace startup settles markers in the guarded sweep after checkpoint inspection.
    let pair_cleanup = match mode {
        LaunchMode::Workspace => PairCleanup::RecoverySweep,
        LaunchMode::Terminal => PairCleanup::WithRecord,
    };
    let candidates = discover_untracked_runs(
        runtime,
        mode,
        component_generation,
        &[],
        deadline,
        pair_cleanup,
        |_| {},
    )?;
    check_live_bound(candidates.len())?;
    Ok(candidates)
}

/// Reconciles an ended run's tombstone by waiting for its endpoints to go,
/// reaping its child and removing its record.
fn reconcile_tombstone(
    record_path: &Path,
    object: ObjectIdentity,
    tombstone: &Tombstone,
    component_generation: &str,
    deadline: Instant,
    pair_cleanup: PairCleanup,
) -> Result<(), String> {
    let (_, endpoint) =
        validate_management_identity(&tombstone.identity, component_generation, None, false)?;
    if artifact_path(&endpoint, ".record") != record_path {
        return Err(format!(
            "ended terminal record {} has the wrong identity path",
            record_path.display()
        ));
    }
    wait_endpoints_removed(&tombstone.identity, "ended terminal cleanup", deadline)
        .map_err(wait_error)?;
    recorded_process_is_dead(&tombstone.identity)?;
    reap_untracked_child(&tombstone.identity, deadline).map_err(wait_error)?;
    cleanup_record(record_path, object, pair_cleanup)
}

/// Reconciles the run from the first read if it ended during endpoint validation.
/// Orbit publishes its tombstone before removing its endpoints (ORB-C13), so
/// discovery needs only one fresh read.
fn reconcile_if_ended(
    record_path: &Path,
    object: ObjectIdentity,
    identity: &LiveIdentity,
    component_generation: &str,
    deadline: Instant,
    pair_cleanup: PairCleanup,
) -> Result<bool, String> {
    let Some(fresh) = read_management_record(record_path)? else {
        return Ok(false);
    };
    match fresh.record {
        ManagementRecord::Tombstone(tombstone) if tombstone.identity == *identity => {
            reconcile_tombstone(
                record_path,
                fresh.object,
                &tombstone,
                component_generation,
                deadline,
                pair_cleanup,
            )?;
            Ok(true)
        }
        ManagementRecord::Live(current) if current == *identity && fresh.object == object => {
            if !recorded_process_is_dead(identity)? {
                return Ok(false);
            }
            retire_dead_run(record_path, object, identity, None, deadline, pair_cleanup)
                .map_err(wait_error)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// As `untracked_runs`, with a hook after checking a host's liveness and before
/// checking its endpoints.
fn discover_untracked_runs(
    runtime: &Path,
    mode: LaunchMode,
    component_generation: &str,
    owned: &[RunningSession],
    deadline: Instant,
    pair_cleanup: PairCleanup,
    mut before_endpoint_check: impl FnMut(&LiveIdentity),
) -> Result<Vec<ManagedCandidate>, String> {
    let mut paths = fs::read_dir(runtime)
        .map_err(|error| {
            format!(
                "cannot list terminal runtime {}: {error}",
                runtime.display()
            )
        })?
        .filter_map(|entry| match entry {
            Ok(entry) if entry.file_name().as_bytes().ends_with(b".record") => {
                Some(Ok(entry.path()))
            }
            Ok(_) => None,
            Err(error) => Some(Err(format!(
                "cannot inspect terminal entry in {}: {error}",
                runtime.display()
            ))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if paths.len() > MAX_SESSIONS + 1 {
        return Err(format!(
            "terminal runtime {} exceeds the {}-record recovery limit",
            runtime.display(),
            MAX_SESSIONS + 1
        ));
    }
    paths.sort_by(|left, right| {
        left.as_os_str()
            .as_bytes()
            .cmp(right.as_os_str().as_bytes())
    });

    let mut candidates = Vec::new();
    let mut numbers = HashSet::new();
    for record_path in paths {
        if owned.iter().any(|session| session.record == record_path) {
            continue;
        }
        operation_timeout(deadline, "terminal recovery")?;
        let snapshot = read_management_record(&record_path)?
            .ok_or_else(|| format!("terminal record {} disappeared", record_path.display()))?;
        let identity = match snapshot.record {
            ManagementRecord::Live(identity) => identity,
            ManagementRecord::Tombstone(tombstone) => {
                reconcile_tombstone(
                    &record_path,
                    snapshot.object,
                    &tombstone,
                    component_generation,
                    deadline,
                    pair_cleanup,
                )?;
                continue;
            }
        };
        let (number, endpoint) =
            validate_management_identity(&identity, component_generation, None, false)?;
        if artifact_path(&endpoint, ".record") != record_path {
            return Err(format!(
                "terminal record {} has the wrong presentation identity",
                record_path.display()
            ));
        }
        if recorded_process_is_dead(&identity)? {
            retire_dead_run(
                &record_path,
                snapshot.object,
                &identity,
                None,
                deadline,
                pair_cleanup,
            )
            .map_err(wait_error)?;
            continue;
        }
        before_endpoint_check(&identity);
        if let Err(error) =
            validate_management_identity(&identity, component_generation, None, true)
        {
            if reconcile_if_ended(
                &record_path,
                snapshot.object,
                &identity,
                component_generation,
                deadline,
                pair_cleanup,
            )? {
                continue;
            }
            return Err(error);
        }
        let candidate = ManagedCandidate {
            number,
            endpoint,
            record_path,
            record: snapshot.object,
            identity,
        };
        if !numbers.insert(number) {
            return Err(format!(
                "duplicate live terminal identity terminal-{number}"
            ));
        }
        candidates.push(candidate);
    }
    candidates.sort_by_key(|candidate| candidate.number);
    if mode == LaunchMode::Terminal && candidates.len() > 1 {
        return Err("eonbase cannot recover more than one live terminal".into());
    }

    Ok(candidates)
}

pub(super) fn acquire_runs(
    candidates: Vec<ManagedCandidate>,
    orbit_logs: Option<&Path>,
    deadline: Instant,
) -> Result<Vec<RunningSession>, String> {
    candidates
        .into_iter()
        .map(|candidate| acquire_management(candidate, orbit_logs, deadline))
        .collect()
}

pub(super) struct RunningSession {
    pub(super) number: usize,
    pub(super) id: String,
    pub(super) endpoint: PathBuf,
    record: PathBuf,
    record_object: ObjectIdentity,
    identity: LiveIdentity,
    pub(super) orbit_log: Option<PathBuf>,
    origin_build: Option<String>,
    presentation_protocols: Option<[u16; 2]>,
    /// This Runtime is the lease's one reader and keeps at most one request
    /// in flight on it (EON-C31 Polling).
    lease: UnixStream,
    request: Option<LeaseRequest>,
    /// When a complete reply frame is first observed.
    clock: Clock,
    /// A whole `ProgramStatus` reply and its original deadline, kept for the
    /// attention poller when a read or send waited behind it.
    answered_status: Option<(Vec<u8>, Instant)>,
    /// When the kept `ProgramStatus` frame was first observed.
    answered_status_observed: Option<Instant>,
    answered_leave: Option<(u64, Result<bool, String>)>,
    /// The last `AttachAllow` outcome for the presenting Venus (EON-C11).
    naming: Option<Naming>,
    stop_sent: bool,
    /// Non-blocking reconciliation state once the lease closes.
    reap: Reap,
    /// This Runtime started it with the window's default shell; a recovered
    /// run's start is unknown (EON-C11 busy terminals).
    pub(super) default_shell: bool,
    child: Option<Child>,
    finished: Option<SessionEnd>,
}

/// The monotonic time a complete reply frame is first observed; `None` reads
/// `Instant::now()` and `Some` is a test-pinned instant.
#[derive(Clone, Copy)]
struct Clock(Option<Instant>);

impl Clock {
    fn now(self) -> Instant {
        self.0.unwrap_or_else(Instant::now)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reap {
    Idle,
    Pending(Instant),
    Reported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SessionEnd {
    Managed(TerminationReason, ProcessOutcome),
    OwnerLost(Option<ProcessOutcome>),
}

impl SessionEnd {
    pub(super) fn status(self) -> i32 {
        match self {
            Self::Managed(_, outcome) => outcome_status(outcome),
            Self::OwnerLost(_) => 1,
        }
    }
}

/// The one request in flight on a lease: what it asks, so its reply is never
/// read as another request's, the request bytes not yet written, the reply
/// bytes read so far, and its deadline.
struct LeaseRequest {
    kind: RequestKind,
    unsent: Vec<u8>,
    reply: Vec<u8>,
    deadline: Instant,
    /// When the complete reply frame was first observed.
    observed: Option<Instant>,
    clock: Clock,
    reader: Reader,
}

/// Who finishes a request's bytes.
enum Reader {
    /// The supervisor, on the lease.
    Lease,
    /// A drainer, which owns the request's bytes until it returns.
    Drainer(Drainer),
    /// A drainer that failed or saw the lease close. Its outcome stands for
    /// the request's life: the lease, which it may have left mid-reply, is
    /// never read for the request again.
    Ended(ReplyProgress),
}

type DrainerReply = (Vec<u8>, Vec<u8>, bool, Option<Instant>);

/// A thread that writes a read or send and reads its reply on a clone of the
/// lease, so a reply given up on never waits unread while the supervisor
/// blocks on other work (ORB-C13's slow-peer rule). It returns the request's
/// unsent and reply bytes, whether the lease closed under it, and when its
/// whole reply was first observed, and stops early once the request is
/// dropped.
struct Drainer {
    thread: thread::JoinHandle<DrainerReply>,
    _request: Arc<()>,
}

#[derive(Clone, Copy)]
enum RequestKind {
    ProgramStatus,
    /// A non-blocking `ReadVisible` for the attention poller (EON-C31).
    AttentionVisible,
    AttachAllow(AttachName),
    /// A read or send for `eon pane read` or `eon pane send`; one in flight
    /// outside `terminal_request` was given up, and its reply is discarded.
    Terminal,
    LeaveKey(u64),
}

pub(super) type LeaveKeyPoll = (bool, Option<(u64, Result<bool, String>)>);

/// A process named to a terminal's Orbit as the one peer it admits to attach
/// (ORB-C3, ORB-C13 `AttachAllow`): its process ID and its start identity, in
/// the unit Orbit publishes as `process_start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AttachName {
    pub(super) process_id: u32,
    pub(super) process_start: u64,
}

impl AttachName {
    /// The name of the running process `process_id`.
    pub(super) fn of(process_id: u32) -> Result<Self, String> {
        match platform::process(process_id)? {
            Some(process) if !process.ended => Ok(Self {
                process_id,
                process_start: process.start,
            }),
            _ => Err(format!("process {process_id} is not running")),
        }
    }
}

/// What a lease last learned from naming the presenting Venus.
#[derive(Clone, Copy)]
enum Naming {
    Named(AttachName),
    /// The name was refused, failed or is late; it is sent again from
    /// `retry`, unless a request for it is still in flight.
    Failed {
        name: AttachName,
        retry: Instant,
    },
}

/// How long one `AttachAllow` reply may take before it counts as failed, and
/// the longest a naming that waits blocks the supervisor, four times the
/// 250 ms answer ORB-C15 targets for `ProgramStatus`.
const ATTACH_ALLOW_DEADLINE: Duration = Duration::from_secs(1);
/// How soon a lease whose naming failed is named again.
const ATTACH_ALLOW_RETRY: Duration = Duration::from_millis(500);
/// How long a read or send waits for the lease and Orbit's answer before the
/// terminal counts as unavailable (EON-C35, EON-C36).
const TERMINAL_DEADLINE: Duration = Duration::from_secs(2);
const LEAVE_TIMEOUT: &str = "Orbit did not answer within 2 s; the input may still arrive";
const _: () = assert!(MAX_PASTE_BYTES == management::MAX_INPUT_PASTE_BYTES);
const _: () = assert!(MAX_TERMINAL_TEXT_BYTES == management::MAX_VISIBLE_TEXT_BYTES);
const _: () = assert!(MAX_HISTORY_TEXT_BYTES == management::MAX_HISTORY_TEXT_BYTES);
const _: () = assert!(MAX_TERMINAL_METADATA_BYTES == orbit_protocol::session::MAX_METADATA_BYTES);
const _: () = assert!(MAX_APP_BYTES == management::MAX_PROGRAM_APP_BYTES);
const _: () = assert!(MAX_NAME_BYTES == management::MAX_TERMINAL_TITLE_BYTES);
const _: () = assert!(MAX_TITLE_BYTES == management::MAX_PROGRAM_TITLE_BYTES);
const _: () = assert!(MAX_STATUS_MESSAGE_BYTES == management::MAX_PROGRAM_MESSAGE_BYTES);
const _: () = assert!(MAX_OTHER_RECORDS == management::MAX_PROGRAM_RECORDS - 1);

#[derive(Clone, Copy)]
enum ReplyProgress {
    Complete,
    WouldBlock,
    Closed,
    /// The local drainer thread failed, so no usable reply came.
    DrainerFailed,
}

/// Writes what remains of the request, then reads the reply without reading
/// past its end. A header that does not decode ends the reply, which then
/// fails to decode. A lease that ends or fails reports `Closed`, which the EOF
/// probe owns. A request with a drainer waits for it and then continues from
/// the bytes it returns.
fn advance_request(lease: &mut UnixStream, request: &mut LeaseRequest) -> ReplyProgress {
    match std::mem::replace(&mut request.reader, Reader::Lease) {
        Reader::Lease => {}
        Reader::Ended(progress) => {
            request.reader = Reader::Ended(progress);
            return progress;
        }
        Reader::Drainer(drainer) if !drainer.thread.is_finished() => {
            request.reader = Reader::Drainer(drainer);
            return ReplyProgress::WouldBlock;
        }
        Reader::Drainer(drainer) => {
            let Ok((unsent, reply, closed, observed)) = drainer.thread.join() else {
                request.reader = Reader::Ended(ReplyProgress::DrainerFailed);
                return ReplyProgress::DrainerFailed;
            };
            request.unsent = unsent;
            request.reply = reply;
            request.observed = request.observed.or(observed);
            if closed {
                request.reader = Reader::Ended(ReplyProgress::Closed);
                return ReplyProgress::Closed;
            }
        }
    }
    while !request.unsent.is_empty() {
        match lease.write(&request.unsent) {
            Ok(0) => return ReplyProgress::Closed,
            Ok(written) => drop(request.unsent.drain(..written)),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return ReplyProgress::WouldBlock;
            }
            Err(_) => return ReplyProgress::Closed,
        }
    }
    loop {
        let Ok(length) = management::server_message_len(&request.reply) else {
            request.observed.get_or_insert_with(|| request.clock.now());
            return ReplyProgress::Complete;
        };
        let length = length.unwrap_or(management::HEADER_BYTES);
        let start = request.reply.len();
        if start == length {
            request.observed.get_or_insert_with(|| request.clock.now());
            return ReplyProgress::Complete;
        }
        // Appends into spare capacity, so each byte is initialized once: a
        // reply sized and zeroed per read costs quadratic time over a small
        // socket buffer (8 KiB on macOS).
        request.reply.reserve_exact(length - start);
        match lease
            .take((length - start) as u64)
            .read_to_end(&mut request.reply)
        {
            Ok(_) if request.reply.len() < length => return ReplyProgress::Closed,
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return ReplyProgress::WouldBlock;
            }
            Err(_) => return ReplyProgress::Closed,
        }
    }
}

/// Puts `message` in the lease's request slot and starts writing it.
fn send_request(
    session: &mut RunningSession,
    kind: RequestKind,
    message: &ManagementClientMessage,
    deadline: Instant,
) -> Result<(), String> {
    let unsent = management::encode_client_message(message)
        .map_err(|error| format!("cannot encode terminal management request: {error}"))?;
    let request = session.request.insert(LeaseRequest {
        kind,
        unsent,
        reply: Vec::new(),
        deadline,
        observed: None,
        clock: session.clock,
        reader: Reader::Lease,
    });
    advance_request(&mut session.lease, request);
    Ok(())
}

/// Clears a completed `LeaveKey` request's slot and stashes its classified
/// outcome for the pair driver or orphan discard.
fn finish_request(session: &mut RunningSession) {
    if let Some(request) = session.request.take()
        && let RequestKind::LeaveKey(attempt) = request.kind
    {
        use ManagementServerMessage::{Input, Refused};
        let result = match management::decode_server_message(&request.reply) {
            Ok(Input { .. }) => Ok(true),
            Ok(Refused(Refusal::InputFull | Refusal::Typing)) => Ok(false),
            Ok(Refused(refusal)) => Err(format!("Orbit returned Refused({refusal:?})")),
            Ok(_) => Err("unexpected reply to quick search leave key".into()),
            Err(error) => Err(format!("invalid result: {error}")),
        };
        let result = result.map_err(|detail| unavailable(session, &detail).detail);
        session.answered_leave = Some((attempt, result));
    }
}

/// Polls the one `LeaveKey` request in the lease slot and returns whether a
/// `LeaveKey` still occupies it, plus any completed outcome for its attempt.
/// A timed-out owning attempt returns `LEAVE_TIMEOUT` and keeps its slot; an
/// orphan request only reports occupancy until it completes or drains.
pub(super) fn poll_leave_key(session: &mut RunningSession, now: Instant) -> LeaveKeyPoll {
    if let Some(outcome) = session.answered_leave.take() {
        return (false, Some(outcome));
    }
    let (attempt, deadline, progress) = {
        let RunningSession { lease, request, .. } = &mut *session;
        let Some(request) = request.as_mut() else {
            return (false, None);
        };
        let RequestKind::LeaveKey(attempt) = request.kind else {
            return (false, None);
        };
        (attempt, request.deadline, advance_request(lease, request))
    };
    let owned = owns_leave(session, attempt);
    match progress {
        ReplyProgress::Complete => {
            finish_request(session);
            (false, session.answered_leave.take())
        }
        ReplyProgress::WouldBlock => (
            true,
            (owned && now >= deadline)
                .then(|| (attempt, Err(unavailable(session, LEAVE_TIMEOUT).detail))),
        ),
        ReplyProgress::Closed | ReplyProgress::DrainerFailed => {
            let detail = unavailable(session, "the local lease reader failed").detail;
            session.request = None;
            (false, Some((attempt, Err(detail))))
        }
    }
}

/// Puts `message` in the lease's request slot and starts a drainer on it.
/// Nothing is written when the drainer cannot start.
fn send_drained_request(
    session: &mut RunningSession,
    kind: RequestKind,
    message: &ManagementClientMessage,
    deadline: Instant,
) -> Result<(), String> {
    let clock = session.clock;
    let mut detached = LeaseRequest {
        kind,
        unsent: management::encode_client_message(message)
            .map_err(|error| format!("cannot encode terminal management request: {error}"))?,
        reply: Vec::new(),
        deadline,
        observed: None,
        clock,
        reader: Reader::Lease,
    };
    let mut lease = session
        .lease
        .try_clone()
        .map_err(|error| format!("cannot share the lease: {error}"))?;
    let alive = Arc::new(());
    let owner = Arc::downgrade(&alive);
    let thread = thread::Builder::new()
        .name("eon-lease-drainer".into())
        .spawn(move || {
            let closed = loop {
                if owner.strong_count() == 0 {
                    break false;
                }
                match advance_request(&mut lease, &mut detached) {
                    ReplyProgress::WouldBlock => {}
                    ReplyProgress::Complete => break false,
                    ReplyProgress::Closed | ReplyProgress::DrainerFailed => break true,
                }
                // Wakes when the lease is ready, or every 50 ms to see
                // whether the request was dropped.
                let events = if detached.unsent.is_empty() {
                    rustix::event::PollFlags::IN
                } else {
                    rustix::event::PollFlags::OUT
                };
                let mut ready = [rustix::event::PollFd::new(&lease, events)];
                let timeout = rustix::event::Timespec {
                    tv_sec: 0,
                    tv_nsec: 50_000_000,
                };
                let _ = rustix::event::poll(&mut ready, Some(&timeout));
            };
            (detached.unsent, detached.reply, closed, detached.observed)
        })
        .map_err(|error| format!("cannot start a lease reader: {error}"))?;
    session.request = Some(LeaseRequest {
        kind,
        unsent: Vec::new(),
        reply: Vec::new(),
        deadline,
        observed: None,
        clock,
        reader: Reader::Drainer(Drainer {
            thread,
            _request: alive,
        }),
    });
    Ok(())
}

/// What one non-blocking read of an attention request found. Busy ends the
/// request. A passed deadline or an ended lease leaves it in flight until its
/// reply drains, and a reply completed after its deadline is drained without
/// being returned, while no other request is sent until then. The EOF probe
/// owns an ended lease.
pub(super) enum PollRead<T> {
    /// No reply yet, before the deadline.
    Pending,
    /// No reply by the deadline, a Busy/Refused answer, an ended lease, or no
    /// matching request in flight.
    Missed,
    /// A reply and the instant its complete frame was first observed.
    Reply(T, Instant),
}

pub(super) type ProgramStatusRead = PollRead<ProgramStatus>;
pub(super) type VisibleRead = PollRead<VisibleText>;

fn attention_slot_free(session: &RunningSession) -> bool {
    !session.is_finished()
        && !session.stop_sent
        && session.request.is_none()
        && session.answered_status.is_none()
}

/// Sends a `ProgramStatus` request without blocking, unless a request is
/// already in flight, a Stop was sent, or the run ended. Returns whether it
/// sent one.
pub(super) fn send_program_status(
    session: &mut RunningSession,
    deadline: Instant,
) -> Result<bool, String> {
    if !attention_slot_free(session) {
        return Ok(false);
    }
    send_request(
        session,
        RequestKind::ProgramStatus,
        &ManagementClientMessage::ProgramStatus,
        deadline,
    )?;
    Ok(true)
}

/// The original request budget available for helper inspection.
pub(super) fn program_status_deadline(session: &RunningSession) -> Option<Instant> {
    session
        .answered_status
        .as_ref()
        .map(|(_, deadline)| *deadline)
        .or_else(|| {
            session.request.as_ref().and_then(|request| {
                matches!(request.kind, RequestKind::ProgramStatus).then_some(request.deadline)
            })
        })
}

fn poll_nonblocking<T>(
    session: &mut RunningSession,
    matches_kind: impl FnOnce(RequestKind) -> bool,
    decode: impl FnOnce(&[u8]) -> Result<Option<T>, String>,
) -> Option<Result<PollRead<T>, String>> {
    let clock = session.clock;
    let request = session.request.as_mut().filter(|r| matches_kind(r.kind))?;
    Some(match advance_request(&mut session.lease, request) {
        ReplyProgress::Complete => {
            let observed = request.observed.unwrap_or_else(|| clock.now());
            let deadline = request.deadline;
            let reply = std::mem::take(&mut request.reply);
            session.request = None;
            if observed >= deadline {
                Ok(PollRead::Missed)
            } else {
                decode(&reply).map(|reply| match reply {
                    Some(value) => PollRead::Reply(value, observed),
                    None => PollRead::Missed,
                })
            }
        }
        ReplyProgress::WouldBlock if clock.now() < request.deadline => Ok(PollRead::Pending),
        ReplyProgress::WouldBlock | ReplyProgress::Closed | ReplyProgress::DrainerFailed => {
            Ok(PollRead::Missed)
        }
    })
}

/// Reads the kept or in-flight `ProgramStatus` reply without blocking. A
/// reply whose observed completion missed its deadline is drained as missed.
pub(super) fn read_program_status(
    session: &mut RunningSession,
) -> Result<ProgramStatusRead, String> {
    if let Some((reply, deadline)) = session.answered_status.take() {
        let observed = session.answered_status_observed.take().unwrap_or(deadline);
        return if observed < deadline {
            decode_program_status(&reply).map(|reply| match reply {
                Some(status) => ProgramStatusRead::Reply(status, observed),
                None => ProgramStatusRead::Missed,
            })
        } else {
            Ok(ProgramStatusRead::Missed)
        };
    }
    poll_nonblocking(
        session,
        |k| matches!(k, RequestKind::ProgramStatus),
        decode_program_status,
    )
    .unwrap_or(Ok(ProgramStatusRead::Missed))
}

fn decode_program_status(reply: &[u8]) -> Result<Option<ProgramStatus>, String> {
    match management::decode_server_message(reply) {
        Ok(ManagementServerMessage::ProgramStatus(status)) => Ok(Some(status)),
        Ok(ManagementServerMessage::Busy) => Ok(None),
        Ok(_) => Err("terminal returned the wrong program status result".into()),
        Err(error) => Err(format!("invalid terminal program status result: {error}")),
    }
}

/// Sends a non-blocking drained `ReadVisible` for the attention poller unless
/// another request is in flight, a Stop was sent, or the run ended.
pub(super) fn send_attention_visible(
    session: &mut RunningSession,
    deadline: Instant,
) -> Result<bool, String> {
    if !attention_slot_free(session) {
        return Ok(false);
    }
    send_drained_request(
        session,
        RequestKind::AttentionVisible,
        &ManagementClientMessage::ReadVisible,
        deadline,
    )?;
    Ok(true)
}

/// Reads an in-flight attention `ReadVisible` reply without blocking.
/// Returns `None` when no attention `ReadVisible` request is in flight.
pub(super) fn read_attention_visible(
    session: &mut RunningSession,
) -> Option<Result<VisibleRead, String>> {
    poll_nonblocking(
        session,
        |k| matches!(k, RequestKind::AttentionVisible),
        |reply| match management::decode_server_message(reply) {
            Ok(ManagementServerMessage::Visible(visible)) => Ok(Some(visible)),
            Ok(ManagementServerMessage::Busy | ManagementServerMessage::Refused(_)) => Ok(None),
            Ok(_) => Err("terminal returned the wrong visible text result".into()),
            Err(error) => Err(format!("invalid terminal visible text result: {error}")),
        },
    )
}

/// Advances the in-flight request without blocking and discards its reply
/// once whole, so a request written next is never pipelined behind it and its
/// answer is never read as the reply. Returns whether nothing remains in
/// flight. A failure says whether the lease closed before any reply byte.
fn drain_request(session: &mut RunningSession) -> Result<bool, (String, bool)> {
    let Some(request) = &mut session.request else {
        return Ok(true);
    };
    match advance_request(&mut session.lease, request) {
        ReplyProgress::Complete if management::server_message_len(&request.reply).is_err() => {
            session.request = None;
            Err(("terminal sent an invalid reply".into(), false))
        }
        ReplyProgress::Complete => {
            finish_request(session);
            Ok(true)
        }
        ReplyProgress::WouldBlock => Ok(false),
        progress @ (ReplyProgress::Closed | ReplyProgress::DrainerFailed) => Err((
            "terminal ended before answering its request".into(),
            matches!(progress, ReplyProgress::Closed) && request.reply.is_empty(),
        )),
    }
}

/// Names `venus` to each live terminal whose lease has not named it, as the
/// one process its Orbit admits to attach (EON-C11), and reads the replies
/// that came. `wait` blocks until each lease that was sent the name answers
/// or `ATTACH_ALLOW_DEADLINE` passes, so that a caller shows Venus a terminal
/// only after naming it; a waiting naming discards an in-flight
/// `ProgramStatus` reply, as Stop does, rather than wait for the poller. A
/// lease is never sent a second request while one is in flight, and a late
/// reply is read by a later call. A refusal, failure or missed deadline is
/// noted once per lease and name, leaves the terminal unattached, and is
/// retried after `ATTACH_ALLOW_RETRY`; it never stops the terminal.
pub(super) fn name_presentation(
    sessions: &mut [RunningSession],
    venus: Option<AttachName>,
    wait: bool,
    log: &DiagnosticLog,
) {
    let deadline = Instant::now() + ATTACH_ALLOW_DEADLINE;
    loop {
        let now = Instant::now();
        let mut pending = false;
        for session in sessions.iter_mut() {
            pending |= name_lease(session, venus, wait, now, log);
        }
        if !wait || !pending || now >= deadline {
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Advances one lease's naming; returns whether it awaits a reply that is
/// not yet late.
fn name_lease(
    session: &mut RunningSession,
    venus: Option<AttachName>,
    wait: bool,
    now: Instant,
    log: &DiagnosticLog,
) -> bool {
    if session.is_finished() || session.stop_sent {
        return false;
    }
    let needs = |naming: Option<Naming>, venus: AttachName| match naming {
        None => true,
        Some(Naming::Named(name)) => name != venus,
        Some(Naming::Failed { name, retry }) => name != venus || now >= retry,
    };
    loop {
        match &mut session.request {
            Some(
                request @ LeaseRequest {
                    kind: RequestKind::AttachAllow(_),
                    ..
                },
            ) => {
                let RequestKind::AttachAllow(name) = request.kind else {
                    unreachable!("the request names a process");
                };
                match advance_request(&mut session.lease, request) {
                    ReplyProgress::Complete => {
                        let reply = std::mem::take(&mut request.reply);
                        session.request = None;
                        match management::decode_server_message(&reply) {
                            Ok(ManagementServerMessage::Allowed) => {
                                session.naming = Some(Naming::Named(name));
                            }
                            // A stopped Orbit's unsolicited result (ORB-C12)
                            // came in the reply's place; the EOF probe finds the
                            // lease closed after it.
                            Ok(ManagementServerMessage::Stopped(_)) => return false,
                            Ok(ManagementServerMessage::Busy) => {
                                naming_failed(session, name, "Orbit answered Busy", now, log);
                            }
                            Ok(ManagementServerMessage::Refused(refusal)) => naming_failed(
                                session,
                                name,
                                &format!("Orbit refused it: {refusal:?}"),
                                now,
                                log,
                            ),
                            Ok(_) => naming_failed(
                                session,
                                name,
                                "Orbit returned the wrong result",
                                now,
                                log,
                            ),
                            Err(error) => naming_failed(
                                session,
                                name,
                                &format!("invalid result: {error}"),
                                now,
                                log,
                            ),
                        }
                    }
                    ReplyProgress::WouldBlock if now < request.deadline => return true,
                    // The request stays in flight; its reply, if it comes, still
                    // names the process.
                    ReplyProgress::WouldBlock => {
                        naming_failed(session, name, "Orbit did not answer in time", now, log);
                        return false;
                    }
                    ReplyProgress::Closed | ReplyProgress::DrainerFailed => return false,
                }
            }
            Some(_) => {
                if !wait || !venus.is_some_and(|venus| needs(session.naming, venus)) {
                    return false;
                }
                match drain_request(session) {
                    Ok(true) => {}
                    Ok(false) => return true,
                    Err(_) => return false,
                }
            }
            None => {}
        }
        let Some(venus) = venus.filter(|venus| needs(session.naming, *venus)) else {
            return false;
        };
        let message = ManagementClientMessage::AttachAllow {
            process_id: venus.process_id,
            process_start: venus.process_start,
        };
        if let Err(error) = send_request(
            session,
            RequestKind::AttachAllow(venus),
            &message,
            now + ATTACH_ALLOW_DEADLINE,
        ) {
            naming_failed(session, venus, &error, now, log);
            return false;
        }
        if !wait {
            return true;
        }
    }
}

/// Reads the target's visible text through ORB-C17 (EON-C35).
pub(super) fn read_visible(
    session: &mut RunningSession,
    log: &DiagnosticLog,
) -> Result<VisibleText, Failure> {
    match terminal_request(session, &ManagementClientMessage::ReadVisible, log)? {
        ManagementServerMessage::Visible(visible) => Ok(visible),
        _ => Err(unavailable(session, "Orbit returned the wrong result")),
    }
}

/// Reads the target's retained history and live area through ORB-C17
/// (EON-C35).
pub(super) fn read_history(
    session: &mut RunningSession,
    log: &DiagnosticLog,
) -> Result<HistoryText, Failure> {
    match terminal_request(session, &ManagementClientMessage::ReadHistory, log)? {
        ManagementServerMessage::History(history) => Ok(history),
        _ => Err(unavailable(session, "Orbit returned the wrong result")),
    }
}

/// Writes one paste, Enter or lease key through ORB-C5's lease input
/// (EON-C36). Returns whether Orbit bracketed the paste.
pub(super) fn send_input(
    session: &mut RunningSession,
    input: LeaseInput,
    quiet_ms: u16,
    log: &DiagnosticLog,
) -> Result<bool, Failure> {
    let request = ManagementClientMessage::Input { input, quiet_ms };
    match terminal_request(session, &request, log) {
        Ok(ManagementServerMessage::Input { bracketed }) => Ok(bracketed),
        Ok(ManagementServerMessage::Refused(Refusal::InputFull)) => {
            Err(unavailable(session, INPUT_FULL))
        }
        Ok(_) => Err(unavailable(
            session,
            &format!("Orbit returned the wrong result; {MAY_BE_DELIVERED}"),
        )),
        Err(failure) => Err(failure),
    }
}

/// Sends `message` once the lease's request in flight is answered, and reads
/// its whole answer before returning, so that no reply waits unread across
/// another supervisor step (ORB-C13's slow-peer rule). An in-flight
/// `ProgramStatus` reply is kept for the attention poller, an `AttachAllow`
/// reply is taken as naming takes it, and a completed `LeaveKey` reply is
/// stashed by attempt for the pair driver. Blocks the supervisor up to
/// `TERMINAL_DEADLINE`; a previous read or send given up earlier fails a read
/// or send behind it at once, while an active `LeaveKey` request is waited
/// for until its own deadline, after which it is left in the slot for
/// `drain_given_up_requests`. No failure carries terminal content.
fn terminal_request(
    session: &mut RunningSession,
    message: &ManagementClientMessage,
    log: &DiagnosticLog,
) -> Result<ManagementServerMessage, Failure> {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    let clock = session.clock;
    loop {
        if session.is_finished() || session.stop_sent {
            let unsent = matches!(message, ManagementClientMessage::Input { .. });
            return Err(ended(&session.id, unsent));
        }
        match &mut session.request {
            None => break,
            Some(LeaseRequest {
                kind: RequestKind::AttachAllow(_),
                ..
            }) => {
                name_lease(session, None, false, Instant::now(), log);
            }
            Some(
                request @ LeaseRequest {
                    kind: RequestKind::ProgramStatus,
                    ..
                },
            ) => match advance_request(&mut session.lease, request) {
                ReplyProgress::Complete => {
                    let observed = request.observed.unwrap_or_else(|| clock.now());
                    session.answered_status =
                        Some((std::mem::take(&mut request.reply), request.deadline));
                    session.answered_status_observed = Some(observed);
                    session.request = None;
                }
                ReplyProgress::WouldBlock => {}
                ReplyProgress::Closed => return Err(lease_closed(session, PREVIOUS_CLOSED)),
                ReplyProgress::DrainerFailed => return Err(unavailable(session, DRAIN_FAILED)),
            },
            Some(request) => match advance_request(&mut session.lease, request) {
                ReplyProgress::Complete => finish_request(session),
                ReplyProgress::WouldBlock => {}
                ReplyProgress::Closed => return Err(lease_closed(session, PREVIOUS_CLOSED)),
                ReplyProgress::DrainerFailed => return Err(unavailable(session, DRAIN_FAILED)),
            },
        }
        if session.request.is_none() {
            break;
        }
        // A read or send given up earlier has already waited its deadline;
        // a leave key still answers within its own deadline.
        let given_up = match session.request.as_ref().map(|r| (r.kind, r.deadline)) {
            Some((RequestKind::Terminal, _)) => true,
            Some((RequestKind::LeaveKey(_), deadline)) => Instant::now() >= deadline,
            _ => false,
        };
        if given_up || Instant::now() >= deadline {
            return Err(unavailable(
                session,
                "its previous request was not answered in time",
            ));
        }
        #[cfg(test)]
        tests::waiting_for_request();
        thread::sleep(Duration::from_millis(1));
    }
    send_drained_request(session, RequestKind::Terminal, message, deadline)
        .map_err(|error| unavailable(session, &error))?;
    let input = matches!(message, ManagementClientMessage::Input { .. });
    let reply = await_reply(session, input, deadline)?;
    match management::decode_server_message(&reply) {
        // A stopped Orbit's unsolicited result (ORB-C12) came in the reply's
        // place; the EOF probe finds the lease closed after it.
        Ok(ManagementServerMessage::Stopped(_)) => Err(ended(&session.id, false)),
        Ok(ManagementServerMessage::Refused(Refusal::Closed)) => Err(failure(
            "terminal-ended",
            format!("terminal {}'s PTY is closed{NOTHING_SENT}", session.id),
        )),
        Ok(ManagementServerMessage::Refused(Refusal::UnbracketedNewline)) => Err(failure(
            "unbracketed-newline",
            "the text holds a line break and the program has not enabled bracketed paste",
        )),
        Ok(ManagementServerMessage::Refused(Refusal::Typing)) => Err(failure(
            "person-typing",
            "a person is typing in the target terminal; wait for a quiet interval or use --force",
        )),
        // Eon validates keys first, so Orbit refuses only a key it does not share.
        Ok(ManagementServerMessage::Refused(Refusal::InvalidInput)) => Err(match message {
            ManagementClientMessage::Input {
                input: LeaseInput::Key { .. },
                ..
            } => failure(
                "invalid-key",
                "Orbit refused the key: a lease sends only one of its 74 keys, \
                 with no modifier but Shift, Ctrl, Alt and Super",
            ),
            _ => failure(
                "invalid-text",
                "the text holds a control character other than tab, line feed and carriage return",
            ),
        }),
        Ok(ManagementServerMessage::Refused(Refusal::InputFull)) if input => {
            Ok(ManagementServerMessage::Refused(Refusal::InputFull))
        }
        Ok(ManagementServerMessage::Refused(refusal)) => Err(unavailable(
            session,
            &format!("Orbit refused it: {refusal:?}"),
        )),
        Ok(ManagementServerMessage::Busy) => Err(unavailable(session, "Orbit answered Busy")),
        Ok(reply) => Ok(reply),
        Err(error) => Err(unavailable(
            session,
            &uncertain(input, &format!("invalid result: {error}")),
        )),
    }
}

/// `terminal` has ended. `unsent` says a send was refused before Orbit had any
/// of it; without that, an ended send's delivery stays open (EON-C36).
pub(super) fn ended(terminal: &str, unsent: bool) -> Failure {
    let unsent = if unsent { NOTHING_SENT } else { "" };
    failure(
        "terminal-ended",
        format!("terminal {terminal} has ended{unsent}"),
    )
}

/// Waits for the reply to the request just sent. Once Orbit may have the
/// whole request, a failure says the input may have been delivered (EON-C36).
fn await_reply(
    session: &mut RunningSession,
    input: bool,
    deadline: Instant,
) -> Result<Vec<u8>, Failure> {
    loop {
        let Some(request) = &mut session.request else {
            unreachable!("the request was just sent");
        };
        match advance_request(&mut session.lease, request) {
            ReplyProgress::Complete => {
                let reply = std::mem::take(&mut request.reply);
                session.request = None;
                return Ok(reply);
            }
            ReplyProgress::WouldBlock if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(1));
            }
            ReplyProgress::WouldBlock => {
                let secs = TERMINAL_DEADLINE.as_secs();
                let suffix = if input { MAY_ARRIVE } else { "" };
                let detail = format!("Orbit did not answer within {secs} s{suffix}");
                return Err(unavailable(session, &detail));
            }
            ReplyProgress::Closed if !request.unsent.is_empty() => {
                return Err(lease_closed(session, NOT_SENT));
            }
            ReplyProgress::Closed => {
                return Err(lease_closed(session, &uncertain(input, "before replying")));
            }
            ReplyProgress::DrainerFailed => {
                let detail = uncertain(
                    input,
                    "the local lease reader failed before returning a reply",
                );
                return Err(unavailable(session, &detail));
            }
        }
    }
}

/// `detail`, saying an input may have been delivered.
fn uncertain(input: bool, detail: &str) -> String {
    match input {
        true => format!("{detail}; {MAY_BE_DELIVERED}"),
        false => detail.to_owned(),
    }
}

/// Orbit closed the management lease, which says nothing of the child.
fn lease_closed(session: &RunningSession, detail: &str) -> Failure {
    failure(
        "terminal-ended",
        format!(
            "Orbit closed the management lease for terminal {} {detail}",
            session.id
        ),
    )
}

/// How a lease failure says the request never reached Orbit whole.
const NOT_SENT: &str = "before the request finished sending; nothing was sent";
/// How a lease failure says it closed under a prior request, before ours.
const PREVIOUS_CLOSED: &str = "while a previous request was in flight; nothing was sent";
/// How a failure says a prior request's local reader failed before ours.
const DRAIN_FAILED: &str =
    "the local lease reader failed while draining a previous request; nothing was sent";
/// How a failure says Orbit may have taken input that it did not answer.
const MAY_BE_DELIVERED: &str = "the input may have been delivered";
/// How a failure says Orbit may yet take the input it has not answered.
const MAY_ARRIVE: &str = "; the input may still arrive";
/// How a failure ends when it proves that the send wrote nothing.
const NOTHING_SENT: &str = "; nothing was sent";

/// Whether a failed send may still have delivered its input (EON-C36). Only
/// proof that nothing was sent says no: an ended terminal that says so (a
/// stop tombstone in the reply's place and an older supervisor's reply do
/// not), an unavailable one whose reply was not lost, or a known refusal.
pub(super) fn delivery_uncertain(failure: &Failure) -> bool {
    let detail = &failure.detail;
    match failure.code.as_str() {
        "terminal-ended" => !detail.ends_with(NOTHING_SENT),
        "terminal-unavailable" => {
            detail.ends_with(MAY_BE_DELIVERED) || detail.ends_with(MAY_ARRIVE)
        }
        // Refusals that the supervisor or Orbit makes before any PTY write.
        "malformed-action"
        | "unsupported-version"
        | "session-unavailable"
        | "stop-incomplete"
        | "terminal-access-off"
        | "duplicate-request"
        | "unknown-caller"
        | "unknown-target"
        | "supervisor-unavailable"
        | "window-unfocused"
        | "terminal-unfocused"
        | "focus-changed"
        | "person-typing"
        | "unbracketed-newline"
        | "invalid-key"
        | "invalid-text" => false,
        // Any other code, such as a result that could not be encoded.
        _ => true,
    }
}

/// How a failure says Orbit refused input because the PTY input queue is full.
const INPUT_FULL: &str = "Orbit refused it: InputFull";

fn unavailable(session: &RunningSession, detail: &str) -> Failure {
    failure(
        "terminal-unavailable",
        format!("terminal {} is unavailable: {detail}", session.id),
    )
}

/// Whether the pair at `session`'s endpoint is still sending `attempt`.
fn owns_leave(session: &RunningSession, attempt: u64) -> bool {
    crate::pair::sending(&crate::pair::marker(&session.endpoint)).is_some_and(|(_, a)| a == attempt)
}

/// Advances each read or send that `terminal_request` gave up on and
/// discards its reply once its drainer has read it, freeing the slot. A
/// `LeaveKey` request whose attempt no pair owns is drained and discarded the
/// same way; an owned one stays for the pair driver.
pub(super) fn drain_given_up_requests(sessions: &mut [RunningSession]) {
    for session in sessions {
        if matches!(&session.answered_leave, Some((attempt, _)) if !owns_leave(session, *attempt)) {
            session.answered_leave = None;
        }
        match session.request.as_ref().map(|request| request.kind) {
            Some(RequestKind::Terminal) => _ = drain_request(session),
            Some(RequestKind::LeaveKey(attempt)) if !owns_leave(session, attempt) => {
                _ = poll_leave_key(session, Instant::now())
            }
            _ => {}
        }
    }
}

/// Advances the request in flight on `session` for an Update Commit, without
/// blocking and without sending (EON-C11 Commit quiescence): a
/// `ProgramStatus` reply is kept for the attention poller with its original
/// deadline, an `AttachAllow` reply is taken as naming takes it, a completed
/// `LeaveKey` reply is stashed by attempt for its pair and an orphan's is left
/// to `drain_given_up_requests`, and a read or send given up on is discarded
/// once whole. Returns whether the lease is idle: nothing in flight and
/// nothing unread on it. A closed lease, a reply of another class or bytes no
/// request owns refuse, leaving the request and the lease to the supervisor's
/// next turn.
pub(super) fn drain_for_update(
    session: &mut RunningSession,
    log: &DiagnosticLog,
) -> Result<bool, &'static str> {
    if session.is_finished() {
        return Err("a terminal has ended");
    }
    if session.stop_sent {
        return Err("a terminal is stopping");
    }
    let clock = session.clock;
    if let Some(request) = &mut session.request {
        let observed = match advance_request(&mut session.lease, request) {
            ReplyProgress::Complete => request.observed.unwrap_or_else(|| clock.now()),
            ReplyProgress::WouldBlock => return Ok(false),
            ReplyProgress::Closed | ReplyProgress::DrainerFailed => {
                return Err("a terminal ended before answering its request");
            }
        };
        use ManagementServerMessage::{Allowed, Busy, History, Input, Refused, Visible};
        let answers = match (
            request.kind,
            management::decode_server_message(&request.reply),
        ) {
            (_, Err(_)) => false,
            (RequestKind::ProgramStatus, Ok(reply)) => {
                matches!(reply, ManagementServerMessage::ProgramStatus(_) | Busy)
            }
            (RequestKind::AttachAllow(_), Ok(reply)) => {
                matches!(reply, Allowed | Busy | Refused(_))
            }
            (RequestKind::AttentionVisible, Ok(reply)) => {
                matches!(reply, Visible(_) | Busy | Refused(_))
                    && !matches!(reply, Refused(Refusal::Closed))
            }
            // A read's or send's answers; a leave key only accepts input or a
            // refusal, and a closed refusal means the terminal ended.
            (kind @ (RequestKind::Terminal | RequestKind::LeaveKey(_)), Ok(reply)) => {
                matches!(
                    (kind, &reply),
                    (_, Input { .. } | Refused(_))
                        | (RequestKind::Terminal, Visible(_) | History(_) | Busy)
                ) && !matches!(reply, Refused(Refusal::Closed))
            }
        };
        if !answers {
            return Err("a terminal answered its request with another result");
        }
        match request.kind {
            RequestKind::ProgramStatus => {
                session.answered_status =
                    Some((std::mem::take(&mut request.reply), request.deadline));
                session.answered_status_observed = Some(observed);
                session.request = None;
            }
            RequestKind::AttachAllow(_) => {
                name_lease(session, None, false, Instant::now(), log);
            }
            RequestKind::LeaveKey(_) => finish_request(session),
            RequestKind::Terminal | RequestKind::AttentionVisible => session.request = None,
        }
    }
    if unread(&session.lease) {
        return Err("a terminal ended or sent a result no request asked for");
    }
    Ok(true)
}

/// Whether bytes, an end of file or an error wait on `lease`.
fn unread(lease: &UnixStream) -> bool {
    let mut ready = [rustix::event::PollFd::new(
        lease,
        rustix::event::PollFlags::IN,
    )];
    loop {
        match rustix::event::poll(&mut ready, Some(&rustix::event::Timespec::default())) {
            Ok(ready) => return ready > 0,
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return true,
        }
    }
}

/// Whether a `ProgramStatus` answer waits for the attention poller.
pub(super) fn status_answered(session: &RunningSession) -> bool {
    session.answered_status.is_some()
}

fn naming_failed(
    session: &mut RunningSession,
    name: AttachName,
    detail: &str,
    now: Instant,
    log: &DiagnosticLog,
) {
    if !matches!(session.naming, Some(Naming::Failed { name: failed, .. }) if failed == name) {
        log.note(&format!(
            "Cannot let Eon Desktop attach to terminal {}; it stays unattached until a retry succeeds: {detail}{}",
            session.id,
            session.orbit_log_suffix()
        ));
    }
    session.naming = Some(Naming::Failed {
        name,
        retry: now + ATTACH_ALLOW_RETRY,
    });
}

impl RunningSession {
    pub(super) fn start_leave_key(
        &mut self,
        input: LeaseInput,
        attempt: u64,
    ) -> Result<bool, String> {
        if self.is_finished() || self.stop_sent {
            return Err(ended(&self.id, true).detail);
        }
        if self.request.is_some() || self.answered_leave.is_some() {
            return Ok(false);
        }
        send_request(
            self,
            RequestKind::LeaveKey(attempt),
            &ManagementClientMessage::Input { input, quiet_ms: 0 },
            Instant::now() + TERMINAL_DEADLINE,
        )?;
        Ok(true)
    }

    pub(super) fn leave_key_in_flight(&self) -> bool {
        self.request
            .as_ref()
            .is_some_and(|r| matches!(r.kind, RequestKind::LeaveKey(_)))
    }

    pub(super) fn carry_lease(&self) -> (&UnixStream, ObjectIdentity, &LiveIdentity) {
        (&self.lease, self.record_object, &self.identity)
    }

    pub(super) fn resume_lease(
        candidate: ManagedCandidate,
        stream: UnixStream,
        host: eon_workspace_protocol::update::Host,
        orbit_logs: Option<&Path>,
    ) -> Self {
        let mut row = candidate.with_lease(stream, orbit_logs);
        row.origin_build = host.origin;
        row.presentation_protocols = host.orbs.zip(host.orbf).map(|(orbs, orbf)| [orbs, orbf]);
        row
    }
}

/// Reads a carried lease's identity and record without taking the lease or
/// consuming anything from it. A final record can replace the Live inode.
pub(super) fn validate_carried_lease(
    fd: impl std::os::fd::AsFd,
    runtime: &Path,
    generation: &str,
    host: &eon_workspace_protocol::update::Host,
    record: ObjectIdentity,
    identity: LiveIdentity,
) -> Result<ManagedCandidate, String> {
    let (number, endpoint) =
        validate_management_identity(&identity, generation, Some(&host.run), false)?;
    if identity.session_id != host.terminal
        || identity.management_generation != host.management
        || identity.record_generation != host.record_generation
        || endpoint != super::workspace::terminal_endpoint(runtime, number)
    {
        return Err("inherited lease inventory differs from its run".into());
    }
    let record_path = artifact_path(&endpoint, ".record");
    let closed = || platform::stream_closed(&fd).map_err(|error| error.to_string());
    let validate_peer = || {
        let peer = platform::peer_identity(&fd).map_err(|error| error.to_string())?;
        validate_management_peer(peer, &identity)?;
        let address = fd
            .as_fd()
            .try_clone_to_owned()
            .and_then(|fd| UnixStream::from(fd).peer_addr())
            .map_err(|error| error.to_string())?;
        if address
            .as_pathname()
            .map(|path| path.as_os_str().as_bytes())
            != Some(identity.management.path.as_slice())
        {
            return Err("inherited lease names a different management socket".into());
        }
        Ok(())
    };
    let mut current = read_management_record(&record_path)?;
    let mut live_error = None;
    loop {
        match current {
            Some(RecordSnapshot {
                record: ManagementRecord::Live(ref live),
                object,
            }) if live == &identity && object == record => {
                if let Some(error) = live_error {
                    return Err(error);
                }
                let validate_live = || {
                    if closed()? {
                        if recorded_process_is_dead(&identity)? {
                            return Ok(());
                        }
                        return Err(
                            "inherited lease closed while Orbit still holds a Live record".into(),
                        );
                    }
                    let management = Path::new(OsStr::from_bytes(&identity.management.path));
                    endpoint_matches(&endpoint, &identity.presentation)?;
                    endpoint_matches(management, &identity.management)?;
                    validate_peer()
                };
                match validate_live() {
                    Ok(()) => break,
                    Err(error) => live_error = Some(error),
                }
                // Orbit publishes its final record before it removes the endpoints.
                current = read_management_record(&record_path)?;
            }
            Some(RecordSnapshot {
                record: ManagementRecord::Tombstone(ref final_record),
                ..
            }) if final_record.identity == identity => {
                if !closed()?
                    && let Err(error) = validate_peer()
                    && !closed()?
                {
                    return Err(error);
                }
                recorded_process_is_dead(&identity)?;
                break;
            }
            None if closed()? && recorded_process_is_dead(&identity)? => break,
            _ => return Err("inherited terminal record differs from its run".into()),
        }
    }
    Ok(ManagedCandidate {
        number,
        endpoint,
        record_path,
        record,
        identity,
    })
}

impl RunningSession {
    pub(super) fn inventory(&self) -> eon_workspace_protocol::v53::TerminalInventory {
        eon_workspace_protocol::v53::TerminalInventory {
            terminal: self.id.clone(),
            run: self.identity.run_id.clone(),
            origin_build: self.origin_build.clone(),
            management_version: self.identity.management_generation,
            record_generation: self.identity.record_generation,
            orbs: self.presentation_protocols.map(|versions| versions[0]),
            orbf: self.presentation_protocols.map(|versions| versions[1]),
        }
    }

    pub(super) fn end(&self) -> Option<SessionEnd> {
        self.finished
    }

    pub(super) fn end_status(&self) -> Option<i32> {
        self.finished.map(SessionEnd::status)
    }

    pub(super) fn is_finished(&self) -> bool {
        self.finished.is_some()
    }

    /// Whether this run ended by an explicit Stop.
    pub(super) fn stopped(&self) -> bool {
        matches!(
            self.finished,
            Some(SessionEnd::Managed(TerminationReason::ExplicitStop, _))
        )
    }

    /// A tracked terminal that was sent Stop is one whose Stop failed.
    pub(super) fn stop_failed(&self) -> bool {
        self.stop_sent && !self.is_finished()
    }

    pub(super) fn record_reap_failure(&mut self) -> bool {
        std::mem::replace(&mut self.reap, Reap::Reported) != Reap::Reported
    }

    pub(super) fn run_id(&self) -> &str {
        &self.identity.run_id
    }

    /// The suffix a failure line carries to name this run's Orbit log.
    pub(super) fn orbit_log_suffix(&self) -> String {
        diagnostics::orbit_log_suffix(self.orbit_log.as_deref())
    }

    /// Whether this live terminal is the one an `EON_TERMINAL` value names.
    pub(super) fn is_terminal(&self, caller: &str) -> bool {
        !self.is_finished() && caller == terminal_identity(&self.id, &self.identity.run_id)
    }
}

/// A popup terminal's owning tab identity when it started.
pub(super) use eon_workspace_protocol::launch::TAB_VARIABLE;
/// Names the calling terminal for `eon` commands. Only Orbit terminals carry
/// it; the supervisor's other children never inherit the launching terminal's.
pub(super) use eon_workspace_protocol::launch::TERMINAL_VARIABLE;
/// Runtime-private marker on the default shell the supervisor starts, after it read
/// the configuration through its log; the managed shell launcher removes it.
pub(super) const CONFIG_WARNED_VARIABLE: &str = "EON_CONFIG_WARNED";

/// The `EON_TERMINAL` value of one exact Orbit run, unique across generations
/// and windows; callers treat it as opaque.
pub(super) fn terminal_identity(session_id: &str, run_id: &str) -> String {
    format!("{session_id}.{run_id}")
}

/// Inverts `terminal_identity` to recover the session ID from a caller token.
pub(crate) fn terminal_session(identity: &str) -> Option<&str> {
    identity
        .split_once('.')
        .map(|(session, _)| session)
        .filter(|session| !session.is_empty())
}

/// One failed start retained outside workspace topology with its exact child
/// and claim until its launch's own residue is gone (EON-C15).
pub(super) struct FailedStart {
    child: Child,
    claim: ReadyClaim,
    terminal: String,
    run_id: String,
    generation: String,
    socket: PathBuf,
    /// Set once the child was reaped, here or elsewhere (`ECHILD`). `try_wait`
    /// is never called again: a reused PID could name another child.
    exited: bool,
}

/// Failed starts stay outside workspace topology but retain their exact child and claim.
#[derive(Default)]
pub(super) struct FailedStarts(Vec<FailedStart>);

impl FailedStarts {
    /// Retains `child` as a failed start whose Ready claim is `record`.
    #[cfg(test)]
    pub(super) fn retained(child: Child, record: &Path) -> Self {
        Self(vec![FailedStart {
            child,
            claim: ReadyClaim::create(record).unwrap(),
            terminal: "terminal-1".into(),
            run_id: "retained".into(),
            generation: "g1-00000000000000000000000000000001".into(),
            socket: record.with_extension(""),
            exited: false,
        }])
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Refuses a start once the window's `tracked` terminals and its retained
    /// starts reach its terminal limit, so Stop's discovery reads every record.
    pub(super) fn admit(&self, tracked: usize) -> Result<(), String> {
        let retained = self.0.len();
        (tracked + retained < MAX_SESSIONS).then_some(()).ok_or_else(|| {
            format!("capacity: the window holds {tracked} terminals and {retained} retained failed starts, its {MAX_SESSIONS}-terminal limit; command was not started")
        })
    }

    /// Whether a retained child is still unreaped; only those keep the
    /// supervisor alive and hold Stop (EON-C15).
    pub(super) fn running(&self) -> bool {
        self.0.iter().any(|start| !start.exited)
    }

    pub(super) fn finish(&mut self, deadline: Instant, log: &DiagnosticLog) -> Result<(), String> {
        loop {
            self.reap(log);
            if !self.running() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("failed terminal start cleanup is unconfirmed; retained children are still running".into());
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Reaps exited children, then retries removing each reaped launch's own
    /// residue, keeping the start (and so its terminal number) until it is gone.
    pub(super) fn reap(&mut self, log: &DiagnosticLog) {
        self.0.retain_mut(|start| {
            if !start.exited {
                match start.child.try_wait() {
                    Ok(Some(_)) => start.exited = true,
                    // Canonical Stop/discovery may already have reaped this child.
                    Err(e) if e.raw_os_error() == Some(libc::ECHILD) => start.exited = true,
                    Ok(None) => return true,
                    Err(e) => {
                        log.note_once(&format!(
                            "cannot reap failed terminal start {}: {e}",
                            start.child.id()
                        ));
                        return true;
                    }
                }
            }
            let launch = (&*start.run_id, &*start.generation, &*start.socket);
            match retire_exited_start(&start.claim, launch, start.child.id()) {
                Ok(()) => false,
                Err(error) => {
                    log.note_once(&format!(
                        "retained failed start {} (run {}) keeps its terminal number; Eon retries its cleanup each turn: {error}",
                        start.terminal, start.run_id
                    ));
                    true
                }
            }
        });
    }
}

#[derive(Debug)]
pub(super) struct StartFailure {
    pub(super) detail: String,
    pub(super) orbit_spawned: bool,
}

impl From<String> for StartFailure {
    fn from(detail: String) -> Self {
        Self {
            detail,
            orbit_spawned: false,
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "borrow wait and failure state")]
pub(super) fn start_orbit(
    run_id: &str,
    inputs: &Inputs,
    config: &Path,
    socket: &Path,
    session_id: &str,
    component_generation: &str,
    directory: &Path,
    child: &[OsString],
    workspace: bool,
    tab: Option<&str>,
    log: &DiagnosticLog,
    deadline: Instant,
    failed_starts: &mut FailedStarts,
    wait: &mut dyn FnMut(Instant),
) -> Result<RunningSession, StartFailure> {
    let origin_build = super::generation::current_generation(inputs)?;
    let [_, orbs, orbf] = *inputs
        .presentation_protocols
        .as_ref()
        .map_err(Clone::clone)?;
    let started = Instant::now();
    let budget = deadline.saturating_duration_since(started);
    let management = artifact_path(socket, ".management");
    if !platform::socket_path_fits(&management) {
        return Err(format!(
            "terminal socket {} is too long; set EON_RUNTIME_DIR to a shorter runtime root; command was not started",
            management.display()
        ).into());
    }
    let record_path = artifact_path(socket, ".record");
    let mut orbit_command = orbit_command(
        inputs,
        config,
        socket,
        session_id,
        run_id,
        component_generation,
        directory,
        child,
        workspace,
        tab,
        Some(log),
    ).map_err(|error| format!("{error}; command was not started; safe to retry after correcting the launch configuration"))?;
    let (orbit_stderr, orbit_log) = log
        .orbit_directory()
        .map_err(str::to_string)
        .and_then(|directory| {
            diagnostics::open_orbit_log(directory, component_generation, session_id, run_id)
        })
        .map(|(file, path)| (Stdio::from(file), Some(path)))
        .unwrap_or_else(|error| {
            log.note(&format!(
                "terminal {session_id}: {error}; continuing without an Orbit log"
            ));
            (Stdio::null(), None)
        });
    orbit_command.stderr(orbit_stderr);
    #[cfg(test)]
    crate::supervisor::durability::tests::crash_start_at("before-record");
    let claim = ReadyClaim::create(&record_path).map_err(|error| {
        let tail = if launch_record_remains(socket) {
            "; a new terminal takes another number while this launch record remains"
        } else {
            ""
        };
        format!("{error}; command was not started by this request{tail}")
    })?;
    #[cfg(test)]
    crate::supervisor::durability::tests::crash_start_at("empty-record");
    let spawned = orbit_command.spawn();
    // Only Orbit should retain the log's open file description and liveness lock.
    drop(orbit_command);
    let mut orbit = match spawned {
        Ok(orbit) => orbit,
        Err(error) => {
            return Err(match claim.remove_empty() {
                Ok(()) => format!(
                    "cannot launch terminal: {error}; command was not started; safe to retry after correcting the launch failure"
                ),
                Err(cleanup_error) => format!(
                    "cannot launch terminal: {error}; cannot roll back terminal: {cleanup_error}; command was not started; a new terminal takes another number while this launch record remains"
                ),
            }.into());
        }
    };
    let spawned_at = started.elapsed();
    let mut marked_at = None;
    let mut record_at = None;
    let mut lease_at = None;
    let result = (|| {
        loop {
            let record = if claim.retains_path()? {
                if marked_at.is_none()
                    && claim
                        .file
                        .metadata()
                        .is_ok_and(|metadata| metadata.len() != 0)
                {
                    marked_at = Some(started.elapsed());
                }
                None
            } else {
                let record = read_management_record(&record_path)?;
                if record.is_some() && record_at.is_none() {
                    record_at = Some(started.elapsed());
                }
                record
            };
            match record {
                Some(RecordSnapshot {
                    object,
                    record: ManagementRecord::Live(identity),
                }) => {
                    if let Some(status) = orbit
                        .try_wait()
                        .map_err(|error| format!("cannot observe terminal startup: {error}"))?
                    {
                        return Err(format!(
                            "terminal exited before its management lease was acquired (status {})",
                            status_code(status)
                        ));
                    }
                    let (number, endpoint) = validate_management_identity(
                        &identity,
                        component_generation,
                        Some(run_id),
                        true,
                    )?;
                    if identity.session_id != session_id || endpoint != socket {
                        return Err("terminal Ready identity does not match its launch".into());
                    }
                    lease_at = Some(started.elapsed());
                    return acquire_management(
                        ManagedCandidate {
                            number,
                            endpoint,
                            record_path,
                            record: object,
                            identity,
                        },
                        None,
                        deadline,
                    )
                    .map(|session| RunningSession {
                        default_shell: child.is_empty(),
                        origin_build: Some(origin_build.clone()),
                        presentation_protocols: Some([orbs, orbf]),
                        ..session
                    });
                }
                Some(RecordSnapshot {
                    record: ManagementRecord::Tombstone(tombstone),
                    ..
                }) => {
                    return Err(match tombstone.outcome {
                        ProcessOutcome::ExitCode(code) => {
                            format!("terminal command exited with status {code} during startup")
                        }
                        ProcessOutcome::Signal(signal) => {
                            format!("terminal command was ended by signal {signal} during startup")
                        }
                    });
                }
                None => {
                    if let Some(status) = orbit
                        .try_wait()
                        .map_err(|error| format!("cannot observe terminal startup: {error}"))?
                    {
                        return if claim.exact_path_is_empty()? {
                            Err(format!(
                                "terminal exited before publishing Ready (status {})",
                                status_code(status)
                            ))
                        } else {
                            Err(format!(
                                "terminal exited before its management lease was acquired (status {})",
                                status_code(status)
                            ))
                        };
                    }
                    if Instant::now() < deadline {
                        wait(poll_step(deadline));
                    } else {
                        return Err(
                            "terminal did not publish Ready before its startup deadline".into()
                        );
                    }
                }
            }
        }
    })();
    match result {
        Ok(mut session) => {
            session.child = Some(orbit);
            session.orbit_log = orbit_log;
            Ok(session)
        }
        Err(error) => {
            let observed = |at: Option<Duration>| {
                at.map_or_else(
                    || "not observed".into(),
                    |at| format!("{}ms", at.as_millis()),
                )
            };
            let error = format!(
                "{error}; startup {}ms of {}ms (spawned={}ms, marked={}, record={}, lease-start={})",
                started.elapsed().as_millis(),
                budget.as_millis(),
                spawned_at.as_millis(),
                observed(marked_at),
                observed(record_at),
                observed(lease_at),
            );
            let error = match rollback_unleased_orbit(
                &mut orbit,
                &claim,
                (run_id, component_generation, socket),
                SESSION_CLEANUP_TIMEOUT,
                wait,
            ) {
                Ok(()) => format!(
                    "{error}; startup rolled back; command may have run; retry only if replaying it is safe"
                ),
                Err(stop_error) => {
                    failed_starts.0.push(FailedStart {
                        child: orbit,
                        claim,
                        terminal: session_id.into(),
                        run_id: run_id.to_owned(),
                        generation: component_generation.into(),
                        socket: socket.into(),
                        exited: false,
                    });
                    format!(
                        "{error}; cannot roll back terminal: {stop_error}; cleanup unconfirmed; Eon keeps {session_id}'s launch and retries its cleanup after it exits, and a new terminal takes another number; command may have run"
                    )
                }
            };
            Err(StartFailure {
                detail: format!(
                    "{error}{}",
                    diagnostics::orbit_log_suffix(orbit_log.as_deref())
                ),
                orbit_spawned: true,
            })
        }
    }
}

fn rollback_unleased_orbit(
    orbit: &mut Child,
    claim: &ReadyClaim,
    launch: (&str, &str, &Path),
    timeout: Duration,
    wait: &mut dyn FnMut(Instant),
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    let claim_error = match claim.lock_for_rollback(deadline, wait) {
        // With the claim locked empty, Orbit can no longer publish Ready, so
        // waiting for it to exit by itself only delays the failure (eon-pimct).
        Ok(true) => {
            stop(orbit);
            return claim.remove_empty();
        }
        Ok(false) => None,
        Err(error) => Some(error),
    };
    // Orbit never rewrites its record after exiting, so observe exit before reading it.
    let exited = orbit
        .try_wait()
        .map_err(|error| format!("cannot observe terminal rollback: {error}"))?
        .is_some();
    // An exited Orbit can no longer replace its claim. With the claim's lock
    // won, no other publisher holds it either, so a claim that still holds
    // the path, marked or not, is this launch's own dead residue.
    if exited && claim_error.is_none() && claim.retains_path()? {
        return retire_exited_start(claim, launch, orbit.id());
    }
    let RecordSnapshot { object, record } =
        read_management_record(&claim.path)?.ok_or_else(|| {
            claim_error.unwrap_or_else(|| "terminal Ready record is missing during rollback".into())
        })?;
    let (identity, ended) = match record {
        ManagementRecord::Live(identity) => (identity, exited),
        ManagementRecord::Tombstone(tombstone) => (tombstone.identity, true),
    };
    if identity.process_id != orbit.id() {
        return Err(
            "terminal Ready process differs from the launched child during rollback".into(),
        );
    }
    if ended {
        // Orbit published its final record: a tombstone after its child ended,
        // or Live when Orbit itself died. Cleanup may no longer signal it, so
        // wait for its own exit, then remove this launch's exact residue so the
        // terminal number stays creatable.
        let (run_id, component_generation, socket) = launch;
        let (_, endpoint) =
            validate_management_identity(&identity, component_generation, Some(run_id), false)?;
        if endpoint != socket {
            return Err("terminal final record does not match its launch".into());
        }
        while orbit
            .try_wait()
            .map_err(|error| format!("cannot observe terminal rollback: {error}"))?
            .is_none()
        {
            operation_timeout(deadline, "terminal exit after its final record")?;
            wait(poll_step(deadline));
        }
        return retire_exited_start(claim, launch, orbit.id());
    }
    let mut session = acquire_management(
        ManagedCandidate {
            number: managed_session_number(&identity.session_id)?,
            endpoint: PathBuf::from(OsStr::from_bytes(&identity.presentation.path)),
            record_path: claim.path.clone(),
            record: object,
            identity,
        },
        None,
        deadline,
    )?;
    // Keep the Child in the caller on every failure; managed cleanup reaps its exact PID.
    let timeout = operation_timeout(deadline, "terminal rollback")?;
    stop_managed_sessions(std::slice::from_mut(&mut session), timeout).map(|_| ())
}

/// Removes an exited launch's own residue (EON-C15): its claim inode, or a
/// record that still names this launch and an ended `pid`, with that record's
/// dead endpoints. A record naming anything else stays.
fn retire_exited_start(
    claim: &ReadyClaim,
    (run_id, component_generation, socket): (&str, &str, &Path),
    pid: u32,
) -> Result<(), String> {
    if claim.retains_path()? {
        claim.lock_for_rollback(Instant::now(), &mut |_| {})?;
        return cleanup_record_with(
            &claim.path,
            claim.object,
            true,
            PairCleanup::WithRecord,
            || {},
        );
    }
    let Some(RecordSnapshot { object, record }) = read_management_record(&claim.path)? else {
        return Ok(());
    };
    let identity = match record {
        ManagementRecord::Live(identity) => identity,
        ManagementRecord::Tombstone(tombstone) => tombstone.identity,
    };
    let (_, endpoint) =
        validate_management_identity(&identity, component_generation, Some(run_id), false)?;
    if endpoint != socket || identity.process_id != pid {
        return Err("terminal final record does not match its launch".into());
    }
    // This exact child was reaped, so its recorded process is gone even when
    // the PID now names another one; only that same start still alive refutes it.
    if platform::process(pid)?
        .is_some_and(|process| process.start == identity.process_start && !process.ended)
    {
        return Err("terminal final record names a running process".into());
    }
    // An endpoint path now holding another inode is not this launch's: it
    // stays, and keeps holding the number. Any other inspection error fails
    // here and keeps the record for the next turn.
    for endpoint in [&identity.presentation, &identity.management] {
        let path = Path::new(OsStr::from_bytes(&endpoint.path));
        match fs::symlink_metadata(path) {
            Ok(metadata) if object_identity(&metadata) != endpoint.object => {}
            _ => remove_dead_endpoint(endpoint)?,
        }
    }
    cleanup_record(&claim.path, object, PairCleanup::WithRecord)
}

#[expect(clippy::too_many_arguments, reason = "launch and endpoint inputs")]
fn orbit_command(
    inputs: &Inputs,
    config: &Path,
    socket: &Path,
    session_id: &str,
    run_id: &str,
    component_generation: &str,
    directory: &Path,
    child: &[OsString],
    workspace: bool,
    tab: Option<&str>,
    log: Option<&DiagnosticLog>,
) -> Result<Command, String> {
    let mut orbit_command = Command::new(&inputs.orbit);
    let [foreground, background] = inputs.defaults.terminal_default_colors;
    let hex = |[red, green, blue]: [u8; 3]| format!("{red:02x}{green:02x}{blue:02x}");
    managed_environment::remove_agent_session(&mut orbit_command)
        .arg("serve")
        .arg(socket)
        .arg("--management-v11")
        .arg(session_id)
        .arg(run_id)
        .arg(component_generation)
        .arg("--ansi-palette-v1")
        .arg(inputs.defaults.ansi_palette)
        .arg("--default-colors-v1")
        .arg(format!("{},{}", hex(foreground), hex(background)));
    if !child.is_empty() {
        orbit_command.arg("--resume-stops");
    }
    orbit_command
        .arg("--")
        .env("EON_CONFIG_HOME", config)
        .env(TERMINAL_VARIABLE, terminal_identity(session_id, run_id))
        .env_remove(TAB_VARIABLE)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    if workspace {
        if super::workspace::has_dot_components(directory) {
            orbit_command.env_remove("PWD");
        } else {
            orbit_command.env("PWD", directory);
        }
    }
    if let Some(tab) = tab {
        orbit_command.env(TAB_VARIABLE, tab);
    }
    if let Some(path) = managed_environment::session_path(&inputs.managed)? {
        orbit_command.env("PATH", path);
    }
    let shell = if child.is_empty() {
        managed_environment::shell_command(config, &inputs.defaults, log)?
    } else {
        Vec::new()
    };
    // Mark only Eon's own Nu and Bash launchers, which remove the marker before exec.
    // A bare name is one only when the session PATH puts Eon's commands first; an
    // absolute path such as /usr/bin/bash is the host's shell and would pass it on.
    let marked = shell.first().is_some_and(|program| {
        inputs.managed.shell_bin.is_some()
            && !program.contains('/')
            && matches!(
                managed_environment::tool(OsStr::new(program)),
                Some(managed_environment::Tool::Nu | managed_environment::Tool::Bash)
            )
    });
    if marked {
        orbit_command.env(CONFIG_WARNED_VARIABLE, "1");
    } else {
        orbit_command.env_remove(CONFIG_WARNED_VARIABLE);
    }
    if child.is_empty() {
        orbit_command.args(shell);
    } else {
        orbit_command.args(child);
    }
    Ok(orbit_command)
}

fn endpoint_removed(endpoint: &EndpointIdentity) -> Result<bool, String> {
    let path = Path::new(OsStr::from_bytes(&endpoint.path));
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Ok(metadata) if object_identity(&metadata) == endpoint.object => Ok(false),
        Ok(_) => Err(format!(
            "terminal endpoint {} was replaced during cleanup",
            path.display()
        )),
        Err(error) => Err(format!(
            "cannot observe terminal endpoint cleanup {}: {error}",
            path.display()
        )),
    }
}

fn wait_endpoints_removed(
    identity: &LiveIdentity,
    operation: &str,
    deadline: Instant,
) -> Result<(), WaitError> {
    while !(endpoint_removed(&identity.presentation)? && endpoint_removed(&identity.management)?) {
        wait_timeout(deadline, operation)?;
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

pub(super) fn outcome_status(outcome: ProcessOutcome) -> i32 {
    match outcome {
        ProcessOutcome::ExitCode(code) => code,
        ProcessOutcome::Signal(signal) => 128 + signal,
    }
}

fn process_outcome(code: Option<i32>, signal: Option<i32>) -> Option<ProcessOutcome> {
    code.map(ProcessOutcome::ExitCode)
        .or_else(|| signal.map(ProcessOutcome::Signal))
}

fn reap_untracked_child(
    identity: &LiveIdentity,
    deadline: Instant,
) -> Result<Option<ProcessOutcome>, WaitError> {
    if !platform::process(identity.process_id)?.is_some_and(|process| {
        process.parent == std::process::id() && process.start == identity.process_start
    }) {
        return Ok(None);
    }
    let pid = i32::try_from(identity.process_id)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .ok_or("invalid ended terminal process identity")?;
    loop {
        // Discovery can precede the failed-start owner's next reap.
        // Recovered runs return ECHILD; only an exact child can be reaped.
        match rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG) {
            Ok(Some((_, status))) => {
                return Ok(process_outcome(
                    status.exit_status(),
                    status.terminating_signal(),
                ));
            }
            Err(rustix::io::Errno::CHILD) => return Ok(None),
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(format!("cannot reap ended terminal: {error}").into()),
            Ok(None) => {}
        }
        wait_timeout(deadline, "terminal process reaping")?;
        thread::sleep(Duration::from_millis(25));
    }
}

fn reap_child_process(
    child: Option<&mut Child>,
    identity: &LiveIdentity,
    deadline: Instant,
) -> Result<Option<ProcessOutcome>, WaitError> {
    let Some(child) = child else {
        return reap_untracked_child(identity, deadline);
    };
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("cannot reap ended terminal: {error}"))?
        {
            return Ok(process_outcome(status.code(), status.signal()));
        }
        wait_timeout(deadline, "terminal process reaping")?;
        thread::sleep(Duration::from_millis(25));
    }
}

/// Ends a run whose Orbit exited without publishing a result. A Stop it
/// never completed fails, but the run is still reconciled as ended.
fn owner_lost(
    session: &mut RunningSession,
    reason: Option<TerminationReason>,
    host_outcome: Option<ProcessOutcome>,
) -> Result<SessionEnd, String> {
    let end = SessionEnd::OwnerLost(host_outcome);
    session.finished = Some(end);
    match host_outcome {
        Some(ProcessOutcome::ExitCode(code)) => eprintln!(
            "terminal {}: Orbit exited with status {code} without publishing a terminal result",
            session.id
        ),
        Some(ProcessOutcome::Signal(signal)) => eprintln!(
            "terminal {}: Orbit killed by signal {signal} (status {}) without publishing a terminal result",
            session.id,
            outcome_status(ProcessOutcome::Signal(signal))
        ),
        None => eprintln!(
            "terminal {}: Orbit exited without publishing a terminal result",
            session.id
        ),
    }
    if reason != Some(TerminationReason::ExplicitStop) {
        Ok(end)
    } else {
        Err("terminal owner exited without completing Stop".into())
    }
}

/// Waits for the run's tombstone, for `reason` or, given none, for either.
fn wait_and_finalize_tombstone(
    session: &mut RunningSession,
    reason: Option<TerminationReason>,
    response: Option<&Tombstone>,
    deadline: Instant,
) -> Result<SessionEnd, WaitError> {
    let (reason, outcome, record_object) = loop {
        let Some(snapshot) = read_management_record(&session.record)? else {
            // A failed Orbit removes its own Live record as it exits, and
            // publishes no result.
            if recorded_process_is_dead(&session.identity)? {
                remove_dead_endpoints(&session.identity)?;
                super::pair::terminal_ended(&session.endpoint)?;
                let host_outcome =
                    reap_child_process(session.child.as_mut(), &session.identity, deadline)?;
                return Ok(owner_lost(session, reason, host_outcome)?);
            }
            if Instant::now() >= deadline {
                return Err(WaitError::Pending(format!(
                    "ended terminal record {} disappeared while its Orbit still runs",
                    session.record.display()
                )));
            }
            thread::sleep(Duration::from_millis(25));
            continue;
        };
        match snapshot.record {
            ManagementRecord::Live(identity) if identity == session.identity => {
                if recorded_process_is_dead(&identity)? {
                    // Death can race Orbit's final atomic record publication.
                    let current = read_management_record(&session.record)?;
                    let Some(current) = current.filter(|current| {
                        current.record == ManagementRecord::Live(identity.clone())
                    }) else {
                        wait_timeout(deadline, "terminal tombstone reconciliation")?;
                        continue;
                    };
                    if current.object != session.record_object {
                        return Err("terminal Live record changed before cleanup".into());
                    }
                    let host_outcome = retire_dead_run(
                        &session.record,
                        current.object,
                        &identity,
                        session.child.as_mut(),
                        deadline,
                        PairCleanup::WithRecord,
                    )?;
                    return Ok(owner_lost(session, reason, host_outcome)?);
                }
                wait_timeout(deadline, "terminal tombstone reconciliation")?;
                thread::sleep(Duration::from_millis(25));
            }
            ManagementRecord::Tombstone(tombstone)
                if tombstone.identity == session.identity
                    && reason.is_none_or(|reason| tombstone.reason == reason) =>
            {
                if response.is_some_and(|response| response != &tombstone) {
                    return Err("terminal stop result differs from its final record".into());
                }
                break (tombstone.reason, tombstone.outcome, snapshot.object);
            }
            _ => return Err("terminal final record does not match the acquired run".into()),
        }
    };
    wait_endpoints_removed(&session.identity, "terminal endpoint cleanup", deadline)?;
    reap_child_process(session.child.as_mut(), &session.identity, deadline)?;
    cleanup_record(&session.record, record_object, PairCleanup::WithRecord)?;
    let end = SessionEnd::Managed(reason, outcome);
    session.finished = Some(end);
    Ok(end)
}

fn probe_end(session: &mut RunningSession, mut wait: Duration) -> Result<Option<i32>, WaitError> {
    if let Some(status) = session.end_status() {
        return Ok(Some(status));
    }
    match session.reap {
        Reap::Idle => {
            // An in-flight reply's bytes belong to its request; bytes after it are
            // unsolicited, such as the Stopped an Orbit sends when a signal stops
            // it (ORB-C12), and are discarded. Only the record says how the run
            // ended.
            let progress = match &mut session.request {
                Some(request) => advance_request(&mut session.lease, request),
                None => ReplyProgress::Complete,
            };
            match progress {
                // A failed local reader says nothing of Orbit: the lease's own EOF
                // does, without waiting.
                ReplyProgress::Complete | ReplyProgress::DrainerFailed => {
                    match session.lease.read(&mut [0; management::MAX_MESSAGE_BYTES]) {
                        Ok(1..) => return Ok(None),
                        Err(e) if matches!(e.kind(), WouldBlock | Interrupted) => return Ok(None),
                        Ok(0) | Err(_) => {}
                    }
                }
                ReplyProgress::WouldBlock => return Ok(None),
                ReplyProgress::Closed => {}
            }
        }
        Reap::Pending(_) => {}
        Reap::Reported => wait = Duration::ZERO,
    }
    let end = wait_and_finalize_tombstone(session, None, None, Instant::now() + wait)?;
    Ok(Some(end.status()))
}

#[cfg(test)]
pub(super) fn session_finished(session: &mut RunningSession) -> Result<Option<i32>, String> {
    session_finished_at(session, Instant::now())
}

/// Reconciles `session` without sleeping, deferring pending failure for `SESSION_CLEANUP_TIMEOUT`.
pub(super) fn session_finished_at(
    session: &mut RunningSession,
    now: Instant,
) -> Result<Option<i32>, String> {
    match probe_end(session, Duration::ZERO) {
        Ok(status) => Ok(status),
        Err(WaitError::Pending(error)) => match session.reap {
            Reap::Idle => {
                session.reap = Reap::Pending(now + SESSION_CLEANUP_TIMEOUT);
                Ok(None)
            }
            Reap::Pending(deadline) if now < deadline => Ok(None),
            Reap::Pending(_) | Reap::Reported => Err(error),
        },
        Err(WaitError::Failed(error)) => Err(error),
    }
}

pub(super) fn session_finished_within(
    session: &mut RunningSession,
    wait: Duration,
) -> Result<Option<i32>, String> {
    probe_end(session, wait).map_err(wait_error)
}

pub(super) fn stop_managed_sessions(
    sessions: &mut [RunningSession],
    timeout: Duration,
) -> Result<Vec<String>, String> {
    let deadline = Instant::now() + timeout;
    let request = management::encode_client_message(&ManagementClientMessage::Stop)
        .map_err(|error| format!("cannot encode terminal stop: {error}"))?;
    let write_stop = |session: &mut RunningSession| {
        let remaining = operation_timeout(deadline, "terminal stop")?;
        session
            .lease
            .set_nonblocking(false)
            .and_then(|()| {
                bound_io(
                    &session.lease,
                    session.lease.set_write_timeout(Some(remaining)),
                )
            })
            .map_err(|error| format!("cannot bound terminal stop: {error}"))?;
        session.stop_sent = true;
        match session.lease.write_all(&request) {
            // The reply read sees a peer that closed the lease; XNU can say so with EPROTOTYPE.
            Err(error) if matches!(error.kind(), BrokenPipe | ConnectionReset) => Ok(()),
            Err(error) if error.raw_os_error() == Some(libc::EPROTOTYPE) => Ok(()),
            written => written.map_err(|error| format!("cannot send terminal stop: {error}")),
        }
    };
    // Each lease gets Stop once its in-flight reply is drained, so a silent
    // terminal delays only its own Stop.
    let mut writes = sessions
        .iter()
        .filter(|session| !session.is_finished())
        .map(|_| None)
        .collect::<Vec<Option<Result<(), String>>>>();
    loop {
        for (session, write) in sessions
            .iter_mut()
            .filter(|session| !session.is_finished())
            .zip(&mut writes)
            .filter(|(_, write)| write.is_none())
        {
            *write = match drain_request(session) {
                Ok(true) | Err((_, true)) => Some(write_stop(session)),
                Ok(false) => continue,
                Err((error, false)) => Some(Err(error)),
            };
        }
        if writes.iter().all(Option::is_some) {
            break;
        }
        if Instant::now() >= deadline {
            for write in writes.iter_mut().filter(|write| write.is_none()) {
                *write = Some(Err("terminal did not answer its request before stop".into()));
            }
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    let writes = writes.into_iter().flatten();

    let mut errors = Vec::new();
    for (session, write) in sessions
        .iter_mut()
        .filter(|session| !session.is_finished())
        .zip(writes)
    {
        let mut closed = false;
        let response = match write.and_then(|()| {
            read_management_response(&mut session.lease, deadline, "terminal stop response")
        }) {
            Ok(Some(ManagementServerMessage::Stopped(tombstone)))
                if tombstone.identity == session.identity
                    && tombstone.reason == TerminationReason::ExplicitStop =>
            {
                Ok(Some(tombstone))
            }
            Ok(Some(ManagementServerMessage::Failure(failure))) => Err(format!(
                "terminal rejected stop for {}: {}",
                session.id, failure.detail
            )),
            Ok(Some(_)) => Err(format!(
                "terminal returned the wrong stop result for {}",
                session.id
            )),
            other => {
                closed = matches!(other, Ok(None));
                Ok(None)
            }
        };
        let result = response.and_then(|tombstone| {
            wait_and_finalize_tombstone(
                session,
                Some(TerminationReason::ExplicitStop),
                tombstone.as_ref(),
                deadline,
            )
            .map_err(wait_error)
        });
        if let Err(error) = result {
            if matches!(read_management_record(&session.record), Ok(Some(RecordSnapshot {
                record: ManagementRecord::Tombstone(ref tombstone), ..
            })) if tombstone.identity == session.identity && tombstone.reason == TerminationReason::NaturalExit)
                && let Err(cleanup) = wait_and_finalize_tombstone(
                    session,
                    Some(TerminationReason::NaturalExit),
                    None,
                    deadline,
                )
                .map_err(wait_error)
            {
                errors.push(format!(
                    "{}: cannot reconcile natural exit: {cleanup}",
                    session.id
                ));
            } else if closed
                && let Some(SessionEnd::Managed(TerminationReason::NaturalExit, _)) = session.end()
            {
                continue; // Ended on its own, lease closed with no reply: an exit (EON-C15, EON-C8).
            }
            errors.push(format!("{}: {error}", session.id));
        }
    }
    if errors.is_empty() {
        Ok(sessions
            .iter()
            .filter(|session| session.stopped())
            .map(|session| session.id.clone())
            .collect())
    } else {
        for session in sessions {
            if let Err(error) = bound_io(&session.lease, session.lease.set_read_timeout(None))
                .and_then(|()| bound_io(&session.lease, session.lease.set_write_timeout(None)))
                .and_then(|()| session.lease.set_nonblocking(true))
            {
                errors.push(format!(
                    "{}: cannot restore terminal management lease after failed stop: {error}",
                    session.id
                ));
            }
        }
        Err(errors.join("; "))
    }
}

mod checkpoint;

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        AttachName, EndpointIdentity, LiveIdentity, ManagementRecord, Naming, ObjectIdentity,
        ProcessOutcome, ProgramStatusRead, RequestKind, RunningSession, SESSION_CLEANUP_TIMEOUT,
        TerminationReason, Tombstone, managed_session_number, management, name_presentation,
        orbit_command, read_management_response, session_number, stop_managed_sessions,
    };
    use crate::test_support::{ChildGuard, HANG, TempDir, wait_until};
    use crate::{
        diagnostics::DiagnosticLog,
        pair::{self, LeaveStep},
        supervisor::temporary_directory,
    };
    use orbit_protocol::{
        management::{
            ClientMessage as ManagementClientMessage, LeaseInput, Refusal, Screen,
            ServerMessage as ManagementServerMessage, VisibleText,
        },
        session as orbs,
    };
    use rustix::process::{Pid, Resource, Signal, getrlimit, kill_process, setrlimit};
    use std::{
        ffi::{OsStr, OsString},
        fs,
        io::{self, Read, Write},
        os::unix::{
            ffi::OsStrExt,
            fs::{OpenOptionsExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        thread,
        time::{Duration, Instant},
    };

    thread_local! {
        static WAIT_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = Default::default();
    }

    pub(super) fn waiting_for_request() {
        WAIT_HOOK.with(|h| h.borrow_mut().take().map(|hook| hook()));
    }

    #[test]
    fn discovery_lists_without_leasing() {
        let root = TempDir::new();
        let run = leased_orbit(&root, "exec sleep 300");
        let run_id = run.run_id().to_owned();
        release_lease(run);
        let candidates = super::untracked_runs(
            &root,
            super::LaunchMode::Workspace,
            "g1-00000000000000000000000000000001",
            &[],
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].identity.run_id, run_id);
        // Discovery still has its candidates, yet another caller can lease the same live run.
        let mut acquired = super::acquire_generation_sessions(
            &root,
            super::LaunchMode::Workspace,
            "g1-00000000000000000000000000000001",
            &[],
            None,
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(acquired.len(), 1);
        assert_eq!(acquired[0].run_id(), run_id);
        assert!(super::session_finished(&mut acquired[0]).unwrap().is_none());
        super::stop_managed_sessions(&mut acquired, Duration::from_secs(5)).unwrap();
        drop(acquired);
        drop(candidates);
    }

    /// Ends a fixture's writes. A peer that has already closed, as a client
    /// that read Busy may have, needs nothing more; Darwin reports it as
    /// ENOTCONN where Linux succeeds.
    fn close_writes(stream: &UnixStream) {
        match stream.shutdown(std::net::Shutdown::Write) {
            Err(error) if error.kind() != io::ErrorKind::NotConnected => {
                panic!("cannot close fixture writes: {error}")
            }
            _ => {}
        }
    }

    #[test]
    fn close_writes_accepts_a_peer_that_closed_first() {
        let (stream, peer) = UnixStream::pair().unwrap();
        drop(peer);
        close_writes(&stream);
        let (stream, mut peer) = UnixStream::pair().unwrap();
        close_writes(&stream);
        assert_eq!(peer.read(&mut [0]).unwrap(), 0, "peer saw no end of writes");
    }

    pub(crate) struct LeaseRaceHost {
        control: UnixStream,
        worker: Option<thread::JoinHandle<Vec<&'static str>>>,
    }

    impl LeaseRaceHost {
        pub(crate) fn finish(mut self) -> Vec<&'static str> {
            let _ = self.control.write_all(b"done");
            self.worker.take().unwrap().join().unwrap()
        }
    }

    impl Drop for LeaseRaceHost {
        fn drop(&mut self) {
            let _ = self.control.shutdown(std::net::Shutdown::Both);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    const TEST_GENERATION: &str = "g1-00000000000000000000000000000001";

    struct LiveHost {
        listener: UnixListener,
        identity: LiveIdentity,
        endpoint: PathBuf,
        management: PathBuf,
        record: PathBuf,
    }

    impl LiveHost {
        fn stop_explicitly(&self) -> Tombstone {
            let tombstone = Tombstone {
                identity: self.identity.clone(),
                reason: TerminationReason::ExplicitStop,
                outcome: ProcessOutcome::ExitCode(0),
            };
            let record = ManagementRecord::Tombstone(tombstone.clone());
            fs::write(&self.record, management::encode_record(&record).unwrap()).unwrap();
            fs::remove_file(&self.endpoint).unwrap();
            fs::remove_file(&self.management).unwrap();
            tombstone
        }
    }

    fn bind_live_run(root: &Path, number: usize, run: &str, pid: u32) -> (UnixListener, LiveHost) {
        let endpoint = crate::workspace::terminal_endpoint(root, number);
        let management = super::artifact_path(&endpoint, ".management");
        let record = super::artifact_path(&endpoint, ".record");
        let mode = fs::Permissions::from_mode(0o600);
        let bind = |path: &Path| {
            let listener = UnixListener::bind(path).unwrap();
            fs::set_permissions(path, mode.clone()).unwrap();
            let object = super::object_identity(&fs::symlink_metadata(path).unwrap());
            let path = path.as_os_str().as_bytes().to_vec();
            (listener, EndpointIdentity { path, object })
        };
        let (presentation_listener, presentation_id) = bind(&endpoint);
        let (listener, management_id) = bind(&management);
        let identity = LiveIdentity {
            session_id: format!("terminal-{number}"),
            run_id: run.into(),
            component_generation: TEST_GENERATION.into(),
            record_generation: management::RECORD_GENERATION,
            management_generation: management::VERSION,
            process_id: pid,
            process_start: crate::platform::process(pid).unwrap().unwrap().start,
            uid: super::effective_uid(),
            presentation: presentation_id,
            management: management_id,
        };
        let bytes = management::encode_record(&ManagementRecord::Live(identity.clone())).unwrap();
        fs::write(&record, bytes).unwrap();
        fs::set_permissions(&record, mode).unwrap();
        let host = LiveHost {
            listener,
            identity,
            endpoint,
            management,
            record,
        };
        (presentation_listener, host)
    }

    /// A real validated socket peer whose first Stop fails and whose old EOF is delayed.
    pub(crate) fn lease_race_host(root: &Path, number: usize, case: &'static str) -> LeaseRaceHost {
        let run = format!("run-lease-race-{number}");
        let (presentation, host) = bind_live_run(root, number, &run, std::process::id());
        let (control, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(SESSION_CLEANUP_TIMEOUT))
            .unwrap();
        let worker = thread::spawn(move || {
            let mut events = Vec::new();
            let accept = || {
                use rustix::event::{PollFd, PollFlags, Timespec};
                let mut ready = [
                    PollFd::new(&host.listener, PollFlags::IN),
                    PollFd::new(&peer, PollFlags::IN),
                ];
                let timeout = Timespec {
                    tv_sec: 5,
                    tv_nsec: 0,
                };
                assert!(
                    rustix::event::poll(&mut ready, Some(&timeout)).unwrap() > 0,
                    "no acquisition"
                );
                assert!(
                    ready[0].revents().contains(PollFlags::IN),
                    "fixture cancelled"
                );
                let (stream, _) = host.listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(SESSION_CLEANUP_TIMEOUT))
                    .unwrap();
                stream
                    .set_write_timeout(Some(SESSION_CLEANUP_TIMEOUT))
                    .unwrap();
                stream
            };
            let reply = |stream: &mut UnixStream, message| {
                stream
                    .write_all(&management::encode_server_message(&message).unwrap())
                    .unwrap();
            };
            let acquire = |stream: &mut UnixStream| {
                assert!(
                    matches!(read_request(stream), ManagementClientMessage::Acquire { expected, .. } if expected == host.identity)
                );
            };
            let busy = |stream: &mut UnixStream| {
                acquire(stream);
                reply(stream, ManagementServerMessage::Busy);
                close_writes(stream);
            };
            let mut lease = accept();
            if case == "busy-twice" || case == "record-replaced" {
                if case == "record-replaced" {
                    let replacement = host.record.with_extension("replacement");
                    fs::copy(&host.record, &replacement).unwrap();
                    fs::rename(replacement, &host.record).unwrap();
                }
                busy(&mut lease);
                events.push("busy");
                if case == "busy-twice" {
                    let mut retry = accept();
                    lease.set_nonblocking(true).unwrap();
                    assert_eq!(
                        lease.read(&mut [0]).unwrap(),
                        0,
                        "refused connection still open at retry"
                    );
                    events.push("refused-closed");
                    busy(&mut retry);
                    events.push("busy");
                }
                peer.read_exact(&mut [0; 4]).unwrap();
                host.listener.set_nonblocking(true).unwrap();
                assert_eq!(
                    host.listener.accept().unwrap_err().kind(),
                    io::ErrorKind::WouldBlock,
                    "unexpected extra acquisition"
                );
                return events;
            }
            acquire(&mut lease);
            reply(
                &mut lease,
                ManagementServerMessage::Lease(host.identity.clone()),
            );
            events.push("leased");
            assert_eq!(read_request(&mut lease), ManagementClientMessage::Stop);
            reply(
                &mut lease,
                ManagementServerMessage::Failure(management::Failure {
                    code: management::FailureCode::InvalidRequest,
                    detail: "injected stop failure".into(),
                }),
            );
            events.push("stop-refused");
            if number != 1 {
                let mut refused = accept();
                busy(&mut refused);
                events.push("busy");
                let mut retry = accept();
                refused.set_nonblocking(true).unwrap();
                assert_eq!(
                    refused.read(&mut [0]).unwrap(),
                    0,
                    "refused connection still open at retry"
                );
                events.push("refused-closed");
                assert_eq!(lease.read(&mut [0]).unwrap(), 0, "old lease did not end");
                events.push("old-ended");
                acquire(&mut retry);
                reply(
                    &mut retry,
                    ManagementServerMessage::Lease(host.identity.clone()),
                );
                lease = retry;
                events.push("leased");
            }
            assert_eq!(read_request(&mut lease), ManagementClientMessage::Stop);
            reply(
                &mut lease,
                ManagementServerMessage::Stopped(host.stop_explicitly()),
            );
            drop(presentation);
            events.push("stopped");
            events
        });
        LeaseRaceHost {
            control,
            worker: Some(worker),
        }
    }

    #[test]
    fn lease_retry_preserves_busy_and_revalidates_the_record() {
        for case in ["busy-twice", "record-replaced"] {
            let root = TempDir::new();
            let host = lease_race_host(&root, 9, case);
            let result = super::acquire_generation_sessions(
                &root,
                super::LaunchMode::Workspace,
                "g1-00000000000000000000000000000001",
                &[],
                None,
                Instant::now() + SESSION_CLEANUP_TIMEOUT,
            );
            let error = result.err().expect("fixture unexpectedly granted a lease");
            if case == "busy-twice" {
                assert_eq!(error, "terminal run run-lease-race-9 is already managed");
                assert_eq!(host.finish(), ["busy", "refused-closed", "busy"]);
            } else {
                assert!(
                    error.contains("changed before lease acquisition"),
                    "{error}"
                );
                assert_eq!(host.finish(), ["busy"]);
            }
        }
    }

    #[test]
    fn management_busy_survives_peer_close_before_acquisition() {
        let root = TempDir::new();
        let (session, peer, _) = tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let mut identity = session.identity.clone();
        identity.process_start = crate::platform::process(identity.process_id)
            .unwrap()
            .unwrap()
            .start;
        drop(peer);
        let (mut stream, mut peer) = UnixStream::pair().unwrap();
        peer.write_all(&management::encode_server_message(&ManagementServerMessage::Busy).unwrap())
            .unwrap();
        drop(peer);
        assert_eq!(
            super::acquire_management_lease(
                &mut stream,
                &identity,
                session.record_object,
                Instant::now() + Duration::from_secs(1),
            ),
            Ok(super::LeaseAcquisition::Busy),
        );
    }

    #[test]
    fn management_wrong_peer_refuses_without_reading_busy_or_waiting() {
        let root = TempDir::new();
        let (session, peer, _) = tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let mut identity = session.identity.clone();
        identity.process_start = crate::platform::process(identity.process_id)
            .unwrap()
            .unwrap()
            .start;
        drop(peer);
        let busy = management::encode_server_message(&ManagementServerMessage::Busy).unwrap();
        for mismatch in ["pid", "uid", "start"] {
            for queued_busy in [true, false] {
                let (mut stream, mut peer) = UnixStream::pair().unwrap();
                let mut expected = identity.clone();
                match mismatch {
                    "pid" => expected.process_id = expected.process_id.wrapping_add(1),
                    "uid" => expected.uid = expected.uid.wrapping_add(1),
                    "start" => expected.process_start = expected.process_start.wrapping_add(1),
                    _ => unreachable!(),
                }
                if queued_busy {
                    peer.write_all(&busy).unwrap();
                }
                let error = super::acquire_management_lease(
                    &mut stream,
                    &expected,
                    session.record_object,
                    Instant::now() + Duration::from_secs(1),
                )
                .unwrap_err();
                assert_eq!(
                    error,
                    if mismatch == "start" {
                        "terminal process start differs from its Ready identity"
                    } else {
                        "terminal management peer differs from its Ready process identity"
                    }
                );
                assert_eq!(stream.read_timeout().unwrap(), None);
                let mut unread = [0; management::HEADER_BYTES];
                if queued_busy {
                    assert_eq!(
                        crate::platform::read_available(&stream, &mut unread).unwrap(),
                        busy.len()
                    );
                    assert_eq!(unread.as_slice(), busy.as_slice());
                } else {
                    assert_eq!(
                        crate::platform::read_available(&stream, &mut unread)
                            .unwrap_err()
                            .kind(),
                        io::ErrorKind::WouldBlock
                    );
                }
            }
        }
    }

    #[test]
    fn management_close_cannot_grant_an_unvalidated_or_unsent_lease() {
        let root = TempDir::new();
        let (session, peer, _) = tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let mut identity = session.identity.clone();
        identity.process_start = crate::platform::process(identity.process_id)
            .unwrap()
            .unwrap()
            .start;
        drop(peer);
        let lease =
            management::encode_server_message(&ManagementServerMessage::Lease(identity.clone()))
                .unwrap();
        for valid_peer in [true, false] {
            for bytes in [
                lease.as_slice(),
                b"malformed reply",
                &lease[..management::HEADER_BYTES],
                b"",
            ] {
                let (mut stream, mut peer) = UnixStream::pair().unwrap();
                let mut expected = identity.clone();
                if !valid_peer {
                    expected.uid = expected.uid.wrapping_add(1);
                }
                peer.write_all(bytes).unwrap();
                // Keep the peer alive: inherited descriptors cannot undo local send shutdown.
                // This gives up Darwin's queued-Lease/ENOTCONN case, which requires
                // a real disconnect that concurrent forks can prevent.
                stream.shutdown(std::net::Shutdown::Write).unwrap();
                stream.set_nonblocking(true).unwrap();
                let error = super::acquire_management_lease(
                    &mut stream,
                    &expected,
                    session.record_object,
                    Instant::now() + Duration::from_secs(1),
                )
                .unwrap_err();
                if valid_peer {
                    assert!(
                        error.starts_with("cannot send terminal lease request:"),
                        "{error}",
                    );
                } else {
                    assert_eq!(
                        error,
                        "terminal management peer differs from its Ready process identity",
                    );
                }
            }
        }
    }

    #[test]
    fn managed_orbit_contenders_report_already_managed() {
        let root = temporary_directory();
        let mut winner = leased_orbit(&root, "exec sleep 30");
        let expected = format!("terminal run {} is already managed", winner.run_id());
        let errors: Vec<_> = (0..16)
            .map(|_| {
                super::recover_sessions(
                    &root,
                    crate::supervisor::LaunchMode::Workspace,
                    "g1-00000000000000000000000000000001",
                    None,
                    Instant::now() + Duration::from_secs(5),
                )
                .err()
            })
            .collect();
        stop_managed_sessions(std::slice::from_mut(&mut winner), Duration::from_secs(5)).unwrap();
        fs::remove_dir_all(root).unwrap();
        for error in errors {
            assert_eq!(error.as_deref(), Some(expected.as_str()));
        }
    }

    #[test]
    fn lost_owner_cleanup_requires_death_and_original_owned_objects() {
        let root = TempDir::new();
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let (_presentation, host) = bind_live_run(&root, 1, "run-lost-owner", child.id());
        let bytes = fs::read(&host.record).unwrap();
        let (lease, peer) = UnixStream::pair().unwrap();
        lease.set_nonblocking(true).unwrap();
        drop(peer);
        let mut session = RunningSession {
            number: 1,
            id: host.identity.session_id.clone(),
            endpoint: host.endpoint.clone(),
            record: host.record.clone(),
            record_object: super::object_identity(&fs::symlink_metadata(&host.record).unwrap()),
            identity: host.identity,
            origin_build: None,
            presentation_protocols: None,
            orbit_log: None,
            lease,
            request: None,
            clock: super::Clock(None),
            answered_status: None,
            answered_status_observed: None,
            answered_leave: None,
            naming: None,
            stop_sent: false,
            reap: super::Reap::Idle,
            default_shell: false,
            child: None,
            finished: None,
        };
        assert!(
            super::wait_and_finalize_tombstone(
                &mut session,
                Some(TerminationReason::NaturalExit),
                None,
                Instant::now() + Duration::from_millis(10),
            )
            .is_err()
        );
        assert!(host.record.exists() && host.endpoint.exists() && host.management.exists());
        assert!(!session.is_finished());
        child.kill().unwrap();
        wait_until("test owner did not exit", HANG, || {
            super::recorded_process_is_dead(&session.identity).unwrap()
        });

        let held_record = root.join("held-record");
        fs::rename(&host.record, &held_record).unwrap();
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&host.record)
            .unwrap()
            .write_all(&bytes)
            .unwrap();
        assert!(super::session_finished(&mut session).is_err());
        assert_eq!(fs::read(&host.record).unwrap(), bytes);
        assert!(host.endpoint.exists() && host.management.exists());
        fs::remove_file(&host.record).unwrap();
        fs::rename(held_record, &host.record).unwrap();

        let held_endpoint = root.join("held-endpoint");
        fs::rename(&host.endpoint, &held_endpoint).unwrap();
        let replacement = UnixListener::bind(&host.endpoint).unwrap();
        fs::set_permissions(
            &host.endpoint,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        )
        .unwrap();
        assert!(super::session_finished(&mut session).is_err());
        assert!(host.record.exists() && host.endpoint.exists());
        fs::remove_file(&host.endpoint).unwrap();
        drop(replacement);
        fs::rename(held_endpoint, &host.endpoint).unwrap();

        assert!(
            super::wait_and_finalize_tombstone(
                &mut session,
                Some(TerminationReason::ExplicitStop),
                None,
                Instant::now() + Duration::from_secs(1),
            )
            .is_err()
        );
        assert_eq!(super::session_finished(&mut session).unwrap(), Some(1));
        assert_eq!(
            session.end(),
            Some(super::SessionEnd::OwnerLost(Some(ProcessOutcome::Signal(
                libc::SIGKILL
            ))))
        );
        assert!(session.is_finished());
        assert!(
            crate::platform::process(child.id()).unwrap().is_none(),
            "lost direct child was not reaped"
        );
        assert!(!host.record.exists() && !host.endpoint.exists() && !host.management.exists());
        assert!(
            stop_managed_sessions(&mut [session], Duration::from_secs(1))
                .unwrap()
                .is_empty(),
            "owner loss was reported as successful Stop"
        );
        let _ = child.wait();
    }

    #[test]
    fn recorded_process_is_dead_checks_its_identity_until_reaped() {
        let mut child = ChildGuard::new(Command::new("sleep").arg("30").spawn().unwrap());
        let start = crate::platform::process(child.id())
            .unwrap()
            .expect("live child has no process")
            .start;
        let endpoint = EndpointIdentity {
            path: Vec::new(),
            object: ObjectIdentity {
                device: 1,
                inode: 1,
            },
        };
        let identity = LiveIdentity {
            session_id: "terminal-1".into(),
            run_id: "run-liveness".into(),
            component_generation: "g1-00000000000000000000000000000001".into(),
            record_generation: management::RECORD_GENERATION,
            management_generation: management::VERSION,
            process_id: child.id(),
            process_start: start,
            uid: super::effective_uid(),
            presentation: endpoint.clone(),
            management: endpoint,
        };
        let mismatched = LiveIdentity {
            process_start: start + 1,
            ..identity.clone()
        };
        let assert_start_checked = || {
            let error = super::recorded_process_is_dead(&mismatched).unwrap_err();
            assert!(error.contains("process start differs"), "{error}");
        };
        assert!(!super::recorded_process_is_dead(&identity).unwrap());
        assert_start_checked();
        child.kill().unwrap();
        wait_until("test child did not exit", HANG, || {
            super::recorded_process_is_dead(&identity).unwrap()
        });
        assert_start_checked();
        child.wait().unwrap();
        assert!(super::recorded_process_is_dead(&identity).unwrap());
    }

    /// After a profile refresh, a terminal whose Orbit runs management v8 is
    /// never driven: its record is refused, so no v9 lease key can reach a
    /// host that would not know it (eon-260mh.2.4). That host would refuse
    /// the key as an invalid request anyway, writing nothing.
    #[test]
    fn a_record_of_another_management_generation_is_refused() {
        let endpoint = |path: &str| EndpointIdentity {
            path: path.as_bytes().to_vec(),
            object: ObjectIdentity {
                device: 1,
                inode: 1,
            },
        };
        let identity = |management_generation| LiveIdentity {
            session_id: "terminal-1".into(),
            run_id: "run-1".into(),
            component_generation: "g1-00000000000000000000000000000001".into(),
            record_generation: management::RECORD_GENERATION,
            management_generation,
            process_id: std::process::id(),
            process_start: 1,
            uid: super::effective_uid(),
            presentation: endpoint("/run/g1/orbit.sock"),
            management: endpoint("/run/g1/orbit.sock.management"),
        };
        let validate = |identity: &LiveIdentity| {
            super::validate_management_identity(
                identity,
                "g1-00000000000000000000000000000001",
                None,
                false,
            )
        };
        assert!(validate(&identity(management::VERSION)).is_ok());
        for generation in [management::VERSION - 1, management::VERSION + 1] {
            assert_eq!(
                validate(&identity(generation)).unwrap_err(),
                "terminal record reports an unsupported management generation"
            );
        }
    }

    #[test]
    fn discovery_reaps_untracked_ended_children_before_removing_records() {
        let root = TempDir::private();
        for reason in [
            Some(TerminationReason::NaturalExit),
            Some(TerminationReason::ExplicitStop),
            None,
        ] {
            let mut child = Command::new("true").spawn().unwrap();
            let pid = child.id();
            let start = crate::platform::process(pid)
                .unwrap()
                .expect("live child has no process")
                .start;
            let endpoint = root.join("terminal-2.sock");
            let record = root.join("terminal-2.sock.record");
            let identity = LiveIdentity {
                session_id: "terminal-2".into(),
                run_id: format!("run-{pid}"),
                component_generation: "g1-00000000000000000000000000000001".into(),
                record_generation: management::RECORD_GENERATION,
                management_generation: management::VERSION,
                process_id: pid,
                process_start: start,
                uid: super::effective_uid(),
                presentation: EndpointIdentity {
                    path: endpoint.as_os_str().as_bytes().to_vec(),
                    object: ObjectIdentity {
                        device: 1,
                        inode: 1,
                    },
                },
                management: EndpointIdentity {
                    path: root
                        .join("terminal-2.sock.management")
                        .as_os_str()
                        .as_bytes()
                        .to_vec(),
                    object: ObjectIdentity {
                        device: 1,
                        inode: 2,
                    },
                },
            };
            wait_until("test child did not exit", HANG, || {
                super::recorded_process_is_dead(&identity).unwrap()
            });
            let deadline = Instant::now() + HANG;
            let value = reason.map_or_else(
                || ManagementRecord::Live(identity.clone()),
                |reason| {
                    ManagementRecord::Tombstone(Tombstone {
                        identity: identity.clone(),
                        reason,
                        outcome: ProcessOutcome::ExitCode(0),
                    })
                },
            );
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&record)
                .unwrap()
                .write_all(&management::encode_record(&value).unwrap())
                .unwrap();
            if let ManagementRecord::Tombstone(mut wrong) = value.clone() {
                wrong.identity.process_start += 1;
                fs::write(
                    &record,
                    management::encode_record(&ManagementRecord::Tombstone(wrong)).unwrap(),
                )
                .unwrap();
                let error = super::acquire_generation_sessions(
                    &root,
                    super::LaunchMode::Workspace,
                    "g1-00000000000000000000000000000001",
                    &[],
                    None,
                    deadline,
                )
                .err()
                .expect("wrong process start was accepted");
                assert!(error.contains("process start differs"), "{error}");
                assert!(
                    crate::platform::process(pid).unwrap().is_some(),
                    "wrong identity authorized child reaping"
                );
                assert!(record.exists(), "wrong identity retired its record");
                fs::write(&record, management::encode_record(&value).unwrap()).unwrap();
            }
            let pending_pair = super::pending_pair_marker(&endpoint);
            fs::write(&pending_pair, b"keep").unwrap();
            fs::set_permissions(&pending_pair, fs::Permissions::from_mode(0o644)).unwrap();
            let quick = crate::pair::marker(&endpoint);
            fs::write(&quick, b"expired").unwrap();
            let (sessions, _) = super::recover_sessions(
                &root,
                super::LaunchMode::Workspace,
                "g1-00000000000000000000000000000001",
                None,
                deadline,
            )
            .unwrap();
            let reaped = crate::platform::process(pid).unwrap().is_none();
            let _ = child.wait();
            assert!(sessions.is_empty());
            assert!(!record.exists());
            assert!(
                reaped,
                "discovery removed {reason:?} record without reaping its child"
            );
            assert_eq!(fs::read(&pending_pair).unwrap(), b"keep");
            assert!(!quick.exists());
            fs::remove_file(pending_pair).unwrap();
        }
    }

    struct UntrackedHost {
        root: PathBuf,
        child: Option<Child>,
        identity: LiveIdentity,
        record: PathBuf,
        endpoint: PathBuf,
        management: PathBuf,
        _listeners: [UnixListener; 2],
    }

    impl UntrackedHost {
        fn discover(
            &mut self,
            timeout: Duration,
            mut before_endpoint_check: impl FnMut(&mut Self),
        ) -> Result<Vec<super::ManagedCandidate>, String> {
            let root = self.root.clone();
            let mut checks = 0;
            let result = super::discover_untracked_runs(
                &root,
                super::LaunchMode::Workspace,
                "g1-00000000000000000000000000000001",
                &[],
                Instant::now() + timeout,
                super::PairCleanup::WithRecord,
                |identity| {
                    checks += 1;
                    assert_eq!(identity, &self.identity);
                    before_endpoint_check(self);
                },
            );
            assert_eq!(checks, 1);
            result
        }
    }

    impl Drop for UntrackedHost {
        fn drop(&mut self) {
            // ECHILD means discovery already reaped this PID.
            if let Some(child) = &mut self.child
                && matches!(child.try_wait(), Ok(None))
            {
                let _ = child.kill();
                let _ = child.wait();
            }
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn untracked_host(own_child: bool) -> UntrackedHost {
        let root = fs::canonicalize(temporary_directory()).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let child = own_child.then(|| Command::new("sleep").arg("30").spawn().unwrap());
        let pid = child.as_ref().map_or_else(std::process::id, Child::id);
        let (presentation, host) = bind_live_run(&root, 2, "run-discovery-race", pid);
        UntrackedHost {
            root,
            child,
            identity: host.identity,
            record: host.record,
            endpoint: host.endpoint,
            management: host.management,
            _listeners: [presentation, host.listener],
        }
    }

    fn publish_record(host: &UntrackedHost, record: &ManagementRecord) -> ObjectIdentity {
        let pending = host.root.join("pending-record");
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&pending)
            .unwrap();
        file.write_all(&management::encode_record(record).unwrap())
            .unwrap();
        fs::rename(pending, &host.record).unwrap();
        super::object_identity(&file.metadata().unwrap())
    }

    fn tombstone_of(identity: &LiveIdentity) -> ManagementRecord {
        ManagementRecord::Tombstone(Tombstone {
            identity: identity.clone(),
            reason: TerminationReason::NaturalExit,
            outcome: ProcessOutcome::ExitCode(0),
        })
    }

    #[test]
    fn carried_lease_accepts_exact_tombstone_before_peer_closes() {
        let host = untracked_host(false);
        let mut lease = UnixStream::connect(&host.management).unwrap();
        let (mut peer, _) = host._listeners[1].accept().unwrap();
        let identity = &host.identity;
        let live = super::read_management_record(&host.record)
            .unwrap()
            .unwrap();
        let inventory = eon_workspace_protocol::update::Host {
            terminal: identity.session_id.clone(),
            run: identity.run_id.clone(),
            origin: None,
            management: identity.management_generation,
            record_generation: identity.record_generation,
            orbs: None,
            orbf: None,
        };
        let validate = |stream: &UnixStream| {
            super::validate_carried_lease(
                stream,
                &host.root,
                &identity.component_generation,
                &inventory,
                live.object,
                identity.clone(),
            )
        };
        publish_record(&host, &tombstone_of(identity));
        peer.write_all(b"end").unwrap();
        assert!(validate(&lease).is_ok());
        let mut pending = [0; 3];
        lease.read_exact(&mut pending).unwrap();
        assert_eq!(&pending, b"end");

        let (wrong, _peer) = UnixStream::pair().unwrap();
        assert!(validate(&wrong).is_err());
        drop(peer);
        assert!(validate(&lease).is_ok());
    }

    fn end_unreaped(child: &mut Child) {
        child.kill().unwrap();
        loop {
            match rustix::process::waitid(
                rustix::process::WaitId::Pid(Pid::from_child(child)),
                rustix::process::WaitIdOptions::EXITED | rustix::process::WaitIdOptions::NOWAIT,
            ) {
                Ok(_) => break,
                Err(error) => assert_eq!(error, rustix::io::Errno::INTR, "{error}"),
            }
        }
    }

    #[test]
    fn discovery_reconciles_a_host_that_exits_in_order_before_its_endpoint_check() {
        for own_child in [true, false] {
            let mut host = untracked_host(own_child);
            let result = host.discover(Duration::from_secs(5), |host| {
                publish_record(host, &tombstone_of(&host.identity));
                fs::remove_file(&host.management).unwrap();
                fs::remove_file(&host.endpoint).unwrap();
                if let Some(child) = &mut host.child {
                    end_unreaped(child);
                }
            });
            assert!(result.unwrap().is_empty());
            assert!(!host.record.exists());
            if own_child {
                assert!(
                    crate::platform::process(host.identity.process_id)
                        .unwrap()
                        .is_none()
                );
            }
        }

        let mut host = untracked_host(false);
        let error = host
            .discover(Duration::from_millis(500), |host| {
                publish_record(host, &tombstone_of(&host.identity));
                fs::remove_file(&host.management).unwrap();
            })
            .err()
            .expect("cleanup succeeded while the presentation socket remained");
        assert!(error.contains("ended terminal cleanup exceeded"), "{error}");
        assert_eq!(
            fs::read(&host.record).unwrap(),
            management::encode_record(&tombstone_of(&host.identity)).unwrap()
        );
        assert!(host.endpoint.exists());
    }

    #[test]
    fn discovery_retires_a_host_that_dies_before_its_endpoint_check() {
        for remove_management in [false, true] {
            let mut host = untracked_host(true);
            let result = host.discover(Duration::from_secs(5), |host| {
                let missing = if remove_management {
                    &host.management
                } else {
                    &host.endpoint
                };
                fs::remove_file(missing).unwrap();
                end_unreaped(host.child.as_mut().unwrap());
            });
            assert!(result.unwrap().is_empty());
            assert!(!host.record.exists() && !host.endpoint.exists() && !host.management.exists());
            assert!(
                crate::platform::process(host.identity.process_id)
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn discovery_fails_closed_when_a_live_host_has_no_valid_endpoint() {
        let mut host = untracked_host(true);
        let original = fs::read(&host.record).unwrap();
        let object = super::object_identity(&fs::symlink_metadata(&host.record).unwrap());
        let error = host
            .discover(Duration::from_secs(5), |host| {
                fs::remove_file(&host.endpoint).unwrap();
            })
            .err()
            .expect("discovery accepted a missing socket for a live host");
        assert!(
            error.starts_with(&format!(
                "cannot inspect terminal endpoint {}:",
                host.endpoint.display()
            )),
            "{error}"
        );
        assert_eq!(fs::read(&host.record).unwrap(), original);
        assert_eq!(
            super::object_identity(&fs::symlink_metadata(&host.record).unwrap()),
            object
        );
        assert!(host.management.exists());
        assert!(!super::recorded_process_is_dead(&host.identity).unwrap());
    }

    /// A v10 record or tombstone is refused before recovery touches its endpoints.
    #[test]
    fn discovery_fails_closed_on_a_management_v10_record() {
        let host = untracked_host(false);
        for record in [
            ManagementRecord::Live(host.identity.clone()),
            tombstone_of(&host.identity),
        ] {
            let mut older = management::encode_record(&record).unwrap();
            older[4..6].copy_from_slice(&10u16.to_le_bytes());
            fs::write(&host.record, &older).unwrap();
            let error = super::discover_untracked_runs(
                &host.root,
                super::LaunchMode::Workspace,
                "g1-00000000000000000000000000000001",
                &[],
                Instant::now() + Duration::from_secs(5),
                super::PairCleanup::WithRecord,
                |_| panic!("a v10 record reached its endpoint check"),
            )
            .err()
            .expect("discovery accepted a v10 record");
            assert!(error.starts_with("invalid terminal record"), "{error}");
            assert_eq!(fs::read(&host.record).unwrap(), older);
            assert!(host.endpoint.exists() && host.management.exists());
        }
    }

    #[test]
    fn discovery_preserves_a_replacement_endpoint_after_a_tombstone() {
        let mut host = untracked_host(true);
        let tombstone = tombstone_of(&host.identity);
        let mut published = None;
        let error = host
            .discover(Duration::from_secs(5), |host| {
                published = Some(publish_record(host, &tombstone));
                fs::remove_file(&host.management).unwrap();
                fs::rename(&host.endpoint, host.root.join("held-endpoint")).unwrap();
                fs::write(&host.endpoint, b"replacement").unwrap();
            })
            .err()
            .expect("discovery accepted a replacement endpoint");
        assert!(error.contains("replaced during cleanup"), "{error}");
        assert_eq!(fs::read(&host.endpoint).unwrap(), b"replacement");
        assert_eq!(
            fs::read(&host.record).unwrap(),
            management::encode_record(&tombstone).unwrap()
        );
        assert_eq!(
            super::object_identity(&fs::symlink_metadata(&host.record).unwrap()),
            published.unwrap()
        );
    }

    #[test]
    fn discovery_requires_a_matching_record_to_settle_a_failed_endpoint_check() {
        for (tombstone, same_run) in [(true, false), (false, true), (false, false)] {
            let mut host = untracked_host(true);
            let mut identity = host.identity.clone();
            if !same_run {
                identity.run_id = "run-other".into();
            }
            let replacement = if tombstone {
                tombstone_of(&identity)
            } else {
                ManagementRecord::Live(identity)
            };
            let original = super::object_identity(&fs::symlink_metadata(&host.record).unwrap());
            let mut published = None;
            let error = host
                .discover(Duration::from_secs(5), |host| {
                    fs::remove_file(&host.endpoint).unwrap();
                    published = Some(publish_record(host, &replacement));
                    if !tombstone {
                        end_unreaped(host.child.as_mut().unwrap());
                    }
                })
                .err()
                .expect("discovery accepted a replacement record");
            assert!(
                error.contains("cannot inspect terminal endpoint"),
                "{error}"
            );
            let published = published.unwrap();
            assert_ne!(published, original);
            assert_eq!(
                fs::read(&host.record).unwrap(),
                management::encode_record(&replacement).unwrap()
            );
            assert_eq!(
                super::object_identity(&fs::symlink_metadata(&host.record).unwrap()),
                published
            );
            assert!(host.management.exists());
            let process = crate::platform::process(host.identity.process_id)
                .unwrap()
                .expect("discovery reaped the host");
            assert_eq!(process.ended, !tombstone);
        }

        for unreadable in [false, true] {
            let mut host = untracked_host(false);
            let error = host
                .discover(Duration::from_secs(5), |host| {
                    fs::remove_file(&host.endpoint).unwrap();
                    fs::remove_file(&host.record).unwrap();
                    if unreadable {
                        std::os::unix::fs::symlink(&host.management, &host.record).unwrap();
                    }
                })
                .err()
                .expect("discovery accepted an unavailable record");
            let expected = if unreadable {
                assert_eq!(fs::read_link(&host.record).unwrap(), host.management);
                format!("cannot open {}:", host.record.display())
            } else {
                assert!(!host.record.exists());
                format!(
                    "cannot inspect terminal endpoint {}:",
                    host.endpoint.display()
                )
            };
            assert!(error.starts_with(&expected), "{error}");
            assert!(host.management.exists());
        }
    }

    #[test]
    fn rollback_after_child_exit_keeps_the_terminal_number_creatable() {
        let root = TempDir::private();
        let record = root.join("terminal-5.sock.record");
        for tombstone in [true, false] {
            let mut orbit = Command::new("true").spawn().unwrap();
            if !tombstone {
                // Orbit itself ended after Ready; Eon has already observed it.
                orbit.wait().unwrap();
            }
            let super::FailedStart {
                child: mut orbit,
                claim,
                ..
            } = published_start(&root, orbit, tombstone, |_| {});
            let pid = orbit.id();
            super::rollback_unleased_orbit(
                &mut orbit,
                &claim,
                (
                    "run-5",
                    "g1-00000000000000000000000000000001",
                    &root.join("terminal-5.sock"),
                ),
                Duration::from_secs(2),
                &mut super::sleep_until,
            )
            .unwrap();
            assert!(
                !record.exists()
                    && !root.join("terminal-5.sock").exists()
                    && !root.join("terminal-5.sock.management").exists(),
                "rollback left residue (tombstone: {tombstone})"
            );
            assert!(
                crate::platform::process(pid).unwrap().is_none(),
                "rollback did not reap the terminal"
            );
            drop(super::ReadyClaim::create(&record).unwrap());
        }
    }

    /// A leased run of `session-<number>` whose tombstone for `reason` is
    /// already recorded, with the lease's other end as Orbit's.
    pub(crate) fn tombstoned_session(
        root: &Path,
        number: usize,
        reason: TerminationReason,
    ) -> (RunningSession, UnixStream, Tombstone) {
        let endpoint = crate::workspace::terminal_endpoint(root, number);
        let identity = LiveIdentity {
            session_id: format!("terminal-{number}"),
            run_id: format!("run-{number}"),
            component_generation: "g1-00000000000000000000000000000001".into(),
            record_generation: management::RECORD_GENERATION,
            management_generation: management::VERSION,
            process_id: std::process::id(),
            process_start: 1,
            uid: super::effective_uid(),
            presentation: EndpointIdentity {
                path: endpoint.as_os_str().as_bytes().to_vec(),
                object: ObjectIdentity {
                    device: 1,
                    inode: 1,
                },
            },
            management: EndpointIdentity {
                path: root
                    .join(format!("management-{number}"))
                    .as_os_str()
                    .as_bytes()
                    .to_vec(),
                object: ObjectIdentity {
                    device: 1,
                    inode: 2,
                },
            },
        };
        let tombstone = Tombstone {
            identity: identity.clone(),
            reason,
            outcome: ProcessOutcome::ExitCode(0),
        };
        let record = root.join(format!("terminal-{number}.record"));
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&record)
            .unwrap()
            .write_all(
                &management::encode_record(&ManagementRecord::Tombstone(tombstone.clone()))
                    .unwrap(),
            )
            .unwrap();
        let (lease, peer) = UnixStream::pair().unwrap();
        lease.set_nonblocking(true).unwrap();
        let session = RunningSession {
            number,
            id: identity.session_id.clone(),
            endpoint,
            record_object: super::object_identity(&fs::symlink_metadata(&record).unwrap()),
            record,
            identity,
            origin_build: None,
            presentation_protocols: None,
            orbit_log: None,
            lease,
            request: None,
            clock: super::Clock(None),
            answered_status: None,
            answered_status_observed: None,
            answered_leave: None,
            naming: None,
            stop_sent: false,
            reap: super::Reap::Idle,
            default_shell: false,
            child: None,
            finished: None,
        };
        (session, peer, tombstone)
    }

    /// Drains `session` for an Update until it settles or refuses, as
    /// Commit's barrier does, within a generous bound that only catches a
    /// hang.
    fn drain_until(session: &mut RunningSession, log: &DiagnosticLog) -> Result<(), &'static str> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !super::drain_for_update(session, log)? {
            assert!(Instant::now() < deadline, "the lease drain never settled");
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// Whether the scripted Orbit has nothing more to read: no second request
    /// and no Stop.
    fn quiet(peer: &mut UnixStream) -> bool {
        peer.set_nonblocking(true).unwrap();
        let quiet = matches!(peer.read(&mut [0; 64]), Err(error) if error.kind() == io::ErrorKind::WouldBlock);
        peer.set_nonblocking(false).unwrap();
        quiet
    }

    /// C02: an Update's drain finishes the frames already issued on a lease,
    /// across a partly written request and a reply split between its header
    /// and body, in both the supervisor's and a drainer's reader. It never
    /// writes a request again, reads past a reply or sends a Stop, and keeps
    /// a `ProgramStatus` answer with its original deadline for attention.
    #[test]
    fn an_update_drain_finishes_issued_frames_once_without_resending() {
        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let paste = ManagementClientMessage::Input {
            input: LeaseInput::Paste("a".repeat(management::MAX_INPUT_PASTE_BYTES)),
            quiet_ms: 0,
        };
        let input = ManagementServerMessage::Input { bracketed: true };
        let status =
            ManagementServerMessage::ProgramStatus(orbit_protocol::management::ProgramStatus {
                count: 0,
                background: 0,
                processes: Default::default(),
                foreground: orbit_protocol::management::Foreground::Child,
                update: 7,
                terminal_title: "title".into(),
                omitted: Vec::new(),
                records: Vec::new(),
            });
        let (rv, visible) = (
            ManagementClientMessage::ReadVisible,
            ManagementServerMessage::Visible(visible("ok")),
        );
        for (number, kind, message, reply, drained) in [
            (1, RequestKind::Terminal, &paste, &input, false),
            (2, RequestKind::Terminal, &paste, &input, true),
            (
                3,
                RequestKind::ProgramStatus,
                &ManagementClientMessage::ProgramStatus,
                &status,
                false,
            ),
            (4, RequestKind::AttentionVisible, &rv, &visible, true),
        ] {
            let (mut session, mut peer, _) =
                tombstoned_session(&root, number, TerminationReason::NaturalExit);
            peer.set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            // A send buffer smaller than the paste leaves the request partly
            // unwritten until the peer reads.
            socket2::SockRef::from(&session.lease)
                .set_send_buffer_size(4096)
                .unwrap();
            let deadline = Instant::now() + Duration::from_millis(250);
            if drained {
                super::send_drained_request(&mut session, kind, message, deadline).unwrap();
            } else {
                super::send_request(&mut session, kind, message, deadline).unwrap();
                assert!(
                    number == 3 || !session.request.as_ref().unwrap().unsent.is_empty(),
                    "the paste was written whole"
                );
            }
            assert_eq!(super::drain_for_update(&mut session, &log), Ok(false));
            let reply = management::encode_server_message(reply).unwrap();
            let orbit = thread::spawn(move || {
                let request = read_request(&mut peer);
                peer.write_all(&reply[..management::HEADER_BYTES]).unwrap();
                thread::sleep(Duration::from_millis(50));
                peer.write_all(&reply[management::HEADER_BYTES..]).unwrap();
                (request, peer)
            });
            drain_until(&mut session, &log).unwrap();
            let (request, mut peer) = orbit.join().unwrap();
            assert_eq!(&request, message, "terminal-{number} got another request");
            assert!(quiet(&mut peer), "terminal-{number} was sent more");
            assert!(session.request.is_none());
            let kept = session.answered_status.take();
            if number == 3 {
                let reply = management::encode_server_message(&status).unwrap();
                assert_eq!(kept, Some((reply, deadline)));
            } else {
                assert_eq!(kept, None);
            }
            // Nothing more is read or sent once idle.
            assert_eq!(super::drain_for_update(&mut session, &log), Ok(true));
            assert!(quiet(&mut peer));
        }
    }

    /// C02: a reply that is not its request's answer, a lease that ends and
    /// bytes no request asked for refuse an Update's drain and leave the
    /// request, its bytes and the lease for the supervisor's next turn, which
    /// then reads them as it always does. A reply still partial when the drain
    /// gives up keeps its offset.
    #[test]
    fn an_update_drain_refuses_unsettled_leases_and_keeps_their_state() {
        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let (mut session, mut peer, tombstone) =
            tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let stopped =
            management::encode_server_message(&ManagementServerMessage::Stopped(tombstone))
                .unwrap();
        let mut malformed = stopped.clone();
        malformed[..4].copy_from_slice(b"XXXX");
        let deadline = Instant::now() + Duration::from_secs(2);
        for reply in [&stopped, &malformed] {
            super::send_request(
                &mut session,
                RequestKind::ProgramStatus,
                &ManagementClientMessage::ProgramStatus,
                deadline,
            )
            .unwrap();
            read_request(&mut peer);
            // Half a reply at the drain's end keeps its offset.
            peer.write_all(&reply[..management::HEADER_BYTES / 2])
                .unwrap();
            let start = Instant::now();
            while session.request.as_ref().unwrap().reply.len() < management::HEADER_BYTES / 2 {
                assert_eq!(super::drain_for_update(&mut session, &log), Ok(false));
                assert!(start.elapsed() < Duration::from_secs(10));
            }
            peer.write_all(&reply[management::HEADER_BYTES / 2..])
                .unwrap();
            assert_eq!(
                drain_until(&mut session, &log),
                Err("a terminal answered its request with another result")
            );
            assert!(session.answered_status.is_none());
            let request = session.request.as_ref().unwrap();
            assert!(reply.starts_with(&request.reply));
            // The poller then finishes the request as before.
            assert!(super::read_program_status(&mut session).is_err());
            assert!(session.request.is_none());
            if reply == &malformed {
                // The bad header ended the reply; what follows is unsolicited.
                assert_eq!(
                    super::drain_for_update(&mut session, &log),
                    Err("a terminal ended or sent a result no request asked for")
                );
                let mut rest = vec![0; reply.len() - management::HEADER_BYTES];
                session.lease.read_exact(&mut rest).unwrap();
            }
            assert!(quiet(&mut peer));
        }
        // A read's or send's reply of another class, here a status answer.
        super::send_request(
            &mut session,
            RequestKind::Terminal,
            &ManagementClientMessage::ReadVisible,
            deadline,
        )
        .unwrap();
        read_request(&mut peer);
        let status = management::encode_server_message(&ManagementServerMessage::Busy).unwrap();
        let mut wrong =
            management::encode_server_message(&ManagementServerMessage::Allowed).unwrap();
        peer.write_all(&wrong).unwrap();
        assert_eq!(
            drain_until(&mut session, &log),
            Err("a terminal answered its request with another result")
        );
        assert_eq!(session.request.as_ref().unwrap().reply, wrong);
        assert!(super::drain_request(&mut session).unwrap());
        // An AttachAllow answer is taken as naming takes it, and nothing is sent.
        let name = AttachName {
            process_id: 1,
            process_start: 2,
        };
        for (reply, named) in [(&wrong, true), (&status, false)] {
            super::send_request(
                &mut session,
                RequestKind::AttachAllow(name),
                &ManagementClientMessage::AttachAllow {
                    process_id: name.process_id,
                    process_start: name.process_start,
                },
                deadline,
            )
            .unwrap();
            read_request(&mut peer);
            peer.write_all(reply).unwrap();
            drain_until(&mut session, &log).unwrap();
            assert!(session.request.is_none());
            assert_eq!(
                matches!(session.naming, Some(Naming::Named(named)) if named == name),
                named
            );
            assert!(quiet(&mut peer));
        }
        // An AttachAllow reply of another class refuses.
        super::send_request(
            &mut session,
            RequestKind::AttachAllow(name),
            &ManagementClientMessage::AttachAllow {
                process_id: name.process_id,
                process_start: name.process_start,
            },
            deadline,
        )
        .unwrap();
        read_request(&mut peer);
        wrong =
            management::encode_server_message(&ManagementServerMessage::Input { bracketed: false })
                .unwrap();
        peer.write_all(&wrong).unwrap();
        assert_eq!(
            drain_until(&mut session, &log),
            Err("a terminal answered its request with another result")
        );
        assert!(session.request.is_some());
        assert!(super::drain_request(&mut session).unwrap());
        // A leave key's reply of another class refuses and keeps its request.
        assert_eq!(session.start_leave_key(pair::leave_input(), 1), Ok(true));
        read_request(&mut peer);
        let visible =
            management::encode_server_message(&ManagementServerMessage::Visible(visible("ok")))
                .unwrap();
        peer.write_all(&visible).unwrap();
        assert_eq!(
            drain_until(&mut session, &log),
            Err("a terminal answered its request with another result")
        );
        assert!(session.request.is_some());
        assert!(super::drain_request(&mut session).unwrap());
        // Bytes with no request stay unread for the EOF probe.
        peer.write_all(&stopped).unwrap();
        assert_eq!(
            drain_until(&mut session, &log),
            Err("a terminal ended or sent a result no request asked for")
        );
        let mut unsolicited = vec![0; stopped.len()];
        session.lease.read_exact(&mut unsolicited).unwrap();
        assert_eq!(unsolicited, stopped);
        // A lease that ends under its request, in either reader.
        for drained in [false, true] {
            let (mut session, peer, _) = tombstoned_session(
                &root,
                if drained { 3 } else { 2 },
                TerminationReason::NaturalExit,
            );
            let (k, message) = (RequestKind::Terminal, ManagementClientMessage::ReadVisible);
            if drained {
                super::send_drained_request(&mut session, k, &message, deadline).unwrap();
            } else {
                super::send_request(&mut session, k, &message, deadline).unwrap();
            }
            drop(peer);
            assert_eq!(
                drain_until(&mut session, &log),
                Err("a terminal ended before answering its request")
            );
            assert!(session.request.is_some());
        }
    }

    #[test]
    fn failed_natural_cleanup_still_finalizes_other_runs_and_restores_leases() {
        let root = TempDir::new();
        let mut peers = Vec::new();
        let mut sessions = Vec::new();
        for (index, reason) in [
            TerminationReason::NaturalExit,
            TerminationReason::ExplicitStop,
        ]
        .into_iter()
        .enumerate()
        {
            let (session, mut peer, tombstone) = tombstoned_session(&root, index + 1, reason);
            peer.write_all(
                &management::encode_server_message(&ManagementServerMessage::Stopped(tombstone))
                    .unwrap(),
            )
            .unwrap();
            peers.push(peer);
            sessions.push(session);
        }
        fs::write(&sessions[0].endpoint, "replacement").unwrap();
        let error = stop_managed_sessions(&mut sessions, Duration::from_secs(1)).unwrap_err();
        assert!(error.contains("replaced during cleanup"), "{error}");
        assert!(
            sessions[1].is_finished(),
            "one failure skipped a completed run"
        );
        assert!(!sessions[1].record.exists());
        assert_eq!(
            fs::read_to_string(&sessions[0].endpoint).unwrap(),
            "replacement"
        );
        for session in &sessions {
            assert_eq!(session.lease.read_timeout().unwrap(), None);
            assert_eq!(session.lease.write_timeout().unwrap(), None);
            let flags = rustix::fs::fcntl_getfl(&session.lease).unwrap();
            assert!(flags.contains(rustix::fs::OFlags::NONBLOCK));
        }
        assert!(
            !super::send_program_status(&mut sessions[0], Instant::now()).unwrap(),
            "polled a lease with a Stop pending"
        );
    }

    #[test]
    fn a_stop_reports_a_terminal_that_ended_on_its_own_as_an_exit() {
        // How Orbit's end of the lease acts before Stop runs: its bytes and a
        // half-close, or a drop. A run that ended on its own and closed its
        // lease with no reply is an exit (EON-C15); any reply byte, or a run
        // that is not its own, still fails.
        let root = TempDir::new();
        let natural = TerminationReason::NaturalExit;
        let (_, _, other) = tombstoned_session(&root, 99, natural);
        let wrong =
            management::encode_server_message(&ManagementServerMessage::Stopped(other.clone()));
        let half = vec![0; management::HEADER_BYTES / 2];
        let invalid = vec![0xff; management::HEADER_BYTES];
        let rows = [
            ("closed, write fails", false, None, None),
            ("closed, read at EOF", false, Some(Vec::new()), None),
            (
                "replaced run",
                false,
                None,
                Some("does not match the acquired run"),
            ),
            (
                "wrong reply",
                false,
                Some(wrong.unwrap()),
                Some("wrong stop result"),
            ),
            (
                "truncated reply",
                false,
                Some(half.clone()),
                Some("does not match the acquired run"),
            ),
            (
                "closed, cleanup fails",
                false,
                None,
                Some("cannot reconcile natural exit"),
            ),
            ("closed during a drain", true, Some(Vec::new()), None),
            // Linux resets the lease: the peer left the request unread.
            ("reset during a drain", true, None, None),
            (
                "earlier reply cut short",
                true,
                Some(half),
                Some("does not match the acquired run"),
            ),
            (
                "invalid earlier reply",
                true,
                Some(invalid),
                Some("does not match the acquired run"),
            ),
        ];
        for (number, (row, status, peer, failure)) in rows.into_iter().enumerate() {
            let (mut session, mut orbit, tombstone) =
                tombstoned_session(&root, number + 1, natural);
            if row == "replaced run" {
                let replaced = ManagementRecord::Tombstone(Tombstone {
                    identity: other.identity.clone(),
                    ..tombstone
                });
                fs::write(
                    &session.record,
                    management::encode_record(&replaced).unwrap(),
                )
                .unwrap();
            }
            if row == "closed, cleanup fails" {
                fs::write(&session.endpoint, "replacement").unwrap();
            }
            if status {
                assert!(
                    super::send_program_status(&mut session, Instant::now()).unwrap(),
                    "{row}"
                );
            }
            let orbit = peer.map(|bytes| {
                orbit.write_all(&bytes).unwrap();
                close_writes(&orbit);
                orbit
            });
            let result =
                stop_managed_sessions(std::slice::from_mut(&mut session), Duration::from_secs(30));
            match failure {
                None => {
                    assert_eq!(result, Ok(Vec::new()), "{row}");
                    assert_eq!(
                        session.end(),
                        Some(super::SessionEnd::Managed(
                            natural,
                            ProcessOutcome::ExitCode(0)
                        )),
                        "{row}"
                    );
                    assert!(!session.record.exists(), "{row}");
                }
                Some(failure) => {
                    let error = result.unwrap_err();
                    assert!(error.contains(failure), "{row}: {error}");
                }
            }
            if row == "replaced run" {
                assert!(!session.is_finished(), "{row}");
                assert!(session.record.exists(), "{row}");
            }
            drop(orbit);
        }
        // Linux resets a lease whose peer closed with a request unread; the
        // reply read counts that as closed before any reply, as end of file.
        let (mut lease, orbit) = UnixStream::pair().unwrap();
        lease.write_all(b"unread").unwrap();
        drop(orbit);
        let deadline = Instant::now() + Duration::from_secs(30);
        assert!(matches!(
            read_management_response(&mut lease, deadline, "stop"),
            Ok(None)
        ));
    }

    /// Writes an executable shell script to a fresh path. A child shell writes
    /// it: had this process opened it for writing, a child forked meanwhile by
    /// a parallel test would inherit that descriptor, and exec would fail with
    /// ETXTBSY.
    pub(crate) fn script(path: &Path, body: &str) {
        let status = Command::new("/bin/sh")
            .args(["-c", "printf '%s' \"$1\" > \"$0\""])
            .arg(path)
            .arg(body)
            .stdin(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// A real Orbit run of `script`, leased by this Runtime. Orbit is the one
    /// at `ORBIT_BIN`, which eon-test and the eon package's check set.
    pub(crate) fn leased_orbit(root: &Path, script: &str) -> RunningSession {
        leased_orbit_at(root, 1, script, Duration::from_secs(5))
    }

    #[derive(Default)]
    pub(crate) struct OrbitSessions {
        pub(crate) sessions: Vec<RunningSession>,
    }

    impl OrbitSessions {
        pub(crate) fn pause(&mut self, index: usize) -> Pid {
            let pid = Pid::from_raw(orbit_pid(&self.sessions[index])).unwrap();
            kill_process(pid, Signal::STOP).unwrap();
            pid
        }

        /// Leaves a run that looks ended but cannot be reconciled: its Orbit is
        /// stopped with its record Live, and its lease reads end of file.
        pub(crate) fn stall(&mut self, index: usize) -> Pid {
            let pid = self.pause(index);
            close_lease(&self.sessions[index]);
            pid
        }
    }

    impl Drop for OrbitSessions {
        fn drop(&mut self) {
            self.sessions.iter_mut().for_each(resume);
            // A stalled lease can still send Stop, and the tombstone ends its run.
            let end = stop_managed_sessions(&mut self.sessions, Duration::from_secs(5));
            if let Err(error) = end {
                assert!(thread::panicking(), "{error}");
                eprintln!("cannot stop test Orbits: {error}");
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn lease_diagnostics(session: &RunningSession) -> String {
        let request = session.request.as_ref().map(|request| {
            let kind = match request.kind {
                RequestKind::ProgramStatus => "ProgramStatus",
                RequestKind::AttentionVisible => "AttentionVisible",
                RequestKind::AttachAllow(_) => "AttachAllow",
                RequestKind::Terminal => "Terminal",
                RequestKind::LeaveKey(_) => "LeaveKey",
            };
            format!(
                "{kind}, unsent={}, reply={}, overdue={:?}",
                request.unsent.len(),
                request.reply.len(),
                Instant::now().saturating_duration_since(request.deadline)
            )
        });
        let naming = match session.naming {
            None => "none".into(),
            Some(Naming::Named(name)) => format!("named {name:?}"),
            Some(Naming::Failed { name, retry }) => format!(
                "failed {name:?}, retry in {:?}",
                retry.saturating_duration_since(Instant::now())
            ),
        };
        let process = crate::platform::process(session.identity.process_id)
            .map(|process| process.map(|process| (process.start, process.ended)));
        let record = super::read_management_record(&session.record)
            .map(|record| record.map(|record| record.record));
        format!(
            "{} run {} pid {}, request={request:?}, naming={naming}, stop_sent={}, ended={}, process={process:?}, record={record:?}",
            session.id,
            session.run_id(),
            session.identity.process_id,
            session.stop_sent,
            session.is_finished()
        )
    }

    /// Waits for Orbit to close the old lease before a test acquires it again.
    pub(crate) fn release_lease(session: RunningSession) {
        let mut lease = &session.lease;
        let context = || {
            format!(
                "{} run {} at {}",
                session.id,
                session.run_id(),
                session.endpoint.display()
            )
        };
        lease
            .set_nonblocking(false)
            .and_then(|()| lease.set_read_timeout(Some(SESSION_CLEANUP_TIMEOUT)))
            .and_then(|()| lease.shutdown(std::net::Shutdown::Write))
            .unwrap_or_else(|error| panic!("{}: cannot close lease writes: {error}", context()));
        match lease.read_exact(&mut [0]) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                panic!(
                    "{}: timed out after {SESSION_CLEANUP_TIMEOUT:?} waiting for Orbit to release lease",
                    context()
                );
            }
            result => panic!(
                "{}: expected EOF from Orbit after releasing lease, got {result:?}",
                context()
            ),
        }
    }

    pub(crate) fn leased_orbit_with_program(
        root: &Path,
        script: &str,
        orbit: &Path,
    ) -> RunningSession {
        leased(root, 1, script, orbit, Duration::from_secs(5))
    }

    /// A real Orbit run of `script` as `terminal-<number>` at its endpoint
    /// under `runtime`, given `start` to become ready.
    pub(crate) fn leased_orbit_at(
        runtime: &Path,
        number: usize,
        script: &str,
        start: Duration,
    ) -> RunningSession {
        let orbit =
            PathBuf::from(std::env::var_os("ORBIT_BIN").expect("ORBIT_BIN names the Orbit to run"));
        leased(runtime, number, script, &orbit, start)
    }

    fn leased(
        runtime: &Path,
        number: usize,
        script: &str,
        orbit: &Path,
        start: Duration,
    ) -> RunningSession {
        fs::set_permissions(runtime, fs::Permissions::from_mode(0o700)).unwrap();
        let mut inputs = crate::fixtures::inputs();
        inputs.orbit = orbit.into();
        let log = DiagnosticLog::open_in(Ok(runtime.join("launch-logs")), "g1-test", "eon");
        super::start_orbit(
            &crate::supervisor::new_run_id(),
            &inputs,
            runtime,
            &crate::workspace::terminal_endpoint(runtime, number),
            &format!("terminal-{number}"),
            "g1-00000000000000000000000000000001",
            runtime,
            &["sh".into(), "-c".into(), script.into()],
            true,
            None,
            &log,
            Instant::now() + start,
            &mut super::FailedStarts::default(),
            &mut super::sleep_until,
        )
        .unwrap()
    }

    #[test]
    fn a_lease_deadline_does_not_spend_the_startup_rollback_budget() {
        let root = TempDir::private();
        let socket = root.join("orbit.sock");
        let record = super::artifact_path(&socket, ".record");
        let claim = super::ReadyClaim::create(&record).unwrap();
        let mut inputs = crate::fixtures::inputs();
        inputs.orbit = std::env::var_os("ORBIT_BIN").unwrap().into();
        let mut orbit = orbit_command(
            &inputs,
            &root,
            &socket,
            "terminal-1",
            "run-rollback",
            "g1-00000000000000000000000000000001",
            &root,
            &["sh".into(), "-c".into(), "exec sleep 300".into()],
            true,
            None,
            None,
        )
        .unwrap()
        .spawn()
        .unwrap();
        let wait = Instant::now() + SESSION_CLEANUP_TIMEOUT;
        while claim.retains_path().unwrap() {
            assert!(Instant::now() < wait, "Orbit did not publish Ready");
            thread::sleep(Duration::from_millis(1));
        }
        let super::RecordSnapshot {
            object,
            record: ManagementRecord::Live(identity),
        } = super::read_management_record(&record).unwrap().unwrap()
        else {
            panic!("no Live record")
        };
        let expired = Instant::now() - Duration::from_millis(1);
        let failure = super::acquire_management(
            super::ManagedCandidate {
                number: 1,
                endpoint: socket.clone(),
                record_path: record.clone(),
                record: object,
                identity,
            },
            None,
            expired,
        )
        .err()
        .unwrap();
        assert!(failure.contains("exceeded its deadline"), "{failure}");
        super::rollback_unleased_orbit(
            &mut orbit,
            &claim,
            (
                "run-rollback",
                "g1-00000000000000000000000000000001",
                &socket,
            ),
            SESSION_CLEANUP_TIMEOUT,
            &mut super::sleep_until,
        )
        .unwrap();
        assert!(!record.exists());
        assert!(!socket.exists());
        assert!(!super::artifact_path(&socket, ".management").exists());
        assert!(crate::platform::process(orbit.id()).unwrap().is_none());
        drop(super::ReadyClaim::create(&record).unwrap());
    }

    #[test]
    fn an_empty_claim_rolls_back_without_waiting_for_orbit() {
        let root = TempDir::private();
        let record = root.join("orbit.sock.record");
        let claim = super::ReadyClaim::create(&record).unwrap();
        // An Orbit that never publishes Ready and never exits by itself.
        let mut orbit = Command::new("sleep").arg("300").spawn().unwrap();
        let started = Instant::now();
        super::rollback_unleased_orbit(
            &mut orbit,
            &claim,
            (
                "never-ready",
                "g1-00000000000000000000000000000001",
                &root.join("orbit.sock"),
            ),
            SESSION_CLEANUP_TIMEOUT,
            &mut |_| panic!("an empty claim needs no wait"),
        )
        .unwrap();
        assert!(started.elapsed() < SESSION_CLEANUP_TIMEOUT);
        assert!(orbit.try_wait().unwrap().is_some(), "Orbit was not stopped");
        assert!(!record.exists());
    }

    pub(crate) fn retained_start(
        root: &Path,
        locked: bool,
    ) -> (
        super::FailedStarts,
        std::process::ChildStdin,
        u32,
        Option<fs::File>,
    ) {
        fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
        let record = root.join("orbit.sock.record");
        let claim = super::ReadyClaim::create(&record).unwrap();
        (&claim.file).write_all(b"1").unwrap();
        let hold = locked.then(|| fs::File::open(&record).unwrap());
        if let Some(lock) = &hold {
            lock.try_lock().unwrap();
        }
        let mut child = Command::new("sh")
            .args(["-c", "read line"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let (input, pid) = (child.stdin.take().unwrap(), child.id());
        let launch = (
            "marked",
            "g1-00000000000000000000000000000001",
            root.join("orbit.sock"),
        );
        let failure = super::rollback_unleased_orbit(
            &mut child,
            &claim,
            (launch.0, launch.1, &launch.2),
            Duration::from_millis(10),
            &mut super::sleep_until,
        )
        .unwrap_err();
        let expected = "invalid terminal record";
        assert!(failure.contains(expected), "{failure}");
        assert!(
            child.try_wait().unwrap().is_none(),
            "rollback signalled a marked child"
        );
        let mut start = failed_start(child, claim, root, "marked");
        (start.terminal, start.socket) = ("terminal-1".into(), launch.2);
        if !locked {
            fs::remove_file(&record).unwrap();
        }
        (super::FailedStarts(vec![start]), input, pid, hold)
    }

    fn wait_reaped(failed: &mut super::FailedStarts, log: &DiagnosticLog) {
        wait_until(
            "retained child was not reaped",
            SESSION_CLEANUP_TIMEOUT,
            || {
                failed.reap(log);
                !failed.running()
            },
        );
    }

    fn untracked_count(root: &Path) -> Result<usize, String> {
        let g = "g1-00000000000000000000000000000001";
        let t = Instant::now() + SESSION_CLEANUP_TIMEOUT;
        super::discover_untracked_runs(
            root,
            super::LaunchMode::Workspace,
            g,
            &[],
            t,
            super::PairCleanup::WithRecord,
            |_| panic!("unpublished start reached endpoint check"),
        )
        .map(|runs| runs.len())
    }

    fn failed_start(
        child: Child,
        claim: super::ReadyClaim,
        root: &Path,
        run: &str,
    ) -> super::FailedStart {
        super::FailedStart {
            child,
            claim,
            terminal: "terminal-5".into(),
            run_id: run.into(),
            generation: "g1-00000000000000000000000000000001".into(),
            socket: root.join("terminal-5.sock"),
            exited: false,
        }
    }

    /// A retained start of terminal-5 by `orbit`, whose record `edit` may
    /// make name another launch or process, with its endpoints bound.
    fn published_start(
        root: &Path,
        orbit: Child,
        tombstone: bool,
        edit: impl FnOnce(&mut LiveIdentity),
    ) -> super::FailedStart {
        let record = root.join("terminal-5.sock.record");
        let claim = super::ReadyClaim::create(&record).unwrap();
        let endpoint = |name: &str| {
            let path = root.join(name);
            drop(UnixListener::bind(&path).unwrap());
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            EndpointIdentity {
                object: super::object_identity(&fs::symlink_metadata(&path).unwrap()),
                path: path.as_os_str().as_bytes().to_vec(),
            }
        };
        let mut identity = LiveIdentity {
            session_id: "terminal-5".into(),
            run_id: "run-5".into(),
            component_generation: "g1-00000000000000000000000000000001".into(),
            record_generation: management::RECORD_GENERATION,
            management_generation: management::VERSION,
            process_id: orbit.id(),
            process_start: 1,
            uid: super::effective_uid(),
            presentation: endpoint("terminal-5.sock"),
            management: endpoint("terminal-5.sock.management"),
        };
        edit(&mut identity);
        let value = if tombstone {
            ManagementRecord::Tombstone(Tombstone {
                identity,
                reason: TerminationReason::NaturalExit,
                outcome: ProcessOutcome::ExitCode(0),
            })
        } else {
            ManagementRecord::Live(identity)
        };
        let published = root.join("published");
        super::private_file::create(&published)
            .unwrap()
            .write_all(&management::encode_record(&value).unwrap())
            .unwrap();
        fs::rename(&published, &record).unwrap();
        failed_start(orbit, claim, root, "run-5")
    }

    /// Once a retained start's exact child is reaped, its own record and
    /// endpoints go and its number is creatable again, also when its PID now
    /// names another process; a record naming another run or the same running
    /// process stays, keeping the start (EON-C15, eon-4bban).
    #[test]
    fn a_reaped_retained_start_retires_only_its_own_residue() {
        let start_of = |pid| crate::platform::process(pid).unwrap().unwrap().start;
        type Edit = fn(&mut LiveIdentity, u64);
        let rows: [(&str, bool, Edit, bool); 4] = [
            ("live record", false, |_, _| {}, true),
            (
                "other run",
                false,
                |id, _| id.run_id = "run-x".into(),
                false,
            ),
            // The PID now names another process: a different start time.
            ("reused pid", true, |id, _| id.process_start = 1, true),
            ("running", true, |id, at| id.process_start = at, false),
        ];
        for (row, running, edit, retired) in rows {
            let root = TempDir::private();
            let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
            let sibling = [
                root.join("terminal-6.sock"),
                root.join("terminal-6.sock.record"),
            ];
            for path in &sibling {
                fs::write(path, b"").unwrap();
            }
            let orbit = Command::new(if running { "sleep" } else { "true" })
                .args(running.then_some("300"))
                .spawn()
                .unwrap();
            let (pid, began) = (orbit.id(), if running { start_of(orbit.id()) } else { 0 });
            let mut start = published_start(&root, orbit, false, |id| edit(id, began));
            // A running process is treated as reaped elsewhere (`ECHILD`).
            start.exited = running;
            let mut failed = super::FailedStarts(vec![start]);
            let record = root.join("terminal-5.sock.record");
            wait_reaped(&mut failed, &log);
            failed.reap(&log);
            assert_eq!(
                (
                    failed.is_empty(),
                    !record.exists(),
                    !root.join("terminal-5.sock").exists()
                ),
                (retired, retired, retired),
                "{row}"
            );
            assert!(
                sibling.iter().all(|p| p.exists()) && !failed.running(),
                "{row}"
            );
            if retired {
                drop(super::ReadyClaim::create(&record).unwrap());
            }
            if running {
                let pid = Pid::from_raw(pid.cast_signed()).unwrap();
                kill_process(pid, Signal::KILL).unwrap();
                let w = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::empty());
                assert!(w.unwrap().is_some(), "{row}");
            }
        }
        // Real ECHILD: reap_untracked_child reaps the exact child before FailedStarts::reap.
        let root = TempDir::private();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let mut orbit = Command::new("cat").stdin(Stdio::piped()).spawn().unwrap();
        let (input, began) = (orbit.stdin.take().unwrap(), start_of(orbit.id()));
        let start = published_start(&root, orbit, false, |id| id.process_start = began);
        drop(input);
        let record = root.join("terminal-5.sock.record");
        let ManagementRecord::Live(id) = super::read_management_record(&record)
            .unwrap()
            .unwrap()
            .record
        else {
            panic!();
        };
        let reaped = super::reap_untracked_child(&id, Instant::now() + SESSION_CLEANUP_TIMEOUT);
        assert!(matches!(reaped, Ok(Some(ProcessOutcome::ExitCode(0)))));
        let mut failed = super::FailedStarts(vec![start]);
        failed.reap(&log);
        assert!(failed.is_empty() && !failed.running() && !record.exists());
    }

    /// A foreign inode at a reaped start's endpoint stays and keeps the number
    /// while the start's own record goes; a cleanup that fails is retried each
    /// turn until it succeeds; a reaped marked claim retires once its lock is
    /// free (eon-8303b); and a reaped child is never waited for again.
    #[test]
    fn a_failed_retained_cleanup_is_retried_without_waiting_again() {
        const GENERATION: &str = "g1-00000000000000000000000000000001";
        let root = TempDir::private();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let reaped = |start: &mut super::FailedStart| {
            start.child.wait().unwrap();
            start.exited = true;
        };
        let (presentation, record) = (
            root.join("terminal-5.sock"),
            root.join("terminal-5.sock.record"),
        );
        let mut start =
            published_start(&root, Command::new("true").spawn().unwrap(), false, |_| {});
        reaped(&mut start);
        // An endpoint Orbit already removed is simply gone.
        fs::remove_file(root.join("terminal-5.sock.management")).unwrap();
        // Keep the original linked while binding, so its inode is not reused.
        fs::rename(&presentation, root.join("original.sock")).unwrap();
        drop(UnixListener::bind(&presentation).unwrap());
        fs::remove_file(root.join("original.sock")).unwrap();
        let mut failed = super::FailedStarts(vec![start]);
        failed.reap(&log);
        assert!(failed.is_empty() && !record.exists() && presentation.exists());
        assert!(super::launch_holds_number(&presentation).unwrap());
        fs::remove_file(&presentation).unwrap();

        let mut start =
            published_start(&root, Command::new("true").spawn().unwrap(), false, |_| {});
        reaped(&mut start);
        // An unreadable record keeps the start until it is readable again.
        fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
        let mut failed = super::FailedStarts(vec![start]);
        assert!(failed.admit(super::MAX_SESSIONS - 2).is_ok());
        let capacity = failed.admit(super::MAX_SESSIONS - 1).unwrap_err();
        assert!(capacity.starts_with("capacity:"), "{capacity}");
        for _ in 0..2 {
            failed.reap(&log);
            assert_eq!(failed.0.len(), 1);
        }
        fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
        failed.reap(&log);
        assert!(failed.is_empty() && !record.exists());

        // Carried from eon-8303b: Orbit marks its claim, stalls past the start
        // deadline and dies afterwards, or rollback cannot win the lock.
        for locked in [false, true] {
            let mut child = Command::new("cat").stdin(Stdio::piped()).spawn().unwrap();
            let input = child.stdin.take().unwrap();
            let claim = super::ReadyClaim::create(&record).unwrap();
            (&claim.file).write_all(b"1").unwrap();
            let other = locked.then(|| fs::File::open(&record).unwrap());
            if let Some(lock) = &other {
                lock.try_lock().unwrap();
            }
            let launch = ("marked", GENERATION, presentation.as_path());
            let rb = super::rollback_unleased_orbit(
                &mut child,
                &claim,
                launch,
                Duration::ZERO,
                &mut |_| {},
            );
            assert!(rb.is_err());
            let mut failed = super::FailedStarts(vec![failed_start(child, claim, &root, "marked")]);
            failed.reap(&log);
            assert!(failed.running() && record.exists());
            drop(input);
            wait_reaped(&mut failed, &log);
            if let Some(lock) = other {
                assert!(!failed.is_empty() && record.exists());
                drop(lock);
                failed.reap(&log);
            }
            assert!(
                failed.is_empty() && !record.exists() && untracked_count(&root) == Ok(0),
                "locked={locked}"
            );
            drop(super::ReadyClaim::create(&record).unwrap());
        }

        // A child marked reaped is never waited for again: its zombie stays.
        let zombie = Command::new("true").spawn().unwrap();
        let pid = zombie.id();
        let ended = || {
            crate::platform::process(pid)
                .unwrap()
                .is_some_and(|p| p.ended)
        };
        wait_until("not a zombie", SESSION_CLEANUP_TIMEOUT, ended);
        let mut start = published_start(&root, zombie, false, |id| id.run_id = "run-other".into());
        start.exited = true;
        let mut failed = super::FailedStarts(vec![start]);
        failed.reap(&log);
        assert!(
            ended(),
            "reap waited for a child it had already seen reaped"
        );
        failed.0.pop().unwrap().child.wait().unwrap();
    }

    #[test]
    fn a_marked_failed_start_keeps_its_child_until_reaped_even_without_a_record() {
        let root = TempDir::new();
        let (mut failed, input, pid, _) = retained_start(&root, false);
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        failed.reap(&log);
        assert_eq!(failed.0.len(), 1);
        drop(input);
        wait_reaped(&mut failed, &log);
        assert!(failed.is_empty());
        assert!(crate::platform::process(pid).unwrap().is_none());
    }

    /// Orbit marked its claim, then ended before its record replaced it:
    /// rollback removes the claim only while it holds the claim's lock.
    #[test]
    fn soak_a_marked_claim_of_an_exited_start_goes_only_under_its_lock() {
        const GENERATION: &str = "g1-00000000000000000000000000000001";
        for locked_elsewhere in [true, false] {
            let root = TempDir::private();
            let record = root.join("terminal-5.sock.record");
            let claim = super::ReadyClaim::create(&record).unwrap();
            (&claim.file).write_all(b"1").unwrap();
            let other = fs::File::open(&record).unwrap();
            if locked_elsewhere {
                other.try_lock().unwrap();
            }
            let mut orbit = Command::new("true").spawn().unwrap();
            orbit.wait().unwrap();
            let rollback = super::rollback_unleased_orbit(
                &mut orbit,
                &claim,
                ("marked", GENERATION, &root.join("terminal-5.sock")),
                Duration::ZERO,
                &mut |_| panic!("an exited start needs no wait"),
            );
            if locked_elsewhere {
                assert!(rollback.is_err() && record.exists(), "{rollback:?}");
                continue;
            }
            let mut failed = super::FailedStarts(vec![failed_start(orbit, claim, &root, "marked")]);
            let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
            failed.reap(&log);
            assert!(failed.is_empty(), "an exited start stayed retained");
            let discovered = untracked_count(&root);
            let reused = super::ReadyClaim::create(&record).map(drop);
            assert_eq!((rollback, discovered, reused), (Ok(()), Ok(0), Ok(())));
        }
    }

    #[test]
    fn direct_orbit_cannot_replace_record_during_cleanup_window() {
        let tail = "--management-v11 terminal-5 run-direct g1-0 -- true";
        let busy = format!("orbit: {}", io::Error::from_raw_os_error(libc::EBUSY));
        let run = |s: &Path| {
            let mut c = Command::new(std::env::var_os("ORBIT_BIN").unwrap());
            c.arg("serve").arg(s).args(tail.split(' '));
            let o = c.output().unwrap();
            (o.status.success(), String::from_utf8(o.stderr).unwrap())
        };
        for (marked, bytes) in [(true, &b"1"[..]), (false, b"stale")] {
            let root = TempDir::private();
            let socket = root.join("terminal-5.sock");
            let record = super::artifact_path(&socket, ".record");
            let claim = super::ReadyClaim::create(&record).unwrap();
            (&claim.file).write_all(bytes).unwrap();
            let expected = claim.object;
            claim.file.try_lock().unwrap();
            if !marked {
                assert!(
                    super::cleanup_record(&record, expected, super::PairCleanup::WithRecord)
                        .is_err()
                        && record.exists()
                );
                claim.file.unlock().unwrap();
            }
            let (mut res, mut after) = ((true, String::new()), None);
            let cleanup = super::cleanup_record_with(
                &record,
                expected,
                marked,
                super::PairCleanup::WithRecord,
                || {
                    res = run(&socket);
                    let m = fs::symlink_metadata(&record).ok();
                    after = m.as_ref().map(super::object_identity);
                },
            );
            assert!(cleanup.is_ok() && after == Some(expected) && !record.exists());
            assert!(!res.0 && res.1.contains(&busy), "{}", res.1);
            if !marked {
                let stale = super::ReadyClaim::create(&record).unwrap();
                (&stale.file).write_all(b"stale").unwrap();
                drop(stale);
                let (ok, err) = run(&socket);
                assert!(ok, "{err}");
                let got = super::read_management_record(&record).unwrap().unwrap();
                use ManagementRecord::Tombstone;
                assert!(matches!(got.record, Tombstone(t) if t.identity.run_id == "run-direct"));
            }
        }
    }

    #[test]
    fn ready_claim_drop_preserves_locked_or_unowned_empty_claim() {
        let root = TempDir::private();
        let (locked, widened, free) = (root.join("l"), root.join("w"), root.join("f"));
        let claim = super::ReadyClaim::create(&locked).unwrap();
        let holder = fs::File::open(&locked).unwrap();
        holder.try_lock().unwrap();
        drop(claim);
        let widened_claim = super::ReadyClaim::create(&widened).unwrap();
        fs::set_permissions(&widened, fs::Permissions::from_mode(0o644)).unwrap();
        drop(widened_claim);
        drop(super::ReadyClaim::create(&free).unwrap());
        assert!(locked.exists() && widened.exists() && !free.exists());
    }

    #[test]
    fn startup_failure_names_the_orbit_log() {
        let root = TempDir::private();
        let launcher = root.join("orbit-startup-failure");
        script(
            &launcher,
            "#!/bin/sh\nprintf '%s\\n' 'orbit startup diagnostic' >&2\nexit 9\n",
        );
        let mut inputs = crate::fixtures::inputs();
        inputs.orbit = launcher;
        let log = DiagnosticLog::open_in(Ok(root.join("launch-logs")), "g1-test", "eon");
        let error = super::start_orbit(
            &crate::supervisor::new_run_id(),
            &inputs,
            &root,
            &root.join("orbit.sock"),
            "terminal-1",
            "g1-00000000000000000000000000000001",
            &root,
            &["sh".into(), "-c".into(), "exec sleep 30".into()],
            true,
            None,
            &log,
            Instant::now() + Duration::from_secs(5),
            &mut super::FailedStarts::default(),
            &mut super::sleep_until,
        )
        .err()
        .expect("an Orbit that exits before Ready started a terminal")
        .detail;
        assert!(
            error.contains("terminal exited before publishing Ready (status 9)"),
            "{error}"
        );
        for stage in [
            "spawned=",
            "marked=",
            "record=",
            "lease-start=",
            "startup rolled back",
            "command may have run",
        ] {
            assert!(error.contains(stage), "{error}");
        }
        let (_, orbit_log) = error
            .rsplit_once("; Orbit log: ")
            .expect("the startup failure names the Orbit log");
        assert!(
            Path::new(orbit_log).starts_with(root.join("launch-logs/orbit")),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(orbit_log).unwrap(),
            "orbit startup diagnostic\n"
        );
    }

    /// The run record of a leased Orbit this test started.
    pub(crate) fn record(session: &RunningSession) -> &Path {
        &session.record
    }

    /// Keeps `status` as the answer a terminal access drained for the
    /// poller, with its original `deadline`, observed at `session`'s clock.
    pub(crate) fn keep_status(
        session: &mut RunningSession,
        status: &orbit_protocol::management::ProgramStatus,
        deadline: Instant,
    ) {
        let reply = management::encode_server_message(&ManagementServerMessage::ProgramStatus(
            status.clone(),
        ))
        .unwrap();
        session.answered_status = Some((reply, deadline));
        session.answered_status_observed = Some(session.clock.now());
    }

    /// Pins `session`'s complete-frame clock to `at`.
    pub(crate) fn set_clock(session: &mut RunningSession, at: Instant) {
        let clock = super::Clock(Some(at));
        session.clock = clock;
        if let Some(request) = &mut session.request {
            request.clock = clock;
        }
    }

    pub(crate) fn await_drainer(session: &RunningSession) {
        let guard = Instant::now() + Duration::from_secs(5);
        while !matches!(
            session.request.as_ref().map(|r| &r.reader),
            Some(super::Reader::Drainer(drainer)) if drainer.thread.is_finished()
        ) {
            assert!(Instant::now() < guard, "a lease drainer never finished");
            thread::yield_now();
        }
    }

    pub(crate) fn request_pending(session: &RunningSession) -> bool {
        session.request.is_some()
    }

    /// Marks a run ended before the supervisor reaps it.
    pub(crate) fn finish(session: &mut RunningSession) {
        session.finished = Some(super::SessionEnd::OwnerLost(None));
    }

    /// Makes the row another run of its terminal, at the same endpoint.
    pub(crate) fn rerun(session: &mut RunningSession, run: &str) {
        session.identity.run_id = run.into();
    }

    /// Shuts the lease's read side, so the Runtime reads it as closed.
    pub(crate) fn close_lease(session: &RunningSession) {
        session.lease.shutdown(std::net::Shutdown::Read).unwrap();
    }

    /// The process id of a leased Orbit this test started.
    pub(crate) fn orbit_pid(session: &RunningSession) -> i32 {
        session.child.as_ref().unwrap().id() as i32
    }

    /// Continues an Orbit, unless it is reaped: another process can then have its id.
    pub(crate) fn resume(session: &mut RunningSession) {
        if let Some(Ok(None)) = session.child.as_mut().map(Child::try_wait) {
            let _ = kill_process(Pid::from_raw(orbit_pid(session)).unwrap(), Signal::CONT);
        }
    }

    /// Requests program status and reads the reply as the poller does.
    fn poll(session: &mut RunningSession) -> management::ProgramStatus {
        let deadline = Instant::now() + Duration::from_secs(2);
        assert!(super::send_program_status(session, deadline).unwrap());
        loop {
            match super::read_program_status(session).unwrap() {
                ProgramStatusRead::Pending => thread::sleep(Duration::from_millis(1)),
                ProgramStatusRead::Reply(status, _) => return status,
                ProgramStatusRead::Missed => panic!("program status missed its deadline"),
            }
        }
    }

    #[test]
    fn eof_probe_and_stop_never_misread_an_in_flight_program_status_reply() {
        let root = TempDir::new();
        let mut session = leased_orbit(
            &root,
            "printf '\\033]7501;state=working:id=w\\007'; exec sleep 30",
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while poll(&mut session).records.is_empty() {
            assert!(Instant::now() < deadline, "Orbit never reported the record");
            thread::sleep(Duration::from_millis(10));
        }

        // The whole reply is waiting on the lease, unread, when the EOF probe
        // runs.
        session
            .lease
            .write_all(
                &management::encode_client_message(&management::ClientMessage::ProgramStatus)
                    .unwrap(),
            )
            .unwrap();
        session.request = Some(super::LeaseRequest {
            kind: super::RequestKind::ProgramStatus,
            unsent: Vec::new(),
            reply: Vec::new(),
            deadline: Instant::now() + Duration::from_secs(2),
            observed: None,
            clock: super::Clock(None),
            reader: super::Reader::Lease,
        });
        let mut readable = [rustix::event::PollFd::new(
            &session.lease,
            rustix::event::PollFlags::IN,
        )];
        let timeout = rustix::event::Timespec {
            tv_sec: 2,
            tv_nsec: 0,
        };
        assert_eq!(
            rustix::event::poll(&mut readable, Some(&timeout)).unwrap(),
            1
        );
        assert_eq!(super::session_finished(&mut session).unwrap(), None);
        let ProgramStatusRead::Reply(status, _) = super::read_program_status(&mut session).unwrap()
        else {
            panic!("the EOF probe lost the in-flight reply");
        };
        assert_eq!(status.records[0].id, "w");

        // A Stop right behind a request waits for its reply first.
        assert!(super::send_program_status(&mut session, Instant::now()).unwrap());
        assert_eq!(
            stop_managed_sessions(std::slice::from_mut(&mut session), Duration::from_secs(5))
                .unwrap(),
            ["terminal-1"]
        );
    }

    #[test]
    fn stop_drains_attention_visible_probe_under_held_sync_output() {
        let root = TempDir::new();
        let cmd = "printf '\\033[?2026hheld\\033]7501;state=working:id=sync\\007'; exec sleep 30";
        let mut s = leased_orbit(&root, cmd);
        let limit = Instant::now() + Duration::from_secs(5);
        while poll(&mut s).records.is_empty() {
            assert!(Instant::now() < limit, "Orbit never saw held sync output");
            thread::sleep(Duration::from_millis(10));
        }
        let d = Instant::now() + Duration::from_millis(250);
        assert!(super::send_attention_visible(&mut s, d).unwrap());
        let stopped = stop_managed_sessions(std::slice::from_mut(&mut s), Duration::from_secs(5));
        assert_eq!(stopped.unwrap(), ["terminal-1"]);
    }

    /// The first answer Orbit gives this test process's `Hello`, and the
    /// connection, which holds an attachment while it stays open.
    pub(crate) fn hello(session: &RunningSession) -> (orbs::ServerMessage, UnixStream) {
        let bound = Duration::from_secs(5);
        let mut peer = eon_test_support::wait_unix_connect(&session.endpoint, bound).unwrap();
        peer.set_nonblocking(false).unwrap();
        peer.set_read_timeout(Some(bound)).unwrap();
        peer.set_write_timeout(Some(bound)).unwrap();
        peer.write_all(&orbs::encode_client_message(&orbs::ClientMessage::Hello).unwrap())
            .unwrap();
        let mut answer = Vec::new();
        let mut byte = [0];
        let length = loop {
            if let Some(length) = orbs::server_message_len(&answer).unwrap()
                && answer.len() >= length
            {
                break length;
            }
            peer.read_exact(&mut byte).unwrap();
            answer.push(byte[0]);
        };
        (
            orbs::decode_server_message(&answer[..length]).unwrap(),
            peer,
        )
    }

    fn named(session: &RunningSession) -> Option<AttachName> {
        match session.naming {
            Some(Naming::Named(name)) => Some(name),
            _ => None,
        }
    }

    pub(crate) fn drain_visible_probe(s: &mut RunningSession, peer: &mut UnixStream) -> bool {
        let kind = s.request.as_ref().map(|r| r.kind);
        let ok = matches!(kind, Some(RequestKind::AttentionVisible));
        if ok {
            assert_eq!(read_request(peer), ManagementClientMessage::ReadVisible);
            s.request = None;
        }
        ok
    }

    pub(crate) fn visible(text: &str) -> VisibleText {
        VisibleText {
            revision: 3,
            screen: Screen::Alternate,
            rows: 2,
            columns: 10,
            title: "title".into(),
            directory: b"/tmp".to_vec(),
            omitted_rows: 0,
            lossy: true,
            text: text.into(),
        }
    }

    /// Reads one whole management request from the Runtime's side of a lease.
    pub(crate) fn read_request(peer: &mut UnixStream) -> ManagementClientMessage {
        let mut request = Vec::new();
        let mut byte = [0];
        loop {
            if let Some(length) = management::client_message_len(&request).unwrap()
                && request.len() >= length
            {
                return management::decode_client_message(&request).unwrap();
            }
            peer.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
    }

    /// Answers each next request on `peer` with one of `replies`, in order,
    /// from another thread, and returns the requests it read.
    pub(crate) fn answer(
        peer: &UnixStream,
        replies: Vec<ManagementServerMessage>,
    ) -> thread::JoinHandle<Vec<ManagementClientMessage>> {
        let mut peer = peer.try_clone().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        thread::spawn(move || {
            replies
                .into_iter()
                .map(|reply| {
                    let request = read_request(&mut peer);
                    peer.write_all(&management::encode_server_message(&reply).unwrap())
                        .unwrap();
                    request
                })
                .collect()
        })
    }

    #[test]
    fn terminal_requests_map_every_answer_and_queue_behind_the_request_in_flight() {
        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let (mut session, peer, tombstone) =
            tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let paste = || LeaseInput::Paste("zq7".into());

        let orbit = answer(
            &peer,
            vec![ManagementServerMessage::Visible(visible("a\nb"))],
        );
        assert_eq!(super::read_visible(&mut session, &log), Ok(visible("a\nb")));
        assert_eq!(
            orbit.join().unwrap(),
            [ManagementClientMessage::ReadVisible]
        );
        let orbit = answer(
            &peer,
            vec![
                ManagementServerMessage::Input { bracketed: true },
                ManagementServerMessage::Input { bracketed: false },
            ],
        );
        assert_eq!(
            super::send_input(&mut session, paste(), 2000, &log),
            Ok(true)
        );
        assert_eq!(
            super::send_input(&mut session, LeaseInput::Enter, 2000, &log),
            Ok(false)
        );
        assert_eq!(
            orbit.join().unwrap(),
            [
                ManagementClientMessage::Input {
                    input: paste(),
                    quiet_ms: 2000,
                },
                ManagementClientMessage::Input {
                    input: LeaseInput::Enter,
                    quiet_ms: 2000,
                },
            ]
        );

        for (reply, expected) in [
            (
                ManagementServerMessage::Refused(Refusal::Typing),
                "person-typing",
            ),
            (
                ManagementServerMessage::Refused(Refusal::UnbracketedNewline),
                "unbracketed-newline",
            ),
            (
                ManagementServerMessage::Refused(Refusal::InvalidInput),
                "invalid-text",
            ),
            (
                ManagementServerMessage::Refused(Refusal::Closed),
                "terminal-ended",
            ),
            (
                ManagementServerMessage::Refused(Refusal::InputFull),
                "terminal-unavailable",
            ),
            (
                ManagementServerMessage::Refused(Refusal::InvalidRequest),
                "terminal-unavailable",
            ),
            (ManagementServerMessage::Busy, "terminal-unavailable"),
            (
                ManagementServerMessage::Stopped(tombstone.clone()),
                "terminal-ended",
            ),
            (ManagementServerMessage::Allowed, "terminal-unavailable"),
        ] {
            let orbit = answer(&peer, vec![reply]);
            let failure = super::send_input(&mut session, paste(), 2000, &log).unwrap_err();
            assert_eq!(failure.code, expected);
            assert!(!failure.detail.contains("zq7"), "{failure:?}");
            orbit.join().unwrap();
            assert!(session.request.is_none());
        }
        // A refused lease key is named as a key, not as text.
        let orbit = answer(
            &peer,
            vec![ManagementServerMessage::Refused(Refusal::InvalidInput)],
        );
        let failure =
            super::send_input(&mut session, crate::pair::leave_input(), 0, &log).unwrap_err();
        assert_eq!(failure.code, "invalid-key");
        assert!(
            failure.detail.starts_with("Orbit refused the key"),
            "{failure:?}"
        );
        orbit.join().unwrap();
        let orbit = answer(&peer, vec![ManagementServerMessage::Allowed]);
        assert_eq!(
            super::read_visible(&mut session, &log).unwrap_err().code,
            "terminal-unavailable"
        );
        orbit.join().unwrap();

        // A ProgramStatus in flight is answered first and kept for the
        // attention poller, which sends nothing new until it reads it.
        let status_deadline = Instant::now() + Duration::from_secs(2);
        assert!(super::send_program_status(&mut session, status_deadline).unwrap());
        let status = management::ProgramStatus {
            count: 0,
            background: 0,
            processes: Default::default(),
            foreground: management::Foreground::Child,
            update: 7,
            terminal_title: String::new(),
            omitted: Vec::new(),
            records: Vec::new(),
        };
        let orbit = answer(
            &peer,
            vec![
                ManagementServerMessage::ProgramStatus(status.clone()),
                ManagementServerMessage::Visible(visible("")),
            ],
        );
        assert_eq!(super::read_visible(&mut session, &log), Ok(visible("")));
        assert_eq!(
            orbit.join().unwrap(),
            [
                ManagementClientMessage::ProgramStatus,
                ManagementClientMessage::ReadVisible,
            ]
        );
        assert!(!super::send_program_status(&mut session, Instant::now()).unwrap());
        assert_eq!(
            super::program_status_deadline(&session),
            Some(status_deadline)
        );
        assert!(matches!(
            super::read_program_status(&mut session),
            Ok(ProgramStatusRead::Reply(kept, _)) if kept == status
        ));
        assert!(matches!(
            super::read_program_status(&mut session),
            Ok(ProgramStatusRead::Missed)
        ));
        assert_eq!(super::program_status_deadline(&session), None);
        // An AttachAllow in flight is answered and names its process first.
        let name = AttachName::of(std::process::id()).unwrap();
        name_presentation(std::slice::from_mut(&mut session), Some(name), false, &log);
        let orbit = answer(
            &peer,
            vec![
                ManagementServerMessage::Allowed,
                ManagementServerMessage::Input { bracketed: false },
            ],
        );
        assert_eq!(
            super::send_input(&mut session, paste(), 2000, &log),
            Ok(false)
        );
        assert!(matches!(
            orbit.join().unwrap()[0],
            ManagementClientMessage::AttachAllow { .. }
        ));
        assert_eq!(named(&session), Some(name));

        // An answer later than 2 s is unavailable. The request stays in
        // flight and holds the slot; a read behind it fails at once.
        let started = Instant::now();
        let failure = super::send_input(&mut session, paste(), 2000, &log).unwrap_err();
        assert_eq!(failure.code, "terminal-unavailable");
        assert!(failure.detail.contains("may still arrive"), "{failure:?}");
        assert!(super::delivery_uncertain(&failure), "{failure:?}");
        assert!(started.elapsed() >= Duration::from_secs(2));
        let mut late = peer.try_clone().unwrap();
        late.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert_eq!(
            read_request(&mut late),
            ManagementClientMessage::Input {
                input: paste(),
                quiet_ms: 2000,
            }
        );
        assert!(!super::send_program_status(&mut session, Instant::now()).unwrap());
        let started = Instant::now();
        assert_eq!(
            super::read_visible(&mut session, &log).unwrap_err().code,
            "terminal-unavailable"
        );
        assert!(started.elapsed() < super::TERMINAL_DEADLINE);
        // A late reply larger than any socket buffer is read in time while
        // the supervisor reads nothing (ORB-C13's slow-peer rule).
        let row = "x".repeat(99);
        let text = vec![row.as_str(); 9_000].join("\n");
        let mut big = visible(&text);
        big.rows = 9_000;
        big.columns = 99;
        late.set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        late.write_all(
            &management::encode_server_message(&ManagementServerMessage::Visible(big)).unwrap(),
        )
        .expect("Orbit's late reply waits unread");
        let deadline = Instant::now() + HANG;
        while session.request.is_some() {
            assert!(
                Instant::now() < deadline,
                "the late reply was never drained"
            );
            super::drain_given_up_requests(std::slice::from_mut(&mut session));
            thread::sleep(Duration::from_millis(1));
        }

        // A closed terminal has ended.
        drop(late);
        drop(peer);
        assert_eq!(
            super::read_visible(&mut session, &log).unwrap_err().code,
            "terminal-ended"
        );
    }

    fn send_message(stream: &mut UnixStream, message: ManagementServerMessage) {
        stream
            .write_all(&management::encode_server_message(&message).unwrap())
            .unwrap();
    }

    fn allow_read(stream: &mut UnixStream) {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
    }

    #[test]
    fn leave_keys_wait_drain_stash_timeout_and_keep_attempts_apart() {
        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let (mut session, mut peer, _) =
            tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let start = |session: &mut RunningSession, attempt| {
            session.start_leave_key(pair::leave_input(), attempt)
        };
        assert_eq!(start(&mut session, 10), Ok(true));
        let mut orbit = peer.try_clone().unwrap();
        let (waited_tx, waited) = std::sync::mpsc::channel();
        WAIT_HOOK.with(|h| *h.borrow_mut() = Some(Box::new(move || waited_tx.send(()).unwrap())));
        let answerer = thread::spawn(move || {
            allow_read(&mut orbit);
            let _ = read_request(&mut orbit);
            waited.recv_timeout(Duration::from_secs(5)).unwrap();
            send_message(
                &mut orbit,
                ManagementServerMessage::Refused(Refusal::InvalidInput),
            );
            assert_eq!(
                read_request(&mut orbit),
                ManagementClientMessage::ReadVisible
            );
            send_message(&mut orbit, ManagementServerMessage::Visible(visible("ok")));
        });
        assert_eq!(super::read_visible(&mut session, &log), Ok(visible("ok")));
        answerer.join().unwrap();
        assert!(matches!(session.answered_leave, Some((10, Err(_)))));
        session.answered_leave = None;
        assert_eq!(start(&mut session, 11), Ok(true));
        allow_read(&mut peer);
        let _ = read_request(&mut peer);
        send_message(
            &mut peer,
            ManagementServerMessage::Refused(Refusal::InvalidInput),
        );
        drain_until(&mut session, &log).unwrap();
        assert!(matches!(session.answered_leave, Some((11, Err(_)))));
        super::drain_given_up_requests(std::slice::from_mut(&mut session));
        assert!(session.answered_leave.is_none());
        let (mut pair_session, mut pair_peer, _) =
            tombstoned_session(&root, 2, TerminationReason::NaturalExit);
        let marker = pair::marker(&pair_session.endpoint);
        fs::write(&marker, "1-1-5\narmed\n").unwrap();
        let now = Instant::now();
        pair::quick_search_hidden(&marker, now, &log);
        assert_eq!(
            pair::drive_leave(&mut pair_session, now, &log),
            Some(LeaveStep::Send)
        );
        let (_, attempt) = pair::sending(&marker).unwrap();
        assert!(super::owns_leave(&pair_session, attempt));
        assert!(!super::owns_leave(&pair_session, attempt + 1));
        let timeout = super::poll_leave_key(&mut pair_session, now + Duration::from_secs(30));
        assert!(
            matches!(timeout, (true, Some((seen, Err(d)))) if seen == attempt && d.contains(super::LEAVE_TIMEOUT))
        );
        assert!(pair_session.leave_key_in_flight());
        pair_session.answered_leave = Some((attempt + 1, Err("stale".into())));
        super::drain_given_up_requests(std::slice::from_mut(&mut pair_session));
        assert!(pair_session.answered_leave.is_none());
        pair_session.answered_leave = Some((attempt, Ok(true)));
        super::drain_given_up_requests(std::slice::from_mut(&mut pair_session));
        assert!(pair_session.answered_leave.is_some());
        pair::forget_leave(&marker);
        allow_read(&mut pair_peer);
        let _ = read_request(&mut pair_peer);
        send_message(
            &mut pair_peer,
            ManagementServerMessage::Input { bracketed: false },
        );
        super::drain_given_up_requests(std::slice::from_mut(&mut pair_session));
        assert!(!pair_session.leave_key_in_flight() && pair_session.answered_leave.is_none());
    }

    #[test]
    fn leave_key_wrong_reply_classes_never_publish_terminal_text() {
        let root = TempDir::new();
        let secret = "leave-secret-terminal-text";
        let mut history = crate::scrollback::tests::history(Screen::Alternate, 0, 0);
        history.text = secret.into();
        for (number, reply) in [
            (1, ManagementServerMessage::Visible(visible(secret))),
            (2, ManagementServerMessage::History(history)),
        ] {
            let (mut session, mut peer, _) =
                tombstoned_session(&root, number, TerminationReason::NaturalExit);
            assert_eq!(session.start_leave_key(pair::leave_input(), 7), Ok(true));
            allow_read(&mut peer);
            let _ = read_request(&mut peer);
            send_message(&mut peer, reply);
            let (_, outcome) = super::poll_leave_key(&mut session, Instant::now());
            let (_, Err(detail)) = outcome.expect("a leave outcome") else {
                panic!("a wrong reply class was accepted")
            };
            assert!(detail.contains("unexpected reply"), "{detail}");
            assert!(!detail.contains(secret), "{detail}");
        }
    }

    /// EON-C36: a failed send says whether Orbit may have taken the input. A
    /// refusal, a closed PTY, an unsent request or a reader that failed on an
    /// earlier request sent nothing; a wrong reply or a lease that closes
    /// after the whole request leaves it uncertain. None claims the child
    /// exited.
    #[test]
    fn lease_failures_say_whether_the_input_was_sent() {
        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let (mut session, peer, tombstone) =
            tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        let key = || LeaseInput::key(orbs::PhysicalKey::ARROW_LEFT, orbs::Modifiers::SHIFT);
        let expect = |failure: eon_workspace_protocol::v53::Failure, code, detail, uncertain| {
            assert_eq!(failure.code, code, "{failure:?}");
            assert!(failure.detail.ends_with(detail), "{failure:?}");
            assert_eq!(
                super::delivery_uncertain(&failure),
                uncertain,
                "{failure:?}"
            );
            assert!(!failure.detail.contains("has ended"), "{failure:?}");
        };
        let lease_closed = "Orbit closed the management lease for terminal terminal-1 ";
        for (reply, code, detail, uncertain) in [
            (
                ManagementServerMessage::Refused(Refusal::Closed),
                "terminal-ended",
                "terminal terminal-1's PTY is closed; nothing was sent",
                false,
            ),
            (
                ManagementServerMessage::Refused(Refusal::Typing),
                "person-typing",
                "use --force",
                false,
            ),
            (
                ManagementServerMessage::Allowed,
                "terminal-unavailable",
                "Orbit returned the wrong result; the input may have been delivered",
                true,
            ),
        ] {
            let orbit = answer(&peer, vec![reply]);
            let failure = super::send_input(&mut session, key(), 0, &log).unwrap_err();
            expect(failure, code, detail, uncertain);
            orbit.join().unwrap();
        }
        // A stop tombstone in the reply's place says nothing of the input; a
        // terminal that is already stopping takes none, and says so.
        let orbit = answer(&peer, vec![ManagementServerMessage::Stopped(tombstone)]);
        let stopped = super::send_input(&mut session, key(), 0, &log).unwrap_err();
        orbit.join().unwrap();
        session.stop_sent = true;
        let stopping = super::send_input(&mut session, key(), 0, &log).unwrap_err();
        session.stop_sent = false;
        for (failure, uncertain) in [(stopped, true), (stopping, false)] {
            assert_eq!(failure.code, "terminal-ended", "{failure:?}");
            let said = super::delivery_uncertain(&failure);
            assert_eq!(said, uncertain, "{failure:?}");
        }
        // A code that Eon does not know proves nothing about the input.
        let unknown = crate::control::failure("later-code", "refused");
        assert!(super::delivery_uncertain(&unknown));
        // Orbit reads the whole request, then the lease closes.
        let orbit = {
            let mut peer = peer;
            thread::spawn(move || read_request(&mut peer))
        };
        let failure = super::send_input(&mut session, key(), 0, &log).unwrap_err();
        let detail = format!("{lease_closed}before replying; the input may have been delivered");
        expect(failure, "terminal-ended", &detail, true);
        assert_eq!(
            orbit.join().unwrap(),
            ManagementClientMessage::Input {
                input: key(),
                quiet_ms: 0,
            }
        );
        // The next request finds that request's lease closed, so it is never
        // sent; nor is one whose own write fails.
        let unsent = [
            "while a previous request was in flight; nothing was sent",
            "before the request finished sending; nothing was sent",
        ]
        .map(|detail| format!("{lease_closed}{detail}"));
        for detail in &unsent {
            let failure = super::send_input(&mut session, key(), 0, &log).unwrap_err();
            expect(failure, "terminal-ended", detail, false);
            session.request = None;
        }
        // A request whose local reader failed.
        let failed = || {
            let thread = thread::spawn(|| -> (Vec<u8>, Vec<u8>, bool, Option<Instant>) {
                panic!("reader failed")
            });
            while !thread.is_finished() {
                thread::sleep(Duration::from_millis(1));
            }
            Some(super::LeaseRequest {
                kind: RequestKind::Terminal,
                unsent: Vec::new(),
                reply: Vec::new(),
                deadline: Instant::now(),
                observed: None,
                clock: super::Clock(None),
                reader: super::Reader::Drainer(super::Drainer {
                    thread,
                    _request: std::sync::Arc::new(()),
                }),
            })
        };
        // That of the request just sent leaves its input uncertain, on a
        // lease that is still open.
        let (mut live, orbit, _) = tombstoned_session(&root, 2, TerminationReason::NaturalExit);
        live.request = failed();
        let deadline = Instant::now() + Duration::from_secs(2);
        let failure = super::await_reply(&mut live, true, deadline).unwrap_err();
        let detail = "the local lease reader failed before returning a reply; the input may \
                      have been delivered";
        expect(failure, "terminal-unavailable", detail, true);
        // The failure stands for that request: no later request is sent or
        // reads the lease it may have left mid-reply.
        for _ in 0..2 {
            let failure = super::send_input(&mut live, key(), 0, &log).unwrap_err();
            let detail = "the local lease reader failed while draining a previous request; \
                          nothing was sent";
            expect(failure, "terminal-unavailable", detail, false);
        }
        // Only the lease's EOF ends the run, and an open lease is seen at once.
        let started = Instant::now();
        assert_eq!(super::session_finished_within(&mut live, HANG), Ok(None));
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(orbit);
    }

    #[test]
    fn a_real_orbit_shows_lease_input_in_its_visible_text() {
        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let mut session = leased_orbit(&root, "printf 'ready\\n'; exec cat");
        let read_until = |session: &mut RunningSession, wanted: &dyn Fn(&str) -> bool| {
            let deadline = Instant::now() + HANG;
            loop {
                let visible = super::read_visible(session, &log).unwrap();
                if wanted(&visible.text) {
                    return visible;
                }
                assert!(
                    Instant::now() < deadline,
                    "never saw it: {:?}",
                    visible.text
                );
                thread::sleep(Duration::from_millis(10));
            }
        };
        let ready = read_until(&mut session, &|text| text.starts_with("ready"));
        assert_eq!(ready.screen, Screen::Primary);
        assert!(ready.lossy);
        // A ProgramStatus in flight does not hold the read up.
        assert!(super::send_program_status(&mut session, Instant::now()).unwrap());
        // cat never enables bracketed paste, so a line break is refused.
        assert_eq!(
            super::send_input(&mut session, LeaseInput::Paste("a\nb".into()), 2000, &log)
                .unwrap_err()
                .code,
            "unbracketed-newline"
        );
        assert_eq!(
            super::send_input(&mut session, LeaseInput::Paste("hello".into()), 2000, &log),
            Ok(false)
        );
        assert_eq!(
            super::send_input(&mut session, LeaseInput::Enter, 2000, &log),
            Ok(false)
        );
        // The line discipline echoes the line, then cat writes it back.
        read_until(&mut session, &|text| text.matches("hello").count() == 2);
        assert_eq!(
            stop_managed_sessions(std::slice::from_mut(&mut session), HANG).unwrap(),
            ["terminal-1"]
        );
        assert_eq!(
            super::read_visible(&mut session, &log).unwrap_err().code,
            "terminal-ended"
        );
    }

    #[test]
    fn attach_allow_shares_the_request_slot_and_names_the_one_peer_orbit_admits() {
        let root = TempDir::new();
        let mut session = leased_orbit(&root, "exec sleep 30");
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let other = ChildGuard::new(Command::new("sleep").arg("30").spawn().unwrap());
        let other_name = AttachName::of(other.id()).unwrap();
        let own = AttachName::of(std::process::id()).unwrap();
        let sessions = std::slice::from_mut(&mut session);

        // Unnamed, a managed Orbit admits no one.
        assert_eq!(hello(&sessions[0]).0, orbs::ServerMessage::Busy);

        // A naming that does not wait sends nothing behind an in-flight
        // ProgramStatus, whose reply stays the poller's.
        assert!(
            super::send_program_status(&mut sessions[0], Instant::now() + Duration::from_secs(2))
                .unwrap()
        );
        name_presentation(sessions, Some(other_name), false, &log);
        assert!(matches!(
            sessions[0].request,
            Some(super::LeaseRequest {
                kind: RequestKind::ProgramStatus,
                ..
            })
        ));
        while matches!(
            super::read_program_status(&mut sessions[0]).unwrap(),
            ProgramStatusRead::Pending
        ) {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(sessions[0].request.is_none());

        // An AttachAllow in flight holds the slot: no ProgramStatus is sent
        // behind it, and the poller does not take its reply.
        name_presentation(sessions, Some(other_name), false, &log);
        assert!(!super::send_program_status(&mut sessions[0], Instant::now()).unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        while named(&sessions[0]).is_none() {
            assert!(Instant::now() < deadline, "Orbit never allowed the name");
            assert!(matches!(
                super::read_program_status(&mut sessions[0]).unwrap(),
                ProgramStatusRead::Missed
            ));
            name_presentation(sessions, Some(other_name), false, &log);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(named(&sessions[0]), Some(other_name));
        assert!(sessions[0].request.is_none());
        // Another process is named, so this one is still refused.
        assert_eq!(hello(&sessions[0]).0, orbs::ServerMessage::Busy);

        // A waiting naming discards an in-flight ProgramStatus reply and
        // returns once Orbit admits the named process.
        assert!(
            super::send_program_status(&mut sessions[0], Instant::now() + Duration::from_secs(2))
                .unwrap()
        );
        name_presentation(sessions, Some(own), true, &log);
        assert_eq!(named(&sessions[0]), Some(own));
        assert!(sessions[0].request.is_none());
        let (answer, _attached) = hello(&sessions[0]);
        assert_eq!(answer, orbs::ServerMessage::Attached);
        // A lease that holds the name is not sent it again.
        name_presentation(sessions, Some(own), false, &log);
        assert!(sessions[0].request.is_none());

        assert_eq!(
            stop_managed_sessions(sessions, Duration::from_secs(5)).unwrap(),
            ["terminal-1"]
        );
        other.finish();
    }

    #[test]
    fn a_silent_terminal_delays_only_its_own_stop() {
        let roots = [TempDir::new(), TempDir::new()];
        let mut guard = OrbitSessions::default();
        for root in &roots {
            guard.sessions.push(leased_orbit(root, "exec sleep 30"));
        }
        guard.pause(0);
        let sessions = &mut guard.sessions;
        assert!(super::send_program_status(&mut sessions[0], Instant::now()).unwrap());
        assert!(stop_managed_sessions(sessions, Duration::from_secs(1)).is_err());
        assert!(
            sessions[1].is_finished(),
            "the silent terminal blocked another's Stop"
        );
        assert!(!sessions[0].is_finished());

        // Its lease survived the missed reply and still stops it.
        resume(&mut sessions[0]);
        assert_eq!(
            stop_managed_sessions(&mut sessions[..1], Duration::from_secs(5)).unwrap(),
            ["terminal-1"]
        );
    }

    #[test]
    fn an_orbit_stopped_by_a_signal_ends_only_its_terminal() {
        let roots = [TempDir::new(), TempDir::new()];
        let mut sessions = roots
            .iter()
            .map(|root| leased_orbit(root, "exec sleep 30"))
            .collect::<Vec<_>>();
        // Orbit answers its lease Stopped, unasked, and records the stop
        // (ORB-C12).
        kill_process(
            Pid::from_raw(orbit_pid(&sessions[0])).unwrap(),
            Signal::TERM,
        )
        .unwrap();
        wait_until(
            "the stopped terminal never ended",
            Duration::from_secs(5),
            || super::session_finished(&mut sessions[0]).unwrap().is_some(),
        );
        assert!(!sessions[0].record.exists());

        assert_eq!(super::session_finished(&mut sessions[1]).unwrap(), None);
        poll(&mut sessions[1]);
        assert_eq!(
            stop_managed_sessions(&mut sessions[1..], Duration::from_secs(5)).unwrap(),
            ["terminal-1"]
        );
    }

    #[test]
    fn an_undecodable_or_unsolicited_result_ends_only_its_request() {
        let root = TempDir::new();
        let request =
            management::encode_client_message(&management::ClientMessage::ProgramStatus).unwrap();
        let mut sent = vec![0; request.len()];
        let deadline = Instant::now() + Duration::from_secs(2);
        let (mut session, mut peer, tombstone) =
            tombstoned_session(&root, 1, TerminationReason::ExplicitStop);
        assert!(super::send_program_status(&mut session, deadline).unwrap());
        peer.read_exact(&mut sent).unwrap();
        assert_eq!(sent, request);
        peer.write_all(&[0xff; management::HEADER_BYTES]).unwrap();
        assert_eq!(super::session_finished(&mut session).unwrap(), None);
        assert!(!matches!(
            super::read_program_status(&mut session),
            Ok(ProgramStatusRead::Reply(_, _))
        ));

        // The next poll sends a fresh request and reads its reply.
        assert!(super::send_program_status(&mut session, deadline).unwrap());
        peer.read_exact(&mut sent).unwrap();
        assert_eq!(sent, request);
        peer.write_all(
            &management::encode_server_message(&ManagementServerMessage::ProgramStatus(
                management::ProgramStatus {
                    count: 0,
                    background: 0,
                    processes: Default::default(),
                    foreground: management::Foreground::Child,
                    update: 1,
                    terminal_title: String::new(),
                    omitted: Vec::new(),
                    records: Vec::new(),
                },
            ))
            .unwrap(),
        )
        .unwrap();
        assert!(matches!(
            super::read_program_status(&mut session).unwrap(),
            ProgramStatusRead::Reply(_, _)
        ));

        // Stop on that lease still succeeds.
        peer.write_all(
            &management::encode_server_message(&ManagementServerMessage::Stopped(tombstone))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            stop_managed_sessions(std::slice::from_mut(&mut session), Duration::from_secs(1))
                .unwrap(),
            ["terminal-1"]
        );

        // An unsolicited byte before EOF only delays the end.
        let (mut session, mut peer, _) =
            tombstoned_session(&root, 2, TerminationReason::NaturalExit);
        peer.write_all(&[0x42]).unwrap();
        drop(peer);
        wait_until("the terminal never ended", Duration::from_secs(1), || {
            super::session_finished(&mut session).unwrap().is_some()
        });
        assert!(session.is_finished());
    }

    // A debug Orbit takes about 100 s per turn of a flood, so this measures the
    // packaged Orbit at ORBIT_BIN, as the eon package's check does.
    #[test]
    #[ignore = "measures a release Orbit at ORBIT_BIN"]
    fn stop_waits_only_orbit_answer_time_for_an_in_flight_reply_under_pty_load() {
        let root = TempDir::new();
        // The flood starts once the lease is held.
        let mut session = leased_orbit(
            &root,
            "printf '\\033]7501;state=working:id=load\\007'\n\
             while [ ! -e flood ]; do sleep 0.01; done\n\
             exec yes",
        );
        fs::write(root.join("flood"), "").unwrap();
        thread::sleep(Duration::from_millis(100));
        let mut delays = Vec::new();
        for _ in 0..100 {
            assert!(super::send_program_status(&mut session, Instant::now()).unwrap());
            let started = Instant::now();
            while !super::drain_request(&mut session).unwrap() {
                assert!(started.elapsed() < Duration::from_secs(5), "no reply");
            }
            delays.push(started.elapsed());
            thread::sleep(Duration::from_millis(10));
        }
        delays.sort();
        let (median, p99, max) = (delays[50], delays[98], delays[99]);
        // Straight to stderr, which the test harness does not capture, so the
        // package check's log keeps the distribution.
        writeln!(
            std::io::stderr(),
            "Stop's wait for an in-flight reply under PTY load: median {median:?}, p99 {p99:?}, max {max:?}"
        )
        .unwrap();
        // Orbit targets an answer within 250 ms, and the 2 s worker-stall
        // bound caps each worker exchange behind it (ORB-C15).
        assert!(median < Duration::from_millis(250), "median {median:?}");
        assert!(max < Duration::from_secs(2), "max {max:?}");
        assert!(super::send_program_status(&mut session, Instant::now()).unwrap());
        assert_eq!(
            stop_managed_sessions(std::slice::from_mut(&mut session), Duration::from_secs(5))
                .unwrap(),
            ["terminal-1"]
        );
    }

    #[test]
    fn terminal_session_inverts_the_terminal_identity() {
        for run_id in ["run", "run.with.dots", ""] {
            let identity = super::terminal_identity("terminal-1", run_id);
            assert_eq!(super::terminal_session(&identity), Some("terminal-1"));
        }
        assert_eq!(super::terminal_session("terminal-1"), None);
        assert_eq!(super::terminal_session(".run"), None);
        assert_eq!(super::terminal_session(""), None);
    }

    #[test]
    fn session_identity_is_positive_canonical_decimal() {
        assert_eq!(session_number("terminal-1"), Some(1));
        assert_eq!(session_number("terminal-256"), Some(256));
        // The retired directory pickers' identities are no longer terminals.
        for retired in ["directory-picker", "directory-picker-1"] {
            assert!(
                managed_session_number(retired).is_err(),
                "accepted {retired}"
            );
        }
        for invalid in [
            "terminal-0",
            "terminal-01",
            "terminal-",
            "session-a",
            "Session-1",
            "pane-1",
            "terminal-184467440737095516160",
        ] {
            assert_eq!(session_number(invalid), None, "accepted {invalid}");
        }
    }

    #[test]
    fn management_response_obeys_one_deadline_across_partial_reads() {
        let (mut reader, mut writer) = UnixStream::pair().unwrap();
        let response = management::encode_server_message(&ManagementServerMessage::Busy).unwrap();
        let sender = thread::spawn(move || {
            for byte in response {
                if writer.write_all(&[byte]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(60));
            }
        });
        let started = Instant::now();
        let result = read_management_response(
            &mut reader,
            started + Duration::from_millis(80),
            "terminal management response",
        );
        let elapsed = started.elapsed();
        drop(reader);
        sender.join().unwrap();

        assert!(result.is_err(), "received {result:?}");
        assert!(elapsed >= Duration::from_millis(40));
        assert!(elapsed < Duration::from_secs(5));
    }

    pub(crate) fn command_environment<'a>(
        command: &'a Command,
        name: &str,
    ) -> Option<Option<&'a OsStr>> {
        command
            .get_envs()
            .find(|(variable, _)| *variable == name)
            .map(|(_, value)| value)
    }

    #[test]
    fn orbit_uses_configured_argv_only_for_default_sessions() {
        let root = TempDir::new();
        let mut inputs = crate::fixtures::inputs();
        inputs.orbit = "/managed/orbit".into();
        inputs.venus = "/managed/venus".into();
        inputs.managed.shell_bin = Some("/managed/bin".into());
        inputs.defaults.ansi_palette = "101010,101010,101010,101010,101010,101010,101010,101010,101010,101010,101010,101010,101010,101010,101010,101010";
        inputs.defaults.terminal_default_colors = [[1, 0x23, 0x45], [0x67, 0x89, 0xab]];
        let config = root.as_path();
        let alias = root.join("alias");
        std::os::unix::fs::symlink(root.as_path(), &alias).unwrap();
        let dotted = root.join("..");
        let socket = Path::new("/runtime/orbit.sock");
        fs::write(
            root.join("config.toml"),
            "[shell]\ncommand = [\"eon-bash\", \"--norc\"]\n",
        )
        .unwrap();

        let default = orbit_command(
            &inputs,
            config,
            socket,
            "terminal-1",
            "run-1",
            "g1-00000000000000000000000000000001",
            alias.as_path(),
            &[],
            true,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            default.get_args().map(OsString::from).collect::<Vec<_>>(),
            [
                "serve",
                "/runtime/orbit.sock",
                "--management-v11",
                "terminal-1",
                "run-1",
                "g1-00000000000000000000000000000001",
                "--ansi-palette-v1",
                inputs.defaults.ansi_palette,
                "--default-colors-v1",
                "012345,6789ab",
                "--",
                "eon-bash",
                "--norc",
            ]
            .map(OsString::from)
        );
        assert_eq!(
            command_environment(&default, "EON_CONFIG_HOME"),
            Some(Some(config.as_os_str()))
        );
        assert_eq!(
            command_environment(&default, "EON_TERMINAL"),
            Some(Some(OsStr::new("terminal-1.run-1")))
        );
        assert_eq!(command_environment(&default, "XDG_CONFIG_HOME"), None);
        assert_eq!(command_environment(&default, "EON_TAB"), Some(None));
        // Fails when the default shell loses the marker that keeps the supervisor's
        // already-logged unknown-key warning out of its scrollback.
        assert_eq!(
            command_environment(&default, "EON_CONFIG_WARNED"),
            Some(Some(OsStr::new("1")))
        );
        // Fails when a default shell that is not Eon's launcher is marked: it would
        // pass the marker on and silence later launches inside that terminal.
        for shell in ["zsh", "/usr/bin/bash"] {
            fs::write(
                root.join("config.toml"),
                format!("[shell]\ncommand = [\"{shell}\"]\n"),
            )
            .unwrap();
            let other = orbit_command(
                &inputs,
                config,
                socket,
                "terminal-3",
                "run-3",
                "component-3",
                root.as_path(),
                &[],
                true,
                None,
                None,
            )
            .unwrap();
            assert_eq!(
                command_environment(&other, "EON_CONFIG_WARNED"),
                Some(None),
                "{shell}"
            );
        }
        assert_eq!(default.get_current_dir(), Some(alias.as_path()));
        assert_eq!(
            command_environment(&default, "PWD"),
            Some(Some(alias.as_os_str()))
        );
        assert_eq!(
            std::env::split_paths(
                default
                    .get_envs()
                    .find(|(name, _)| *name == "PATH")
                    .unwrap()
                    .1
                    .unwrap(),
            )
            .next(),
            Some(PathBuf::from("/managed/bin"))
        );

        let explicit = orbit_command(
            &inputs,
            config,
            socket,
            "terminal-2",
            "run-2",
            "component-2",
            dotted.as_path(),
            &["codex".into(), "--model".into(), "test".into()],
            true,
            Some("t3"),
            None,
        )
        .unwrap();
        assert_eq!(command_environment(&explicit, "PWD"), Some(None));
        assert_eq!(
            command_environment(&explicit, "EON_TAB"),
            Some(Some(OsStr::new("t3")))
        );
        // Fails when an explicit command, whose configuration the supervisor did not
        // read, is marked and so drops the warning.
        assert_eq!(
            command_environment(&explicit, "EON_CONFIG_WARNED"),
            Some(None)
        );
        assert_eq!(
            explicit.get_args().map(OsString::from).collect::<Vec<_>>(),
            [
                "serve",
                "/runtime/orbit.sock",
                "--management-v11",
                "terminal-2",
                "run-2",
                "component-2",
                "--ansi-palette-v1",
                inputs.defaults.ansi_palette,
                "--default-colors-v1",
                "012345,6789ab",
                "--resume-stops",
                "--",
                "codex",
                "--model",
                "test",
            ]
            .map(OsString::from)
        );
        // Fails when a default shell or an explicit command, such as an agent pane,
        // inherits the session of the agent whose shell started Eon (eon-geigu).
        for command in [&default, &explicit] {
            for name in ["CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_MESSAGING_TOKEN"] {
                assert_eq!(command_environment(command, name), Some(None), "{name}");
            }
            assert_eq!(command_environment(command, "CLAUDE_CONFIG_DIR"), None);
        }
    }

    #[test]
    fn terminal_launch_without_pwd() {
        use crate::supervisor::launch_directory;
        if std::env::var_os("EON_TERM_PWD_CHILD").is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "sessions::tests::terminal_launch_without_pwd"])
                .env_remove("PWD")
                .env("EON_TERM_PWD_CHILD", "1")
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            return;
        }
        assert!(std::env::var_os("PWD").is_none());
        let inputs = crate::fixtures::inputs();
        let command = super::orbit_command(
            &inputs,
            Path::new("/config"),
            Path::new("/runtime/orbit.sock"),
            "terminal-1",
            "run-1",
            "g1-00000000000000000000000000000001",
            Path::new("/alias/leaf"),
            &[],
            false,
            None,
            None,
        )
        .unwrap();
        assert_eq!(command_environment(&command, "PWD"), None);
        let physical = std::env::current_dir().unwrap();
        assert!(launch_directory(super::LaunchMode::Terminal, &None).unwrap() == physical);
    }

    #[test]
    fn a_signalled_program_maps_to_128_plus_signal() {
        let root = TempDir::new();
        let go = root.join("go");
        let mut session = leased_orbit(
            &root,
            &format!(
                "while [ ! -e '{}' ]; do sleep 0.02; done; kill -TERM $$",
                go.display()
            ),
        );
        let orbit = orbit_pid(&session).cast_unsigned();
        fs::write(&go, "").unwrap();
        wait_until("Orbit did not exit", Duration::from_secs(5), || {
            crate::platform::process(orbit)
                .unwrap()
                .is_some_and(|process| process.ended)
        });
        assert_eq!(
            super::session_finished(&mut session),
            Ok(Some(128 + libc::SIGTERM))
        );
    }

    #[test]
    fn failed_ancillary_cleanup_preserves_tombstone_and_real_status() {
        let root = TempDir::new();
        let go = root.join("go");
        let mut session = leased_orbit(
            &root,
            &format!(
                "while [ ! -e '{}' ]; do sleep 0.02; done; kill -TERM $$",
                go.display()
            ),
        );
        let orbit = orbit_pid(&session).cast_unsigned();
        fs::write(&go, "").unwrap();
        wait_until("Orbit did not exit", Duration::from_secs(5), || {
            crate::platform::process(orbit)
                .unwrap()
                .is_some_and(|process| process.ended)
        });

        let quick_marker = crate::pair::marker(&session.endpoint);
        fs::create_dir(&quick_marker).unwrap();
        assert!(super::session_finished(&mut session).is_err());
        assert!(
            session.record.exists(),
            "failed ancillary cleanup erased the tombstone record"
        );
        assert!(!session.is_finished());

        fs::remove_dir(&quick_marker).unwrap();
        assert_eq!(
            super::session_finished(&mut session),
            Ok(Some(128 + libc::SIGTERM))
        );
        assert_eq!(
            session.end(),
            Some(super::SessionEnd::Managed(
                TerminationReason::NaturalExit,
                ProcessOutcome::Signal(libc::SIGTERM)
            ))
        );
    }

    fn serve_hosts(hosts: &[LiveHost], ctrl: UnixStream, leased: &AtomicUsize) {
        use rustix::event::{PollFd, PollFlags};
        use {ManagementClientMessage as Req, ManagementServerMessage as Rep};
        let send = |stream: &mut UnixStream, message| {
            stream.write_all(&management::encode_server_message(&message).unwrap())
        };
        let mut fds = vec![PollFd::new(&ctrl, PollFlags::IN)];
        for host in hosts {
            fds.push(PollFd::new(&host.listener, PollFlags::IN));
        }
        let mut held = Vec::new();
        loop {
            match rustix::event::poll(&mut fds, None) {
                Err(rustix::io::Errno::INTR) => continue,
                Ok(_) if !fds[0].revents().is_empty() => break,
                res => res.unwrap(),
            };
            for (fd, host) in fds[1..].iter().zip(hosts) {
                if fd.revents().contains(PollFlags::IN)
                    && let Ok((mut stream, _)) = host.listener.accept()
                {
                    leased.fetch_add(1, Relaxed);
                    stream.set_nonblocking(false).unwrap();
                    assert!(matches!(read_request(&mut stream), Req::Acquire { .. }));
                    send(&mut stream, Rep::Lease(host.identity.clone())).unwrap();
                    held.push(stream);
                }
            }
        }
    }

    #[test]
    fn recovery_refuses_more_than_256_live_runs_before_leasing() {
        use crate::workspace::{Session, WorkspaceSet, tests::catalog};
        use eon_workspace_protocol::v53::{MAX_SESSIONS, Response, encode_response};

        // 257 listeners plus 256 leased socket pairs need ~770 FDs; macOS defaults to 256.
        let mut limit = getrlimit(Resource::Nofile);
        let target = limit.maximum.map_or(1024, |hard| hard.min(1024));
        if limit.current.is_some_and(|soft| soft < target) {
            limit.current = Some(target);
            setrlimit(Resource::Nofile, limit).unwrap();
        }
        let root = TempDir::private();
        let pid = std::process::id();
        let mut hosts = Vec::with_capacity(MAX_SESSIONS + 1);
        for number in 1..=(MAX_SESSIONS + 1) {
            // Drop presentation listener immediately so only management FDs stay open.
            let (_, host) = bind_live_run(&root, number, &format!("run-{number}"), pid);
            host.listener.set_nonblocking(true).unwrap();
            hosts.push(host);
        }
        let leased = AtomicUsize::new(0);
        let run = || {
            let mode = super::LaunchMode::Workspace;
            let deadline = Instant::now() + SESSION_CLEANUP_TIMEOUT;
            let candidates = super::startup_candidates(&root, mode, TEST_GENERATION, deadline)?;
            let live = super::acquire_runs(candidates, None, deadline)?;
            super::settle_recovered_sessions(&root, live, deadline, true)
        };
        thread::scope(|scope| {
            let (ctrl, peer) = UnixStream::pair().unwrap();
            scope.spawn(|| serve_hosts(&hosts, peer, &leased));
            let err = run().err().expect("257 live runs must refuse recovery");
            assert!(err.contains("limit is 256"), "{err}");
            assert_eq!(leased.load(Relaxed), 0, "refusal must not lease");

            let pending = &hosts[1];
            super::mark_pending_pair(&pending.endpoint).unwrap();
            let err = run()
                .err()
                .expect("pending Files also occupies a live slot");
            assert!(err.contains("limit is 256"), "{err}");
            assert_eq!(leased.load(Relaxed), 0);
            assert!(pending.record.exists());

            // One fixture is absent from discovery; the remaining full set is admissible.
            fs::remove_file(&hosts[MAX_SESSIONS].record).unwrap();
            let (sessions, recovered_pair) = run().unwrap();
            assert!(!recovered_pair, "verified pending Files must survive");
            assert_eq!(sessions.len(), MAX_SESSIONS, "wrong recovered count");
            assert!(
                sessions
                    .iter()
                    .any(|item| item.identity.run_id == pending.identity.run_id)
            );
            assert!(pending.record.exists());

            let dir = root.to_path_buf();
            let mut panes = Vec::with_capacity(sessions.len());
            for item in &sessions {
                let (id, endpoint) = (item.id.clone(), item.endpoint.clone());
                panes.push((item.number, Session { id, endpoint }));
            }
            let ws =
                WorkspaceSet::with_recovered_sessions(dir.clone(), dir, None, panes, catalog());
            let mut snap = ws.unwrap().snapshot();
            snap.generation = TEST_GENERATION.into();
            snap.created_build = TEST_GENERATION.into();
            snap.active_build = TEST_GENERATION.into();
            encode_response(&Response::Snapshot(snap)).expect("recovered snapshot must encode");
            drop(ctrl);
        });
    }
}
