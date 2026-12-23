pub(crate) mod delegate;
mod legacy;
pub(crate) mod load_repro;
pub(crate) mod memory;
pub mod private;
pub(crate) mod quiet;
mod route;

pub use memory::{Class, Limit};
pub use route::{
    Fallback, Kind, Listing, Local, Placement, Remote, Request, Route, Signals, Stage, foreground,
    foreground_on_exec,
};

use crate::config::{Config, SlotConfig};
use crate::launch::{Failure, atomic_write, io_failure};
use crate::run::random;
use crate::session::state_dir;
use private::Access;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Nanoseconds per second, the unit of [`now_ns`].
pub const SECOND: u64 = 1_000_000_000;
const TEMP_PREFIX: &str = ".ticket-";
const NESTING_TOKEN: &str = "ROTA_SLOT_TOKEN";

fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

pub enum Options<'a> {
    List { json: bool },
    Run(RunOptions<'a>),
    Quiet(&'a [String]),
}

pub struct RunOptions<'a> {
    class: Option<&'a str>,
    front: bool,
    quiet_exempt: bool,
    argv: &'a [String],
}

pub fn parse<'a>(args: &'a [String], program: &str) -> Result<Options<'a>, Failure> {
    let bad = || {
        (
            2,
            format!(
                "usage: {program} slot run [--class NAME] [--quiet-exempt] [--front] -- COMMAND... | {program} slot ls [--json]"
            ),
        )
    };
    match args {
        [ls] if ls == "ls" => return Ok(Options::List { json: false }),
        [ls, json] if ls == "ls" && json == "--json" => return Ok(Options::List { json: true }),
        [quiet_cmd, rest @ ..] if quiet_cmd == "quiet" && !rest.is_empty() => {
            return Ok(Options::Quiet(rest));
        }
        [run, ..] if run == "run" => (),
        _ => return Err(bad()),
    }
    let mut rest = &args[1..];
    let mut options = RunOptions {
        class: None,
        front: false,
        quiet_exempt: false,
        argv: &[],
    };
    while let Some((arg, tail)) = rest.split_first() {
        rest = tail;
        match arg.as_str() {
            "--" if rest.first().is_some_and(|word| !word.is_empty()) => {
                options.argv = rest;
                return Ok(Options::Run(options));
            }
            "--class" if options.class.is_none() => {
                let (name, tail) = rest.split_first().ok_or_else(bad)?;
                options.class = Some(name);
                rest = tail;
            }
            "--front" if !options.front => options.front = true,
            "--quiet-exempt" if !options.quiet_exempt => options.quiet_exempt = true,
            _ => return Err(bad()),
        }
    }
    Err(bad())
}

/// An exit's code, or 128 plus the signal that ended it.
pub fn exit_code(status: process::ExitStatus) -> u8 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default()) as u8
}

/// Wall-clock time in nanoseconds since the Unix epoch (0 before it, saturating).
pub fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .try_into()
        .unwrap_or(u64::MAX)
}

fn pid_namespace(pid: u32) -> Option<u64> {
    fs::metadata(format!("/proc/{pid}/ns/pid"))
        .ok()
        .map(|metadata| metadata.ino())
}

