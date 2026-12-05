//! Host-only admission handoff; the configured runner owns local capacity.
use super::{Local, Route, Slots, Ticket, private};
use crate::launch::{Failure, atomic_write};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Deserialize, Serialize)]
struct Payload {
    argv: Vec<String>,
    cwd: PathBuf,
    source: Option<Value>,
    nesting_token_hash: String,
}

/// The delegate's noun in private-state error tokens.
const NOUN: &str = "slot";

fn failure(error: impl std::fmt::Display) -> Failure {
    (125, error.to_string())
}

pub(super) fn run(
    slots: &Slots<'_>,
    route: &dyn Route,
    ticket: &Ticket,
    source: Option<&Value>,
) -> Result<u8, Failure> {
    private::directory(&slots.root.join("delegates"), NOUN).map_err(failure)?;
    let directory = tempfile::Builder::new()
        .prefix("local-")
        .tempdir_in(slots.root.join("delegates"))
        .map_err(failure)?;
    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).map_err(failure)?;
    let token = crate::run::random()?;
    let payload = serde_json::json!({ "argv": ticket.argv,
        "cwd": std::env::current_dir().map_err(failure)?, "source": source,
        "nesting_token_hash": super::token_hash(&token) });
    let path = directory.path().join("command.json");
    atomic_write(&path, &serde_json::to_vec(&payload).map_err(failure)?).map_err(failure)?;
    let mut command = Command::new(&slots.config.local_runner[0]);
    command.args(&slots.config.local_runner[1..]);
    command.arg(std::env::current_exe().map_err(failure)?);
    command.args(slots.reinvoke);
    command.args([
        "_slot-local-exec",
        path.to_str().ok_or_else(|| failure("local-record-path"))?,
        "--",
    ]);
    command.args(&ticket.argv);
    let policy = super::legacy::policy(slots.config, slots.proc_root).map_err(failure)?;
    let cwd = ticket.cwd.as_deref();
    let any_slot = ticket.front
        || super::quiet::has_root(cwd, &policy.priority_roots)
        || super::quiet::is_landing_job(cwd, &ticket.argv, policy.current_land_wt.as_deref());
    let quiet_exempt = ticket.quiet_exempt || super::quiet::is_docs_only_check(&ticket.argv);
    command
        .envs(&slots.config.env)
        .env("ROTA_SLOT_QUEUED_NS", ticket.queued_ns.to_string())
        .env("ROTA_SLOT_CLASS", &ticket.class)
        .env("ROTA_SLOT_RUN_KEY", ticket.run_key())
        .env(super::NESTING_TOKEN, token)
        .env("ROTA_SLOT_DELEGATE", directory.path().join("consumed.json"))
        .env("HEAVY_ANY_SLOT", if any_slot { "1" } else { "0" })
        .env("HEAVY_QUIET_EXEMPT", if quiet_exempt { "1" } else { "0" });
    if let Some(dir) = &slots.config.legacy_dir {
        command.env("HEAVY_DIR", dir);
    }
    let fallback = ticket.fallback();
    let status = route
        .run_local(Local {
            root: &slots.root,
            command: &mut command,
            fallback: fallback.as_ref(),
            source,
            program: slots.program,
        })
        .map_err(failure)?;
    Ok(status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default()) as u8)
}

/// Private delegate payload, invoked only after host queue admission.
pub(crate) fn execute(
    path: &Path,
    argv: &[String],
    route: Option<&dyn Route>,
) -> Result<u8, Failure> {
    if !path.is_absolute() || path.file_name().is_none_or(|n| n != "command.json") {
        return Err(failure("invalid local handoff path"));
    }
    let directory = path
        .parent()
        .ok_or_else(|| failure("local handoff directory"))?;
    private::directory(directory, NOUN).map_err(failure)?;
    let payload: Payload = private::read(path, NOUN)
        .map_err(failure)?
        .ok_or_else(|| failure("missing/consumed local handoff"))?;
    if payload.argv.first().is_none_or(|s| s.is_empty())
        || !payload.cwd.is_absolute()
        || payload.argv != argv
    {
        return Err(failure("invalid local handoff"));
    }
    fs::rename(path, directory.join("consumed.json")).map_err(failure)?;
    std::env::set_current_dir(&payload.cwd).map_err(failure)?;
    if let Some(source) = &payload.source {
        super::verify(route, source).map_err(failure)?;
    }
    let mut command = Command::new(&payload.argv[0]);
    command.args(&payload.argv[1..]);
    for key in [
        "ROTA_SLOT_QUEUED_NS",
        "ROTA_SLOT_CLASS",
        "ROTA_SLOT_RUN_KEY",
    ] {
        command.env_remove(key);
    }
    let ownership = fs::File::open(directory.join("consumed.json")).map_err(failure)?;
    ownership.lock().map_err(failure)?;
    let status = command.status().map_err(failure)?;
    Ok(status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default()) as u8)
}

