//! Shared Runtime generation verification, read-only caller discovery, and window routing.
//! Diagnostic inspection stays in `generation::inspect_generation`; launch arbitration stays
//! in `generation::NamespaceLock::select` on top of `probe_verified_generation`.

use super::*;
use crate::{
    control::{ControlResponse, EndpointFailureKind::*, missing_endpoint, send_action_from_until},
    diagnostics,
    sessions::terminal_session,
    supervisor::window_runtime_directory,
    windows::{Window, default_namespace_id, missing_default, select_routed_window},
};
use eon_workspace_protocol::v52::{Action, Response, Runtime, WorkspaceAction};

#[derive(Clone, Default)]
pub(crate) struct WorkspaceTarget {
    /// An EON-C23 window ID or prefix, as typed.
    pub(crate) window: Option<String>,
    /// The arguments the build of a generation that speaks another EONW runs
    /// in this `eon`'s place, else empty: never routed (EON-C11, Routing).
    pub(crate) command: Vec<OsString>,
    /// One budget for native quota discovery and inspection.
    pub(crate) deadline: Option<Instant>,
}

pub(crate) struct ResolvedWorkspace {
    pub(crate) generation: String,
    pub(crate) window: Option<String>,
    /// The window's full EON-C23 ID, for human text.
    pub(crate) label: String,
    /// The window name as `eon window ls` shows it (EON-C23).
    pub(crate) shown: String,
    pub(crate) socket: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResolutionPolicy {
    Workspace,
    Reload,
}

#[derive(Default)]
struct CallerScan {
    owners: Vec<String>,
    live: Vec<String>,
    failures: Vec<(String, EndpointFailure)>,
}

enum CallerOutcome {
    Owner(String),
    Ambiguous(Vec<String>),
    Failed {
        id: String,
        error: EndpointFailure,
        sole: bool,
    },
    Stale(Option<(String, bool)>),
}

impl CallerScan {
    fn classify_caller(&mut self, caller: &str) -> CallerOutcome {
        let o = self
            .owners
            .is_empty()
            .then(|| diagnostics::orbit_run_generation(caller));
        self.classify(o.flatten())
    }

