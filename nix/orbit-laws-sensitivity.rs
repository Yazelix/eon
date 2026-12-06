#![forbid(unsafe_code)]
//! Mutation sensitivity gate for `orbit/LAWS.bend` and `orbit/PROOF.bend`.
//! Usage: orbit-laws-sensitivity SPLITTER BEND_PROOF_RUNNER LAW_SOURCE MAX_JOBS

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, thread, time::Instant};

const NOOP_PATH: &str = "src/status.bend";

type Mut = (Name, Name, Name, Name, Name, Name, Name);
const SESS: &str = "src/session.bend";
const BROKEN: &str = "Laws.Broken{}";
const RES_TRANSFER: &str =
    "[Boundary.Transfer{Bool.and(live, Bool.and(idle, Bool.not(capped))), Bool.and(live, due)}]";

const fn step_sess(id: Name, n: Name, r: Name, l: Name) -> Mut {
    (id, "step", SESS, n, r, l, BROKEN)
}

const fn lease_sess(id: Name, n: Name, r: Name, l: Name) -> Mut {
    (id, "lease", SESS, n, r, l, "Laws.Breached{}")
}

const fn step_res(id: Name, r: Name) -> Mut {
    (
        id,
        "step",
        "src/resource.bend",
        RES_TRANSFER,
        r,
        "fits_resources",
        BROKEN,
    )
}

