use super::{
    cli::{Inputs, calling_terminal},
    control::{Error, Format, failure, report_failure, stdout_intact, write_stdout},
    generation::{
        Ask, DELEGATION_MARKER, GenerationRecord, InventoryInspection, LEGACY_PARENT, Namespace,
        ROUTE_MARKER, ResolutionPolicy, SHORT_PARENT, WorkspaceTarget, attach_generation,
        caller_generation, current_generation, delegated_elsewhere, delegated_generation,
        generation_running, preferred_window_generation, private_directory_exists,
        resolve_or_route_window_generation, resolve_workspace, routed_generation,
        running_generations, running_generations_until, stop_generation, stop_generations,
        valid_generation, window_cells, window_generation, window_json, workspace_runtime_exists,
    },
    platform::socket_path_fits,
    supervisor::{
        LaunchMode, LaunchOptions, SESSION_CLEANUP_TIMEOUT, base_runtime_directory,
        prepare_runtime, probe_supervisor, request_id, validate_private_directory,
        window_runtime_directory,
    },
    workspace::{
        failure_object, json_line, json_text, object, terminal_text, validate_initial_directory,
    },
};
use eon_workspace_protocol::v53::Failure;
use std::{
    collections::hash_map::RandomState,
    env,
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder},
    hash::BuildHasher,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use eon_workspace_protocol::ids;

pub(super) const WINDOW_RUNTIME: &str = "EON_WINDOW_RUNTIME_DIR";

/// The preferred window in the default namespace (EON-C23).
pub(super) const DEFAULT_WINDOW: &str = "w-default";
/// What `eon window ls --json` and `eon window stop --json` open (EON-C10, EON-C23).
pub(super) const WINDOWS_ROOT: &str = "{\"schema_version\":1,\"windows\":[";

/// `eon window stop ID --json` when ID's Stop failed before it reached a generation.
pub(super) fn stop_failed_reply(id: &str, error: &Failure) -> String {
    let results = [object! { error: failure_object(error) }];
    json_line(&object! { schema_version: 1, windows: [object! { window: id, results }] })
}
/// Why a command that needs the default window cannot reach it.
pub(super) const DEFAULT_NOT_RUNNING: &str =
    "the default Eon window is not running; run `eon` to open it";

pub(super) fn valid_window_id(id: &str) -> bool {
    ids::hex(id, 8)
}

fn windows_root(base: &Path) -> PathBuf {
    base.join("w")
}

/// An entry under `w/` by name, with its private root or why it is not a safe
/// Eon window.
type WindowDirectory = (String, Result<PathBuf, String>);

/// Each entry under `w/`, sorted by name.
fn window_entries(base: &Path) -> Result<Vec<WindowDirectory>, String> {
    if !private_directory_exists(base, "runtime directory")? {
        return Ok(Vec::new());
    }
    let parent = windows_root(base);
    if !private_directory_exists(&parent, "window directory")? {
        return Ok(Vec::new());
    }
    let mut windows = Vec::new();
    for entry in fs::read_dir(&parent)
        .map_err(|error| format!("cannot list {}: {error}", parent.display()))?
    {
        let entry = entry.map_err(|error| format!("cannot inspect Eon window: {error}"))?;
        let name = entry.file_name();
        let root = match name.to_str() {
            Some(id) if valid_window_id(id) => {
                validate_private_directory(&entry.path()).map(|_| entry.path())
            }
            Some(id) => Err(format!(
                "invalid Eon window ID {id:?} in {}",
                parent.display()
            )),
            None => Err("Eon window ID is not UTF-8".into()),
        };
        windows.push((name.to_string_lossy().into_owned(), root));
    }
    windows.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(windows)
}

/// The private directory of independent window `id`, if it exists.
fn window_root(base: &Path, id: &str) -> Result<Option<PathBuf>, String> {
    let parent = windows_root(base);
    let root = parent.join(id);
    Ok((private_directory_exists(base, "Eon runtime directory")?
        && private_directory_exists(&parent, "Eon windows directory")?
        && private_directory_exists(&root, "Eon window")?)
    .then_some(root))
}

/// A window that an EON-C23 window ID selects.
pub(super) enum Window {
    /// The preferred default-namespace generation, resolved once for this command.
    Default(String),
    /// Another window in the default namespace, by its exact generation.
    Other(String),
    Independent {
        id: String,
        root: PathBuf,
    },
}

/// A running window as `eon window ls` lists it.
struct Listed {
    id: String,
    short_id: String,
    root: PathBuf,
    record: GenerationRecord,
}

/// A namespace whose generations cannot be inspected: the default one, as
/// `default`, or an independent window by its entry's name.
struct Uninspectable {
    id: String,
    root: PathBuf,
    error: String,
}

impl Listed {
    /// Its `eon window ls --json` row: `default` marks the row that `default` selects.
    fn json(&self, labels: bool) -> String {
        let default = self.id == DEFAULT_WINDOW && valid_generation(&self.record.id);
        let lifetime = canonical_window_id(None, &self.record.id);
        let id = if default { &lifetime } else { &self.id };
        window_json(&self.record, id, &self.short_id, default, labels)
    }
}

/// The full public ID for a typed independent namespace or a default lifetime.
pub(super) fn canonical_window_id(window: Option<&str>, generation: &str) -> String {
    window.map_or_else(
        || {
            if valid_generation(generation) {
                format!("w-{generation}")
            } else {
                generation.to_owned()
            }
        },
        str::to_owned,
    )
}

/// The ID that selects default-namespace `generation` (EON-C23): `default` for the
/// preferred generation, else its JSON ID.
pub(super) fn default_namespace_id(generation: &str, preferred: &str) -> String {
    if generation == preferred {
        DEFAULT_WINDOW.into()
    } else {
        canonical_window_id(None, generation)
    }
}

