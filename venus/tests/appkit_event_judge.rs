#![forbid(unsafe_code)]

#[path = "appkit_event_driver/judge.rs"]
mod judge;

use judge::*;
use serde_json::{Value, json};

fn run(fix: &str, spec: &str, val: Value, err: &str, pass: bool) {
    let mut lines = Vec::new();
    for item in spec.split(';').filter(|s| !s.is_empty()) {
        let (item, n) = item
            .split_once('*')
            .map_or((item, 1), |(k, n)| (k, n.parse().unwrap()));
        let (s, d) = item.split_once('|').unwrap_or((item, ""));
        for _ in 0..n {
            let i = lines.len();
            lines.push(format!("venus\t1\t{i}\t{i}\t0\t{s}\t{d}"));
        }
    }
    let (_, failures) = evaluate(fix, &val, &parse_trace(&lines, expected_windows(fix)), err);
    assert_eq!(failures.is_empty(), pass, "{fix}: {failures:?}");
}

#[test]
fn verdicts_pass_and_reject_boundary_regressions() {
    let ok = |f: &str, s: &str, v| run(f, s, v, "", true);
    let bad = |f: &str, s: &str, v| run(f, s, v, "", false);

    // static-echo
    let e = |c| json!({"echo_calls": 2000, "committed": c});
    let (e_ok, e_tr) = (e("日本"), "driver_open|echo;driver_close|echo");
    let e_reb = "driver_open|echo;rebuild_begin;driver_close|echo";
    let sw = "venus: WARN event storm: Ime\n";
    ok("static-echo", e_tr, e_ok.clone());
    bad("static-echo", e_tr, e("日本日本"));
    run("static-echo", e_tr, e_ok.clone(), sw, false);
    bad("static-echo", e_reb, e_ok);

    // moving-caret-30 / moving-caret-60
    let c_tr = "driver_prime|pre;driver_open|motion;present_revision|1 Some(1);present_revision|1 Some(2);driver_close|motion;driver_open|tail;driver_close|tail";
    let c_late = "present_revision|1 Some(1);driver_prime|pre;driver_open|motion;present_revision|1 Some(2);driver_close|motion;driver_open|tail;driver_close|tail";
    let c_no_grid = "driver_prime|pre;driver_open|motion;present_revision|1 None*2;driver_close|motion;driver_open|tail;driver_close|tail";
    let c_tail = "driver_prime|pre;driver_open|motion;present_revision|1 Some(1);driver_close|motion;driver_open|tail;rebuild_begin;driver_close|tail";
    let cv_mc = |t, p, m, rc| json!({"ticked": t, "parked": p, "prime_moved": m, "distinct_rects": 2, "rect_changes": rc});
    ok("moving-caret-30", c_tr, cv_mc(true, true, true, 3));
    bad("moving-caret-60", c_tr, cv_mc(true, true, false, 2));
    bad("moving-caret-60", c_tr, cv_mc(false, true, true, 2));
    bad("moving-caret-60", c_tr, cv_mc(true, false, true, 2));
    bad("moving-caret-60", c_late, cv_mc(true, true, true, 3));
    bad("moving-caret-60", c_no_grid, cv_mc(true, true, true, 2));
    bad("moving-caret-30", c_tail, cv_mc(true, true, true, 2));
    bad("moving-caret-30", c_tr, cv_mc(true, true, true, 4));

    // held-repeat
    let h_tr = "driver_open|hold;present_revision|1 Some(1);input|key Released;key_released|held=0;driver_close|hold;driver_open|cancel;input|key Released;key_released|held=0;driver_close|cancel;driver_open|focus;driver_close|focus";
    let h_no_hold = "driver_open|hold;present_revision|1 Some(1);input|key Released;driver_close|hold;driver_open|cancel;input|key Released;key_released|held=0;driver_close|cancel;driver_open|focus;driver_close|focus";
    let h_no_cancel = "driver_open|hold;present_revision|1 Some(1);input|key Released;key_released|held=0;driver_close|hold;driver_open|cancel;input|key Released;driver_close|cancel;driver_open|focus;driver_close|focus";
    let h_retained = "driver_open|hold;present_revision|1 Some(1);input|key Released;key_released|held=1;driver_close|hold;driver_open|cancel;input|key Released;key_released|held=0;driver_close|cancel;driver_open|focus;driver_close|focus";
    let hv = |hs, saw, bytes, sent| json!({"hold_sent": hs, "held_bytes": 22, "cancel_saw_input": saw, "cancel_bytes": bytes, "cancel_sent": sent, "focus_saw_input": true, "focus_bytes": 5, "focus_error": "mac-proof: target lost focus during repeat burst"});
    ok("held-repeat", h_tr, hv(42, true, 4, 5));
    bad("held-repeat", h_tr, hv(0, true, 4, 5));
    bad("held-repeat", h_tr, hv(42, false, 4, 5));
    bad("held-repeat", h_tr, hv(42, true, 2, 5));
    bad("held-repeat", h_tr, hv(42, true, 4, 0));
    bad("held-repeat", h_no_hold, hv(42, true, 4, 5));
    bad("held-repeat", h_no_cancel, hv(42, true, 4, 5));
    bad("held-repeat", h_retained, hv(42, true, 4, 5));
    let f_bad = json!({"focus_saw_input": false, "focus_bytes": 42, "focus_dwell_bytes": 1, "focus_error": ""});
    for (k, x) in f_bad.as_object().unwrap() {
        let mut v = hv(42, true, 4, 5);
        v[k] = x.clone();
        bad("held-repeat", h_tr, v);
    }

    // configure-storm
    const R: &str =
        "input|pointer Pressed;input_rejected|non-terminal-or-unpublished-geometry;input_end;";
    let dims = |i: usize| ["960x520", "960x600"][i & 1];
    let probe = |i: usize, g: usize, m: &str, p: usize| {
        let d = dims(i);
        format!("driver_probe|{i} {d};resized|{d} g={g};{m}present_revision|{g} Some({p});")
    };
    let seq = |r: std::ops::Range<usize>| r.map(|i| probe(i, i + 2, R, i + 2)).collect::<String>();
    let wrap = |s: &str, r: &str| {
        format!(
            "present_revision|1 Some(1);driver_open|same;{s}driver_close|same;driver_open|resize;{r}driver_close|resize"
        )
    };
    let (sa, all, t0_9, t1_9) = ("resized|960x600 g=1*20;", seq(0..10), seq(0..9), seq(1..10));
    let cv = |rc| json!({"resize_rect_changes": rc});
    let cbad = |s: &str, r: &str, rc: u64| bad("configure-storm", &wrap(s, r), cv(rc));
    let p0 = |mid: &str| format!("driver_probe|0 960x520;{mid}present_revision|2 Some(2);{t1_9}");
    ok("configure-storm", &wrap(sa, &all), cv(10));
    cbad(sa, &all, 11);
    let r2 =
        "input|pointer Pressed;input_rejected|non-terminal-or-unpublished-geometry*2;input_end;";
    let five: String = (0..10)
        .map(|i| probe(i, i + 2, if i < 5 { r2 } else { "" }, i + 2))
        .collect();
    let stale: String = (0..10).map(|i| probe(i, 2, R, 1)).collect();
    let tail_s: String = (1..10).map(|i| probe(i, i + 3, R, i + 3)).collect();
    let p9 = format!("{t0_9}driver_probe|9 960x600;resized|960x600 g=11;");
    let late = format!("{p9}present_revision|11 Some(11);{R}");
    let no_pres = format!("{p9}{R}");
    let bad_rej =
        "resized|960x520 g=2;input|pointer Pressed;input_rejected|not-attached;input_end;";
    let bare_rej = "resized|960x520 g=2;input_rejected|non-terminal-or-unpublished-geometry;";
    let b0 = format!("driver_probe|0 960x520;resized|960x520 g=2;{R}");
    let inter = format!("{b0}resized|960x560 g=3;present_revision|3 Some(3);{tail_s}");
    let rune_p0 = format!("{b0}present_revision|3 Some(3);{tail_s}");
    ok("configure-storm", &wrap(sa, &rune_p0), cv(10));
    cbad(sa, &five, 5);
    cbad(sa, &late, 10);
    cbad(sa, &no_pres, 9);
    cbad("", &all, 10);
    cbad(sa, &stale, 10);
    cbad(sa, &p0(&format!("resized|960x600 g=2;{R}")), 10);
    cbad(sa, &p0(bad_rej), 10);
    cbad(sa, &p0(bare_rej), 10);
    cbad(sa, &p0(&format!("resized|960x520 g=1;{R}")), 10);
    cbad(sa, &inter, 10);
    cbad("resized|960x600 g=1*19;resized|960x520 g=1;", &all, 10);

    // modifier-storm
    let m_tr = "driver_open|storm;rebuild_begin;rebuild_end|false;input|modifier Pressed*200;input|modifier Released*200;driver_close|storm";
    let m_reb = "driver_open|storm;rebuild_begin;rebuild_end|true;input|modifier Pressed*200;input|modifier Released*200;driver_close|storm";
    let m_full = "driver_open|storm;rebuild_begin;rebuild_end|full;input|modifier Pressed*200;input|modifier Released*200;driver_close|storm";
    let m_po = "driver_open|storm;input|modifier Pressed*400;driver_close|storm";
    let m_over = "driver_open|storm;input|modifier Pressed*201;input|modifier Released*201;driver_close|storm";
    ok("modifier-storm", m_tr, json!({}));
    let m_empty = "driver_open|storm;driver_close|storm";
    for t in [m_reb, m_full, m_po, m_over, m_empty] {
        bad("modifier-storm", t, json!({}));
    }
    for k in ["rect_changes", "missed_acks", "extra_acks"] {
        bad("modifier-storm", m_tr, json!({k: 1}));
    }
}

