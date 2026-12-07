//! The report: its JSON shape and its Markdown tables.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::measure::Package;
use crate::nix::DarwinCi;
use crate::sys::Hardware;

pub const EON_TARGETS: [&str; 3] = ["default", "no-helix", "eonbase"];
pub const PEERS: [&str; 6] = ["ghostty", "wezterm", "kitty", "alacritty", "zellij", "tmux"];
const TERMINALS: [&str; 4] = ["ghostty", "wezterm", "kitty", "alacritty"];

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub trials: usize,
    pub median_s: Option<f64>,
    pub min_s: Option<f64>,
    pub max_s: Option<f64>,
    pub samples_s: Vec<f64>,
}

impl Stats {
    /// Median, minimum and maximum of `samples`, in run order, rounded to
    /// 0.1 ms.
    pub fn of(samples: &[f64]) -> Self {
        let round = |x: f64| (x * 10_000.0).round() / 10_000.0;
        let mut sorted: Vec<f64> = samples.iter().copied().map(round).collect();
        sorted.sort_by(f64::total_cmp);
        let n = sorted.len();
        let median = (n > 0).then(|| match n % 2 {
            1 => sorted[n / 2],
            _ => round((sorted[n / 2 - 1] + sorted[n / 2]) / 2.0),
        });
        Self {
            trials: n,
            median_s: median,
            min_s: sorted.first().copied(),
            max_s: sorted.last().copied(),
            samples_s: samples.iter().copied().map(round).collect(),
        }
    }
}

/// Timed substitutions into fresh stores, with what the last one fetched.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Remote {
    pub time: Stats,
    pub fetched_paths: usize,
    pub fetched_nar_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct EonInstall {
    /// The one revision every column of this row measures.
    pub rev: String,
    pub store_path: String,
    pub head_on_cache: Option<bool>,
    pub cold_remote: Option<Remote>,
    pub local_io: Option<Stats>,
    pub prev_rev: Option<String>,
    pub incremental: Option<Remote>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PeerInstall {
    pub cold_remote: Option<Remote>,
    pub local_io: Option<Stats>,
}

/// Metric #9: the checkout's manual bundle archive and what it extracts to.
#[derive(Clone, Debug, Serialize)]
pub struct Bundle {
    pub archive: String,
    pub archive_bytes: u64,
    pub extracted_bytes: u64,
    pub extracted_files: u64,
}

/// Metric #10: the manual bundle's download, checksum verification and
/// extract, from a published release or the local `.#release` output.
#[derive(Clone, Debug, Serialize)]
pub struct BundleInstall {
    /// The release tag, or the checkout's revision for `.#release`.
    pub rev: String,
    pub source: String,
    pub archive: String,
    pub archive_bytes: u64,
    pub archive_url: Option<String>,
    /// The `SHA256SUMS` URL or path the archive was verified against.
    pub checksums: String,
    /// The verified digest, equal to the manifest's entry.
    pub sha256: String,
    /// `None` when there was no download leg.
    pub download: Option<Stats>,
    pub verify: Stats,
    pub extract: Stats,
    /// Download (when timed), verify and extract, per trial.
    pub total: Stats,
    pub notes: Vec<String>,
}

#[derive(Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub timestamp_utc: String,
    pub head_sha: String,
    pub system: String,
    pub nixpkgs_rev: String,
    pub trials: usize,
    pub command: String,
    pub hardware: Hardware,
    /// `uptime`'s load averages when the run started and when it ended.
    pub load_average: [Option<String>; 2],
    pub eon: BTreeMap<String, Package>,
    pub manual_bundle: Option<Bundle>,
    pub bundle_install: Option<BundleInstall>,
    pub darwin_ci: Option<DarwinCi>,
    pub peers: BTreeMap<String, Package>,
    pub eon_installs: BTreeMap<String, EonInstall>,
    pub peer_installs: BTreeMap<String, PeerInstall>,
    /// Run-wide notes, such as a peer that does not evaluate on `system`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
}

fn opt_mib(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "—".into(), mib)
}

