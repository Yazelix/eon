//! The rules that decide a changed path's review tier and Darwin check level.
//!
//! Every rule lives here, in decision order, and `review-tier rules` prints
//! it. A change that lowers any tier (moves a pattern down, adds to the Medium
//! or Low list, removes a High pattern, mode rule or risky token) needs
//! Lucca's recorded approval, like a contract change; REVIEW.md makes it a
//! blocker without that approval, and this crate's own path is High.
//! Lowering any Darwin level also needs Lucca's recorded approval.
use crate::classify::Change;
use serde::Deserialize;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Low,
    Medium,
    High,
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// A High rule over the file modes and status letter, checked before paths.
pub struct ModeRule {
    pub description: &'static str,
    pub reason: &'static str,
    pub matches: fn(&Change) -> bool,
}

pub const MODE_RULES: &[ModeRule] = &[
    ModeRule {
        description: "old and new modes differ, both non-zero",
        reason: "mode change",
        matches: |change| {
            change.old_mode != change.new_mode
                && change.old_mode != ABSENT
                && change.new_mode != ABSENT
        },
    },
    ModeRule {
        description: "either mode 120000",
        reason: "symlink",
        matches: |change| change.old_mode == SYMLINK || change.new_mode == SYMLINK,
    },
    ModeRule {
        description: "either mode 160000",
        reason: "submodule",
        matches: |change| change.old_mode == SUBMODULE || change.new_mode == SUBMODULE,
    },
    ModeRule {
        description: "status T",
        reason: "type change",
        matches: |change| change.status == 'T',
    },
    ModeRule {
        description: "status U",
        reason: "unmerged",
        matches: |change| change.status == 'U',
    },
];

pub const ABSENT: &str = "000000";
pub const REGULAR: &str = "100644";
const SYMLINK: &str = "120000";
const SUBMODULE: &str = "160000";

/// A path rule: the first rule with a matching pattern decides the path.
pub struct Rule {
    pub tier: Tier,
    pub reason: &'static str,
    pub patterns: &'static [&'static str],
}

const fn rule(tier: Tier, reason: &'static str, patterns: &'static [&'static str]) -> Rule {
    Rule {
        tier,
        reason,
        patterns,
    }
}

pub const RULES: &[Rule] = &[
    rule(Tier::High, "contract", &["**/CONTRACTS.md"]),
    rule(
        Tier::High,
        "wire and protocol",
        &[
            "runtime/crates/eon-workspace-protocol/**",
            "orbit/crates/protocol/**",
            "orbit/src/boundary.rs",
            "orbit/src/boundary.schema",
            "orbit/src/socket.rs",
            "orbit/src/management.rs",
            "venus/src/transport.rs",
            "runtime/crates/eon-runtime/src/control.rs",
        ],
    ),
    rule(
        Tier::High,
        "Bend policy and proofs",
        &["**/*.bend", "orbit/proof/**"],
    ),
    rule(
        Tier::High,
        "lifecycle",
        &[
            "runtime/crates/eon-runtime/src/supervisor.rs",
            "runtime/crates/eon-runtime/src/running.rs",
            "runtime/crates/eon-runtime/src/generation.rs",
            "runtime/crates/eon-runtime/src/generation/**",
            "runtime/crates/eon-runtime/src/session_registry.rs",
            "runtime/crates/eon-runtime/src/session_registry/**",
            "orbit/src/host.rs",
            "orbit/src/pty.rs",
            "eon/crates/eon/src/update.rs",
            "eon/crates/eon/src/update/**",
            "eon/crates/eon-agent/src/cleanup.rs",
            "eon/crates/eon-agent/src/cleanup/**",
        ],
    ),
    rule(
        Tier::High,
        "trust boundary",
        &[
            "runtime/crates/eon-runtime/src/private_file.rs",
            "runtime/crates/eon-runtime/src/launch_environment.rs",
            "eon/crates/eon-agent/src/launch.rs",
            "installer/**",
            "launcher/**",
            "relink/**",
        ],
    ),
    rule(
        Tier::High,
        "dependencies and composition",
        &[
            "**/Cargo.toml",
            "Cargo.lock",
            "flake.nix",
            "flake.lock",
            "nix/**",
            ".github/**",
            "components/**",
            "**/.gitattributes",
        ],
    ),
    rule(
        Tier::High,
        "gate or validator tool",
        &["eon/tools/**", "orbit/tools/**", "lab/**"],
    ),
    rule(
        Tier::High,
        "agent policy",
        &[
            "**/AGENTS.md",
            ".agent-protocols*",
            "docs/AGENT-*.md",
            "REVIEW.md",
        ],
    ),
    rule(
        Tier::Medium,
        "ordinary code",
        &[
            "venus/src/**",
            "orbit/src/**",
            "runtime/crates/eon-runtime/src/**",
            "eon/crates/*/src/**",
            "eon/skills/**",
            "demo/**",
            "eon/crates/*/*.example.toml",
        ],
    ),
    rule(Tier::Medium, "test", &["**/tests/**", "**/testdata/**"]),
    rule(Tier::Medium, "asset", &["venus/assets/**", "assets/**"]),
    rule(
        Tier::Low,
        "planning",
        &[
            ".beads/issues.jsonl",
            ".beads/config.yaml",
            ".beads/metadata.json",
        ],
    ),
    rule(Tier::Low, "docs", &["**/*.md"]),
];

/// A Medium `.rs` path whose added or removed lines contain one of these
/// (plain substring) is High.
pub const RISKY_TOKENS: &[&str] = &[
    "unsafe",
    "pre_exec",
    "kill(",
    "killpg",
    "SIGKILL",
    "SIGTERM",
    "set_permissions",
    "from_mode",
    "UnixListener::bind",
    "UnixDatagram::bind",
    "TcpListener::bind",
    "UdpSocket::bind",
];

pub const READ_BY_CODE: &str = "Markdown read by code";
pub const LOW_MODE: &str = "mode";
pub const UNLISTED: &str = "not on the Medium or Low lists";

/// Repository-relative Markdown paths that repository code reads as content.
/// It counts `include_str!`, `fs::read*`, Nix notice and source inputs, and
/// runtime test fixtures, and excludes `build.rs` whole-tree digests and
/// whole-directory filesets.
pub const CODE_READ_MARKDOWN: &[&str] = &[
    "AGENTS.md",
    "REVIEW.md",
    "THIRD_PARTY_NOTICES.md",
    "docs/AGENT-PROTOCOLS.md",
    "docs/AGENT-RULES.md",
    "docs/CONFIGURATION.md",
    "docs/UNSAFE.md",
    "docs/USAGE.md",
    "eon/skills/eon/SKILL.md",
    "lab/review-tier/proof-cases/eon-57jc3.1-r3.proof.md",
    "lab/review-tier/proof-cases/eon-cf7ia-r1.proof.md",
    "lab/review-tier/proof-cases/eon-m1ate-r2.proof.md",
    "nix/notices/audit-evidence.md",
    "nix/notices/source-instructions.md",
    "orbit/docs/CONTRACTS.md",
    "orbit/docs/CRATES.md",
    "venus/THIRD_PARTY_NOTICES.md",
    "venus/docs/INTERACTION.md",
];

pub fn code_reads(path: &str) -> bool {
    CODE_READ_MARKDOWN.contains(&path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DarwinLevel {
    None,
    Ci,
    Proof,
}

impl DarwinLevel {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Ci => "ci",
            Self::Proof => "proof",
        }
    }
}

struct DarwinRule {
    level: DarwinLevel,
    reason: &'static str,
    patterns: &'static [&'static str],
    unreferenced_markdown: bool,
}

