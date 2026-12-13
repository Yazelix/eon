# `eon-igae.7.5.1` — Close, Detach, Quit, `VEN-C8` Prompts & `VEN-C14` Focus/Lifecycle

- **Contracts:** `EON-C8`, `VEN-C8`, `VEN-C14`, callerless Quit (`EON-C11`). Cites [eon-igae.7.5.7](eon-igae.7.5.7.md) for Reserved Stop and [eon-igae.7.1.1](eon-igae.7.1.1.md) for selected-Orbit crash continuation.
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window for `C`, secondary roots `s1`/`s2` via `secondary-root-helper` for `A`/`B`/`D`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.1-A` `needs-new-capability` + `human` (`12 min`); `7.5.1-B` `needs-new-capability` (`secondary-root-helper`, `presentation-timing-oracle`, `seat-and-clipboard`) + `human` (`5 min` PNG + desk-routed `10 min` qualitative guard check); `7.5.1-C` `needs-new-capability` (`cli-json-verifiers`); `7.5.1-D` `needs-new-capability` + `human` (`5 min`).

## Checks

### `7.5.1-A` — Pane header band, Zoom/Close, `warning_close_last_tab` & final-close prompt
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`12 min`, 3 PNGs).
- **Setup:** `s1` (`warning_close_last_tab = true`, `p1` & `p2`); `s2` (`warning_close_last_tab = false`).
- **Commands:** Focus `s1`; capture `7.5.1-header-band.png`; Zoom (`Alt+M`) -> `7.5.1-zoomed-band.png`; close `p2`, press `Alt+W` on last pane -> `7.5.1-final-close.png`; `Escape` cancels (`s1` still live). Focus `s2`, press `Alt+W` on idle last pane -> `s2` closes immediately (`window ls` empty).
- **Pass & failure:** `true` prompts and `Escape` preserves window; `false` closes directly (does not bypass Quit or Stack close). Failure: `eon pane close p1 --json` while `sleep 60` runs without `--yes` exits `1` (`not-confirmed`). **Human:** single raised band, Zoom/`▣`/Close on selected pane only, prompt layout.
- **Cleanup:** Stop secondary roots `s1` and `s2` cleanly.

### `7.5.1-B` — Stack close 400 ms + full turn guard & changed-scope re-confirm
- **Status:** `needs-new-capability` (`secondary-root-helper`, `presentation-timing-oracle`, `seat-and-clipboard`) + `human` (`5 min` PNG + desk-routed `10 min` qualitative guard check in [VISUAL-SITTING.md](VISUAL-SITTING.md)).
- **Oracle discipline:** Wall-clock sleeps and manual `Enter` cannot prove presentation-relative 400 ms delay plus a completed post-presentation event-loop turn; exact timing assertions remain gated on `presentation-timing-oracle`. Cite deterministic `venus/src/application/tests/chrome.rs:2116` (`enter_approves_only_after_the_delay_and_a_full_turn`) separately from installed confirmation.
- **Setup & commands:** `s1` (`warning_close_last_tab = false`) with `p1`, `p2` in 1 column. Click Stack Close -> `7.5.1-stack-close.png`; early `Enter` (`<400 ms`) rejected (`p1`, `p2` remain live); mutate scope (`eon pane create --json` -> `p3`), `Enter` re-prompts; after `>= 400 ms` + full turn, `Enter` closes column. Also verify `eon column close p1 --yes --json`.
- **Pass & cleanup:** **Human:** Stack Close button and prompt listing exact panes, plus qualitative desk-routed check. Stop secondary root `s1` cleanly.

### `7.5.1-C` — Busy popup keeping tab after last pane ends vs idle remainder
- **Status:** `needs-new-capability` (`cli-json-verifiers`).
- **Setup & commands:** Primary window (`t2` with busy popup running `sleep 60`; `t3` with idle popup). Send `exit 0` to last pane in `t2` and `t3`; poll `eon session --json` (`<= 10 s`).
- **Pass & cleanup:** `t2` survives with 0 panes and busy popup shown; `t3` stops idle remainder and disappears from `tabs`. Close `t2`.

### `7.5.1-D` — Detach, busy Quit, callerless Quit (`EON-C11`) & `VEN-C14` focus reports
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`5 min`, 1 PNG).
- **Setup & commands:** `s1` with busy `W1` (`sleep 60`) and idle `W2`. Detach `W1` (`Alt+Shift+D`) -> `W1` live with `venus == null`; reattach `eon window attach "$W1"`; `Alt+Shift+Q` -> `7.5.1-quit-busy.png`, `Escape` cancels, fresh `Enter` quits `W1`. Sole remaining `W2`: callerless `eon quit --json` -> exit `0`. Two windows `W3`, `W4`: callerless `eon quit --json` -> exit `1` (`ambiguous-window` naming both IDs & `eon window stop ID`), then `eon quit --all --json` -> exit `0`; 0 windows -> exit `4` (`missing-supervisor`). `VEN-C14`: `eon pane send focused` succeeds on terminal, refuses `terminal-unfocused` with `Alt+/` open.
- **Pass & cleanup:** Exact exit codes (`0`/`1`/`4`), accurate `VEN-C14` focus reports. **Human:** Quit prompt layout. Stop secondary root `s1` cleanly.
