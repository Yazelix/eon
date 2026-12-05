//! Same-machine completion timing gate. Raw data stays with the existing suites.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{environment, json::Value, result::RunResult, sha256::Sha256, stats::Summary};

#[cfg(test)]
mod checks;
mod power;
mod preflight;

type Result<T = ()> = std::result::Result<T, String>;
const SCHEMA: u64 = 2;
const SAMPLES: u64 = 10;
const WARMUPS: u64 = 2;
const DEFAULT_MAX_LOAD: f64 = 16.0;
const WALL_REGRESSION_RATIO: f64 = 1.25;
const WORK_FLAT_RATIO: f64 = 1.02;
const ORBIT_WORK_BUDGET: f64 = 1.05;
const TERMINALS_WORK_BUDGET: f64 = 1.10;
const USAGE: &str = "usage: eon-bench gate --baseline FILE --eon PATH --source-tree HASH [--record-baseline] [--out NEW_DIR] [--orbit PATH] [--cpus LIST] [--max-load LOAD]";

pub struct Options {
    baseline: PathBuf,
    record: bool,
    out: PathBuf,
    eon: PathBuf,
    tree: String,
    orbit: Option<PathBuf>,
    cpus: Option<String>,
    max_load: Option<String>,
}

pub fn options(args: &[String]) -> Result<Options> {
    let mut flags = BTreeMap::new();
    let mut record = false;
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => {
                println!(
                    "{USAGE}\n\nRuns all six corpora through Orbit detached/attached, then Eon's six\nrender-enabled completion workloads on private Sway (lavapipe, 80x24).\n10 samples after 2 warmups per cell, 10 kitten repetitions.\nUse a release bench and pass the Eon and Orbit from the declared tree. No desktop/profile access or build during timing.\n\nSchema 2 requires pinned OS instruction work counters (work_instructions) on\nevery sample. A comparison runs Round 1 and stops early (PASS) when zero cells\nflag. A cell flags on wall-clock (p50 AND nearest-rank p95 > 1.25x baseline)\nor work counter (work_instructions_p50 > 1.05x Orbit or > 1.10x Terminals).\nWhen any cell flags in Round 1, Round 2 runs once to confirm; a noisy Round-1\nwall flag with flat work counter (<= 1.02x) clears if Round 2 is clean. Fails\nwhen the SAME cell confirms wall or work regression in both rounds.\nIncomplete, unpinned/mixed-PMU or mismatched evidence fails. Not pixel latency.\n\n--record-baseline records one complete run; FILE must not exist. Recording\nrequires --cpus (single hybrid PMU subset on hybrid hosts) and defaults\n--max-load to 16; comparisons inherit its CPU set and load ceiling unless\nexplicitly supplied (they must match). Other conditions must also match.\nAC state is recorded before/after every run; missing, changed or baseline-\nmismatched Mains power invalidates timing.\nWithout --out, creates a fresh directory under ~/.cache/eon-bench/.\nExit 0: pass/recorded; 1: regression or invalid run; 2: usage.\nLinux only until a display suite and baseline exist on another platform."
                );
                return Err(String::new());
            }
            "--record-baseline" if !record => record = true,
            "--baseline" | "--eon" | "--source-tree" | "--out" | "--orbit" | "--cpus"
            | "--max-load" => {
                let value = args.next().ok_or(format!("{flag} needs a value"))?;
                if flags.insert(flag.as_str(), value.clone()).is_some() {
                    return Err(format!("{flag} is repeated"));
                }
            }
            _ => return Err(format!("unknown/repeated argument {flag}\n{USAGE}")),
        }
    }
    let required = |key| {
        flags
            .get(key)
            .cloned()
            .ok_or(format!("{key} is required\n{USAGE}"))
    };
    let tree = required("--source-tree")?;
    if tree.len() != 40 || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("--source-tree needs a 40-digit git tree hash".into());
    }
    if record && !flags.contains_key("--cpus") {
        return Err("recording requires --cpus LIST".into());
    }
    let default_out = || {
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .ok_or("set --out or HOME/XDG_CACHE_HOME")?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(error)?
            .as_nanos();
        Ok::<_, String>(cache.join(format!("eon-bench/gate-{stamp}-{}", std::process::id())))
    };
    Ok(Options {
        baseline: required("--baseline")?.into(),
        eon: required("--eon")?.into(),
        tree: tree.to_lowercase(),
        record,
        out: flags
            .get("--out")
            .map(PathBuf::from)
            .map_or_else(default_out, Ok)?,
        orbit: flags.get("--orbit").map(PathBuf::from),
        cpus: flags.get("--cpus").cloned(),
        max_load: flags.get("--max-load").cloned(),
    })
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn object(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a Value> {
    v.get(k).ok_or(format!("missing {k}"))
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    field(v, k)?.as_str().ok_or(format!("invalid {k}"))
}
fn read(path: &Path) -> Result<Value> {
    Value::parse(&fs::read_to_string(path).map_err(error)?)
}
fn machine() -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(&fs::read("/etc/machine-id").map_err(|e| format!("local machine-id: {e}"))?);
    Ok(hash.hex())
}

