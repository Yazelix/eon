//! A/B subprocess exercise of the private EONU adoption route.

use super::*;
use crate::generation::generation_directory;
use crate::launch_environment::WAYLAND_SOCKET;
use crate::{
    attention::Attention,
    control::{connect_control, send_stop_on, socket_identity},
    scrollback::Snapshots,
    session_registry::Registry,
    sessions::{self, FailedStarts},
    supervisor::{
        PresentationProcess, launch_current, lock_supervisor_lifecycle, prepare_runtime,
        temporary_directory,
    },
    workspace::{IdAllocator, Session, WorkspaceSet},
};
use eon_workspace_protocol::update::{self as eonu, Inspect, Inspected, Preflighted};
use std::{
    env,
    ffi::OsStr,
    io::Read,
    os::unix::{ffi::OsStringExt, fs::OpenOptionsExt, fs::PermissionsExt},
    path::PathBuf,
    process::{Child, Stdio},
    sync::Arc,
};

const LIFE: &str = "g1-00000000000000000000000000000001";
const ENTRY: &str = "supervisor::update::handoff::tests::update_process";
const GATE: &str = "EON_TEST_HANDOFF";
const LAYOUT: &str = "EON_TEST_HANDOFF_LAYOUT";
const START: Duration = Duration::from_secs(30);
const SENTINEL: &str = "EON_TEST_FRESH_SENTINEL";

fn bin(root: &Path, name: &str) -> PathBuf {
    root.join("store").join(name).join("bin")
}

fn facts(wrapper: &Path) -> Result<LaunchFacts, String> {
    let bytes = fs::read(wrapper.with_extension("facts")).map_err(|error| error.to_string())?;
    LaunchFacts::decode(&bytes, wrapper, &wrapper.with_file_name(".eon-wrapped"))
}

fn inputs(root: &Path, name: &str) -> Inputs {
    let mut inputs = crate::fixtures::inputs();
    inputs.assembly = if name == "a" { b"image A" } else { b"image B" };
    inputs.orbit = env::var_os("ORBIT_BIN")
        .map(PathBuf::from)
        .unwrap_or_default();
    inputs.managed.shell_bin = Some(bin(root, name));
    inputs.update_store = root.join("store");
    inputs.target_launch_facts = facts;
    inputs
}

fn wrapper(root: &Path, name: &str, image: &Path) {
    let bin = bin(root, name);
    fs::create_dir_all(&bin).unwrap();
    let wrapper = bin.join("eon");
    let locator = bin.parent().unwrap().join("share/eon/launch-environment");
    let mut frame = [
        b"EON-LAUNCH-1\0".as_slice(),
        wrapper.as_os_str().as_bytes(),
        b"\0",
        bin.join(".eon-wrapped").as_os_str().as_bytes(),
        b"\0prefix\0TERMINFO_DIRS\0",
        name.as_bytes(),
        b"\0",
    ]
    .concat();
    let old = if name == "a" {
        frame.extend(b"set\0EON_TEST_A_ONLY\0source-only\0");
        "export EON_LAUNCH_SAVED_EON_TEST_A_ONLY=- EON_TEST_A_ONLY=source-only"
    } else {
        ""
    };
    fs::write(wrapper.with_extension("facts"), frame).unwrap();
    let quote = |path: &Path| format!("'{}'", path.to_str().unwrap().replace('\'', "'\"'\"'"));
    let script = format!(
        r#"#!/bin/sh
export EON_TEST_HANDOFF={name}
export EON_LAUNCH_FACTS={locator}
export EON_LAUNCH_SAVED_TERMINFO_DIRS="+$TERMINFO_DIRS"
export TERMINFO_DIRS="{name}:$TERMINFO_DIRS"
{old}
case "$1" in
--update-resume)
  export EON_TEST_HANDOFF_LIFETIME="$2" EON_TEST_HANDOFF_FD="$3"
  ;;
--update-validate-target)
  export EON_TEST_PREFLIGHT_LIFETIME="$2"
  exec 3>&1
  exec 1>&2
  ;;
--check-descriptors)
  export EON_TEST_HANDOFF=check
  ;;
--check-fresh-descriptors)
  export EON_TEST_HANDOFF=fresh-check
  ;;
esac
exec {image} --exact {ENTRY} --nocapture
"#,
        locator = quote(&locator),
        image = quote(image),
    );
    sessions::tests::script(&wrapper, &script);
    fs::set_permissions(wrapper, fs::Permissions::from_mode(0o555)).unwrap();
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + START;
    while !ready() {
        assert!(Instant::now() < deadline, "{what} did not complete");
        thread::sleep(Duration::from_millis(10));
    }
}

fn inherited_sentinel(root: &Path) -> Option<bool> {
    let number = env::var(SENTINEL).ok()?.parse().unwrap();
    let expected = object(&fstat(File::open(root.join("sentinel")).unwrap()).unwrap());
    Some(
        platform::inspect_inherited(number, |fd| Ok(object(&fstat(fd)?) == expected))
            .unwrap_or(false),
    )
}

#[test]
fn update_process() {
    let Ok(mode) = env::var(GATE) else { return };
    let root = PathBuf::from(env::var_os("EON_TEST_HANDOFF_ROOT").unwrap());
    if mode == "fresh-check" {
        use rustix::fs::{FileType, fstat};
        // The control socket moves to fd 3 so libtest output stays off it.
        let input = fstat(io::stdin()).unwrap();
        let output = platform::inspect_inherited(3, |fd| Ok(fstat(fd)?)).unwrap();
        let error = fstat(io::stderr()).unwrap();
        assert_eq!(FileType::from_raw_mode(input.st_mode), FileType::Socket);
        assert_eq!(object(&input), object(&output));
        assert_eq!(FileType::from_raw_mode(error.st_mode), FileType::Fifo);
        assert!(env::var_os("EON_NEW_WINDOW_ENV_5741594c414e445f534f434b4554").is_none());
        let proof = if let Ok(number) = env::var(WAYLAND_SOCKET) {
            let sent = number.parse().ok().is_some_and(|number| {
                platform::inspect_inherited(number, |fd| {
                    rustix::io::write(fd, b"venus").map_err(Into::into)
                })
                .is_ok_and(|written| written == b"venus".len())
            });
            if sent { "display" } else { "invalid-display" }
        } else if inherited_sentinel(&root) == Some(true) {
            "leaked"
        } else {
            "isolated"
        };
        fs::write(root.join("fresh-child"), proof).unwrap();
        return;
    }
    if mode == "check" {
        for line in fs::read_to_string(root.join("descriptor-objects"))
            .unwrap()
            .lines()
        {
            let parts: Vec<u64> = line
                .split_whitespace()
                .map(|word| word.parse().unwrap())
                .collect();
            let &[fd, dev, ino] = parts.as_slice() else {
                unreachable!()
            };
            let escaped = platform::inspect_inherited(fd as i32, |borrowed| {
                let observed = object(&fstat(borrowed)?);
                Ok(observed.device == dev && observed.inode == ino)
            })
            .unwrap_or(false);
            assert!(!escaped, "retained descriptor {fd} escaped to a new child");
        }
        return;
    }
    let mut inputs = inputs(&root, &mode);
    let wrapper = bin(&root, &mode).join("eon");
    inputs.launch = crate::LaunchInputs::capture(
        &facts(&wrapper).unwrap(),
        vec![wrapper.into_os_string()],
        env::vars_os(),
    );
    assert!(inputs.launch.is_ok(), "{:?}", inputs.launch);
    if let Some(lifetime) = env::var_os("EON_TEST_PREFLIGHT_LIFETIME") {
        let mut out = OpenOptions::new().write(true).open("/dev/fd/3").unwrap();
        preflight::reply_for_test(&inputs, &lifetime, &mut out);
        return;
    }
    if mode == "a" {
        if update::fault("fresh-launch-fd") || update::fault("fresh-launch-display") {
            fresh_source(&root, inputs);
        } else {
            source(&root, &inputs);
        }
    } else {
        replacement(&root, &inputs);
    }
}