fn secs(stats: Option<&Stats>) -> String {
    match stats {
        Some(Stats {
            median_s: Some(median),
            min_s: Some(min),
            max_s: Some(max),
            ..
        }) => format!("{median:.2}s ({min:.2}–{max:.2}s)"),
        _ => "—".into(),
    }
}

/// A revision's first eight characters, keeping a `-dirty` suffix.
pub fn short(rev: &str) -> String {
    let (sha, dirty) = rev
        .strip_suffix("-dirty")
        .map_or((rev, ""), |sha| (sha, "-dirty"));
    format!("{}{dirty}", sha.get(..8).unwrap_or(sha))
}

fn table(header: &str, align: &str, rows: Vec<String>) -> Vec<String> {
    [header.to_owned(), align.to_owned()]
        .into_iter()
        .chain(rows)
        .collect()
}

pub fn render_markdown(r: &Report) -> String {
    let hw = &r.hardware;
    let mut m9 = Vec::new();
    for (name, label) in EON_TARGETS
        .iter()
        .zip(["Eon full stack", "Eon (no Helix)", "Eon bare"])
    {
        if let Some(t) = r.eon.get(*name) {
            m9.push(format!(
                "| `eon.{name}` | {label} | `{}` | {} | {} | {} |",
                t.version,
                mib(t.closure_bytes),
                t.closure_paths,
                mib(t.nar_bytes)
            ));
        }
    }
    if let (Some(b), Some(t)) = (&r.manual_bundle, r.eon.get("default")) {
        m9.push(format!(
            "| `manual-bundle` | Linux archive | `{}` | {} extracted | {} files | {} `.tar.zst` |",
            t.version,
            mib(b.extracted_bytes),
            b.extracted_files,
            mib(b.archive_bytes)
        ));
    }
    if let Some(d) = &r.darwin_ci {
        m9.push(format!(
            "| `eon.default` (Darwin CI) | `aarch64-darwin` run {} | `{}` | {} | — | — |",
            d.run_id,
            short(&d.head_sha),
            opt_mib(d.default_closure_nar_bytes)
        ));
    }
    for name in PEERS {
        if let Some(p) = r.peers.get(name) {
            let kind = if TERMINALS.contains(&name) {
                "Terminal"
            } else {
                "Mux"
            };
            m9.push(format!(
                "| `{name}` | {kind} (`nixpkgs`) | `{}` | {} | {} | {} |",
                p.version,
                mib(p.closure_bytes),
                p.closure_paths,
                mib(p.nar_bytes)
            ));
        }
    }

    let mut bins = Vec::new();
    let eon_bins = r.eon.get("eonbase").map(|p| ("eon", p));
    for (package, p) in eon_bins.into_iter().chain(
        PEERS
            .iter()
            .filter_map(|n| r.peers.get(*n).map(|p| (*n, p))),
    ) {
        for b in &p.binaries {
            let delta = match (b.pre_stripped, b.stripped_bytes) {
                (Some(true), _) => "0 (pre-stripped)".to_owned(),
                (_, Some(stripped)) => mib(b.shipped_bytes.saturating_sub(stripped)),
                _ => "—".to_owned(),
            };
            bins.push(format!(
                "| `{package}` | `{}` | {} | {} | {delta} | {} |",
                b.name,
                mib(b.shipped_bytes),
                opt_mib(b.stripped_bytes),
                b.note.unwrap_or("")
            ));
        }
    }

    let mut m10 = Vec::new();
    for name in EON_TARGETS {
        let Some(i) = r.eon_installs.get(name) else {
            continue;
        };
        let incremental = match (&i.incremental, &i.prev_rev) {
            (Some(inc), Some(prev)) => format!(
                "{}; +{} paths, {} NAR (`{}` → `{}`)",
                secs(Some(&inc.time)),
                inc.fetched_paths,
                mib(inc.fetched_nar_bytes),
                short(prev),
                short(&i.rev)
            ),
            _ => "—".into(),
        };
        m10.push(format!(
            "| `eon.{name}` | `{}` | {} | {} | {incremental} | {} |",
            short(&i.rev),
            remote(i.cold_remote.as_ref()),
            secs(i.local_io.as_ref()),
            i.notes.join("; ")
        ));
    }
    if let Some(b) = &r.bundle_install {
        // A commit is shortened; a tag or `--bundle-url` is kept whole.
        let sha = b.rev.trim_end_matches("-dirty");
        let rev = match sha.bytes().all(|c| c.is_ascii_hexdigit()) {
            true => short(&b.rev),
            false => b.rev.clone(),
        };
        let download = match &b.download {
            Some(d) => format!("download {}", secs(Some(d))),
            None => "— (no download)".into(),
        };
        let notes = [format!(
            "verify {} against `SHA256SUMS` (`{}…`), extract {}; total {}; {} `{}` ({})",
            secs(Some(&b.verify)),
            &b.sha256[..b.sha256.len().min(12)],
            secs(Some(&b.extract)),
            secs(Some(&b.total)),
            b.source,
            b.archive,
            mib(b.archive_bytes)
        )]
        .into_iter()
        .chain(b.notes.iter().cloned())
        .collect::<Vec<_>>()
        .join("; ");
        m10.push(format!(
            "| `manual-bundle` | `{rev}` | {download} | — | — | {notes} |"
        ));
    }
    for name in PEERS {
        if let Some(i) = r.peer_installs.get(name) {
            m10.push(format!(
                "| `{name}` | `{}` | {} | {} | — | `cache.nixos.org` only |",
                short(&r.nixpkgs_rev),
                remote(i.cold_remote.as_ref()),
                secs(i.local_io.as_ref())
            ));
        }
    }

    let mut lines = vec![
        format!(
            "# Eon Footprint & Cached Install Benchmark (`{}`)",
            short(&r.head_sha)
        ),
        String::new(),
        format!(
            "- **HEAD:** `{}` | **System:** `{}` | **nixpkgs:** `{}` | **Trials:** {}",
            r.head_sha,
            r.system,
            &r.nixpkgs_rev[..r.nixpkgs_rev.len().min(12)],
            r.trials
        ),
        format!(
            "- **Hardware:** {} ({}T, {} GiB RAM, {}) | {}",
            hw.cpu.as_deref().unwrap_or("unknown CPU"),
            hw.cpu_count,
            hw.ram_gib.map_or_else(|| "?".into(), |g| g.to_string()),
            hw.os,
            hw.nix_version
        ),
        format!(
            "- **UTC:** {} | **Command:** `{}`",
            r.timestamp_utc, r.command
        ),
        format!(
            "- **Load average (1/5/15 min):** start {}, end {}",
            r.load_average[0].as_deref().unwrap_or("unknown"),
            r.load_average[1].as_deref().unwrap_or("unknown")
        ),
    ];
    if !r.notes.is_empty() {
        lines.push(format!("- **Notes:** {}", r.notes.join("; ")));
    }
    lines.extend([
        String::new(),
        "## Metric #9: Nix Closure, NAR and Bundle Footprint".into(),
        String::new(),
    ]);
    lines.extend(table(
        "| Target | Category | Version | Closure (NAR) | Paths | Top NAR / Archive |",
        "| --- | --- | ---: | ---: | ---: | ---: |",
        m9,
    ));
    lines.extend([
        String::new(),
        "## Per-Binary Sizes (Shipped vs Stripped)".into(),
        String::new(),
    ]);
    lines.extend(table(
        "| Package | Binary | Shipped | Stripped | Strip Delta | Note |",
        "| --- | --- | ---: | ---: | ---: | --- |",
        bins,
    ));
    lines.extend([
        String::new(),
        "## Metric #10: Cold and Incremental Cached Install / Update Time".into(),
        String::new(),
    ]);
    lines.extend(table(
        "| Target | Rev | Cold Remote (`--max-jobs 0`) | Local Store I/O (warm page cache) | Incremental Update | Notes |",
        "| --- | --- | ---: | ---: | --- | --- |",
        m10,
    ));
    lines.extend([
        String::new(),
        "Method:".into(),
        String::new(),
        "- Every column of a row measures the row's one revision: the newest CI revision whose package Eon's Cachix serves (a run can succeed without publishing), or HEAD when none is served. Each trial is one round over every target in a fixed order, and `sync` runs before each timed step. On Linux `sync` waits for writeback, so one step's writes do not land in the next; macOS's `sync(2)` only schedules writeback (`MNT_NOWAIT`), so there a step can overlap the previous step's writes.".into(),
        "- Cold remote: `nix build --max-jobs 0` into a fresh store root with only the row's binary caches, no `NIX_CONFIG`, no configured extra substituters, no build fallback and a private narinfo cache.".into(),
        "- Local store I/O: `nix copy` from the host store into a fresh store root. Its sources are warm in the page cache (dropping it needs root), so this is warm-cache local I/O, not a cold disk read. The manual bundle's extract reads the archive its verify step just hashed, warm too.".into(),
        "- Incremental update: a fresh store holding the closure of the newest older revision that Eon's Cachix serves under another store path substitutes the row's revision; paths and NAR bytes count newly registered store paths.".into(),
        "- Manual bundle: a timed `curl` download (HTTPS only) of the release's host archive into a fresh directory, a timed SHA-256 check against the archive's entry in the release's `SHA256SUMS` (a mismatch fails the run), and a timed `tar --zstd -x`. Without a published release, the local `.#release` output, the derivation that writes the release's files and `SHA256SUMS`, supplies both and the download leg is not timed. `SHA256SUMS.sig` is not checked.".into(),
        String::new(),
        "## Summary (Wins and Losses)".into(),
        String::new(),
    ]);
    lines.extend(summary(r));
    lines.join("\n") + "\n"
}