#[derive(Debug, PartialEq)]
struct CellMetrics {
    p50: f64,
    p95: f64,
    work_p50: f64,
    work_p95: f64,
}
fn cell_metrics(v: &Value) -> Result<CellMetrics> {
    let num = |k| {
        field(v, k)?
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .ok_or(format!("invalid {k}"))
    };
    let (p50, p95, wp50, wp95) = (
        num("p50")?,
        num("p95")?,
        num("work_instructions_p50")?,
        num("work_instructions_p95")?,
    );
    if field(v, "n")?.as_u64() != Some(SAMPLES) || p95 < p50 || wp95 < wp50 {
        return Err("invalid sample count/percentiles".into());
    }
    Ok(CellMetrics {
        p50,
        p95,
        work_p50: wp50,
        work_p95: wp95,
    })
}
fn flags(key: &str, base: &CellMetrics, run: &CellMetrics) -> (bool, bool, bool) {
    let budget = if key.starts_with("orbit/") {
        ORBIT_WORK_BUDGET
    } else {
        TERMINALS_WORK_BUDGET
    };
    (
        run.p50 > base.p50 * WALL_REGRESSION_RATIO && run.p95 > base.p95 * WALL_REGRESSION_RATIO,
        run.work_p50 > base.work_p50 * budget,
        run.work_p50 <= base.work_p50 * WORK_FLAT_RATIO,
    )
}
#[derive(Default)]
struct GateOutcome {
    runs: Vec<Value>,
    regressions: Vec<String>,
    work_regressions: Vec<String>,
    noise_cleared: Vec<String>,
}
impl GateOutcome {
    fn early_stop(&self) -> bool {
        self.runs.len() == 1
    }
    fn failure(&self) -> Option<&'static str> {
        match (
            self.regressions.is_empty(),
            self.work_regressions.is_empty(),
        ) {
            (true, true) => None,
            (false, true) => Some("confirmed timing regression; see result.json"),
            (true, false) => Some("confirmed work-counter regression; see result.json"),
            (false, false) => Some("confirmed timing and work-counter regression; see result.json"),
        }
    }
}
fn evaluate_gate(
    baseline: &BTreeMap<String, CellMetrics>,
    mut run_round: impl FnMut(u64) -> Result<Value>,
) -> Result<GateOutcome> {
    let run1 = run_round(1)?;
    let r1 = cells(&run1)?;
    let mut out = GateOutcome {
        runs: vec![run1],
        ..Default::default()
    };
    if !baseline
        .iter()
        .any(|(k, b)| matches!(flags(k, b, &r1[k]), (true, _, _) | (_, true, _)))
    {
        return Ok(out);
    }
    let run2 = run_round(2)?;
    let r2 = cells(&run2)?;
    out.runs.push(run2);
    for (k, b) in baseline {
        let ((w1, k1, flat1), (w2, k2, _)) = (flags(k, b, &r1[k]), flags(k, b, &r2[k]));
        if w1 && w2 {
            out.regressions.push(k.clone());
        }
        if k1 && k2 {
            out.work_regressions.push(k.clone());
        }
        if w1 && flat1 && !w2 && !k2 {
            out.noise_cleared.push(k.clone());
        }
    }
    Ok(out)
}
fn cells(snapshot: &Value) -> Result<BTreeMap<String, CellMetrics>> {
    let mut result = BTreeMap::new();
    for cell in field(snapshot, "cells")?
        .as_array()
        .ok_or("cells is not an array")?
    {
        let key = text(cell, "key")?.to_owned();
        if result.insert(key.clone(), cell_metrics(cell)?).is_some() {
            return Err(format!("duplicate cell {key}"));
        }
    }
    let orbit = crate::corpus::CORPORA.iter().flat_map(|corpus| {
        ["detached", "attached"].map(|mode| format!("orbit/{}/orbit-{mode}/eon-orbit", corpus.id))
    });
    let terminals = std::iter::once("cat64".to_owned())
        .chain(
            crate::kitten::BENCHMARKS
                .iter()
                .map(|n| format!("kitten-{n}")),
        )
        .map(|workload| format!("terminals/{workload}/render-enabled-completion/eon"));
    let expected: BTreeSet<_> = orbit.chain(terminals).collect();
    if let Some(key) = result.keys().find(|key| !expected.contains(*key)) {
        return Err(format!("unexpected gate cell {key}"));
    }
    if let Some(key) = expected.iter().find(|key| !result.contains_key(*key)) {
        return Err(format!("missing gate cell {key}"));
    }
    Ok(result)
}