// (id, group, rel_path, needle, replacement, expected_location, expected_sentinel)
const MUTATIONS: &[Mut] = &[
    (
        "vertical-resolves-held",
        "core",
        "src/vertical.bend",
        "          match held:\n            case True{}:\n              Quiet{}\n            case False{}:\n              Resolve{}",
        "          match held:\n            case True{}:\n              Resolve{}\n            case False{}:\n              Resolve{}",
        "Laws.vertical_nothing_resolves_while_held",
        "Vertical.Resolve{}",
    ),
    (
        "revision-drops-carry",
        "core",
        "src/revision.bend",
        "def carry(wrapped: Bool, high: U32, low: U32) -> Revision:\n  match wrapped:\n    case True{}:\n      Revision{U32.inc(high), 0}",
        "def carry(wrapped: Bool, high: U32, low: U32) -> Revision:\n  match wrapped:\n    case True{}:\n      Revision{high, 0}",
        "wrapped_ahead",
        "Word.cmp(32n, hw, hw)",
    ),
    (
        "status-ignores-prompt-mark",
        "core",
        "src/status.bend",
        "def edge(tracker: Tracker, foreground: Boundary.Foreground) -> Bool:\n  match tracker:\n    case Tracker{marked, child}:\n      Bool.and(Bool.not(marked), Bool.and(Bool.not(child), is_child(foreground)))",
        "def edge(tracker: Tracker, foreground: Boundary.Foreground) -> Bool:\n  match tracker:\n    case Tracker{marked, child}:\n      Bool.and(Bool.not(child), is_child(foreground))",
        "Laws.status_prompt_marks_end_foreground_drops",
        "False{} == True{}",
    ),
    (
        "management-stop-unleased",
        "lease",
        "src/management.bend",
        "    case Stop{}:\n      match slot:\n        case Leased{}:\n          Shutdown{}\n        case Free{}:\n          Quiet{}\n        case Negotiating{}:\n          RejectRequest{}",
        "    case Stop{}:\n      match slot:\n        case Leased{}:\n          Shutdown{}\n        case Free{}:\n          Quiet{}\n        case Negotiating{}:\n          Shutdown{}",
        "fits_management",
        "Laws.Breached{}",
    ),
    (
        "session-stop-drops-quiet",
        "lease",
        "src/session.bend",
        "    case Management.Shutdown{}:\n      shut_down(session)",
        "    case Management.Shutdown{}:\n      (session, Nil{})",
        "fits_management",
        "Laws.Breached{}",
    ),
    (
        "selection-copy-when-empty",
        "view",
        "src/selection.bend",
        "    case Copy{copied}:\n      match copied:\n        case True{}:\n          Copied{}\n        case False{}:\n          RejectNoCopy{}",
        "    case Copy{copied}:\n      match copied:\n        case True{}:\n          Copied{}\n        case False{}:\n          Copied{}",
        "fits_selection",
        "Laws.Violated{}",
    ),
    (
        "session-wheel-moves-held",
        "view",
        "src/session.bend",
        "def viewport_wheel(held: Bool, room: Bool) -> Boundary.Decisions():\n  match held:\n    case True{}:\n      reject(Boundary.ReasonWheelSynchronized{})",
        "def viewport_wheel(held: Bool, room: Bool) -> Boundary.Decisions():\n  match held:\n    case True{}:\n      moved(Boundary.WheelAnswer{False{}, unstamped()})",
        "fits_wheel",
        "Laws.Violated{}",
    ),
    (
        "vertical-held-rejects",
        "view",
        "src/vertical.bend",
        "            case Empty{}:\n              match held:\n                case True{}:\n                  Defer{}\n                case False{}:\n                  Reply{}",
        "            case Empty{}:\n              match held:\n                case True{}:\n                  RejectBusy{}\n                case False{}:\n                  Reply{}",
        "fits_preview_vertical",
        "Laws.Violated{}",
    ),
    (
        "vertical-publish-stays-quiet",
        "view",
        "src/vertical.bend",
        "          match held:\n            case True{}:\n              Quiet{}\n            case False{}:\n              Resolve{}",
        "          match held:\n            case True{}:\n              Quiet{}\n            case False{}:\n              Quiet{}",
        "fits_output",
        "Laws.Violated{}",
    ),
    (
        "session-preview-replies-held",
        "view",
        "src/session.bend",
        "    case Boundary.PreviewVertical{revision, direction}:\n      vertical(PreviewRequest{direction}, future, flags, session)",
        "    case Boundary.PreviewVertical{revision, direction}:\n      match flags:\n        case Boundary.Flags{held, routed, room, alternate, frame_room, above_live, clipboard, clipboard_overflow, tracking, shift, unanchored, result_frame_room, outside, host_room, terminal_room, pty_full, metadata_changed, metadata_fresh}:\n          vertical(PreviewRequest{direction}, future, Boundary.Flags{False{}, routed, room, alternate, frame_room, above_live, clipboard, clipboard_overflow, tracking, shift, unanchored, result_frame_room, outside, host_room, terminal_room, pty_full, metadata_changed, metadata_fresh}, session)",
        "fits_preview_vertical",
        "Laws.Violated{}",
    ),
    (
        "session-frame-unstamped",
        "view",
        "src/session.bend",
        "    case Boundary.Frame{old}:\n      Boundary.Frame{revision}",
        "    case Boundary.Frame{old}:\n      Boundary.Frame{old}",
        "fits_output",
        "Revision.Revision{0, 0}",
    ),
    (
        "session-wheel-silent",
        "view",
        "src/session.bend",
        "        case True{}:\n          moved(Boundary.WheelAnswer{False{}, unstamped()})",
        "        case True{}:\n          Nil{}",
        "fits_wheel",
        "Laws.Violated{}",
    ),
    (
        "session-wheel-still-bottoms",
        "view",
        "src/session.bend",
        "        observer, explicit, waiting, pointer, manage}, [Boundary.WheelAnswer{True{}, unstamped()}]",
        "        observer, explicit, waiting, pointer, manage}, [Boundary.WheelAnswer{True{}, unstamped()}, Boundary.Bottom{}]",
        "fits_wheel",
        "Laws.Violated{}",
    ),
    (
        "session-applied-drop-accepted",
        "view",
        "src/session.bend",
        "    case Boundary.EffectQuiet{}:\n      (session, [Boundary.Accepted{}])",
        "    case Boundary.EffectQuiet{}:\n      (session, Nil{})",
        "fits_applied",
        "Laws.Violated{}",
    ),
    (
        "session-selected-drop-finished",
        "view",
        "src/session.bend",
        "    case False{}:\n      prefixed([Boundary.SelectionFinished{unstamped()}], pair)",
        "    case False{}:\n      pair",
        "fits_selected",
        "Laws.Violated{}",
    ),
    (
        "session-refused-drop-request",
        "view",
        "src/session.bend",
        "    case False{}:\n      refused_with(session, [Boundary.RefuseRequest{}, Boundary.Dismiss{}])",
        "    case False{}:\n      refused_with(session, [Boundary.Dismiss{}])",
        "fits_refused",
        "Laws.Violated{}",
    ),
    (
        "admission-busy-when-free",
        "step",
        "src/admission.bend",
        "    case Hello{}:\n      match interactive:\n        case True{}:\n          Busy{}\n        case False{}:\n          Admit{}",
        "    case Hello{}:\n      match interactive:\n        case True{}:\n          Busy{}\n        case False{}:\n          Busy{}",
        "fits_peer",
        "Laws.Broken{}",
    ),
    (
        "lifecycle-detach-sticks",
        "step",
        "src/lifecycle.bend",
        "def detach(state: Lifecycle) -> Lifecycle:\n  match state:\n    case Detached{pid}:\n      Detached{pid}\n    case Attached{pid}:\n      Detached{pid}",
        "def detach(state: Lifecycle) -> Lifecycle:\n  match state:\n    case Detached{pid}:\n      Detached{pid}\n    case Attached{pid}:\n      Attached{pid}",
        "fits_output",
        "Laws.Live{",
    ),
    (
        "session-pty-closed-stops",
        "step",
        "src/session.bend",
        "    case Boundary.PtyClosed{}:\n      ended(flags, session)",
        "    case Boundary.PtyClosed{}:\n      (session, [Boundary.Reap{}])",
        "fits_pty_closed",
        "Laws.Broken{}",
    ),
    lease_sess(
        "poststop-mgmt-read-input-live",
        "management_signal(event, runs(life), Boundary.held(flags)),",
        "management_signal(event, True{}, Boundary.held(flags)),",
        "fits_management",
    ),
    lease_sess(
        "poststop-program-status-live",
        "Management.ProgramStatus{runs(life)},",
        "Management.ProgramStatus{True{}},",
        "fits_program_status",
    ),
    lease_sess(
        "poststop-reaped-spurious-mgmt",
        "[Boundary.Finish{code, explicit}]",
        "[Boundary.Finish{code, explicit}, Boundary.ManageInput{}]",
        "fits_reaped",
    ),
    (
        "manage-read-unstamped-revision",
        "view",
        "src/session.bend",
        "    case Boundary.ManageRead{old}:\n      Boundary.ManageRead{revision}",
        "    case Boundary.ManageRead{old}:\n      Boundary.ManageRead{unstamped()}",
        "fits_management",
        "Revision.Revision{0, 0}",
    ),
    step_sess(
        "finish-explicit-always-false",
        "[Boundary.Finish{code, explicit}]",
        "[Boundary.Finish{code, False{}}]",
        "fits_reaped",
    ),
    (
        "exited-before-stop-keeps-explicit",
        "step",
        "src/session.bend",
        "reaped(code, Session{life, written, observer, False{}, waiting, pointer, manage})",
        "reaped(code, Session{life, written, observer, explicit, waiting, pointer, manage})",
        "fits_exited_before_stop",
        "Laws.bool_eq(explicit, False{})",
    ),
    step_sess(
        "attach-drops-capture",
        "[Boundary.Attach{}, Boundary.Capture{True{}}],",
        "[Boundary.Attach{}],",
        "fits_peer",
    ),
    step_sess(
        "detach-drops-capture",
        "then(unselect(pointer), Boundary.Capture{False{}} <> decisions)",
        "then(unselect(pointer), decisions)",
        "fits_output",
    ),
    step_sess(
        "begun-drops-status-lifetime",
        "stamped(revision, held, then(lifetime, decisions), status, session)",
        "stamped(revision, held, decisions, status, session)",
        "fits_output",
    ),
    step_sess(
        "resources-drops-transfer",
        "Resource.answer(Resource.Plane{runs(life), idle, capped, due})",
        "Nil{}",
        "fits_resources",
    ),
    step_res(
        "resources-transfer-poststop-true",
        "[Boundary.Transfer{Bool.or(Bool.not(live), Bool.and(live, Bool.and(idle, Bool.not(capped)))), Bool.or(Bool.not(live), Bool.and(live, due))}]",
    ),
    step_res(
        "resources-transfer-live-budget",
        "[Boundary.Transfer{live, live}]",
    ),
    step_sess(
        "pressured-no-detach",
        "def pressured(session: Session) -> Next():\n  match session:\n    case Session{life, written, observer, explicit, waiting, pointer, manage}:\n      detached(life, observer, explicit, pointer, manage, [Boundary.Detach{}])",
        "def pressured(session: Session) -> Next():\n  (session, Nil{})",
        "fits_pressured",
    ),
    step_sess(
        "refused-no-detach",
        "    case True{}:\n      refused_with(session, [Boundary.Detach{}])",
        "    case True{}:\n      (session, Nil{})",
        "fits_refused",
    ),
    step_sess(
        "closed-half-unwritten-no-detach",
        "        case False{}:\n          detached(life, observer, explicit, pointer, manage, [Boundary.Detach{}])",
        "        case False{}:\n          (Session{life, False{}, observer, explicit, waiting, pointer, manage}, Nil{})",
        "fits_closed",
    ),
    step_sess(
        "closed-half-written-falsely-detaches",
        "        case True{}:\n          (Session{life, True{}, observer, explicit, waiting, pointer, manage}, Nil{})",
        "        case True{}:\n          detached(life, observer, explicit, pointer, manage, [Boundary.Detach{}])",
        "fits_closed",
    ),
    (
        "stranger-admitted-in-session",
        "step",
        "src/session.bend",
        "    case Boundary.FirstMessageStranger{}:\n      Admission.Stranger{}",
        "    case Boundary.FirstMessageStranger{}:\n      Admission.Hello{}",
        "fits_peer",
        "[Boundary.Attach{}, Boundary.Capture{True{}}]",
    ),
    step_sess(
        "lease-loss-detaches-client",
        "def management_event(\n  event: Boundary.ManagementEvent, +flags: Boundary.Flags, session: Session\n) -> Next():\n  match session:\n    case Session{+life, written, observer, explicit, waiting, pointer, manage}:\n      management(\n        management_signal(event, runs(life), Boundary.held(flags)),\n        Session{life, written, observer, explicit, waiting, pointer, manage}\n      )",
        "def management_event(\n  event: Boundary.ManagementEvent, +flags: Boundary.Flags, session: Session\n) -> Next():\n  match event:\n    case Boundary.ManagementEventGone{}:\n      match session:\n        case Session{life, written, observer, explicit, waiting, pointer, manage}:\n          detached(life, observer, explicit, pointer, manage, [Boundary.Detach{}])\n    case _:\n      match session:\n        case Session{+life, written, observer, explicit, waiting, pointer, manage}:\n          management(\n            management_signal(event, runs(life), Boundary.held(flags)),\n            Session{life, written, observer, explicit, waiting, pointer, manage}\n          )",
        "fits_management",
    ),
];

