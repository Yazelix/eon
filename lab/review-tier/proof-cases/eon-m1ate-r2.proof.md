# Ready for Review: `eon-m1ate` — Files-pair directory visits print configuration warnings on every visit

- **Commit:** `698c2bd0fb9d8e74bf763b6321ba585a99db8931` (one commit on `ff972039b8d7e7493c879d7f54e6aafa6dd954f4`; amended from round-1 candidate `1d5aa001e422a03996e771541ea735a5a23b8293`)
- **Tree:** `c2cde4f2fa9bfccbf863ccd0ec991b601eb28569` (round-1 tree was `8c3ace93142b5ff38b59de9b03ba4721f3fc7eea`)
- **Commit message:** `<local-path>`
- **Changed files:**
  - `runtime/crates/eon-runtime/src/managed_environment.rs`
  - `runtime/crates/eon-runtime/src/supervisor.rs`
  - `eon/crates/eon/tests/workspace_control.rs`
  - `CHANGELOG.md`

---

## Lead ruling table

| # | Ruling | What was done |
| --- | --- | --- |
| 1 | Fix shape: `zoxide_enabled` takes `log: &DiagnosticLog`; `record_visit` passes the supervisor's log. No other production change. | Tightened `managed_environment::zoxide_enabled` (`runtime/crates/eon-runtime/src/managed_environment.rs:1593-1599`) from `Option<&DiagnosticLog>` to `&DiagnosticLog` passing `Some(log)` to `read_shell_config`; updated `supervisor::record_visit` (`runtime/crates/eon-runtime/src/supervisor.rs:3595`) to pass `log` instead of `None`. No other production change. |
| 2 | SF1 follow-ups taken by lead (`handoff.rs:726` -> `eon-oq5h8`, `preflight.rs:700` -> `eon-qantv`). Cite both IDs; do not fix here. | Left both untouched; cited `eon-oq5h8` and `eon-qantv` in the Follow-up list below. |
| 3 | SF2 CHANGELOG: amend the existing Unreleased `eon-zqtpk` entry to also cover Files-pair and `eon tab directory` visits, citing `eon-m1ate`. | Amended `CHANGELOG.md` lines 13–17 (single Unreleased entry) to cover fresh launches and subsequent Files-pair or `eon tab directory` visits and cite `eon-zqtpk`, `eon-m1ate`, EON-C9. |
| 4 | SF3 delivery step rebutted (landing agent refreshes `eon` profile and reports restart). | Left out; did not touch the active `eon` Nix profile or any live supervisor. |
| 5 | Nit 4: zoxide wait checks meaning (filter lines starting with `add` and compare to the two canonicalized visit directories). | After each `eon tab directory t1 -- <dir>` call, pushed `format!("add -- {}", fs::canonicalize(dir).unwrap().display())` and polled `window.visits()` filtered by `line.starts_with("add")` until `seen == expected` (also eliminates any concurrency race between the two zoxide worker threads). |
| 6 | Nit 5: keep plan shape (extend `fresh_window_prints_each_configuration_warning_once`). | Extended `fresh_window_prints_each_configuration_warning_once` using the existing `PairWindow` fixture (consolidating setup boilerplate), keeping both stderr and diagnostic-log assertions and zero `sleep` waits. |
| 7 | Nit 6: before visit 1, wait for pending Files pair to commit and a pane to appear via deterministic polling (no `sleep`). | Used `detached_venus_executable` so the exiting Venus stub dismisses the pending pair without recording a visit, then waited with `wait_for_snapshot(&window.control(), "t1 committed with pane", |snapshot| pending_pair(snapshot).is_none() && snapshot.tabs.first().is_some_and(|tab| tab.panes().next().is_some()))`. |
| 8 | Red first: apply test change alone on `ff972039` and record red (`stderr 3 != 1`), then apply fix and record green. | Applied test change alone on `ff972039`, confirmed red (`exit 100`, `left: 3`, `right: 1` on stderr), then applied the fix and confirmed green (`exit 0`). |

---

## Red / Green table