fn adapter_conditions(adapter: &Value) -> Result<Value> {
    if text(adapter, "result")? != "pass" {
        return Err("adapter preflight did not pass".into());
    }
    Ok(Value::Object(
        [
            "compositor",
            "compositor_version",
            "compositor_renderer",
            "vulkan_icd",
        ]
        .into_iter()
        .map(|key| {
            let identity = text(adapter, key)?;
            if identity.is_empty() {
                return Err(format!("unavailable adapter {key}"));
            }
            Ok((key.into(), identity.into()))
        })
        .collect::<Result<Vec<_>>>()?,
    ))
}

fn fixed_conditions(suite: &str, raw: &Value) -> Result<Value> {
    let env = field(raw, "environment")?;
    let mut fixed = vec![
        (
            "corpus_version".into(),
            field(raw, "corpus_version")?.clone(),
        ),
        (
            "corpora".into(),
            Value::Array(
                crate::corpus::CORPORA
                    .iter()
                    .map(|c| {
                        object([
                            ("id", c.id.into()),
                            ("sha256", c.sha256.into()),
                            ("bytes", c.length.into()),
                        ])
                    })
                    .collect(),
            ),
        ),
    ];
    for key in [
        "os",
        "cpu",
        "cpus_online",
        "pinned_cpus",
        "cpus_allowed",
        "governor",
        "kernel",
        "max_load",
        "grid",
    ] {
        let value = field(env, key)?;
        if matches!(value, Value::Null) {
            return Err(format!("{suite}: unavailable {key}"));
        }
        fixed.push((key.into(), value.clone()));
    }
    if suite == "terminals" {
        for key in [
            "requested_renderer",
            "font_family",
            "fontconfig",
            "product_fontconfig_mount",
        ] {
            fixed.push((key.into(), field(raw, key)?.clone()));
        }
        let tools = field(env, "tools")?;
        for key in [
            "font-file",
            "font-px",
            "scrollback",
            "kitten",
            "kitten-repetitions",
        ] {
            fixed.push((key.into(), field(tools, key)?.clone()));
        }
        fixed.push((
            "adapter".into(),
            adapter_conditions(field(raw, "adapter_preflight")?)?,
        ));
    }
    Ok(Value::Object(fixed))
}

fn check_conditions(current: &Value, baseline: &Value) -> Result {
    if current != baseline {
        return Err("baseline conditions differ; see preflight/raw environment blocks (do not replace baseline with candidate timings)".into());
    }
    Ok(())
}

