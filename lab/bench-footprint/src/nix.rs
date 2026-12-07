//! Nix and GitHub queries: evaluation, store paths, isolated substitution,
//! Cachix presence, CI revisions and the Darwin CI closure log.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sys::{Result, run, succeeds};

pub const NIXOS_CACHE: &str = "https://cache.nixos.org";
pub const NIXOS_KEY: &str = "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=";
pub const EON_CACHE: &str = "https://eon-yazelix.cachix.org";
pub const EON_KEY: &str = "eon-yazelix.cachix.org-1:kPIp7u0Gjoz0GNzmRqeaqs798vU2raSOUpK+3xi7oK0=";
pub const REPO: &str = "Yazelix/eon";

/// The binary caches one timed substitution may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caches {
    /// `cache.nixos.org` only: the peers.
    Nixpkgs,
    /// `cache.nixos.org` and Eon's Cachix: Eon's packages.
    Eon,
}

impl Caches {
    fn substituters(self) -> (String, String) {
        match self {
            Self::Nixpkgs => (NIXOS_CACHE.into(), NIXOS_KEY.into()),
            Self::Eon => (
                format!("{NIXOS_CACHE} {EON_CACHE}"),
                format!("{NIXOS_KEY} {EON_KEY}"),
            ),
        }
    }
}

/// `nix build --max-jobs 0` of `path` into the store rooted at `root`, with
/// only `caches` as substituters: no `NIX_CONFIG`, no configured extra
/// substituters or keys, no local build fallback, and a private narinfo
/// cache under `xdg_cache`.
pub fn substitute(root: &Path, path: &str, caches: Caches, xdg_cache: &Path) -> Command {
    let (substituters, keys) = caches.substituters();
    let mut cmd = Command::new("nix");
    cmd.env_remove("NIX_CONFIG")
        .env("XDG_CACHE_HOME", xdg_cache)
        .args(["--extra-experimental-features", "nix-command flakes"])
        .args(["build", "--no-link", "--max-jobs", "0"])
        .arg("--store")
        .arg(local_store(root));
    for (name, value) in [
        ("substituters", substituters.as_str()),
        ("trusted-public-keys", keys.as_str()),
        ("extra-substituters", ""),
        ("extra-trusted-public-keys", ""),
        ("fallback", "false"),
    ] {
        cmd.args(["--option", name, value]);
    }
    cmd.arg(path);
    cmd
}

/// `nix copy` of `path` from the host store into the store rooted at `root`.
pub fn copy_from_host(root: &Path, path: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.args(["copy", "--no-check-sigs", "--to"])
        .arg(local_store(root))
        .arg(path);
    cmd
}

/// `nix copy` of `path` between two stores rooted in scratch directories.
pub fn copy_between(from: &Path, to: &Path, path: &str) -> Command {
    let mut cmd = Command::new("nix");
    cmd.args(["copy", "--no-check-sigs", "--from"])
        .arg(local_store(from))
        .arg("--to")
        .arg(local_store(to))
        .arg(path);
    cmd
}

fn local_store(root: &Path) -> String {
    format!("local?root={}", root.display())
}

/// Every valid path in the store rooted at `root` with its NAR size, from the
/// store's own database rather than a directory listing.
pub fn registered(root: &Path) -> Result<BTreeMap<String, u64>> {
    let out = run(Command::new("nix")
        .args([
            "path-info",
            "--json",
            "--json-format",
            "2",
            "--all",
            "--store",
        ])
        .arg(local_store(root)))?;
    Ok(parse_path_info(&out)?
        .into_iter()
        .map(|(path, info)| (path, info["narSize"].as_u64().unwrap_or(0)))
        .collect())
}

/// `nix path-info --json` output keyed by full store path, from either the
/// version 1 (keyed by path) or version 2 (`info` keyed by name) shape.
pub fn parse_path_info(raw: &str) -> Result<BTreeMap<String, Value>> {
    let value: Value = serde_json::from_str(raw)?;
    let Value::Object(mut top) = value else {
        return Err("nix path-info did not print a JSON object".into());
    };
    let Some(Value::Object(info)) = top.remove("info") else {
        return Ok(top.into_iter().filter(|(_, v)| !v.is_null()).collect());
    };
    let dir = top
        .get("storeDir")
        .and_then(Value::as_str)
        .unwrap_or("/nix/store")
        .trim_end_matches('/')
        .to_owned();
    Ok(info
        .into_iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(key, v)| match key.starts_with('/') {
            true => (key, v),
            false => (format!("{dir}/{key}"), v),
        })
        .collect())
}

