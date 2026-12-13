# `eon-igae.7.4.1` — Eon Bar, Hints Bar, Header, Quota Pace & System Chips

- **Contracts / features:** `EON-C21`, `EON-C32`, `VEN-C21`, demoted Codex/Claude quota pace colours (`venus/docs/PRESENTATION.md#eon-bar`), system chip icons & grades. Cites [eon-igae.7.1.1](eon-igae.7.1.1.md) (`7.1.1-E`) for installed widget order.
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` + secondary roots (`secondary-root-helper`, `s1`..`s3`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.4.1-A` `needs-new-capability` + `human` (`15 min`); `7.4.1-A (AT-SPI)` `needs-new-capability` (`at-spi-activation` / desk-routed `human` `10 min`); `7.4.1-B` `needs-new-capability` + `human` (`5 min`); `7.4.1-C` `needs-new-capability` + `human` (`15 min`); `7.4.1-D` `needs-new-capability` + `human` (`12 min`).

## Checks

### `7.4.1-A` — `EON-C21`/`VEN-C21` header, Window menu, Stack tab, overflow, drag & narrow fit
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`15 min`, 3 PNGs).
- **Setup:** Secondary root `s1` with 2 windows (`W1`, `W2`), 8 tabs in `W1`.
- **Commands:** Focus `W1`; capture `7.4.1-header-8tabs.png` (`1280×800`); click Eon icon -> `7.4.1-window-menu.png`; dismiss `Escape`; test keyboard `F6 -> Tab -> Enter`; float `W1` (`swaymsg [con_id=...] floating enable, resize set 640 480`, keeping Sway output at `1280×800` scale 1) -> `7.4.1-header-narrow.png`; drag empty header region and re-query `swaymsg -t get_tree` rect.
- **Readiness & pass:** Container PID & `640×480` rect match; floating `rect.x`/`y` changes on drag; Window menu lists `W1` & `W2`; cite `7.1.1-E` for `EON-C32` order and `venus/src/accessibility.rs:2497` for tree-order tests. **Human:** Eon icon survives 8-tab overflow, Stack tab 1-card gap, Window menu content, narrow hiding order `disk -> ram -> cpu -> quota`.
- **Cleanup:** Stop secondary root `s1` cleanly.

### `7.4.1-A (AT-SPI)` — Installed accessible activation
- **Status:** `needs-new-capability` (`at-spi-activation`) / desk-routed `human` (`10 min` in [VISUAL-SITTING.md](VISUAL-SITTING.md)).
- **Procedure:** Invoke installed AT-SPI accessible activation on the Eon icon / Window menu item in an isolated AT-SPI-enabled session and confirm the menu opens and activates. Do not substitute `venus/src/accessibility.rs:2497` (tree-order unit test) or PNG inspection for installed activation.

### `7.4.1-B` — `VEN-C21` braille badge & `animate_working_badge`
- **Status:** `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`) + `human` (`5 min`, 1 PNG).
- **Setup & commands:** `s1` (`[session] animate_working_badge = false`), `p1` emits OSC 7501 `state=working:app=claude-code`, second session `s2` emits `state=blocked`; focus `s1`, poll `eon session --json`, capture `7.4.1-working-badge.png`.
- **Pass & cleanup:** `p1.attention.state == "working"` & `s2` `needs_input`. **Human:** static `⠋` badge on tab/pane & `◆` on session label (10 Hz animation stays hardware/unit-tested). Stop secondary root `s1` cleanly.

### `7.4.1-C` — Demoted quota pace colours (5%/10%/25%, min history, re-anchor, exhausted, stale)
- **Status:** `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`) + `human` (`15 min`, 3 PNGs).
- **Setup:** `s1` with fake `codexbar` & `[bar] widgets = ["codex_quota_5h","codex_quota_7d","claude_quota_5h","claude_quota_7d","clock","version"]`: Scenario 1 (healthy / yellow ~6% / orange ~12% / red `>= 30%` shortfall), Scenario 2 (`s2` with `0600` stale `claude.json` having `>= 1` unexpired window: below-min-history `<30m` & `<5%` used, exhausted-fresh `0%`, reset-less `resets_at: null`, stale `observed_at = now - 3700`), Scenario 3 (`s1` advances Codex 5h `resets_at` by `+20m > 5m`).
- **Commands, pass & cleanup:** Poll `eon session --json` for exact `remaining_percent`/`resets_at`/`state`; capture `7.4.1-pace-{grades,edges,reanchored}.png`. Cite `bar.rs:847` for `Blocked`/`Unknown`. **Human:** dots, red outline only `>= 25%`, yellow-only exhausted-fresh, `old` stale, reserved space, neutral after re-anchor. Stop secondary roots `s1` and `s2` cleanly.

### `7.4.1-D` — `EON-C32` system chip icons & grades (60/75/90%)
- **Status:** `needs-new-capability` (`secondary-root-helper`) + `human` (`12 min`, 3 PNGs).
- **Setup & commands:** `s1` default `60/75/90`; `s2` `ram_notice_percent=1`, `cpu_warning_percent=1`, `disk_critical_percent=1`; `s3` `disk_path="/tmp/p/missing"`. Verify `eon config check --json` exit `0`, wait `>= 2.5 s` for CPU reading, capture `7.4.1-chips-{default,graded,missing-disk}.png`.
- **Pass & cleanup:** **Human:** bundled Nerd Font icons, aligned boxes, 60/75/90% dots, red outline only critical, omitted missing disk (never `0%`). Stop secondary roots `s1`, `s2`, and `s3` cleanly.