fn fresh_source(root: &Path, mut inputs: Inputs) {
    if update::fault("fresh-launch-fd") {
        assert_eq!(inherited_sentinel(root), Some(true));
    } else {
        let launch = inputs.launch.as_ref().unwrap();
        assert!(
            launch
                .command(launch.facts())
                .get_envs()
                .all(|(key, _)| key != WAYLAND_SOCKET)
        );
    }
    let runtime = generation_directory(root, LIFE);
    prepare_runtime(&runtime).unwrap();
    crate::generation::record_launcher(&inputs, &runtime).unwrap();
    inputs.venus = root.join("venus");
    let result = launch_current(
        &inputs,
        LaunchMode::Workspace,
        &[
            "/bin/sh".into(),
            "-c".into(),
            r#"printf '%s\n' "${WAYLAND_SOCKET-unset}" > "$EON_TEST_HANDOFF_ROOT/orbit-display"; while IFS= read -r answer; do printf '%s\n' "$answer" > "$EON_TEST_HANDOFF_ROOT/orbit-input"; done"#.into(),
        ],
        false,
        false,
        "eon",
        &LaunchOptions {
            directory: Some(root.into()),
            no_anima: true,
            ..LaunchOptions::default()
        },
    );
    assert_eq!(result, Ok(0));
}

fn replacement(root: &Path, inputs: &Inputs) {
    assert_eq!(env::var("TERMINFO_DIRS").unwrap(), "b:base");
    assert_eq!(env::var_os("EON_TEST_A_ONLY"), None);
    let parent = env::var(LAYOUT).ok();
    let base = base_runtime_directory("eon");
    let (namespace, runtime) = fixture_lifetime(&base, parent.as_deref());
    assert_eq!(
        env::var_os(WINDOW_RUNTIME),
        parent.map(|_| namespace.into_os_string())
    );
    let exe = env::current_exe().unwrap();
    assert!(!fs::symlink_metadata(&exe).unwrap().file_type().is_symlink());
    // Darwin can report another name for a hard-linked executable leaf.
    assert_eq!(
        fs::canonicalize(exe.parent().unwrap())
            .unwrap()
            .join(exe.file_name().unwrap()),
        bin(root, "b").join(".eon-wrapped")
    );
    let lifetime = env::var_os("EON_TEST_HANDOFF_LIFETIME").unwrap();
    let fd = env::var_os("EON_TEST_HANDOFF_FD").unwrap();
    let number = fd.to_str().unwrap().parse().unwrap();
    let bytes = read_file(number, &runtime).unwrap();
    let envelope = Envelope::read(&bytes, number).unwrap();
    let mut descriptors = vec![
        envelope.lifecycle,
        envelope.namespace,
        envelope.control.fd,
        envelope.update.fd,
        envelope.reply,
    ];
    if let Some(venus) = envelope.venus {
        descriptors.extend([venus.control, venus.stderr]);
    }
    descriptors.extend(envelope.leases.iter().map(|lease| lease.fd));
    descriptors.push(Descriptor {
        number,
        object: platform::inspect_inherited(number, |fd| Ok(object(&fstat(fd)?))).unwrap(),
    });
    let mut actual = platform::inherited_numbers().unwrap();
    actual.sort_unstable();
    let mut expected = descriptors.iter().map(|fd| fd.number).collect::<Vec<_>>();
    expected.sort_unstable();
    assert_eq!(
        actual, expected,
        "the replacement inherited exactly the carry set above stdio"
    );
    write_descriptor_table(root, &descriptors).unwrap();
    fs::write(root.join("entered-b"), std::process::id().to_string()).unwrap();
    if root.join("pause").exists() {
        until("resume release", || root.join("release").exists());
    }
    if update::fault("malformed-import")
        || update::fault("corrupt-checkpoint")
        || update::fault("venus-identity")
        || update::fault("reply-sent")
    {
        let mut reader = Reader {
            bytes: &bytes,
            numbers: HashSet::new(),
        };
        reader.bytes(18).unwrap();
        reader.frame(HEADER_BYTES + Kind::Carry.bound()).unwrap();
        let reply_progress = bytes.len() - reader.bytes.len() - 1;
        reader
            .frame(HEADER_BYTES + Kind::TargetCheck.bound())
            .unwrap();
        let checkpoint_start = bytes.len() - reader.bytes.len() - envelope.check.checkpoint.len();
        let position = if update::fault("malformed-import") {
            0
        } else if update::fault("corrupt-checkpoint") {
            assert_eq!(&bytes[checkpoint_start..checkpoint_start + 4], b"EONR");
            checkpoint_start
        } else if update::fault("reply-sent") {
            reply_progress
        } else {
            bytes.len() - reader.bytes.len() + 132 + 1 + 4
        };
        platform::inspect_inherited(number, |fd| {
            rustix::io::pwrite(fd, &[bytes[position] ^ 1][..], position as u64)?;
            Ok(())
        })
        .unwrap();
    }
    let result = resume_update(inputs, &[lifetime, fd]).map_err(|error| error.message);
    if let Err(error) = &result {
        eprintln!("fixture B resume failed: {error}");
    }
    fs::write(root.join("result"), format!("{result:?}")).unwrap();
}

