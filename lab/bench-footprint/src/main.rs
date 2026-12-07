//! Eon's footprint and cached install benchmark (`eon-uu133.3`).
//!
//! Metric #9: Nix closure and NAR sizes, the Linux manual bundle's archive
//! and extracted sizes, and shipped and stripped binary sizes of Eon's
//! `default`, `no-helix` and `eonbase` packages and of the same-nixpkgs peers
//! Ghostty (`ghostty-bin` on macOS), WezTerm, kitty, Alacritty, Zellij and
//! tmux; a peer that does not evaluate on the host is skipped with a report
//! note. Metric #10: cold and incremental cached installs into fresh Nix
//! stores, local store I/O, and the manual bundle's download, checksum
//! verification against the release's `SHA256SUMS`, and extract times.
//!
//! Run it from a clean Eon checkout on the machine being measured:
//! `nix develop -c cargo run --locked -q --manifest-path lab/Cargo.toml -p
//! bench-footprint -- --trials 3 --out-json <file> --out-md <file>`.
//! Metric #9 evaluates the checkout, so uncommitted tracked changes are
//! refused unless `--allow-dirty` reports the revision as `<sha>-dirty`. It
//! builds missing Eon packages unless `--no-build` is given, substitutes
//! missing peers from `cache.nixos.org`, and runs on Linux and macOS
//! (`aarch64-darwin` reads `cachix-darwin.yml` for cached revisions and
//! reports packages that cache does not publish as uncached). It needs Nix
//! 2.33 or later (`nix path-info --json-format`). See docs/DEVELOPMENT.md.
//!
//! Exit codes: 0 success; 2 for a usage, Nix or measurement error, with
//! `error: …` on stderr.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod measure;
mod nix;
mod report;
mod sys;

use measure::Archive;
use nix::Caches;
use report::{
    Bundle, BundleInstall, EON_TARGETS, EonInstall, PEERS, PeerInstall, Remote, Report, Stats,
};
use sys::{Result, Scratch, redact_home, run, sync, timed};

const USAGE: &str = "usage: bench-footprint [--repo <dir>] [--trials <n>] [--cached-rev <sha>] \
                     [--prev-cached-rev <sha>] [--skip-remote] [--no-darwin-ci] [--no-build] \
                     [--allow-dirty] [--bundle-url <url> --checksums-url <url>] \
                     [--work-dir <dir>] [--out-json <file>] [--out-md <file>]";

/// At most this many CI revisions are evaluated when looking for published
/// packages.
const SCAN_LIMIT: usize = 10;

#[derive(Debug, PartialEq)]
struct Args {
    repo: PathBuf,
    trials: usize,
    cached_rev: Option<String>,
    prev_cached_rev: Option<String>,
    skip_remote: bool,
    no_darwin_ci: bool,
    no_build: bool,
    allow_dirty: bool,
    bundle_url: Option<String>,
    checksums_url: Option<String>,
    work_dir: PathBuf,
    out_json: Option<PathBuf>,
    out_md: Option<PathBuf>,
}

fn parse_args(argv: &[String]) -> Result<Args> {
    let mut args = Args {
        repo: ".".into(),
        trials: 3,
        cached_rev: None,
        prev_cached_rev: None,
        skip_remote: false,
        no_darwin_ci: false,
        no_build: false,
        allow_dirty: false,
        bundle_url: None,
        checksums_url: None,
        work_dir: std::env::temp_dir(),
        out_json: None,
        out_md: None,
    };
    let mut it = argv.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--repo" => args.repo = value()?.into(),
            "--trials" => {
                args.trials = value()?.parse().map_err(|_| "--trials needs a number")?;
                if args.trials == 0 {
                    return Err("--trials must be at least 1".into());
                }
            }
            "--cached-rev" => args.cached_rev = Some(value()?),
            "--prev-cached-rev" => args.prev_cached_rev = Some(value()?),
            "--skip-remote" => args.skip_remote = true,
            "--no-darwin-ci" => args.no_darwin_ci = true,
            "--no-build" => args.no_build = true,
            "--allow-dirty" => args.allow_dirty = true,
            "--bundle-url" => args.bundle_url = Some(value()?),
            "--checksums-url" => args.checksums_url = Some(value()?),
            "--work-dir" => args.work_dir = value()?.into(),
            "--out-json" => args.out_json = Some(value()?.into()),
            "--out-md" => args.out_md = Some(value()?.into()),
            _ => return Err(format!("unknown argument {flag}\n{USAGE}").into()),
        }
    }
    if args.cached_rev.is_some() && args.cached_rev == args.prev_cached_rev {
        return Err("--prev-cached-rev must differ from --cached-rev".into());
    }
    if args.bundle_url.is_some() != args.checksums_url.is_some() {
        return Err("--bundle-url and --checksums-url go together".into());
    }
    for url in [&args.bundle_url, &args.checksums_url]
        .into_iter()
        .flatten()
    {
        let remote = url.starts_with("https://");
        if !remote && !url.starts_with("file://") {
            return Err(format!("{url}: bundle URLs must be https:// or file://").into());
        }
        if remote && args.skip_remote {
            return Err("--skip-remote allows only file:// bundle URLs".into());
        }
    }
    Ok(args)
}