fn proc_start(pid: u32) -> io::Result<Option<u64>> {
    let stat = match fs::read(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(e) if e.kind() == ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    match crate::projects::parse_stat(&stat) {
        Some(('Z' | 'X' | 'x', ..)) => Ok(None),
        start => start
            .map(|(_, _, start)| Some(start))
            .ok_or_else(|| io::Error::other("invalid process start time")),
    }
}

fn nix_option_tail<'a>(option: &str, rest: &'a [&'a str]) -> Option<&'a [&'a str]> {
    let values = match option {
        "--option" | "--arg" | "--argstr" => 2,
        "--store"
        | "--log-format"
        | "--extra-experimental-features"
        | "--experimental-features"
        | "--max-jobs"
        | "-j"
        | "--cores"
        | "--out-link"
        | "-o"
        | "--file"
        | "-f"
        | "--expr" => 1,
        "-v" | "--verbose" | "-q" | "--quiet" | "--debug" | "--json" | "-L"
        | "--print-build-logs" | "--no-link" | "--impure" | "--offline" | "--refresh" => 0,
        _ => return None,
    };
    rest.get(values..)
}

fn literal_shell_words(script: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = None::<String>;
    let mut quote = None;
    for character in script.trim().chars() {
        match (quote, character) {
            (Some(active), c) if active == c => quote = None,
            (Some('"'), '$' | '`' | '\\') => return None,
            (Some(_), c) => word.get_or_insert_with(String::new).push(c),
            (None, '\'' | '"') => {
                quote = Some(character);
                word.get_or_insert_with(String::new);
            }
            (
                None,
                '\n' | '\r' | ';' | '&' | '|' | '<' | '>' | '(' | ')' | '$' | '`' | '\\' | '*'
                | '?' | '[' | ']' | '{' | '}' | '~',
            ) => return None,
            (None, '#') if word.is_none() => return None,
            (None, c) if c.is_ascii_whitespace() => words.extend(word.take()),
            (None, c) => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

fn nix_without_slot(argv: &[&str]) -> bool {
    let Some((executable, mut args)) = argv.split_first() else {
        return false;
    };
    match Path::new(executable)
        .file_name()
        .and_then(|name| name.to_str())
    {
        Some("timeout") => {
            return matches!(args, [duration, tail @ ..]
            if crate::run::parse_timeout(duration).is_some() && nix_without_slot(tail));
        }
        Some("sh" | "bash") => {
            let ["-c" | "-ec", script, ..] = args else {
                return false;
            };
            let words = literal_shell_words(script).or_else(|| {
                let (before, after) = script.split_once("&&")?;
                let prefix = literal_shell_words(before)?;
                if prefix.len() == 2 && prefix[0] == "cd" {
                    literal_shell_words(after)
                } else {
                    None
                }
            });
            return words.is_some_and(|words| {
                let words: Vec<_> = words.iter().map(String::as_str).collect();
                nix_without_slot(words.strip_prefix(&["exec"]).unwrap_or(&words))
            });
        }
        Some("nix") => (),
        _ => return false,
    }
    while let Some((&option, rest)) = args.split_first().filter(|(arg, _)| arg.starts_with('-')) {
        let Some(rest) = nix_option_tail(option, rest) else {
            return false;
        };
        args = rest;
    }
    match args {
        ["eval" | "path-info", ..] => true,
        ["build", rest @ ..] => {
            let mut rest = rest;
            while let Some((&arg, tail)) = rest.split_first() {
                if arg == "--dry-run" {
                    return true;
                }
                if arg.starts_with('-') {
                    let Some(tail) = nix_option_tail(arg, tail) else {
                        return false;
                    };
                    rest = tail;
                } else {
                    rest = tail;
                }
            }
            false
        }
        _ => false,
    }
}

fn argv_matches(words: &[&str], pattern: &[&str]) -> bool {
    words.windows(pattern.len()).any(|window| {
        let [executable, args @ ..] = window else {
            return false;
        };
        (*executable == pattern[0]
            || (!pattern[0].contains('/')
                && Path::new(executable)
                    .file_name()
                    .is_some_and(|name| name == pattern[0])))
            && args == &pattern[1..]
    })
}

fn class_for<'a>(config: &'a SlotConfig, options: &RunOptions<'_>) -> Result<&'a str, Failure> {
    if let Some(class) = options.class {
        if config.classes.is_empty() && matches!(class, "run" | "nix") {
            return Ok(if class == "run" { "run" } else { "nix" });
        }
        return config
            .classes
            .iter()
            .find(|entry| entry.name == class)
            .map(|entry| entry.name.as_str())
            .ok_or_else(|| (2, format!("unknown slot class {class:?}")));
    }
    let argv: Vec<_> = options.argv.iter().map(String::as_str).collect();
    let joined = options.argv.join(" ");
    let words: Vec<_> = joined
        .split(|c: char| c.is_whitespace() || ";&|()<>\x27\"".contains(c))
        .filter(|word| !word.is_empty())
        .collect();
    let matches = |pattern: &[&str]| argv_matches(&argv, pattern) || argv_matches(&words, pattern);
    Ok(if config.classes.is_empty() {
        if matches(&["nix", "build"]) || matches(&["nix", "profile"]) {
            "nix"
        } else {
            "run"
        }
    } else {
        config
            .classes
            .iter()
            .find(|entry| {
                entry.match_argv.is_empty()
                    || entry.match_argv.iter().any(|pattern| {
                        let pattern: Vec<_> = pattern.iter().map(String::as_str).collect();
                        matches(&pattern)
                    })
            })
            .map(|entry| entry.name.as_str())
            .unwrap_or("run")
    })
}

#[derive(Deserialize, Serialize)]
struct Ticket {
    queued_ns: u64,
    pid: u32,
    class: String,
    cwd: Option<String>,
    argv: Vec<String>,
    #[serde(default)]
    front: bool,
    #[serde(default)]
    quiet_exempt: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    remote: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fallback_reason: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "is_false")]
    legacy: bool,
    #[serde(skip_deserializing, skip_serializing_if = "is_false")]
    malformed: bool,
    #[serde(skip)]
    deferred: bool,
    /// How this process's route classed `fallback_reason`; never persisted.
    #[serde(skip)]
    kind: Option<Kind>,
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Ticket {
    fn run_key(&self) -> String {
        format!("{}:{}", self.queued_ns, self.pid)
    }

    fn key(&self) -> (u64, u32) {
        (self.queued_ns, self.pid)
    }

    fn fallback(&self) -> Option<Fallback> {
        Some(Fallback {
            reason: self.fallback_reason.clone()?,
            kind: self.kind?,
        })
    }

    fn set_fallback(&mut self, fallback: Option<Fallback>) {
        (self.fallback_reason, self.kind) = match fallback {
            Some(Fallback { reason, kind }) => (Some(reason), Some(kind)),
            None => (None, None),
        };
    }

    /// A run through the route's local runner: its failures before the command starts
    /// are the route's (exit 125), not the command's.
    fn routed(&self) -> bool {
        self.kind.is_some_and(Kind::routed)
    }
}

#[derive(Deserialize, Serialize)]
struct Holder {
    slot: u16,
    granted_ns: u64,
    process_start: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pid_namespace: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nesting_token_hash: Option<String>,
    #[serde(flatten)]
    ticket: Ticket,
}

impl Holder {
    fn matches_process(&self, pid: u32) -> bool {
        let local_pid = match self.pid_namespace {
            None => Some(pid),
            Some(namespace) if pid_namespace(pid) == Some(namespace) => {
                fs::read_to_string(format!("/proc/{pid}/status"))
                    .ok()
                    .and_then(|status| {
                        status.lines().find_map(|line| {
                            line.strip_prefix("NSpid:")?
                                .split_ascii_whitespace()
                                .last()?
                                .parse()
                                .ok()
                        })
                    })
            }
            Some(_) => None,
        };
        local_pid == Some(self.ticket.pid)
            && proc_start(pid).ok().flatten() == Some(self.process_start)
    }
}

struct Ranked<'a> {
    ticket: &'a Ticket,
    priority: u8,
    slots: Vec<u16>,
}

struct Policy<'a> {
    config: &'a SlotConfig,
    extra_until: u64,
    one_until: u64,
    guard: load_repro::PolicyState,
    pressure: Option<load_repro::Pressure>,
    stalled: bool,
    yield_roots: Vec<PathBuf>,
    yield_ns: u64,
    priority_roots: Vec<PathBuf>,
    current_land_wt: Option<PathBuf>,
}

fn is_quiet_exempt_ticket(ticket: &Ticket, policy: &Policy<'_>) -> bool {
    ticket.quiet_exempt
        || ticket.malformed
        || quiet::has_root(ticket.cwd.as_deref(), &policy.priority_roots)
        || quiet::is_docs_only_check(&ticket.argv)
}

impl Policy<'_> {
    fn admits(&self, ticket: &Ticket, seconds: u64) -> bool {
        let class = if is_quiet_exempt_ticket(ticket, self) {
            load_repro::Class::QuietExempt
        } else {
            load_repro::Class::Ordinary
        };
        load_repro::evaluate_admission(class, seconds, &self.guard, self.pressure.as_ref()).is_ok()
    }
}

fn remote_ready(ranked: &[Ranked<'_>], ticket: &Ticket, policy: &Policy<'_>, now: u64) -> bool {
    let seconds = now / SECOND;
    policy.admits(ticket, seconds)
        && ranked
            .iter()
            .find(|item| item.ticket.remote && policy.admits(item.ticket, seconds))
            .is_some_and(|head| std::ptr::eq(head.ticket, ticket))
}

fn rank<'a>(
    tickets: impl IntoIterator<Item = &'a Ticket>,
    policy: &Policy<'_>,
    now: u64,
) -> Vec<Ranked<'a>> {
    let config = policy.config;
    let seconds = now / SECOND;
    let narrowed = policy.stalled || seconds < policy.one_until;
    let extra = seconds < policy.extra_until;
    let mut ranked: Vec<_> = tickets
        .into_iter()
        .map(|ticket| {
            let cwd = ticket.cwd.as_deref();
            let priority = if ticket.front
                || ticket.quiet_exempt
                || quiet::has_root(cwd, &policy.priority_roots)
            {
                0
            } else if quiet::is_landing_job(cwd, &ticket.argv, policy.current_land_wt.as_deref()) {
                1
            } else if now.saturating_sub(ticket.queued_ns) < policy.yield_ns
                && quiet::has_root(cwd, &policy.yield_roots)
            {
                3
            } else {
                2
            };
            let mut slots = if ticket.remote
                || ticket.deferred
                || (!ticket.malformed && !policy.admits(ticket, seconds))
            {
                Vec::new()
            } else if narrowed {
                vec![1]
            } else if ticket.front || ticket.malformed {
                (1..=config.count).collect()
            } else if let Some(class) = config
                .classes
                .iter()
                .find(|class| class.name == ticket.class)
            {
                class.slots.clone()
            } else if ticket.class == "nix" {
                vec![2.min(config.count)]
            } else {
                (1..=config.count).collect()
            };
            if !narrowed
                && extra
                && !slots.is_empty()
                && (config.lock_files.is_empty()
                    || config.lock_files.len() > usize::from(config.count))
            {
                slots.push(config.count + 1);
            }
            Ranked {
                ticket,
                priority,
                slots,
            }
        })
        .collect();
    ranked.sort_by_key(|item| (item.priority, item.ticket.key()));
    ranked
}

fn first_for_slot<'a>(ranked: &'a [Ranked<'a>], slot: u16) -> Option<&'a Ticket> {
    ranked
        .iter()
        .find(|item| item.slots.contains(&slot))
        .map(|item| item.ticket)
}

type LockId = (libc::c_uint, libc::c_uint, u64);
type ObservedFlocks = HashMap<LockId, Option<u32>>;

// A union of reads: /proc/locks comes in page-sized reads, so one read can skip a live lock.
fn observed_flocks() -> io::Result<ObservedFlocks> {
    Ok((0..8)
        .map(|_| fs::read_to_string("/proc/locks"))
        .collect::<io::Result<String>>()?
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            if fields.nth(1)? != "FLOCK" {
                return None;
            }
            let owner = fields.nth(2)?.parse().ok();
            let mut identity = fields.next()?.split(':');
            Some((
                (
                    u32::from_str_radix(identity.next()?, 16).ok()?,
                    u32::from_str_radix(identity.next()?, 16).ok()?,
                    identity.next()?.parse().ok()?,
                ),
                owner,
            ))
        })
        .collect())
}