macro_rules! check {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond { return Err(format!($($arg)*)); }
    };
}

type Res<T = ()> = Result<T, String>;
type Loc = (&'static str, &'static str);
type Name = &'static str;
type Job = (Name, Name, Name, String, Option<Loc>);

fn worker_count(cores: usize, max_jobs: usize) -> usize {
    cores.clamp(1, max_jobs.max(1))
}

fn apply_mutation(orig: &str, needle: &str, repl: &str) -> Res<String> {
    check!(!needle.is_empty() && needle != repl, "invalid needle");
    let count = orig.matches(needle).count();
    check!(count == 1, "expected 1 needle match, found {count}");
    Ok(orig.replacen(needle, repl, 1))
}

fn verify_mutation_output(code: Option<i32>, out: &str, err: &str, loc: &str, sent: &str) -> Res {
    check!(!loc.is_empty() && !sent.is_empty(), "empty loc/sentinel");
    check!(!out.contains("ALL PROOFS CHECK"), "stdout passed proofs");
    check!(code == Some(1), "expected exit Some(1), got {code:?}");
    let has = |w: &str| err.lines().any(|l| l.trim_end() == w);
    check!(has("SOME PROOFS FAIL"), "missing `SOME PROOFS FAIL`");
    check!(has(&format!("Location: {loc}")), "missing Location: {loc}");
    let (mut exp, mut obs) = (Vec::new(), Vec::new());
    for l in err.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("- expected : ") {
            exp.push(v);
        } else if let Some(v) = l.strip_prefix("- observed : ") {
            obs.push(v);
        }
    }
    check!(!exp.is_empty() && !obs.is_empty(), "missing mismatch lines");
    let hit = exp.iter().chain(&obs).any(|v| v.contains(sent));
    check!(hit, "sentinel `{sent}` absent from mismatch lines");
    Ok(())
}

