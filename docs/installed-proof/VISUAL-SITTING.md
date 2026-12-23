# Human Visual & Desk-Routed Sitting Checklist (`eon-igae.7`)

Single checklist for the frozen-candidate human sitting on x86_64 Linux native Wayland. Every capture is pre-validated at `1280×800` scale 1 before the sitting begins and carries one frozen `candidate_rev` and per-row artifact (`default`, `no-helix`, `eonbase`, `fedora-bundle`). **Scheduling prerequisite:** `action-region-capture` (`eon-e1zhe.4`), `seat-and-clipboard` (`eon-e1zhe.5`), `lib.sh rc`/`i2` (`eon-e1zhe.6`), and `secondary-root-helper` (`eon-e1zhe.7`) are available and were rehearsed in `eon-e1zhe.3` alongside the rehearsed captures and desk-approved `agent-run by hand` capture setups (`7.1.1-C/E`, `7.4.1-B/C/D`, `7.4.2-B/C`, `7.5.3-A/B/D`, `7.5.4-B`, `7.5.5-A/B`), while the remaining 7 primary visual checks (`7.4.1-A`, `7.5.1-A/B/D`, `7.5.3-C`, `7.5.6-C`, `7.5.7-C`) still await their frozen-candidate capture runs before the full `243 min` sitting begins.

## Time Budget Summary

| Block | Checks | PNGs / Surface | Est. (min) |
| --- | ---: | --- | ---: |
| **Primary visual sitting** (9 matrices) | 20 | 43 primary + 1 optional (`1280×800` scale 1) | **198** |
| **Spare slot** (`eon-igae.15.3` Fedora 44 VM) | 1 | 1 Fedora Venus PNG (+ recapture buffer) | **10** |
| **Subtotal — visual captures** | **21** | **45 human-reviewed PNGs** | **208** (3 h 28 m) |
| **Desk-routed human items** (4 checks below) | 4 | Isolated interactive / CLI checks | **35** |
| **Grand total (all human checks)** | **25** | **Primary + spare + 4 desk-routed** | **243** (**4 h 03 m**, under 6 h cap) |

Record per sitting: `candidate_rev=________`, `default_artifact=________`, `date_utc=________`.

---

## Block 1: Bar, Header, Pace & System Chips (`67 min`)

- [ ] **`7.1.1-E` Bar order & rejected-action notice** (`8 min`) — `7.1.1-bar-order-notice.png`, `7.1.1-notice-retired.png`
  - Criteria: exact order `RAM, CPU, Disk, Codex 5h`; clock bottom-left; read-only version bottom-right; notice legible on empty-queue `Alt+G` and clears cleanly after `tab create`.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.4.1-A` Header, Window menu, Stack tab & narrow fit** (`15 min`) — `7.4.1-header-8tabs.png`, `7.4.1-window-menu.png`, `7.4.1-header-narrow.png`
  - Criteria: Eon icon survives 8-tab overflow; Stack tab keeps 1-card gap below pills; Window menu lists `W1` & `W2`; floating `640×480` narrow header hides in order `disk -> ram -> cpu -> quota` without overlap.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.4.1-B` Braille badge & `animate_working_badge = false`** (`5 min`) — `7.4.1-working-badge.png`
  - Criteria: static `⠋` badge on working tab/pane and `◆` on blocked session label (Lavapipe static; 10 Hz animation stays hardware/unit-tested).
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.4.1-C` Demoted Codex/Claude quota pace colours** (`15 min`) — `7.4.1-pace-grades.png`, `7.4.1-pace-edges.png`, `7.4.1-pace-reanchored.png`
  - Criteria: green/yellow/orange/red dots at 5%/10%/25%, blue on the scoped Claude 7d chip (72% left, about 45% unused); red outline only on `>=25%` shortfall; yellow-only on exhausted-fresh; `old` + ungraded on stale; hollow ring on below-min; reserved space on reset-less; hollow ring after `+20m` re-anchor.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.4.1-D` System chip icons & 60/75/90% grades** (`12 min`) — `7.4.1-chips-default.png`, `7.4.1-chips-graded.png`, `7.4.1-chips-missing-disk.png`
  - Criteria: bundled Nerd Font icons aligned in boxes; yellow/orange/red dots; red outline only on critical; missing `disk_path` omits disk chip (never `0%`).
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.1.1-C` Typography, grid, detach/reopen & live reload** (`12 min`) — `7.1.1-typo-open.png`, `7.1.1-typo-reopen.png`, `7.1.1-typo-reload.png`
  - Criteria: packaged monospace (`DejaVu Sans Mono`) terminal + Open Sans UI legible across open/reopen, visibly denser grid after `font_size=14` reload, no clipping.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________

## Block 2: Agents Sidebar & Attention Inbox (`24 min`)

- [ ] **`7.4.2-B` Agents sidebar, Hide, popup mark & mint focus** (`12 min`) — `7.4.2-sidebar-open.png`, `7.4.2-sidebar-focus.png`, `7.4.2-sidebar-hidden.png`
  - Criteria: 28-cell card; `"Agents"` heading clearance; Hide button; overlapping rounded-square popup mark on `u1`; current-row + inset mint focus outline; icon slots & optional Pi row if installed.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.4.2-C` Attention inbox, filters & popup mark** (`12 min`) — `7.4.2-inbox-all.png`, `7.4.2-inbox-filtered.png` (stale-target `7.4.2-inbox-refusal.png` partial on installed Venus, deterministic refusal cited from `chrome.rs:1404`)
  - Criteria: modal inbox centered cleanly, 4 filter tabs with accurate counts, shared popup mark.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________

