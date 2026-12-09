# eon-cf7ia proof

- Commit: `95e2ef2345e0181ee464d8b0d1bcf3adb993b62b` (one commit on `edge` `6a217835`)
- Tree: `d95da2ec44306c2925b1e2df5584eb39a4430c99`
- Environment: x86_64 Linux, `nix develop`, `CARGO_TARGET_DIR=/mnt/build/example/target-eon-cf7ia`, heavy builds through `heavy.sh`. `git status --short` clean.
- Portability disposition: macOS-only proof harness (lab/mac-proof)
- Route: `lab/` tooling workspace row (eon-test, fmt, clippy, eon-darwin-clippy over the whole lab workspace).

## Checks on the exact committed tree

| # | Command | Exit | Result |
| --- | --- | ---: | --- |
| 1 | `git diff --check edge HEAD` | 0 | clean |
| 2 | `nix develop -c cargo fmt --manifest-path lab/Cargo.toml --all -- --check` | 0 | clean |
| 3 | `heavy.sh nix develop -c cargo clippy --manifest-path lab/Cargo.toml --locked --workspace --all-targets -- -D warnings` | 0 | no warnings |
| 4 | `heavy.sh nix develop -c eon-test --manifest-path lab/Cargo.toml --workspace` | 0 | `Summary [8.809s] 355 tests run: 355 passed, 2 skipped` |
| 5 | `heavy.sh nix develop -c eon-darwin-clippy --manifest-path lab/Cargo.toml --workspace` | 0 | mac-proof checked for aarch64-darwin; the only warnings are the existing `unused dependency` notes from `agent-jail`'s manifest |
| 6 | `uv run --script size-report.py diff --bead eon-cf7ia --budget-prod 80 --budget-test 100 edge HEAD` | 0 | tooling +58 prod / +36 test; `budget-prod: ON BUDGET (+58 vs +80)`, `budget-test: ON BUDGET (+36 vs +100)`; no fails or warnings; F1-F5 empty; class unknown |
| 7 | `python3 privacy-guard.py .` | 0 | 0 hits (empty output) |

Check 6 differs from the brief's form: `size-report.py --base edge --head HEAD` exits 2 (the script now takes the `diff` subcommand). Run without budget flags it exits 1, because the bead states no Rust budget; the budget flags carry the brief's `<= +80 prod / <= +100 test`. Full JSON: `size-report.json` next to this file.

Red/green: with `hide_until` changed to fail on the first refusal (the old one-shot `hide()`), `eon-test -p mac-proof hide_until` exits 100 with `1 test run: 0 passed, 1 failed`, panicking at the refused-then-hidden assertion. On the committed code it passes.

## Root causes and fixes

1. **Hide refused during activation handoff.** In the `window-lifecycle` reopen loop, `reopen behind Finder` ends with `open RuneReopen.app` bringing Venus forward while Finder (just opened by `open -a Finder`) is still settling. The next round, `reopen hidden`, called `mac::ask(v, false)` -> `NSRunningApplication.hide()` once. AppKit returns NO when it cannot deliver the hide request and documents no reason. On both hosted runs it returned NO right after this handoff, and the scenario failed immediately with `app <pid> refused`. Fix: `hide(pid, end)` asks again every look until the new `mac::is_hidden` reports `isHidden()`. Like `is_active`, it turns the main run loop first so AppKit's state is fresh. The deadline is 10 s, capped at the step deadline, and the error names the last refusal (`app never hid: app N refused`). The reopen assertion is unchanged: the windows must leave the screen (`off()`), then `open` must bring Venus back active with an on-screen window (`back()`) and its terminals alive.
2. **Finder Recents leak into `views`.** `open -a Finder` opens a Finder window (Recents) that stayed behind translucent Venus after `window-lifecycle`. Each later `screencapture` adds a file to Recents and shifts its thumbnails, which produced the false `views` diff. Fix: the body records Finder's pid before `open -a Finder`, and the `window_lifecycle` wrapper hides that Finder after the body returns, on success and on every early error, before `p.clean` and the display restore. It hides through `NSRunningApplication`, so it needs no Apple Events permission, and it uses the same bounded retry. A Finder that never hides fails the step instead of poisoning later captures. Finder is hidden only when this step opened it.

`present_live`'s Finder lookup moved into the shared `finder_pid`. Its error text changed from `no Finder to hold focus` to `no Finder running`.

## Tests

`scenario::tests::hide_until_asks_again_after_refusals_until_hidden` covers four cases on a fake clock with no sleeps: already hidden (no ask), refused three times then hidden, refusing past the deadline (error names the last refusal), and sent but never hidden by the deadline. The distinct failure it detects: a single refusal failing the step.

## Gaps and deletion pass

- **Not proven on a Mac.** No macOS host was available. Both fixes run only under hosted `mac-proof.yml` on Apple Silicon (window-lifecycle, then views), which is the remaining proof. The Finder cleanup has no unit test: it is one `map_or` over the real AppKit call, and the retry under it is covered by the test above.
- **Deletion pass:** the duplicate Finder lookup in `present_live` was removed in favor of `finder_pid`. No other safe deletion found in the touched area.