/// Explicit paths take precedence over the Markdown rule and workspace default.
const DARWIN_RULES: &[DarwinRule] = &[
    DarwinRule {
        level: DarwinLevel::Proof,
        reason: "native macOS surface",
        patterns: &[
            "venus/src/application.rs",
            "venus/src/application/**",
            "venus/src/launch.rs",
            "venus/src/accessibility.rs",
            "venus/src/main.rs",
            "venus/Cargo.toml",
            "launcher/**",
            "**/macos/**",
            "**/macos.rs",
            "**/darwin/**",
            "**/darwin.rs",
            "**/platform.rs",
            "nix/macos-app.nix",
            "eon/tools/mac-proof/**",
            "lab/mac-proof/**",
            "orbit/terminfo/eon-darwin.terminfo",
            ".github/workflows/mac-proof.yml",
        ],
        unreferenced_markdown: false,
    },
    DarwinRule {
        level: DarwinLevel::Proof,
        reason: "macOS-sensitive boundary",
        patterns: &[
            "orbit/src/socket.rs",
            "venus/src/transport.rs",
            "runtime/crates/eon-runtime/src/control.rs",
            "runtime/crates/eon-runtime/src/editor.rs",
            "runtime/crates/eon-runtime/src/supervisor/update/handoff.rs",
            "runtime/crates/eon-runtime/src/supervisor/update/handoff/**",
        ],
        unreferenced_markdown: false,
    },
    DarwinRule {
        level: DarwinLevel::None,
        reason: "planning",
        patterns: &[".beads/**"],
        unreferenced_markdown: false,
    },
    DarwinRule {
        level: DarwinLevel::None,
        reason: "Markdown not read by code",
        patterns: &["**/*.md"],
        unreferenced_markdown: true,
    },
    DarwinRule {
        level: DarwinLevel::Ci,
        reason: READ_BY_CODE,
        patterns: &["**/*.md"],
        unreferenced_markdown: false,
    },
    DarwinRule {
        level: DarwinLevel::Ci,
        reason: "workspace change",
        patterns: &["**"],
        unreferenced_markdown: false,
    },
];

const DARWIN_BUILD: &[&str] = &[
    "nix/**",
    "flake.nix",
    "flake.lock",
    "Cargo.lock",
    "**/Cargo.toml",
    "components/**",
    "launcher/**",
    ".github/workflows/darwin-build.yml",
];

pub fn darwin_rule(path: &str) -> (DarwinLevel, &'static str) {
    for rule in DARWIN_RULES {
        if rule.patterns.iter().any(|pattern| glob(pattern, path))
            && (!rule.unreferenced_markdown || !code_reads(path))
        {
            return (rule.level, rule.reason);
        }
    }
    unreachable!("no Darwin rule matches {path:?}")
}

pub fn darwin_build(path: &str) -> bool {
    DARWIN_BUILD.iter().any(|pattern| glob(pattern, path))
}

const DARWIN_SENSITIVE: &[&str] = &[
    "target_os=\"macos\"",
    "target_vendor=\"apple\"",
    "not(target_os=\"linux\")",
    "aarch64-darwin",
    "/private/tmp",
    "canonicalize",
    "read_link",
    "symlink",
    "sockaddr",
    "socket",
    "unixstream",
    "unixlistener",
    "unixdatagram",
    "o_nonblock",
    "set_nonblocking(",
    "accept4",
    "sock_cloexec",
    ".sock",
    "runtime_dir",
    "temp_dir",
    "tmpdir",
    "tempdir",
    "tempfile",
    "tmpfile",
    "/dev/shm",
    "shm_open",
    "shm_unlink",
    "shmget",
    "shmat",
    "memfd",
    "mknodat",
    "platform_label",
    "platform_key",
    "key_label",
    "proc_pidinfo",
    "/proc/",
    "process::",
    "command::new",
    "posix_spawn",
    "fork(",
    "execve(",
    "waitpid(",
    "kill(",
];

pub fn darwin_source(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        matches!(
            extension,
            "rs" | "nix" | "sh" | "c" | "h" | "m" | "mm" | "swift" | "toml" | "yml" | "yaml"
        )
    }) && !path.starts_with(".beads/")
        && !path.starts_with("eon/tools/review-tier/evals/")
        && !path.starts_with("lab/review-tier/evals/")
}

pub fn darwin_sensitive(line: &str) -> bool {
    let line: String = line
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    DARWIN_SENSITIVE.iter().any(|token| line.contains(token))
}

/// The first path rule matching `path`, if any.
pub fn path_rule(path: &str) -> Option<&'static Rule> {
    RULES
        .iter()
        .find(|rule| rule.patterns.iter().any(|pattern| glob(pattern, path)))
}

/// The whole table, in decision order, as `review-tier rules` prints it.
pub fn render() -> String {
    let mut rows: Vec<(Tier, String, String)> = Vec::new();
    for mode in MODE_RULES {
        rows.push((
            Tier::High,
            format!("mode: {}", mode.description),
            mode.reason.into(),
        ));
    }
    for (index, rule) in RULES.iter().enumerate() {
        for pattern in rule.patterns {
            rows.push((rule.tier, format!("path: {pattern}"), rule.reason.into()));
        }
        let last_medium = rule.tier == Tier::Medium
            && RULES
                .get(index + 1)
                .is_none_or(|next| next.tier != Tier::Medium);
        if last_medium {
            for token in RISKY_TOKENS {
                rows.push((
                    Tier::High,
                    format!("token in a medium .rs line: {token}"),
                    format!("risky token: {token}"),
                ));
            }
        }
    }
    rows.push((
        Tier::High,
        "low path with a mode other than 100644 or 000000".into(),
        LOW_MODE.into(),
    ));
    rows.push((
        Tier::Medium,
        "low .md path read by repository code".into(),
        READ_BY_CODE.into(),
    ));
    rows.push((Tier::High, "anything else".into(), UNLISTED.into()));
    let width = rows.iter().map(|row| row.1.len()).max().unwrap_or(0);
    let mut out = String::from(
        "# First match wins. Lowering any tier needs Lucca's recorded approval, like a contract.\n",
    );
    for (tier, rule, reason) in rows {
        out.push_str(&format!("{:<6}  {rule:<width$}  {reason}\n", tier.name()));
    }
    out.push_str("# Markdown read by code (exact paths):\n");
    for path in CODE_READ_MARKDOWN {
        out.push_str(&format!("#   {path}\n"));
    }
    out
}

pub fn render_darwin() -> String {
    let mut out = String::from(
        "# Darwin levels. First match per path, then highest level across the change.\n\
         # Lowering any Darwin level needs Lucca's recorded approval.\n",
    );
    for rule in DARWIN_RULES {
        let condition = if rule.unreferenced_markdown {
            " unless repository code reads it"
        } else {
            ""
        };
        for pattern in rule.patterns {
            out.push_str(&format!(
                "{:<5}  path: {pattern}{condition}  {}\n",
                rule.level.name(),
                rule.reason,
            ));
        }
    }
    out.push_str("# ci and proof run workspace-tests. Add build if any changed path matches:\n");
    for pattern in DARWIN_BUILD {
        out.push_str(&format!("build  path: {pattern}\n"));
    }
    out.push_str(
        "# A changed Rust file with a macOS or non-Linux cfg in either tree requires proof.\n",
    );
    out.push_str("# A source file type change requires proof.\n");
    out.push_str("# Raise ci to proof for these tokens in added or removed source lines:\n");
    for token in DARWIN_SENSITIVE {
        out.push_str(&format!("proof  token: {token}\n"));
    }
    out
}