fn source(root: &Path, inputs: &Inputs) {
    platform::isolate_fresh_descriptors().unwrap();
    assert_eq!(env::var("TERMINFO_DIRS").unwrap(), "a:base");
    assert_eq!(env::var("EON_TEST_A_ONLY").unwrap(), "source-only");
    let base = base_runtime_directory("eon");
    let (window, runtime) = fixture_lifetime(&base, env::var(LAYOUT).ok().as_deref());
    prepare_runtime(&runtime).unwrap();
    let build = current_generation(inputs).unwrap();
    let namespace = NamespaceLock::acquire(Namespace {
        base: &base,
        root: &window,
    })
    .unwrap();
    let lifecycle = lock_supervisor_lifecycle(&supervisor_lock_path(&window, LIFE)).unwrap();
    let identity = Identity::initial(LIFE, &build, crate::generation::installed_launcher(inputs));
    identity.publish(&runtime).unwrap();
    identity.project_launcher(&runtime).unwrap();
    let log = DiagnosticLog::open(LIFE, "eon");
    let settings = WindowSettings::read(
        root.into(),
        LaunchMode::Workspace,
        inputs,
        &LaunchOptions::default(),
        None,
    )
    .unwrap();
    let rows: Vec<_> = [
        (1, "IFS= read -r answer"),
        (
            2,
            "IFS= read -r answer < \"$EON_TEST_HANDOFF_ROOT/exit-gate\"; exit 7",
        ),
    ]
    .into_iter()
    .map(|(number, action)| {
        let command = format!("echo \"$$\" > \"$EON_TEST_HANDOFF_ROOT/pty-{number}\"; {action}");
        sessions::start_orbit(
            &crate::supervisor::new_run_id(),
            inputs,
            &window,
            &crate::workspace::terminal_endpoint(&runtime, number),
            &format!("terminal-{number}"),
            LIFE,
            root,
            &["/bin/sh".into(), "-c".into(), command.into()],
            true,
            None,
            &log,
            Instant::now() + START,
            &mut FailedStarts::default(),
            &mut sessions::sleep_until,
        )
        .unwrap()
    })
    .collect();
    let registry = Registry::new().unwrap();
    let registry_worker = crate::session_registry::Worker::start(registry.clone()).unwrap();
    let registration = registry.create(Some("handoff")).unwrap();
    let workspaces = WorkspaceSet::registered_recovered(
        Some(registry),
        Some(registration),
        IdAllocator::new(runtime.clone(), 0).unwrap(),
        root.into(),
        Some(root.into()),
        rows.iter()
            .map(|row| {
                (
                    row.number,
                    Session {
                        id: row.id.clone(),
                        endpoint: row.endpoint.clone(),
                    },
                )
            })
            .collect(),
        settings.popup_catalog(inputs),
    )
    .unwrap();
    let mut state = crate::supervisor::tests::admission_state(root, Some(workspaces), rows);
    state.registry_worker = Some(registry_worker);
    state.log = Arc::clone(&log);
    state.component_generation = LIFE.into();
    state.created_build = build.clone();
    state.active_build = build;
    state.scrollback = Snapshots::new(&runtime);
    state.running = Some(
        crate::running::Running::start(base.clone(), &runtime, LIFE, Arc::clone(&log)).unwrap(),
    );
    if update::fault("held-zoxide")
        || update::fault("hung-zoxide")
        || update::fault("unkillable-zoxide")
    {
        crate::supervisor::record_visit(
            inputs,
            root,
            &log,
            root.as_os_str().as_bytes(),
            &mut state.visits,
        );
    }
    let quota_widget = if update::fault("held-codex") {
        Some("codex_quota_5h")
    } else if update::fault("held-agy-usage") {
        Some("google_quota:Gemini Models:5h")
    } else {
        None
    };
    if let Some(widget) = quota_widget {
        state.quotas = Some(crate::quota::Quotas::start(
            &bin(root, "a").join("codexbar"),
            &[widget.to_owned()],
        ));
    }
    if root.join("venus").exists() {
        state.venus = Some(
            PresentationProcess::start(
                Command::new(root.join("venus")),
                false,
                None,
                START,
                &mut state.sessions,
                &log,
            )
            .unwrap(),
        );
        until("settled Venus naming", || {
            state.name_presentation(false, None);
            state
                .sessions
                .iter()
                .all(|row| row.checkpoint_extra().is_ok())
        });
    }
    // Keep the checkpoint's required attention state, with its first poll
    // after the fixture unless a test holds a lease's status request.
    let mut attention = Attention::new(false);
    if !update::fault("held-status") {
        attention.defer_poll_until(Instant::now() + START * 4);
    }
    state.attention = Some(attention);
    let control = ControlListener::bind(&runtime.join("eon.sock")).unwrap();
    state.start_pump = control.start_pump(Arc::clone(&log));
    if env::var_os("EON_TEST_HANDOFF_CHECKPOINT").is_some() {
        let header = crate::checkpoint::Header {
            namespace: root.to_str().unwrap().into(),
            generation: LIFE.into(),
            created_build: state.created_build.clone(),
            active_build: state.active_build.clone(),
        };
        let mut old = crate::checkpoint::Checkpoint {
            header: header.clone(),
            core: state
                .workspaces
                .as_ref()
                .unwrap()
                .recovery_core(7, &|id| {
                    crate::supervisor::durability::live_run(&state.sessions, id)
                })
                .unwrap(),
            sections: vec![],
        };
        // Reserve one unused terminal number as a vanished popup can.
        old.core.terminal_id_high_water += 1;
        state
            .workspaces
            .as_mut()
            .unwrap()
            .advance_recovered_allocator(old.core.terminal_id_high_water)
            .unwrap();
        crate::private_file::publish(&runtime.join("recovery.checkpoint"), &old.encode().unwrap())
            .unwrap();
        state.start_pump.open_checkpoint(header, Some(old)).unwrap();
    }

    let listener = UpdateListener::bind(&runtime, &log).unwrap();
    drop(namespace);
    let cleanup = GenerationCleanup::new(&runtime, &log);
    let foreign = update::fault("foreign-fd").then(|| {
        let file = File::create(root.join("foreign")).unwrap();
        rustix::io::fcntl_setfd(&file, rustix::io::FdFlags::empty()).unwrap();
        file
    });
    let result = service(
        inputs,
        root,
        &lifecycle,
        &base,
        &cleanup,
        &runtime,
        LIFE,
        LaunchMode::Workspace,
        &log,
        state,
        control,
        Some(listener),
        None,
        None,
    );
    if let Some(file) = foreign {
        assert_eq!(
            rustix::io::fcntl_getfd(file).unwrap(),
            rustix::io::FdFlags::empty()
        );
        fs::write(root.join("foreign-intact"), b"").unwrap();
    }
    fs::write(root.join("result"), format!("{result:?}")).unwrap();
}

fn write_descriptor_table(root: &Path, descriptors: &[Descriptor]) -> io::Result<()> {
    let table: String = descriptors
        .iter()
        .map(|fd| format!("{} {} {}\n", fd.number, fd.object.device, fd.object.inode))
        .collect();
    fs::write(root.join("descriptor-objects"), table)
}