fn fake_false(runner: &Path, base: &Path) -> Res<String> {
    let proof = base.join("fake_false.bend");
    fs::create_dir_all(base).map_err(|e| e.to_string())?;
    fs::write(
        &proof,
        "import Base\n\ndef fake_false(~e: {True{} == False{} : Bool}) -> {True{} == False{} : Bool}:\n  e\n",
    )
    .map_err(|e| e.to_string())?;
    let t0 = Instant::now();
    let out = Command::new(runner)
        .arg(proof)
        .arg("--verdict")
        .output()
        .map_err(|e| format!("fake_false: {e}"))?;
    let err = String::from_utf8_lossy(&out.stderr);
    check!(
        out.status.code() == Some(1)
            && out.stdout.is_empty()
            && err.lines().any(|line| line == "SOME PROOFS FAIL")
            && err.contains("BendTT: out of scope"),
        "fake_false: {}\n{err}",
        out.status
    );
    Ok(format!(
        "fake_false\tstandalone\t1\tBendTT: out of scope\tSOME PROOFS FAIL\t{}",
        t0.elapsed().as_millis()
    ))
}

fn run_job(runner: &Path, dir: &Path, orig: &HashMap<&str, String>, job: &Job) -> Res<String> {
    let (id, group, rel, content, expected) = job;
    let dir = dir.join(group);
    let target = dir.join(rel);
    fs::write(&target, content).map_err(|e| format!("{id}: write {rel}: {e}"))?;
    let t0 = Instant::now();
    let out = Command::new(runner)
        .arg(dir.join("PROOF.bend"))
        .arg("--verdict")
        .output();
    let ms = t0.elapsed().as_millis();
    let rest = fs::write(&target, &orig[rel]).map_err(|e| format!("{id}: restore {rel}: {e}"));
    let out = out.map_err(|e| format!("{id}: spawn {}: {e}", runner.display()))?;
    rest?;
    let code = out.status.code();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let fail = |msg: &str| format!("{id}: {msg}\nstdout:\n{stdout}\nstderr:\n{stderr}");
    match expected {
        None => {
            let ok =
                code == Some(0) && out.stdout == b"ALL PROOFS CHECK\n" && out.stderr.is_empty();
            check!(ok, "{}", fail(&format!("expected pass, got {code:?}")));
            Ok(format!("{id}\t{group}\t0\tALL PROOFS CHECK\tnoop\t{ms}"))
        }
        Some((loc, sent)) => {
            verify_mutation_output(code, &stdout, &stderr, loc, sent).map_err(|m| fail(&m))?;
            Ok(format!("{id}\t{group}\t1\t{loc}\t{sent}\t{ms}"))
        }
    }
}

