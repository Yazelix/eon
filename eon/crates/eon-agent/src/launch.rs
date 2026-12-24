use crate::command::{self, Part};
use crate::config::{Backend, Config, Level, Role};
use crate::projects::{self, Selected};
use crate::readings::QuotaMode;
use crate::slots::private::Access;
use crate::{admissions, catalog, decision, readings, wait};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Failure = (u8, String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub role: Role,
    pub level: Level,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub only: Option<String>,
    pub dry_run: bool,
    pub json: bool,
    pub popup: bool,
    pub pane: bool,
    pub prompt_file: PathBuf,
    pub cwd: Option<PathBuf>,
    pub project: Option<String>,
    pub tab: Option<String>,
    pub name: Option<String>,
    pub bead: Option<String>,
    pub add_dirs: Vec<PathBuf>,
    /// `--wait DURATION`; `None` makes one admission attempt.
    pub wait: Option<wait::Wait>,
    pub pane_outcome: Option<PathBuf>,
    pub pane_config: Option<PathBuf>,
    pub pane_base: Option<PathBuf>,
}

fn default_options() -> Options {
    Options {
        role: Role::Implement,
        level: Level::High,
        model: None,
        effort: None,
        only: None,
        dry_run: false,
        json: false,
        popup: false,
        pane: false,
        prompt_file: PathBuf::new(),
        cwd: None,
        project: None,
        tab: None,
        name: None,
        bead: None,
        add_dirs: Vec::new(),
        wait: None,
        pane_outcome: None,
        pane_config: None,
        pane_base: None,
    }
}

pub fn parse(args: &[String]) -> Result<Options, Failure> {
    let bad = |m: &str| (2, m.to_string());
    let req = |ok: bool, m: &str| ok.then_some(()).ok_or_else(|| bad(m));
    let mut o = default_options();
    let (mut i, mut role_or_level, mut brief) = (0, false, None::<PathBuf>);
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--role" | "--level" | "--model" | "--effort" | "--only" | "--project" | "--tab"
            | "--name" | "--bead" | "--add-dir" | "--wait" | "--brief" | "--cwd"
            | "--_pane-outcome" | "--_pane-config" | "--_pane-base" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| bad("option needs a value"))?;
                match arg.as_str() {
                    "--role" => {
                        role_or_level = true;
                        o.role = Role::parse(v).ok_or_else(|| bad("bad --role"))?;
                    }
                    "--level" => {
                        role_or_level = true;
                        o.level = match v.as_str() {
                            "medium" => Level::Medium,
                            "high" => Level::High,
                            _ => return Err(bad("bad --level")),
                        };
                    }
                    "--model" => o.model = Some(v.clone()),
                    "--effort" => o.effort = Some(v.clone()),
                    "--project" => o.project = Some(v.clone()),
                    "--tab" => {
                        req(o.tab.is_none(), "launch takes --tab at most once")?;
                        o.tab = Some(v.clone());
                    }
                    "--name" => {
                        req(command::valid_name(v), command::BAD_NAME)?;
                        o.name = Some(v.clone());
                    }
                    "--bead" => {
                        req(command::valid_pane_tag(v), command::BAD_BEAD)?;
                        o.bead = Some(v.clone());
                    }
                    "--add-dir" => o.add_dirs.push(PathBuf::from(v)),
                    "--wait" => o.wait = Some(wait::parse(v)?),
                    "--brief" => {
                        req(brief.is_none(), "launch takes --brief at most once")?;
                        brief = Some(PathBuf::from(v));
                    }
                    "--cwd" => o.cwd = Some(PathBuf::from(v)),
                    f @ ("--_pane-outcome" | "--_pane-config" | "--_pane-base") => {
                        let p = PathBuf::from(v);
                        req(
                            p.is_absolute(),
                            "internal pane option needs an absolute path",
                        )?;
                        match f {
                            "--_pane-outcome" => o.pane_outcome = Some(p),
                            "--_pane-config" => o.pane_config = Some(p),
                            _ => o.pane_base = Some(p),
                        }
                    }
                    _ => o.only = Some(v.clone()),
                }
            }
            "--dry-run" => o.dry_run = true,
            "--json" => o.json = true,
            "--popup" if !o.popup => o.popup = true,
            "--pane" if !o.pane => o.pane = true,
            "--" => {
                i += 1;
                break;
            }
            s if s.starts_with('-') => return Err(bad("unknown launch option")),
            _ => break,
        }
        i += 1;
    }
    let hidden = o.pane_outcome.is_some() || o.pane_config.is_some() || o.pane_base.is_some();
    req(
        !(o.json && (o.popup || o.dry_run)),
        "launch --json takes neither --popup nor --dry-run",
    )?;
    req(o.bead.is_none() || o.pane, "launch --bead requires --pane")?;
    req(o.tab.is_none() || o.pane, "launch --tab requires --pane")?;
    if o.popup {
        let mut ok_pop = default_options();
        (ok_pop.popup, ok_pop.only, ok_pop.dry_run) = (true, o.only.clone(), o.dry_run);
        let ok = args.len() == i && !role_or_level && brief.is_none() && o == ok_pop;
        req(ok, "--popup takes only --only and --dry-run")?;
    } else {
        if o.pane {
            req(
                !(o.dry_run || hidden),
                "launch --pane takes no --dry-run or internal flags",
            )?;
            req(o.name.is_some(), "launch --pane requires --name")?;
            let short = o.name.as_deref().is_none_or(|n| n.chars().count() <= 24);
            req(short, "launch --pane --name must be at most 24 characters")?;
        } else {
            req(
                !(hidden && o.dry_run),
                "internal pane options refuse --dry-run",
            )?;
        }
        req(
            o.model.is_some() == o.effort.is_some(),
            "launch --model and --effort must be given together",
        )?;
        o.prompt_file = match (brief, &args[i..]) {
            (Some(file), []) => file,
            (None, [file]) => PathBuf::from(file),
            (Some(_), [..]) => return Err(bad("launch takes --brief or a prompt file, not both")),
            _ => return Err(bad("launch needs exactly one prompt file")),
        };
    }
    Ok(o)
}