| Phase | Revision / state | Command | Exit | Observed result |
| --- | --- | --- | ---: | --- |
| Red | `ff972039` + test change only | `bash <local-path> nix develop -c eon-test -p eon --test workspace_control fresh_window_prints_each_configuration_warning_once --no-capture` | 100 | `FAIL [0.187s]` — `assertion left == right failed` (`left: 3`, `right: 1` on stderr: 1 at launch + 2 on visits; 0 passed, 1 failed, 239 skipped) |
| Green (pre-commit) | `ff972039` + test + fix + changelog | `bash <local-path> nix develop -c eon-test -p eon --test workspace_control -E 'test(=fresh_window_prints_each_configuration_warning_once) \| test(=tab_directory_records_one_zoxide_visit_unless_disabled)' --no-capture` | 0 | `2 passed, 238 skipped` (`0.328s`, `1.253s`) |
| Green (committed tree) | `1d5aa001` (`8c3ace93142b5ff38b59de9b03ba4721f3fc7eea`) | `bash <local-path> nix develop -c eon-test -p eon --test workspace_control -E 'test(=fresh_window_prints_each_configuration_warning_once) \| test(=tab_directory_records_one_zoxide_visit_unless_disabled)' --no-capture` | 0 | `2 passed, 238 skipped` (`0.306s`, `1.178s`) |

---

## Checks on exact committed tree (`1d5aa001e422a03996e771541ea735a5a23b8293`)

`git rev-parse HEAD^{tree}` printed `8c3ace93142b5ff38b59de9b03ba4721f3fc7eea` before and after every check below.

| Command | Environment | Exit | Tree (before / after) | Notes |
| --- | --- | ---: | --- | --- |
| `bash <local-path> nix develop -c eon-test -p eon --test workspace_control -E 'test(=fresh_window_prints_each_configuration_warning_once) \| test(=tab_directory_records_one_zoxide_visit_unless_disabled)' --no-capture` | local nix devShell (`build.lock`) | 0 | `8c3ace93` / `8c3ace93` | 2 passed, 238 skipped (`1.485s`) |
| `set -o pipefail; bash <local-path> nix develop -c eon-test 2>&1 \| cat` | remote sandbox | 0 | `8c3ace93` / `8c3ace93` | Workspace: 2747 passed, 91 skipped (`153.524s`); doc-tests ok; `mac-proof`: 1 passed, 74 skipped; `eon-install`: 11 passed, 0 skipped; `phase=complete exit_code=0` |
| `bash <local-path> nix develop -c eon-darwin-clippy` | remote builder | 0 | `8c3ace93` / `8c3ace93` | `status=ok exit=0 wall_s=1072` |
| `bash <local-path> nix develop -c cargo clippy --locked --workspace --all-targets -- -D warnings` | remote sandbox | 0 | `8c3ace93` / `8c3ace93` | `Finished dev profile in 1m 54s`, `phase=complete exit_code=0` (an initial attempt failed on an upstream HTTP reset) |
| `bash <local-path> nice -n 19 nix develop -c cargo fmt --all --check` | local nix devShell (`build.lock`) | 0 | `8c3ace93` / `8c3ace93` | clean |
| `git diff --check ff972039 HEAD` | local clone | 0 | `8c3ace93` / `8c3ace93` | clean |
| `python3 -I <local-path> .` | local clone | 0 | `8c3ace93` / `8c3ace93` | clean |
| `python3 <local-path> --repo . diff ff972039 HEAD --budget-prod 5 --budget-test 25 --class fix` | local clone | 0 | `8c3ace93` / `8c3ace93` | ON BUDGET: prod `+0` (<= `+5`), test `+11` (<= `+25`), branches `+0`, `fails: []`, `warnings: []` |

---

## Size report result

Exact command:
```sh
python3 <local-path> --repo . diff ff972039 HEAD --budget-prod 5 --budget-test 25 --class fix
```

Result (`exit 0`):
- `repo-wide`: `[0, 11]` (`shipped`: `[0, 11]`, `rota`: `[0, 0]`, `tooling`: `[0, 0]`)
- `branches`: `0` (`shipped prod +0 LOC`)
- `scripts`: `0` across `.sh`, `.py`, `.nix`
- `rules-cap`: `882 / 911` (unchanged)
- `F1`–`F5`: all `[]`
- `fails`: `[]`, `warnings`: `[]`
- `notes`:
  - `budget-prod: ON BUDGET (+0 vs +5)`
  - `budget-test: ON BUDGET (+11 vs +25)`
  - `class: fix`
  - `branches: +0 (shipped prod +0 LOC)`

---

## Follow-up list