fn lock_id(metadata: &fs::Metadata) -> LockId {
    let dev = metadata.dev();
    (
        rustix::fs::major(dev),
        rustix::fs::minor(dev),
        metadata.ino(),
    )
}

struct Pending {
    path: PathBuf,
    _file: File,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(crate) struct Slots<'a> {
    config: &'a SlotConfig,
    config_file: Option<&'a Path>,
    /// The host program's name, for message lines.
    program: &'a str,
    /// Arguments that re-invoke the host program from its executable.
    reinvoke: &'a [&'a str],
    /// The host's remote route; `None` runs every command on a local slot.
    route: Option<&'a dyn Route>,
    /// Where admission reads host memory and pressure.
    proc_root: &'a Path,
    root: PathBuf,
    queue: PathBuf,
    warned: HashSet<PathBuf>,
}

impl Slots<'_> {
    fn failure(&self, ticket: &Ticket, error: impl std::fmt::Display) -> Failure {
        let code = if ticket.remote || ticket.kind == Some(Kind::Returned) {
            125
        } else {
            1
        };
        if code == 125 {
            self.log("exit", ticket, None, Some(code));
        }
        (code, error.to_string())
    }

    /// The `where` of a ticket: `local`, or the route that runs it remotely.
    fn place_name(&self, ticket: &Ticket) -> &'static str {
        match (ticket.remote, self.route) {
            (false, _) => "local",
            (true, Some(route)) => route.name(),
            // A queue shared with a host whose route this program lacks.
            (true, None) => "remote",
        }
    }

    fn request<'b>(&'b self, options: &'b RunOptions<'_>, limit: Limit) -> Request<'b> {
        Request {
            config: self.config,
            config_file: self.config_file,
            root: &self.root,
            argv: options.argv,
            quiet_exempt: options.quiet_exempt,
            limit,
        }
    }

    fn note_local(&self, reason: &str) {
        let _ = writeln!(
            io::stderr(),
            "{} slot: where=local reason={reason}",
            self.program
        );
    }

    fn queue_lock(&self, access: Access) -> io::Result<Option<File>> {
        let lock = private::lockfile(&self.queue.join(".lock"), access, true)?;
        if let Some(lock) = &lock {
            lock.lock()?;
        }
        Ok(lock)
    }

    fn refuse_queue(&self, error: impl std::fmt::Display) -> Failure {
        (
            3,
            format!(
                "cannot register a ticket in {}: {error}. Give {} write access to this queue directory",
                self.queue.display(),
                self.program
            ),
        )
    }

    fn enqueue(&self, ticket: &Ticket) -> io::Result<Pending> {
        let path = self
            .queue
            .join(format!("{}-{}.json", ticket.queued_ns, ticket.pid));
        let mut temp = tempfile::Builder::new()
            .prefix(TEMP_PREFIX)
            .tempfile_in(&self.queue)?;
        temp.as_file().lock()?;
        serde_json::to_writer(&mut temp, ticket)?;
        let file = temp.persist_noclobber(&path).map_err(|e| e.error)?;
        Ok(Pending { path, _file: file })
    }

    fn tickets(&mut self, read_only: bool) -> Vec<Ticket> {
        let mut tickets = legacy::tickets(self.config.legacy_dir.as_deref());
        let Ok(entries) = fs::read_dir(&self.queue) else {
            return tickets;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let key = name
                .strip_suffix(".json")
                .and_then(|stem| stem.split_once('-'))
                .and_then(|(ns, pid)| Some((ns.parse::<u64>().ok()?, pid.parse::<u32>().ok()?)));
            if (key.is_none() && (read_only || !name.starts_with(TEMP_PREFIX)))
                || !entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                continue;
            }
            let path = entry.path();
            let Ok(file) = File::open(&path) else {
                continue;
            };
            match file.try_lock_shared() {
                Err(fs::TryLockError::WouldBlock) => (),
                Ok(()) => {
                    if !read_only {
                        let _ = fs::remove_file(&path);
                    }
                    continue;
                }
                Err(fs::TryLockError::Error(_)) => continue,
            }
            if let Some((queued_ns, pid)) = key {
                match serde_json::from_reader::<_, Ticket>(io::BufReader::new(file)) {
                    Ok(ticket) if ticket.key() == (queued_ns, pid) => tickets.push(ticket),
                    Err(e) if e.is_io() => continue,
                    _ => {
                        if self.warned.insert(path.clone()) {
                            let _ = writeln!(
                                io::stderr(),
                                "{} slot: malformed live ticket {}",
                                self.program,
                                path.display()
                            );
                        }
                        tickets.push(Ticket {
                            queued_ns,
                            pid,
                            class: "unknown".into(),
                            cwd: None,
                            argv: Vec::new(),
                            front: false,
                            quiet_exempt: false,
                            remote: false,
                            fallback_reason: None,
                            legacy: false,
                            malformed: true,
                            deferred: false,
                            kind: None,
                        });
                    }
                }
            }
        }
        tickets
    }

    fn slot_path(&self, slot: u16) -> Option<PathBuf> {
        if self.config.lock_files.is_empty() {
            Some(self.root.join(format!("slot-{slot}.lock")))
        } else {
            self.config.lock_files.get(usize::from(slot - 1)).cloned()
        }
    }

    fn open_slot(&self, slot: u16) -> io::Result<File> {
        let path = self
            .slot_path(slot)
            .ok_or_else(|| io::Error::other(format!("no configured lock file for slot {slot}")))?;
        match File::open(&path) {
            Err(e) if self.config.lock_files.is_empty() && e.kind() == ErrorKind::NotFound => {
                match OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&path)
                {
                    Ok(_) => (),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(e),
                }
                File::open(path)
            }
            result => result,
        }
    }

    fn holder_path(&self, slot: u16) -> PathBuf {
        self.root.join("holders").join(format!("{slot}.json"))
    }

    fn holder(&self, slot: u16) -> Option<(Holder, File)> {
        let file = File::open(self.holder_path(slot)).ok()?;
        let holder: Holder = serde_json::from_reader(io::BufReader::new(&file)).ok()?;
        (holder.slot == slot).then_some((holder, file))
    }

    fn nested(&self) -> bool {
        if delegate::nested() {
            return true;
        }
        let Some((holder, file)) = std::env::var("ROTA_SLOT")
            .ok()
            .and_then(|slot| slot.parse::<u16>().ok())
            .and_then(|slot| self.holder(slot))
        else {
            return false;
        };
        std::env::var(NESTING_TOKEN).ok().is_some_and(|token| {
            holder.nesting_token_hash.as_deref() == Some(token_hash(&token).as_str())
                && matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
        })
    }

    fn log(&self, event: &str, ticket: &Ticket, slot: Option<u16>, code: Option<u8>) {
        self.log_with_memory(event, ticket, slot, code, None);
    }

    fn log_with_memory(
        &self,
        event: &str,
        ticket: &Ticket,
        slot: Option<u16>,
        code: Option<u8>,
        memory: Option<&Value>,
    ) {
        if let Err(e) = self.append_event(event, ticket, slot, code, memory) {
            let _ = writeln!(
                io::stderr(),
                "{} slot: cannot log {event}: {e}",
                self.program
            );
        }
    }

    fn append_event(
        &self,
        event: &str,
        ticket: &Ticket,
        slot: Option<u16>,
        code: Option<u8>,
        memory: Option<&Value>,
    ) -> io::Result<()> {
        let mut entry = serde_json::json!({
            "time": now_ns() / SECOND,
            "event": event,
            "run_key": ticket.run_key(),
            "pid": ticket.pid,
            "class": ticket.class,
            "folder": ticket.cwd,
            "command": ticket.argv.join(" ").chars().take(80).collect::<String>(),
            "front": ticket.front,
            "quiet_exempt": ticket.quiet_exempt,
            "where": self.place_name(ticket),
            "fallback_reason": ticket.fallback_reason,
        });
        if let Some(slot) = slot {
            entry["slot"] = slot.into();
        }
        if let Some(code) = code {
            entry["exit_code"] = code.into();
        }
        if let Some(memory) = memory {
            entry["memory"] = memory.clone();
        }
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(self.root.join("log.jsonl"))?;
        let end = file.metadata()?.len();
        if let Err(error) = file.write_all(&line) {
            let _ = file.set_len(end);
            return Err(error);
        }
        Ok(())
    }

    fn local_holders(&self, locks: &ObservedFlocks) -> Result<Vec<(u16, Option<Holder>)>, Failure> {
        let mut holders = Vec::new();
        for slot in 1..=self.config.count + 1 {
            let Some(path) = self.slot_path(slot) else {
                continue;
            };
            let metadata = match fs::metadata(path) {
                Ok(m) if m.is_file() => m,
                Ok(_) => return Err(io_failure(format!("slot {slot} lock is not a file"))),
                Err(e)
                    if e.kind() == ErrorKind::NotFound
                        && (self.config.lock_files.is_empty() || slot > self.config.count) =>
                {
                    continue;
                }
                Err(e) => return Err(io_failure(format!("cannot inspect slot {slot}: {e}"))),
            };
            if let Some(owner) = locks.get(&lock_id(&metadata)) {
                let holder = owner.and_then(|pid| {
                    let (mut h, _) = self.holder(slot).filter(|(h, _)| h.matches_process(pid))?;
                    (h.ticket.pid, h.nesting_token_hash) = (pid, None);
                    Some(h)
                });
                holders.push((slot, holder));
            }
        }
        Ok(holders)
    }

    pub(super) fn observe_drain(&self) -> Result<Option<String>, String> {
        let _q = self.queue_lock(Access::Read).map_err(|_| "queue-lock")?;
        let locks = observed_flocks().map_err(|_| "proc-locks")?;
        if let Some((slot, _)) = self.local_holders(&locks).map_err(|(_, e)| e)?.first() {
            return Ok(Some(format!("held-slot-{slot}")));
        }
        let Some(route) = self.route else {
            return Ok(None);
        };
        let l = route
            .listing(&self.root, &|m| locks.get(&lock_id(m)).copied())
            .map_err(|_| "route-listing-failed")?;
        let f = &l.fields;
        if let Some(e) = f.get("boat_error").and_then(Value::as_str) {
            return Err(e.into());
        }
        let lease = f
            .get("boat_lease_held")
            .and_then(Value::as_bool)
            .ok_or("lease-unavailable")?;
        let ph = f
            .get("boat")
            .and_then(|b| b.get("phase"))
            .and_then(Value::as_str);
        match ph {
            None | Some("stopped") if !lease && l.holders.is_empty() => Ok(None),
            None | Some("stopped") => Ok(Some("held-capacity".into())),
            Some("creating" | "preparing" | "running" | "stopping" | "cleanup-unknown")
                if lease =>
            {
                Ok(Some("boat-active".into()))
            }
            Some(_) => Err("boat-phase-unresolved".into()),
        }
    }
}