fn run(splitter: &Path, runner: &Path, law_source: &Path, max_jobs: usize) -> Res {
    let t0 = Instant::now();
    let mut orig = HashMap::new();
    for &(_, _, rel, ..) in MUTATIONS {
        if !orig.contains_key(rel) {
            let s = fs::read_to_string(law_source.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
            orig.insert(rel, s);
        }
    }
    let noop = format!("{}\n# sensitivity-noop\n", orig[NOOP_PATH]);
    let mut jobs: Vec<Job> = vec![("noop-control", "core", NOOP_PATH, noop, None)];
    for &(id, group, rel, needle, repl, loc, sent) in MUTATIONS {
        let text = apply_mutation(&orig[rel], needle, repl).map_err(|e| format!("{id}: {e}"))?;
        jobs.push((id, group, rel, text, Some((loc, sent))));
    }
    let cores = env::var("NIX_BUILD_CORES")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, usize::from));
    let workers = worker_count(cores, max_jobs).min(jobs.len());
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![Ok(String::new()); jobs.len()]);
    let base = env::temp_dir().join(format!("orbit-laws-sensitivity-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let fake = fake_false(runner, &base);
    thread::scope(|scope| {
        let (next, results, orig, jobs) = (&next, &results, &orig, &jobs);
        for w in 0..workers {
            let dir = base.join(format!("w{w}"));
            scope.spawn(move || {
                let setup = Command::new(splitter)
                    .args([law_source, &dir])
                    .stdin(Stdio::null())
                    .status();
                let ready = setup.as_ref().is_ok_and(|status| status.success());
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let r = if ready {
                        run_job(runner, &dir, orig, &jobs[i])
                    } else {
                        Err(format!("{}: splitter: {setup:?}", jobs[i].0))
                    };
                    results.lock().unwrap()[i] = r;
                }
                let _ = fs::remove_dir_all(&dir);
            });
        }
    });
    let _ = fs::remove_dir_all(&base);
    let (mut rows, mut errs) = (vec![fake?], Vec::new());
    for res in results.into_inner().unwrap() {
        match res {
            Ok(row) => rows.push(row),
            Err(e) => errs.push(e),
        }
    }
    check!(errs.is_empty(), "{}", errs.join("\n---\n"));
    let (body, cases, wall) = (rows.join("\n"), rows.len(), t0.elapsed().as_millis());
    println!("id\tgroup\texit_code\tlocation\tsentinel\telapsed_ms\n{body}");
    println!(
        "summary\tcases={cases}\tworkers={workers}\tmax_jobs={max_jobs}\ttotal_wall_ms={wall}"
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [splitter, runner, src, jobs] = args.as_slice() else {
        eprintln!("usage: orbit-laws-sensitivity SPLITTER BEND_PROOF_RUNNER LAW_SOURCE MAX_JOBS");
        return ExitCode::from(2);
    };
    let Ok(max_jobs) = jobs.parse::<usize>() else {
        eprintln!("orbit-laws-sensitivity: invalid MAX_JOBS `{jobs}`");
        return ExitCode::from(2);
    };
    match run(
        Path::new(splitter),
        Path::new(runner),
        Path::new(src),
        max_jobs,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("orbit-laws-sensitivity FAILED:\n{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_STDERR: &str = "Mismatch:\n- expected : Laws.Violated{}\n- observed : Laws.Live{True{}, False{}}\nLocation: fits_wheel\n24241 |   finally\n\nSOME PROOFS FAIL\n";

    #[test]
    fn verify_mutation_output_accepts_valid_mismatch() {
        assert_eq!(
            verify_mutation_output(Some(1), "", VALID_STDERR, "fits_wheel", "Laws.Violated{}"),
            Ok(())
        );
    }

    #[test]
    fn verify_mutation_output_rejects_invalid_diagnostics() {
        let excerpt_only = "Mismatch:\n- expected : {True{} == True{} : Bool}\n- observed : {True{} == True{} : Bool}\nLocation: wrapped_ahead\n605 |   Word.cmp(32n, hw, hw)\n\nSOME PROOFS FAIL\n";
        let cases = [
            (
                "noop_pass",
                Some(0),
                "ALL PROOFS CHECK\n",
                "",
                "fits_wheel",
                "Laws.Violated{}",
            ),
            (
                "syntax_error_bare_location",
                Some(1),
                "",
                "Mismatch:\n- expected : Laws.Violated{}\n- observed : Laws.Live{}\nLocation:\nSOME PROOFS FAIL\n",
                "fits_wheel",
                "Laws.Violated{}",
            ),
            (
                "missing_binary_exit_127",
                Some(127),
                "",
                "",
                "fits_wheel",
                "Laws.Violated{}",
            ),
            (
                "wrong_location_def",
                Some(1),
                "",
                VALID_STDERR,
                "fits_other",
                "Laws.Violated{}",
            ),
            (
                "missing_sentinel",
                Some(1),
                "",
                "Mismatch:\n- expected : Laws.Live{}\n- observed : Laws.Live{}\nLocation: fits_peer\nSOME PROOFS FAIL\n",
                "fits_peer",
                "Laws.Broken{}",
            ),
            (
                "sentinel_only_in_source_excerpt",
                Some(1),
                "",
                excerpt_only,
                "wrapped_ahead",
                "Word.cmp(32n, hw, hw)",
            ),
        ];
        for (name, code, stdout, stderr, loc, sentinel) in cases {
            assert!(
                verify_mutation_output(code, stdout, stderr, loc, sentinel).is_err(),
                "case `{name}` must fail"
            );
        }
    }

    #[test]
    fn apply_mutation_requires_exact_single_non_noop_match() {
        assert!(apply_mutation("abc", "zzz", "yyy").is_err());
        assert!(apply_mutation("aa", "a", "b").is_err());
        assert!(apply_mutation("abc", "b", "b").is_err());
        assert_eq!(apply_mutation("a b c", "b", "x").as_deref(), Ok("a x c"));
    }

    #[test]
    fn worker_count_is_bounded() {
        assert_eq!(worker_count(16, 2), 2);
        assert_eq!(worker_count(16, 1), 1);
        assert_eq!(worker_count(1, 2), 1);
        assert_eq!(worker_count(0, 2), 1);
        assert_eq!(worker_count(4, 0), 1);
    }
}