pub fn ensure_parent(path: &Path) -> std::io::Result<&Path> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)?;
    Ok(parent)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = ensure_parent(path)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    match fs::metadata(path) {
        Ok(metadata) => temp.as_file().set_permissions(metadata.permissions())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    File::open(parent)?.sync_all()
}

pub fn trust_folder(path: &Path, cwd: &Path) -> Result<(), String> {
    let mut json: serde_json::Value = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "invalid trusted settings JSON")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(e.to_string()),
    };
    let object = json
        .as_object_mut()
        .ok_or("trusted settings must be a JSON object")?;
    let trusted = object
        .entry("trustedWorkspaces")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .ok_or("trustedWorkspaces must be an array")?;
    if trusted.iter().any(|v| v.as_str().is_none()) {
        return Err("trustedWorkspaces entries must be strings".into());
    }
    let folder = cwd.to_str().ok_or("working directory must be UTF-8")?;
    if !trusted.iter().any(|v| v.as_str() == Some(folder)) {
        trusted.push(folder.into());
        let mut bytes = serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        atomic_write(path, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn shell_quote(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-/.=:".contains(c))
    {
        text.into()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// A shell line for dry runs: the prompt is shown as `"$(cat FILE)"`, never its content.
fn display(backend: &Backend, parts: &[Part], prompt_file: &str) -> String {
    let mut args = Vec::new();
    if !backend.env.is_empty() || !backend.unset_env.is_empty() {
        args.push("env".into());
        for key in &backend.unset_env {
            args.extend(["-u".into(), shell_quote(key)]);
        }
        for (key, value) in &backend.env {
            args.push(shell_quote(&format!("{key}={value}")));
        }
    }
    for part in parts {
        args.push(match part {
            Part::Prompt => format!("\"$(cat {})\"", shell_quote(prompt_file)),
            Part::Text(arg) => shell_quote(arg),
        });
    }
    args.join(" ")
}

/// What a decision record says about the request.
pub struct Entry<'a> {
    pub role: Role,
    pub level: Option<Level>,
    pub cwd: &'a Path,
    /// The selected project, when there is one.
    pub project: Option<&'a str>,
}

pub fn log(
    config: &Config,
    entry: &Entry<'_>,
    readings: &[decision::Reading],
    pick: Option<&decision::Pick>,
    hold: Option<&str>,
) -> Result<(), Failure> {
    let Entry {
        role,
        level,
        cwd,
        project,
    } = *entry;
    ensure_parent(&config.log_file).map_err(io_failure)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&config.log_file)
        .map_err(io_failure)?;
    let mut entry = serde_json::json!({
        "time": SystemTime::now().duration_since(UNIX_EPOCH).map_err(io_failure)?.as_secs(),
        "folder": cwd, "role": role, "level": level,
        "pick": pick.map(|p| &config.backends[p.index].name),
        "decision": match pick { Some(p) if p.fallback => "FALLBACK", Some(_) => "pick", None => "REFUSAL" },
        "readings": config.backends.iter().zip(readings).map(|(b,r)| serde_json::json!({"backend": b.name, "reading": r, "availability": decision::availability(b,r,role).err()})).collect::<Vec<_>>()
    });
    if let Some(project) = project {
        entry["project"] = project.into();
    }
    if let Some(hold) = hold {
        entry["hold"] = hold.into();
    }
    let mut line = serde_json::to_vec(&entry).map_err(io_failure)?;
    line.push(b'\n');
    file.write_all(&line).map_err(io_failure)?;
    file.sync_data().map_err(io_failure)
}

pub fn io_failure(error: impl std::fmt::Display) -> Failure {
    (1, error.to_string())
}

/// Serializes rota's backend selection; the descriptor closes on exec. `block` waits for the
/// lock; otherwise a busy lock is a hold.
pub fn lock(config: &Config, block: bool, program: &str) -> Result<File, Failure> {
    let mut lock_path = config.state_file.as_os_str().to_os_string();
    lock_path.push(".lock");
    let lock = crate::slots::private::lockfile(Path::new(&lock_path), Access::Create, true)
        .map_err(io_failure)?
        .ok_or_else(|| io_failure("backend lock disappeared"))?;
    let wait = (!block).then_some(std::time::Duration::ZERO);
    if !crate::slots::private::lock(&lock, wait).map_err(io_failure)? {
        let busy = format!("another {program} command is selecting a backend");
        return Err((wait::HOLD, busy));
    }
    Ok(lock)
}

/// Spends the admitted reading's observation on its account, for a backend that sets limits.
/// A failed write refuses the admission before anything runs.
pub fn record_admission(
    ledger: &mut admissions::Ledger,
    backend: &Backend,
    role: Role,
    reading: &decision::Reading,
) -> Result<(), Failure> {
    if role == Role::Lead || !backend.limited() {
        return Ok(());
    }
    // A limited backend admits only a timed reading; refuse rather than record nothing.
    let observed_at = reading
        .source
        .as_ref()
        .and_then(|source| source.observed_at_ms)
        .ok_or_else(|| (1, format!("{}: admitted without observed_at", backend.name)))?;
    ledger.record(backend.account(), observed_at).map_err(|e| {
        (
            1,
            format!(
                "cannot record the admission in {}: {e}",
                ledger.path().display()
            ),
        )
    })
}

/// Keeps the candidates these options can use; each other one gets its reason as the
/// reading's problem, so status output and the decision record say why it was skipped.
/// Returns the kept indices and the backend/reason pairs.
pub fn supported<'a>(
    config: &'a Config,
    indices: &[usize],
    readings: &mut [decision::Reading],
    reason: impl Fn(usize) -> Option<String>,
) -> (Vec<usize>, Vec<(&'a str, String)>) {
    let mut kept = Vec::new();
    let mut reasons = Vec::new();
    for &index in indices {
        match reason(index) {
            None => kept.push(index),
            Some(why) => {
                reasons.push((config.backends[index].name.as_str(), why.clone()));
                readings[index] = decision::Reading {
                    problem: Some(why),
                    ..decision::Reading::default()
                };
            }
        }
    }
    (kept, reasons)
}

/// The refusal when static reasons leave no candidate: waiting cannot change them.
pub fn unsupported_refusal(
    what: &str,
    reasons: &[(&str, String)],
    attempt: &mut wait::Attempt,
) -> Failure {
    let detail = reasons
        .iter()
        .map(|(backend, reason)| {
            attempt.reason(backend, reason);
            format!("{backend}: {reason}")
        })
        .collect::<Vec<_>>()
        .join("; ");
    (
        wait::REFUSED,
        format!("no backend can take this {what}: {detail}"),
    )
}

/// The project's total and role caps and its role guard, checked before any backend is read
/// (EON-C40 clause 6). A hold is logged unless `dry_run`. Returns the scanner and live records
/// a work admission needs; a lead gets neither, since leads are not counted.
pub fn project_holds(
    config: &Config,
    project: Option<&Selected<'_>>,
    entry: &Entry<'_>,
    readings: &[decision::Reading],
    dry_run: bool,
) -> Result<(Option<projects::Scanner>, Vec<projects::Record>), Failure> {
    let Some(selected) = project else {
        return Ok((None, Vec::new()));
    };
    let held = |message: String| -> Failure {
        if !dry_run && let Err(e) = log(config, entry, readings, None, Some(&message)) {
            return e;
        }
        (wait::HOLD, message)
    };
    let mut found = (None, Vec::new());
    if entry.role != Role::Lead {
        let scanner = projects::Scanner::system()
            .map_err(|e| held(format!("cannot scan /proc for project caps: {e}")))?;
        let live = projects::scan(
            &projects::records_dir(&config.state_file),
            &scanner,
            !dry_run,
        )
        .map_err(held)?;
        if let Some(message) = projects::hold(selected, entry.role, &live) {
            return Err(held(message));
        }
        found = (Some(scanner), live);
    }
    projects::guard(selected, entry.role, entry.cwd).map_err(held)?;
    Ok(found)
}

/// Adds one line per candidate's reading to `attempt`'s output.
pub fn print_readings(
    config: &Config,
    indices: &[usize],
    readings: &[decision::Reading],
    role: Role,
    program: &str,
    attempt: &mut wait::Attempt,
) {
    for index in indices {
        let b = &config.backends[*index];
        let r = &readings[*index];
        let availability = decision::availability(b, r, role);
        let availability = match &availability {
            Ok(()) => "available",
            Err(reason) => {
                if r.problem.as_deref() != Some(readings::NOT_CHECKED) {
                    attempt.reason(&b.name, reason);
                }
                reason
            }
        };
        let via = r
            .source
            .as_ref()
            .and_then(|source| source.via.as_deref())
            .map_or_else(String::new, |via| format!(" via {via}"));
        attempt.line(match r.detail.as_str() {
            "" => format!("{program}: {} [{availability}]{via}", b.name),
            detail => format!("{program}: {} [{availability}]: {detail}{via}", b.name),
        });
    }
}

/// What a launch reads once, before any admission attempt: its brief, directory and `--add-dir`
/// folders. Everything that depends on the configuration is decided again by each attempt.
pub(crate) struct Prepared {
    /// The canonical prompt file and its text; `None` for the popup.
    pub(crate) brief: Option<(PathBuf, String)>,
    pub(crate) cwd: PathBuf,
    pub(crate) cwd_text: String,
    pub(crate) prompt_path: String,
    pub(crate) dirs: Vec<String>,
}

pub(crate) fn utf8_path(path: &Path, what: &str) -> Result<String, Failure> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| (2, format!("{what} must be UTF-8")))
}

