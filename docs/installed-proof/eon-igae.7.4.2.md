# `eon-igae.7.4.2` — Agent Attention, `ORB-C15`, Agents Sidebar & Attention Inbox

- **Contracts:** `EON-C31` (incl. shipped `eon-3872z` startup trust dialogs & `eon-2kvr.2` desktop notifications), `ORB-C15`, `VEN-C30`, `VEN-C32`, optional Pi row.
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window for `A`, secondary roots `s1`/`s2` via `$BENCH/share/eon-bench/proof/lib.sh` for `B`/`C`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.4.2-A` `agent-run by hand` (steps 1–4a, step 4b `notification-service` P6 / desk-routed `human` `10 min`), `7.4.2-B` `agent-run by hand` + `human` (`12 min`), `7.4.2-C` `agent-run by hand` + `human` (`12 min`).

## Checks

### `7.4.2-A` — `EON-C31`+`ORB-C15` OSC 7501, newer-work, helper-only (`eon-v0gvq`), trust dialogs & notifications
- **Status:** `agent-run by hand` (steps 1–4a), step 4b `notification-service` (Preflight P6 / desk-routed `human` `10 min` in [VISUAL-SITTING.md](VISUAL-SITTING.md)).
- **Setup:** Primary window (`EON_BENCH_WINDOW`) with `t1` active (`p1`) and `t2` background (`p2`, `p3`, `p4`).
- **Commands:**
  1. OSC 7501 probe `\x1b]7501;?\x1b\\` in `p2`.
  2. Background `p2`: `working -> done` raises `finished` without stealing `t1`; newer `working` clears `finished`; repeat with `error` where newer `working` retains `error`.
  3. **Helper-only (`eon-v0gvq`):** `p3` runs copied-ELF/FIFO fixture matching `runtime/crates/eon-runtime/src/attention/helpers.rs:125-195` (`packages/standalone/releases/<rel-with-hyphen>/bin/codex` + sibling `codex-code-mode-host` with `argv.len() == 1`, NOT a shell script) for `>= 1.5 s` and emits `done` -> stays `finished` (not `background`); spawn unknown `sleep 10 &` -> after `1.5 s` becomes `background`.
  4. **Shipped `EON-C31` amendments:** in `p4` (count `== 0`), render approved startup trust dialog (`ORB-C17` `ReadVisible`) -> `needs-input` raise, and for desktop notifications (`notification.rs:167-175,1240-1273`), run against a live private `org.freedesktop.Notifications` service (Preflight P6 / desk-routed human check confirming delivery without focus steal) or cite an exact reusable landing receipt.
- **Readiness, pass & failure:** Poll `eon session --json` (`<= 5 s`) after each step. Pass: exact `attention.state`, `attention_queue` order (`needs-input > error > finished`), `t1` stays active, helper-only excluded, notification delivered. Failure fixture: malformed `state=bogus` ignored.
- **Cleanup:** Reap background children and close `t2`.

### `7.4.2-B` — `VEN-C30` Agents sidebar, Hide, current+mint focus, popup mark & optional Pi
- **Status:** `agent-run by hand` (until `eon-e1zhe.8`) + `human` (`12 min`, 3 PNGs).
- **Setup:** `s1` with `p1` Claude `working`, `u1` Agent popup `needs-input`, `p2` Antigravity `finished`, `p3` `app=aider` (`A`), plus `pi` in `p4` if installed (else record `pi: not installed`). `s2` with `[sidebar] enabled = false`.
- **Commands & readiness:** Focus `s1`; `eon sidebar show --json` -> `7.4.2-sidebar-open.png`; `F6 + Down` onto current row -> `7.4.2-sidebar-focus.png`; `eon sidebar hide --json` -> `7.4.2-sidebar-hidden.png`. On `s2`: `sidebar show` exits `1` (`unavailable`), `hide` exits `0`.
- **Pass & cleanup:** Exact CLI states/exit codes; `F6 + Down + Enter` jumps cleanly. **Human:** 28-cell card, `"Agents"` clearance, Hide button, overlapping rounded-square popup mark, current-row + inset mint focus outline, icon slots & optional Pi. Stop secondary roots `s1` and `s2` cleanly.

### `7.4.2-C` — `VEN-C32` Attention inbox, filters, popup mark, jump & rejected-jump notice
- **Status:** `agent-run by hand` (until `eon-e1zhe.8`, stale-target rejected-jump notice `PARTIAL` on installed Venus because live snapshot refresh in `venus/src/application.rs:2328` removes a closed target before sequential `Enter`, deterministic refusal cited from `venus/src/application/tests/chrome.rs:1404`) + `human` (`12 min`, 2 PNGs).
- **Setup & commands:** `s1` with 3 queued items across 2 sessions (`needs-input` in `u1`, `error` in `p3`, `finished` in `s2/p4`). Record `p1` `revision`, press `Alt+Q` -> `7.4.2-inbox-all.png`, press `Right` -> `7.4.2-inbox-filtered.png`, press `Enter` -> jumps to `u1` and typed marker arrives in `u1`. Re-open `Alt+Q`, resolve the queued `error` pane from `attention_queue` (`p3`), close it via `eon pane close "$err_pane" --yes --json`, and verify it disappears from `eon session --json` `attention_queue` (stale-target rejected-jump refusal `7.4.2-inbox-refusal.png` is recorded `partial` and cited from `chrome.rs:1404`). Verify `Alt+Q` works with `[sidebar] enabled = false` and does not open in `eonbase`.
- **Pass & cleanup:** Zero leaked terminal bytes on `Escape` (`p1` revision unchanged), queued `error` target (`p3`) disappears from CLI `attention_queue` after close, stale-target `VEN-C8` refusal cited from `chrome.rs:1404`. **Human:** modal inbox, 4 filters with counts, shared popup mark. Stop secondary root `s1` cleanly.