/// The revision a report names for the checkout it evaluates: HEAD when
/// `git status --porcelain --untracked-files=no` printed nothing, else an
/// error, or `<sha>-dirty` with `--allow-dirty`. Flakes ignore untracked
/// files, so only tracked changes count.
fn source_identity(head: &str, porcelain: &str, allow_dirty: bool) -> Result<String> {
    if porcelain.trim().is_empty() {
        return Ok(head.to_owned());
    }
    if !allow_dirty {
        let short = report::short(head);
        return Err(format!(
            "the checkout has uncommitted tracked changes, which Metric #9 would measure \
             as {short}: commit or stash them, or pass --allow-dirty to report {short}-dirty"
        )
        .into());
    }
    Ok(format!("{head}-dirty"))
}

fn main() -> ExitCode {
    let argv: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect()
    {
        Ok(argv) => argv,
        Err(_) => return fail("arguments must be UTF-8".into()),
    };
    match parse_args(&argv).and_then(|args| bench(&args, &argv)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error),
    }
}

fn fail(error: Box<dyn std::error::Error>) -> ExitCode {
    eprintln!("error: {error}");
    ExitCode::from(2)
}

fn progress(message: &str) {
    eprintln!("[bench-footprint] {message}");
}

/// Trial-major order: each trial runs every job once before the next trial
/// starts, so a slow spell (page cache, writeback, network) spreads over all
/// targets instead of landing on whichever ran then.
fn schedule(trials: usize, jobs: usize) -> Vec<(usize, usize)> {
    (0..trials)
        .flat_map(|trial| (0..jobs).map(move |job| (trial, job)))
        .collect()
}

/// What one Metric #10 job times in every round.
enum Job {
    Eon {
        name: &'static str,
        path: String,
        cold: bool,
        local: bool,
        /// The incremental base: a store holding the previous revision.
        base: Option<(Scratch, String)>,
    },
    Peer {
        name: &'static str,
        path: String,
    },
    Bundle(BundleJob),
}

/// Where Metric #10's bundle row gets its archive and checksum manifest.
enum BundlePlan {
    /// A published release's (or `--bundle-url`'s) files, downloaded.
    Remote {
        rev: String,
        source: String,
        archive: String,
        archive_url: String,
        checksums_url: String,
    },
    /// The local `.#release` output; the download leg is skipped.
    Local {
        rev: String,
        dir: String,
        reason: String,
    },
}

/// A bundle row ready to time: the archive, its name in the checksum
/// manifest, and the manifest's text.
struct BundleJob {
    rev: String,
    source: String,
    archive: Archive,
    name: String,
    archive_url: Option<String>,
    checksums: String,
    manifest: String,
    notes: Vec<String>,
}

#[derive(Default)]
struct Samples {
    cold: Vec<f64>,
    cold_fetched: (usize, u64),
    local: Vec<f64>,
    incremental: Vec<f64>,
    incremental_fetched: (usize, u64),
    download: Vec<f64>,
    verify: Vec<f64>,
    extract: Vec<f64>,
    sha256: String,
    archive_bytes: u64,
}