/// Every running window, as `running_windows` orders it, with each
/// namespace that cannot be inspected in its place. With `remove_dead`, what
/// dead generations left is removed on the way.
fn window_listing(
    inputs: &Inputs,
    base: &Path,
    remove_dead: bool,
    inspection: InventoryInspection,
) -> Result<Vec<Result<Listed, Uninspectable>>, String> {
    let default = Namespace::standalone(base);
    let current = current_generation(inputs)?;
    let mut windows = Vec::new();
    let mut preferred = None;
    match running_generations_until(inputs, default, remove_dead, inspection) {
        Ok(records) => {
            preferred = preferred_window_generation(
                default,
                &current,
                &records
                    .iter()
                    .map(|record| record.id.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap_or(None)
            .filter(|id| valid_generation(id))
            .map(str::to_owned);
            windows.extend(records.into_iter().map(|record| {
                (
                    default_namespace_id(&record.id, preferred.as_deref().unwrap_or("")),
                    base.to_owned(),
                    Ok(record),
                )
            }));
        }
        Err(error) => windows.push((
            DEFAULT_WINDOW.into(),
            base.to_owned(),
            Err(format!(
                "cannot inspect Eon window {DEFAULT_WINDOW}: {error}"
            )),
        )),
    }
    for (id, root) in window_entries(base)? {
        let listed = if valid_window_id(&id) {
            format!("w-{id}")
        } else {
            id.clone()
        };
        let records = root
            .and_then(|root| {
                running_generations_until(
                    inputs,
                    Namespace { base, root: &root },
                    remove_dead,
                    inspection,
                )
                .map(|records| (root, records))
            })
            .map_err(|error| format!("cannot inspect Eon window {listed}: {error}"));
        match records {
            Ok((root, records)) => windows.extend(
                records
                    .into_iter()
                    .map(|record| (listed.clone(), root.clone(), Ok(record))),
            ),
            Err(error) => windows.push((listed, windows_root(base).join(&id), Err(error))),
        }
    }
    // Short IDs include uninspectable windows and the lifetime behind `w-default`.
    let preferred = preferred.as_deref().map(|id| canonical_window_id(None, id));
    let mut short = short_ids(
        &windows
            .iter()
            .map(|(id, ..)| id.as_str())
            .collect::<Vec<_>>(),
        preferred.as_deref(),
    )
    .into_iter();
    Ok(windows
        .into_iter()
        .map(|(id, root, record)| match (record, short.next()) {
            (Ok(record), short_id) => {
                let short_id = short_id.unwrap_or_default();
                Ok(Listed {
                    // A damaged entry shows its whole raw name.
                    short_id: if root == base && !valid_generation(&record.id) {
                        id.clone()
                    } else {
                        short_id
                    },
                    id,
                    root,
                    record,
                })
            }
            (Err(error), _) => Err(Uninspectable { id, root, error }),
        })
        .collect())
}

/// Every running window: the default namespace's, this build's first, then
/// each independent window's by ID (EON-C23).
fn running_windows(
    inputs: &Inputs,
    base: &Path,
    inspection: InventoryInspection,
) -> Result<Vec<Listed>, String> {
    window_listing(inputs, base, true, inspection)?
        .into_iter()
        .map(|found| found.map_err(|window| window.error))
        .collect()
}

/// The shortest unique prefix with at least four hex digits after its kind prefix.
/// Include the lifetime behind `w-default` in uniqueness checks and keep `w-default` whole.
fn short_ids(ids: &[&str], alias: Option<&str>) -> Vec<String> {
    ids.iter()
        .map(|id| {
            if *id == DEFAULT_WINDOW {
                return (*id).to_owned();
            }
            let min = if id.starts_with("w-g1-") { 9 } else { 6 };
            (min..=id.len())
                .filter_map(|length| id.get(..length))
                .find(|prefix| {
                    ids.iter()
                        .all(|other| other == id || !other.starts_with(prefix))
                        && alias.is_none_or(|alias| !alias.starts_with(prefix))
                })
                .unwrap_or(id)
                .to_owned()
        })
        .collect()
}

/// A typed window ID or a prefix with at least four hex digits (EON-C23).
pub(super) fn window_id_argument(value: &OsStr) -> Result<&str, Error> {
    let invalid = || {
        Error::usage(format!(
            "invalid window target {value:?}; expected w-HEX, w-g1-HEX, or w-default"
        ))
    };
    let value = value.to_str().ok_or_else(invalid)?;
    if value == DEFAULT_WINDOW {
        return Ok(value);
    }
    let (hex, max) = if let Some(body) = value.strip_prefix("w-g1-") {
        (body, 32)
    } else {
        (value.strip_prefix("w-").ok_or_else(invalid)?, 8)
    };
    if !(4..=max).contains(&hex.len()) || !ids::hex(hex, hex.len()) {
        return Err(invalid());
    }
    Ok(value)
}

#[derive(Debug, PartialEq)]
enum Match {
    One(usize),
    Several(Vec<usize>),
    None,
}

/// The listed windows `argument` selects: the one distinct ID it starts,
/// whole or in part. A window also answers to its `alias`, if any. No exact
/// ID wins over another window that `argument` also starts in the same kind.
fn match_id(argument: &str, ids: &[&str], aliases: &[Option<&str>]) -> Match {
    let matches: Vec<usize> = (0..ids.len())
        .filter(|index| {
            ids[*index].starts_with(argument)
                || aliases[*index].is_some_and(|alias| alias.starts_with(argument))
        })
        .collect();
    match matches.as_slice() {
        [] => Match::None,
        [first, rest @ ..] if rest.iter().all(|index| ids[*index] == ids[*first]) => {
            Match::One(*first)
        }
        _ => Match::Several(matches),
    }
}

/// The window a syntactically valid ID or prefix selects (EON-C23), with the
/// ID that people read for it: as `eon window ls` shows it (a window that is
/// not running, as typed).
/// `default` also answers to its generation's hex digits, the form that
/// durable text names it by.
fn select_window(
    inputs: &Inputs,
    base: &Path,
    argument: &str,
    inspection: InventoryInspection,
) -> Result<(Window, String), Failure> {
    // A default-namespace directory that names no generation keeps its raw
    // name as its ID; an argument that names or reaches one selects nothing,
    // and never another window. Only an entry named `default` could be
    // `default`, so it needs no listing.
    let unavailable = |error| failure("supervisor-unavailable", error);
    if let Some(generation) = argument
        .strip_prefix("w-")
        .filter(|id| valid_generation(id))
    {
        let parent = base.join(LEGACY_PARENT);
        for (path, description) in [
            (base, "runtime directory"),
            (parent.as_path(), "generation directory"),
        ] {
            if !private_directory_exists(path, description).map_err(unavailable)? {
                return Err(unknown_window(argument));
            }
        }
        for name in [argument, &generation[3..]] {
            match fs::symlink_metadata(parent.join(name)) {
                Ok(_) => return Err(damaged_window(argument, name)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(unavailable(error.to_string())),
            }
        }
        if !private_directory_exists(&parent.join(generation), "generation runtime directory")
            .map_err(unavailable)?
        {
            return Err(unknown_window(argument));
        }
        // Selection is complete; failed discovery only changes its displayed label.
        let listed = window_listing(inputs, base, false, inspection)
            .ok()
            .and_then(|entries| entries.into_iter().collect::<Result<Vec<_>, _>>().ok())
            .and_then(|windows| {
                windows
                    .into_iter()
                    .find(|window| window.root == base && window.record.id == generation)
            });
        let selected = if listed
            .as_ref()
            .is_some_and(|window| window.id == DEFAULT_WINDOW)
        {
            Window::Default(generation.to_owned())
        } else {
            Window::Other(generation.to_owned())
        };
        let shown = listed.map_or_else(|| argument.to_owned(), |window| window.short_id);
        return Ok((selected, shown));
    }
    if let Some(id) = ids::independent_window(argument) {
        let root = window_root(base, id)
            .map_err(unavailable)?
            .ok_or_else(|| unknown_window(argument))?;
        let shown = window_listing(inputs, base, false, inspection)
            .ok()
            .and_then(|entries| {
                entries
                    .into_iter()
                    .flatten()
                    .find(|window| window.root == root)
            })
            .map_or_else(|| argument.to_owned(), |window| window.short_id);
        return Ok((
            Window::Independent {
                id: id.to_owned(),
                root,
            },
            shown,
        ));
    }
    if argument == DEFAULT_WINDOW {
        let parent = base.join(LEGACY_PARENT);
        for name in ["default", DEFAULT_WINDOW] {
            let entry = parent.join(name);
            match fs::symlink_metadata(&entry) {
                Ok(_) => return Err(damaged_window(argument, name)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(unavailable(format!(
                        "cannot inspect {}: {error}",
                        entry.display()
                    )));
                }
            }
        }
        return Ok((
            Window::Default(default_generation(inputs, base, inspection)?),
            DEFAULT_WINDOW.into(),
        ));
    }
    let lifetime = argument.strip_prefix("w-g1-");
    if let Some(body) = lifetime {
        let inventory = super::generation::generation_inventory_until(
            Namespace::standalone(base),
            inspection.deadline,
        )
        .map_err(unavailable)?;
        if let Some(name) = inventory
            .bounded()
            .map_err(unavailable)?
            .iter()
            .filter_map(|(name, _)| name.to_str())
            .find(|name| !valid_generation(name) && (*name == argument || *name == body))
        {
            return Err(damaged_window(argument, name));
        }
    }
    // Prefix selection takes a read-only inventory so attach can still inspect retained identities.
    let listed: Vec<_> = window_listing(inputs, base, false, inspection)
        .map_err(unavailable)?
        .into_iter()
        .filter(|entry| {
            (entry
                .as_ref()
                .map_or_else(|bad| &bad.root, |good| &good.root)
                == base)
                == lifetime.is_some()
        })
        .collect();
    if lifetime.is_some()
        && let Some(bad) = listed.iter().find_map(|entry| entry.as_ref().err())
    {
        return Err(unavailable(bad.error.clone()));
    }
    let damaged = |window: &Listed| window.root == base && !valid_generation(&window.record.id);
    let ids: Vec<&str> = listed
        .iter()
        .map(|entry| match entry {
            Ok(window) => window.id.as_str(),
            Err(window)
                if window
                    .root
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(valid_window_id) =>
            {
                window.id.as_str()
            }
            Err(_) => "",
        })
        .collect();
    let aliases: Vec<_> = listed
        .iter()
        .map(|entry| {
            let window = entry.as_ref().ok()?;
            (window.root == base && window.id == DEFAULT_WINDOW)
                .then(|| canonical_window_id(None, &window.record.id))
        })
        .collect();
    let aliases = aliases.iter().map(|id| id.as_deref()).collect::<Vec<_>>();
    match match_id(argument, &ids, &aliases) {
        Match::One(index) => {
            let window = listed[index]
                .as_ref()
                .map_err(|window| unavailable(window.error.clone()))?;
            if listed
                .iter()
                .filter_map(|entry| entry.as_ref().ok())
                .any(|other| other.id == window.id && damaged(other))
            {
                return Err(damaged_window(argument, &window.id));
            }
            let selected = if window.root != base {
                Window::Independent {
                    id: window.id[2..].to_owned(),
                    root: window.root.clone(),
                }
            } else if window.id == DEFAULT_WINDOW {
                Window::Default(window.record.id.clone())
            } else {
                Window::Other(window.record.id.clone())
            };
            Ok((selected, window.short_id.clone()))
        }
        Match::Several(matches) => {
            let mut named: Vec<&str> = Vec::new();
            let mut windows = Vec::new();
            for index in matches {
                let id = ids[index];
                if !named.contains(&id) {
                    named.push(id);
                    windows.push(match &listed[index] {
                        Ok(window) => format!("{} ({})", window.short_id, window.record.label()),
                        Err(_) => id.to_owned(),
                    });
                }
            }
            Err(ambiguous_window(argument, &windows))
        }
        Match::None => Err(unknown_window(argument)),
    }
}

/// Routed commands keep the exact generation chosen before the hop.
pub(super) fn select_routed_window(
    inputs: &Inputs,
    base: &Path,
    argument: &str,
    inspection: InventoryInspection,
) -> Result<(Window, String), Failure> {
    if argument == DEFAULT_WINDOW
        && let Some(generation) = routed_generation(Namespace::standalone(base), None)?
    {
        return Ok((Window::Default(generation), DEFAULT_WINDOW.into()));
    }
    select_window(inputs, base, argument, inspection)
}

/// The same current-or-sole-running choice as an independent namespace.
fn default_generation(
    inputs: &Inputs,
    base: &Path,
    inspection: InventoryInspection,
) -> Result<String, Failure> {
    let unavailable = |detail| {
        failure(
            "supervisor-unavailable",
            format!("Eon window {DEFAULT_WINDOW}: {detail}"),
        )
    };
    let current = current_generation(inputs).map_err(unavailable)?;
    let default = Namespace::standalone(base);
    let records =
        running_generations_until(inputs, default, true, inspection).map_err(unavailable)?;
    if records.is_empty() {
        return Ok(current);
    }
    if let Some(damaged) = records.iter().find(|record| !valid_generation(&record.id)) {
        return Err(damaged_window(DEFAULT_WINDOW, &damaged.id));
    }
    if let Some(record) = records.iter().find(|record| record.state == "corrupt") {
        return Err(unavailable(record.detail.clone()));
    }
    let ids: Vec<_> = records.iter().map(|record| record.id.clone()).collect();
    if let Some(preferred) = preferred_window_generation(default, &current, &ids).unwrap_or(None) {
        return Ok(preferred.to_owned());
    }
    Err(cli_failure(
        "ambiguous-window",
        format!(
            "{DEFAULT_WINDOW} runs generations of {} Eon builds and none is this build's: {}; select one with `--window ID` or `eon window attach ID`",
            records.len(),
            records
                .iter()
                .map(|record| format!(
                    "{} ({})",
                    canonical_window_id(None, &record.id),
                    record.label()
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ))
}

/// Launch advice is valid only when no other window remains live.
pub(super) fn missing_default(
    inputs: &Inputs,
    base: &Path,
    inspection: InventoryInspection,
) -> Failure {
    match running_windows(inputs, base, inspection) {
        Ok(windows) => match windows.first() {
            None => failure("missing-supervisor", DEFAULT_NOT_RUNNING),
            Some(window) => failure(
                "missing-supervisor",
                format!(
                    "the default Eon window is not running; window {} remains; other running windows: {}; select it with `--window {}` or run `eon window ls`",
                    window.id,
                    windows.len() - 1,
                    window.id
                ),
            ),
        },
        Err(detail) => failure(
            "supervisor-unavailable",
            format!("cannot inspect running Eon windows: {detail}; run `eon window ls`"),
        ),
    }
}

fn unknown_window(argument: &str) -> Failure {
    failure(
        "unknown-window",
        format!(
            "no running Eon window has an ID that starts with {argument}; run `eon window ls` to list them"
        ),
    )
}

/// The failure for an argument that selects the damaged entry `name`.
fn damaged_window(argument: &str, name: &str) -> Failure {
    failure(
        "unknown-window",
        format!(
            "{argument} selects {name}, a damaged Eon generation directory that is not a window; run `eon window ls` to list them"
        ),
    )
}

/// The `ambiguous-window-id` failure naming every candidate.
fn ambiguous_window(argument: &str, windows: &[String]) -> Failure {
    cli_failure(
        "ambiguous-window-id",
        format!(
            "{argument} starts the IDs of {} Eon windows: {}; type more of the ID",
            windows.len(),
            windows.join(", ")
        ),
    )
}

/// A failure this CLI reports itself. It is not an EONW message, so it keeps
/// its whole detail past EONW's detail limit.
fn cli_failure(code: &str, detail: String) -> Failure {
    Failure {
        checkpoint: None,
        code: code.into(),
        detail,
    }
}

fn window_command(inputs: &Inputs, root: &Path) -> Result<Command, String> {
    let mut command = inputs.supervisor_command()?;
    command.env(WINDOW_RUNTIME, root);
    command.env_remove(DELEGATION_MARKER);
    command.env_remove(ROUTE_MARKER);
    Ok(command)
}

/// The failure for damaged entry `record`, which no Stop reaches, else none.
/// It names the whole raw name, escaped.
fn damaged_entry(record: &GenerationRecord) -> Option<Failure> {
    (!valid_generation(&record.id)).then(|| {
        cli_failure(
            "stop-unavailable",
            format!(
                "{} is a damaged Eon generation directory, not a window",
                record.id.escape_debug()
            ),
        )
    })
}

/// `eon quit` as `arguments`, which another EONW's build runs when it owns
/// the calling terminal (EON-C11, Routing).
pub(super) fn quit(inputs: &Inputs, json: bool, arguments: &[OsString]) -> Result<i32, Error> {
    let base = base_runtime_directory("eon");
    let caller = match calling_terminal() {
        Ok(caller) => caller,
        Err(error) => return Ok(report_failure(&error, json)?),
    };
    if caller.is_some() || env::var_os(ROUTE_MARKER).is_some() {
        let target = WorkspaceTarget {
            command: arguments.to_vec(),
            ..WorkspaceTarget::default()
        };
        let resolved = match resolve_workspace(inputs, target, caller.as_deref()) {
            Ok(resolved) => resolved,
            Err(error) => return Ok(report_failure(&error, json)?),
        };
        let root = window_runtime_directory(&base);
        let namespace = Namespace {
            base: &base,
            root: &root,
        };
        let id = canonical_window_id(namespace.window_id().as_deref(), &resolved.generation);
        // As `eon window ls` shows it, else in full.
        let window = window_listing(inputs, &base, true, InventoryInspection::workspace(None))
            .ok()
            .and_then(|windows| {
                windows
                    .into_iter()
                    .flatten()
                    .find(|window| window.root == root && window.record.id == resolved.generation)
            })
            .map_or(id, |window| window.short_id);
        let this_window = caller.is_some();
        return Ok(stop_generation(
            inputs,
            namespace,
            &resolved.generation,
            json,
            &Ask::Quit {
                caller,
                this_window,
                window: &window,
            },
            false,
        )?);
    }
    let windows = running_windows(inputs, &base, Default::default())?;
    if let Some(window) = windows
        .iter()
        .find(|window| window.record.mode.is_none() && valid_generation(&window.record.id))
    {
        let subject = format!("window {}", window.short_id);
        return Ok(report_failure(
            &window.record.unclassified_stop(
                Namespace {
                    base: &base,
                    root: &window.root,
                },
                &subject,
            ),
            json,
        )?);
    }
    match windows.as_slice() {
        [] => Ok(report_failure(
            &failure(
                "missing-supervisor",
                "no Eon window is running; run `eon` first",
            ),
            json,
        )?),
        [window] => Ok(match damaged_entry(&window.record) {
            Some(damaged) => report_failure(&damaged, json)?,
            None => stop_generation(
                inputs,
                Namespace {
                    base: &base,
                    root: &window.root,
                },
                &window.record.id,
                json,
                &Ask::Quit {
                    caller: None,
                    this_window: false,
                    window: &window.short_id,
                },
                true,
            )?,
        }),
        windows => {
            let mut detail = String::from("several Eon windows are running; select one to stop:\n");
            for window in windows {
                let record = &window.record;
                // A damaged entry's ID is its raw name.
                let id = window.short_id.escape_debug().to_string();
                let command = if !record.stop.available {
                    format!("cannot stop: {}", terminal_text(&record.stop.reason))
                } else if window.root != base && valid_generation(&record.id) {
                    format!("eon window stop {} --generation {}", window.id, record.id)
                } else {
                    format!("eon window stop {id}")
                };
                let terminals = record.terminal_count("unknown");
                detail.push_str(&format!(
                    "window {id} name={} state={} terminals={terminals}; {command}\n",
                    record.name.as_deref().map_or("-".into(), terminal_text),
                    record.state,
                ));
            }
            detail.push_str("or run `eon quit --all` to stop every window");
            if json {
                // This CLI inventory is not an EONW message; retain every candidate.
                Ok(report_failure(
                    &Failure {
                        checkpoint: None,
                        code: "ambiguous-window".into(),
                        detail,
                    },
                    true,
                )?)
            } else {
                // Damaged IDs are escaped above; preserve the inventory's rows.
                eprintln!("error ambiguous-window: {detail}");
                Ok(1)
            }
        }
    }
}

fn new_window_management_socket(root: &Path, generation: &str) -> PathBuf {
    root.join(SHORT_PARENT)
        .join(generation)
        .join("terminal-9999.sock.management")
}

pub(super) fn new_window(inputs: &Inputs, options: &LaunchOptions) -> Result<i32, String> {
    if let Some(directory) = &options.directory {
        validate_initial_directory(directory)?;
    }
    let generation = current_generation(inputs)?;
    let base = base_runtime_directory("eon");
    prepare_runtime(&base)?;
    let parent = windows_root(&base);
    prepare_runtime(&parent)?;
    let (id, root) = loop {
        let id = format!("{:08x}", RandomState::new().hash_one(request_id()) as u32);
        let root = parent.join(&id);
        if !socket_path_fits(&new_window_management_socket(&root, &generation)) {
            return Err(format!(
                "Eon runtime root {} is too long for independent terminal sockets",
                base.display()
            ));
        }
        match DirBuilder::new().mode(0o700).create(&root) {
            Ok(()) => break (id, root),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("cannot reserve Eon window {id}: {error}")),
        }
    };
    let log = root.join("launch.log");
    let stderr = crate::private_file::create(&log)?;
    let mut command = window_command(inputs, &root)?;
    command.arg("run");
    if let Some(directory) = &options.directory {
        command.arg("--dir").arg(directory);
    }
    if options.no_anima {
        command.arg("--no-anima");
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr);
    crate::platform::detach_session(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start Eon window {id}: {error}"))?;
    let deadline = Instant::now() + SESSION_CLEANUP_TIMEOUT.saturating_mul(4);
    loop {
        let ready = running_generations(
            inputs,
            Namespace {
                base: &base,
                root: &root,
            },
            false,
        )
        .ok()
        .and_then(|records| records.into_iter().find(|record| record.current()))
        .is_some_and(|record| {
            matches!(
                probe_supervisor(inputs, &record.runtime.join("eon.sock"), &record.id),
                Ok((LaunchMode::Workspace, _))
            )
        });
        if ready {
            write_stdout(format!("w-{id}\n"))?;
            return Ok(0);
        }
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("cannot observe Eon window {id}: {error}"))?
        {
            let detail = fs::read_to_string(&log).unwrap_or_default();
            return Err(format!(
                "Eon window {id} exited {status}: {}",
                detail.trim().chars().take(1000).collect::<String>()
            ));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Eon window {id} did not become ready; its process and log remain at {} for inspection",
                root.display()
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// `eon window attach [ID]`: presents the selected window, `default` when
/// no ID is given (EON-C23). A delegated attach presents only its marked
/// generation, in the selected window's namespace (EON-C11).
pub(super) fn attach_window(inputs: &Inputs, argument: Option<&OsStr>) -> Result<i32, Error> {
    let argument = argument.map(window_id_argument).transpose()?;
    let base = base_runtime_directory("eon");
    let inherited = window_runtime_directory(&base);
    let delegated = delegated_generation(
        inputs,
        Namespace {
            base: &base,
            root: &inherited,
        },
    )?;
    let inspection = InventoryInspection::workspace(None);
    let (window, shown) = match select_window(
        inputs,
        &base,
        argument.unwrap_or(DEFAULT_WINDOW),
        inspection,
    ) {
        Ok(selected) => selected,
        Err(failure) => return Ok(report_failure(&failure, false)?),
    };
    let default = Namespace::standalone(&base);
    match (window, delegated) {
        (Window::Default(selected) | Window::Other(selected), Some(generation))
            if selected == generation =>
        {
            attach_generation(inputs, default, Some(&generation), Some(&shown))
        }
        (Window::Independent { root, .. }, Some(generation)) => {
            let namespace = Namespace {
                base: &base,
                root: &root,
            };
            if !workspace_runtime_exists(namespace, &generation)? {
                return Err(delegated_elsewhere(&shown));
            }
            attach_generation(inputs, namespace, Some(&generation), Some(&shown))
        }
        (_, Some(_)) => Err(delegated_elsewhere(&shown)),
        (Window::Default(generation), None) => {
            if !generation_running(inputs, default, &generation)? {
                return Ok(report_failure(
                    &missing_default(inputs, &base, inspection),
                    false,
                )?);
            }
            attach_generation(inputs, default, Some(&generation), Some(&shown))
        }
        (Window::Other(generation), None) => {
            attach_generation(inputs, default, Some(&generation), Some(&shown))
        }
        (Window::Independent { id, root }, None) => {
            let namespace = Namespace {
                base: &base,
                root: &root,
            };
            let generation = window_generation(inputs, &format!("w-{id}"), namespace)?;
            attach_generation(inputs, namespace, Some(&generation), Some(&shown))
        }
    }
}

/// Reload uses the exact owner's build across EONW versions, before any mutation.
pub(super) fn reload_window(
    inputs: &Inputs,
    argument: &OsStr,
    json: bool,
    arguments: &[OsString],
) -> Result<i32, Error> {
    use super::control::{ControlResponse, EndpointFailureKind, send_action};
    use eon_workspace_protocol::v53::{Action, LifecycleResponse, WorkspaceAction};
    let target = WorkspaceTarget {
        window: Some(window_id_argument(argument)?.into()),
        command: arguments.to_vec(),
        deadline: None,
    };
    let resolved =
        match resolve_or_route_window_generation(inputs, target, None, ResolutionPolicy::Reload) {
            Ok(resolved) => resolved,
            Err(error) => return Ok(report_failure(&error, json)?),
        };
    let [eonw, orbs, orbf] = *inputs
        .presentation_protocols
        .as_ref()
        .map_err(Clone::clone)?;
    let venus = inputs
        .venus
        .to_str()
        .ok_or_else(|| Error::usage("Venus path is not UTF-8"))?
        .to_owned();
    let action = Action::Workspace(WorkspaceAction::ReloadPresentation {
        venus,
        eonw,
        orbs,
        orbf,
    });
    let response = match send_action(&resolved.socket, action) {
        Ok(response) => response,
        Err(error) => {
            let code = if error.kind == EndpointFailureKind::Dead {
                "stale-target"
            } else {
                "supervisor-unavailable"
            };
            return Ok(report_failure(&failure(code, error.detail), json)?);
        }
    };
    match response {
        ControlResponse::Lifecycle(LifecycleResponse::Runtime(runtime))
            if runtime.generation == resolved.generation =>
        {
            if json {
                write_stdout(json_line(&object! {
                    schema_version: 1, window: canonical_window_id(resolved.window.as_deref(), &resolved.generation),
                    generation: &runtime.generation, venus: &runtime.venus,
                    accepted: true, replaced: (), config_reloaded: (),
                }))?;
            } else {
                write_stdout(format!(
                    "Reload accepted for window {}; presenting Venus {}\n\
                     This reply does not confirm replacement or config rereading. Older supervisors may skip same-path reloads; those windows need a fresh window to reread config.\n",
                    terminal_text(&resolved.shown),
                    terminal_text(runtime.venus.as_deref().unwrap_or("unavailable"))
                ))?;
            }
            Ok(0)
        }
        ControlResponse::Lifecycle(LifecycleResponse::Failure(error)) => {
            Ok(report_failure(&error, json)?)
        }
        _ => Ok(report_failure(
            &failure("supervisor-unavailable", "wrong window or reload reply"),
            json,
        )?),
    }
}

fn generation_argument(value: &OsStr) -> Result<&str, Error> {
    value
        .to_str()
        .filter(|value| valid_generation(value))
        .ok_or_else(|| {
            Error::usage(format!(
                "invalid generation {value:?}; expected g1- followed by 32 lowercase hex digits"
            ))
        })
}

/// `eon window stop ID [--generation GEN]`: Stop of the selected window's
/// running generations, or only `generation` when given, asking first in human
/// mode (EON-C23).
pub(super) fn stop_window(
    inputs: &Inputs,
    argument: &OsStr,
    generation: Option<&OsStr>,
    json: bool,
) -> Result<i32, Error> {
    let argument = window_id_argument(argument)?;
    let requested = generation.map(generation_argument).transpose()?;
    let base = base_runtime_directory("eon");
    let inspection = InventoryInspection::workspace(None);
    let (window, shown) = match select_window(inputs, &base, argument, inspection) {
        Ok(selected) => selected,
        Err(error) if argument == DEFAULT_WINDOW && error.code == "supervisor-unavailable" => {
            let error = failure("stop-failed", error.detail);
            if json {
                write_stdout(stop_failed_reply(DEFAULT_WINDOW, &error))?;
                return Ok(1);
            }
            return Ok(report_failure(&error, false)?);
        }
        Err(failure) => return Ok(report_failure(&failure, json)?),
    };
    // `default` and another build's window each name one generation, which
    // is stopped without listing its namespace. `--generation` narrows an
    // independent window to that exact lifetime as well.
    let (id, root, exact, mismatched) = match window {
        Window::Default(selected) => {
            let mismatched = requested.is_some_and(|generation| generation != selected);
            (
                DEFAULT_WINDOW.to_owned(),
                base.clone(),
                Some(selected),
                mismatched,
            )
        }
        Window::Other(selected) => {
            let mismatched = requested.is_some_and(|generation| generation != selected);
            (
                canonical_window_id(None, &selected),
                base.clone(),
                Some(selected),
                mismatched,
            )
        }
        Window::Independent { id, root } => {
            (format!("w-{id}"), root, requested.map(str::to_owned), false)
        }
    };
    // Scripts keep full IDs; people read the IDs `eon window ls` shows.
    let label: &str = if json { &id } else { &shown };
    let ask = Ask::StopWindow(label);
    let implicit = argument == DEFAULT_WINDOW;
    let stop = || -> Result<i32, String> {
        let namespace = Namespace {
            base: &base,
            root: &root,
        };
        let Some(generation) = &exact else {
            return stop_generations(inputs, namespace, json, &ask, implicit);
        };
        // Inspected before the array opens, so a failure is reported in its
        // place. Run safety and inventory checks before reporting a generation
        // mismatch (EON-C23). An unbound window that has ended stops nothing; a
        // generation-bound request refuses when that lifetime is not running.
        let running = generation_running(inputs, namespace, generation)? && !mismatched;
        if json {
            write_stdout("[")?;
        }
        let json = Format::item(json);
        let status = if running {
            stop_generation(inputs, namespace, generation, json, &ask, implicit).or_else(
                |error| {
                    let error = stdout_intact(error)?;
                    report_failure(
                        &failure("stop-failed", format!("window {label}: {error}")),
                        json,
                    )
                },
            )?
        } else if let Some(requested) = requested {
            report_failure(
                &failure(
                    "unknown-generation",
                    format!("window {label} does not run generation {requested}"),
                ),
                json,
            )?
        } else {
            0
        };
        if json == Format::Item {
            write_stdout("]")?;
        }
        Ok(status)
    };
    if !json {
        return Ok(stop()?);
    }
    write_stdout(format!(
        "{WINDOWS_ROOT}{{\"window\":{},\"results\":",
        json_text(&id)
    ))?;
    // A namespace that cannot be listed still completes the result array.
    let status = match stop() {
        Ok(status) => status,
        Err(error) => {
            let error = failure("stop-failed", stdout_intact(error)?);
            write_stdout(json_text(&[object! { error: failure_object(&error) }]))?;
            1
        }
    };
    write_stdout("}]}\n")?;
    Ok(status)
}

/// The windows a bulk Stop selects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Bulk {
    /// `eon window stop previous`: those another Eon build started.
    Previous,
    /// `eon window stop all`: every window.
    All,
    /// `eon quit --all`: every window, asking as `eon quit` does.
    Quit,
}

/// The caller's own window: the namespace and generation whose supervisor
/// validates the calling terminal, whichever build started it. Outside Eon it
/// is `default`. A caller whose window cannot be identified is refused: a
/// guess could stop it before the windows after it.
fn own_window(inputs: &Inputs, base: &Path) -> Result<(PathBuf, Option<String>), Failure> {
    let refused = |detail: String| {
        cli_failure(
            "unknown-caller",
            format!(
                "cannot identify the calling terminal's Eon window, so no Stop was sent: {detail}"
            ),
        )
    };
    match calling_terminal() {
        Ok(None) => Ok((base.to_owned(), None)),
        Ok(Some(caller)) => {
            let root = window_runtime_directory(base);
            let current = current_generation(inputs).map_err(refused)?;
            let generation = caller_generation(Namespace { base, root: &root }, &current, &caller)
                .map_err(refused)?;
            Ok((root, Some(generation)))
        }
        Err(error) => Err(error),
    }
}

/// Generation `generation` of the window at `root`, else that window's one
/// running generation, as one `eon window ls --json` object without its labels
/// (window name, busy terminals' names), or none when it is not running. It
/// asks supervisors only what `eon window ls` does, without a caller, and
/// removes nothing a dead generation left: `eon report` changes no runtime
/// state (EON-C1).
pub(super) fn listed_window(
    inputs: &Inputs,
    namespace: Namespace<'_>,
    generation: Option<&str>,
    caller: Option<&str>,
) -> Result<Option<super::report::ListedWindow>, String> {
    let windows = window_listing(inputs, namespace.base, false, Default::default())?
        .into_iter()
        .filter_map(|entry| match entry {
            Ok(window) if window.root == namespace.root => Some(Ok(window)),
            Err(window) if window.root == namespace.root => Some(Err(window.error)),
            _ => None,
        })
        .collect::<Result<Vec<_>, _>>()?;
    let ids = windows
        .iter()
        .map(|window| window.record.id.clone())
        .collect::<Vec<_>>();
    let selected = match generation {
        Some(id) => Some(id),
        None => preferred_window_generation(namespace, &current_generation(inputs)?, &ids)?,
    };
    let window = windows
        .iter()
        .find(|window| Some(window.record.id.as_str()) == selected)
        .or(match (generation, windows.as_slice()) {
            (None, [only]) => Some(only),
            _ => None,
        });
    Ok(window.map(|window| super::report::ListedWindow {
        generation: window.record.id.clone(),
        caller_build: caller
            .and_then(|caller| window.record.caller_build(caller))
            .map(str::to_owned),
        json: window.json(false),
    }))
}

/// `eon window stop previous|all` and `eon quit --all`: the validated Stop of
/// each selected running window, each window's generations in turn and the
/// caller's own window last (EON-C23). A namespace that cannot be inspected
/// and a damaged entry are reported and never sent a Stop. Human mode asks as
/// `Ask::StopWindow`, or as `Ask::Quit` with the calling terminal; `--json`
/// prints one result object per window.
pub(super) fn stop_windows(inputs: &Inputs, bulk: Bulk, json: bool) -> Result<i32, Error> {
    let base = base_runtime_directory("eon");
    let (own_root, own_generation) = match own_window(inputs, &base) {
        Ok(own) => own,
        Err(failure) => return Ok(report_failure(&failure, json)?),
    };
    // As with `--json`, a caller that names no terminal excludes nothing.
    let caller = (bulk == Bulk::Quit)
        .then(|| calling_terminal().ok().flatten())
        .flatten();
    /// One window to stop: a run of listed entries with the same ID and
    /// namespace.
    struct Target {
        id: String,
        short_id: String,
        root: PathBuf,
        records: Result<Vec<GenerationRecord>, String>,
    }
    let mut windows: Vec<Target> = Vec::new();
    for found in window_listing(inputs, &base, true, Default::default())? {
        match found {
            Ok(window) => {
                if bulk == Bulk::Previous && window.record.mode.is_some() && window.record.current()
                {
                    continue;
                }
                if let Some(Target {
                    id,
                    root,
                    records: Ok(records),
                    ..
                }) = windows.last_mut()
                    && *id == window.id
                    && *root == window.root
                {
                    records.push(window.record);
                    continue;
                }
                windows.push(Target {
                    id: window.id,
                    short_id: window.short_id,
                    root: window.root,
                    records: Ok(vec![window.record]),
                });
            }
            Err(Uninspectable { id, root, error }) => windows.push(Target {
                short_id: id.clone(),
                id,
                root,
                records: Err(error),
            }),
        }
    }
    // The caller's own window last.
    windows.sort_by_key(|window| {
        window.root == own_root
            && window.records.as_ref().is_ok_and(|records| {
                own_generation
                    .as_ref()
                    .map_or(window.id == DEFAULT_WINDOW, |own_generation| {
                        records.iter().any(|record| record.id == *own_generation)
                    })
            })
    });
    if json {
        write_stdout(WINDOWS_ROOT)?;
    }
    let mut status = 0;
    for (
        index,
        Target {
            id,
            short_id,
            root,
            records,
        },
    ) in windows.iter().enumerate()
    {
        if json {
            write_stdout(format!(
                "{}{{\"window\":{},\"results\":[",
                if index == 0 { "" } else { "," },
                json_text(id)
            ))?;
        }
        // Scripts keep full IDs; people read the IDs `eon window ls` shows.
        let shown = if json { id } else { short_id };
        let ask = if bulk == Bulk::Quit {
            Ask::Quit {
                caller: caller.clone(),
                this_window: false,
                window: shown,
            }
        } else {
            Ask::StopWindow(shown)
        };
        let item = Format::item(json);
        let codes = match records {
            Err(error) => vec![report_failure(
                &cli_failure("stop-failed", error.clone()),
                item,
            )?],
            Ok(records) => {
                let mut codes = Vec::new();
                for (position, record) in records.iter().enumerate() {
                    if json && position != 0 {
                        write_stdout(",")?;
                    }
                    codes.push(match damaged_entry(record) {
                        Some(damaged) => report_failure(&damaged, item)?,
                        None => match stop_generation(
                            inputs,
                            Namespace { base: &base, root },
                            &record.id,
                            item,
                            &ask,
                            true,
                        ) {
                            Ok(code) => code,
                            Err(error) => report_failure(
                                &failure(
                                    "stop-failed",
                                    format!("window {shown}: {}", stdout_intact(error)?),
                                ),
                                item,
                            )?,
                        },
                    });
                }
                codes
            }
        };
        status = codes.into_iter().fold(status, i32::max);
        if json {
            write_stdout("]}")?;
        }
    }
    if json {
        write_stdout("]}\n")?;
    }
    Ok(status)
}

/// `eon window ls [--json]` (EON-C23).
pub(super) fn list_windows(inputs: &Inputs, json: bool) -> Result<i32, String> {
    let base = base_runtime_directory("eon");
    let mut windows = Vec::new();
    let mut status = 0;
    for entry in window_listing(inputs, &base, true, Default::default())? {
        match entry {
            Ok(window) => windows.push(window),
            Err(window) => {
                eprintln!("{}", window.error);
                status = 1;
            }
        }
    }
    if json {
        let windows: Vec<String> = windows.iter().map(|window| window.json(true)).collect();
        write_stdout(format!("{WINDOWS_ROOT}{}]}}\n", windows.join(",")))?;
        return Ok(status);
    }
    if windows.is_empty() {
        if status == 0 {
            write_stdout("no running Eon windows\n")?;
        }
        return Ok(status);
    }
    let components = inputs.component_report()?;
    let mut rows = vec![
        [
            "ID",
            "NAME",
            "VERSION",
            "STARTED",
            "TERMINALS",
            "COMPATIBLE",
        ]
        .map(String::from),
    ];
    for window in &windows {
        let [name, version, started, terminals, compatible] =
            window_cells(&window.record, components);
        rows.push([
            // A damaged generation directory keeps its raw name as its ID.
            window.short_id.escape_debug().to_string(),
            name,
            version,
            started,
            terminals,
            compatible,
        ]);
    }
    let mut widths = [0; 6];
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut output = String::new();
    for row in &rows {
        let last = row.len() - 1;
        for (column, cell) in row.iter().enumerate() {
            output.push_str(cell);
            if column != last {
                let padding = widths[column] - cell.chars().count() + 2;
                output.extend(std::iter::repeat_n(' ', padding));
            }
        }
        output.push('\n');
    }
    for window in windows
        .iter()
        .filter(|window| !window.record.stop.available)
    {
        output.push_str(&format!(
            "{} cannot stop: {}\n",
            window.short_id.escape_debug(),
            terminal_text(&window.record.stop.reason)
        ));
    }
    write_stdout(output)?;
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::{Match, ambiguous_window, match_id, short_ids, window_id_argument};
    use std::ffi::OsStr;

    #[test]
    fn default_independent_socket_budgets_cover_large_uids() {
        use crate::platform::{SOCKET_PATH_BYTES, fallback_runtime_directory_at};
        use std::path::Path;

        let lifetime = "g1-0123456789abcdef0123456789abcdef";
        for (uid, expected) in [(501, 91), (30001, 93), (100000, 94), (u32::MAX, 98)] {
            let root = fallback_runtime_directory_at(Path::new("/tmp"), "eon", uid);
            let management =
                super::new_window_management_socket(&root.join("w/abcdef01"), lifetime);
            let canonical =
                Path::new("/private").join(management.parent().unwrap().strip_prefix("/").unwrap());
            let editor = crate::editor::socket_path(&canonical.join("terminal-9999.sock"));
            assert_eq!(management.as_os_str().len(), expected, "UID {uid}");
            assert_eq!(editor.as_os_str().len(), expected, "UID {uid}");
            assert!(expected <= 103);
            let old = management.to_str().unwrap().replace("/g/", "/generations/");
            assert_eq!(old.len(), expected + 10);
            assert_eq!(old.len() <= 103, uid <= 30_001);
            let xdg = Path::new("/run/user").join(uid.to_string()).join("eon");
            let socket = super::new_window_management_socket(&xdg.join("w/abcdef01"), lifetime);
            assert_eq!(socket.as_os_str().len(), expected + 5);
        }
        let root = crate::test_support::TempDir::private();
        let lookalike = root.join("w/abcdef01");
        assert_eq!(
            super::Namespace::standalone(&lookalike).parent().unwrap(),
            lookalike.join("generations")
        );
        crate::supervisor::prepare_runtime(&lookalike.join("g")).unwrap();
        assert!(super::Namespace::standalone(&lookalike).parent().is_err());
        for length in [SOCKET_PATH_BYTES, SOCKET_PATH_BYTES + 1] {
            let path = Path::new("/").join("r".repeat(length - 1));
            assert_eq!(super::socket_path_fits(&path), length == SOCKET_PATH_BYTES);
        }
        #[cfg(target_os = "linux")]
        for (uid, legacy_fits) in [(9999, true), (10000, false)] {
            let window = Path::new("/run/user")
                .join(uid.to_string())
                .join("eon/w/abcdef01");
            let current = super::new_window_management_socket(&window, lifetime);
            let legacy = window
                .join("generations")
                .join(lifetime)
                .join(current.file_name().unwrap());
            assert!(super::socket_path_fits(&current));
            assert_eq!(super::socket_path_fits(&legacy), legacy_fits);
        }
    }

    #[test]
    fn full_lifetime_selection_survives_an_expired_inventory_deadline() {
        use std::{fs, os::unix::fs::PermissionsExt, process::Command, time::Instant};
        const G: &str = "g1-11111111111111111111111111111111";
        if std::env::var_os("EON_TEST_EXACT_SELECTION").is_some() {
            let inputs = crate::fixtures::inputs();
            let base = crate::supervisor::base_runtime_directory("eon");
            let select = |id| {
                let inspection = super::InventoryInspection::workspace(Some(Instant::now()));
                super::select_window(&inputs, &base, id, inspection)
            };
            let full = format!("w-{G}");
            let (window, shown) = select(&full).unwrap();
            assert!(matches!(window, super::Window::Other(id) if id == G));
            assert_eq!(shown, full);
            assert!(select("w-g1-1111").is_err());
            let generations = base.join("generations");
            let target = generations.join(G);
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(select(&full).is_err());
            fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
            fs::create_dir(generations.join(&G[3..])).unwrap();
            assert_eq!(select(&full).err().unwrap().code, "unknown-window");
            fs::remove_dir(generations.join(&G[3..])).unwrap();
            fs::set_permissions(&generations, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(select(&full).is_err());
            return;
        }
        let root = crate::test_support::TempDir::private();
        for path in [
            root.clone(),
            root.join("generations"),
            root.join("generations").join(G),
        ] {
            crate::supervisor::prepare_runtime(&path).unwrap();
        }
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "windows::tests::full_lifetime_selection_survives_an_expired_inventory_deadline",
                "--nocapture",
            ])
            .env("EON_RUNTIME_DIR", &root)
            .env("EON_TEST_EXACT_SELECTION", "1")
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }

    #[test]
    fn short_ids_are_the_shortest_unique_prefixes_of_at_least_four() {
        let lifetime = format!("w-g1-abcd1234{}", "f".repeat(24));
        let ids = ["w-default", "w-abcd1234", "w-abcd9999", lifetime.as_str()];
        assert_eq!(
            short_ids(&ids, None),
            ["w-default", "w-abcd1", "w-abcd9", "w-g1-abcd"]
        );
        let alias = format!("w-g1-abcd0000{}", "0".repeat(24));
        assert_eq!(
            short_ids(&ids, Some(&alias)),
            ["w-default", "w-abcd1", "w-abcd9", "w-g1-abcd1"]
        );
    }

    #[test]
    fn typed_window_selectors_disambiguate_namespace_and_lifetime() {
        let full = "w-g1-0123456789abcdef0123456789abcdef";
        for valid in ["w-default", "w-0a1b", "w-0a1b2c3d", "w-g1-0a1b", full] {
            assert_eq!(
                window_id_argument(OsStr::new(valid)).map_err(|error| error.message),
                Ok(valid)
            );
        }
        let long = format!("{full}0");
        for invalid in [
            "",
            "abc",
            "def",
            "ABCD",
            "bad/id",
            "default",
            "0a1b2c3d",
            "w-defau",
            "w-012345678",
            "g1-0123456789abcdef0123456789abcdef",
            &long,
        ] {
            assert_eq!(
                window_id_argument(OsStr::new(invalid)).unwrap_err().status,
                2,
                "{invalid:?}"
            );
        }
        assert!(
            window_id_argument(OsStr::new("abc"))
                .unwrap_err()
                .message
                .contains("expected w-HEX")
        );
        assert!(
            window_id_argument(OsStr::new("bad/id"))
                .unwrap_err()
                .message
                .contains("invalid window target")
        );
    }

    /// Catches EONW's 1,024-byte detail limit dropping candidates or the advice.
    #[test]
    fn ambiguity_names_every_candidate_past_the_detail_limit() {
        let name = "n".repeat(64);
        let windows: Vec<String> = (0..20)
            .map(|index| format!("abcd{index:02} ({name}, Eon 0.1.18)"))
            .collect();
        let failure = ambiguous_window("abcd", &windows);
        assert!(failure.detail.len() > 1024, "{}", failure.detail.len());
        assert_eq!(failure.code, "ambiguous-window-id");
        for window in &windows {
            assert!(failure.detail.contains(window.as_str()), "{window}");
        }
        assert!(failure.detail.ends_with("; type more of the ID"));
    }

    #[test]
    fn ids_and_prefixes_must_select_exactly_one_window() {
        let own = format!("w-g1-1a2b3c4d{}", "0".repeat(24));
        let ids = ["w-default", "w-1a2b3c4d", "w-1a2b9999", "w-1a2b9999"];
        let aliases = [Some(own.as_str()), None, None, None];
        assert_eq!(match_id("w-default", &ids, &aliases), Match::One(0));
        assert_eq!(match_id("w-g1-1a2b", &ids, &aliases), Match::One(0));
        assert_eq!(match_id(&own, &ids, &aliases), Match::One(0));
        assert_eq!(match_id("w-1a2b3c4d", &ids, &aliases), Match::One(1));
        assert_eq!(
            match_id("w-1a2b", &ids, &aliases),
            Match::Several(vec![1, 2, 3])
        );
        assert_eq!(match_id("w-1a2b9", &ids, &aliases), Match::One(2));
        assert_eq!(match_id("w-ffff", &ids, &aliases), Match::None);
    }
}