## Block 3: Close, Quit, Pickers, Shortcuts & Notices (`59 min`)

- [ ] **`7.5.1-A` Pane header band, Zoom/Close & final-close prompt** (`12 min`) — `7.5.1-header-band.png`, `7.5.1-zoomed-band.png`, `7.5.1-final-close.png`
  - Criteria: single raised pane header band; Zoom/`▣`/Close shown on selected pane only; final-close prompt legible and unclipped.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.1-B` Stack Close button & confirmation prompt** (`5 min`) — `7.5.1-stack-close.png`
  - Criteria: Stack Close button visible; modal prompt lists exact panes in the column.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.1-D` Busy Quit prompt** (`5 min`) — `7.5.1-quit-busy.png`
  - Criteria: Quit confirmation dialog legible, names busy work, unclipped at `1280×800`.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.5-A` Pending Rune picker & Files popup** (`10 min`) — `7.5.5-pending-picker.png`, `7.5.5-files-popup.png`
  - Criteria: compact Rune picker and Files layout with exact footers, no overlap or clipping.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.5-B` Rune Shortcuts viewer & input lock** (`12 min`) — `7.5.5-shortcuts.png`, `7.5.5-locked.png`, `7.5.5-shortcuts-locked.png`
  - Criteria: compact viewer shows rebound/released rows cleanly; `LOCKED` badge visible; locked viewer readable without clipping.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.6-C` Quiet open, IME encoding notice & lost-transport notice** (`10 min`) — `7.5.6-quiet.png`, `7.5.6-ime-notice.png`, `7.5.6-bounded-notice.png`
  - Criteria: routine open has zero startup notice; 4097 B IME notice and lost-transport notice stay bounded and legible with terminal grid intact.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.7-C` Optional new-window failure notice** (`5 min`) — `7.5.7-nw-failure.png`
  - Criteria: bounded failure notice on missing `EON_NEW_WINDOW_EXECUTABLE`; pane remains legible and usable.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________

## Block 4: Frame Fidelity, Links, Scrollback, Paste & Kitty Images (`48 min`)