fn bench(args: &Args, argv: &[String]) -> Result<()> {
    let load_start = sys::load_average();
    let repo = fs::canonicalize(&args.repo)?;
    fs::create_dir_all(&args.work_dir)?;
    let work = fs::canonicalize(&args.work_dir)?;
    let head = run(Command::new("git")
        .current_dir(&repo)
        .args(["rev-parse", "HEAD"]))?
    .trim()
    .to_owned();
    let porcelain = run(Command::new("git").current_dir(&repo).args([
        "status",
        "--porcelain",
        "--untracked-files=no",
    ]))?;
    let head = source_identity(&head, &porcelain, args.allow_dirty)?;
    if head.ends_with("-dirty") {
        progress(&format!("measuring a dirty checkout as {head}"));
    }
    let system = run(Command::new("nix").args([
        "eval",
        "--impure",
        "--raw",
        "--expr",
        "builtins.currentSystem",
    ]))?;
    let nixpkgs_rev = nixpkgs_rev(&repo)?;

    progress("evaluating Eon and peer packages");
    let eon_ref = format!(".#packages.{system}");
    let eon = nix::eval_packages(
        &eon_ref,
        &EON_TARGETS,
        &[("manual-bundle", "manual-bundle"), ("release", "release")],
        &repo,
    )?;
    let peers_ref = format!("github:NixOS/nixpkgs/{nixpkgs_rev}#legacyPackages.{system}");
    let peer_attrs = peer_targets(&system);
    let peers = nix::eval_packages(&peers_ref, &[], &peer_attrs, &repo)?;
    let mut notes = peer_notes(&peer_attrs, &peers, &system);
    let bundle_plan = plan_bundle(args, &system, &head, &eon, &mut notes);
    for note in &notes {
        progress(note);
    }

    // `.#release` builds the source companion too: only when it is used.
    let local_release = matches!(bundle_plan, Some(BundlePlan::Local { .. }));
    let missing: Vec<&String> = eon
        .iter()
        .filter(|(name, _)| local_release || *name != "release")
        .filter(|(_, e)| !nix::in_host_store(&e.path))
        .map(|(name, _)| name)
        .collect();
    if !missing.is_empty() {
        let attrs: Vec<String> = missing.iter().map(|n| format!("{eon_ref}.{n}")).collect();
        let command = format!("nix build --no-link {}", attrs.join(" "));
        if args.no_build {
            return Err(format!("Eon packages missing from the store; run: {command}").into());
        }
        progress(&format!("building missing Eon packages: {command}"));
        run(Command::new("nix")
            .current_dir(&repo)
            .args(["build", "--no-link"])
            .args(&attrs))?;
    }
    let missing: Vec<&str> = peers
        .values()
        .map(|p| p.path.as_str())
        .filter(|path| !nix::in_host_store(path))
        .collect();
    if !missing.is_empty() {
        progress(&format!(
            "substituting {} peers from cache.nixos.org",
            missing.len()
        ));
        run(Command::new("nix")
            .args(["build", "--no-link", "--max-jobs", "0"])
            .args(&missing))?;
    }

    progress("measuring closures and binaries");
    let mut eon_pkgs = BTreeMap::new();
    for name in EON_TARGETS {
        let e = &eon[name];
        eon_pkgs.insert(
            name.to_owned(),
            measure::package(&e.version, &e.path, None, &work)?,
        );
    }
    let mut peer_pkgs = BTreeMap::new();
    for name in PEERS {
        if let Some(p) = peers.get(name) {
            let package = measure::package(&p.version, &p.path, Some(name), &work)?;
            peer_pkgs.insert(name.to_owned(), package);
        }
    }
    let manual_bundle = match eon.get("manual-bundle") {
        Some(b) => {
            let archive = measure::bundle_archive(Path::new(&b.path))?;
            let (extracted_bytes, extracted_files) = measure::extracted_totals(&archive, &work)?;
            Some(Bundle {
                archive: file_name(&archive),
                archive_bytes: fs::metadata(&archive)?.len(),
                extracted_bytes,
                extracted_files,
            })
        }
        None => None,
    };
    let darwin_ci = (!args.no_darwin_ci && !system.ends_with("-darwin"))
        .then(nix::darwin_ci)
        .flatten();

    let (mut jobs, mut installs) = eon_jobs(args, &repo, &system, &head, &eon, &work)?;
    if let Some(plan) = bundle_plan {
        jobs.push(Job::Bundle(bundle_job(plan, &system)?));
    }
    for name in PEERS {
        if let Some(p) = peers.get(name) {
            let path = p.path.clone();
            jobs.push(Job::Peer { name, path });
        }
    }

    let mut samples: Vec<Samples> = jobs.iter().map(|_| Samples::default()).collect();
    for (trial, index) in schedule(args.trials, jobs.len()) {
        let (job, s) = (&jobs[index], &mut samples[index]);
        match job {
            Job::Eon {
                name,
                path,
                cold,
                local,
                base,
            } => {
                progress(&format!("trial {}: eon.{name}", trial + 1));
                if *cold {
                    let (secs, fetched) = substitution(&work, path, Caches::Eon, None)?;
                    s.cold.push(secs);
                    s.cold_fetched = fetched;
                }
                if *local {
                    s.local.push(local_copy(&work, path)?);
                }
                if let Some((base, prev)) = base {
                    let base = Some((base.path(), prev.as_str()));
                    let (secs, fetched) = substitution(&work, path, Caches::Eon, base)?;
                    s.incremental.push(secs);
                    s.incremental_fetched = fetched;
                }
            }
            Job::Peer { name, path } => {
                progress(&format!("trial {}: {name}", trial + 1));
                if !args.skip_remote {
                    let (secs, fetched) = substitution(&work, path, Caches::Nixpkgs, None)?;
                    s.cold.push(secs);
                    s.cold_fetched = fetched;
                }
                s.local.push(local_copy(&work, path)?);
            }
            Job::Bundle(b) => {
                progress(&format!("trial {}: manual-bundle {}", trial + 1, b.name));
                let t = measure::bundle_trial(&b.archive, &b.name, &b.manifest, &work)?;
                s.download.extend(t.download_s);
                s.verify.push(t.verify_s);
                s.extract.push(t.extract_s);
                (s.sha256, s.archive_bytes) = (t.sha256, t.archive_bytes);
            }
        }
    }

    let remote = |xs: &[f64], (paths, bytes): (usize, u64)| {
        (!xs.is_empty()).then(|| Remote {
            time: Stats::of(xs),
            fetched_paths: paths,
            fetched_nar_bytes: bytes,
        })
    };
    let local = |xs: &[f64]| (!xs.is_empty()).then(|| Stats::of(xs));
    let (mut bundle_install, mut peer_installs) = (None, BTreeMap::new());
    for (job, s) in jobs.into_iter().zip(samples) {
        match job {
            Job::Eon { name, base, .. } => {
                let row = installs.get_mut(name).expect("every Eon job has a row");
                row.cold_remote = remote(&s.cold, s.cold_fetched);
                row.local_io = local(&s.local);
                row.incremental = remote(&s.incremental, s.incremental_fetched);
                if let Some((base, _)) = base {
                    base.remove()?;
                }
            }
            Job::Peer { name, .. } => {
                let row = PeerInstall {
                    cold_remote: remote(&s.cold, s.cold_fetched),
                    local_io: local(&s.local),
                };
                peer_installs.insert(name.to_owned(), row);
            }
            Job::Bundle(b) => {
                let total: Vec<f64> = (0..s.verify.len())
                    .map(|i| s.download.get(i).unwrap_or(&0.0) + s.verify[i] + s.extract[i])
                    .collect();
                let home = std::env::var("HOME").ok();
                let url = |url: &str| redact_url(url, home.as_deref());
                bundle_install = Some(BundleInstall {
                    rev: b.rev,
                    source: b.source,
                    archive: b.name,
                    archive_bytes: s.archive_bytes,
                    archive_url: b.archive_url.as_deref().map(url),
                    checksums: url(&b.checksums),
                    sha256: s.sha256,
                    download: local(&s.download),
                    verify: Stats::of(&s.verify),
                    extract: Stats::of(&s.extract),
                    total: Stats::of(&total),
                    notes: b.notes,
                });
            }
        }
    }

    let home = std::env::var("HOME").ok();
    let command = format!("bench-footprint {}", argv.join(" "));
    let report = Report {
        schema_version: 3,
        timestamp_utc: sys::now_utc(),
        head_sha: head,
        system,
        nixpkgs_rev,
        trials: args.trials,
        command: redact_home(&command, home.as_deref()),
        hardware: sys::hardware()?,
        load_average: [load_start, sys::load_average()],
        eon: eon_pkgs,
        manual_bundle,
        bundle_install,
        darwin_ci,
        peers: peer_pkgs,
        eon_installs: installs,
        peer_installs,
        notes,
    };
    let markdown = report::render_markdown(&report);
    for (path, content) in [
        (
            &args.out_json,
            serde_json::to_string_pretty(&report)? + "\n",
        ),
        (&args.out_md, markdown.clone()),
    ] {
        if let Some(path) = path {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(path, content)?;
        }
    }
    print!("{markdown}");
    Ok(())
}

