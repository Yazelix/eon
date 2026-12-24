use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[serde(alias = "builder")]
    Implement,
    #[serde(alias = "reviewer")]
    Review,
    /// A lead launch: exempt from the quota gate, admitted only by `launch`.
    Lead,
}

impl Role {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "implement" | "builder" => Some(Self::Implement),
            "review" | "reviewer" => Some(Self::Review),
            "lead" => Some(Self::Lead),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Implement => "implement",
            Self::Review => "review",
            Self::Lead => "lead",
        }
    }
}

/// Deserializes a role-keyed table, rejecting duplicate canonical/alias keys.
pub(crate) fn deserialize_role_map<'de, D: serde::Deserializer<'de>, V: Deserialize<'de>>(
    d: D,
) -> Result<BTreeMap<Role, V>, D::Error> {
    struct Visitor<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Visitor<V> {
        type Value = BTreeMap<Role, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a role-keyed table")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut m: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((role, value)) = m.next_entry::<Role, V>()? {
                if out.insert(role, value).is_some() {
                    return Err(serde::de::Error::custom(format!(
                        "duplicate role `{}`",
                        role.name()
                    )));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Visitor(std::marker::PhantomData))
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Medium,
    High,
}
impl Level {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Unknown keys fail the whole file (EON-C40 Stability tiers), so a shared file gains a key only
/// after every reader is upgraded.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub state_file: PathBuf,
    pub log_file: PathBuf,
    pub fallback: Option<String>,
    pub popup_backend: Option<String>,
    /// Optional absolute path to a model-catalog TOML file (fleet/experimental; read only on `--model`).
    pub catalog: Option<PathBuf>,
    /// How long `--wait` sleeps between admission attempts, at most; 1 to 3600, default 60.
    pub wait_retry_seconds: Option<u64>,
    #[serde(default)]
    pub run: RunEnv,
    #[serde(default)]
    pub slots: SlotConfig,
    pub backends: Vec<Backend>,
    #[serde(default)]
    pub projects: BTreeMap<String, crate::projects::Project>,
    #[serde(default)]
    pub cleanup: crate::cleanup::Cleanup,
    #[serde(default)]
    pub inbox: crate::inbox::InboxConfig,
    #[serde(default)]
    pub pane: PaneConfig,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaneConfig {
    pub wrapper: Vec<String>,
    pub check_seconds: u64,
}
impl Default for PaneConfig {
    fn default() -> Self {
        Self {
            wrapper: Vec::new(),
            check_seconds: 90,
        }
    }
}
impl PaneConfig {
    pub fn validate(&self) -> Result<(), String> {
        let bad_w = !self.wrapper.is_empty()
            && (!command_valid(&self.wrapper)
                || crate::command::has_pane_placeholder(&self.wrapper[0]));
        if !(2..=3600).contains(&self.check_seconds) || bad_w {
            return Err("invalid [pane]: check_seconds 2..=3600 and valid wrapper without placeholders in program".into());
        }
        Ok(())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuietConfig {
    pub fleet_state_dir: Option<PathBuf>,
    pub priority_roots: Vec<PathBuf>,
    pub wake_command: Option<Vec<String>>,
}

impl QuietConfig {
    pub fn validate(&self) -> Result<(), String> {
        let abs = |p: &PathBuf| p.is_absolute();
        if !self.fleet_state_dir.as_ref().is_none_or(abs)
            || !self.priority_roots.iter().all(abs)
            || !self.wake_command.as_ref().is_none_or(|c| command_valid(c))
        {
            return Err("invalid [slots.quiet] paths or wake_command".into());
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SlotConfig {
    pub count: u16,
    pub nice: i32,
    pub env: BTreeMap<String, String>,
    pub classes: Vec<SlotClass>,
    pub lock_files: Vec<PathBuf>,
    pub legacy_dir: Option<PathBuf>,
    pub local_runner: Vec<String>,
    pub quiet: QuietConfig,
    /// `[slots.boat]`: the slot route's own keys, opaque to rota and read by the host's
    /// route ([`crate::slots::Route::check_config`]).
    pub boat: toml::Table,
}

impl Default for SlotConfig {
    fn default() -> Self {
        Self {
            count: 2,
            nice: 19,
            env: BTreeMap::new(),
            classes: Vec::new(),
            lock_files: Vec::new(),
            legacy_dir: None,
            local_runner: Vec::new(),
            quiet: QuietConfig::default(),
            boat: toml::Table::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotClass {
    pub name: String,
    #[serde(default)]
    pub match_argv: Vec<Vec<String>>,
    pub slots: Vec<u16>,
}

impl SlotConfig {
    /// The keys only a host's slot route acts on, when they would act: `[slots.boat]` that
    /// permits a shape, and a nonempty `slots.local_runner`. An inert table is left out:
    /// it keeps Boat off under `eon agent` too.
    pub fn route_keys(&self) -> Vec<&'static str> {
        let mut keys = Vec::new();
        if self
            .boat
            .get("allow_shapes")
            .and_then(toml::Value::as_array)
            .is_some_and(|shapes| !shapes.is_empty())
        {
            keys.push("[slots.boat]");
        }
        if !self.local_runner.is_empty() {
            keys.push("slots.local_runner");
        }
        keys
    }

    /// Whether a host's slot route has anything to do.
    pub fn routed(&self) -> bool {
        !self.route_keys().is_empty()
    }

    fn validate(&self) -> Result<(), String> {
        if self.count == 0 || self.count == u16::MAX || !(0..=19).contains(&self.nice) {
            return Err("slots need a positive count below 65535 and nice from 0 to 19".into());
        }
        let paths = self.lock_files.iter().collect::<BTreeSet<_>>();
        if (self.legacy_dir.is_some() && paths.is_empty())
            || (!paths.is_empty()
                && (paths.len() != self.lock_files.len()
                    || !(self.count as usize..=self.count as usize + 1).contains(&paths.len())
                    || paths.iter().any(|p| !p.is_absolute())))
        {
            return Err("slots.lock_files needs one unique absolute path per slot, with an optional extra slot".into());
        }
        if self.legacy_dir.as_ref().is_some_and(|p| !p.is_absolute()) {
            return Err("slots.legacy_dir must be absolute".into());
        }
        self.quiet.validate()?;
        if !self.local_runner.is_empty() && !command_valid(&self.local_runner) {
            return Err("slots.local_runner must be a nonempty command prefix".into());
        }
        if self
            .env
            .iter()
            .any(|(key, value)| key.is_empty() || key.contains(['=', '\0']) || value.contains('\0'))
        {
            return Err("invalid slots.env entry".into());
        }
        let mut names = BTreeSet::new();
        for (i, class) in self.classes.iter().enumerate() {
            if class.name.is_empty()
                || !class
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                || !names.insert(&class.name)
                || class.slots.is_empty()
                || class.slots.iter().any(|n| !(1..=self.count).contains(n))
                || class.slots.iter().collect::<BTreeSet<_>>().len() != class.slots.len()
                || class
                    .match_argv
                    .iter()
                    .any(|pattern| !command_valid(pattern))
                || (class.match_argv.is_empty() != (i + 1 == self.classes.len()))
            {
                return Err(format!(
                    "invalid slot class {:?}: use unique names and valid slots, with a final class without match_argv",
                    class.name
                ));
            }
        }
        Ok(())
    }
}

/// Environment changes for headless runs only; checks never see them.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunEnv {
    #[serde(default)]
    pub unset_env: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    #[serde(deserialize_with = "deserialize_role_map")]
    pub commands: BTreeMap<Role, Vec<String>>,
    pub stdin: Stdin,
    pub efforts: Vec<String>,
    pub default_effort: String,
    pub add_dir: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stdin {
    Brief,
    Null,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backend {
    pub name: String,
    /// The subscription account this backend draws on; backends that share one account
    /// declare the same name. Defaults to the backend's own name.
    pub account: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub roles: Vec<Role>,
    pub commands: BTreeMap<Level, Vec<String>>,
    pub popup_command: Option<Vec<String>>,
    /// The `{add_dirs}` template of the level commands; `run` commands use `run.add_dir`.
    pub add_dir: Option<Vec<String>>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub unset_env: Vec<String>,
    pub guard: Vec<String>,
    #[serde(default)]
    pub required_files: Vec<PathBuf>,
    #[serde(default)]
    pub excluded_roots: Vec<PathBuf>,
    pub account_check: Option<Vec<String>>,
    pub quota: Option<Reader>,
    #[serde(default)]
    pub allow_unknown_quota: bool,
    #[serde(default, deserialize_with = "deserialize_role_map")]
    pub limits: BTreeMap<Role, Limits>,
    pub cap: Option<Cap>,
    pub trusted_settings: Option<PathBuf>,
    #[serde(default)]
    pub prepare: Vec<Vec<String>>,
    pub run: Option<Run>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reader {
    pub command: Option<Vec<String>>,
    pub parser: Parser,
    pub agy_group: Option<String>,
    pub timeout_seconds: Option<u64>,
    pub refresh: Option<Vec<String>>,
    #[serde(default = "refresh_timeout")]
    pub refresh_timeout_seconds: u64,
    /// Windows this account does not have: a limit naming one does not hold when it is missing.
    #[serde(default)]
    pub absent_windows: Vec<String>,
    /// Maximum age in seconds for limited backends and CodexBar readers.
    /// Uses [`DEFAULT_MAX_AGE_SECONDS`] when unset.
    pub max_age_seconds: Option<u64>,
}

/// Default maximum age for limited backends and CodexBar readers.
pub const DEFAULT_MAX_AGE_SECONDS: u64 = 600;

/// How long a stale Claude reading (a newer poll failed) still admits a limited backend, in
/// place of `max_age_seconds`. Fixed: Lucca's approved rule of 2026-11-19 names it (EON-C40).
pub const STALE_BOUND_SECONDS: u64 = 1800;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parser {
    Agy,
    ClaudeText,
    ClaudeJson,
    Codexbar,
    EonCodex,
    EonClaude,
    RemainingJson,
}

impl Parser {
    pub fn native(self) -> bool {
        matches!(self, Self::EonCodex | Self::EonClaude)
    }
}

impl Reader {
    pub fn timeout_seconds(&self) -> u64 {
        self.timeout_seconds.unwrap_or_else(timeout)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    #[serde(default)]
    pub min_remaining: BTreeMap<String, f64>,
    #[serde(default)]
    pub max_used: BTreeMap<String, f64>,
    #[serde(default)]
    pub strictly_above_min: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cap {
    pub max: usize,
    pub executable: String,
    #[serde(default)]
    pub runtime_executables: Vec<PathBuf>,
    pub script: Option<PathBuf>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub exclude_args: Vec<String>,
}

fn yes() -> bool {
    true
}
fn refresh_timeout() -> u64 {
    90
}
fn timeout() -> u64 {
    30
}

fn command_valid(command: &[String]) -> bool {
    command.first().is_some_and(|s| !s.is_empty()) && command.iter().all(|s| !s.contains('\0'))
}

impl Backend {
    /// The account this backend's quota describes.
    pub fn account(&self) -> &str {
        self.account.as_deref().unwrap_or(&self.name)
    }

    /// Whether this backend sets limits, so its admissions consume quota observations.
    pub fn limited(&self) -> bool {
        !self.limits.is_empty()
    }

    pub(crate) fn uses_codexbar(&self) -> bool {
        self.quota
            .as_ref()
            .is_some_and(|reader| matches!(reader.parser, Parser::Codexbar))
    }

    /// Maximum observation age for limited backends and CodexBar readers.
    pub fn max_age_seconds(&self) -> Option<u64> {
        (self.limited() || self.uses_codexbar()).then(|| {
            self.quota
                .as_ref()
                .and_then(|reader| reader.max_age_seconds)
                .unwrap_or(DEFAULT_MAX_AGE_SECONDS)
        })
    }

    /// The windows its reader declares absent.
    pub fn absent_windows(&self) -> &[String] {
        self.quota
            .as_ref()
            .map_or(&[], |reader| reader.absent_windows.as_slice())
    }

    pub fn popup_command(&self) -> Option<Vec<String>> {
        if let Some(command) = &self.popup_command {
            return Some(command.clone());
        }
        let executable = self.commands.get(&Level::High)?.first()?;
        let tail: &[&str] = match Path::new(executable).file_name()?.to_str()? {
            "codex" => &["resume", "--no-daemon"],
            "agy" | "claude" | "grok" | "opencode" | "pi" => &[],
            _ => return None,
        };
        Some(
            std::iter::once(executable.clone())
                .chain(tail.iter().map(|s| s.to_string()))
                .collect(),
        )
    }
}

fn run_valid(run: &Run) -> bool {
    let shape = crate::command::Shape {
        prompt: false,
        add_dirs: run.add_dir.is_some(),
        overlay_and_name: true,
    };
    !run.commands.is_empty()
        && run.commands.values().all(|c| {
            command_valid(c)
                && crate::command::problem(c, shape).is_none()
                && (run.stdin == Stdin::Brief || c.iter().any(|a| a.contains("{brief}")))
        })
        && run.efforts.iter().all(|e| {
            !e.is_empty()
                && e.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        && run.efforts.contains(&run.default_effort)
        && run
            .add_dir
            .as_ref()
            .is_none_or(|template| crate::command::template_valid(template))
}

impl Config {
    /// Parses and validates a configuration; `program` names the host in error messages.
    pub fn parse(text: &str, program: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|e| {
            let error = e.to_string();
            if e.message().starts_with("unknown field `allow_missing`,") {
                format!(
                    "{}\nallow_missing is removed: declare the account's missing windows in \
                     [backends.quota] absent_windows",
                    error.trim_end()
                )
            } else {
                error
            }
        })?;
        config.validate(program)?;
        Ok(config)
    }

    fn validate(&self, program: &str) -> Result<(), String> {
        self.slots.validate()?;
        self.inbox.validate()?;
        self.pane.validate()?;
        crate::cleanup::validate(self)?;
        crate::projects::validate(self)?;
        if self.state_file.as_os_str().is_empty()
            || self.log_file.as_os_str().is_empty()
            || self.state_file == self.log_file
            || self.backends.is_empty()
        {
            return Err(
                "distinct state_file/log_file and at least one backend are required".into(),
            );
        }
        let mut names = BTreeSet::new();
        for b in &self.backends {
            let fail = |message| Err(format!("{}: {message}", b.name));
            if b.name.is_empty()
                || !b
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                || !names.insert(&b.name)
            {
                return fail("backend names must be unique identifiers");
            }
            if !command_valid(&b.guard)
                || [Level::Medium, Level::High].iter().any(|level| {
                    !b.commands.get(level).is_some_and(|c| {
                        command_valid(c) && c.iter().filter(|a| *a == "{prompt}").count() == 1
                    })
                })
            {
                return fail(
                    "guard and both level commands (with one {prompt} argument) are required",
                );
            }
            if b.roles.iter().collect::<BTreeSet<_>>().len() != b.roles.len() {
                return fail("duplicate role");
            }
            let shape = crate::command::Shape {
                prompt: true,
                add_dirs: b.add_dir.is_some(),
                overlay_and_name: true,
            };
            for (level, argv) in &b.commands {
                if let Some(problem) = crate::command::problem(argv, shape) {
                    let level = match level {
                        Level::Medium => "medium",
                        Level::High => "high",
                    };
                    return Err(format!("{}: {level} command: {problem}", b.name));
                }
            }
            if b.add_dir
                .as_ref()
                .is_some_and(|template| !crate::command::template_valid(template))
            {
                return fail("add_dir needs exactly one {dir} and no NUL or other placeholder");
            }
            let popup = crate::command::Shape {
                prompt: false,
                add_dirs: false,
                overlay_and_name: false,
            };
            if b.popup_command.as_ref().is_some_and(|command| {
                !command_valid(command) || crate::command::problem(command, popup).is_some()
            }) {
                return fail(
                    "popup_command needs a nonempty executable, no NUL, and no {prompt}, {add_dirs}, {overlay} or {name}",
                );
            }
            if b.account_check.as_ref().is_some_and(|c| !command_valid(c))
                || b.prepare.iter().any(|c| !command_valid(c))
                || b.quota.as_ref().is_some_and(|q| {
                    (!q.parser.native() && q.command.as_ref().is_none_or(|c| !command_valid(c)))
                        || q.timeout_seconds == Some(0)
                        || q.max_age_seconds == Some(0)
                        || q.refresh_timeout_seconds == 0
                        || q.refresh.as_ref().is_some_and(|c| !command_valid(c))
                })
            {
                return fail(
                    "invalid check, preparation or reader command/timeout/max_age_seconds",
                );
            }
            if b.quota.as_ref().is_some_and(|q| {
                q.agy_group.as_ref().is_some_and(|g| {
                    !matches!(q.parser, Parser::Agy)
                        || g.is_empty()
                        || g.trim() != g
                        || g.contains(['\t', '\n', '\r'])
                })
            }) {
                return fail(
                    "agy_group needs parser = \"agy\" and a non-empty single-line name without surrounding spaces",
                );
            }
            if b.cap.as_ref().is_some_and(|c| {
                c.max == 0
                    || c.executable.is_empty()
                    || c.executable.contains('/')
                    || c.runtime_executables
                        .iter()
                        .chain(c.script.iter())
                        .any(|p| !p.is_absolute())
            }) {
                return fail(
                    "cap needs positive max, an executable basename and absolute runtime/script paths",
                );
            }
            if b.env
                .keys()
                .chain(&b.unset_env)
                .chain(b.cap.iter().flat_map(|c| c.env.keys()))
                .any(|k| k.is_empty() || k.contains(['=', '\0']))
                || b.env
                    .values()
                    .chain(b.cap.iter().flat_map(|c| c.env.values()))
                    .any(|v| v.contains('\0'))
                || b.unset_env.iter().any(|k| b.env.contains_key(k))
            {
                return fail("invalid or conflicting environment");
            }
            if b.run.as_ref().is_some_and(|r| !run_valid(r)) {
                return fail(
                    "run needs commands, efforts containing default_effort, the brief on stdin or as {brief}, and add_dir with one {dir} for a whole {add_dirs} argument; {overlay} is one whole argument, {dir} only in add_dir, and no placeholder is the program",
                );
            }
            for limit in b.limits.values() {
                if limit
                    .min_remaining
                    .values()
                    .chain(limit.max_used.values())
                    .any(|v| !v.is_finite() || !(0.0..=100.0).contains(v))
                {
                    return fail("quota limits must be finite percentages");
                }
            }
            if b.limits.contains_key(&Role::Lead) {
                return fail("limits.lead is invalid: lead launches check no limits");
            }
            if b.limited() && b.allow_unknown_quota {
                return fail("allow_unknown_quota is invalid on a backend that sets limits");
            }
            if b.limited() && b.account.is_none() {
                return fail("a backend that sets limits must declare account");
            }
            if b.run
                .as_ref()
                .is_some_and(|r| r.commands.contains_key(&Role::Lead))
            {
                return fail("run.commands.lead is invalid: lead launches run only through launch");
            }
            let absent = b.absent_windows();
            if absent
                .iter()
                .any(|w| w.is_empty() || w == "*" || w.contains('\0'))
                || absent.iter().collect::<BTreeSet<_>>().len() != absent.len()
            {
                return fail(
                    "absent_windows entries must be unique window names, not empty or \"*\"",
                );
            }
        }
        if self.run.unset_env.iter().any(|p| {
            let name = p.strip_suffix('*').unwrap_or(p);
            name.is_empty() || name.contains(['=', '\0', '*'])
        }) || self
            .run
            .env
            .iter()
            .any(|(k, v)| k.is_empty() || k.contains(['=', '\0']) || v.contains('\0'))
        {
            return Err(
                "[run] needs valid variable names; an unset_env name may end in one *".into(),
            );
        }
        if crate::run::MANAGER_ENV
            .iter()
            .any(|key| self.run.env.contains_key(*key) || crate::run::scrubbed(&self.run, key))
        {
            return Err(format!(
                "[run] must keep XDG_RUNTIME_DIR and DBUS_SESSION_BUS_ADDRESS: \
                 {program} run reaches the systemd user manager through them"
            ));
        }
        if let Some(fallback) = &self.fallback {
            let Some(b) = self.backends.iter().find(|b| &b.name == fallback) else {
                return Err("fallback backend does not exist".into());
            };
            if !b.roles.is_empty() {
                return Err("fallback backend must have no normal routing roles".into());
            }
        }
        if let Some(pin) = &self.popup_backend
            && !self.backends.iter().any(|backend| {
                &backend.name == pin
                    && (backend.roles.contains(&Role::Implement)
                        || self.fallback.as_ref() == Some(pin))
            })
        {
            return Err(
                "popup_backend must name an implement backend or the configured fallback".into(),
            );
        }
        if self
            .wait_retry_seconds
            .is_some_and(|seconds| !(1..=3600).contains(&seconds))
        {
            return Err("wait_retry_seconds must be between 1 and 3600".into());
        }
        Ok(())
    }

    /// The longest sleep between `--wait` attempts.
    pub fn wait_retry(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            self.wait_retry_seconds
                .unwrap_or(crate::wait::DEFAULT_RETRY_SECONDS),
        )
    }

    pub(crate) fn anchor_relative_paths(&mut self, base: &Path) {
        let mut paths = vec![&mut self.state_file, &mut self.log_file];
        for backend in &mut self.backends {
            paths.extend(&mut backend.trusted_settings);
            paths.extend(&mut backend.required_files);
            paths.extend(&mut backend.excluded_roots);
        }
        // Joining an empty path would name `base` itself.
        for path in paths.into_iter().filter(|p| !p.as_os_str().is_empty()) {
            *path = base.join(&*path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = include_str!("../config.example.toml");

    #[test]
    fn wait_retry_seconds_defaults_to_60_and_is_bounded() {
        let config = Config::parse(EXAMPLE, "rota").unwrap();
        assert_eq!(config.wait_retry(), std::time::Duration::from_secs(60));
        for (value, ok) in [(1, true), (3600, true), (0, false), (3601, false)] {
            let parsed = Config::parse(&format!("wait_retry_seconds = {value}\n{EXAMPLE}"), "rota");
            assert_eq!(parsed.is_ok(), ok, "{value}: {:?}", parsed.err());
            if ok {
                assert_eq!(parsed.unwrap().wait_retry().as_secs(), value);
            }
        }
    }

    #[test]
    fn example_is_valid() {
        Config::parse(EXAMPLE, "rota").unwrap();
        let mut s = EXAMPLE.to_string();
        for (a, b) in [("implement", "builder"), ("review", "reviewer")] {
            s = s.replace(&format!("\"{a}\""), &format!("\"{b}\""));
            s = s.replace(&format!(".{a}"), &format!(".{b}"));
            s = s.replace(&format!("\n{a} ="), &format!("\n{b} ="));
        }
        let c = Config::parse(&s, "rota").unwrap();
        assert_eq!(c.backends[0].roles, [Role::Implement, Role::Review]);
        assert!(c.backends[1].limits.contains_key(&Role::Implement));
        assert!(c.backends[1].limits.contains_key(&Role::Review));
        assert!(c.projects["alpha"].roles.contains_key(&Role::Implement));
        let json = serde_json::to_string(&[Role::Implement, Role::Review]).unwrap();
        assert_eq!(json, r#"["implement","review"]"#);
    }

    #[test]
    fn native_readers_accept_shared_commands_and_custom_readers_require_commands() {
        for parser in ["eon_codex", "eon_claude"] {
            let native = EXAMPLE.replace("parser = \"eon_codex\"", &format!("parser = '{parser}'"));
            Config::parse(&native, "rota").unwrap();
            for field in [
                "command = ['eon', 'session', '--json']",
                "command = []",
                "timeout_seconds = 10",
            ] {
                Config::parse(
                    &native.replace(
                        &format!("parser = '{parser}'"),
                        &format!("parser = '{parser}'\n{field}"),
                    ),
                    "rota",
                )
                .unwrap();
            }
        }
        for field in [
            "",
            "command = []",
            "command = ['printf', '{}']\ntimeout_seconds = 0",
            "command = ['printf', '{}']\nmax_age_seconds = 0",
        ] {
            let text = EXAMPLE.replace(
                "parser = \"eon_codex\"",
                &format!("parser = 'remaining_json'\n{field}"),
            );
            assert!(Config::parse(&text, "rota").is_err(), "{field}");
        }
        let custom = EXAMPLE.replace(
            "parser = \"eon_codex\"",
            "parser = 'remaining_json'\ncommand = ['printf', '{}']",
        );
        let config = Config::parse(&custom, "rota").unwrap();
        assert_eq!(
            config.backends[2].quota.as_ref().unwrap().timeout_seconds(),
            30
        );
        assert_eq!(
            config.backends[0].quota.as_ref().unwrap().timeout_seconds(),
            60
        );
    }

    #[test]
    fn popup_pin_requires_an_implement_backend_or_the_configured_fallback() {
        for name in ["alpha", "main"] {
            Config::parse(&format!("popup_backend = '{name}'\n{EXAMPLE}"), "rota").unwrap();
        }
        for name in ["", "missing", "alpha"] {
            let config = format!("popup_backend = '{name}'\n{EXAMPLE}").replace(
                "roles = [\"implement\", \"review\"]",
                "roles = [\"review\"]",
            );
            let error = Config::parse(&config, "rota").unwrap_err();
            assert!(
                error.contains("implement backend or the configured fallback"),
                "{error}"
            );
        }
    }

    #[test]
    fn rejects_invalid_config() {
        for (from, to) in [
            ("name = \"alpha\"", "name = \"bad name\""),
            (
                "guard = [\"test\", \"-f\", \"/PATH/TO/guard\"]",
                "guard = []",
            ),
            ("max = 1", "max = 0"),
            ("max = 1", "max = 1\nruntime_executables = ['relative']"),
            ("five_hour = 60", "five_hour = 101"),
            ("fallback = \"main\"", "fallback = \"absent\""),
            ("roles = []", "roles = [\"implement\"]"),
            ("{prompt}", "missing-prompt"),
            ("parser = \"agy\"", "parser = \"agy\"\nagy_group = \"\""),
            (
                "parser = \"agy\"",
                "parser = \"agy\"\nagy_group = \" Gemini Models\"",
            ),
            (
                "parser = \"agy\"",
                "parser = \"agy\"\nagy_group = \"Gemini\\nModels\"",
            ),
            (
                "parser = \"claude_text\"",
                "parser = \"claude_text\"\nagy_group = \"Gemini Models\"",
            ),
            ("default_effort = \"high\"", "default_effort = \"ultra\""),
            ("stdin = \"brief\"", "stdin = \"null\""),
            ("add_dir = [\"--add-dir\", \"{dir}\"]", ""),
            (
                "\"--add-dir\", \"{dir}\"]",
                "\"--add-dir\", \"{dir}\", \"{dir}\"]",
            ),
            (
                "\"workspace-write\", \"{add_dirs}\"",
                "\"workspace-write\", \"x{add_dirs}\"",
            ),
            (
                "efforts = [\"medium\", \"high\"",
                "efforts = [\"medium\", \"hi gh\"",
            ),
            ("\"TERMINAL_*\"", "\"TERM*INAL\""),
            ("\"TERMINAL_*\"", "\"*\""),
        ] {
            assert_ne!(EXAMPLE, EXAMPLE.replace(from, to));
            assert!(
                Config::parse(&EXAMPLE.replace(from, to), "rota").is_err(),
                "{from}"
            );
        }
        assert!(Config::parse(&format!("typo = true\n{EXAMPLE}"), "rota").is_err());
        let dup = |text: String| {
            let err = Config::parse(&text, "rota").unwrap_err();
            assert!(err.contains("duplicate role"), "{err}");
        };
        for role in ["builder", "reviewer"] {
            let run = "[backends.run.commands]\n";
            dup(EXAMPLE.replacen(run, &format!("{run}{role} = ['true']\n"), 1));
            let lim = "seven_day = 90\n";
            dup(EXAMPLE.replacen(lim, &format!("{lim}[backends.limits.{role}]\n"), 1));
        }
        dup(format!("{EXAMPLE}\n[projects.alpha.roles.builder]\n"));
        dup(format!(
            "{EXAMPLE}\n[projects.alpha.roles.review]\n[projects.alpha.roles.reviewer]\n"
        ));
    }

    #[test]
    fn launch_placeholders_and_the_level_add_dir_template() {
        let claude = "medium = [\"claude\", \"{prompt}\"]\nhigh = [\"claude\", \"{prompt}\"]";
        assert_eq!(EXAMPLE.matches(claude).count(), 2);
        let keys = "name = \"secondary\"\n";
        assert_eq!(EXAMPLE.matches(keys).count(), 1);
        let with = |commands: &str, template: &str| {
            EXAMPLE
                .replacen(keys, &format!("{keys}{template}"), 1)
                .replacen(
                    &format!("[backends.commands]\n{claude}"),
                    &format!("[backends.commands]\n{commands}"),
                    1,
                )
        };
        let good = "medium = [\"claude\", \"-n\", \"x-{name}\", \"{overlay}\", \"{add_dirs}\", \"--\", \"{prompt}\"]\n\
                    high = [\"claude\", \"{prompt}\"]";
        let config =
            Config::parse(&with(good, "add_dir = [\"--add-dir={dir}\"]\n"), "rota").unwrap();
        assert_eq!(
            config.backends[1].add_dir.as_deref().unwrap(),
            ["--add-dir={dir}"]
        );
        for (commands, template, error) in [
            (
                good,
                "",
                "secondary: medium command: {add_dirs} needs an add_dir template with one {dir}",
            ),
            (
                good,
                "add_dir = [\"--add-dir\"]\n",
                "secondary: add_dir needs exactly one {dir}",
            ),
            (
                "medium = [\"claude\", \"x{prompt}\", \"{prompt}\"]\nhigh = [\"claude\", \"{prompt}\"]",
                "",
                "secondary: medium command: needs exactly one whole {prompt} argument",
            ),
            (
                "medium = [\"claude\", \"{dir}\", \"{prompt}\"]\nhigh = [\"claude\", \"{prompt}\"]",
                "",
                "secondary: medium command: {dir} belongs only in an add_dir template",
            ),
            (
                "medium = [\"claude\", \"{prompt}\"]\nhigh = [\"{overlay}\", \"{prompt}\"]",
                "",
                "secondary: high command: a placeholder cannot be the program",
            ),
            (
                "medium = [\"claude\", \"{prompt}\"]\nhigh = [\"{name}\", \"{prompt}\"]",
                "",
                "secondary: high command: a placeholder cannot be the program",
            ),
            (
                "medium = [\"{cwd}/x\", \"{prompt}\"]\nhigh = [\"claude\", \"{prompt}\"]",
                "",
                "secondary: medium command: a placeholder cannot be the program",
            ),
            (
                claude,
                "popup_command = [\"claude\", \"{overlay}\"]\n",
                "secondary: popup_command needs a nonempty executable",
            ),
            (
                claude,
                "popup_command = [\"{cwd}/claude\"]\n",
                "secondary: popup_command needs a nonempty executable",
            ),
        ] {
            let found = Config::parse(&with(commands, template), "rota").unwrap_err();
            assert!(found.starts_with(error), "{error}\n=> {found}");
        }
        // No run placeholder chooses the run's program either.
        let run = "implement = [\"codex\", \"exec\"";
        assert_eq!(EXAMPLE.matches(run).count(), 1);
        for program in ["{effort}", "{cwd}/codex", "{brief}", "{report}", "{name}"] {
            let text = EXAMPLE.replace(run, &format!("implement = [\"{program}\", \"exec\""));
            let found = Config::parse(&text, "rota").unwrap_err();
            assert!(found.contains("run needs commands"), "{program}: {found}");
        }
    }

    #[test]
    fn example_run_settings_parse() {
        let config = Config::parse(EXAMPLE, "rota").unwrap();
        assert_eq!(config.run.unset_env.len(), 3);
        assert_eq!(config.run.env.len(), 1);
        let run = config.backends[2].run.as_ref().unwrap();
        assert_eq!(run.stdin, Stdin::Brief);
        assert_eq!(run.default_effort, "high");
        assert!(run.commands.contains_key(&Role::Review));
        assert!(!config.backends[2].roles.contains(&Role::Review));
        assert!(config.backends[0].run.is_none());
    }

    #[test]
    fn rejects_add_dirs_as_the_program() {
        let text = EXAMPLE
            .replace("\"workspace-write\", \"{add_dirs}\"", "\"workspace-write\"")
            .replace("implement = [\"codex\"", "implement = [\"{add_dirs}\"");
        assert_ne!(text.matches("{add_dirs}").count(), 0);
        assert!(Config::parse(&text, "rota").is_err());
        let text = EXAMPLE.replace("\"workspace-write\", \"{add_dirs}\"", "\"workspace-write\"");
        Config::parse(&text, "rota").unwrap();
    }

    #[test]
    fn run_settings_keep_the_manager_environment() {
        let unset = "unset_env = [\"DISPLAY\", \"WAYLAND_DISPLAY\", \"TERMINAL_*\"]";
        for bad in ["\"XDG_RUNTIME_DIR\"", "\"XDG_*\"", "\"DBUS_*\""] {
            let text = EXAMPLE.replace(unset, &format!("unset_env = [{bad}]"));
            assert!(Config::parse(&text, "rota").is_err(), "{bad}");
        }
        let text = EXAMPLE.replace(
            "TERMINAL_RUNTIME_DIR = ",
            "DBUS_SESSION_BUS_ADDRESS = \"unix:path=/x\"\nTERMINAL_RUNTIME_DIR = ",
        );
        assert!(Config::parse(&text, "rota").is_err());
        Config::parse(
            &EXAMPLE.replace(unset, "unset_env = [\"XDG_SESSION_ID\"]"),
            "rota",
        )
        .unwrap();
    }

    #[test]
    fn the_quota_gate_rejects_contradictory_settings() {
        let limited = "name = \"secondary\"\naccount = \"secondary\"\n";
        assert_eq!(EXAMPLE.matches(limited).count(), 1);
        for (from, to, error) in [
            (
                limited,
                "name = \"secondary\"\n",
                "secondary: a backend that sets limits must declare account",
            ),
            (
                limited,
                "name = \"secondary\"\naccount = \"secondary\"\nallow_unknown_quota = true\n",
                "secondary: allow_unknown_quota is invalid on a backend that sets limits",
            ),
            (
                "[backends.limits.review.max_used]\n",
                "[backends.limits.lead.max_used]\nfive_hour = 1\n[backends.limits.review.max_used]\n",
                "secondary: limits.lead is invalid: lead launches check no limits",
            ),
            (
                "[backends.run.commands]\n",
                "[backends.run.commands]\nlead = [\"codex\", \"exec\", \"-\"]\n",
                "code: run.commands.lead is invalid: lead launches run only through launch",
            ),
        ] {
            assert_eq!(EXAMPLE.matches(from).count(), 1, "{from}");
            assert_eq!(
                Config::parse(&EXAMPLE.replace(from, to), "rota").unwrap_err(),
                error
            );
        }
        let absent = "absent_windows = [\"five_hour\"]";
        assert_eq!(EXAMPLE.matches(absent).count(), 1);
        for bad in ["[\"\"]", "[\"*\"]", "[\"five_hour\", \"five_hour\"]"] {
            let error = Config::parse(
                &EXAMPLE.replace(absent, &format!("absent_windows = {bad}")),
                "rota",
            )
            .unwrap_err();
            assert!(error.contains("absent_windows entries"), "{bad}: {error}");
        }
        // Backends without limits keep allow_unknown_quota and need no account.
        let config = Config::parse(EXAMPLE, "rota").unwrap();
        assert!(config.backends[4].allow_unknown_quota && !config.backends[4].limited());
        assert_eq!(config.backends[1].absent_windows(), ["five_hour"]);
        assert!(config.backends[1].roles.contains(&Role::Lead));
        // The example's limited reader has a 600 s default, while its unlimited backend has no bound.
        assert_eq!(config.backends[1].max_age_seconds(), Some(600));
        assert_eq!(config.backends[4].max_age_seconds(), None);
        let text = EXAMPLE.replace(absent, &format!("{absent}\nmax_age_seconds = 2000"));
        let config = Config::parse(&text, "rota").unwrap();
        assert_eq!(config.backends[1].max_age_seconds(), Some(2000));
        let error = Config::parse(
            &EXAMPLE.replace(absent, &format!("{absent}\nmax_age_seconds = 0")),
            "rota",
        )
        .unwrap_err();
        assert!(error.contains("max_age_seconds"), "{error}");
    }

    #[test]
    fn allow_missing_is_refused_naming_absent_windows() {
        let limits = |key: &str| {
            EXAMPLE.replace(
                "[backends.limits.review.max_used]\n",
                &format!("[backends.limits.review]\n{key}\n[backends.limits.review.max_used]\n"),
            )
        };
        for key in ["allow_missing = true", "allow_missing = false"] {
            let error = Config::parse(&limits(key), "rota").unwrap_err();
            assert!(
                error.contains("unknown field `allow_missing`")
                    && error.ends_with(
                        "\nallow_missing is removed: declare the account's missing windows \
                         in [backends.quota] absent_windows"
                    ),
                "{key}: {error}"
            );
        }
        // Any other unknown key keeps the plain error.
        for text in [
            limits("allow_missing_extra = true"),
            format!("typo = true\n{EXAMPLE}"),
        ] {
            let error = Config::parse(&text, "rota").unwrap_err();
            assert!(
                error.contains("unknown field") && !error.contains("absent_windows"),
                "{error}"
            );
        }
    }

    #[test]
    fn accepts_agy_group_on_agy_parser() {
        let config = Config::parse(
            &EXAMPLE.replace(
                "parser = \"agy\"",
                "parser = \"agy\"\nagy_group = \"Gemini Models\"",
            ),
            "rota",
        )
        .unwrap();
        assert_eq!(
            config.backends[0]
                .quota
                .as_ref()
                .unwrap()
                .agy_group
                .as_deref(),
            Some("Gemini Models")
        );
    }

    #[test]
    fn quiet_config_validates_paths_and_wake_command() {
        let with = |extra: &str| format!("{EXAMPLE}\n[slots.quiet]\n{extra}\n");
        let ok = "fleet_state_dir = '/tmp/fleet'\npriority_roots = ['/tmp/work']\nwake_command = ['true', '{pane}']";
        assert!(Config::parse(&with(ok), "rota").is_ok());
        for bad in [
            "fleet_state_dir = 'relative/path'",
            "priority_roots = ['relative/path']",
            "wake_command = []",
            "unknown_key = 1",
        ] {
            assert!(Config::parse(&with(bad), "rota").is_err(), "{bad}");
        }
    }

    #[test]
    fn pane_config_bounds_wrapper_anchor_and_standalone_bead_compat() {
        let mut cfg = Config::parse(EXAMPLE, "rota").unwrap();
        assert_eq!(
            (cfg.pane.check_seconds, cfg.pane.wrapper.is_empty()),
            (90, true)
        );
        for ok in [
            "check_seconds=2\nwrapper=['s','{name}','{bead}']",
            "check_seconds=3600",
        ] {
            Config::parse(&format!("{EXAMPLE}\n[pane]\n{ok}\n"), "rota").unwrap();
        }
        let bads = "check_seconds=0|check_seconds=1|check_seconds=3601|wrapper=['']|wrapper=['{bead}']|wrapper=['{name}']|wrapper=['s',\"a\\u0000b\"]|typo=1";
        for bad in bads.split('|') {
            assert!(
                Config::parse(&format!("{EXAMPLE}\n[pane]\n{bad}\n"), "rota").is_err(),
                "{bad}"
            );
        }
        let st = EXAMPLE.replace("\"claude\", \"{prompt}\"", "\"{bead}\", \"{prompt}\"");
        Config::parse(&st, "rota").unwrap();
        (cfg.state_file, cfg.log_file) = ("r/s".into(), "/a/l".into());
        let backend = &mut cfg.backends[0];
        backend.trusted_settings = Some("t".into());
        backend.required_files = ["f", "/a/f", ""].map(PathBuf::from).into();
        backend.excluded_roots = vec!["x".into()];
        cfg.anchor_relative_paths(Path::new("/b"));
        assert_eq!(
            (cfg.state_file, cfg.log_file),
            ("/b/r/s".into(), "/a/l".into())
        );
        let backend = &cfg.backends[0];
        assert_eq!(backend.trusted_settings, Some("/b/t".into()));
        let files = ["/b/f", "/a/f", ""].map(PathBuf::from);
        assert_eq!(backend.required_files, files);
        assert_eq!(backend.excluded_roots, [PathBuf::from("/b/x")]);
    }
}