    fn classify(&mut self, origin: Option<String>) -> CallerOutcome {
        // A validated complete identity is authoritative; another generation's failure is not its owner.
        if self.owners.len() == 1 {
            return CallerOutcome::Owner(self.owners.swap_remove(0));
        }
        if self.owners.len() > 1 {
            return CallerOutcome::Ambiguous(std::mem::take(&mut self.owners));
        }
        // The caller's Orbit log, when it remains, names the one generation that can own it.
        self.failures
            .retain(|(id, _)| origin.as_ref().is_none_or(|o| o == id));
        if self.failures.is_empty() {
            let live = origin.as_ref().is_some_and(|id| self.live.contains(id));
            return CallerOutcome::Stale(origin.map(|id| (id, live)));
        }
        let sole = self.failures.len() == 1;
        let (id, error) = self.failures.swap_remove(0);
        CallerOutcome::Failed { id, error, sole }
    }
}

fn corrupt(detail: impl Into<String>) -> EndpointFailure {
    EndpointFailure::new(Corrupt, detail)
}

fn preferred_id(
    namespace: Namespace<'_>,
    current: &str,
    live: &[String],
    fallback: &str,
) -> String {
    preferred_window_generation(namespace, current, live)
        .ok()
        .flatten()
        .unwrap_or(fallback)
        .to_owned()
}

pub(crate) fn verify_runtime_identity(
    expected: &str,
    (generation, created, active): (&str, &str, &str),
    identity: Option<&Identity>,
) -> Result<(), EndpointFailure> {
    if generation != expected {
        return Err(corrupt(format!(
            "supervisor reports generation {generation}"
        )));
    }
    if identity.is_some_and(|r| !r.matches(generation, created, active)) {
        return Err(corrupt("supervisor and committed identity disagree"));
    }
    Ok(())
}

/// Validates the private generation, committed identity, and EONW endpoint.
pub(super) fn probe_verified_generation(
    dir: &Path,
    generation: &str,
    deadline: Option<Instant>,
) -> Result<Runtime, EndpointFailure> {
    let socket = dir.join("eon.sock");
    if !private_directory_exists(dir, "generation runtime directory").map_err(corrupt)? {
        return Err(missing_endpoint(&socket));
    }
    let id = Identity::read(dir).map_err(corrupt)?;
    let r = match deadline {
        Some(limit) => probe_generation_runtime_until(&socket, limit)?,
        None => probe_generation_runtime(&socket)?,
    };
    verify_runtime_identity(
        generation,
        (&r.generation, &r.created_build, &r.active_build),
        id.as_ref(),
    )?;
    Ok(r)
}

pub(crate) fn workspace_runtime_exists(namespace: Namespace<'_>, id: &str) -> Result<bool, String> {
    private_directory_exists(&namespace.lifetime(id)?, "generation runtime directory")
}

fn scan_namespace(
    namespace: Namespace<'_>,
    caller: Option<&str>,
    deadline: Option<Instant>,
    policy: Option<ResolutionPolicy>,
) -> Result<CallerScan, String> {
    use ResolutionPolicy::*;
    let mut scan = CallerScan::default();
    for (id, path) in generation_inventory_until(namespace, deadline)?.bounded()? {
        let Some(id) = id.to_str().filter(|id| valid_generation(id)) else {
            let detail = format!("invalid generation directory {}", path.display());
            match policy {
                Some(Workspace) => return Err(detail),
                Some(Reload) => {
                    let raw = id.to_string_lossy().into_owned();
                    scan.failures.push((raw.clone(), corrupt(detail)));
                    scan.live.push(raw);
                }
                None => {}
            }
            continue;
        };
        let limit = if policy == Some(Reload) {
            InventoryInspection::workspace(deadline).probe_deadline()
        } else {
            deadline
        };
        let verified = match probe_verified_generation(&path, id, limit) {
            Ok(_) => true,
            Err(e) if e.kind == Dead => continue,
            Err(e) => {
                scan.failures.push((id.to_owned(), e));
                false
            }
        };
        if verified && let Some(caller) = caller {
            match validates_caller(&path.join("eon.sock"), caller, limit.unwrap()) {
                Ok(true) => {
                    scan.owners.push(id.to_owned());
                    if policy == Some(Workspace) && scan.owners.len() > 1 {
                        break;
                    }
                }
                Ok(false) => {}
                Err(e) if policy.is_none() && e.kind == Dead => continue,
                Err(e) => scan.failures.push((id.to_owned(), e)),
            }
        }
        scan.live.push(id.to_owned());
    }
    Ok(scan)
}

/// A routing hop narrows its namespace to the generation already selected.
pub(crate) fn routed_generation(
    namespace: Namespace<'_>,
    selected: Option<&str>,
) -> Result<Option<String>, Failure> {
    let Some(routed) = env::var_os(ROUTE_MARKER) else {
        return Ok(None);
    };
    let unavailable = |detail: String| {
        let raw = crate::workspace::inline_text(&routed.to_string_lossy());
        let msg = format!("{ROUTE_MARKER} is \"{raw}\": {detail}; no action sent");
        failure("supervisor-unavailable", msg)
    };
    let generation = routed
        .to_str()
        .filter(|g| valid_generation(g))
        .ok_or_else(|| unavailable("not a valid generation".into()))?;
    if let Some(selected) = selected
        && selected != generation
    {
        return Err(unavailable(format!(
            "cannot retarget generation {generation} to {selected}"
        )));
    }
    if !workspace_runtime_exists(namespace, generation).map_err(unavailable)? {
        return Err(unavailable(format!(
            "generation {generation} is not running; inspect targets with `eon window ls`"
        )));
    }
    Ok(Some(generation.into()))
}

/// Runs `command` as the active controlling build of lifetime `generation` in
/// namespace `root`, through its recorded `eon`, in place of this `eon`
/// (EON-C11, Routing). It returns only when it does not run it: with nothing
/// to add for a command that cannot route, else with why. With the marker set,
/// to any value, it never runs it, so one command makes at most one hop.
fn route(namespace: Namespace<'_>, generation: &str, command: &[OsString]) -> Option<String> {
    if command.is_empty() {
        return None;
    }
    if let Some(routed) = env::var_os(ROUTE_MARKER) {
        return Some(format!(
            "{ROUTE_MARKER} is \"{}\", so this `eon` was itself routed and does not route generation {generation} again",
            crate::workspace::inline_text(&routed.to_string_lossy()),
        ));
    }
    let recovery = "open a new Eon window with the installed build";
    let why = |detail: String| Some(format!("generation {generation}: {detail}; {recovery}"));
    let runtime = match namespace.lifetime(generation) {
        Ok(runtime) => runtime,
        Err(error) => return why(error),
    };
    let Some(eon) = recorded_launcher(&runtime) else {
        return why("the `eon` that started it is not recorded".into());
    };
    if !eon.is_file() {
        return why(format!(
            "the `eon` that started it, {}, no longer exists",
            eon.display()
        ));
    }
    diagnostics::bench_trace("exec", "generation-route");
    let error = Command::new(&eon)
        .args(command)
        .env(ROUTE_MARKER, generation)
        .exec();
    why(format!("cannot run {}: {error}", eon.display()))
}

pub(crate) fn resolve_workspace(
    inputs: &Inputs,
    target: WorkspaceTarget,
    caller: Option<&str>,
) -> Result<ResolvedWorkspace, Failure> {
    resolve_or_route_window_generation(inputs, target, caller, ResolutionPolicy::Workspace)
}

pub(crate) fn resolve_or_route_window_generation(
    inputs: &Inputs,
    mut target: WorkspaceTarget,
    caller: Option<&str>,
    policy: ResolutionPolicy,
) -> Result<ResolvedWorkspace, Failure> {
    use CallerOutcome::*;
    let reload = policy == ResolutionPolicy::Reload;
    let unavail = |detail: String| failure("supervisor-unavailable", detail);
    let current = current_generation(inputs).map_err(unavail)?;
    let base = base_runtime_directory("eon");
    let inherited = window_runtime_directory(&base);
    if target.window.is_none() && caller.is_none() && inherited == base {
        target.window = Some(DEFAULT_WINDOW.into());
    }
    // A default-namespace window names its exact generation; an independent
    // window names its namespace, where the window-only rule selects.
    let inventory = InventoryInspection::workspace(target.deadline);
    let (root, exact, shown) = match &target.window {
        Some(id) => match select_routed_window(inputs, &base, id, inventory)? {
            (Window::Default(g) | Window::Other(g), shown) => (base.clone(), Some(g), shown),
            (Window::Independent { root, .. }, shown) => (root, None, shown),
        },
        None => {
            let shown = Namespace {
                base: &base,
                root: &inherited,
            }
            .window_id()
            .unwrap_or_default();
            (inherited, None, shown)
        }
    };
    let namespace = Namespace {
        base: &base,
        root: &root,
    };
    let exact = routed_generation(namespace, exact.as_deref())?.or(exact);
    let window = namespace.window_id();
    let window_only =
        exact.is_none() && (target.window.is_some() || (caller.is_none() && window.is_some()));
    let label = |id: &str| {
        if shown == DEFAULT_WINDOW && exact.as_deref() == Some(id) {
            return DEFAULT_WINDOW.to_owned();
        }
        window
            .as_deref()
            .map_or_else(|| default_namespace_id(id, &current), str::to_owned)
    };
    let selected = |generation: String| -> Result<ResolvedWorkspace, Failure> {
        Ok(ResolvedWorkspace {
            socket: namespace
                .lifetime(&generation)
                .map_err(unavail)?
                .join("eon.sock"),
            label: label(&generation),
            shown: shown.clone(),
            generation,
            window: window.clone(),
        })
    };
    let unavailable = |id: &str, detail: String| {
        unavail(format!(
            "Eon window {}: {detail}; use the terminal's own `eon` from its PATH",
            label(id)
        ))
    };
    let code = |r, w| if reload { r } else { w };
    let refused = |id: &str, error: EndpointFailure| {
        if error.kind == Incompatible
            && let Some(version) = live_legacy_protocol(error.protocol)
        {
            let identity = namespace
                .lifetime(id)
                .ok()
                .and_then(|runtime| Identity::read(&runtime).ok().flatten());
            return unavail(typed_ids_restart(
                window.as_deref(),
                id,
                version,
                identity.as_ref(),
            ));
        }
        let routed = (error.kind == Incompatible)
            .then(|| route(namespace, id, &target.command))
            .flatten();
        let who = if reload {
            format!("{shown} (generation {id})")
        } else {
            label(id)
        };
        let tail = match routed {
            Some(why) => format!("; {why}"),
            None if reload => String::new(),
            None => "; use the terminal's own `eon` from its PATH".into(),
        };
        let k = if reload && error.kind == Dead {
            "stale-target"
        } else {
            "supervisor-unavailable"
        };
        failure(k, format!("Eon window {who}: {}{tail}", error.detail))
    };
    let limit = Instant::now() + CONTROL_TIMEOUT;
    let deadline = target.deadline.map_or(limit, |d| d.min(limit));
    let generation = if let Some(id) = exact.as_ref() {
        if !reload && !workspace_runtime_exists(namespace, id).map_err(|d| unavailable(id, d))? {
            return Err(if env::var_os(ROUTE_MARKER).is_some() {
                unavailable(
                    id,
                    format!("{ROUTE_MARKER} target generation {id} ended; no action sent"),
                )
            } else if *id == current {
                missing_default(inputs, &base, inventory)
            } else {
                failure(
                    "unknown-window",
                    format!("Eon window {shown} was not found"),
                )
            });
        }
        let runtime = namespace.lifetime(id).map_err(|d| unavailable(id, d))?;
        probe_verified_generation(&runtime, id, Some(deadline)).map_err(|e| refused(id, e))?;
        id.clone()
    } else {
        let scan_limit = if reload {
            target.deadline
        } else {
            Some(deadline)
        };
        let mut scan = scan_namespace(
            namespace,
            (!window_only).then_some(caller).flatten(),
            scan_limit,
            Some(policy),
        )
        .map_err(unavail)?;
        if window_only {
            match preferred_window_generation(namespace, &current, &scan.live).map_err(unavail)? {
                Some(id) => {
                    if (!reload || !valid_generation(id))
                        && let Some(i) = scan.failures.iter().position(|(f, _)| f == id)
                    {
                        let (id, error) = scan.failures.swap_remove(i);
                        return Err(refused(&id, error));
                    }
                    if reload {
                        let limit = Some(Instant::now() + CONTROL_TIMEOUT);
                        let runtime = namespace.lifetime(id).map_err(|d| unavailable(id, d))?;
                        probe_verified_generation(&runtime, id, limit)
                            .map_err(|e| refused(id, e))?;
                    }
                    id.to_owned()
                }
                None if scan.live.is_empty() => {
                    return Err(failure(
                        code("stale-target", "supervisor-unavailable"),
                        "the selected Eon window has ended; no supervisor runs in it",
                    ));
                }
                None => {
                    let msg = format!(
                        "Eon window {shown} runs generations of {} Eon builds and none is this build's; run the command from a terminal of the one to target",
                        scan.live.len()
                    );
                    return Err(failure(
                        code("supervisor-unavailable", "ambiguous-window"),
                        msg,
                    ));
                }
            }
        } else {
            if scan.owners.len() <= 1 && Instant::now() >= deadline {
                return Err(unavail(
                    "caller discovery exceeded the supervisor inspection deadline; no action sent"
                        .into(),
                ));
            }
            let caller = caller.unwrap_or_default();
            return match scan.classify_caller(caller) {
                Ambiguous(owners) => Err(unavailable(
                    &owners[1],
                    "more than one supervisor validates the caller".into(),
                )),
                Owner(owner) => {
                    let mut resolved = selected(owner)?;
                    if window.is_none() {
                        let pref = preferred_id(namespace, &current, &scan.live, "");
                        resolved.label = default_namespace_id(&resolved.generation, &pref);
                    }
                    Ok(resolved)
                }
                Failed {
                    id,
                    error,
                    sole: true,
                } => Err(refused(&id, error)),
                Failed { id, error, .. } => Err(unavailable(&id, error.detail)),
                Stale(origin) => Err(failure(
                    "unknown-caller",
                    stale_caller(caller, origin.map(|(id, live)| (label(&id), live))),
                )),
            };
        }
    };
    let resolved = selected(generation)?;
    if let Some(caller) = caller
        && !validates_caller(&resolved.socket, caller, deadline)
            .map_err(|error| unavailable(&resolved.generation, error.detail))?
    {
        return Err(failure(
            "unknown-caller",
            "the calling terminal is not live in this Eon runtime namespace; to address another window, clear EON_TERMINAL and EON_TAB, or run outside Eon",
        ));
    }
    Ok(resolved)
}

/// The generation in namespace `root` whose supervisor validates `caller`.
/// Read-only: never routes or mutates, and skips invalid directory names so
/// damaged entries do not block bulk Stop from finding the caller's window.
pub(crate) fn caller_generation(
    namespace: Namespace<'_>,
    current: &str,
    caller: &str,
) -> Result<String, String> {
    use CallerOutcome::*;
    let window = namespace.window_id();
    let deadline = Some(Instant::now() + CONTROL_TIMEOUT);
    let mut scan = scan_namespace(namespace, Some(caller), deadline, None)?;
    let preferred = preferred_id(namespace, current, &scan.live, current);
    let label = |id: &str| {
        window
            .as_deref()
            .map_or_else(|| default_namespace_id(id, &preferred), str::to_owned)
    };
    match scan.classify_caller(caller) {
        Owner(owner) => Ok(owner),
        Failed { id, error, .. } => Err(format!("Eon window {}: {}", label(&id), error.detail)),
        Stale(origin) => Err(stale_caller(caller, origin.map(|(id, l)| (label(&id), l)))),
        Ambiguous(owners) => {
            let mut windows: Vec<String> = owners.iter().map(|id| label(id)).collect();
            windows.dedup();
            Err(format!(
                "more than one supervisor validates the calling terminal, in Eon window{} {}",
                if windows.len() == 1 { "" } else { "s" },
                windows.join(", ")
            ))
        }
    }
}

/// What an `unknown-caller` failure says of a caller, an `EON_TERMINAL`
/// value, that no running window runs: its terminal and, when its Orbit log
/// names it, the window it ran in and whether that window still runs.
fn stale_caller(caller: &str, origin: Option<(String, bool)>) -> String {
    let terminal = terminal_text(terminal_session(caller).unwrap_or(caller));
    let place = match origin {
        Some((window, false)) => format!(" of Eon window {window}, which has ended"),
        Some((window, true)) => format!(" of Eon window {window}, which no longer runs it"),
        None => ", which no running Eon window here runs".into(),
    };
    format!(
        "EON_TERMINAL names terminal {terminal}{place}; a resumed or restored shell can keep an \
         old value. Run `eon` from a live Eon terminal's own shell; a shell outside Eon carries \
         neither EON_TERMINAL nor EON_TAB"
    )
}

fn validates_caller(
    socket: &Path,
    caller: &str,
    deadline: Instant,
) -> Result<bool, EndpointFailure> {
    let action = Action::Workspace(WorkspaceAction::Inspect);
    match send_action_from_until(socket, Some(caller.into()), action, deadline)? {
        ControlResponse::Workspace(Response::Snapshot(_)) => Ok(true),
        ControlResponse::Workspace(Response::Failure(e)) if e.code == "unknown-caller" => Ok(false),
        ControlResponse::Workspace(Response::Failure(e)) => Err(EndpointFailure::new(
            Unreachable,
            format!(
                "supervisor rejected caller inspection: {}: {}",
                e.code, e.detail
            ),
        )),
        _ => Err(corrupt(
            "supervisor returned the wrong result for caller inspection",
        )),
    }
}

#[cfg(test)]
#[test]
fn identity_and_caller_scan_rules() {
    use CallerOutcome::*;
    let scan = |o: &[&str], l: &[&str], f: &[&str], orig: Option<&str>| {
        let s = |a: &[&str]| a.iter().map(|x| (*x).into()).collect();
        let mut c = CallerScan::default();
        (c.owners, c.live) = (s(o), s(l));
        c.failures = f.iter().map(|x| ((*x).into(), corrupt("e"))).collect();
        c.classify(orig.map(str::to_owned))
    };
    let id = Identity::initial("g1", "b1", None);
    let err = |r| verify_runtime_identity("g1", r, Some(&id)).unwrap_err();
    assert!(err(("g2", "b1", "b1")).detail.contains("generation g2"));
    assert!(err(("g1", "b1", "b2")).detail.contains("disagree"));
    assert!(matches!(scan(&["a"], &["a", "b"], &["b"], None), Owner(o) if o == "a"));
    assert!(matches!(scan(&["a", "b"], &["a", "b"], &[], None), Ambiguous(v) if v == ["a", "b"]));
    for (a, ok) in [(&["a"][..], true), (&["a", "b"], false)] {
        let f = scan(&[], a, a, None);
        assert!(matches!(f, Failed { id, sole, .. } if id == "a" && sole == ok));
    }
    let st = |l| scan(&[], l, &["b"], Some("a"));
    assert!(matches!(st(&["a", "b"]), Stale(Some((o, true))) if o == "a"));
    assert!(matches!(st(&["b"]), Stale(Some((o, false))) if o == "a"));
}