pub(crate) fn prepare(options: &Options, default_cwd: Option<&Path>) -> Result<Prepared, Failure> {
    let brief = if options.popup {
        None
    } else {
        let file = fs::canonicalize(&options.prompt_file)
            .map_err(|e| (2, format!("cannot read prompt file: {e}")))?;
        let prompt =
            fs::read_to_string(&file).map_err(|e| (2, format!("cannot read prompt file: {e}")))?;
        if prompt.contains('\0') {
            return Err((2, "prompt contains a NUL byte".into()));
        }
        if prompt.trim().is_empty() {
            return Err((2, "prompt file is empty".into()));
        }
        Some((file, prompt))
    };
    let cwd = match (&options.cwd, default_cwd) {
        (Some(dir), _) => {
            let dir = fs::canonicalize(dir).map_err(|e| (2, format!("cannot use --cwd: {e}")))?;
            if !dir.is_dir() {
                return Err((2, "--cwd must be a directory".into()));
            }
            dir
        }
        (None, Some(dir)) => fs::canonicalize(dir).map_err(io_failure)?,
        (None, None) => std::env::current_dir()
            .and_then(fs::canonicalize)
            .map_err(io_failure)?,
    };
    let cwd_text = utf8_path(&cwd, "working directory")?;
    let prompt_path = match &brief {
        Some((file, _)) => utf8_path(file, "prompt path")?,
        None => String::new(),
    };
    let dirs = command::canonical_dirs(&options.add_dirs)?
        .iter()
        .map(|dir| utf8_path(dir, "--add-dir"))
        .collect::<Result<_, _>>()?;
    Ok(Prepared {
        brief,
        cwd,
        cwd_text,
        prompt_path,
        dirs,
    })
}