/// Closure NAR bytes, own NAR bytes and the closure's paths of a path that
/// the host store holds.
pub fn closure(path: &str) -> Result<(u64, u64, Vec<String>)> {
    let raw = run(Command::new("nix").args([
        "path-info",
        "--json",
        "--json-format",
        "2",
        "--closure-size",
        path,
    ]))?;
    let info = parse_path_info(&raw)?;
    let info = info
        .get(path)
        .ok_or_else(|| format!("{path}: no path-info"))?;
    let field = |name: &str| info[name].as_u64().ok_or(format!("{path}: no {name}"));
    let paths = run(Command::new("nix").args(["path-info", "--recursive", path]))?;
    Ok((
        field("closureSize")?,
        field("narSize")?,
        paths.lines().map(str::to_owned).collect(),
    ))
}

/// Whether the host store holds `path`.
pub fn in_host_store(path: &str) -> bool {
    succeeds(Command::new("nix").args(["path-info", path]))
}

/// Whether Eon's Cachix serves `path`.
pub fn on_eon_cache(path: &str) -> bool {
    succeeds(
        Command::new("nix")
            .args(["path-info", "--store", EON_CACHE])
            .arg(path),
    )
}

/// Substitutes `paths` into the host store from its configured caches plus
/// Eon's Cachix, building nothing.
pub fn realize_in_host(paths: &[&str]) -> Result<()> {
    run(Command::new("nix")
        .args(["build", "--no-link", "--max-jobs", "0"])
        .args(["--option", "extra-substituters", EON_CACHE])
        .args(["--option", "extra-trusted-public-keys", EON_KEY])
        .args(paths))
    .map(drop)
}

#[derive(Clone, Debug, Deserialize)]
pub struct Evaluated {
    pub version: String,
    pub path: String,
}

/// Version and output path of each of `required` (any evaluation error
/// fails the call) and of each `(name, attribute)` of `optional` that exists
/// and evaluates under the attribute set `installable`, keyed by name.
pub fn eval_packages(
    installable: &str,
    required: &[&str],
    optional: &[(&str, &str)],
    cwd: &Path,
) -> Result<BTreeMap<String, Evaluated>> {
    let expr = eval_expr(required, optional);
    let out = run(Command::new("nix").current_dir(cwd).args([
        "eval",
        "--json",
        installable,
        "--apply",
        &expr,
    ]))?;
    Ok(serde_json::from_str(&out)?)
}

/// The `--apply` function of `eval_packages`. An optional attribute is
/// forced inside `builtins.tryEval`, so one that `throw`s on this platform
/// (nixpkgs' unsupported-platform check) is left out instead of failing.
fn eval_expr(required: &[&str], optional: &[(&str, &str)]) -> String {
    let one = required.iter().map(|n| format!(" (one \"{n}\")"));
    let opt = optional
        .iter()
        .map(|(n, a)| format!(" (opt \"{n}\" \"{a}\")"));
    format!(
        "p: let get = a: let d = p.${{a}}; in {{ \
         version = d.version or (builtins.parseDrvName d.name).version; \
         path = d.outPath; }}; \
         one = n: [{{ name = n; value = get n; }}]; \
         opt = n: a: let r = builtins.tryEval (let v = get a; in builtins.deepSeq v v); \
         in if builtins.hasAttr a p && r.success then [{{ name = n; value = r.value; }}] else []; \
         in builtins.listToAttrs (builtins.concatLists [{} ])",
        one.chain(opt).collect::<String>()
    )
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GhRun {
    pub database_id: u64,
    pub head_sha: String,
    pub created_at: String,
}

/// The newest successful runs of `workflow`, newest first; empty without
/// `gh` or on any `gh` failure.
pub fn gh_runs(workflow: &str, limit: usize) -> Vec<GhRun> {
    let out = run(Command::new("gh")
        .args(["run", "list", "--repo", REPO, "--status", "success"])
        .args(["--json", "databaseId,headSha,createdAt", "--workflow"])
        .arg(workflow)
        .args(["--limit", &limit.to_string()]));
    out.ok()
        .and_then(|out| serde_json::from_str(&out).ok())
        .unwrap_or_default()
}

/// The Cachix workflow that publishes `system`'s packages.
pub fn cache_workflow(system: &str) -> &'static str {
    if system.ends_with("-darwin") {
        "cachix-darwin.yml"
    } else {
        "cachix.yml"
    }
}