pub(super) fn verify_rollback_inheritance(root: &Path, fds: &[BorrowedFd<'_>]) -> io::Result<()> {
    let descriptors = fds
        .iter()
        .map(|fd| {
            Ok(Descriptor {
                number: fd.as_raw_fd(),
                object: object(&fstat(fd)?),
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    write_descriptor_table(root, &descriptors)?;
    verify_descriptors_in_child(root, "a")?;
    fs::write(root.join("verified-rollback-child"), b"ok")
}

pub(super) fn verify_child_inheritance(
    root: &Path,
    venus: Option<&InheritedPresentation>,
) -> io::Result<()> {
    if env::var_os(GATE).as_deref() != Some(OsStr::new("b")) {
        return Ok(());
    }
    verify_descriptors_in_child(root, "b")?;
    if let Some(venus) = venus {
        (&venus.control).write_all(b"present\n")?;
    }
    fs::write(root.join("verified-child"), b"ok")
}

fn verify_descriptors_in_child(root: &Path, image: &str) -> io::Result<()> {
    let status = Command::new(bin(root, image).join("eon"))
        .arg("--check-descriptors")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(invalid("a retained descriptor leaked to a new child"));
    }
    Ok(())
}

struct Fixture {
    root: PathBuf,
    base: PathBuf,
    window: PathBuf,
    runtime: PathBuf,
    child: Child,
    sentinel: Option<File>,
}

fn fixture_lifetime(root: &Path, parent: Option<&str>) -> (PathBuf, PathBuf) {
    let window = parent.map_or_else(|| root.to_owned(), |_| root.join("w/abcdef01"));
    let runtime = window.join(parent.unwrap_or("generations")).join(LIFE);
    (window, runtime)
}

impl Fixture {
    fn start(fault: Option<&str>, pause: bool, attached: bool) -> Self {
        Self::start_with_display(fault, pause, attached, None, None, false)
    }

    fn start_persistent(fault: Option<&str>) -> Self {
        Self::start_with_display(fault, false, false, None, None, true)
    }

    fn start_with_display(
        fault: Option<&str>,
        pause: bool,
        attached: bool,
        display: Option<OwnedFd>,
        parent: Option<&str>,
        checkpoint: bool,
    ) -> Self {
        let temporary = temporary_directory();
        let suffix = temporary
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .strip_prefix("eon-test-")
            .unwrap();
        let (pid, index) = suffix.split_once('-').unwrap();
        let pid: u32 = pid.parse().unwrap();
        let index: u32 = index.parse().unwrap();
        let short = temporary.with_file_name(format!("u{pid:x}.{index:x}"));
        fs::rename(temporary, &short).unwrap();
        let root = fs::canonicalize(&short).unwrap();
        let base = if parent.is_some() {
            short
        } else {
            root.clone()
        };
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let (window, runtime) = fixture_lifetime(&base, parent);
        assert!(platform::socket_path_fits(
            &runtime.join("terminal-2.sock.management")
        ));
        let original = env::current_exe().unwrap();
        assert!(fs::symlink_metadata(&original).unwrap().is_file());
        let image = bin(&root, "b").join(".eon-wrapped");
        fs::create_dir_all(image.parent().unwrap()).unwrap();
        // Reuse the running image when the fixture is on the same filesystem.
        match fs::hard_link(&original, &image) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
                fs::copy(&original, &image).unwrap();
            }
            Err(error) => panic!("linking target test image {}: {error}", image.display()),
        }
        wrapper(&root, "a", &original);
        wrapper(&root, "b", &image);
        crate::fixtures::make_fifo(&root.join("exit-gate"));
        fs::write(
            root.join("config.toml"),
            "[bar]\nwidgets = []\n[shell]\ncommand = [\"/bin/sh\"]\n",
        )
        .unwrap();
        if pause {
            fs::write(root.join("pause"), b"").unwrap();
        }
        if attached {
            sessions::tests::script(
                &root.join("venus"),
                r#"#!/bin/sh
echo "$$" > "$EON_TEST_HANDOFF_ROOT/venus-pid"
if [ -n "${EON_TEST_FRESH_SENTINEL-}" ] || [ "${EON_UPDATE_TEST_FAULT-}" = fresh-launch-display ]; then
    "$EON_TEST_HANDOFF_ROOT/store/a/bin/eon" --check-fresh-descriptors 3>&1 >/dev/null || exit
fi
case "$EON_VENUS_PRESENTATION_CONTROL:$*" in stdin-ready-focus-v2:*--workspace*) head -c 1 >/dev/null; printf ready-v1;; stdin-ready-focus-v2:*) printf ready-v1;; esac
[ "${EON_UPDATE_TEST_FAULT-}" = fresh-launch-display ] && exit 0
while IFS= read -r line; do
    case "$line" in
        *present) echo "old Venus after exec" >&2;;
    esac
done
"#,
            );
        }
        let output = File::create(root.join("transcript")).unwrap();
        let mut command = Command::new(bin(&root, "a").join("eon"));
        command
            .env("EON_TEST_HANDOFF_ROOT", &root)
            .env("EON_UPDATE_TEST_COMMIT", "1")
            .env("HOME", &root)
            .env("EON_RUNTIME_DIR", &base)
            .env("EON_CONFIG_HOME", &root)
            .env("XDG_STATE_HOME", root.join("state"))
            .env("TERMINFO_DIRS", "base")
            .env_remove("EON_TEST_A_ONLY")
            .env_remove(WINDOW_RUNTIME)
            .env_remove(LAYOUT)
            .env_remove("EON_UPDATE_TEST_FAULT")
            .env_remove(SENTINEL)
            .env_remove(WAYLAND_SOCKET)
            .current_dir(&root)
            .stdin(Stdio::null())
            .stdout(output.try_clone().unwrap())
            .stderr(output);
        if let Some(parent) = parent {
            command.env(WINDOW_RUNTIME, &window).env(LAYOUT, parent);
        }
        if checkpoint {
            command.env("EON_TEST_HANDOFF_CHECKPOINT", "1");
        }
        if let Some(fault) = fault {
            command.env("EON_UPDATE_TEST_FAULT", fault);
            if matches!(fault, "checkpoint-writer-gate" | "checkpoint-rename-gate") {
                command.env("EON_TEST_STOP_WRITER_GATE", root.join("worker.sock"));
            }
            if fault == "checkpoint-unlink-sync" {
                command.env(
                    "EON_TEST_STOP_FAIL_DIR_SYNC",
                    generation_directory(&root, LIFE),
                );
            }
            let helper = match fault {
                "held-zoxide" | "unkillable-zoxide" => Some(("zoxide", "zoxide", "")),
                "hung-zoxide" => Some(("zoxide", "zoxide", "sleep 1\n")),
                "held-codex" => Some(("codex", "codexbar", "")),
                "held-agy-usage" => Some(("agy-usage", "agy", "")),
                _ => None,
            };
            if let Some((phase, executable, delay)) = helper {
                crate::fixtures::make_fifo(&root.join("helper-gate"));
                let helper_bin = bin(&root, "a");
                sessions::tests::script(
                    &helper_bin.join(executable),
                    &format!(
                        r#"#!/bin/sh
root="$EON_TEST_HANDOFF_ROOT"
{delay}echo "{phase}" >> "$root/helper-calls"
echo "$$" > "$root/helper-pid"
IFS= read -r release < "$root/helper-gate"
echo '{{}}'
"#
                    ),
                );
                command.env(
                    "PATH",
                    env::join_paths(
                        std::iter::once(helper_bin).chain(
                            env::var_os("PATH")
                                .as_ref()
                                .into_iter()
                                .flat_map(env::split_paths),
                        ),
                    )
                    .unwrap(),
                );
            }
        }
        let sentinel = (fault == Some("fresh-launch-fd")).then(|| {
            let file = OpenOptions::new()
                .create_new(true)
                .append(true)
                .open(root.join("sentinel"))
                .unwrap();
            let fd = rustix::io::fcntl_dupfd_cloexec(&file, 131).unwrap();
            command.env(SENTINEL, fd.as_raw_fd().to_string());
            platform::inherit_for_child(&mut command, fd);
            file
        });
        if let Some(display) = display {
            command.env(WAYLAND_SOCKET, display.as_raw_fd().to_string());
            platform::inherit_for_child(&mut command, display);
        } else if fault == Some("fresh-launch-display") {
            command.env(WAYLAND_SOCKET, "-1");
        }
        let mut fixture = Self {
            root,
            base,
            window,
            runtime,
            child: command.spawn().unwrap(),
            sentinel,
        };
        until("source window", || {
            fixture.assert_running();
            // The path appears at bind(), before listen(); until then a
            // connect is refused (ECONNREFUSED), so only a connect proves it.
            UnixStream::connect(fixture.path(update::SOCKET)).is_ok()
        });
        fixture
    }

    fn path(&self, name: &str) -> PathBuf {
        self.runtime.join(name)
    }

    fn transcript(&self) -> String {
        fs::read_to_string(self.root.join("transcript")).unwrap_or_default()
    }

    fn helper_pid(&self) -> Option<u32> {
        fs::read_to_string(self.root.join("helper-pid"))
            .ok()
            .filter(|text| text.ends_with('\n'))
            .and_then(|text| text.trim().parse().ok())
    }

    fn zoxide_timed_out(&self) -> bool {
        fs::read_dir(self.root.join("state/eon/logs"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| fs::read_to_string(entry.path()).ok())
            .any(|text| text.contains("Zoxide visit failed: zoxide timed out"))
    }

    fn assert_updated(&self, commit: &[u8]) -> Updated {
        Updated::decode(commit).unwrap_or_else(|_| {
            panic!(
                "{:?}\n{}",
                Refused::decode(commit, eonu::Direction::Reply),
                self.transcript()
            )
        })
    }

    fn refused(&self, commit: &[u8]) -> Refused {
        Refused::decode(commit, eonu::Direction::Reply)
            .unwrap_or_else(|error| panic!("{error}: {}", self.transcript()))
    }

    fn assert_running(&mut self) {
        assert!(
            self.child.try_wait().unwrap().is_none(),
            "{}",
            self.transcript()
        );
    }

    fn fresh_child(&mut self) -> String {
        let mut proof = String::new();
        until("initial presentation descriptor check", || {
            self.assert_running();
            proof = fs::read_to_string(self.root.join("fresh-child")).unwrap_or_default();
            !proof.is_empty()
        });
        proof
    }

    fn request(&self, id: u8) -> Preflight {
        Preflight {
            request: [id; 16],
            lifetime: LIFE.into(),
            expected_active_build: current_generation(&inputs(&self.root, "a")).unwrap(),
            target_wrapper: bin(&self.root, "b").join("eon").into_os_string().into_vec(),
            target_build: current_generation(&inputs(&self.root, "b")).unwrap(),
            caller: None,
        }
    }

    fn send(&self, socket: &str, bytes: &[u8]) -> UnixStream {
        let mut stream = UnixStream::connect(self.path(socket)).unwrap_or_else(|error| {
            panic!("cannot connect to {socket}: {error}\n{}", self.transcript())
        });
        stream.set_read_timeout(Some(START)).unwrap();
        stream.write_all(bytes).unwrap();
        stream
    }

    fn read(&self, mut stream: UnixStream) -> Vec<u8> {
        let mut bytes = Vec::new();
        stream
            .read_to_end(&mut bytes)
            .unwrap_or_else(|error| panic!("{error}: {}", self.transcript()));
        bytes
    }

    fn inspect(&self) -> Inspected {
        let request = Inspect { request: [99; 16] };
        Inspected::decode(&self.read(self.send(update::SOCKET, &request.encode().unwrap())))
            .unwrap()
    }

    fn preflight(&self, request: &Preflight) -> Preflighted {
        let deadline = Instant::now() + START;
        let request = request.encode().unwrap();
        loop {
            let bytes = self.read(self.send(update::SOCKET, &request));
            if let Ok(reply) = Preflighted::decode(&bytes) {
                return reply;
            }
            let refusal = Refused::decode(&bytes, eonu::Direction::Reply).unwrap();
            assert!(
                refusal.code == Code::Unsettled && Instant::now() < deadline,
                "preflight did not settle: {refusal:?}\n{}",
                self.transcript()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn commit(&self, request: &Preflight) -> UnixStream {
        self.send(update::SOCKET, &request.encode_commit().unwrap())
    }

    fn record(&self, terminal: usize) -> PathBuf {
        let endpoint = crate::workspace::terminal_endpoint(&self.runtime, terminal);
        endpoint.with_extension("sock.record")
    }

    fn live_host(&self, terminal: usize) -> LiveIdentity {
        let bytes = fs::read(self.record(terminal)).unwrap();
        let Record::Live(identity) = management::decode_record(&bytes).unwrap() else {
            panic!("terminal {terminal} was not live");
        };
        identity
    }

    fn pty(&self, terminal: usize) -> u32 {
        let path = self.root.join(format!("pty-{terminal}"));
        let mut result = None;
        until("PTY program start", || {
            result = fs::read_to_string(&path)
                .ok()
                .and_then(|text| text.trim().parse().ok());
            result.is_some()
        });
        result.unwrap()
    }

    fn stop(&mut self) {
        let answer = send_stop_on(connect_control(&self.path("eon.sock")).unwrap(), LIFE).unwrap();
        assert!(
            matches!(answer, eon_workspace_protocol::stop::Reply::Stopped { .. }),
            "{answer:?}"
        );
        self.wait();
    }

    fn wait(&mut self) {
        until("supervisor exit", || {
            self.child.try_wait().unwrap().is_some()
        });
        assert!(
            self.child.wait().unwrap().success(),
            "{}",
            self.transcript()
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _helper_gate = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(self.root.join("helper-gate"))
            .ok()
            .map(|mut gate| {
                let _ = gate.write_all(b"go\n");
                gate
            });
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        if let Ok(mut runs) = sessions::acquire_generation_sessions(
            self.path("eon.sock").parent().unwrap(),
            LaunchMode::Workspace,
            LIFE,
            &[],
            None,
            deadline,
        ) {
            let _ = sessions::stop_managed_sessions(
                &mut runs,
                deadline.saturating_duration_since(Instant::now()),
            );
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn fresh_launch_isolates_descriptors_and_persistent_update_refuses_before_handoff() {
    let mut fixture = Fixture::start(Some("fresh-launch-fd"), false, true);
    let child = fixture.fresh_child();
    let before = fixture.inspect();
    let request = fixture.request(11);
    let preflight = fixture.preflight(&request);
    assert_eq!(preflight.request, request.request);
    let path = fixture.path("recovery.checkpoint");
    let checkpoint = fs::read(&path).unwrap();
    let header = crate::checkpoint::Header {
        namespace: fixture.root.to_str().unwrap().into(),
        generation: LIFE.into(),
        created_build: before.created_build.clone(),
        active_build: before.active_build.clone(),
    };
    crate::checkpoint::Checkpoint::decode(&checkpoint, &header, &[]).unwrap();
    let identity_path = fixture.path("identity");
    let identity = fs::read(&identity_path).unwrap();
    let host = fixture.live_host(1);

    let bytes = fixture.read(fixture.commit(&request));
    assert_eq!(&bytes[..eonu::PREFIX_BYTES], b"EONU\x01\x00");
    let refused = Refused::decode(&bytes, eonu::Direction::Reply).unwrap();
    assert_eq!(refused.request, request.request);
    assert_eq!(refused.code, Code::TargetRefused);
    assert!(
        refused
            .detail
            .contains("target checkpoint save cannot be confirmed"),
        "{refused:?}"
    );
    let after = fixture.inspect();
    assert_eq!(after.pid, before.pid);
    assert_eq!(after.active_build, before.active_build);
    let outcome = after.last.unwrap();
    assert_eq!(outcome.request, request.request);
    assert_eq!(outcome.operation, Operation::Commit);
    assert_eq!(outcome.refusal, Some(refused.code));
    assert_eq!(outcome.detail, refused.detail);
    assert_eq!(fs::read(&path).unwrap(), checkpoint);
    assert_eq!(fs::read(identity_path).unwrap(), identity);
    assert!(!fixture.root.join("entered-b").exists());

    use crate::control::{ControlResponse::Workspace, send_action};
    use eon_workspace_protocol::v53::{Action, Response, TerminalInput};
    let input = "original terminal still accepts input";
    for input in [TerminalInput::Paste(input.into()), TerminalInput::Enter] {
        let response = send_action(
            &fixture.path("eon.sock"),
            Action::SendTerminal {
                target: "p1".into(),
                input,
                force: true,
            },
        )
        .unwrap();
        assert!(
            matches!(response, Workspace(Response::Sent(_))),
            "{response:?}"
        );
    }
    until("input reached the original shell", || {
        fs::read_to_string(fixture.root.join("orbit-input"))
            .is_ok_and(|seen| seen.trim_end() == input)
    });
    assert_eq!(fixture.live_host(1), host);
    assert_eq!(child, "isolated");
    let sentinel = fixture.sentinel.as_ref().unwrap();
    assert_eq!(
        rustix::io::fcntl_getfd(sentinel).unwrap(),
        rustix::io::FdFlags::CLOEXEC
    );
    assert!(
        rustix::fs::fcntl_getfl(sentinel)
            .unwrap()
            .contains(rustix::fs::OFlags::APPEND)
    );
    fixture.stop();
}

#[test]
#[cfg(target_os = "linux")]
fn fresh_launch_passes_the_display_only_to_initial_venus() {
    use rustix::net::{AddressFamily, SocketType, socket};
    let (mut compositor, display) = UnixStream::pair().unwrap();
    let (datagram, _peer) = std::os::unix::net::UnixDatagram::pair().unwrap();
    let high = |fd: OwnedFd| Some(rustix::io::fcntl_dupfd_cloexec(fd, 131).unwrap());
    // Only an inherited, connected Unix stream is a display; Venus gets nothing else.
    for (display, expected) in [
        (high(display.into()), "display"),
        (high(File::open("/dev/null").unwrap().into()), "isolated"),
        (
            high(socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap()),
            "isolated",
        ),
        (high(datagram.into()), "isolated"),
        (None, "isolated"),
    ] {
        let mut fixture = Fixture::start_with_display(
            Some("fresh-launch-display"),
            false,
            true,
            display,
            None,
            false,
        );
        assert_eq!(fixture.fresh_child(), expected);
        if expected == "display" {
            compositor.set_read_timeout(Some(START)).unwrap();
            let mut received = [0; 5];
            compositor.read_exact(&mut received).unwrap();
            assert_eq!(&received, b"venus");
            assert_eq!(compositor.read(&mut received).unwrap(), 0);
            fixture.assert_running();
        }
        until("terminal display environment", || {
            fs::read_to_string(fixture.root.join("orbit-display"))
                .is_ok_and(|value| value == "unset\n")
        });
        fixture.stop();
    }
}

#[test]
fn update_keeps_exact_resources_and_reaps_the_exiting_host() {
    for parent in [None, Some("generations"), Some("g")] {
        update_exact_resources(parent);
    }
}

fn update_exact_resources(parent: Option<&str>) {
    use eon_workspace_protocol::v53::{
        Action, HEADER_BYTES, Request, Response, SubscriptionMessage, WorkspaceAction,
        declared_message_len, decode_response, decode_subscription_message, encode_request,
    };
    let mut fixture = Fixture::start_with_display(None, true, false, None, parent, false);
    let namespace = Namespace {
        base: &fixture.base,
        root: &fixture.window,
    };
    let a = fixture.inspect();
    let live = fixture.live_host(1);
    let ending = fixture.live_host(2);
    let program = fixture.pty(1);
    let pid = fixture.child.id();
    let pid_text = pid.to_string();
    let start = platform::process(pid).unwrap().unwrap().start;
    let sockets =
        ["eon.sock", update::SOCKET].map(|name| socket_identity(&fixture.path(name)).unwrap());
    if let Some(parent) = parent {
        let alternate = fixture
            .window
            .join(if parent == "g" { "generations" } else { "g" });
        prepare_runtime(&alternate).unwrap();
        let request = fixture.request(11);
        for message in [request.encode().unwrap(), request.encode_commit().unwrap()] {
            let reply = fixture.refused(&fixture.read(fixture.send(update::SOCKET, &message)));
            assert_eq!(reply.code, Code::TargetRefused);
            assert!(reply.detail.contains("both"));
        }
        assert_eq!(fixture.live_host(1), live);
        assert!(!fixture.root.join("entered-b").exists());
        fs::remove_dir(alternate).unwrap();
    }
    let mut same = fixture.request(10);
    same.target_build.clone_from(&same.expected_active_build);
    same.target_wrapper = bin(&fixture.root, "a")
        .join("eon")
        .into_os_string()
        .into_vec();
    let refusal = fixture.refused(&fixture.read(fixture.commit(&same)));
    assert_eq!(refusal.code, Code::TargetRefused);
    assert_eq!(fixture.inspect().active_build, a.active_build);

    let mut request = fixture.request(1);
    request.caller = Some(sessions::terminal_identity(&live.session_id, &live.run_id));
    assert_eq!(
        fixture.preflight(&request).caller_origin,
        Some(a.active_build.clone())
    );
    request.request = [2; 16];
    let reply = fixture.commit(&request);
    until("target exec", || {
        fs::read_to_string(fixture.root.join("entered-b"))
            .ok()
            .as_deref()
            == Some(pid_text.as_str())
    });
    assert!(
        crate::supervisor::try_lock_supervisor_lifecycle(&supervisor_lock_path(
            &fixture.window,
            LIFE
        ))
        .unwrap()
        .is_none()
    );
    assert!(NamespaceLock::try_acquire(namespace).unwrap().is_none());
    let mut gate = None;
    until("terminal opened its test gate", || {
        gate = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(fixture.root.join("exit-gate"))
            .ok();
        gate.is_some()
    });
    let mut gate = gate.unwrap();
    gate.write_all(b"end\n").unwrap();
    until("terminal's final record", || {
        fs::read(fixture.record(2)).ok().is_some_and(|bytes| {
            matches!(management::decode_record(&bytes), Ok(Record::Tombstone(_)))
        })
    });
    fs::write(fixture.root.join("release"), b"").unwrap();
    let bytes = fixture.read(reply);
    let updated = fixture.assert_updated(&bytes);
    assert_eq!(updated.request, request.request);
    assert!(updated.changed);
    assert_eq!(updated.to_build, request.target_build);
    assert_eq!(updated.presentation, UpdatedPresentation::Detached);
    let b = fixture.inspect();
    assert_eq!(b.pid, a.pid);
    assert_eq!(b.created_build, a.created_build);
    assert_eq!(b.active_build, request.target_build);
    assert_eq!(b.last.unwrap().request, request.request);
    assert_eq!(platform::process(pid).unwrap().unwrap().start, start);
    assert_eq!(fixture.live_host(1), live);
    assert_eq!(
        sockets,
        ["eon.sock", update::SOCKET].map(|name| socket_identity(&fixture.path(name)).unwrap())
    );
    assert!(fixture.root.join("verified-child").exists());
    assert!(NamespaceLock::try_acquire(namespace).unwrap().is_some());
    // The updated window answers EONW v53 under the typed ID a fresh start
    // gives it (EON-C23); its notices and Stop hints read the same ID.
    let expected = parent.map(|_| "w-abcdef01");
    let control = |action| {
        let request = Request {
            id: "typed".into(),
            caller: None,
            action,
        };
        fixture.send("eon.sock", &encode_request(&request).unwrap())
    };
    let inspected =
        decode_response(&fixture.read(control(Action::Workspace(WorkspaceAction::Inspect))));
    let Ok(Response::Snapshot(snapshot)) = inspected else {
        panic!("{inspected:?}\n{}", fixture.transcript());
    };
    assert_eq!(snapshot.running.unwrap().this.window.as_deref(), expected);
    let mut stream = control(Action::Subscribe {
        filter: Default::default(),
        after: None,
    });
    let mut message = vec![0; HEADER_BYTES];
    stream.read_exact(&mut message).unwrap();
    message.resize(declared_message_len(&message).unwrap(), 0);
    stream.read_exact(&mut message[HEADER_BYTES..]).unwrap();
    let subscribed = decode_subscription_message(&message);
    let Ok(SubscriptionMessage::Subscribed(subscribed)) = subscribed else {
        panic!("{subscribed:?}\n{}", fixture.transcript());
    };
    assert_eq!(subscribed.window.as_deref(), expected);
    drop(stream);
    until("exact host reap", || {
        platform::process(ending.process_id).unwrap().is_none()
    });
    assert!(platform::process(program).unwrap().is_some());
    fixture.stop();
    until("remaining host and PTY program stop", || {
        platform::process(live.process_id).unwrap().is_none()
            && platform::process(program).unwrap().is_none()
    });
}

#[test]
fn update_lost_reply_preserves_the_old_venus_control_and_stderr() {
    let mut fixture = Fixture::start(None, true, true);
    let a = fixture.inspect();
    let request = fixture.request(3);
    fixture.preflight(&request);
    let reply = fixture.commit(&request);
    until("target exec", || fixture.root.join("entered-b").exists());
    drop(reply);
    fs::write(fixture.root.join("release"), b"").unwrap();
    until("old Venus stderr", || {
        let transcript = fixture.transcript();
        assert!(fixture.child.try_wait().unwrap().is_none(), "{transcript}");
        transcript.contains("old Venus after exec")
    });
    let b = fixture.inspect();
    assert_eq!(b.pid, a.pid);
    assert_eq!(b.presentation, eonu::Presentation::Attached);
    assert_eq!(b.active_build, request.target_build);
    let last = b.last.unwrap();
    assert_eq!(last.request, request.request);
    assert_eq!(last.operation, Operation::Commit);
    assert_eq!(last.refusal, None);
    assert!(
        last.detail
            .contains("target presentation admission is pending")
    );
    let verdict = fixture.refused(&fixture.read(fixture.commit(&request)));
    assert_eq!(verdict.code, Code::StaleBuild);
    assert_eq!(fixture.inspect().last.unwrap().request, request.request);
    let venus: u32 = fs::read_to_string(fixture.root.join("venus-pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    fixture.stop();
    assert!(platform::process(venus).unwrap().is_none());
}

#[test]
fn update_does_not_send_a_second_reply_or_report_attached_admission_early() {
    for (fault, attached) in [(Some("reply-sent"), false), (None, true)] {
        let mut fixture = Fixture::start(fault, false, attached);
        let a = fixture.inspect();
        let request = fixture.request(5);
        fixture.preflight(&request);
        assert!(fixture.read(fixture.commit(&request)).is_empty());
        let b = fixture.inspect();
        assert_eq!(b.pid, a.pid);
        assert_eq!(b.active_build, request.target_build);
        let last = b.last.unwrap();
        assert_eq!(last.request, request.request);
        assert_eq!(last.operation, Operation::Commit);
        assert_eq!(last.refusal, None);
        assert_eq!(
            last.detail
                .contains("target presentation admission is pending"),
            attached
        );
        fixture.stop();
    }
}

#[test]
fn update_refuses_before_or_after_exec_without_destroying_work() {
    for (fault, executed, attached) in [
        ("exec-return", false, false),
        ("host-version", false, false),
        ("malformed-import", true, false),
        ("corrupt-checkpoint", true, false),
        ("restore", true, false),
        ("venus-identity", true, true),
    ] {
        let mut fixture = Fixture::start(Some(fault), false, attached);
        let logs = fixture.root.join("state/eon/logs");
        let oldest = logs.join(format!("{LIFE}-1-1.log"));
        for seconds in 1..=20 {
            File::create(logs.join(format!("{LIFE}-{seconds}-1.log"))).unwrap();
        }
        let before_logs = log_files(&logs);
        assert!(before_logs.contains(&oldest), "{fault}");
        let a = fixture.inspect();
        let host = fixture.live_host(1);
        let program = fixture.pty(1);
        let program_start = platform::process(program).unwrap().unwrap().start;
        let identity = fs::read(fixture.path("identity")).unwrap();
        let sockets =
            ["eon.sock", update::SOCKET].map(|name| socket_identity(&fixture.path(name)).unwrap());
        let request = fixture.request(4);
        if fault != "host-version" {
            fixture.preflight(&request);
        }
        let pre_log_warning =
            (fault == "corrupt-checkpoint").then(|| write_unknown_setting_config(&fixture.root));
        let response = fixture.read(fixture.commit(&request));
        if fault == "host-version" || fault == "exec-return" || fault == "restore" {
            let refusal = fixture.refused(&response);
            let expected = if fault == "host-version" {
                Code::HostProtocol
            } else {
                Code::Internal
            };
            assert_eq!(refusal.code, expected, "{refusal:?}");
        } else {
            assert!(response.is_empty(), "{fault}");
        }
        assert_eq!(fixture.root.join("entered-b").exists(), executed, "{fault}");
        assert_eq!(fs::read(fixture.path("identity")).unwrap(), identity);
        assert_eq!(
            sockets,
            ["eon.sock", update::SOCKET].map(|name| socket_identity(&fixture.path(name)).unwrap())
        );
        assert_eq!(fixture.live_host(1), host);
        assert!(platform::process(program).unwrap().is_some(), "{fault}");
        if executed {
            fixture.wait();
            let result = fs::read_to_string(fixture.root.join("result")).unwrap();
            assert!(result.contains("Err("), "{fault}: {result}");
            if fault == "corrupt-checkpoint" {
                assert!(result.contains("magic"), "{fault}: {result}");
            }
            assert_eq!(fixture.live_host(1), host);
            for (pid, start) in [
                (host.process_id, host.process_start),
                (program, program_start),
            ] {
                assert!(
                    platform::process(pid)
                        .unwrap()
                        .is_some_and(|p| p.start == start && !p.ended),
                    "{fault}: process {pid} did not survive the supervisor"
                );
            }
        } else {
            let still_a = fixture.inspect();
            assert_eq!(still_a.active_build, a.active_build);
            if fault == "exec-return" {
                assert!(
                    NamespaceLock::try_acquire(Namespace::standalone(&fixture.root))
                        .unwrap()
                        .is_some()
                );
                assert!(fixture.root.join("verified-rollback-child").exists());
                let refusal = Refused::decode(&response, eonu::Direction::Reply).unwrap();
                let last = still_a.last.unwrap();
                assert_eq!(last.request, request.request);
                assert_eq!(last.operation, Operation::Commit);
                assert_eq!(last.refusal, Some(refusal.code));
                assert_eq!(last.detail, refusal.detail);
                assert!(last.detail.contains("cannot replace the supervisor"));
            }
            fixture.stop();
        }
        if fault != "restore" {
            assert_eq!(log_files(&logs), before_logs, "{fault}");
            assert!(oldest.is_file(), "{fault}");
        }
        if let Some(warning) = pre_log_warning {
            let stderr = fixture.transcript();
            assert_eq!(
                stderr.lines().filter(|line| *line == warning).count(),
                1,
                "{fault} stderr:\n{stderr}"
            );
        }
    }
}

#[test]
fn update_refuses_a_foreign_inheritable_descriptor_without_changing_its_flags() {
    let mut fixture = Fixture::start(Some("foreign-fd"), false, false);
    let a = fixture.inspect();
    let request = fixture.request(9);
    let response = fixture.read(fixture.commit(&request));
    let refusal = fixture.refused(&response);
    assert!(
        refusal.detail.contains("unexpected inheritable descriptor"),
        "{refusal:?}"
    );
    let after = fixture.inspect();
    assert_eq!(after.active_build, a.active_build);
    assert_eq!(after.last.unwrap().refusal, Some(refusal.code));
    fixture.stop();
    assert!(fixture.root.join("foreign-intact").exists());
}

#[test]
fn update_waits_for_owned_helpers_then_keeps_the_same_child_on_refusal() {
    for (held, calls) in [
        ("held-zoxide", "zoxide\n"),
        ("unkillable-zoxide", "zoxide\n"),
        ("held-codex", "codex\n"),
        ("held-agy-usage", "agy-usage\n"),
    ] {
        let mut fixture = Fixture::start(Some(held), false, false);
        let a = fixture.inspect();
        let mut helper = None;
        until("held helper identity", || {
            helper = fixture
                .helper_pid()
                .and_then(|pid| platform::process(pid).unwrap().map(|child| (pid, child)));
            helper.is_some()
        });
        let (pid, child) = helper.unwrap();
        assert_eq!(child.parent, a.pid);
        if held == "unkillable-zoxide" {
            until("unkillable zoxide timed out", || {
                fixture.root.join("helper-timed-out").exists()
            });
        }
        let started = Instant::now();
        let request = fixture.request(7);
        let bytes = fixture.read(fixture.commit(&request));
        let elapsed = started.elapsed();
        let refusal = fixture.refused(&bytes);
        assert_eq!(refusal.code, Code::Unsettled, "{held}: {refusal:?}");
        assert!(
            refusal.detail.contains(if held.ends_with("-zoxide") {
                "Zoxide"
            } else {
                "quota"
            }),
            "{refusal:?}"
        );
        assert!(
            (Duration::from_secs(1)..Duration::from_secs(8)).contains(&elapsed),
            "{held}: {elapsed:?}"
        );
        assert!(
            platform::process(pid)
                .unwrap()
                .is_some_and(|p| p.start == child.start && !p.ended)
        );
        let still_a = fixture.inspect();
        assert_eq!(still_a.active_build, a.active_build);
        assert_eq!(still_a.last.unwrap().refusal, Some(Code::Unsettled));
        until("helper waiting on its gate", || {
            OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(fixture.root.join("helper-gate"))
                .and_then(|mut writer| writer.write_all(b"go\n"))
                .is_ok()
        });
        until("exact helper reaped", || {
            platform::process(pid)
                .unwrap()
                .is_none_or(|p| p.start != child.start)
        });
        if held == "unkillable-zoxide" {
            until("unkillable zoxide timeout logged", || {
                fixture.zoxide_timed_out()
            });
        }
        let request = fixture.request(8);
        fixture.assert_updated(&fixture.read(fixture.commit(&request)));
        assert_eq!(fixture.inspect().pid, a.pid);
        assert_eq!(
            fs::read_to_string(fixture.root.join("helper-calls")).unwrap(),
            calls
        );
        fixture.stop();
    }
}

#[test]
fn update_commits_after_a_hung_zoxide_visit_times_out() {
    let mut fixture = Fixture::start(Some("hung-zoxide"), false, false);
    let a = fixture.inspect();
    let mut pid = None;
    until("hung zoxide started", || {
        pid = fixture.helper_pid();
        assert!(
            pid.is_some() || !fixture.zoxide_timed_out(),
            "timed out before ready"
        );
        pid.is_some()
    });
    let pid = pid.unwrap();
    let child = platform::process(pid)
        .unwrap()
        .filter(|p| p.parent == a.pid);
    until("hung zoxide timed out and reaped", || {
        child.as_ref().is_none_or(|c| {
            platform::process(pid)
                .unwrap()
                .is_none_or(|p| p.start != c.start)
        }) && fixture.zoxide_timed_out()
    });
    let request = fixture.request(9);
    fixture.assert_updated(&fixture.read(fixture.commit(&request)));
    let after = fixture.inspect();
    assert_eq!(after.active_build, request.target_build);
    assert_eq!(after.pid, a.pid);
    let calls = fs::read_to_string(fixture.root.join("helper-calls")).unwrap();
    assert_eq!(calls, "zoxide\n");
    fixture.stop();
}

#[test]
fn update_cannot_audit_while_an_observer_is_between_socket_and_cloexec() {
    let mut fixture = Fixture::start(Some("observer-cloexec"), false, true);
    let a = fixture.inspect();
    until("observer in socket creation", || {
        fixture.root.join("observer-in-connect").exists()
    });
    let request = fixture.request(11);
    let bytes = fixture.read(fixture.commit(&request));
    let refusal = fixture.refused(&bytes);
    assert_eq!(refusal.code, Code::Unsettled, "{refusal:?}");
    assert!(refusal.detail.contains("pane observer"), "{refusal:?}");
    assert_eq!(fixture.inspect().active_build, a.active_build);
    fs::write(fixture.root.join("observer-release"), b"").unwrap();
    let request = fixture.request(12);
    assert!(fixture.read(fixture.commit(&request)).is_empty());
    let b = fixture.inspect();
    assert_eq!(b.pid, a.pid);
    assert_eq!(b.active_build, request.target_build);
    assert_eq!(b.presentation, eonu::Presentation::Attached);
    let last = b.last.unwrap();
    assert_eq!(last.request, request.request);
    assert_eq!(last.refusal, None);
    assert!(fixture.root.join("verified-child").exists());
    fixture.stop();
}

/// C02 and C18 against real Orbit leases and the window's own listener. A
/// status request that Orbit leaves unanswered past the 1,000 ms lease drain
/// refuses Commit before exec; a control client that connected while the old
/// supervisor held that barrier stays queued and the old supervisor serves it
/// afterwards. In the next Commit Orbit answers that same request inside the
/// drain, and the window adopts. Clients queued during that barrier pass to
/// the replacement, which serves a compatible request once and refuses one of
/// another EONW before dispatch. The Stop after it is the window's one Stop.
#[test]
fn update_drains_a_held_lease_and_leaves_queued_clients_to_their_owner() {
    use eon_workspace_protocol::v53::{
        Action, Request, Response, VERSION, WorkspaceAction, decode_response, encode_request,
    };
    use rustix::process::{Pid, Signal, kill_process};
    // Resumes the stopped Orbit however the test ends.
    struct Stopped(Pid);
    impl Drop for Stopped {
        fn drop(&mut self) {
            let _ = kill_process(self.0, Signal::CONT);
        }
    }
    let mut fixture = Fixture::start(Some("held-status"), false, false);
    let a = fixture.inspect();
    let host = fixture.live_host(1);
    let action = |id: &str, action| {
        encode_request(&Request {
            id: id.into(),
            caller: None,
            action: Action::Workspace(action),
        })
        .unwrap()
    };
    let rename = |id: &str| {
        action(
            id,
            WorkspaceAction::RenameWorkspace {
                workspace: None,
                name: id.into(),
            },
        )
    };
    let send = |bytes: &[u8]| fixture.send("eon.sock", bytes);
    let snapshot = |stream| match decode_response(&fixture.read(stream)).unwrap() {
        Response::Snapshot(snapshot) => snapshot,
        other => panic!("{other:?}\n{}", fixture.transcript()),
    };
    let names = |snapshot: &eon_workspace_protocol::v53::Snapshot| {
        snapshot
            .workspaces
            .iter()
            .filter_map(|workspace| workspace.name.clone())
            .collect::<Vec<_>>()
    };
    let quiescing = fixture.root.join("quiescing");
    let in_barrier = || {
        until("Commit's barrier", || quiescing.exists());
        fs::remove_file(&quiescing).unwrap();
    };
    let orbit = Pid::from_raw(host.process_id as i32).unwrap();
    kill_process(orbit, Signal::STOP).unwrap();
    let stopped = Stopped(orbit);
    // The window polls every 500 ms, so its next status request waits.
    thread::sleep(Duration::from_secs(2));
    let started = Instant::now();
    let refused = fixture.commit(&fixture.request(13));
    in_barrier();
    let held = send(&rename("held"));
    let bytes = fixture.read(refused);
    let elapsed = started.elapsed();
    let refusal = fixture.refused(&bytes);
    assert_eq!(refusal.code, Code::Unsettled, "{refusal:?}");
    assert!(
        refusal.detail.contains("a terminal request is in flight"),
        "{refusal:?}"
    );
    assert!(
        (Duration::from_secs(1)..Duration::from_secs(8)).contains(&elapsed),
        "{elapsed:?}"
    );
    let served = snapshot(held);
    assert_eq!(served.active_build, a.active_build);
    assert_eq!(names(&served), ["held"]);
    let still_a = fixture.inspect();
    assert_eq!(still_a.active_build, a.active_build);
    assert_eq!(still_a.last.unwrap().refusal, Some(Code::Unsettled));
    assert_eq!(fixture.live_host(1), host);

    // The same request is still in flight.
    let request = fixture.request(14);
    let pending = fixture.commit(&request);
    in_barrier();
    let mut other = rename("other");
    other[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
    let queued = [send(&rename("queued")), send(&other)];
    drop(stopped);
    let commit = fixture.read(pending);
    fixture.assert_updated(&commit);
    let [compatible, incompatible] = queued;
    let renamed = snapshot(compatible);
    assert_eq!(renamed.active_build, request.target_build);
    assert_eq!(names(&renamed), ["queued"]);
    let Response::Failure(other) = decode_response(&fixture.read(incompatible)).unwrap() else {
        panic!("another EONW's request was served");
    };
    assert_eq!(other.code, "unsupported-version", "{other:?}");
    let after = snapshot(send(&action("after", WorkspaceAction::Inspect)));
    assert_eq!(names(&after), ["queued"]);
    let b = fixture.inspect();
    assert_eq!(b.pid, a.pid);
    assert_eq!(b.active_build, request.target_build);
    assert_eq!(fixture.live_host(1), host);
    fixture.stop();
}

fn log_files(logs: &Path) -> HashSet<PathBuf> {
    fs::read_dir(logs)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect()
}

fn write_unknown_setting_config(root: &Path) -> String {
    let config = root.join("config.toml");
    fs::write(
        &config,
        "[bar]\nwidgets = []\n[shell]\nzoxide = false\n[terminal]\nfuture_border_width = 2\n",
    )
    .unwrap();
    format!(
        "eon: ignoring unknown setting terminal.future_border_width in {}",
        config.display()
    )
}

#[test]
fn update_handoff_prints_each_configuration_warning_once() {
    use eon_workspace_protocol::v53::{
        Action, Request, Response, WorkspaceAction, decode_response, encode_request,
    };
    let mut fixture = Fixture::start(None, false, false);
    let logs = fixture.root.join("state/eon/logs");
    let before = log_files(&logs);
    let warning = write_unknown_setting_config(&fixture.root);
    let commit = fixture.read(fixture.commit(&fixture.request(15)));
    fixture.assert_updated(&commit);
    let after: Vec<_> = log_files(&logs).difference(&before).cloned().collect();
    assert_eq!(after.len(), 1, "{after:?}\n{}", fixture.transcript());
    let assert_once = |stage: &str, stderr: String| {
        let log = fs::read_to_string(&after[0]).unwrap();
        assert_eq!(
            stderr.lines().filter(|line| *line == warning).count(),
            1,
            "{stage} stderr:\n{stderr}"
        );
        assert_eq!(
            log.lines().filter(|line| line.ends_with(&warning)).count(),
            1,
            "{stage} log:\n{log}"
        );
    };
    assert_once("after handoff", fixture.transcript());
    let reread = encode_request(&Request {
        id: "reread".into(),
        caller: None,
        action: Action::Workspace(WorkspaceAction::SetTabDirectory {
            tab: "t1".into(),
            directory: fixture.root.as_os_str().as_bytes().to_vec(),
        }),
    })
    .unwrap();
    let response = decode_response(&fixture.read(fixture.send("eon.sock", &reread)));
    assert!(
        matches!(response, Ok(Response::Snapshot(_))),
        "{response:?}\n{}",
        fixture.transcript()
    );
    fixture.stop();
    assert_once("after reread", fixture.transcript());
}

mod recovery_stop;