fn command(config: &SlotConfig, options: &RunOptions<'_>, slot: u16, token: &str) -> Command {
    let mut command = Command::new(&options.argv[0]);
    command
        .args(&options.argv[1..])
        .envs(&config.env)
        .env("ROTA_SLOT", slot.to_string())
        .env(NESTING_TOKEN, token);
    let increment = config.nice;
    if increment != 0 {
        // Apply nice in the child so the queue wrapper keeps its original priority.
        crate::platform::nice_on_exec(&mut command, increment);
    }
    command
}

fn run_queued(mut slots: Slots<'_>, options: &RunOptions<'_>) -> Result<u8, Failure> {
    let class = class_for(slots.config, options)?;
    let cwd = std::env::current_dir().map_err(io_failure)?;
    let memory = memory::Request::from_env(
        options.argv,
        &cwd,
        options.quiet_exempt,
        slots
            .config
            .legacy_dir
            .as_ref()
            .map(|dir| dir.join("mem-caps")),
    )
    .map_err(|reason| (2, reason))?;
    let pid = process::id();
    let process_start = proc_start(pid)
        .map_err(io_failure)?
        .ok_or_else(|| io_failure(format!("cannot read {} process identity", slots.program)))?;
    let nesting_token = random()?;
    let initial_limit = memory.limit();
    let placement = match slots.route {
        Some(route) => route.place(&slots.request(options, initial_limit), Stage::Queued),
        None => Placement::Local(None),
    };
    let (remote, fallback) = match placement {
        Placement::Remote => (true, None),
        Placement::Local(fallback) => (false, fallback),
    };
    if let Some(fallback) = &fallback
        && fallback.kind == Kind::Kept
    {
        slots.note_local(&fallback.reason);
    }
    let (mut ticket, mut pending) = {
        let _queue = slots
            .queue_lock(Access::Create)
            .map_err(|e| slots.refuse_queue(e))?;
        let mut ticket = Ticket {
            queued_ns: now_ns(),
            pid,
            class: class.into(),
            cwd: Some(cwd.to_string_lossy().into_owned()),
            argv: options.argv.to_vec(),
            front: options.front,
            quiet_exempt: options.quiet_exempt,
            remote,
            fallback_reason: None,
            legacy: false,
            malformed: false,
            deferred: false,
            kind: None,
        };
        ticket.set_fallback(fallback);
        let pending = slots.enqueue(&ticket).map_err(|e| slots.refuse_queue(e))?;
        slots.log("queue", &ticket, None, None);
        (ticket, Some(pending))
    };
    let poll = std::env::var("ROTA_SLOT_POLL_MS")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .filter(|ms| (1..=5_000).contains(ms))
        .map_or(Duration::from_secs(5), Duration::from_millis);
    let mut source: Option<Value> = None;
    let mut observed = initial_limit;
    let (holder, slot_lock, holder_lock) = loop {
        let limit = memory.limit();
        let limit_changed = limit != observed;
        observed = limit;
        if ticket.remote
            && let Some(route) = slots.route
            && let Placement::Local(fallback) = route.place(
                &slots.request(options, limit),
                Stage::Waiting { limit_changed },
            )
        {
            let _queue = slots
                .queue_lock(Access::Create)
                .map_err(|e| slots.failure(&ticket, e))?;
            ticket.remote = false;
            if let Some(fallback) = &fallback {
                slots.note_local(&fallback.reason);
            }
            ticket.set_fallback(fallback);
            fs::write(
                &pending.as_ref().expect("waiting ticket").path,
                serde_json::to_vec(&ticket).map_err(|e| slots.failure(&ticket, e))?,
            )
            .map_err(|e| slots.failure(&ticket, e))?;
            slots.log("fallback", &ticket, None, None);
        }
        if !ticket.remote
            && !slots.config.local_runner.is_empty()
            && let Some(route) = slots.route
        {
            drop(pending);
            let result = delegate::run(&slots, route, &ticket, source.as_ref());
            slots.log(
                "exit",
                &ticket,
                None,
                Some(result.as_ref().copied().unwrap_or(125)),
            );
            return result;
        }
        {
            let mut queue = Some(
                slots
                    .queue_lock(Access::Create)
                    .map_err(|e| slots.failure(&ticket, e))?,
            );
            let now = now_ns();
            let policy = legacy::policy(slots.config, slots.proc_root)
                .map_err(|e| slots.failure(&ticket, e))?;
            let tickets = slots.tickets(false);
            let competitors = tickets
                .iter()
                .filter(|other| other.legacy || other.key() != ticket.key());
            let ranked = rank(competitors.chain(std::iter::once(&ticket)), &policy, now);
            let own = ranked
                .iter()
                .find(|item| std::ptr::eq(item.ticket, &ticket))
                .expect("rank includes the in-memory ticket");
            if ticket.remote
                && let Some(route) = slots.route
                && remote_ready(&ranked, &ticket, &policy, now)
            {
                let outcome = route.run_remote(
                    &slots.request(options, limit),
                    &mut || {
                        pending.take();
                        queue.take();
                        slots.log("grant", &ticket, None, None);
                    },
                    &mut source,
                );
                if !matches!(outcome, Remote::Wait) {
                    // A route that returns without `granted` must not keep the lock
                    // the fallback below takes again.
                    queue.take();
                }
                if source.as_ref().is_some_and(Value::is_null) {
                    // Refused whatever the outcome: a null that waited could otherwise
                    // reach a delegate payload, where it reads back as no source.
                    slots.log("exit", &ticket, None, Some(125));
                    return Err((125, NULL_SOURCE.into()));
                }
                match outcome {
                    Remote::Wait => (),
                    Remote::Exit { code, memory } => {
                        slots.log_with_memory("exit", &ticket, None, Some(code), memory.as_ref());
                        return Ok(code);
                    }
                    Remote::Failed { reason, memory } => {
                        slots.log_with_memory("exit", &ticket, None, Some(125), memory.as_ref());
                        return Err((125, reason));
                    }
                    Remote::Local(fallback) => {
                        drop(ranked);
                        let reason = fallback.reason.clone();
                        ticket.remote = false;
                        ticket.set_fallback(Some(fallback));
                        if let Some(source) = &source
                            && let Err(reason) = verify(slots.route, source)
                        {
                            ticket.fallback_reason = Some(reason.clone());
                            slots.log("exit", &ticket, None, Some(125));
                            return Err((125, reason));
                        }
                        let _queue = slots
                            .queue_lock(Access::Create)
                            .map_err(|e| slots.failure(&ticket, e))?;
                        // A granted remote ticket left the queue. Restore its original age.
                        if let Some(pending) = &pending {
                            fs::write(
                                &pending.path,
                                serde_json::to_vec(&ticket)
                                    .map_err(|e| slots.failure(&ticket, e))?,
                            )
                            .map_err(|e| slots.failure(&ticket, e))?;
                        } else {
                            pending = Some(
                                slots
                                    .enqueue(&ticket)
                                    .map_err(|e| slots.failure(&ticket, e))?,
                            );
                        }
                        slots.log("fallback", &ticket, None, None);
                        slots.note_local(&reason);
                        continue;
                    }
                }
            }
            let mut grant = None;
            for &slot in &own.slots {
                if !first_for_slot(&ranked, slot)
                    .is_some_and(|first| std::ptr::eq(first, own.ticket))
                {
                    continue;
                }
                let lock = slots
                    .open_slot(slot)
                    .map_err(|e| slots.failure(&ticket, format!("open slot {slot}: {e}")))?;
                if private::lock(&lock, Some(Duration::ZERO))
                    .map_err(|e| slots.failure(&ticket, e))?
                {
                    grant = Some((slot, lock));
                    break;
                }
            }
            if let Some((slot, lock)) = grant {
                let holder = Holder {
                    slot,
                    granted_ns: now_ns(),
                    process_start,
                    pid_namespace: pid_namespace(pid),
                    nesting_token_hash: Some(token_hash(&nesting_token)),
                    ticket,
                };
                let path = slots.holder_path(slot);
                let record =
                    serde_json::to_vec(&holder).map_err(|e| slots.failure(&holder.ticket, e))?;
                let holder_lock = (|| {
                    atomic_write(&path, &record)?;
                    let file = File::open(&path)?;
                    file.try_lock()?;
                    fs::remove_file(&pending.as_ref().expect("waiting ticket").path)?;
                    Ok::<_, io::Error>(file)
                })()
                .map_err(|e| {
                    let _ = fs::remove_file(&path);
                    slots.failure(&holder.ticket, format!("grant slot {slot}: {e}"))
                })?;
                slots.log("grant", &holder.ticket, Some(slot), None);
                quiet::record_job(slots.config, "start", &holder).map_err(|e| {
                    let _ = fs::remove_file(&path);
                    slots.failure(&holder.ticket, format!("quarry record-start: {e}"))
                })?;
                drop(pending);
                break (holder, lock, holder_lock);
            }
        }
        std::thread::sleep(poll);
    };
    let slot = holder.slot;
    let _ = writeln!(
        io::stderr(),
        "{} slot: slot {slot}, pid {pid}",
        slots.program
    );
    let mut child = command(slots.config, options, slot, &nesting_token);
    let status = source
        .as_ref()
        .map_or(Ok(()), |source| {
            verify(slots.route, source).map_err(|e| (125, e))
        })
        .and_then(|()| {
            let fallback = holder.ticket.fallback();
            match (&fallback, slots.route) {
                (Some(fallback), Some(route)) if fallback.kind.routed() => route.run_local(Local {
                    root: &slots.root,
                    command: &mut child,
                    fallback: Some(fallback),
                    source: source.as_ref(),
                    program: slots.program,
                }),
                _ => child.status(),
            }
            .map(exit_code)
            .map_err(|e| {
                let failure = io_failure(format!("cannot start {}: {e}", options.argv[0]));
                if holder.ticket.routed() {
                    (125, failure.1)
                } else {
                    failure
                }
            })
        });
    let cleanup = (|| {
        let _queue = slots.queue_lock(Access::Create)?;
        slots.log(
            "exit",
            &holder.ticket,
            Some(slot),
            Some(status.as_ref().map_or_else(|error| error.0, |code| *code)),
        );
        if let Err(e) = quiet::record_job(slots.config, "end", &holder) {
            let p = slots.program;
            let _ = writeln!(io::stderr(), "{p} slot: quarry record-end: {e}");
        }
        let removed = fs::remove_file(slots.holder_path(slot));
        drop(holder_lock);
        drop(slot_lock);
        removed
    })();
    if let Err(e) = cleanup {
        let _ = writeln!(
            io::stderr(),
            "{} slot: cannot remove holder for slot {slot}: {e}",
            slots.program
        );
    }
    status
}