/// The revisions to scan for published packages, newest first, with each
/// commit of `runs` appearing once. `cached` starts the scan at that commit.
/// Keep the first `limit` revisions and any requested `prev` still in this
/// history, in chronological order.
pub fn scan_revs(
    runs: &[GhRun],
    cached: Option<&str>,
    prev: Option<&str>,
    limit: usize,
) -> Vec<String> {
    let mut revs: Vec<String> = Vec::new();
    for run in runs {
        if !revs.contains(&run.head_sha) {
            revs.push(run.head_sha.clone());
        }
    }
    if let Some(cached) = cached {
        let older = revs.iter().position(|rev| rev == cached);
        let older = older.map_or(Vec::new(), |at| revs.split_off(at + 1));
        revs = std::iter::once(cached.to_owned()).chain(older).collect();
    }
    revs.into_iter()
        .enumerate()
        .filter(|(index, rev)| *index < limit || prev == Some(rev.as_str()))
        .map(|(_, rev)| rev)
        .collect()
}

/// A package revision that Eon's Cachix serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub rev: String,
    pub path: String,
}

/// What [`newest_published`] found for one target: the newest published
/// package and the newest older one with a different store path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    pub cached: Option<Published>,
    pub prev: Option<Published>,
}

/// Scans `revs` newest first for each target's newest two published,
/// distinct package paths. A workflow run can succeed without publishing
/// (Darwin's publish step is gated), so the newest run is not assumed to be
/// cached. `cached_only` and `prev_only` restrict a slot to one revision
/// (`--cached-rev`, `--prev-cached-rev`). `eval` gives a revision's store
/// path per target (`None` when it does not evaluate) and is called only for
/// a revision some target can still use; `published` is asked once per path.
/// Returns the picks and how many revisions were evaluated.
pub fn newest_published(
    revs: &[String],
    targets: &[&str],
    cached_only: Option<&str>,
    prev_only: Option<&str>,
    mut eval: impl FnMut(&str) -> Option<BTreeMap<String, String>>,
    mut published: impl FnMut(&str) -> bool,
) -> (BTreeMap<String, Picks>, usize) {
    let mut picks: BTreeMap<String, Picks> = targets
        .iter()
        .map(|t| (t.to_string(), Picks::default()))
        .collect();
    let mut closed: Vec<&str> = Vec::new();
    let mut known: BTreeMap<String, bool> = BTreeMap::new();
    let mut evaluated = 0;
    let allows = |only: Option<&str>, rev: &str| only.is_none_or(|only| only == rev);
    for rev in revs {
        let open: Vec<&str> = targets
            .iter()
            .copied()
            .filter(|t| !closed.contains(t) && picks[*t].prev.is_none())
            .filter(|t| match picks[*t].cached {
                None => allows(cached_only, rev),
                Some(_) => allows(prev_only, rev),
            })
            .collect();
        if open.is_empty() {
            continue;
        }
        evaluated += 1;
        let paths = eval(rev).unwrap_or_default();
        for target in open {
            let pick = picks.get_mut(target).expect("every target has picks");
            let path = paths.get(target);
            let hit = path.is_some_and(|path| {
                pick.cached.as_ref().is_none_or(|c| c.path != *path)
                    && *known.entry(path.clone()).or_insert_with(|| published(path))
            });
            let found = hit.then(|| Published {
                rev: rev.clone(),
                path: path.expect("a hit has a path").clone(),
            });
            match (&pick.cached, found) {
                (None, Some(found)) => pick.cached = Some(found),
                (Some(_), Some(found)) => pick.prev = Some(found),
                // `--cached-rev` names the only allowed newest revision.
                (None, None) if cached_only.is_some() => closed.push(target),
                _ => {}
            }
        }
    }
    (picks, evaluated)
}