/// Reject a partial suite and recompute statistics from the samples, never cached stats.
fn snapshot(results: &[Value], machine_id: &str) -> Result<Value> {
    let mut conditions = Vec::new();
    let mut measured_cells = Vec::new();
    if results.len() != 2 {
        return Err("expected both complete suites".into());
    }
    for (suite, raw) in ["orbit", "terminals"].into_iter().zip(results) {
        let run = RunResult::from_json(raw)?;
        if run.suite != suite
            || run.quick
            || run.samples != SAMPLES
            || run.warmups != WARMUPS
            || run.corpus_version != crate::corpus::CORPUS_VERSION as u64
            || run.environment.build.profile != "release"
            || run.environment.grid.rows != 24
            || run.environment.grid.cols != 80
        {
            return Err(format!("{suite}: incomplete or mismatched settings"));
        }
        if suite == "terminals" && text(raw, "result")? != "pass" {
            return Err("terminals did not pass".into());
        }
        for cell in &run.cells {
            let key = format!("{}/{}/{}", cell.workload, cell.layer, cell.subject);
            if cell.samples.len() != SAMPLES as usize
                || cell.samples.iter().any(|s| {
                    !s.seconds.is_finite()
                        || s.seconds <= 0.0
                        || !s.load.is_finite()
                        || s.load > run.environment.max_load
                })
            {
                return Err(format!("incomplete/invalid {suite}/{key}"));
            }
            if let Some(corpus) = crate::corpus::find(&cell.workload)
                && (cell.corpus_sha256 != corpus.sha256 || cell.input_bytes != corpus.length)
            {
                return Err(format!("changed corpus {key}"));
            }
            let times: Vec<_> = cell.samples.iter().map(|s| s.seconds).collect();
            let stats = Summary::of(&times).ok_or("empty cell")?;
            let work: Vec<_> = cell
                .samples
                .iter()
                .map(|s| {
                    s.counters
                        .iter()
                        .find(|(k, v)| k == "work_instructions" && *v > 0)
                        .map(|(_, v)| *v as f64)
                })
                .collect::<Option<_>>()
                .ok_or_else(|| format!("missing or zero work_instructions in {suite}/{key}"))?;
            let work_stats = Summary::of(&work).ok_or("empty cell")?;
            measured_cells.push(object([
                ("key", format!("{suite}/{key}").into()),
                ("n", SAMPLES.into()),
                ("p50", stats.median.into()),
                ("p95", stats.p95.into()),
                ("work_instructions_p50", work_stats.median.into()),
                ("work_instructions_p95", work_stats.p95.into()),
            ]));
        }
        conditions.push((suite.to_owned(), fixed_conditions(suite, raw)?));
    }
    let artifacts = results
        .iter()
        .map(|r| {
            let env = field(r, "environment")?;
            Ok(object([
                ("suite", field(r, "suite")?.clone()),
                ("build", field(env, "build")?.clone()),
                ("tools", field(env, "tools")?.clone()),
            ]))
        })
        .collect::<Result<Vec<_>>>()?;
    let result = object([
        ("schema", SCHEMA.into()),
        ("tool", "eon-bench-gate".into()),
        ("machine", machine_id.into()),
        ("conditions", Value::Object(conditions)),
        ("cells", Value::Array(measured_cells)),
        ("artifacts", Value::Array(artifacts)),
    ]);
    cells(&result)?;
    Ok(result)
}

fn check_baseline_schema(b: &Value) -> Result {
    if text(b, "tool")? != "eon-bench-gate" {
        return Err("unsupported gate baseline".into());
    }
    match field(b, "schema")?.as_u64() {
        Some(SCHEMA) => Ok(()),
        Some(1) => Err("baseline uses schema 1 (pre-work-counter format); record a schema 2 baseline with --record-baseline".into()),
        _ => Err("unsupported gate baseline schema; record a schema 2 baseline with --record-baseline".into()),
    }
}