/// Each peer's report name and its nixpkgs attribute on `system`: nixpkgs
/// builds `ghostty` from source on Linux only and packages the upstream
/// macOS app as `ghostty-bin`.
fn peer_targets(system: &str) -> Vec<(&'static str, &'static str)> {
    PEERS
        .iter()
        .map(|&name| match name {
            "ghostty" if system.ends_with("-darwin") => (name, "ghostty-bin"),
            _ => (name, name),
        })
        .collect()
}

/// Report notes for peers measured under another attribute and for peers
/// that do not evaluate on `system` and are skipped.
fn peer_notes(
    targets: &[(&str, &str)],
    evaluated: &BTreeMap<String, nix::Evaluated>,
    system: &str,
) -> Vec<String> {
    targets
        .iter()
        .filter_map(|&(name, attr)| match evaluated.contains_key(name) {
            false => Some(format!(
                "`{name}` skipped: nixpkgs `{attr}` does not evaluate on `{system}`"
            )),
            true if attr != name => Some(format!("`{name}` is nixpkgs `{attr}` on `{system}`")),
            true => None,
        })
        .collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}

/// `url` with the home directory of a `file://` path redacted.
fn redact_url(url: &str, home: Option<&str>) -> String {
    match url.strip_prefix("file://") {
        Some(path) => format!("file://{}", redact_home(path, home)),
        None => url.to_owned(),
    }
}