/// The newest published GitHub release's tag and the URLs of the host's
/// bundle archive and the release's `SHA256SUMS`, from `gh api
/// repos/<repo>/releases/latest`.
pub fn latest_release(system: &str) -> Result<Release> {
    let raw = run(Command::new("gh").args(["api", &format!("repos/{REPO}/releases/latest")]))?;
    release_assets(&serde_json::from_str(&raw)?, system)
        .ok_or_else(|| format!("the latest release has no {system} archive or SHA256SUMS").into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub archive: String,
    pub archive_url: String,
    pub checksums_url: String,
}

/// Reads a GitHub release object: drafts and prereleases do not count.
pub fn release_assets(release: &Value, system: &str) -> Option<Release> {
    if release["draft"] == true || release["prerelease"] == true {
        return None;
    }
    let assets = release["assets"].as_array()?;
    let url = |name: &str| {
        assets
            .iter()
            .find(|a| a["name"] == name)
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_owned)
    };
    let names = assets.iter().filter_map(|a| a["name"].as_str());
    let archive = crate::measure::host_archive(names, system)?.to_owned();
    Some(Release {
        tag: release["tag_name"].as_str()?.to_owned(),
        archive_url: url(&archive)?,
        checksums_url: url("SHA256SUMS")?,
        archive,
    })
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct DarwinCi {
    pub run_id: u64,
    pub head_sha: String,
    pub created_at: String,
    pub default_store_path: Option<String>,
    pub default_closure_nar_bytes: Option<u64>,
    pub combined_closure_nar_bytes: Option<u64>,
}

/// The newest Darwin cache build's closure report, for hosts that are not
/// `aarch64-darwin` themselves.
pub fn darwin_ci() -> Option<DarwinCi> {
    let latest = gh_runs("cachix-darwin.yml", 1).into_iter().next()?;
    // `gh run view --log` prints nothing for some runs; the jobs API's
    // per-job logs are plain text.
    let jobs = format!("repos/{REPO}/actions/runs/{}/jobs", latest.database_id);
    let ids = run(Command::new("gh").args(["api", &jobs, "--jq", ".jobs[].id"]));
    let log: String = ids
        .unwrap_or_default()
        .lines()
        .filter_map(|id| {
            let path = format!("repos/{REPO}/actions/jobs/{id}/logs");
            // Job logs carry ANSI colour codes, which `gh` 2.104 prints only
            // with `--allow-escape-sequences`; older `gh` lacks the flag.
            run(Command::new("gh").args(["api", "--allow-escape-sequences", &path]))
                .or_else(|_| run(Command::new("gh").args(["api", &path])))
                .ok()
        })
        .collect();
    Some(DarwinCi {
        run_id: latest.database_id,
        head_sha: latest.head_sha,
        created_at: latest.created_at,
        ..parse_darwin_ci_log(&log)
    })
}

/// Reads `cachix-darwin.yml`'s "Report output closures" step: the `default`
/// root line (`default<TAB>path`), that path's `nix path-info
/// --closure-size` line, and the deduplicated total. Only spaces and tabs
/// separate a path from its size, so a size never comes from the next line.
pub fn parse_darwin_ci_log(log: &str) -> DarwinCi {
    let mut out = DarwinCi::default();
    let after = |line: &str, marker: &str| line.find(marker).map(|at| at + marker.len());
    out.default_store_path = log.lines().find_map(|line| {
        let start = after(line, "default\t/nix/store/")? - "/nix/store/".len();
        line[start..].split_whitespace().next().map(str::to_owned)
    });
    if let Some(path) = &out.default_store_path {
        out.default_closure_nar_bytes = log.lines().find_map(|line| {
            let rest = &line[after(line, path)?..];
            let size = rest
                .strip_prefix([' ', '\t'])?
                .trim_start_matches([' ', '\t']);
            size.trim_end().parse().ok()
        });
    }
    out.combined_closure_nar_bytes = log.lines().find_map(|line| {
        let start = after(line, "Combined closure NAR bytes (deduplicated):")?;
        line[start..].trim().parse().ok()
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gh(sha: &str) -> GhRun {
        GhRun {
            database_id: 1,
            head_sha: sha.into(),
            created_at: String::new(),
        }
    }

    #[test]
    fn scan_revs_skips_reruns_and_honours_overrides() {
        let runs = [gh("c"), gh("c"), gh("b"), gh("b"), gh("a")];
        let revs = |cached, prev, limit| scan_revs(&runs, cached, prev, limit);
        assert_eq!(revs(None, None, 10), ["c", "b", "a"]);
        assert_eq!(revs(None, None, 2), ["c", "b"]);
        assert_eq!(revs(Some("b"), None, 10), ["b", "a"]);
        assert_eq!(revs(Some("z"), None, 10), ["z"]);
        assert_eq!(revs(None, Some("b"), 10), ["c", "b", "a"]);
        assert_eq!(revs(None, Some("a"), 1), ["c", "a"]);
        assert_eq!(revs(None, Some("q"), 1), ["c"]);
        assert_eq!(revs(Some("b"), Some("c"), 10), ["b", "a"]);
        assert!(scan_revs(&[], None, None, 10).is_empty());
        assert_eq!(cache_workflow("aarch64-darwin"), "cachix-darwin.yml");
        assert_eq!(cache_workflow("x86_64-linux"), "cachix.yml");
    }

    /// The newest run built without publishing (Darwin's gated publish
    /// step), and two older runs built the same store path: the scan keeps
    /// going until it holds two published, distinct paths.
    #[test]
    fn newest_published_skips_unpublished_runs_and_repeated_paths() {
        let runs = [gh("n"), gh("c"), gh("c"), gh("b"), gh("a"), gh("z")];
        let store = |rev: &str| match rev {
            "n" => Some("/nix/store/n-eon"),
            "c" | "b" => Some("/nix/store/c-eon"),
            "a" => Some("/nix/store/a-eon"),
            _ => None,
        };
        let pick = |cached_only, prev_only| {
            let revs = scan_revs(&runs, cached_only, prev_only, 10);
            let mut evaluated = Vec::new();
            let mut asked = Vec::new();
            let (picks, count) = newest_published(
                &revs,
                &["default"],
                cached_only,
                prev_only,
                |rev| {
                    evaluated.push(rev.to_owned());
                    let path = store(rev)?;
                    Some(BTreeMap::from([("default".into(), path.into())]))
                },
                |path| {
                    asked.push(path.to_owned());
                    path != "/nix/store/n-eon"
                },
            );
            assert_eq!(count, evaluated.len());
            (picks["default"].clone(), evaluated, asked)
        };
        let published = |rev: &str, path: &str| {
            Some(Published {
                rev: rev.into(),
                path: path.into(),
            })
        };
        let (picks, evaluated, asked) = pick(None, None);
        assert_eq!(picks.cached, published("c", "/nix/store/c-eon"));
        assert_eq!(picks.prev, published("a", "/nix/store/a-eon"));
        assert_eq!(evaluated, ["n", "c", "b", "a"], "stops once both are found");
        assert_eq!(
            asked,
            ["/nix/store/n-eon", "/nix/store/c-eon", "/nix/store/a-eon"]
        );

        // `--cached-rev n` is unpublished: no row revision, no update.
        let (picks, evaluated, _) = pick(Some("n"), None);
        assert_eq!(picks, Picks::default());
        assert_eq!(evaluated, ["n"]);
        // `--prev-cached-rev b` has the cached path: no update base.
        let (picks, _, _) = pick(None, Some("b"));
        assert_eq!(picks.cached, published("c", "/nix/store/c-eon"));
        assert_eq!(picks.prev, None);
        let (picks, evaluated, _) = pick(None, Some("a"));
        assert_eq!(picks.prev, published("a", "/nix/store/a-eon"));
        assert_eq!(evaluated, ["n", "c", "a"]);
    }

    #[test]
    fn newest_published_rejects_current_or_newer_previous_override() {
        let runs = [gh("c"), gh("b"), gh("a")];
        for (cached_only, current) in [(None, "c"), (Some("b"), "b")] {
            let prev_only = Some("c");
            let revs = scan_revs(&runs, cached_only, prev_only, 10);
            let (picks, _) = newest_published(
                &revs,
                &["default"],
                cached_only,
                prev_only,
                |rev| Some(BTreeMap::from([("default".into(), rev.into())])),
                |_| true,
            );
            assert_eq!(picks["default"].cached.as_ref().unwrap().rev, current);
            assert_eq!(picks["default"].prev, None);
        }
    }

    #[test]
    fn release_assets_pick_the_host_archive_of_a_published_release() {
        let asset = |name: &str| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("https://example.invalid/v0.2.0/{name}"),
            })
        };
        let mut release = serde_json::json!({
            "tag_name": "v0.2.0",
            "draft": false,
            "prerelease": false,
            "assets": [
                asset("eon-0.2.0-x86_64-linux-sources.tar.zst"),
                asset("eon-0.2.0-x86_64-linux.tar.zst"),
                asset("SHA256SUMS"),
                asset("SHA256SUMS.sig"),
            ],
        });
        assert_eq!(
            release_assets(&release, "x86_64-linux"),
            Some(Release {
                tag: "v0.2.0".into(),
                archive: "eon-0.2.0-x86_64-linux.tar.zst".into(),
                archive_url: "https://example.invalid/v0.2.0/eon-0.2.0-x86_64-linux.tar.zst".into(),
                checksums_url: "https://example.invalid/v0.2.0/SHA256SUMS".into(),
            })
        );
        assert_eq!(release_assets(&release, "aarch64-darwin"), None);
        release["draft"] = true.into();
        assert_eq!(release_assets(&release, "x86_64-linux"), None);
    }

    #[test]
    fn darwin_log_reads_sizes_on_their_own_line_only() {
        let p = "/nix/store/x2p74jn5sc8rr63wqrfabhmwwps61261-eon-0.1.29";
        // The job log's own shape: a timestamp, a space, then the step's
        // output; `nix path-info` pads the path with spaces before its tab.
        let s = "2026-11-25T00:58:38.8158250Z ";
        let log = format!(
            "{s}  printf 'Combined closure NAR bytes (deduplicated): %s' \"$total\"\n\
             {s}default\t{p}\n{s}helix-grammar-sources\t/nix/store/h-g\n\
             {s}{p}           \t  710393696\n{s}/nix/store/h-g\t12\n\
             {s}Combined closure NAR bytes (deduplicated): 2451546784\n"
        );
        let parsed = parse_darwin_ci_log(&log);
        assert_eq!(parsed.default_store_path.as_deref(), Some(p));
        assert_eq!(parsed.default_closure_nar_bytes, Some(710_393_696));
        assert_eq!(parsed.combined_closure_nar_bytes, Some(2_451_546_784));
        // A root line followed by a line that starts with digits is no size.
        let log = format!("{s}default\t{p}\n2026 next line\n");
        let parsed = parse_darwin_ci_log(&log);
        assert_eq!(parsed.default_store_path.as_deref(), Some(p));
        assert_eq!(parsed.default_closure_nar_bytes, None);
    }

    /// The shape of the expression `eval_packages` applies: required
    /// attributes are forced directly, optional ones behind `hasAttr` and
    /// `tryEval` under their report name. This checks text only; the
    /// behavioural proof that an absent or throwing optional attribute is
    /// left out is the `nix eval` run of this exact expression recorded in
    /// the bead's proof (`darwin-peer-eval.log`).
    #[test]
    fn eval_expr_guards_optional_attributes_with_has_attr_and_try_eval() {
        let expr = eval_expr(
            &["default"],
            &[("ghostty", "ghostty-bin"), ("tmux", "tmux")],
        );
        assert_eq!(
            expr,
            "p: let get = a: let d = p.${a}; in { \
             version = d.version or (builtins.parseDrvName d.name).version; \
             path = d.outPath; }; \
             one = n: [{ name = n; value = get n; }]; \
             opt = n: a: let r = builtins.tryEval (let v = get a; in builtins.deepSeq v v); \
             in if builtins.hasAttr a p && r.success then [{ name = n; value = r.value; }] else []; \
             in builtins.listToAttrs (builtins.concatLists [ (one \"default\") \
             (opt \"ghostty\" \"ghostty-bin\") (opt \"tmux\" \"tmux\") ])"
        );
    }

    #[test]
    fn path_info_reads_both_json_shapes() {
        let v1 = r#"{"/nix/store/a-x":{"narSize":1},"/nix/store/b-y":null}"#;
        let v2 = r#"{"info":{"a-x":{"narSize":1},"b-y":null},"storeDir":"/nix/store","version":2}"#;
        for raw in [v1, v2] {
            let parsed = parse_path_info(raw).unwrap();
            assert_eq!(
                parsed.keys().collect::<Vec<_>>(),
                ["/nix/store/a-x"],
                "{raw}"
            );
        }
        assert!(parse_path_info("[]").is_err());
    }
}