fn list(
    mut slots: Slots<'_>,
    json: bool,
    observe: impl FnOnce() -> io::Result<ObservedFlocks>,
    mut out: impl Write,
) -> Result<u8, Failure> {
    let queue = slots.queue_lock(Access::Read).map_err(io_failure)?;
    let locks = observe().map_err(|e| io_failure(format!("cannot read /proc/locks: {e}")))?;
    let now = now_ns();
    let policy = legacy::policy(slots.config, slots.proc_root).map_err(io_failure)?;
    let tickets = slots.tickets(true);
    let ranked = rank(&tickets, &policy, now);
    let lock_owner = |metadata: &fs::Metadata| locks.get(&lock_id(metadata)).copied();
    let route = match slots.route {
        Some(route) => route
            .listing(&slots.root, &lock_owner)
            .map_err(io_failure)?,
        None => Listing::default(),
    };
    let holders = slots.local_holders(&locks)?;
    drop(queue);
    if json {
        let mut holders: Vec<_> = holders
            .into_iter()
            .map(|(slot, holder)| {
                holder.map_or_else(
                    || Ok(serde_json::json!({"slot": slot})),
                    serde_json::to_value,
                )
            })
            .collect::<Result<_, _>>()
            .map_err(io_failure)?;
        for holder in &mut holders {
            if holder.get("pid").is_some() {
                holder["where"] = "local".into();
            }
        }
        holders.extend(route.holders);
        let waiters: Vec<_> = ranked
            .iter()
            .filter(|item| !route.busy.contains(&item.ticket.pid))
            .map(|item| {
                let mut entry = serde_json::to_value(item.ticket)?;
                entry["where"] = slots.place_name(item.ticket).into();
                entry["slots"] = serde_json::to_value(&item.slots)?;
                Ok(entry)
            })
            .collect::<Result<_, serde_json::Error>>()
            .map_err(io_failure)?;
        let mut output = serde_json::json!({"holders": holders, "waiters": waiters});
        output
            .as_object_mut()
            .expect("a JSON object")
            .extend(route.fields);
        writeln!(out, "{output}").map_err(io_failure)?;
    } else {
        for line in &route.lines {
            writeln!(out, "{line}").map_err(io_failure)?;
        }
        for (slot, holder) in holders {
            match holder {
                Some(holder) => writeln!(
                    out,
                    "slot {slot} held {}",
                    describe(&holder.ticket, now.saturating_sub(holder.granted_ns))
                ),
                None => writeln!(out, "slot {slot} occupied"),
            }
            .map_err(io_failure)?;
        }
        for item in ranked {
            writeln!(
                out,
                "waiting {} slots={:?}",
                describe(item.ticket, now.saturating_sub(item.ticket.queued_ns)),
                item.slots
            )
            .map_err(io_failure)?;
        }
    }
    Ok(0)
}