pub(super) fn nested() -> bool {
    let Some(path) = std::env::var_os("ROTA_SLOT_DELEGATE").map(PathBuf::from) else {
        return false;
    };
    if !path.is_absolute() || path.file_name().is_none_or(|n| n != "consumed.json") {
        return false;
    }
    let Ok(Some(record)) = private::read::<Payload>(&path, NOUN) else {
        return false;
    };
    let Ok(file) = fs::File::open(&path) else {
        return false;
    };
    std::env::var(super::NESTING_TOKEN).is_ok_and(|token| {
        record.nesting_token_hash == super::token_hash(&token)
            && matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SlotConfig;
    use crate::slots::route::{Listing, Placement, Remote, Request, Stage};
    use std::{cell::RefCell, collections::HashSet, process::ExitStatus};

    struct Capture(RefCell<Vec<(String, String)>>);

    impl Route for Capture {
        fn name(&self) -> &'static str {
            "mock"
        }
        fn place(&self, _: &Request<'_>, _: Stage) -> Placement {
            unreachable!()
        }
        fn run_remote(
            &self,
            _: &Request<'_>,
            _: &mut dyn FnMut(),
            _: &mut Option<Value>,
        ) -> Remote {
            unreachable!()
        }
        fn run_local(&self, local: Local<'_>) -> std::io::Result<ExitStatus> {
            *self.0.borrow_mut() = local
                .command
                .get_envs()
                .filter_map(|(k, v)| Some((k.to_str()?.into(), v?.to_str()?.into())))
                .collect();
            Ok(ExitStatus::from_raw(0))
        }
        fn verify(&self, _: &Value) -> Result<(), String> {
            Ok(())
        }
        fn listing(
            &self,
            _: &Path,
            _: &dyn Fn(&fs::Metadata) -> Option<Option<u32>>,
        ) -> Result<Listing, String> {
            unreachable!()
        }
    }

    #[test]
    fn delegate_forwards_docs_only_landing_and_quarry_policy() {
        let td = tempfile::tempdir().unwrap();
        let (root, fleet) = (td.path().join("slots"), td.path().join("fleet"));
        for d in [&root, &fleet] {
            fs::create_dir_all(d).unwrap();
            fs::set_permissions(d, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(fleet.join("priority-roots"), "/work/quarry\n").unwrap();
        let mut cfg = SlotConfig {
            local_runner: vec!["/bin/true".into()],
            ..SlotConfig::default()
        };
        cfg.quiet.fleet_state_dir = Some(fleet);
        let slots = Slots {
            config: &cfg,
            config_file: None,
            program: "rota",
            reinvoke: &[],
            route: None,
            proc_root: Path::new("/proc"),
            root,
            queue: PathBuf::new(),
            warned: HashSet::new(),
        };
        let lint = "nix build --no-link .#checks.x86_64-linux.lint";
        let rt = "cargo run -p review-tier -- record check";
        for &(cwd, cmd, want_any, want_ex) in &[
            ("/work/builder", lint, "0", "1"),
            ("/work/eon-overseer-land-9", lint, "1", "1"),
            ("/work/builder", rt, "1", "0"),
            ("/work/quarry/app", "cargo test", "1", "0"),
            ("/work/builder", "cargo test", "0", "0"),
        ] {
            let route = Capture(RefCell::new(Vec::new()));
            let mut t = super::super::tests::ticket(1, "run", cwd);
            t.argv = cmd.split_whitespace().map(Into::into).collect();
            assert_eq!(run(&slots, &route, &t, None).unwrap(), 0);
            let env = route.0.borrow();
            let get = |k| env.iter().find(|(ek, _)| ek == k).map(|(_, v)| v.as_str());
            assert_eq!(
                (get("HEAVY_ANY_SLOT"), get("HEAVY_QUIET_EXEMPT")),
                (Some(want_any), Some(want_ex)),
                "{cwd} {cmd}"
            );
        }
    }
}
