# `eon-igae.7.5.5` — Shortcuts, Overrides, Input Lock, Picker & Popups

- **Contracts:** `EON-C18`+`VEN-C18`, `EON-C20`+`VEN-C20` (Rune picker & Shortcuts viewer, Files directory-pair retarget, input-lock projection, outside press consumed). Cites [eon-igae.7.5.8](eon-igae.7.5.8.md) for Files CLI.
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` + secondary root `s1` (`$BENCH/share/eon-bench/proof/lib.sh`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.5-A` `agent-run by hand` (capture setup) + `human` (`10 min`, 2 PNGs), `7.5.5-B` `agent-run by hand` (capture setup) + `human` (`12 min`, 3 PNGs).

## Checks

### `7.5.5-A` — `EON-C18`+`VEN-C18` pending Project/Files pair, retarget & modal focus
- **Status:** `agent-run by hand` (capture setup, `cli-json-verifiers` unbuilt) + `human` (`10 min`, 2 PNGs).
- **Setup:** Secondary root `s1` with Zoxide dirs `/tmp/p/s1/h/proj-a` and `/tmp/p/s1/h/proj-b`, launching bare `$EON --no-anima` (pending `t1`).
- **Commands:** Focus `s1`, wait for pending-picker readiness (`t1.pending == true`, live `u1`), capture `7.5.5-pending-picker.png`. Create `t2` (`eon tab create --json`, second pending pair), switch `t1`/`t2`, dismiss `t1` via `Escape` (`p1` starts at `$HOME`, Files pair kept). Commit `t2` to `/tmp/p/s1/h/proj-a`, `Alt+Shift+Y` opens Files -> `7.5.5-files-popup.png`, `eon popup hide "$uN" --json`, `eon tab directory t2 --json -- /tmp/p/s1/h/proj-b`, record `uN`/`terminal`, verify `Alt+Z` and `eon focus "$uN"` do not retarget, then press `Alt+Shift+Y` -> verify Yazi retargets in place to `/tmp/p/s1/h/proj-b` keeping the exact same `uN`/`terminal`. Click tab pill / pane header -> typing still reaches `p1`, `F6` moves focus off terminal (`terminal-unfocused`, keystroke blocked), `Escape` returns focus to `p1`.
- **Readiness, pass & failure:** Pending-picker readiness (`cli-json-verifiers`), `eon session --json`, Yazi `pane read` for `proj-b`, modal diff. Failure: `eon tab close t2 --yes --json` while pending stops pair without starting a pane. **Human:** compact Rune picker and Files layout with exact footers.
- **Cleanup:** Stop secondary root `s1` cleanly.

### `7.5.5-B` — `EON-C20`+`VEN-C20` overrides, released chords, input lock & Rune Shortcuts
- **Status:** `agent-run by hand` (capture setup, `cli-json-verifiers` unbuilt) + `human` (`12 min`, 3 PNGs).
- **Setup:** `s1` with `[keys] release = ["Alt+M","Alt+W"]`, `input_lock = "Alt+Shift+I"`, `[popups.git] keybinding = "Alt+Shift+G"`, `[popups.user-demo] command = ["sh","-c","echo DEMO; sleep 30"]`, `keybinding = "Alt+Shift+U"`.
- **Commands:** Focus `s1`; run `eon keys --json` (check 39 `bindings`, `source` values, Detach description contains `"hide the window"` per `shortcuts.rs:793`). Open `Alt+/` -> `7.5.5-shortcuts.png`; click outside viewer -> closes, click consumed (zero terminal bytes/selection), focus back on `p1`. Re-open `Alt+/`, verify 3 Linux bypasses (`Alt+Shift+I`, `Alt+Shift+D`, `Alt+Shift+N`). Lock (`eon lock --json`) -> `7.5.5-locked.png`; `Alt+/` reaches terminal, `F6` suppressed, clicking `?` opens locked viewer -> `7.5.5-shortcuts-locked.png`; unlock `Alt+Shift+I`.
- **Pass & failure:** Exact `eon keys --json` & `input_locked` state; outside press consumed; all 3 bypasses work. Failure: `[popups.git] keybinding = "Alt+/"` rejected by `eon config check --json`; `"Alt+H"` loads unbound with warning; unknown `release` entry warns and skips. **Human:** compact viewer, rebound/released rows, `LOCKED` badge, no clipping.
- **Cleanup:** Stop secondary root `s1` cleanly.
