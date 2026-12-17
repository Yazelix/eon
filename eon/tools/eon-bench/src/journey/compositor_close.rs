use super::{
    CALL_LIMIT, Instant, Journey, Receipt, Result, error, fs, object, path_text, survivors,
    tutor::*,
};
use crate::{frames::events::close_received, terminals};
use std::{collections::BTreeMap, time::Duration};

pub(super) fn run(
    journey: &mut Journey,
    receipt: &mut Receipt<'_>,
    baseline: &BTreeMap<u32, String>,
) -> Result {
    let launch = &mut journey.launch;
    launch.env.insert("WAYLAND_DEBUG".into(), "client".into());
    let home = launch.out.join("home");
    let (session, pid, id) = receipt.produce("launch", "setup", || {
        let ((session, pid), evidence) = start(journey, &home)?;
        let id = number(evidence.get("window").ok_or("missing Sway window")?, "id")?;
        Ok(((session, pid, id), evidence))
    })?;
    let target = generation(&session)?;
    let command = format!("[con_id={id}] kill");
    let log = journey.launch.out.join("eon.log");
    let venus = fs::read_link(format!("/proc/{pid}/exe")).map_err(error)?;
    let after = fs::metadata(&log).map_err(error)?.len() as usize;
    let idle = receipt.produce("idle-window", "wait", || {
        let snapshot = observe(journey, CALL_LIMIT, |snapshot| {
            let busy = snapshot.get("busy").ok_or("no busy summary")?;
            let panes = array(active(snapshot)?, "panes")?;
            Ok(generation(snapshot)? == target
                && array(busy, "terminals")?.is_empty()
                && number(busy, "omitted")? == 0
                && matches!(panes, [pane] if live(pane) && field(pane, "terminal").is_ok()))
        })?;
        Ok((Instant::now(), snapshot))
    })?;
    let elapsed = idle.elapsed().as_secs_f64();
    let deadline = Instant::now() + CALL_LIMIT;
    receipt.record("send-close", "check", || {
        terminals::sway(&journey.launch, deadline, &["-rt", "command", &command])
    })?;
    receipt.record("close-received", "wait", || {
        let deadline = Instant::now() + CALL_LIMIT;
        while !close_received(&log, after)? {
            terminals::sway(&journey.launch, deadline, &["-rt", "get_tree"])?;
        }
        Ok(format!("xdg_toplevel.close to {venus:?}, dispatched {elapsed:.3}s after idle").into())
    })?;
    receipt.record("quit-ended", "wait", || {
        let deadline = Instant::now() + Duration::from_secs(30);
        let launch = &mut journey.launch;
        let child = launch.eon_child.ok_or("missing launched supervisor")?;
        let mut last = (true, None, Vec::new());
        let mut target_id =
            |node: &super::Value| (number(node, "id").ok() == Some(id)).then_some(());
        let reason = loop {
            let tree = match terminals::sway(launch, deadline, &["-rt", "get_tree"]) {
                Ok(tree) => tree,
                Err(reason) => break reason,
            };
            let mapped = terminals::find_window(&tree, &mut target_id).is_some();
            let status = launch.processes.children[child].try_wait().map_err(error)?;
            last = (mapped, status, survivors(baseline)?);
            match status {
                Some(status) if !status.success() => break status.to_string(),
                Some(status) if !mapped && last.2.is_empty() => {
                    return Ok(object([
                        ("status", status.to_string().into()),
                        ("mapped", false.into()),
                        ("survivors", 0u64.into()),
                    ]));
                }
                None | Some(_) => {}
            }
        };
        let busy =
            eon(journey, &["session", "--json"]).map(|snapshot| snapshot.get("busy").cloned());
        let png = journey.launch.out.join("capture-quit-ended.png");
        let capture = tool(journey, "grim", &["-t", "png", path_text(&png)?]).map(|_| png);
        Err(format!(
            "close did not end {target}, container {id}, Venus {pid}: {reason}. \
             Last mapped/status/survivors: {last:?}. Last busy: {busy:?}. Capture: {capture:?}"
        ))
    })
}