pub fn run(options: &Options) -> Result {
    if !cfg!(target_os = "linux") {
        return Err("timing gate currently requires Linux and private Sway".into());
    }
    let baseline = if options.record {
        preflight::record_destination(&options.baseline)?;
        None
    } else {
        let b = read(&options.baseline)?;
        check_baseline_schema(&b)?;
        if text(&b, "machine")? != machine()? {
            return Err(
                "baseline belongs to another machine; record from the parent revision here first"
                    .into(),
            );
        }
        cells(&b).map_err(|error| {
            format!("invalid baseline: {error}; record a fresh baseline from the parent revision")
        })?;
        power::recorded(&b)?;
        Some(b)
    };
    let inherited = |key: &str| -> Result<String> {
        let b = baseline
            .as_ref()
            .ok_or(format!("recording requires {key}"))?;
        let orbit = field(field(b, "conditions")?, "orbit")?;
        if key == "cpus" {
            let values = field(orbit, "pinned_cpus")?
                .as_array()
                .ok_or("baseline has no pinned CPUs")?;
            let cpus = values
                .iter()
                .map(|v| {
                    v.as_u64()
                        .map(|n| n.to_string())
                        .ok_or("invalid CPU".to_owned())
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(cpus.join(","))
        } else {
            Ok(field(orbit, "max_load")?
                .as_f64()
                .ok_or("invalid max_load")?
                .to_string())
        }
    };
    let cpus = options.cpus.clone().map_or_else(|| inherited("cpus"), Ok)?;
    let max_load = options.max_load.clone().map_or_else(
        || {
            if options.record {
                Ok(DEFAULT_MAX_LOAD.to_string())
            } else {
                inherited("max_load")
            }
        },
        Ok,
    )?;
    let parsed_cpus = environment::parse_cpus(&cpus)?;
    if parsed_cpus.is_empty() {
        return Err("no CPUs".into());
    }
    environment::pin(&parsed_cpus)?;
    #[cfg(target_os = "linux")]
    crate::work::probe_self(&parsed_cpus)?;
    if environment::build()?.profile != "release" {
        return Err("timing requires a release eon-bench".into());
    }
    if let Some(parent) = options.out.parent() {
        fs::create_dir_all(parent).map_err(error)?;
    }
    fs::create_dir(&options.out).map_err(|e| format!("{}: {e}", options.out.display()))?;
    let exe = std::env::current_exe().map_err(error)?;
    let current_conditions = preflight::conditions(options, &cpus, &max_load, &exe)?;
    if let Some(b) = &baseline {
        check_conditions(&current_conditions, field(b, "conditions")?)?;
    }
    let machine_id = machine()?;
    let run_round = |round: u64| -> Result<Value> {
        let (results, ac_power) = power::measure(
            Path::new("/sys/class/power_supply"),
            &options.out.join(format!("run-{round}-power.json")),
            baseline.as_ref().map(power::recorded).transpose()?,
            || {
                let mut results = Vec::new();
                for suite in ["orbit", "terminals"] {
                    let out = options.out.join(format!("run-{round}-{suite}"));
                    let mut command = Command::new(&exe);
                    command
                        .env_remove("EON_BENCH_TRACE")
                        .env_remove("EON_BENCH_TRACE_BLOCKING");
                    command.arg(suite).arg("--out").arg(&out).args([
                        "--samples",
                        "10",
                        "--warmups",
                        "2",
                        "--cpus",
                        &cpus,
                        "--max-load",
                        &max_load,
                    ]);
                    if suite == "orbit" {
                        if let Some(orbit) = &options.orbit {
                            command.arg("--orbit").arg(orbit);
                        }
                        for corpus in crate::corpus::CORPORA {
                            command.args(["--only", corpus.id]);
                        }
                    } else {
                        command.arg("--eon").arg(&options.eon).args([
                            "--source-tree",
                            &options.tree,
                            "--subject",
                            "eon",
                            "--renderer",
                            "lavapipe",
                            "--kitten-repetitions",
                            "10",
                        ]);
                    }
                    let log =
                        fs::File::create(options.out.join(format!("run-{round}-{suite}.log")))
                            .map_err(error)?;
                    let log2 = log.try_clone().map_err(error)?;
                    eprintln!(
                        "eon-bench gate: run {round} {suite}; log {}",
                        options.out.display()
                    );
                    let status = eon_process::die_with_parent(&mut command)
                        .stdin(Stdio::null())
                        .stdout(log)
                        .stderr(log2)
                        .status()
                        .map_err(error)?;
                    if !status.success() {
                        return Err(format!(
                            "run {round} {suite}: {status}; see {}",
                            options.out.display()
                        ));
                    }
                    results.push(read(&out.join("result.json"))?);
                }
                Ok(results)
            },
        )?;
        let mut current = snapshot(&results, &machine_id)?;
        if let Value::Object(fields) = &mut current {
            fields.push(("ac_power".into(), ac_power));
        }
        check_conditions(field(&current, "conditions")?, &current_conditions)?;
        if let Some(b) = &baseline {
            check_conditions(field(&current, "conditions")?, field(b, "conditions")?)?;
        }
        fs::write(
            options.out.join(format!("run-{round}.json")),
            current.to_pretty(),
        )
        .map_err(error)?;
        Ok(current)
    };
    if options.record {
        let mut b = run_round(1)?;
        if let Value::Object(fields) = &mut b {
            fields.extend([
                ("source_tree".into(), options.tree.as_str().into()),
                ("evidence".into(), options.out.display().to_string().into()),
            ]);
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&options.baseline)
            .map_err(error)?;
        file.write_all(b.to_pretty().as_bytes()).map_err(error)?;
        println!("baseline: {}", options.baseline.display());
        return Ok(());
    }
    let base_cells = cells(baseline.as_ref().unwrap())?;
    let outcome = evaluate_gate(&base_cells, run_round)?;
    let failure = outcome.failure();
    let pass = failure.is_none();
    let arr = |ks: &[String]| Value::Array(ks.iter().map(|k| Value::from(k.as_str())).collect());
    let result = object([
        ("schema", SCHEMA.into()),
        ("tool", "eon-bench-gate".into()),
        ("baseline", options.baseline.display().to_string().into()),
        ("source_tree", options.tree.as_str().into()),
        ("result", if pass { "pass" } else { "fail" }.into()),
        ("early_stop", outcome.early_stop().into()),
        ("rounds_run", (outcome.runs.len() as u64).into()),
        ("regressions", arr(&outcome.regressions)),
        ("work_regressions", arr(&outcome.work_regressions)),
        ("noise_cleared", arr(&outcome.noise_cleared)),
        (
            "artifacts",
            Value::Array(
                outcome
                    .runs
                    .iter()
                    .map(|r| field(r, "artifacts").cloned())
                    .collect::<Result<Vec<_>>>()?,
            ),
        ),
        ("runs", Value::Array(outcome.runs)),
    ]);
    fs::write(options.out.join("result.json"), result.to_pretty()).map_err(error)?;
    println!(
        "{}: {}",
        if pass { "PASS" } else { "FAIL" },
        options.out.display()
    );
    failure.map_or(Ok(()), |m| Err(m.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(overrides: &[(&str, f64, f64, f64)]) -> Value {
        let mut s = snapshot(
            &[checks::fixture("orbit"), checks::fixture("terminals")],
            "m",
        )
        .unwrap();
        if let Value::Object(fs) = &mut s
            && let Some((_, Value::Array(list))) = fs.iter_mut().find(|(k, _)| k == "cells")
        {
            for item in list {
                let key = text(item, "key").unwrap().to_owned();
                if let Some(&(_, p50x, p95x, kx)) = overrides.iter().find(|&&(k, ..)| k == key)
                    && let Value::Object(cf) = item
                {
                    for (k, v) in cf.iter_mut() {
                        let scale = match k.as_str() {
                            "p50" => p50x,
                            "p95" => p95x,
                            "work_instructions_p50" | "work_instructions_p95" => kx,
                            _ => continue,
                        };
                        *v = (v.as_f64().unwrap() * scale).into();
                    }
                }
            }
        }
        s
    }

    #[test]
    fn evaluate_gate_enforces_early_stop_flat_rerun_and_work_budgets() {
        let base = cells(&snap(&[])).unwrap();
        let ok = "orbit/ascii/orbit-detached/eon-orbit";
        let tk = "terminals/cat64/render-enabled-completion/eon";
        for case in [
            vec![(ok, 1.25, 1.25, 1.05), (tk, 1.25, 1.25, 1.10)],
            vec![(ok, 1.30, 1.0, 1.0), (tk, 1.0, 1.30, 1.0)],
        ] {
            let mut calls = 0;
            let out = evaluate_gate(&base, |_| {
                calls += 1;
                Ok(snap(&case))
            })
            .unwrap();
            assert_eq!((calls, out.early_stop(), out.failure()), (1, true, None));
        }
        for (kx, cleared) in [(1.02, vec![ok]), (1.03, vec![])] {
            let mut calls = 0;
            let out = evaluate_gate(&base, |r| {
                calls += 1;
                Ok(if r == 1 {
                    snap(&[(ok, 1.30, 1.30, kx)])
                } else {
                    snap(&[])
                })
            })
            .unwrap();
            assert_eq!((calls, out.early_stop(), out.failure()), (2, false, None));
            assert_eq!(out.noise_cleared, cleared);
        }
        let out = evaluate_gate(&base, |_| Ok(snap(&[(ok, 1.30, 1.30, 1.0)]))).unwrap();
        assert!(
            out.regressions == vec![ok]
                && out.work_regressions.is_empty()
                && out.noise_cleared.is_empty()
        );
        assert_eq!(
            out.failure(),
            Some("confirmed timing regression; see result.json")
        );
        let out = evaluate_gate(&base, |_| {
            Ok(snap(&[(ok, 1.0, 1.0, 1.06), (tk, 1.0, 1.0, 1.11)]))
        })
        .unwrap();
        assert!(out.regressions.is_empty() && out.work_regressions == vec![ok, tk]);
        assert_eq!(
            out.failure(),
            Some("confirmed work-counter regression; see result.json")
        );
        let out = evaluate_gate(&base, |_| Ok(snap(&[(ok, 1.30, 1.30, 1.06)]))).unwrap();
        assert_eq!(
            out.failure(),
            Some("confirmed timing and work-counter regression; see result.json")
        );
        let out = evaluate_gate(&base, |r| {
            Ok(if r == 1 {
                snap(&[(ok, 1.0, 1.0, 1.06)])
            } else {
                snap(&[(tk, 1.0, 1.0, 1.11)])
            })
        })
        .unwrap();
        assert_eq!(out.failure(), None);
    }

    #[test]
    fn baseline_rejects_missing_duplicate_zero_or_invalid_statistics() {
        let valid = object([
            ("n", 10u64.into()),
            ("p50", 1.0.into()),
            ("p95", 2.0.into()),
            ("work_instructions_p50", 100.0.into()),
            ("work_instructions_p95", 200.0.into()),
        ]);
        assert!(cell_metrics(&valid).is_ok());
        for bad in [
            "{}",
            r#"{"n":9,"p50":1,"p95":2,"work_instructions_p50":1,"work_instructions_p95":2}"#,
            r#"{"n":10,"p50":0,"p95":2,"work_instructions_p50":1,"work_instructions_p95":2}"#,
            r#"{"n":10,"p50":2,"p95":1,"work_instructions_p50":1,"work_instructions_p95":2}"#,
            r#"{"n":10,"p50":1,"p95":2}"#,
            r#"{"n":10,"p50":1,"p95":2,"work_instructions_p50":0,"work_instructions_p95":2}"#,
            r#"{"n":10,"p50":1,"p95":2,"work_instructions_p50":5,"work_instructions_p95":4}"#,
        ] {
            assert!(cell_metrics(&Value::parse(bad).unwrap()).is_err(), "{bad}");
        }
        assert!(cells(&object([("cells", Value::Array(vec![]))])).is_err());
        let mut cell = valid;
        if let Value::Object(f) = &mut cell {
            f.push(("key".into(), "same".into()));
        }
        assert!(
            cells(&object([("cells", Value::Array(vec![cell; 18]))]))
                .unwrap_err()
                .contains("duplicate")
        );
        let mut runs = [checks::fixture("orbit"), checks::fixture("terminals")];
        assert_eq!(
            field(&snapshot(&runs, "m").unwrap(), "schema")
                .unwrap()
                .as_u64(),
            Some(SCHEMA)
        );
        for bad in [
            object([("work_instructions", 0u64.into())]),
            Value::Object(vec![]),
        ] {
            *checks::at(&mut runs[0], &["cells", "0", "samples", "0", "counters"]) = bad;
            assert!(
                snapshot(&runs, "m")
                    .unwrap_err()
                    .contains("work_instructions")
            );
        }
        let hdr = |s: u64, t: &str| {
            check_baseline_schema(&object([("schema", s.into()), ("tool", t.into())]))
        };
        let err = hdr(1, "eon-bench-gate").unwrap_err();
        assert!(
            err.contains("schema 1") && err.contains("--record-baseline"),
            "{err}"
        );
        assert!(
            hdr(99, "eon-bench-gate")
                .unwrap_err()
                .contains("--record-baseline")
        );
        assert!(hdr(SCHEMA, "other").is_err());
        assert!(hdr(SCHEMA, "eon-bench-gate").is_ok());
    }
}