/// Whole-path glob: `*` matches within one segment, a leading or inner `**/`
/// matches zero or more whole segments, and a trailing `/**` matches one or
/// more segments.
pub fn glob(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    segments(&pattern, &path)
}

fn segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", [])) => !path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| segments(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((segment, path)) => segment_glob(first, segment) && segments(rest, path),
            None => false,
        },
    }
}

fn segment_glob(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((prefix, rest)) => {
            let Some(text) = text.strip_prefix(prefix) else {
                return false;
            };
            text.char_indices()
                .map(|(index, _)| index)
                .chain([text.len()])
                .any(|index| segment_glob(rest, &text[index..]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn glob_matches_whole_paths() {
        assert!(glob("flake.nix", "flake.nix"));
        assert!(!glob("flake.nix", "nix/flake.nix"));
        assert!(glob("**/Cargo.toml", "Cargo.toml"));
        assert!(glob("**/Cargo.toml", "eon/crates/eon/Cargo.toml"));
        assert!(!glob("**/Cargo.toml", "eon/Cargo.toml.orig"));
        assert!(glob("nix/**", "nix/a.nix"));
        assert!(glob("nix/**", "nix/a/b.nix"));
        assert!(!glob("nix/**", "nix"));
        assert!(!glob("nix/**", "nixos/a.nix"));
        assert!(glob("**/tests/**", "tests/a.rs"));
        assert!(glob("**/tests/**", "venus/tests/a/b.rs"));
        assert!(!glob("**/tests/**", "venus/tests"));
        assert!(glob("eon/crates/*/src/**", "eon/crates/eon/src/main.rs"));
        assert!(!glob("eon/crates/*/src/**", "eon/crates/a/b/src/main.rs"));
        assert!(glob(".agent-protocols*", ".agent-protocols.json"));
        assert!(glob(".agent-protocols*", ".agent-protocols"));
        assert!(!glob(".agent-protocols*", "x/.agent-protocols.json"));
        assert!(glob("docs/AGENT-*.md", "docs/AGENT-RULES.md"));
        assert!(!glob("docs/AGENT-*.md", "docs/AGENT-RULES.txt"));
        assert!(glob("**/*.md", "README.md"));
        assert!(glob("**/*.md", "docs/a/b.md"));
        assert!(!glob("**/*.md", "docs/a.mdx"));
        assert!(glob("a/**/b", "a/b"));
        assert!(glob("a/**/b", "a/x/y/b"));
        assert!(!glob("a/**/b", "a/x/c"));
        assert!(glob("*a*b*", "xxaybz"));
        assert!(!glob("*a*b*", "xxbya"));
        assert!(glob("é*", "éa"));
    }

    /// The tier and Darwin sections of `review-tier rules` have separate
    /// goldens. Copy each section to its own file when updating the rules.
    #[test]
    fn the_rule_tables_match_their_goldens() {
        assert_eq!(render(), include_str!("rules.golden"));
        assert_eq!(render_darwin(), include_str!("darwin-rules.golden"));
    }

    #[test]
    fn code_read_markdown_is_sorted_unique_and_guarded() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        assert!(CODE_READ_MARKDOWN.windows(2).all(|pair| pair[0] < pair[1]));
        let git_args: Vec<_> = "ls-files -z -- *.md *.rs *.nix **/Cargo.toml Cargo.toml"
            .split(' ')
            .collect();
        let listed = crate::git::text(crate::git::Git::at(&root).run(&git_args).unwrap()).unwrap();
        let (mut tracked_md, mut manifests, mut files) = (Set::new(), Vec::new(), Vec::new());
        for path in listed.split('\0').filter(|path| !path.is_empty()) {
            if path.ends_with(".md") {
                tracked_md.insert(path);
            } else if path == "Cargo.toml" || path.ends_with("/Cargo.toml") {
                manifests.push(path.rsplit_once('/').map_or("", |(dir, _)| dir));
            } else {
                files.push((path, std::fs::read_to_string(root.join(path)).unwrap()));
            }
        }
        for path in CODE_READ_MARKDOWN {
            assert!(
                root.join(path).is_file() && tracked_md.contains(path),
                "{path}"
            );
        }
        for path in &tracked_md {
            if path.starts_with("lab/review-tier/proof-cases/") {
                assert!(CODE_READ_MARKDOWN.contains(path), "{path}");
            }
        }
        let pairs: Vec<_> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
        let missing = unlisted_readers(&pairs, &manifests, &tracked_md, CODE_READ_MARKDOWN);
        assert!(
            missing.is_empty(),
            "unlisted Markdown readers: {missing:#?}"
        );
    }

    /// Syntax-aware Rust and Nix staleness guard for `CODE_READ_MARKDOWN`.
    /// Method: zero-dependency single-pass lexers plus origin-aware reader
    /// checks following the Rust Reference, the Nix Reference Manual, and
    /// `nix/unsafe-policy-check.rs`'s `requires_test` rule.
    type Set<T> = BTreeSet<T>;
    type PathMap<'a> = BTreeMap<&'a str, Set<String>>;
    type LocalScope<'a> = (usize, BTreeMap<&'a str, Option<Set<String>>>);

    #[derive(Clone, PartialEq, Eq)]
    enum Tok<'a> {
        Id(&'a str),
        Str(&'a str),
        P(u8),
    }

    #[derive(Default)]
    struct RustContext<'a> {
        manifest_dir: &'a str,
        const_strings: BTreeMap<&'a str, &'a str>,
        const_paths: PathMap<'a>,
        helper_paths: PathMap<'a>,
        reader_helpers: PathMap<'a>,
    }

    fn norm(base: &str, raw: &str) -> Option<String> {
        let (mut cleaned, mut chars) = (String::new(), raw.chars().peekable());
        while let Some(ch) = chars.next() {
            if ch == '\\' && matches!(chars.peek(), Some('\n' | '\r')) {
                while matches!(chars.peek(), Some('\n' | '\r' | ' ' | '\t')) {
                    chars.next();
                }
            } else {
                cleaned.push(ch);
            }
        }
        if cleaned.is_empty()
            || cleaned.starts_with('/')
            || cleaned.contains("://")
            || cleaned
                .bytes()
                .any(|byte| byte <= b' ' || b"*\"{}\\\'".contains(&byte))
        {
            return None;
        }
        let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
        for segment in cleaned.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                part => parts.push(part),
            }
        }
        Some(parts.join("/"))
    }

    fn push_md(out: &mut Set<String>, paths: impl IntoIterator<Item = String>) {
        out.extend(paths.into_iter().filter(|path| path.ends_with(".md")));
    }

    fn add_md(out: &mut Set<String>, dir: &str, raw: &str, rel_only: bool) {
        let bases: &[&str] = if rel_only || raw.starts_with("./") || raw.starts_with("../") {
            &[dir]
        } else {
            &["", dir]
        };
        for &base in bases {
            push_md(out, norm(base, raw));
        }
    }

    fn lex_rust(text: &str) -> Vec<Tok<'_>> {
        let (bytes, mut i, mut out) = (text.as_bytes(), 0, Vec::new());
        let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"//") {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            } else if bytes[i..].starts_with(b"/*") {
                let mut depth = 1usize;
                i += 2;
                while i < bytes.len() && depth > 0 {
                    let open = bytes[i..].starts_with(b"/*");
                    let end = bytes[i..].starts_with(b"*/");
                    depth = depth + usize::from(open) - usize::from(end);
                    i += 1 + usize::from(open || end);
                }
            } else if bytes[i] == b'"' {
                let start = i + 1;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1 + usize::from(bytes[i] == b'\\');
                }
                out.push(Tok::Str(&text[start..i.min(bytes.len())]));
                i = (i + 1).min(bytes.len());
            } else if bytes[i] == b'\'' {
                if bytes.get(i + 1) == Some(&b'\\') {
                    i = (i + 3).min(bytes.len());
                    while i < bytes.len() && !matches!(bytes[i], b'\'' | b'\n') {
                        i += 1;
                    }
                    i = (i + usize::from(bytes.get(i) == Some(&b'\''))).min(bytes.len());
                } else if let Some(ch) = text[i + 1..].chars().next()
                    && bytes.get(i + 1 + ch.len_utf8()) == Some(&b'\'')
                {
                    i += 2 + ch.len_utf8();
                } else {
                    i += 1;
                    while i < bytes.len() && is_ident(bytes[i]) {
                        i += 1;
                    }
                }
            } else if is_ident(bytes[i]) {
                let start = i;
                while i < bytes.len() && is_ident(bytes[i]) {
                    i += 1;
                }
                let word = &text[start..i];
                let hashes = bytes[i..].iter().take_while(|&&byte| byte == b'#').count();
                if matches!(word, "r" | "br" | "cr") && bytes.get(i + hashes) == Some(&b'"') {
                    let close_hashes = &bytes[i..i + hashes];
                    let body = i + hashes + 1;
                    i = body;
                    while i < bytes.len()
                        && !(bytes[i] == b'"' && bytes[i + 1..].starts_with(close_hashes))
                    {
                        i += 1;
                    }
                    out.push(Tok::Str(&text[body..i]));
                    i = (i + 1 + hashes).min(bytes.len());
                } else if word == "r"
                    && hashes == 1
                    && bytes.get(i + 1).is_some_and(|&byte| is_ident(byte))
                {
                    i += 1;
                    while i < bytes.len() && is_ident(bytes[i]) {
                        i += 1;
                    }
                    out.push(Tok::Id(&text[start..i]));
                } else if !(matches!(word, "b" | "c") && bytes.get(i) == Some(&b'"')
                    || word == "b" && bytes.get(i) == Some(&b'\''))
                {
                    out.push(Tok::Id(word));
                }
            } else {
                if b"!()[]{},.:;=#&".contains(&bytes[i]) {
                    out.push(Tok::P(bytes[i]));
                }
                i += 1;
            }
        }
        out
    }

    fn close(toks: &[Tok], open: usize) -> usize {
        let mut depth = 0usize;
        for (idx, tok) in toks.iter().enumerate().skip(open) {
            depth = depth + usize::from(matches!(tok, Tok::P(b'(' | b'[' | b'{')))
                - usize::from(matches!(tok, Tok::P(b')' | b']' | b'}')));
            if depth == 0 {
                return idx;
            }
        }
        toks.len().saturating_sub(1)
    }

    fn requires_test(pred: &[Tok]) -> bool {
        let [Tok::P(b'('), inner @ .., Tok::P(b')')] = pred else {
            return false;
        };
        match inner {
            [Tok::Id("test")] => true,
            [Tok::Id("all"), rest @ ..] => {
                let mut depth = 0i32;
                rest.iter().any(|tok| {
                    depth += i32::from(*tok == Tok::P(b'(')) - i32::from(*tok == Tok::P(b')'));
                    depth == 1 && *tok == Tok::Id("test")
                })
            }
            _ => false,
        }
    }

    fn spans_and_mods(file: &str, toks: &[Tok]) -> (Vec<bool>, Vec<(String, bool)>) {
        let (file_dir, file_name) = file.rsplit_once('/').unwrap_or(("", file));
        let file_mod_dir = if matches!(file_name, "lib.rs" | "main.rs" | "mod.rs") {
            file_dir
        } else {
            file.strip_suffix(".rs").unwrap_or(file_dir)
        };
        let mut diff = vec![0i32; toks.len() + 1];
        let mut mark = |start: usize, end: usize| {
            diff[start.min(toks.len())] += 1;
            diff[end.min(toks.len())] -= 1;
        };
        let (mut test_ends, mut mods, mut braces) = (Vec::new(), Vec::new(), Vec::new());
        let (mut inline_mods, mut attr_end, mut path_attr) =
            (Vec::<(usize, String)>::new(), 0, None);
        for i in 0..toks.len() {
            braces.retain(|&end| i < end);
            inline_mods.retain(|(end, _)| i < *end);
            test_ends.retain(|&end| i < end);
            if toks[i] == Tok::P(b'{') {
                braces.push(close(toks, i) + 1);
            } else if toks[i] == Tok::P(b'#') {
                let inner = toks.get(i + 1) == Some(&Tok::P(b'!'));
                let bracket = i + 1 + usize::from(inner);
                if toks.get(bracket) == Some(&Tok::P(b'[')) {
                    let end = close(toks, bracket);
                    attr_end = attr_end.max(end + 1);
                    mark(i, end + 1);
                    let body = &toks[bracket + 1..end];
                    if !inner && let [Tok::Id("path"), Tok::P(b'='), Tok::Str(path)] = body {
                        path_attr = Some(*path);
                    }
                    if body.first() == Some(&Tok::Id("cfg")) && requires_test(&body[1..]) {
                        let span_end = if inner {
                            braces.last().copied().unwrap_or(toks.len())
                        } else {
                            let mut k = end + 1;
                            while toks.get(k) == Some(&Tok::P(b'#'))
                                && toks.get(k + 1) == Some(&Tok::P(b'['))
                            {
                                k = close(toks, k + 1) + 1;
                            }
                            let mut depth = 0i32;
                            match (k..toks.len()).find(|&j| {
                                depth += i32::from(matches!(toks[j], Tok::P(b'(' | b'[')))
                                    - i32::from(matches!(toks[j], Tok::P(b')' | b']')));
                                depth == 0 && matches!(toks[j], Tok::P(b';' | b'{'))
                            }) {
                                Some(j) if toks[j] == Tok::P(b'{') => close(toks, j) + 1,
                                Some(j) => j + 1,
                                None => i,
                            }
                        };
                        if span_end > i {
                            mark(i, span_end);
                            test_ends.push(span_end);
                        }
                    }
                }
            } else if toks[i] == Tok::Id("write")
                && toks.get(i + 1) == Some(&Tok::P(b'('))
                && i > 0
                && matches!(toks[i - 1], Tok::P(b':' | b'.'))
            {
                mark(i, close(toks, i + 1) + 1);
            } else if i >= attr_end {
                if toks[i] == Tok::Id("mod")
                    && let Some(Tok::Id(name)) = toks.get(i + 1)
                {
                    if toks.get(i + 2) == Some(&Tok::P(b'{')) {
                        let segment = path_attr.take().unwrap_or(name);
                        inline_mods.push((close(toks, i + 2) + 1, segment.to_owned()));
                    } else if toks.get(i + 2) == Some(&Tok::P(b';')) {
                        let in_test = !test_ends.is_empty();
                        let current_dir = inline_mods
                            .iter()
                            .fold(file_mod_dir.to_owned(), |acc, (_, seg)| {
                                norm(&acc, seg).unwrap_or(acc)
                            });
                        if let Some(explicit) = path_attr.take() {
                            let base = if inline_mods.is_empty() {
                                file_dir
                            } else {
                                &current_dir
                            };
                            mods.extend(norm(base, explicit).map(|r| (r, in_test)));
                        } else {
                            for suffix in [".rs", "/mod.rs"] {
                                mods.extend(
                                    norm(&current_dir, &format!("{name}{suffix}"))
                                        .map(|r| (r, in_test)),
                                );
                            }
                        }
                    }
                } else if matches!(toks[i], Tok::P(b';' | b'{')) {
                    path_attr = None;
                }
            }
        }
        let mut depth = 0i32;
        let skip_r3 = diff[..toks.len()]
            .iter()
            .map(|&delta| {
                depth += delta;
                depth > 0
            })
            .collect();
        (skip_r3, mods)
    }

    fn concat_paths(inner: &[Tok], bases: &[&str], manifest_dir: &str) -> Set<String> {
        let from_manifest = inner.len() >= 5
            && inner[0] == Tok::Id("env")
            && inner[1] == Tok::P(b'!')
            && matches!(inner[2], Tok::P(b'(' | b'[' | b'{'))
            && inner[3] == Tok::Str("CARGO_MANIFEST_DIR")
            && matches!(inner[4], Tok::P(b')' | b']' | b'}'));
        let mut joined = String::new();
        for tok in &inner[if from_manifest { 5 } else { 0 }..] {
            match tok {
                Tok::Str(part) => joined.push_str(part),
                Tok::P(b',') => {}
                _ => return Set::new(),
            }
        }
        let (target_bases, rel): (&[&str], &str) = if from_manifest {
            (&[manifest_dir], joined.strip_prefix('/').unwrap_or(&joined))
        } else {
            (bases, &joined)
        };
        target_bases
            .iter()
            .filter_map(|base| norm(base, rel))
            .collect()
    }

    fn is_read_call(toks: &[Tok], i: usize) -> bool {
        toks.get(i + 1) == Some(&Tok::P(b'('))
            && (toks[i] == Tok::Id("read_to_string")
                || (i > 0 && toks[i - 1] == Tok::P(b':') && toks[i] == Tok::Id("read"))
                || (i > 0
                    && matches!(toks[i - 1], Tok::P(b':' | b'.'))
                    && toks[i] == Tok::Id("open")))
    }

    fn const_or_str<'a>(toks: &[Tok<'a>], consts: &BTreeMap<&str, &'a str>) -> Option<&'a str> {
        match toks {
            [Tok::Str(lit)] => Some(*lit),
            [Tok::Id(name)] => consts.get(name).copied(),
            _ => None,
        }
    }

    fn lookup_scope<'a>(scopes: &'a [LocalScope], name: &str) -> Option<&'a Set<String>> {
        scopes
            .iter()
            .rev()
            .find_map(|(_, scope)| scope.get(name))
            .and_then(Option::as_ref)
    }

    fn step_scope<'a>(
        scopes: &mut Vec<LocalScope<'a>>,
        toks: &'a [Tok<'a>],
        i: usize,
        eval: impl FnOnce(&[LocalScope<'a>], &'a [Tok<'a>]) -> Set<String>,
    ) {
        scopes.retain(|(end, _)| i < *end);
        if toks[i] == Tok::P(b'{') {
            scopes.push((close(toks, i) + 1, BTreeMap::new()));
        }
        if toks[i] == Tok::Id("let") {
            let idx = i + 1 + usize::from(toks.get(i + 1) == Some(&Tok::Id("mut")));
            if let Some(Tok::Id(var_name)) = toks.get(idx)
                && let Some(rhs) = rhs_slice(toks, idx + 1)
            {
                let paths = eval(scopes, rhs);
                let top = &mut scopes.last_mut().unwrap().1;
                top.insert(var_name, (!paths.is_empty()).then_some(paths));
            }
        }
    }

    fn eval_path(
        expr: &[Tok],
        ctx: &RustContext,
        scopes: &[LocalScope],
        param: Option<&str>,
    ) -> Set<String> {
        let (mut current, mut i) = (Set::<String>::new(), 0);
        while i < expr.len() {
            let member = i > 0 && matches!(expr[i - 1], Tok::P(b'.' | b':'));
            match &expr[i] {
                Tok::Str("CARGO_MANIFEST_DIR")
                    if i >= 2
                        && matches!(expr[i - 1], Tok::P(b'(' | b'[' | b'{'))
                        && matches!(expr[i - 2], Tok::P(b'!') | Tok::Id("var" | "var_os")) =>
                {
                    current = Set::from([ctx.manifest_dir.to_owned()]);
                }
                Tok::Id("current" | "current_dir") if expr.get(i + 1) == Some(&Tok::P(b'(')) => {
                    current = Set::from([ctx.manifest_dir.to_owned(), String::new()]);
                }
                Tok::Id("concat")
                    if expr.get(i + 1) == Some(&Tok::P(b'!'))
                        && matches!(expr.get(i + 2), Some(Tok::P(b'(' | b'[' | b'{'))) =>
                {
                    let end = close(expr, i + 2);
                    current =
                        concat_paths(&expr[i + 3..end], &[ctx.manifest_dir, ""], ctx.manifest_dir);
                    i = end;
                }
                Tok::Id("join") if expr.get(i + 1) == Some(&Tok::P(b'(')) => {
                    let end = close(expr, i + 1);
                    let raw = &expr[i + 2..end];
                    let arg = raw.strip_prefix(&[Tok::P(b'&')]).unwrap_or(raw);
                    if !current.is_empty() && param.is_some_and(|p| arg == [Tok::Id(p)]) {
                        return current;
                    }
                    current = const_or_str(arg, &ctx.const_strings)
                        .into_iter()
                        .flat_map(|seg| current.iter().filter_map(move |base| norm(base, seg)))
                        .collect();
                    i = end;
                }
                Tok::Id("parent") if expr.get(i + 1) == Some(&Tok::P(b'(')) => {
                    current = current
                        .iter()
                        .filter(|base| !base.is_empty())
                        .map(|base| base.rsplit_once('/').map_or("", |(p, _)| p).to_owned())
                        .collect();
                    i = close(expr, i + 1);
                }
                Tok::Id(name) if !member && current.is_empty() => {
                    if expr.get(i + 1..i + 3) == Some(&[Tok::P(b'('), Tok::P(b')')]) {
                        current = ctx.helper_paths.get(name).cloned().unwrap_or_default();
                        i += 2;
                    } else if let Some(paths) = lookup_scope(scopes, name) {
                        current = paths.clone();
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if param.is_some() {
            return Set::new();
        }
        if !current.is_empty() {
            return current;
        }
        let trimmed = expr.strip_prefix(&[Tok::P(b'&')]).unwrap_or(expr);
        if let [Tok::Id(name)] = trimmed
            && let Some(paths) = ctx.const_paths.get(name)
        {
            return paths.clone();
        }
        let path_new =
            trimmed.len() >= 7 && matches!(trimmed[trimmed.len() - 7], Tok::Id("Path" | "PathBuf"));
        let bare = match trimmed {
            [Tok::Str(lit)] => Some(*lit),
            [
                ..,
                Tok::Id("new" | "from"),
                Tok::P(b'('),
                Tok::Str(lit),
                Tok::P(b')'),
            ] if path_new => Some(*lit),
            _ => None,
        };
        let mut out = Set::new();
        if let Some(lit) = bare {
            out.extend(norm(ctx.manifest_dir, lit));
            out.extend(norm("", lit));
        }
        out
    }

    fn rhs_slice<'a>(toks: &'a [Tok<'a>], start: usize) -> Option<&'a [Tok<'a>]> {
        let eq = (start..toks.len()).find(|&j| toks[j] == Tok::P(b'='))?;
        let semi = (eq + 1..toks.len()).find(|&j| toks[j] == Tok::P(b';'))?;
        Some(&toks[eq + 1..semi])
    }

    fn extract_reader_bases(body: &[Tok], param: &str, ctx: &RustContext) -> Set<String> {
        let mut locals = vec![(usize::MAX, BTreeMap::new())];
        let mut param_locals = vec![(usize::MAX, BTreeMap::new())];
        let mut bases = Set::new();
        for j in 0..body.len() {
            locals.retain(|(end, _)| j < *end);
            step_scope(&mut param_locals, body, j, |_, rhs| {
                eval_path(rhs, ctx, &locals, Some(param))
            });
            step_scope(&mut locals, body, j, |s, rhs| eval_path(rhs, ctx, s, None));
            if is_read_call(body, j) {
                let arg = &body[j + 2..close(body, j + 1)];
                bases.extend(eval_path(arg, ctx, &locals, Some(param)));
                if let [Tok::Id(var_name)] = arg.strip_prefix(&[Tok::P(b'&')]).unwrap_or(arg) {
                    bases.extend(
                        lookup_scope(&param_locals, var_name)
                            .into_iter()
                            .flatten()
                            .cloned(),
                    );
                }
            } else if let Tok::Id(callee) = body[j]
                && body.get(j + 1) == Some(&Tok::P(b'('))
                && let Some(callee_bases) = ctx.reader_helpers.get(callee)
                && body[j + 2..close(body, j + 1)] == [Tok::Id(param)]
            {
                bases.extend(callee_bases.iter().cloned());
            }
        }
        bases
    }

    fn scan_rust(
        path: &str,
        manifest_dir: &str,
        toks: &[Tok],
        skip_r3: &[bool],
        test_file: bool,
    ) -> Set<String> {
        let (mut out, file_dir) = (Set::new(), path.rsplit_once('/').map_or("", |(dir, _)| dir));
        let mut ctx = RustContext {
            manifest_dir,
            ..Default::default()
        };
        for i in 0..toks.len() {
            if matches!(toks[i], Tok::Id("const" | "static"))
                && let Some(Tok::Id(name)) = toks.get(i + 1)
                && let Some(rhs) = rhs_slice(toks, i + 2)
            {
                if let [Tok::Str(lit)] = rhs {
                    ctx.const_strings.insert(*name, *lit);
                }
                let paths = eval_path(rhs, &ctx, &[], None);
                if !paths.is_empty() {
                    ctx.const_paths.insert(*name, paths);
                }
            }
        }
        for _ in 0..2 {
            for i in 0..toks.len() {
                if toks[i] == Tok::Id("fn")
                    && let (Some(Tok::Id(name)), Some(Tok::P(b'('))) =
                        (toks.get(i + 1), toks.get(i + 2))
                {
                    let param_end = close(toks, i + 2);
                    if let Some(open) = (param_end + 1..toks.len())
                        .find(|&j| matches!(toks[j], Tok::P(b'{' | b';')))
                        .filter(|&j| toks[j] == Tok::P(b'{'))
                    {
                        let body = &toks[open + 1..close(toks, open)];
                        if param_end == i + 3 {
                            let paths = eval_path(body, &ctx, &[], None);
                            if !paths.is_empty() {
                                ctx.helper_paths.insert(*name, paths);
                            }
                        } else if let Some(Tok::Id(param)) = toks.get(i + 3) {
                            let bases = extract_reader_bases(body, param, &ctx);
                            if !bases.is_empty() {
                                ctx.reader_helpers.insert(*name, bases);
                            }
                        }
                    }
                }
            }
        }
        let mut local_scopes = vec![(usize::MAX, BTreeMap::new())];
        for i in 0..toks.len() {
            if toks[i] == Tok::Id("fn") {
                local_scopes.truncate(1);
                local_scopes[0].1.clear();
            }
            step_scope(&mut local_scopes, toks, i, |s, rhs| {
                eval_path(rhs, &ctx, s, None)
            });
            if matches!(toks[i], Tok::Id("include_str" | "include_bytes"))
                && toks.get(i + 1) == Some(&Tok::P(b'!'))
                && matches!(toks.get(i + 2), Some(Tok::P(b'(' | b'[' | b'{')))
            {
                let args = &toks[i + 3..close(toks, i + 2)];
                if let [Tok::Str(lit)] = args {
                    add_md(&mut out, file_dir, lit, true);
                } else if args.starts_with(&[Tok::Id("concat"), Tok::P(b'!')]) && args.len() >= 4 {
                    let inner = &args[3..args.len() - 1];
                    push_md(&mut out, concat_paths(inner, &[file_dir], manifest_dir));
                }
            }
            if is_read_call(toks, i) {
                let expr = &toks[i + 2..close(toks, i + 1)];
                push_md(&mut out, eval_path(expr, &ctx, &local_scopes, None));
            }
            if let Tok::Id(callee) = toks[i]
                && toks.get(i + 1) == Some(&Tok::P(b'('))
                && let Some(bases) = ctx.reader_helpers.get(callee)
                && let Some(seg) =
                    const_or_str(&toks[i + 2..close(toks, i + 1)], &ctx.const_strings)
            {
                for base in bases {
                    push_md(&mut out, norm(base, seg));
                }
            }
            if !test_file
                && let Tok::Str(lit) = toks[i]
                && !skip_r3[i]
            {
                add_md(&mut out, file_dir, lit, false);
            }
        }
        out
    }

    fn scan_nix_str(
        text: &str,
        start: usize,
        dir: &str,
        out: &mut Set<String>,
        indented: bool,
        joined_base: Option<&str>,
    ) -> usize {
        let (bytes, mut i, mut has_interp, mut body_end) =
            (text.as_bytes(), start, false, text.len());
        let close_delim: &[u8] = if indented { b"''" } else { b"\"" };
        while i < bytes.len() {
            if indented && (bytes[i..].starts_with(b"'''") || bytes[i..].starts_with(b"''$")) {
                i += 3;
            } else if indented && bytes[i..].starts_with(b"''\\") {
                let next_len = text[i + 3..].chars().next().map_or(0, char::len_utf8);
                i = (i + 3 + next_len).min(bytes.len());
            } else if bytes[i..].starts_with(close_delim) {
                (body_end, i) = (i, i + close_delim.len());
                break;
            } else if !indented && bytes[i] == b'\\' {
                i = (i + 2).min(bytes.len());
            } else if bytes[i..].starts_with(b"$$") {
                i += 2;
            } else if bytes[i..].starts_with(b"${") {
                has_interp = true;
                let stop: &[u8] = if indented { b"\'$" } else { b"\"\\$" };
                let (next_i, base) = scan_nix(text, i + 2, dir, out, true);
                i = next_i;
                if let Some(base) = base {
                    let suffix_start = i;
                    while i < bytes.len() && !stop.contains(&bytes[i]) && bytes[i] > b' ' {
                        i += 1;
                    }
                    if i > suffix_start {
                        add_md(out, dir, &format!("{base}{}", &text[suffix_start..i]), true);
                    }
                }
            } else {
                i += 1;
            }
        }
        if !has_interp {
            let mut raw = &text[start..body_end];
            if indented {
                raw = raw.trim();
            }
            if let Some(base) = joined_base {
                add_md(out, dir, &format!("{base}{raw}"), true);
            }
            add_md(out, dir, raw, false);
        }
        i
    }

    fn scan_nix(
        text: &str,
        mut i: usize,
        dir: &str,
        out: &mut Set<String>,
        stop_on_rbrace: bool,
    ) -> (usize, Option<String>) {
        let bytes = text.as_bytes();
        let is_path_byte = |byte: u8| byte.is_ascii_alphanumeric() || b"._+-/".contains(&byte);
        let is_ident_cont = |byte: u8| byte.is_ascii_alphanumeric() || b"_\'-".contains(&byte);
        let (mut brace_depth, mut last_path, mut after_plus) = (0usize, None::<&str>, false);
        let (mut interp_path, mut interp_tokens) = (None::<String>, 0usize);
        while i < bytes.len() {
            if bytes[i] == b'#' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            } else if bytes[i..].starts_with(b"/*") {
                i = bytes[i + 2..]
                    .windows(2)
                    .position(|pair| pair == b"*/")
                    .map_or(bytes.len(), |offset| i + offset + 4);
            } else if bytes[i] == b'"'
                || (bytes[i..].starts_with(b"''") && (i == 0 || !is_ident_cont(bytes[i - 1])))
            {
                let indented = bytes[i] == b'\'';
                let joined_base = after_plus.then_some(()).and(last_path);
                i = scan_nix_str(
                    text,
                    i + 1 + usize::from(indented),
                    dir,
                    out,
                    indented,
                    joined_base,
                );
                interp_tokens += 1;
                (last_path, after_plus) = (None, false);
            } else if (bytes[i..].starts_with(b"./") || bytes[i..].starts_with(b"../"))
                && (i == 0 || !is_path_byte(bytes[i - 1]))
            {
                let start = i;
                while i < bytes.len() && is_path_byte(bytes[i]) {
                    i += 1;
                }
                let raw = &text[start..i];
                add_md(out, dir, raw, true);
                (last_path, after_plus) = (Some(raw), false);
                interp_tokens += 1;
                interp_path = Some(raw.to_owned());
            } else if bytes[i] == b'}' && stop_on_rbrace && brace_depth == 0 {
                return (i + 1, (interp_tokens == 1).then_some(()).and(interp_path));
            } else if bytes[i] == b'+' && last_path.is_some() {
                interp_tokens += 1;
                (after_plus, i) = (true, i + 1);
            } else {
                if bytes[i] == b'{' {
                    brace_depth += 1;
                } else if bytes[i] == b'}' {
                    brace_depth = brace_depth.saturating_sub(1);
                }
                if !bytes[i].is_ascii_whitespace() {
                    interp_tokens += 1;
                    (last_path, after_plus) = (None, false);
                }
                i += 1;
            }
        }
        (i, None)
    }

    fn unlisted_readers(
        files: &[(&str, &str)],
        manifests: &[&str],
        tracked_md: &Set<&str>,
        allowed: &[&str],
    ) -> Vec<String> {
        let rs_files: Set<&str> = files
            .iter()
            .filter_map(|&(path, _)| path.ends_with(".rs").then_some(path))
            .collect();
        let (mut parsed, mut test_files, mut missing) = (Vec::new(), Set::new(), Vec::new());
        let mut incoming: BTreeMap<&str, Vec<(&str, bool)>> = BTreeMap::new();
        let mut collect = |path: &str, found: Set<String>| {
            missing.extend(
                found
                    .into_iter()
                    .filter(|t| tracked_md.contains(t.as_str()) && !allowed.contains(&t.as_str()))
                    .map(|t| format!("{path} -> {t}")),
            );
        };
        for &(path, text) in files {
            if path.ends_with(".nix") {
                let (mut found, dir) = (Set::new(), path.rsplit_once('/').map_or("", |(d, _)| d));
                scan_nix(text, 0, dir, &mut found, false);
                collect(path, found);
                continue;
            } else if !path.ends_with(".rs") {
                continue;
            }
            let manifest_dir = manifests
                .iter()
                .copied()
                .filter(|dir| dir.is_empty() || path.starts_with(&format!("{dir}/")))
                .max_by_key(|dir| dir.len())
                .unwrap_or("");
            let rel = path.strip_prefix(manifest_dir).unwrap_or(path);
            if rel.trim_start_matches('/').starts_with("tests/") {
                test_files.insert(path);
            }
            let toks = lex_rust(text);
            let (skip_r3, mods) = spans_and_mods(path, &toks);
            for (child, is_test) in mods {
                if let Some(&target) = rs_files.get(child.as_str()) {
                    incoming.entry(target).or_default().push((path, is_test));
                }
            }
            parsed.push((path, manifest_dir, toks, skip_r3));
        }
        let mut changed = true;
        while changed {
            changed = false;
            for (&child, edges) in &incoming {
                if !test_files.contains(child)
                    && edges
                        .iter()
                        .all(|&(parent, is_test)| is_test || test_files.contains(parent))
                {
                    changed |= test_files.insert(child);
                }
            }
        }
        for (path, manifest_dir, toks, skip_r3) in &parsed {
            let found = scan_rust(path, manifest_dir, toks, skip_r3, test_files.contains(path));
            collect(path, found);
        }
        missing.sort();
        missing
    }

    #[test]
    fn source_reader_guard_catches_omissions_and_ignores_non_readers() {
        let tracked: Set<&str> = "\
            README.md REVIEW.md CHANGELOG.md docs/BENCH.md docs/DEVELOPMENT.md \
            docs/INSTALLER.md docs/UNSAFE.md docs/USAGE.md a/b/docs/INSTALLER.md \
            a/b/docs/USAGE.md nix/notices/audit-evidence.md venus/docs/CRATES.md"
            .split_whitespace()
            .collect();
        let one = |path: &str, src: &str, want: &str| {
            let expected: Vec<_> = want
                .split_whitespace()
                .map(|md| format!("{path} -> {md}"))
                .collect();
            assert_eq!(
                unlisted_readers(&[(path, src)], &["", "a", "a/b"], &tracked, &[]),
                expected,
                "{path}"
            );
        };
        // Row 1: R1 isolated in an integration test (R3 off) with distinct targets.
        one(
            "a/b/tests/f.rs",
            r##"const A: &str = include_str!("../../../docs/DEVELOPMENT.md"); const B: &[u8] = include_bytes!(/* c */ r#"../../../docs/INSTALLER.md"#); const C: &str = include_str!(concat!("../../../CHANGELOG.m", "d")); const D: &str = include_str!("../../../README.m\
d");"##,
            "CHANGELOG.md README.md docs/DEVELOPMENT.md docs/INSTALLER.md",
        );
        // Row 2: CARGO_MANIFEST_DIR and relative concat! in include_str! and evaluated consts.
        one(
            "a/b/tests/s.rs",
            r#"const INC: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/DEVELOPMENT.md")); const DOC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/USAGE.md"); const REL: &str = concat!("docs/", "INSTALLER.md"); fn t() { let _ = fs::read_to_string(DOC); let _ = fs::read_to_string(REL); }"#,
            "a/b/docs/INSTALLER.md docs/DEVELOPMENT.md docs/INSTALLER.md docs/USAGE.md",
        );
        // Row 3: forward const, scoped reader helper, fixed-read write helper, let mut, bare/current_dir.
        one(
            "a/b/f.rs",
            r#"#[cfg(test)] mod t { fn f() { let mut p = repo_root().join(DOC); let _ = fs::read_to_string(&p); let _ = fs::read_to_string(doc_path()); let _ = read_doc("README.md"); let _ = write_doc("../UNSAFE.md"); let _ = File::open("docs/INSTALLER.md"); let _ = fs::read_to_string(std::env::current_dir().unwrap().join("docs/USAGE.md")); } fn repo_root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") } fn doc_path() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../../CHANGELOG.md") } fn read_doc(p: &str) { let root = repo_root(); { let root = Repo::new("t").dir; } let path = root.join(p); { let path = Repo::new("t").dir.join(p); } let _ = fs::read_to_string(&path); } fn write_doc(p: &str) { let _ = fs::read_to_string(repo_root().join("docs/BENCH.md")); let _ = fs::write(Repo::new("t").dir.join(p), "x"); } const DOC: &str = "REVIEW.md"; }"#,
            "CHANGELOG.md README.md REVIEW.md a/b/docs/INSTALLER.md a/b/docs/USAGE.md docs/BENCH.md docs/INSTALLER.md docs/USAGE.md",
        );
        // Row 4: temp-repo fixture, shadowed let invalidation, and scope restoration on exit.
        one(
            "a/b/f.rs",
            r#"#[cfg(test)] mod t { fn f() { let repo = Repo::new("t"); repo.write("REVIEW.md", "x"); let out = repo.dir.join("e"); let _ = fs::read_to_string(out.join("REVIEW.md")); let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."); { let root = Repo::new("shadow"); let _ = fs::read_to_string(root.join("REVIEW.md")); } let _ = fs::read_to_string(root.join("CHANGELOG.md")); } }"#,
            "CHANGELOG.md",
        );
        // Row 5: cfg(any), nested all(all(test)), depth-1 all(test, ...), and module-scoped #![cfg(test)].
        one(
            "a/b/f.rs",
            r#"#[cfg(any(test, unix))] const P: &str = "docs/DEVELOPMENT.md"; #[cfg(all(all(test)))] const N: &str = "docs/UNSAFE.md"; #[cfg(all(test, not(windows)))] const T: &str = "README.md"; mod inner { #![cfg(test)] const F: &str = "CHANGELOG.md"; } const AFTER: &str = "REVIEW.md";"#,
            "REVIEW.md docs/DEVELOPMENT.md docs/UNSAFE.md",
        );
        // Row 6: bidirectional module propagation, inline mod directories, and integration tests.
        let mod_files = [
            ("a/src/lib.rs", "mod prod; #[cfg(test)] mod tests;"),
            ("a/src/prod.rs", r#"const P: &str = "README.md";"#),
            ("a/src/tests/mod.rs", "mod sub;"),
            (
                "a/src/tests/sub.rs",
                r#"fn t() { let _ = ("venus/docs/CRATES.md", "README.md"); }"#,
            ),
            ("a/src/sup.rs", "#[cfg(test)] mod tests { mod child; }"),
            (
                "a/src/sup/tests/child.rs",
                r#"fn t() { let _ = "CHANGELOG.md"; }"#,
            ),
            ("a/tests/it.rs", r#"fn t() { let _ = "REVIEW.md"; }"#),
        ];
        assert_eq!(
            unlisted_readers(&mod_files, &["", "a"], &tracked, &[]),
            vec!["a/src/prod.rs -> README.md"]
        );
        // Row 7: positive-after-hazard Rust lexical sync including bare tracked attr path.
        one(
            "a/b/f.rs",
            "fn f<'a, 'static>(x: &'a str) -> &'a str { let _ = ('\"', '\\'', '\\\\', '\\x22', '\\u{22}', b'\"', b'\\''); let _ = (b\"a\\\"b\\\\\", c\"x\\\\y\", r#\"a\"b\"#, br##\"x\"#y\"##, cr#\"z\"\"#); let _ = (\"\\\\\", \"\\\"\"); /* outer /* \"unclosed */ */ #[ignore = \"README.md\"] let _ = include_str!(\"../../docs/DEVELOPMENT.md\"); x }",
            "docs/DEVELOPMENT.md",
        );
        // Row 8: quoted line comments, nested block comment with reader between inner and outer */.
        one(
            "a/b/f.rs",
            "// \"docs/DEVELOPMENT.md\"\n/// \"venus/docs/CRATES.md\"\n/* outer /* inner */ include_str!(\"../../REVIEW.md\") */\nfn main() { fs::write(demo.join(\"README.md\"), \"see docs/INSTALLER.md\"); let _ = fs::read(&path); }",
            "",
        );
        // Row 9: Nix positives, distinct-target negatives, interpolation suffixes, indented +, $$, drv''.
        one(
            "nix/notices/d.nix",
            "# ../../README.md\n/* ../../REVIEW.md */\nlet a = ''${./audit-evidence.md}''; b = ''pre ''${../../README.md} ''\\n ../../CHANGELOG.md ''' ../../REVIEW.md ${../../docs/DEVELOPMENT.md}''; c = \"a\\\"b\\\\c\\${../../README.md}$${../../README.md}\"; c2 = ''$${../../README.md}''; d = \"${pkgs.runCommand \"k\" { x = [ 1 ]; } ''tar ${../../venus/docs/CRATES.md} > \"$out\"''}\"; e = \"${../../docs}/INSTALLER.md\"; f = ../../docs + ''/USAGE.md''; g = ../../docs + \"/UNSAFE.md\"; h = drv'' ../../docs/BENCH.md; u = \"https://example.com/README.md\"; dir = ../orbit/docs; in [ a b c c2 d e f g h u dir ]",
            "docs/BENCH.md docs/DEVELOPMENT.md docs/INSTALLER.md docs/UNSAFE.md docs/USAGE.md nix/notices/audit-evidence.md venus/docs/CRATES.md",
        );
    }

    #[test]
    fn every_pattern_sits_in_one_rule_with_a_reason() {
        for rule in RULES {
            assert!(!rule.reason.is_empty());
            assert!(!rule.patterns.is_empty());
        }
        let rendered = render();
        for rule in RULES {
            for pattern in rule.patterns {
                assert!(rendered.contains(&format!("path: {pattern} ")));
            }
        }
        for token in RISKY_TOKENS {
            assert!(rendered.contains(&format!("line: {token} ")));
        }
    }
}