#[test]
fn driver_flag_detection_allows_cargo_test_filters() {
    let s = |xs: &[&str]| xs.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    for non in [&[][..], &["filter"], &["--nocapture", "--exact"]] {
        assert!(!has_driver_flag(&s(non)));
    }
    let flags = "--host --host=venus --out --orbit --mac-proof --only --deadline";
    for f in flags.split(' ') {
        assert!(has_driver_flag(&s(&[f, "v"])));
    }
    let eq = |xs: &[&str], k, v| assert_eq!(driver_flag(&s(xs), k).as_deref(), v);
    eq(&["--host", "rune"], "--host", Some("rune"));
    eq(&["--out", "D", "--host=rune"], "--host", Some("rune"));
    eq(&["--out=D", "--host=rune"], "--out", Some("D"));
    eq(&["--host"], "--host", None);
}

#[test]
fn trace_integrity_and_receipt_schema_fail_closed() {
    let mk = |rows: &[(u64, u64, &str, &str)]| -> Vec<String> {
        rows.iter()
            .map(|(q, l, s, d)| format!("venus\t1\t{q}\t{q}\t{l}\t{s}\t{d}"))
            .collect()
    };
    let (op, cl) = ("driver_open", "driver_close");
    let pt = |r: &[(u64, u64, &str, &str)]| parse_trace(&mk(r), &["echo"]).errors;
    assert!(!pt(&[(0, 0, op, "echo"), (2, 0, cl, "echo")]).is_empty());
    let lost = pt(&[(0, 1, op, "echo"), (1, 2, cl, "echo")]);
    assert_eq!(lost, ["trace lost 2 packet(s)"]);
    assert!(pt(&[(1, 0, cl, "echo"), (0, 0, op, "echo")]).is_empty());
    assert!(!parse_trace(&[], &["echo"]).errors.is_empty());
    let (p, fix) = ("aarch64-darwin", "static-echo");
    let wf = ["--cursor-trail-duration-v1", "0"];
    let ready = startup_metrics((true, false, 7), Some((true, true)), (Some(7), None), None);
    assert!(ready.get("driver_error").is_none());
    let c = receipt_json(p, fix, "rune", "pass", &[], ready);
    assert_eq!(
        c["counts"]["startup"],
        json!({
            "active": true, "visible": true, "key_window": true,
            "reopen_requested": false, "worker_pid": 7,
            "frontmost_pid": 7, "frontmost_bundle": null,
        })
    );
    let res = result_json(p, "rune", &wf, vec![c]);
    assert_eq!(res["schema"], 1);
    assert_eq!(res["tool"], "appkit-event-driver");
    assert_eq!(res["platform"], p);
    assert_eq!(res["result"], "pass");
    assert_eq!(res["conditions"]["worker_flags"], json!(wf));
    let missing = "startup timeout (15s): no NSWindow (active=false, visible=false, reopen_requested=true, worker_pid=7, frontmost_pid=Some(7), frontmost_bundle=None)";
    let shown = "startup timeout (15s): not key window (active=false, visible=true, reopen_requested=true, worker_pid=7, frontmost_pid=Some(11), frontmost_bundle=Some(\"org.yazelix.front\"))";
    let bundle = Some("org.yazelix.front");
    for (window, pid, bundle, detail, timeout) in [
        (None, 7, None, "no NSWindow", missing),
        (Some((true, false)), 11, bundle, "not key window", shown),
    ] {
        let front = (Some(pid), bundle.map(str::to_owned));
        let metrics = startup_metrics((false, true, 7), window, front, Some(detail));
        let (counts, failures) = evaluate(fix, &metrics, &parse_trace(&[], &["echo"]), "");
        let failed = receipt_json(p, fix, "rune", "fail", &failures, counts);
        assert_eq!(
            failed["counts"]["startup"],
            json!({
                "active": false, "visible": window.map(|w| w.0),
                "key_window": window.map(|w| w.1),
                "reopen_requested": true, "worker_pid": 7,
                "frontmost_pid": pid, "frontmost_bundle": bundle,
            })
        );
        let failures = failed["failures"].as_array().unwrap();
        assert!(failures.contains(&json!(timeout)), "{failures:?}");
    }
}