/// Picks Metric #10's bundle source: `--bundle-url`, else the latest
/// published GitHub release's host archive and `SHA256SUMS`, else the local
/// `.#release` output that writes those files, without a download leg.
/// `None`, with a run note, when there is none.
fn plan_bundle(
    args: &Args,
    system: &str,
    head: &str,
    eon: &BTreeMap<String, nix::Evaluated>,
    notes: &mut Vec<String>,
) -> Option<BundlePlan> {
    if let (Some(archive_url), Some(checksums_url)) = (&args.bundle_url, &args.checksums_url) {
        let archive = archive_url.rsplit('/').next().unwrap_or_default();
        return Some(BundlePlan::Remote {
            rev: "--bundle-url".into(),
            source: "`--bundle-url`".into(),
            archive: archive.split(['?', '#']).next().unwrap_or_default().into(),
            archive_url: archive_url.clone(),
            checksums_url: checksums_url.clone(),
        });
    }
    let reason = if args.skip_remote {
        "remote skipped".to_owned()
    } else {
        match nix::latest_release(system) {
            Ok(release) => {
                return Some(BundlePlan::Remote {
                    source: format!("GitHub release `{}`", release.tag),
                    rev: release.tag,
                    archive: release.archive,
                    archive_url: release.archive_url,
                    checksums_url: release.checksums_url,
                });
            }
            Err(err) => {
                eprintln!("[bench-footprint] latest release lookup: {err}");
                format!("no published GitHub release serves a `{system}` bundle")
            }
        }
    };
    match eon.get("release") {
        Some(release) => Some(BundlePlan::Local {
            rev: head.to_owned(),
            dir: release.path.clone(),
            reason,
        }),
        None => {
            notes.push(format!(
                "manual bundle download/verify/extract not measured: {reason}, and \
                 `{system}` has no `.#release` output"
            ));
            None
        }
    }
}