- `eon-oq5h8` — `runtime/crates/eon-runtime/src/supervisor/update/handoff.rs:726` (`resume` calls `WindowSettings::read(..., None)` before `DiagnosticLog::open`, printing unknown-key warnings to stderr without recording them in `log.noted`).
- `eon-qantv` — `runtime/crates/eon-runtime/src/supervisor/update/preflight.rs:700` (`validate_target_check` calls `WindowSettings::read(..., None)` in the `--update-validate-target` child whose stderr is appended to the supervisor diagnostic log on every Update Preflight).

---

**Did anything annoy you?** No.


---

## Fix round 1

- **New HEAD:** `698c2bd0fb9d8e74bf763b6321ba585a99db8931` (one commit on `ff972039b8d7e7493c879d7f54e6aafa6dd954f4`)
- **New tree:** `c2cde4f2fa9bfccbf863ccd0ec991b601eb28569`

### Review round 1 rulings applied

| Finding | Ruling | How applied (`file:line`) |
| --- | --- | --- |
| F1 (Codex blocker 1) | TAKEN — assert the warning count is 1 on stderr and 1 in the diagnostic log after `t1 committed with pane` and before the first visit, sharing one helper/closure with the post-exit check; no production change. | `eon/crates/eon/tests/workspace_control.rs:9243`, `9254-9272`, `9294` — added shared closure `assert_once(stage)` asserting both `err` (`stderr`) and `window.logs()` contain `warn` exactly once; called `assert_once("before visits")` right after `t1 committed with pane` (before the first `eon tab directory` call) and `assert_once("after exit")` after `wait_for_successful_exit`. Verified in `runtime/crates/eon-runtime/src/supervisor.rs:378-380` and `runtime/crates/eon-runtime/src/diagnostics.rs:93-109,140-156` that `WindowSettings::read` and `DiagnosticLog::note_once` flush unbuffered writes to both the log file and stderr synchronously during startup before `eon.sock` is bound, so no pre-visit write race exists. No production change. |
| F2 (Codex blocker 2) | TAKEN — add a short "Due at landing (lead)" section to `READY.md`; nothing in the repository. | Added `## Due at landing (lead)` below listing all five lead-owned landing/post-landing gates. No repository changes. |
| N1 (Opus nit) | TAKEN — build expected `zoxide add` lines from `dir.display()` directly without `fs::canonicalize`, create directories inside the visit loop, keep the visit wait as-is. | `eon/crates/eon/tests/workspace_control.rs:9274-9291` — replaced the separate pre-loop directory creation and `fs::canonicalize(dir)` with `for name in ["a", "b"]` creating `dir = window.root.join(name)` inside the loop and pushing `format!("add -- {}", dir.display())` (relying on `PairWindow::new()` canonicalizing `window.root`); kept `poll_until("zoxide visits", ...)` filtering `add` lines and comparing exact `expected` unchanged. |

### F1 Red / Green

| Phase | Revision / state | Command | Exit | Observed result |
| --- | --- | --- | ---: | --- |
| Red (F1) | `698c2bd0` with production fix temporarily reverted in working tree (`managed_environment.rs` + `supervisor.rs` restored to `ff972039`; not committed) | `bash <local-path> nix develop -c eon-test -p eon --test workspace_control fresh_window_prints_each_configuration_warning_once --no-capture` | 100 | `FAIL [0.264s]` — `assert_once("before visits")` passed; failed at `eon/crates/eon/tests/workspace_control.rs:9261:9` (`assert_once("after exit")`, `after exit stderr: left: 3, right: 1` — 1 launch warning + 2 visit warnings; 0 passed, 1 failed, 239 skipped). Restored production fix and verified `git diff` empty against `698c2bd0` before continuing. |
| Green (committed tree) | `698c2bd0` (`c2cde4f2fa9bfccbf863ccd0ec991b601eb28569`) | `bash <local-path> nix develop -c eon-test -p eon --test workspace_control -E 'test(=fresh_window_prints_each_configuration_warning_once) \| test(=tab_directory_records_one_zoxide_visit_unless_disabled)' --no-capture` | 0 | `2 passed, 238 skipped` (`0.297s`, `1.248s`; total `1.547s`) |

### Checks on exact final tree (`698c2bd0fb9d8e74bf763b6321ba585a99db8931`)

`git rev-parse HEAD^{tree}` printed `c2cde4f2fa9bfccbf863ccd0ec991b601eb28569` before and after every check below.