fn remote(remote: Option<&Remote>) -> String {
    remote.map_or_else(
        || "—".into(),
        |c| format!("{} (+{} paths)", secs(Some(&c.time)), c.fetched_paths),
    )
}

fn summary(r: &Report) -> Vec<String> {
    let (Some(base), Some(full)) = (r.eon.get("eonbase"), r.eon.get("default")) else {
        return Vec::new();
    };
    let sized = |pick: fn(u64, u64) -> bool| {
        let names: Vec<String> = PEERS
            .iter()
            .filter_map(|n| r.peers.get(*n).map(|p| (n, p)))
            .filter(|(_, p)| pick(p.closure_bytes, base.closure_bytes))
            .map(|(n, p)| format!("`{n}` ({})", mib(p.closure_bytes)))
            .collect();
        if names.is_empty() {
            "none".into()
        } else {
            names.join(", ")
        }
    };
    let mut out = vec![
        format!(
            "- **Bare (`eonbase` {}):** smaller closure than {}; larger than {}.",
            mib(base.closure_bytes),
            sized(|peer, eon| peer > eon),
            sized(|peer, eon| peer <= eon)
        ),
        format!(
            "- **Stack (`default` {}):** bundles shell, Helix, Yazi, lazygit and fonts{}.",
            mib(full.closure_bytes),
            r.eon.get("no-helix").map_or(String::new(), |nh| format!(
                "; `no-helix` saves {}",
                mib(full.closure_bytes.saturating_sub(nh.closure_bytes))
            ))
        ),
    ];
    if let Some(venus) = base.binaries.iter().find(|b| b.name == "eon-venus") {
        let pre: Vec<String> = PEERS
            .iter()
            .filter_map(|n| r.peers.get(*n).map(|p| (n, p)))
            .flat_map(|(n, p)| p.binaries.iter().map(move |b| (n, b)))
            .filter(|(_, b)| b.pre_stripped == Some(true))
            .map(|(n, b)| format!("`{n}/{}`", b.name))
            .collect();
        out.push(format!(
            "- **Symbols:** `eon-venus` ships at {} (stripped {}); already stripped among peers: {}.",
            mib(venus.shipped_bytes),
            opt_mib(venus.stripped_bytes),
            if pre.is_empty() { "none".into() } else { pre.join(", ") }
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::{Binary, KITTY_LAUNCHER, peer_bins, pre_stripped};

    fn package(closure: u64, binaries: Vec<Binary>) -> Package {
        Package {
            version: "1.0".into(),
            store_path: "/nix/store/x".into(),
            closure_paths: 3,
            closure_bytes: closure,
            nar_bytes: 1,
            binaries,
        }
    }

    fn binary(name: &str, shipped: u64, stripped: u64, note: Option<&'static str>) -> Binary {
        Binary {
            name: name.into(),
            path: format!("/nix/store/x/bin/{name}"),
            shipped_bytes: shipped,
            stripped_bytes: Some(stripped),
            pre_stripped: Some(pre_stripped(shipped, stripped)),
            note,
        }
    }

    fn sample() -> Report {
        let mib = 1_048_576;
        let kitty = peer_bins("kitty")[0].note;
        let eon = BTreeMap::from([
            ("default".into(), package(2000 * mib, vec![])),
            ("no-helix".into(), package(1700 * mib, vec![])),
            (
                "eonbase".into(),
                package(
                    1100 * mib,
                    vec![
                        binary("eon-venus", 40 * mib, 30 * mib, None),
                        // `strip -x` grew this one by a page.
                        binary("eon-orbit", 20 * mib, 20 * mib + 16_384, None),
                    ],
                ),
            ),
        ]);
        let peers = BTreeMap::from([
            (
                "kitty".into(),
                package(600 * mib, vec![binary("kitty", mib, mib, kitty)]),
            ),
            ("ghostty".into(), package(1200 * mib, vec![])),
        ]);
        let install = EonInstall {
            rev: "0a45457b9e8ca6a0".into(),
            store_path: "/nix/store/y".into(),
            head_on_cache: Some(false),
            cold_remote: Some(Remote {
                time: Stats::of(&[30.0, 34.0, 32.0]),
                fetched_paths: 390,
                fetched_nar_bytes: 0,
            }),
            local_io: Some(Stats::of(&[5.0, 9.0, 6.0])),
            prev_rev: Some("2135bdfd64f2944b".into()),
            incremental: Some(Remote {
                time: Stats::of(&[1.0, 1.5, 1.25]),
                fetched_paths: 2,
                fetched_nar_bytes: 3 * mib,
            }),
            notes: vec!["HEAD 2e923464 not on Eon's Cachix".into()],
        };
        Report {
            schema_version: 2,
            timestamp_utc: "2026-12-06T00:00:00Z".into(),
            head_sha: "2e923464aaaaaaaa".into(),
            system: "x86_64-linux".into(),
            nixpkgs_rev: "567a49d1913ce81a".into(),
            trials: 3,
            command: "bench-footprint --out-md ~/r.md".into(),
            load_average: [Some("9.60, 8.53, 8.94".into()), None],
            hardware: Hardware {
                os: "Linux 7".into(),
                arch: "x86_64".into(),
                cpu: None,
                cpu_count: 16,
                ram_gib: Some(31.1),
                nix_version: "nix 2.34".into(),
            },
            eon,
            manual_bundle: None,
            bundle_install: Some(BundleInstall {
                rev: "v0.2.0".into(),
                source: "GitHub release `v0.2.0`".into(),
                archive: "eon-0.2.0-x86_64-linux.tar.zst".into(),
                archive_bytes: 240 * mib,
                archive_url: Some("https://example.invalid/eon-0.2.0-x86_64-linux.tar.zst".into()),
                checksums: "https://example.invalid/SHA256SUMS".into(),
                sha256: "ab".repeat(32),
                download: Some(Stats::of(&[4.0, 5.0, 6.0])),
                verify: Stats::of(&[0.2, 0.2, 0.2]),
                extract: Stats::of(&[9.0, 8.0, 10.0]),
                total: Stats::of(&[13.2, 13.2, 16.2]),
                notes: vec![],
            }),
            darwin_ci: None,
            peers,
            eon_installs: BTreeMap::from([("default".into(), install)]),
            peer_installs: BTreeMap::new(),
            notes: vec!["`ghostty` is nixpkgs `ghostty-bin` on `aarch64-darwin`".into()],
        }
    }

    #[test]
    fn stats_take_the_median_of_any_count() {
        assert_eq!(Stats::of(&[3.0, 1.0, 2.0]).median_s, Some(2.0));
        assert_eq!(Stats::of(&[4.0, 1.0]).median_s, Some(2.5));
        assert_eq!(Stats::of(&[]), Stats::default());
        assert_eq!(Stats::of(&[0.123_456]).samples_s, [0.1235]);
    }

    #[test]
    fn markdown_and_json_carry_one_revision_per_row_and_honest_binaries() {
        let report = sample();
        let md = render_markdown(&report);
        for want in [
            "| `eon.default` | `0a45457b` | 32.00s (30.00–34.00s) (+390 paths) | 6.00s (5.00–9.00s) \
             | 1.25s (1.00–1.50s); +2 paths, 3.0 MiB NAR (`2135bdfd` → `0a45457b`) \
             | HEAD 2e923464 not on Eon's Cachix |",
            "Local Store I/O (warm page cache)",
            &format!(
                "| `kitty` | `kitty` | 1.0 MiB | 1.0 MiB | 0 (pre-stripped) | {KITTY_LAUNCHER} |"
            ),
            "| `eon` | `eon-venus` | 40.0 MiB | 30.0 MiB | 10.0 MiB |  |",
            "| `eon` | `eon-orbit` | 20.0 MiB | 20.0 MiB | 0 (pre-stripped) |  |",
            "- **Notes:** `ghostty` is nixpkgs `ghostty-bin` on `aarch64-darwin`",
            "smaller closure than `ghostty` (1200.0 MiB); larger than `kitty` (600.0 MiB).",
            "`no-helix` saves 300.0 MiB",
            "already stripped among peers: `kitty/kitty`.",
            "**Command:** `bench-footprint --out-md ~/r.md`",
            "**Load average (1/5/15 min):** start 9.60, 8.53, 8.94, end unknown",
            "| `manual-bundle` | `v0.2.0` | download 5.00s (4.00–6.00s) | — | — | verify 0.20s \
             (0.20–0.20s) against `SHA256SUMS` (`abababababab…`), extract 9.00s (8.00–10.00s); \
             total 13.20s (13.20–16.20s); GitHub release `v0.2.0` \
             `eon-0.2.0-x86_64-linux.tar.zst` (240.0 MiB) |",
            "macOS's `sync(2)` only schedules writeback (`MNT_NOWAIT`)",
        ] {
            assert!(md.contains(want), "missing {want:?} in\n{md}");
        }
        let json: serde_json::Value = serde_json::to_value(&report).unwrap();
        let install = &json["eon_installs"]["default"];
        assert_eq!(install["rev"], "0a45457b9e8ca6a0");
        assert_eq!(install["prev_rev"], "2135bdfd64f2944b");
        assert_eq!(install["incremental"]["fetched_nar_bytes"], 3 * 1_048_576);
        assert_eq!(json["peers"]["kitty"]["binaries"][0]["pre_stripped"], true);
        assert_eq!(json["eon"]["eonbase"]["binaries"][1]["pre_stripped"], true);
        assert_eq!(json["notes"][0], report.notes[0]);
        assert_eq!(json["bundle_install"]["download"]["median_s"], 5.0);
        assert_eq!(
            json["bundle_install"]["checksums"],
            "https://example.invalid/SHA256SUMS"
        );

        // A local `.#release` row of a dirty checkout: no download leg, and
        // the revision keeps its `-dirty` mark.
        let mut local = sample();
        local.head_sha = "2e923464aaaaaaaa-dirty".into();
        let b = local.bundle_install.as_mut().unwrap();
        b.rev = local.head_sha.clone();
        b.download = None;
        b.notes = vec!["download skipped: remote skipped".into()];
        let md = render_markdown(&local);
        for want in [
            "# Eon Footprint & Cached Install Benchmark (`2e923464-dirty`)",
            "- **HEAD:** `2e923464aaaaaaaa-dirty`",
            "| `manual-bundle` | `2e923464-dirty` | — (no download) | — | — | verify",
            "(240.0 MiB); download skipped: remote skipped |",
        ] {
            assert!(md.contains(want), "missing {want:?} in\n{md}");
        }

        let mut quiet = sample();
        quiet.notes.clear();
        assert!(!render_markdown(&quiet).contains("**Notes:**"));
        let json = serde_json::to_value(&quiet).unwrap();
        assert!(
            json.get("notes").is_none(),
            "empty notes stay out of the JSON"
        );
        assert_eq!(
            json["peers"]["kitty"]["binaries"][0]["note"],
            KITTY_LAUNCHER
        );
    }
}