/// Fetches the plan's checksum manifest and names the archive in it.
fn bundle_job(plan: BundlePlan, system: &str) -> Result<BundleJob> {
    match plan {
        BundlePlan::Remote {
            rev,
            source,
            archive,
            archive_url,
            checksums_url,
        } => {
            let manifest = measure::fetch_text(&checksums_url)?;
            let mut notes = Vec::new();
            if archive_url.starts_with("file://") {
                notes.push("download reads a local `file://` fixture, not the network".into());
            }
            Ok(BundleJob {
                rev,
                source,
                archive: Archive::Url(archive_url.clone()),
                name: archive,
                archive_url: Some(archive_url),
                checksums: checksums_url,
                manifest,
                notes,
            })
        }
        BundlePlan::Local { rev, dir, reason } => {
            let dir = PathBuf::from(dir);
            let names: Vec<String> = fs::read_dir(&dir)?
                .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<_>>()?;
            let name = measure::host_archive(names.iter().map(String::as_str), system)
                .ok_or_else(|| format!("{}: no {system} archive", dir.display()))?
                .to_owned();
            let checksums = dir.join("SHA256SUMS");
            Ok(BundleJob {
                rev,
                source: "local `.#release` (the release's own files)".into(),
                archive: Archive::Local(dir.join(&name)),
                name,
                archive_url: None,
                manifest: fs::read_to_string(&checksums)?,
                checksums: checksums.display().to_string(),
                notes: vec![format!("download skipped: {reason}")],
            })
        }
    }
}

/// The nixpkgs revision `flake.lock` pins for the root's `nixpkgs` input.
fn nixpkgs_rev(repo: &Path) -> Result<String> {
    let lock: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(repo.join("flake.lock"))?)?;
    let node = lock["nodes"]["root"]["inputs"]["nixpkgs"]
        .as_str()
        .ok_or("flake.lock: root has no nixpkgs input")?;
    let rev = lock["nodes"][node]["locked"]["rev"].as_str();
    Ok(rev
        .ok_or("flake.lock: nixpkgs has no locked rev")?
        .to_owned())
}