| Command | Environment | Exit | Tree (before / after) | Notes |
| --- | --- | ---: | --- | --- |
| `bash <local-path> nix develop -c eon-test -p eon --test workspace_control -E 'test(=fresh_window_prints_each_configuration_warning_once) \| test(=tab_directory_records_one_zoxide_visit_unless_disabled)' --no-capture` | local nix devShell (`build.lock`) | 0 | `c2cde4f2` / `c2cde4f2` | 2 passed, 238 skipped (`1.547s`) |
| `set -o pipefail && bash <local-path> nix develop -c eon-test 2>&1 \| cat` | local nix devShell  | 0 | `c2cde4f2` / `c2cde4f2` | Workspace: 2747 passed, 91 skipped (`135.351s`); doc-tests ok; `mac-proof`: 1 passed, 74 skipped (`0.628s`); `eon-install`: 11 passed, 0 skipped (`30.020s`) |
| `bash <local-path> nix develop -c cargo clippy --locked --workspace --all-targets -- -D warnings` | remote builder | 0 | `c2cde4f2` / `c2cde4f2` | `status=ok exit=0 wall_s=150` |
| `bash <local-path> nix develop -c eon-darwin-clippy` | remote builder | 0 | `c2cde4f2` / `c2cde4f2` | `status=ok exit=0 wall_s=168` |
| `bash <local-path> nice -n 19 nix develop -c cargo fmt --all --check` | local nix devShell (`build.lock`) | 0 | `c2cde4f2` / `c2cde4f2` | clean |
| `git diff --check ff972039 HEAD` | local clone | 0 | `c2cde4f2` / `c2cde4f2` | clean |
| `python3 -I <local-path> .` | local clone | 0 | `c2cde4f2` / `c2cde4f2` | clean |
| `python3 <local-path> --repo . diff ff972039 HEAD --budget-prod 5 --budget-test 25 --class fix` | local clone | 0 | `c2cde4f2` / `c2cde4f2` | ON BUDGET: prod `+0` (<= `+5`), test `+13` (<= `+25`), branches `+0`, `fails: []`, `warnings: []` |

### Size result (final tree)

- `repo-wide`: `[0, 13]` (`shipped`: `[0, 13]`, `rota`: `[0, 0]`, `tooling`: `[0, 0]`)
- `branches`: `0` (`shipped prod +0 LOC`)
- `scripts`: `0` across `.sh`, `.py`, `.nix`
- `rules-cap`: `882 / 911` (unchanged)
- `F1`–`F5`: all `[]`; `fails`: `[]`, `warnings`: `[]`
- `budget-prod: ON BUDGET (+0 vs +5)`, `budget-test: ON BUDGET (+13 vs +25)`, `class: fix`

### Range-diff summary (`git range-diff ff972039..1d5aa001 ff972039..HEAD`)

- `1: 1d5aa001 ! 1: 698c2bd0 fix(runtime): note Files-pair visit configuration warnings once (eon-m1ate)`
- Commit message: updated paragraph 2 to describe the pre-visit assertion on stderr and diagnostic log, the two `eon tab directory` visits verified via `zoxide add` entries, and the post-exit assertion that both counts stay at one.
- Production files (`runtime/crates/eon-runtime/src/managed_environment.rs`, `runtime/crates/eon-runtime/src/supervisor.rs`) and `CHANGELOG.md`: untouched between `1d5aa001` and `698c2bd0`.
- Test file (`eon/crates/eon/tests/workspace_control.rs`): hoisted `err` and `warn`, added shared `assert_once(stage)` closure called before visits (`"before visits"`) and after exit (`"after exit"`), created visit dirs `a` and `b` inside the visit loop, and dropped redundant `fs::canonicalize(dir)`.

## Due at landing (lead)

The following gates are lead-owned and due when landing `eon-m1ate`:

1. **Package and Linux checks on the landing tree:** `nix build .#default` and the Linux checks on the exact landing tree.
2. **Landing-tree Darwin Clippy:** `eon-darwin-clippy` on the landing tree if it differs from candidate tree `c2cde4f2fa9bfccbf863ccd0ec991b601eb28569`.
3. **Native Darwin red / open P0 check:** verify no native Darwin failure or open P0 blocks landing.
4. **Rule 4 profile refresh:** refresh the active `eon` Nix profile and include the supervisor-restart report.
5. **Post-landing Darwin dispatches:** dispatch `darwin-build.yml` (`workspace-tests`) and `mac-proof.yml` on the landed commit.

**Did anything annoy you?** No.