/// A route handed back a `null` source, which the payload file cannot tell from none.
const NULL_SOURCE: &str = "route-source-null";

/// Checks a prepared source through the route that made it. A source only exists when a
/// route handed one back, so a missing route or a `null` source is refused.
pub(crate) fn verify(route: Option<&dyn Route>, source: &Value) -> Result<(), String> {
    if source.is_null() {
        return Err(NULL_SOURCE.into());
    }
    route
        .ok_or("local source needs the host's slot route")?
        .verify(source)
}

fn describe(ticket: &Ticket, age_ns: u64) -> String {
    format!(
        "pid={} class={} age={}s {} {}",
        ticket.pid,
        ticket.class,
        age_ns / SECOND,
        ticket.cwd.as_deref().unwrap_or("?"),
        ticket.argv.join(" ")
    )
}

pub fn run(
    config: &Config,
    options: Options<'_>,
    host: &crate::cli::Host<'_>,
) -> Result<u8, Failure> {
    run_with_config_file(config, options, host, None)
}

pub(crate) fn run_with_config_file(
    config: &Config,
    options: Options<'_>,
    host: &crate::cli::Host<'_>,
    config_file: Option<&Path>,
) -> Result<u8, Failure> {
    let root = state_dir(&config.state_file).join("slots");
    if matches!(options, Options::Run(_))
        && let Some(route) = host.route
        && config.slots.routed()
    {
        private::directory(&state_dir(&config.state_file), "slot").map_err(io_failure)?;
        for child in ["", "queue", "holders"] {
            private::directory(&root.join(child), "slot").map_err(io_failure)?;
        }
        private::directory(&root.join(route.name()), route.name()).map_err(io_failure)?;
    }
    let slots = Slots {
        config: &config.slots,
        config_file,
        program: host.program,
        reinvoke: host.reinvoke,
        route: host.route,
        proc_root: host.proc_root,
        queue: root.join("queue"),
        root,
        warned: HashSet::new(),
    };
    match options {
        Options::Run(options)
            if slots.nested()
                || (options.class.is_none()
                    && nix_without_slot(
                        &options.argv.iter().map(String::as_str).collect::<Vec<_>>(),
                    )) =>
        {
            Err(io_failure(
                Command::new(&options.argv[0])
                    .args(&options.argv[1..])
                    .exec(),
            ))
        }
        Options::Run(options) => run_queued(slots, &options),
        Options::List { json } => list(slots, json, observed_flocks, io::stdout().lock()),
        Options::Quiet(args) => quiet::run(Some(&slots), args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_slots<'a>(config: &'a SlotConfig, dir: &Path) -> Slots<'a> {
        Slots {
            config,
            config_file: None,
            program: "rota",
            reinvoke: &[],
            route: None,
            proc_root: Path::new("/proc"),
            root: dir.to_path_buf(),
            queue: dir.to_path_buf(),
            warned: HashSet::new(),
        }
    }

    fn write_stale(dir: &Path) -> PathBuf {
        let stale = ticket(2 * SECOND, "run", "/projects/stale");
        let path = dir.join(format!("{}-{}.json", stale.queued_ns, stale.pid));
        fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();
        path
    }

    fn list_waiters(dir: &Path, f: impl FnOnce() -> io::Result<ObservedFlocks>) -> Vec<Value> {
        let mut out = Vec::new();
        let res = list(test_slots(&SlotConfig::default(), dir), true, f, &mut out);
        assert_eq!(res, Ok(0));
        let mut body: Value = serde_json::from_slice(&out).unwrap();
        serde_json::from_value(body["waiters"].take()).unwrap()
    }

    #[test]
    fn listing_fails_without_output_when_lock_table_is_unreadable() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        // A read-only queue lock still serves a listing, which never re-modes it.
        let lock = directory.path().join(".lock");
        fs::write(&lock, "").unwrap();
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o444)).unwrap();
        let mut out = Vec::new();
        let error = list(
            test_slots(&SlotConfig::default(), directory.path()),
            true,
            || Err(ErrorKind::PermissionDenied.into()),
            &mut out,
        )
        .unwrap_err();
        assert_eq!(error.0, 1);
        assert!(error.1.contains("cannot read /proc/locks"));
        assert!(out.is_empty());
        assert_eq!(fs::metadata(&lock).unwrap().mode() & 0o777, 0o444);
    }

    #[test]
    fn listing_detects_live_waiter_via_try_lock_shared_when_lock_table_misses_it() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".lock"), "").unwrap();
        let config = SlotConfig::default();
        let live = ticket(SECOND, "run", "/projects/live");
        let _pending = test_slots(&config, dir.path()).enqueue(&live).unwrap();
        let stale_path = write_stale(dir.path());
        let waiters = list_waiters(dir.path(), || Ok(ObservedFlocks::new()));
        assert_eq!(waiters.len(), 1);
        assert_eq!(waiters[0]["queued_ns"], live.queued_ns);
        assert_eq!(waiters[0]["pid"], live.pid);
        assert!(File::open(&stale_path).unwrap().try_lock().is_ok());
    }

    #[test]
    fn listing_ignores_shared_locked_stale_ticket_observed_in_proc_locks() {
        let dir = tempfile::tempdir().unwrap();
        let stale_path = write_stale(dir.path());
        let shared = File::open(&stale_path).unwrap();
        shared.try_lock_shared().unwrap();
        let locks = HashMap::from([(lock_id(&shared.metadata().unwrap()), Some(process::id()))]);
        assert!(list_waiters(dir.path(), || Ok(locks)).is_empty());
        drop(shared);
        assert!(File::open(&stale_path).unwrap().try_lock().is_ok());
    }

    #[test]
    fn writer_cleans_shared_locked_stale_ticket_while_keeping_live_waiter() {
        let dir = tempfile::tempdir().unwrap();
        let stale_path = write_stale(dir.path());
        let shared = File::open(&stale_path).unwrap();
        shared.try_lock_shared().unwrap();
        let config = SlotConfig::default();
        let mut slots = test_slots(&config, dir.path());
        let _queue = slots.queue_lock(Access::Create).unwrap();
        let live = ticket(SECOND, "run", "/projects/live");
        let _pending = slots.enqueue(&live).unwrap();
        let tickets = slots.tickets(false);
        assert_eq!(tickets.len(), 1);
        assert_eq!(tickets[0].key(), live.key());
        assert!(!stale_path.exists());
        drop(shared);
    }

    #[test]
    fn dry_run_word_must_be_an_option_to_a_nix_build() {
        for args in [
            &["nix", "build", "--out-link", "--dry-run"][..],
            &["nix", "build", "--", "--dry-run"],
            &["sh", "-c", "nix build --dry-run; cargo test"],
            &["sh", "-c", "cd . && nix build --dry-run && cargo test"],
            &["sh", "-c", "nix --option test 'value --dry-run' build"],
            &["bash", "-c", "nix build --dry-run $(cargo test)"],
        ] {
            assert!(!nix_without_slot(args));
        }
    }

    pub(super) fn ticket(queued_ns: u64, class: &str, cwd: &str) -> Ticket {
        Ticket {
            queued_ns,
            pid: 42,
            class: class.into(),
            cwd: Some(cwd.into()),
            argv: Vec::new(),
            front: false,
            quiet_exempt: false,
            remote: false,
            fallback_reason: None,
            legacy: false,
            malformed: false,
            deferred: false,
            kind: None,
        }
    }

    const GREEN_PRESSURE: load_repro::Pressure = load_repro::Pressure {
        mem_available_kib: load_repro::MIN_MEM_AVAILABLE_KIB,
        io_psi_avg60: 0.0,
        mem_psi_avg60: 0.0,
    };

    #[test]
    fn yield_priority_expires_at_the_default_cap() {
        let config = SlotConfig::default();
        let mut policy = legacy::policy(&config, Path::new("/proc")).unwrap();
        policy.yield_roots.push("/projects/lower".into());
        let tickets = [
            ticket(SECOND, "run", "/projects/lower/subdir"),
            ticket(2 * SECOND, "run", "/projects/lower-neighbor"),
        ];
        let cap = tickets[0].queued_ns + 30 * 60 * SECOND;
        assert_eq!(
            first_for_slot(&rank(&tickets, &policy, cap - 1), 1)
                .unwrap()
                .queued_ns,
            tickets[1].queued_ns
        );
        assert_eq!(
            first_for_slot(&rank(&tickets, &policy, cap), 1)
                .unwrap()
                .queued_ns,
            tickets[0].queued_ns
        );
    }

    #[test]
    fn yielding_waiters_keep_fifo_without_a_competitor() {
        let config = SlotConfig::default();
        let mut policy = legacy::policy(&config, Path::new("/proc")).unwrap();
        policy.yield_roots.push("/projects/lower".into());
        let tickets = [
            ticket(2 * SECOND, "run", "/projects/lower/a"),
            ticket(SECOND, "run", "/projects/lower/b"),
        ];
        let ranked = rank(&tickets, &policy, 3 * SECOND);
        assert_eq!(first_for_slot(&ranked, 1).unwrap().queued_ns, SECOND);
        assert_eq!(
            ranked.iter().map(|item| item.priority).collect::<Vec<_>>(),
            [3, 3]
        );
    }

    #[test]
    fn configured_yield_cap_and_empty_default() {
        let directory = tempfile::tempdir().unwrap();
        let config = SlotConfig {
            legacy_dir: Some(directory.path().into()),
            ..SlotConfig::default()
        };
        fs::write(directory.path().join("yield-roots"), "/projects/lower").unwrap();
        let cap_file = directory.path().join("yield-max-minutes");
        let tickets = [
            ticket(SECOND, "run", "/projects/lower"),
            ticket(2 * SECOND, "run", "/projects/higher"),
        ];
        for (text, minutes) in [("2\n", 2), ("\n", 30)] {
            fs::write(&cap_file, text).unwrap();
            let policy = legacy::policy_with(&config, || Ok(GREEN_PRESSURE)).unwrap();
            let cap = SECOND + minutes * 60 * SECOND;
            assert_eq!(
                first_for_slot(&rank(&tickets, &policy, cap - 1), 1)
                    .unwrap()
                    .queued_ns,
                2 * SECOND
            );
            assert_eq!(
                first_for_slot(&rank(&tickets, &policy, cap), 1)
                    .unwrap()
                    .queued_ns,
                SECOND
            );
        }
    }

    #[test]
    fn quiet_exemption_jumps_older_eligible_waiter() {
        let config = SlotConfig::default();
        let policy = legacy::policy(&config, Path::new("/proc")).unwrap();
        let mut tickets = [
            ticket(SECOND, "nix", "/projects/normal"),
            ticket(2 * SECOND, "nix", "/projects/normal"),
        ];
        tickets[1].quiet_exempt = true;
        let ranked = rank(&tickets, &policy, 3 * SECOND);
        assert!(first_for_slot(&ranked, 1).is_none());
        assert!(first_for_slot(&ranked, 2).unwrap().quiet_exempt);
    }

    #[test]
    fn policy_expires_at_the_epoch_second() {
        let config = SlotConfig::default();
        let mut policy = legacy::policy(&config, Path::new("/proc")).unwrap();
        policy.guard.quiet_until = 2;
        policy.one_until = 3;
        policy.extra_until = 4;
        let tickets = [ticket(0, "nix", "/projects/normal")];
        assert!(rank(&tickets, &policy, 2 * SECOND - 1)[0].slots.is_empty());
        assert_eq!(rank(&tickets, &policy, 2 * SECOND)[0].slots, [1]);
        assert_eq!(rank(&tickets, &policy, 3 * SECOND)[0].slots, [2, 3]);
        assert_eq!(rank(&tickets, &policy, 4 * SECOND)[0].slots, [2]);
    }

    #[test]
    fn docs_only_and_landing_priority_during_quiet_and_open_admission() {
        let config = SlotConfig::default();
        let mut policy = legacy::policy(&config, Path::new("/proc")).unwrap();
        policy.guard.quiet_until = 100;
        policy.priority_roots.push("/work/quarry".into());
        let mut docs = ticket(2 * SECOND, "nix", "/work/eon-overseer-land-91");
        docs.argv = ["nix", "build", "--no-link", ".#checks.x86_64-linux.lint"]
            .map(Into::into)
            .into();
        let quiet_t = [
            ticket(SECOND, "run", "/work/eon-builder-a"),
            docs,
            ticket(3 * SECOND, "run", "/work/eon-overseer-land-91"),
            ticket(4 * SECOND, "run", "/work/quarry/app"),
        ];
        let rq = rank(&quiet_t, &policy, 50 * SECOND);
        let slots_of = |q: u64| {
            rq.iter()
                .find(|r| r.ticket.queued_ns == q)
                .unwrap()
                .slots
                .clone()
        };
        assert_eq!(slots_of(2 * SECOND), [2]);
        assert_eq!(slots_of(4 * SECOND), [1, 2]);
        assert!(slots_of(SECOND).is_empty());
        assert!(slots_of(3 * SECOND).is_empty());
        policy.guard.quiet_until = 0;
        let open_t = [
            ticket(SECOND, "run", "/work/eon-builder-a"),
            ticket(3 * SECOND, "run", "/work/eon-overseer-land-91"),
            ticket(4 * SECOND, "run", "/work/quarry/app"),
        ];
        let order: Vec<_> = rank(&open_t, &policy, 50 * SECOND)
            .iter()
            .map(|r| r.ticket.queued_ns)
            .collect();
        assert_eq!(order, [4 * SECOND, 3 * SECOND, SECOND]);
    }

    #[test]
    fn standalone_slots_without_legacy_dir_skip_fleet_host_pressure() {
        let config = SlotConfig::default();
        let policy = legacy::policy_with(&config, || Err(ErrorKind::NotFound.into())).unwrap();
        assert!(policy.pressure.is_none());
        let ordinary = ticket(SECOND, "run", "/projects/normal");
        assert_eq!(rank([&ordinary], &policy, 2 * SECOND)[0].slots, [1, 2]);
        let mut remote = ticket(SECOND, "run", "/projects/normal");
        remote.remote = true;
        let ranked = rank([&remote], &policy, 2 * SECOND);
        assert!(remote_ready(&ranked, &remote, &policy, 2 * SECOND));
    }

    #[test]
    fn fleet_state_dir_without_legacy_dir_imports_only_quiet_policy() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("pressure-hold-until"), "999\n").unwrap();
        fs::write(dir.path().join("load-hold-until"), "999\n").unwrap();
        let mut config = SlotConfig::default();
        config.quiet.fleet_state_dir = Some(dir.path().into());
        let ordinary = ticket(SECOND, "run", "/projects/normal");
        let policy = legacy::policy_with(&config, || Err(ErrorKind::NotFound.into())).unwrap();
        assert_eq!(policy.guard, load_repro::PolicyState::default());
        assert_eq!(rank([&ordinary], &policy, 2 * SECOND)[0].slots, [1, 2]);
        fs::write(dir.path().join("quiet-until"), "10\n").unwrap();
        let policy = legacy::policy_with(&config, || Err(ErrorKind::NotFound.into())).unwrap();
        assert_eq!(policy.guard.quiet_until, 10);
        assert_eq!(policy.guard.pressure_hold_until, 0);
        assert_eq!(policy.guard.load_hold_until, 0);
        assert!(rank([&ordinary], &policy, 2 * SECOND)[0].slots.is_empty());
    }

    #[test]
    fn native_quiet_exempt_never_bypasses_live_pressure_or_host_guards() {
        let dir = tempfile::tempdir().unwrap();
        let config = SlotConfig {
            legacy_dir: Some(dir.path().into()),
            ..SlotConfig::default()
        };
        let mut exempt = ticket(SECOND, "run", "/projects/normal");
        exempt.quiet_exempt = true;
        let mut remote_exempt = ticket(SECOND, "run", "/projects/normal");
        remote_exempt.quiet_exempt = true;
        remote_exempt.remote = true;

        // pressure-hold-until = 0, live MemAvailable = 5 GiB -> native quiet-exempt refused.
        let mut policy = legacy::policy_with(&config, || {
            Ok(load_repro::Pressure {
                mem_available_kib: 5 * 1024 * 1024,
                ..GREEN_PRESSURE
            })
        })
        .unwrap();
        assert!(rank([&exempt], &policy, 2 * SECOND)[0].slots.is_empty());
        let r = rank([&remote_exempt], &policy, 2 * SECOND);
        assert!(!remote_ready(&r, &remote_exempt, &policy, 2 * SECOND));

        // Green live pressure, but pressure-hold-until or load-hold-until active -> refused.
        policy.pressure = Some(GREEN_PRESSURE);
        policy.guard.pressure_hold_until = 10;
        assert!(rank([&exempt], &policy, 2 * SECOND)[0].slots.is_empty());
        policy.guard.pressure_hold_until = 0;
        policy.guard.load_hold_until = 10;
        assert!(rank([&exempt], &policy, 2 * SECOND)[0].slots.is_empty());

        // Valid quiet-until only -> exempt admitted, ordinary held.
        policy.guard.load_hold_until = 0;
        policy.guard.quiet_until = 10;
        assert_eq!(rank([&exempt], &policy, 2 * SECOND)[0].slots, [1, 2]);
        let r = rank([&remote_exempt], &policy, 2 * SECOND);
        assert!(remote_ready(&r, &remote_exempt, &policy, 2 * SECOND));

        // Unreadable /proc fails closed for native admission when legacy_dir is set.
        assert!(legacy::policy_with(&config, || Err(ErrorKind::PermissionDenied.into())).is_err());
    }

    #[test]
    fn deferred_legacy_tb_ticket_does_not_block_native_waiters() {
        let dir = tempfile::tempdir().unwrap();
        let queue = dir.path().join("queue");
        fs::create_dir_all(&queue).unwrap();
        let pid = process::id();
        let start = proc_start(pid).unwrap().unwrap();
        let legacy_name = format!("1000.{pid}.run");
        fs::write(queue.join(&legacy_name), format!("{start}\n")).unwrap();
        fs::write(
            queue.join(format!("{legacy_name}.tb")),
            "/tmp/load-repro.lock\n",
        )
        .unwrap();

        let legacy_tickets = legacy::tickets(Some(dir.path()));
        assert_eq!(legacy_tickets.len(), 1);
        assert!(legacy_tickets[0].deferred);
        let native = ticket(2000, "run", "/projects/normal");
        let config = SlotConfig::default();
        let policy = legacy::policy(&config, Path::new("/proc")).unwrap();
        let ranked = rank([&legacy_tickets[0], &native], &policy, 3000);
        assert_eq!(first_for_slot(&ranked, 1).unwrap().queued_ns, 2000);
        assert_eq!(first_for_slot(&ranked, 2).unwrap().queued_ns, 2000);
    }

    #[test]
    fn native_slot_records_quarry_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let fleet = dir.path().join("fleet");
        fs::create_dir_all(&fleet).unwrap();
        let (d, f) = (dir.path().display(), fleet.display());
        let c = std::env::current_dir().unwrap();
        let toml = format!(
            "state_file='{d}/state/anchor'\nlog_file='{d}/log.jsonl'\n[slots.quiet]\nfleet_state_dir='{f}'\npriority_roots=['{}']\n\
             [[backends]]\nname='b'\nroles=['implement']\nguard=['false']\nallow_unknown_quota=true\n\
             [backends.commands]\nmedium=['false','{{prompt}}']\nhigh=['false','{{prompt}}']\n",
            c.display()
        );
        let mut cfg = Config::parse(&toml, "rota").unwrap();
        let sess = |_: std::time::Instant| Err("none".into());
        let (host, argv) = (crate::cli::Host::rota(&sess), vec!["true".into()]);
        let go = |c: &Config, argv: &[String]| {
            let o = RunOptions {
                class: Some("run"),
                front: false,
                quiet_exempt: false,
                argv,
            };
            run_with_config_file(c, Options::Run(o), &host, None)
        };
        assert_eq!(go(&cfg, &argv).unwrap(), 0);
        let qlog = fleet.join("quarry-quiet-pass.jsonl");
        let txt = fs::read_to_string(&qlog).unwrap();
        let p = |l| serde_json::from_str::<Value>(l).unwrap();
        let evs: Vec<_> = txt.lines().map(p).collect();
        assert!(evs.len() == 2 && evs[0]["event"] == "start" && evs[1]["event"] == "end");
        assert!(evs[0]["run_key"] == evs[1]["run_key"] && evs[0]["proc_start"].as_u64().is_some());
        let sent = dir.path().join("no-rec");
        let mode = std::os::unix::fs::PermissionsExt::from_mode;
        let sh = vec!["sh".into(), "-c".into(), format!(": > {}", sent.display())];
        fs::set_permissions(&qlog, mode(0o400)).unwrap();
        assert!(go(&cfg, &sh).unwrap_err().0 == 1 && !sent.exists());
        cfg.slots.quiet.priority_roots = vec![PathBuf::from("/nonexistent/quarry-other")];
        let ok = go(&cfg, &argv).unwrap() == 0;
        assert!(ok && fs::read_to_string(&qlog).unwrap().lines().count() == 2);
        fs::set_permissions(&qlog, mode(0o600)).unwrap();
    }
}
