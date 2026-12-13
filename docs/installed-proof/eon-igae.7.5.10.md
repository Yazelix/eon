# `eon-igae.7.5.10` — `eon events`, `eon agent`, `eon agent slot` & `eon config schema`

- **Contracts:** `EON-C39`, `EON-C40` (delivered Preview), `EON-C43` (delivered `eon agent slot`), `EON-C44` (`eon config schema --json`).
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window + offline checks + Preflight P2 systemd host). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.10-A` `agent-run by hand`, `7.5.10-B (CLI)` `agent-run by hand`, `7.5.10-B (run)` `out-of-epic` (**Preflight P2**), `7.5.10-C` `agent-run by hand`, `7.5.10-D` `needs-new-capability` (`schema-validator-and-compat-staging`) / desk-routed `human` (`5 min` spot-check + `eon-test` cite).

## Checks

### `7.5.10-A` — `EON-C39` `eon events` snapshot, stream, filters, replay, expired cursor & refusal
- **Status:** `agent-run by hand` (`schema-validator-and-compat-staging` unbuilt).
- **Setup & commands:** Primary window (`t1`, `p1`). Start confirmed keeper `ev_keep` (`eon events --json --kind pane`) and wait for initial `type == "snapshot"` (retains ring across unsubscribe per `subscriptions.rs:202`). Start `ev1` (`--kind pane --kind tab`), create `t2`/`p2`, record `(stream, seq)` from `tab-created`, stop `ev1`; mutate `eon pane rename "$p2" replayed --json`; resubscribe `ev2` (`--after "$STREAM:$SEQ" --target "$p2"`) -> assert `snapshot` (`resumed == true`) and replayed `pane-renamed` before closing `t2`; close `t2` -> `type == "end"`, `reason == "targets-gone"`. Test `--after s-expired:1` -> fresh `snapshot` (`resumed == false`).
- **Pass, failure & cleanup:** Every NDJSON line matches `v0.2.0.toml:123-171`. Failure: `--target p999` -> `type == "refusal"`, `unknown-target`, exit `3`; `--kind bogus` -> exit `2`. Cite `subscriptions.rs:1145` (`gap`) and `eon-ciwn.9` (`pane wait`). Stop all subscribers.

### `7.5.10-B` — `EON-C40` delivered `eon agent` config, profiles, `--wait`, hold/refusal & `run` receipts
- **Status:** CLI/refusals `agent-run by hand` (`cli-json-verifiers` unbuilt), `run` receipts `out-of-epic` (**Preflight P2**).
- **CLI setup & commands:** Isolated `$EON_CONFIG_HOME/agent.toml` with stub local backend, `[projects.demo]` profile, and 1-cap held backend (`guard = ["/bin/true"]`, `max = 1`, live process matching `cap.executable`): `eon agent --help` (Preview tier), `status --json`, `launch --project demo --dry-run <prompt-file>`, `ps --json`, 1-cap held backend `--wait 1s --json <prompt-file>` -> exit `75` (`agent-unavailable`, JSON `error.code` & `error.reasons[]` naming `busy (1 running)`), `--only nonexistent --json <prompt-file>` -> exit `69` (`agent-unsupported`), broken `agent.toml` -> exit `2` naming `eon agent` (no fallback to `rota`).
- **Delivered `run` receipts (Preflight P2):** On a disposable Linux host with a working private systemd user manager (`docs/DEVELOPMENT.md:27-64`), run `eon agent run --json --brief "$BRIEF" --name "proof-ok" --timeout 30s` (exit `0`) and `--name "proof-fail"` (exit `7`) -> matching `started.id == finished.id`, exact `finished.exit_code` (`0`/`7`), and `0` leftover `rota-*.scope` units.

### `7.5.10-C` — `EON-C43` delivered `eon agent slot run/ls` (gated FIFO ordering)
- **Status:** `agent-run by hand` (`gated-slot-fifo-fixture` & `cli-json-verifiers` unbuilt).
- **Procedure (no `sleep` holder):** Isolated `agent.toml` with `[slots] count = 1` and `[[slots.classes]]` (`name = "local-test"`, `slots = [1]`). Start a holder blocked on a test-controlled gate file/FIFO, launch at least **2** queued waiters (`waiter-1`, then `waiter-2`), poll `eon agent slot --config "$CFG" ls --json` with bounded per-call/overall deadlines and last-state diagnostics until `holders == 1`, `waiters >= 2`, and `boat_lease_held == false`, then release the holder gate and assert waiters are admitted in exact FIFO order (`waiter-1` before `waiter-2`). Also verify child exit `7` propagation & holder release, `--class bogus` exit `2`, and planned `eon slot` absent (exit `2`).

### `7.5.10-D` — `EON-C44` `eon config schema --json` full shape & coverage
- **Status:** `needs-new-capability` (`schema-validator-and-compat-staging`) / desk-routed `human` (`5 min` in [VISUAL-SITTING.md](VISUAL-SITTING.md)) + candidate `eon-test` citations (`eon/crates/eon/tests/workspace_control.rs:621` `config_schema_is_complete_offline_and_uses_config_cli_conventions` and `runtime/crates/eon-runtime/src/managed_environment.rs:3203` `configuration_schema_matches_derived_defaults_and_every_key_parses`).
- **Commands & failure:** Offline with corrupt `config.toml`: `eon config schema --json` exits `0`, `schema_version == 1`, unique `keys[].path`, all 5 `popups.<id>.*` patterns, all 9 built-in popups, all `v0.2.0.toml:83-100` keys, and `bar.widgets` 11 fixed `choices` + 2 `element_forms`. `eon config schema` (no `--json`) & planned `eon config get` exit `2`.