/// The command a launch runs on `backend`: the popup command, or the level's command. `None`
/// for a popup on a backend without one.
fn argv_of(options: &Options, backend: &Backend) -> Option<Vec<String>> {
    if options.popup {
        backend.popup_command()
    } else {
        Some(backend.commands[&options.level].clone())
    }
}

/// The launch's project: the person's Agent popup is never a project's agent.
fn select_project<'c>(
    config: &'c Config,
    options: &Options,
    cwd: &Path,
) -> Result<Option<Selected<'c>>, Failure> {
    if options.popup {
        Ok(None)
    } else {
        projects::select(config, options.project.as_deref(), cwd)
    }
}

/// What an admission attempt that admitted hands on: its pick and the reading it spends, the
/// project it was checked for, the ledger and the project scanner read under the lock, and the
/// lock itself, held until exec.
pub struct Admission {
    pub pick: decision::Pick,
    pub project: Option<projects::Chosen>,
    pub readings: Vec<decision::Reading>,
    pub ledger: admissions::Ledger,
    pub scanner: Option<projects::Scanner>,
    pub lock: Option<File>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdmitMode {
    Real,
    DryRun,
    Precheck,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub(crate) struct InnerOutcome {
    pub code: u8,
    pub detail: String,
    #[serde(default)]
    pub reasons: Vec<serde_json::Value>,
}

/// Atomically writes an inner pane failure record to an owner-only parent without clobbering.
pub(crate) fn write_outcome(path: &Path, outcome: &InnerOutcome) {
    let (Some(parent), Ok(bytes)) = (path.parent(), serde_json::to_vec(outcome)) else {
        return;
    };
    if crate::slots::private::check(parent, "pane").is_err() {
        return;
    }
    let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) else {
        return;
    };
    if temp.write_all(&bytes).is_ok() && temp.as_file().sync_all().is_ok() {
        let _ = temp.persist_noclobber(path);
    }
}

pub fn run(
    options: &Options,
    host: &crate::cli::Host<'_>,
    load: &dyn Fn() -> Result<(Config, PathBuf), Failure>,
) -> Result<(), Failure> {
    if options.pane {
        return crate::pane::run(options, host, load);
    }
    let mode = if options.dry_run {
        AdmitMode::DryRun
    } else {
        AdmitMode::Real
    };
    let mut last_reasons = Vec::new();
    let result = (|| {
        let prepared = prepare(options, None)?;
        let (config, adm) = wait::admit(options.wait.as_ref(), host.program, options.json, |a| {
            last_reasons.clear();
            let (config, _) = load()?;
            a.retry_every(config.wait_retry());
            let r = admit_with(&config, options, &prepared, host, a, mode, |b, c, m, l| {
                readings::check(b, c, m, l, host.session)
            });
            last_reasons = a.reasons().to_vec();
            Ok((config, r?))
        })?;
        start(&config, options, &prepared, host, adm)
    })();
    if let (Err((code, detail)), Some(path)) = (&result, &options.pane_outcome) {
        let rec = InnerOutcome {
            code: *code,
            detail: detail.clone(),
            reasons: last_reasons,
        };
        write_outcome(path, &rec);
    }
    result
}

/// One admission attempt (EON-C40 clause 7): from project selection to the post-prepare cap
/// recheck, under the admission lock it returns (dropped on return in `Precheck`).
pub(crate) fn admit_with(
    config: &Config,
    options: &Options,
    prepared: &Prepared,
    host: &crate::cli::Host<'_>,
    attempt: &mut wait::Attempt,
    mode: AdmitMode,
    mut read_backend: impl FnMut(&Backend, &Path, QuotaMode, &admissions::Ledger) -> decision::Reading,
) -> Result<Admission, Failure> {
    let cwd = &prepared.cwd;
    let mut readings = vec![readings::not_checked(); config.backends.len()];
    let early = |proj: Option<&str>, rd: &[decision::Reading], err: Failure| -> Failure {
        if mode == AdmitMode::Precheck && err.0 == wait::REFUSED {
            let e = Entry {
                role: options.role,
                level: Some(options.level),
                cwd,
                project: proj.or(options.project.as_deref()),
            };
            let logged = lock(config, true, host.program)
                .and_then(|_l| log(config, &e, rd, None, Some(&err.1)));
            if let Err(le) = logged {
                return le;
            }
        }
        err
    };
    let model_entry = match (&options.model, &options.effort) {
        (Some(m), Some(e)) => Some(
            catalog::resolve(config.catalog.as_deref(), m, e)
                .map_err(|x| early(None, &readings, x))?,
        ),
        _ => None,
    };
    let project = select_project(config, options, cwd).map_err(|x| early(None, &readings, x))?;
    let pname = project.as_ref().map(|p| p.name);
    if let Some(s) = &project {
        attempt.line(format!("{}: {}", host.program, s.line()));
    }
    let pop = options
        .popup
        .then_some(config.popup_backend.as_deref())
        .flatten();
    let mut candidates = decision::candidates(config, options.role, options.only.as_deref(), pop)
        .map_err(|e| early(pname, &readings, (e.code, e.message)))?;
    let indices: Vec<_> = candidates
        .normal
        .iter()
        .copied()
        .chain(candidates.fallback)
        .collect();
    let lvl = options.level.name();
    let (kept, reasons) = supported(config, &indices, &mut readings, |index| {
        let backend = &config.backends[index];
        if let Some(problem) = readings::static_problem(backend, cwd) {
            return Some(problem);
        }
        let Some(argv) = argv_of(options, backend) else {
            return Some("no popup_command for this executable".into());
        };
        if let Some(entry) = &model_entry {
            let exe = command::executable(&argv);
            if exe != entry.cli {
                return Some(format!("runs {exe}, not {}", entry.cli));
            }
        }
        let overlay = match projects::overlay(project.as_ref(), options.role, &argv) {
            Ok(overlay) => overlay,
            Err(why) => return Some(why),
        };
        let req = command::Requires {
            add_dirs: !prepared.dirs.is_empty(),
            name: options.name.is_some(),
            model: options.model.is_some(),
            effort_provided: options.effort.is_some(),
            require_effort: options.effort.is_some(),
        };
        command::unsupported(&argv, overlay, req, lvl)
    });
    if !reasons.is_empty() {
        candidates.normal.retain(|i| kept.contains(i));
        candidates.fallback = candidates.fallback.filter(|i| kept.contains(i));
        if candidates.normal.is_empty() && candidates.fallback.is_none() {
            return Err(early(
                pname,
                &readings,
                unsupported_refusal("launch", &reasons, attempt),
            ));
        }
    }
    let dry_run = mode == AdmitMode::DryRun;
    let lock = (!dry_run)
        .then(|| lock(config, false, host.program))
        .transpose()?;
    let entry = Entry {
        role: options.role,
        level: Some(options.level),
        cwd,
        project: pname,
    };
    let (scanner, live) = project_holds(config, project.as_ref(), &entry, &readings, dry_run)?;
    let ledger = admissions::Ledger::load(&config.state_file);
    let qmode = match (options.role, dry_run, attempt.first()) {
        (Role::Lead, _, _) => QuotaMode::Skip,
        (_, true, _) => QuotaMode::Read,
        (_, false, true) => QuotaMode::Admit,
        (_, false, false) => QuotaMode::Retry,
    };
    let result = decision::select(config, &candidates, options.role, &mut readings, |index| {
        let backend = &config.backends[index];
        match project
            .as_ref()
            .and_then(|p| projects::backend_hold(p, options.role, &backend.name, &live))
        {
            Some(reason) => decision::Reading {
                problem: Some(reason),
                ..decision::Reading::default()
            },
            None => read_backend(backend, cwd, qmode, &ledger),
        }
    });
    if mode == AdmitMode::Real || (mode == AdmitMode::Precheck && result.is_err()) {
        log(config, &entry, &readings, result.as_ref().ok(), None)?;
    }
    print_readings(
        config,
        &indices,
        &readings,
        options.role,
        host.program,
        attempt,
    );
    let pick = result.map_err(|e| (e.code, e.message))?;
    if mode == AdmitMode::Real {
        let backend = &config.backends[pick.index];
        if let Some(path) = &backend.trusted_settings {
            trust_folder(path, cwd).map_err(io_failure)?;
        }
        for prepare in &backend.prepare {
            readings::probe(backend, prepare, 30, cwd).map_err(io_failure)?;
        }
        if let Err(problem) = readings::recheck_cap(backend, &mut readings[pick.index]) {
            log(config, &entry, &readings, None, None)?;
            attempt.reason(&backend.name, &problem);
            return Err((wait::HOLD, problem));
        }
    }
    Ok(Admission {
        pick,
        project: projects::Chosen::of(project.as_ref()),
        readings,
        ledger,
        scanner,
        lock: (mode == AdmitMode::Real).then_some(lock).flatten(),
    })
}

/// After admission: prints the pick, records the admission, and execs the backend (or, for a
/// dry run, prints its command).
fn start(
    config: &Config,
    options: &Options,
    prepared: &Prepared,
    host: &crate::cli::Host<'_>,
    admission: Admission,
) -> Result<(), Failure> {
    let Admission {
        pick,
        project,
        readings,
        mut ledger,
        scanner,
        lock: _lock,
    } = admission;
    let project = projects::Chosen::selected(project.as_ref(), config);
    let backend = &config.backends[pick.index];
    if pick.fallback {
        eprintln!(
            "{}: FALLBACK {} (no normal backend available)",
            host.program, backend.name
        );
    }
    if options.json {
        let _ = writeln!(
            std::io::stderr(),
            "{}: pick: {}",
            host.program,
            backend.name
        );
    } else {
        println!("pick: {}", backend.name);
    }
    let command = argv_of(options, backend).expect("admission checked the popup command");
    let overlay =
        projects::overlay(project.as_ref(), options.role, &command).map_err(|e| (2, e))?;
    let name = options.name.as_deref().unwrap_or_default();
    let model = options.model.as_deref().unwrap_or_default();
    let effort = options.effort.as_deref().unwrap_or_default();
    let dirs: Vec<&str> = prepared.dirs.iter().map(String::as_str).collect();
    let values = command::Values {
        fills: &[
            ("{cwd}", &prepared.cwd_text),
            (command::NAME, name),
            (command::MODEL, model),
            (command::EFFORT, effort),
        ],
        template: backend.add_dir.as_deref(),
        add_dirs: &dirs,
        overlay,
    };
    let parts = command::expand(&command, &values);
    if options.dry_run {
        println!(
            "command: {}",
            display(backend, &parts, &prepared.prompt_path)
        );
        return Ok(());
    }
    let prompt = prepared
        .brief
        .as_ref()
        .map_or("", |(_, prompt)| prompt.as_str());
    let argv = command::argv(parts, prompt);
    // Written before exec, so the agent counts from the moment it is admitted; a failed
    // exec drops it.
    let _admitted = match (&project, &scanner) {
        (Some(selected), Some(scanner)) => Some(projects::Admitted::write(
            &config.state_file,
            selected.name,
            options.role,
            &backend.name,
            scanner,
        )?),
        _ => None,
    };
    record_admission(&mut ledger, backend, options.role, &readings[pick.index])?;
    let error = readings::command(backend, &argv)
        .current_dir(&prepared.cwd)
        .exec();
    Err(io_failure(format!(
        "could not exec {}: {error}",
        backend.name
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn launch_arguments() {
        let args = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let parsed = parse(&args(&[
            "--role",
            "review",
            "--level",
            "medium",
            "--only",
            "alpha",
            "--dry-run",
            "task",
        ]))
        .unwrap();
        assert_eq!(parsed.role, Role::Review);
        assert_eq!(parsed.level, Level::Medium);
        assert!(parsed.dry_run);
        let named = parse(&args(&[
            "--project",
            "tide",
            "--name",
            "tide-1",
            "--add-dir",
            "/a",
            "--add-dir",
            "/b",
            "task",
        ]))
        .unwrap();
        assert_eq!(named.project.as_deref(), Some("tide"));
        assert_eq!(named.name.as_deref(), Some("tide-1"));
        assert_eq!(named.add_dirs, [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert_eq!(named.wait, None);
        let waiting = parse(&args(&["--wait", "90m", "--dry-run", "task"])).unwrap();
        assert_eq!(
            waiting.wait.map(|w| (w.limit.as_secs(), w.text)),
            Some((5400, "90m".into()))
        );
        let lead = parse(&["--role".to_string(), "lead".into(), "task".into()]).unwrap();
        assert_eq!(lead.role, Role::Lead);
        assert!(parse(&args(&["--json", "task"])).unwrap().json);
        let f = parse(&args(&[
            "--role", "builder", "--model", "m1", "--effort", "high", "--cwd", "/w", "--brief", "b",
        ]))
        .unwrap();
        assert_eq!(f.role, Role::Implement);
        assert_eq!(f.model.as_deref(), Some("m1"));
        assert_eq!(f.effort.as_deref(), Some("high"));
        assert_eq!((f.cwd, f.prompt_file), (Some("/w".into()), "b".into()));
        assert_eq!(
            parse(&args(&["--role", "reviewer", "t"])).unwrap().role,
            Role::Review
        );
        let sp = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let p = parse(&sp(
            "--pane --project eon --name short --bead eon-4q2ww --json --brief b",
        ))
        .unwrap();
        assert!(p.pane && p.json && p.bead.as_deref() == Some("eon-4q2ww"));
        let p = parse(&sp("--pane --name n --tab t1 t")).unwrap();
        assert_eq!((p.tab.as_deref(), p.project), (Some("t1"), None));
        assert!(
            parse(&sp(
                "--_pane-config /c --_pane-base /b --_pane-outcome /o t"
            ))
            .is_ok()
        );
        for bad in [
            "--popup --pane",
            "--popup --_pane-config /c",
            "--bead eon-1 t",
            "--pane --project p t",
            "--tab t1 t",
            "--pane --name n --tab t1 --tab t2 t",
            "--pane --project p --name 1234567890123456789012345 t",
            "--pane --project p --name n --bead bad\u{200b}t t",
            "--pane --project p --name n --dry-run t",
            "--pane --project p --name n --_pane-base /b t",
            "--_pane-outcome rel t",
            "--_pane-config rel t",
            "--_pane-base rel t",
            "--_pane-config /c --dry-run t",
        ] {
            assert_eq!(parse(&sp(bad)).unwrap_err().0, 2, "{bad}");
        }
        for args in [
            vec![],
            vec!["--role"],
            vec!["--role", "bad", "task"],
            vec!["--level", "bad", "task"],
            vec!["--wat", "task"],
            vec!["one", "two"],
            vec!["--name", "-bad", "task"],
            vec!["--model", "m1", "task"],
            vec!["--effort", "high", "task"],
            vec!["--brief", "a", "b"],
            vec!["--brief", "a", "--brief", "b"],
            vec!["--popup", "--project", "p"],
            vec!["--popup", "--name", "n"],
            vec!["--popup", "--add-dir", "/x"],
            vec!["--popup", "--wait", "1m"],
            vec!["--popup", "--json"],
            vec!["--popup", "--model", "m", "--effort", "e"],
            vec!["--popup", "--brief", "b"],
            vec!["--popup", "--cwd", "/w"],
            vec!["--dry-run", "--json", "task"],
            vec!["--wait", "25h", "task"],
            vec!["--wait", "soon", "task"],
        ] {
            assert_eq!(
                parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
                    .unwrap_err()
                    .0,
                2
            );
        }
    }
    #[test]
    fn atomic_trust_keeps_keys_mode_and_rejects_corrupt_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"other":{"keep":true},"trustedWorkspaces":["/fictional/old"]}"#,
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        trust_folder(&path, Path::new("/fictional/new")).unwrap();
        trust_folder(&path, Path::new("/fictional/new")).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["other"]["keep"], true);
        assert_eq!(json["trustedWorkspaces"].as_array().unwrap().len(), 2);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        fs::write(&path, "bad").unwrap();
        assert!(trust_folder(&path, Path::new("/fictional/new")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "bad");
        let state = dir.path().join("nested/state");
        atomic_write(&state, b"alpha\n").unwrap();
        atomic_write(&state, b"secondary\n").unwrap();
        assert_eq!(fs::read(&state).unwrap(), b"secondary\n");
        assert_eq!(
            fs::metadata(&state).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    #[test]
    fn renders_shell_arguments_without_prompt_content() {
        let config = Config::parse(include_str!("../config.example.toml"), "rota").unwrap();
        let render = |b: &Backend, cwd, prompt| {
            let v = command::Values {
                fills: &[("{cwd}", cwd)],
                template: None,
                add_dirs: &[],
                overlay: &[],
            };
            display(b, &command::expand(&b.commands[&Level::High], &v), prompt)
        };
        let command = render(
            &config.backends[3],
            "/fictional/folder",
            "/fictional/task's file",
        );
        assert!(command.contains("'PROVIDER/MODEL#HIGH'"));
        assert!(command.contains("\"$(cat '/fictional/task'\\''s file')\""));
        assert!(
            render(&config.backends[4], ".", "task").starts_with("env -u CLAUDE_CONFIG_DIR claude")
        );
    }
    #[test]
    fn write_outcome_requires_private_parent_no_clobber_and_no_recreate() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("pane-gone");
        fs::create_dir(&sub).unwrap();
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
        let path = sub.join("outcome.json");
        let rec = InnerOutcome {
            code: wait::HOLD,
            detail: "held".into(),
            reasons: vec![serde_json::json!({"backend": "a", "detail": "cap"})],
        };
        write_outcome(&path, &rec);
        assert!(!path.exists());
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).unwrap();
        write_outcome(&path, &rec);
        let got: InnerOutcome = crate::slots::private::read(&path, "pane").unwrap().unwrap();
        assert_eq!(got, rec);
        fs::write(&path, b"keep").unwrap();
        write_outcome(&path, &rec);
        assert_eq!(fs::read(&path).unwrap(), b"keep");
        let sym = dir.path().join("sym");
        std::os::unix::fs::symlink(&sub, &sym).unwrap();
        write_outcome(&sym.join("via.json"), &rec);
        assert!(!sub.join("via.json").exists());
        fs::remove_dir_all(&sub).unwrap();
        write_outcome(&path, &rec);
        assert!(!sub.exists() && !path.exists());
    }
}