/// Picks each Eon target's measured revision and prepares its jobs. Every
/// row times the newest CI revision (or `--cached-rev`) whose package Eon's
/// Cachix serves, else HEAD when the cache serves HEAD's, else HEAD with
/// local I/O only. The incremental base is the newest older revision whose
/// package the cache serves under another store path.
fn eon_jobs(
    args: &Args,
    repo: &Path,
    system: &str,
    head: &str,
    eon: &BTreeMap<String, nix::Evaluated>,
    work: &Path,
) -> Result<(Vec<Job>, BTreeMap<String, EonInstall>)> {
    let (picks, scanned, newest) = if args.skip_remote {
        (BTreeMap::new(), 0, None)
    } else {
        let workflow = nix::cache_workflow(system);
        let runs = nix::gh_runs(workflow, 3 * SCAN_LIMIT);
        let (cached_only, prev_only) =
            (args.cached_rev.as_deref(), args.prev_cached_rev.as_deref());
        let revs = nix::scan_revs(&runs, cached_only, prev_only, SCAN_LIMIT);
        progress(&format!(
            "{workflow}: scanning up to {} revisions for published packages",
            revs.len()
        ));
        let eval = |rev: &str| -> Option<BTreeMap<String, String>> {
            let pkgs = if rev == head {
                eon.clone()
            } else {
                let installable = format!("github:{}/{rev}#packages.{system}", nix::REPO);
                let targets = EON_TARGETS.map(|n| (n, n));
                match nix::eval_packages(&installable, &[], &targets, repo) {
                    Ok(pkgs) => pkgs,
                    Err(err) => {
                        progress(&format!("{rev} does not evaluate: {err}"));
                        return None;
                    }
                }
            };
            Some(pkgs.into_iter().map(|(n, e)| (n, e.path)).collect())
        };
        let (picks, scanned) = nix::newest_published(
            &revs,
            &EON_TARGETS,
            cached_only,
            prev_only,
            eval,
            nix::on_eon_cache,
        );
        for (name, pick) in &picks {
            let rev = |p: &Option<nix::Published>| p.as_ref().map(|p| report::short(&p.rev));
            progress(&format!(
                "eon.{name}: cached {:?}, previous {:?}",
                rev(&pick.cached),
                rev(&pick.prev)
            ));
        }
        (picks, scanned, revs.first().cloned())
    };

    let (mut jobs, mut installs) = (Vec::new(), BTreeMap::new());
    for name in EON_TARGETS {
        let head_path = eon[name].path.clone();
        let mut row = EonInstall::default();
        let pick = picks.get(name).cloned().unwrap_or_default();
        let (rev, path, cold) = if args.skip_remote {
            row.notes.push("remote skipped".into());
            (head.to_owned(), head_path, false)
        } else {
            let head_hit = nix::on_eon_cache(&head_path);
            row.head_on_cache = Some(head_hit);
            if !head_hit {
                let head = report::short(head);
                row.notes.push(format!("HEAD {head} not on Eon's Cachix"));
            }
            match pick.cached {
                Some(cached) => {
                    if let Some(newest) = newest.as_deref().filter(|n| *n != cached.rev) {
                        let newest = report::short(newest);
                        let note = format!("newer CI revision {newest} has no published package");
                        row.notes.push(note);
                    }
                    (cached.rev, cached.path, true)
                }
                None if head_hit => (head.to_owned(), head_path, true),
                None => {
                    row.notes.push(format!(
                        "uncached on Cachix for {system} in {scanned} scanned CI revisions; \
                         local I/O only, at HEAD"
                    ));
                    (head.to_owned(), head_path, false)
                }
            }
        };
        let mut local = true;
        if !nix::in_host_store(&path)
            && let Err(err) = nix::realize_in_host(&[&path])
        {
            // The raw error can name temporary or account paths; the
            // report keeps a stable note.
            progress(&format!("eon.{name}: cannot realize {path}: {err}"));
            row.notes
                .push("local I/O skipped: the host store could not substitute the path".into());
            local = false;
        }
        let mut base = None;
        match pick.prev {
            Some(prev) if cold => {
                progress(&format!(
                    "preparing eon.{name} at {} for the update",
                    report::short(&prev.rev)
                ));
                let scratch = Scratch::new(work, "bench-footprint-base")?;
                let root = scratch.path().join("store");
                let xdg = scratch.path().join("xdg");
                run(&mut nix::substitute(&root, &prev.path, Caches::Eon, &xdg))?;
                row.prev_rev = Some(prev.rev);
                base = Some((scratch, prev.path));
            }
            _ if cold => row.notes.push(format!(
                "no incremental update: no older published revision with another store path \
                 in {scanned} scanned"
            )),
            _ => {}
        }
        (row.rev, row.store_path) = (rev, path.clone());
        installs.insert(name.to_owned(), row);
        jobs.push(Job::Eon {
            name,
            path,
            cold,
            local,
            base,
        });
    }
    Ok((jobs, installs))
}

/// One timed `nix build --max-jobs 0` of `path` into a fresh store, seeded
/// with `base`'s store (root, path) first when given. Returns the seconds
/// and the paths and NAR bytes the build newly registered.
fn substitution(
    work: &Path,
    path: &str,
    caches: Caches,
    base: Option<(&Path, &str)>,
) -> Result<(f64, (usize, u64))> {
    let scratch = Scratch::new(work, "bench-footprint-store")?;
    let root = scratch.path().join("store");
    let before = match base {
        Some((base, prev)) => {
            run(&mut nix::copy_between(&base.join("store"), &root, prev))?;
            nix::registered(&root)?
        }
        None => BTreeMap::new(),
    };
    sync()?;
    let xdg = scratch.path().join("xdg");
    let secs = timed(&mut nix::substitute(&root, path, caches, &xdg))?;
    let new: Vec<u64> = nix::registered(&root)?
        .into_iter()
        .filter(|(p, _)| !before.contains_key(p))
        .map(|(_, bytes)| bytes)
        .collect();
    scratch.remove()?;
    Ok((secs, (new.len(), new.iter().sum())))
}