- [ ] **`7.5.3-A` Frame fidelity, steady-block cursor & wide cells** (`8 min`) — `7.5.3-frame-cursor.png` (+ `outputs.json` confirming `1280×800` scale 1)
  - Criteria: crisp 16-colour ANSI + 24-bit RGB strip, bold/italic/underline, CJK/emoji (`界🚀`) wide-cell alignment, visible steady-block cursor (`\033[2 q`) edge. (Bar/underline shapes require separate captures.)
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.3-B` Link hover & failing `gio` notice** (`8 min`) — `7.5.3-link-hover.png`, `7.5.3-link-error.png`
  - Criteria: underline/hover feedback on OSC 8, plain URL, and loopback host; persistent failure notice on `gio` exit `1`.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.3-C` Scrollback pill, selection & return-to-live** (`12 min`) — `7.5.3-scrollback-pill.png`, `7.5.3-selection.png`, `7.5.3-returned-live.png`
  - Criteria: `↓ N rows` pill legible; double/triple-click and drag-autoscroll highlight accurate; live bottom (`LINE-250`) restored on pill click.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.3-D` Static Kitty direct & `U+10EEEE` placeholder images** (`8 min`) — `7.5.3-kitty-images.png`
  - Criteria: direct RGB and placeholder RGBA images render crisp below text and clip cleanly to the pane grid with zero card bleed.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **`7.5.4-B` Scrolled viewport, paste return-to-live & refusal notice** (`12 min`) — `7.5.4-scrolled.png`, `7.5.4-paste-rtl.png`, `7.5.4-paste-refusal.png`
  - Criteria: scrolled baseline shows pill; native paste removes pill and restores cyan `BOTTOM_STRIPE`; invalid paste shows bounded refusal notice.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________

## Block 5: Spare Slot — Fedora 44 Nix-Free Window (`10 min`)

- [ ] **`eon-igae.15.3` Fedora 44 Venus window capture** (`10 min`, spare slot) — `15.3-fedora-venus.png`
  - Criteria: installed Nix-free archive opens cleanly on fresh Fedora 44 with legible terminal, bar, and chrome; reserve remaining spare time for recaptures.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________

## Block 6: Desk-Routed Human Items (`35 min`)

Explicit human checks routed by desk in place of unbudgeted automation (bringing total human time from `208` min to **`243` min = 4 h 03 m**, under the 6 h cap). Items 2–4 run on a real Wayland seat / desktop (not inside headless Sway).

- [ ] **Schema check (`7.5.10-D`, `EON-C44`)** (`5 min`) — **Prereq:** `$CANDIDATE/bin/eon` + `jq`, temporary `EON_CONFIG_HOME` with corrupt `config.toml` (`echo 'bad = [' > "$TMP/config.toml"`). **Steps:** Run `EON_CONFIG_HOME="$TMP" "$CANDIDATE/bin/eon" config schema --json > "$TMP/schema.json"` and inspect with `jq` (`schema_version == 1`, 9 built-in popups, 5 `popups.<id>.*` patterns, `bar.widgets` 11 `choices` + 2 `element_forms`). **Record:** `candidate_rev`, exit `0`, observed counts, retained `schema.json`, and exact candidate `eon-test` run SHA (`config_schema_is_complete_offline_and_uses_config_cli_conventions`).
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **AT-SPI activation (`7.4.1-A (AT-SPI)`, `EON-C21`/`VEN-C21`)** (`10 min`) — **Prereq:** Isolated Wayland desktop session with `at-spi2-core` running (`ACCESSIBILITY_ENABLED=1`) and an AT-SPI action tool (`accerciser` or `orca` / Python `pyatspi` inspector). **Steps:** Launch `$CANDIDATE/bin/eon` with private `EON_RUNTIME_DIR`/`EON_CONFIG_HOME`, locate the Eon icon / Window menu accessible node, invoke its default AT-SPI action (`doAction`), and confirm the Window menu opens and activates a menu item without relying on `accessibility.rs:2497` tree-order tests or PNGs alone. **Record:** `candidate_rev`, AT-SPI tool & desktop environment, accessible node/action name, observed menu open/activate result.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **Stack-close qualitative guard check (`7.5.1-B`, `VEN-C8`)** (`10 min`) — **Prereq:** Visible `$CANDIDATE/bin/eon` window on a real Wayland seat (private roots, `warning_close_last_tab = false`, 2 panes `p1`/`p2` in 1 column). **Steps:** Click Stack Close, immediately press `Enter` to confirm early rejection, mutate column scope (`eon pane create --json` -> `p3`) to confirm re-prompt on changed scope, then pause (`>= 1 s`) and press `Enter` to confirm closure. *Scope boundary:* manual `Enter` is a qualitative interactive check and has no measured relation to frame presentation; exact presentation-relative `400 ms` + completed event-loop turn assertions remain gated on `presentation-timing-oracle` (paired with deterministic `venus/src/application/tests/chrome.rs:2116`). **Record:** `candidate_rev`, qualitative outcomes (early reject, re-prompt on scope change, delayed close), and exact `chrome.rs:2116` `eon-test` SHA.
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
- [ ] **Notification delivery (`7.4.2-A`, `EON-C31` `eon-2kvr.2`)** (`10 min`) — **Prereq:** **Preflight P6** live `org.freedesktop.Notifications` daemon (e.g. `mako` on an isolated Wayland session or real Linux desktop), OR an exact reusable landing receipt from `eon-2kvr.2`. **Steps:** Open `$CANDIDATE/bin/eon` with `t1` active (default Eon shell `eon-nu` in both panes); from inside `t1` (never selecting `t2`), create background tab `t2` (`eon tab create --dir . --no-focus --json`), then fire the OSC 7501 `done` (`finished` state) and `blocked` (`needs-input` state) emitters non-interactively into `p2` with a short delay while keeping `t1` focused: `eon pane send p2 --enter --json -- 'sleep 1sec; print -n "\u{1b}]7501;state=working:app=claude-code\u{07}\u{1b}]7501;state=done:app=claude-code\u{07}"; sleep 5sec'` and (after observing the first notice and letting `sleep 5sec` finish) `eon pane send p2 --enter --json -- 'sleep 1sec; print -n "\u{1b}]7501;state=blocked:app=claude-code\u{07}"; sleep 5sec'`. **Observe in `t1`:** the daemon displays notifications with app name `Eon`, summary `Agent finished` (`done`) / `Agent needs input` (`blocked`), and body naming `t2`/`p2`'s location (`notification.rs:167-175,1240-1273`), while `eon session --json` confirms `active_tab == "t1"` and `focus.window_focused == true` and typing in `t1` remains uninterrupted. **Record:** `candidate_rev`, notification daemon & environment, observed `Eon` app name, summaries, pane-location body, and active-tab + native-window focus check (or exact reusable landing receipt SHA).
  - Verdict: `[ ] PASS  [ ] FAIL  [ ] NARROW` — Notes: _______________