/// One timed `nix copy` of `path` from the host store into a fresh store.
fn local_copy(work: &Path, path: &str) -> Result<f64> {
    let scratch = Scratch::new(work, "bench-footprint-local")?;
    sync()?;
    let secs = timed(&mut nix::copy_from_host(
        &scratch.path().join("store"),
        path,
    ))?;
    scratch.remove()?;
    Ok(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_interleave_targets_trial_by_trial() {
        assert_eq!(
            schedule(2, 3),
            [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]
        );
        assert!(schedule(3, 0).is_empty());
    }

    /// Darwin measures Ghostty as `ghostty-bin`; a peer that does not
    /// evaluate is noted and skipped rather than failing the run.
    #[test]
    fn darwin_maps_ghostty_and_absent_peers_are_noted() {
        let attr = |system: &str| peer_targets(system)[0];
        assert_eq!(attr("aarch64-darwin"), ("ghostty", "ghostty-bin"));
        assert_eq!(attr("x86_64-linux"), ("ghostty", "ghostty"));
        assert!(
            peer_targets("aarch64-darwin")[1..]
                .iter()
                .all(|(name, attr)| name == attr)
        );
        let evaluated = |names: &[&str]| -> BTreeMap<String, nix::Evaluated> {
            names
                .iter()
                .map(|n| {
                    let e = nix::Evaluated {
                        version: "1".into(),
                        path: format!("/nix/store/x-{n}"),
                    };
                    (n.to_string(), e)
                })
                .collect()
        };
        let targets = peer_targets("aarch64-darwin");
        assert_eq!(
            peer_notes(&targets, &evaluated(&PEERS), "aarch64-darwin"),
            ["`ghostty` is nixpkgs `ghostty-bin` on `aarch64-darwin`"]
        );
        assert_eq!(
            peer_notes(&targets, &evaluated(&PEERS[1..5]), "aarch64-darwin"),
            [
                "`ghostty` skipped: nixpkgs `ghostty-bin` does not evaluate on `aarch64-darwin`",
                "`tmux` skipped: nixpkgs `tmux` does not evaluate on `aarch64-darwin`",
            ]
        );
        let linux = peer_targets("x86_64-linux");
        assert!(peer_notes(&linux, &evaluated(&PEERS), "x86_64-linux").is_empty());
    }

    #[test]
    fn args_reject_what_would_measure_nothing() {
        let parse = |line: &str| {
            parse_args(
                &line
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
            )
        };
        let args = parse("--trials 5 --no-build --cached-rev a --prev-cached-rev b").unwrap();
        assert_eq!(
            (args.trials, args.no_build, args.allow_dirty),
            (5, true, false)
        );
        assert_eq!(args.prev_cached_rev.as_deref(), Some("b"));
        let args = parse(
            "--skip-remote --allow-dirty --bundle-url file:///f/eon.tar.zst \
             --checksums-url file:///f/SHA256SUMS",
        )
        .unwrap();
        assert!(args.allow_dirty);
        assert_eq!(args.bundle_url.as_deref(), Some("file:///f/eon.tar.zst"));
        assert!(parse("--bundle-url https://h/a --checksums-url https://h/S").is_ok());
        for bad in [
            "--trials 0",
            "--trials",
            "--cached-rev a --prev-cached-rev a",
            "--bogus",
            "--bundle-url https://h/a",
            "--bundle-url http://h/a --checksums-url http://h/S",
            "--skip-remote --bundle-url https://h/a --checksums-url file:///S",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// A dirty checkout is refused, or with `--allow-dirty` reported as
    /// `<sha>-dirty`, which the Markdown keeps when it shortens a revision.
    #[test]
    fn a_dirty_checkout_is_refused_or_named_dirty() {
        let sha = "24e44eb84c7f8b78800699ad4422aaf596436bf3";
        assert_eq!(source_identity(sha, "", false).unwrap(), sha);
        assert_eq!(source_identity(sha, "\n", true).unwrap(), sha);
        let dirty = " M lab/bench-footprint/src/main.rs\n";
        let err = source_identity(sha, dirty, false).unwrap_err().to_string();
        assert!(
            err.contains("--allow-dirty") && err.contains("24e44eb8-dirty"),
            "{err}"
        );
        let identity = source_identity(sha, dirty, true).unwrap();
        assert_eq!(identity, format!("{sha}-dirty"));
        assert_eq!(report::short(&identity), "24e44eb8-dirty");
    }

    #[test]
    fn file_urls_lose_the_home_directory() {
        let home = Some("/home/me");
        assert_eq!(
            redact_url("file:///home/me/f/SHA256SUMS", home),
            "file://~/f/SHA256SUMS"
        );
        let https = "https://github.com/Yazelix/eon/releases/download/v1/SHA256SUMS";
        assert_eq!(redact_url(https, home), https);
    }
}
