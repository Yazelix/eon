# `eon-igae.7.4.1` — Eon Bar, Hints Bar, Header, Quota Pace & System Chips

- **Contracts / features:** `EON-C21`, `EON-C32`, `VEN-C21`, demoted Codex/Claude quota pace colours (`venus/docs/PRESENTATION.md#eon-bar`), system chip icons & grades. Cites [eon-igae.7.1.1](eon-igae.7.1.1.md) (`7.1.1-E`) for installed widget order.
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` + secondary roots (`$BENCH/share/eon-bench/proof/lib.sh`, `s1`..`s3`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.4.1-A` `needs-new-capability` + `human` (`15 min`), `7.4.1-A (AT-SPI)` `needs-new-capability` (`at-spi-activation` / desk-routed `human` `10 min`), `7.4.1-B` `agent-run by hand` + `human` (`5 min`), `7.4.1-C` `agent-run by hand` + `human` (`15 min`), `7.4.1-D` `human` (`12 min`, runnable capture via `lib.sh` + `focus-pid` + `capture-wait`).

## Checks

### `7.4.1-A` — `EON-C21`/`VEN-C21` header, Window menu, Stack tab, overflow, drag & narrow fit
- **Status:** `needs-new-capability` (`seat-and-clipboard` available, awaiting driver) + `human` (`15 min`, 3 PNGs).
- **Setup:** Secondary root `s1` with 2 windows (`W1`, `W2`), 8 tabs in `W1`.
- **Commands:** Focus `W1`; capture `7.4.1-header-8tabs.png` (`1280×800`); click Eon icon -> `7.4.1-window-menu.png`; dismiss `Escape`; test keyboard `F6 -> Tab -> Enter`; float `W1` (`swaymsg [con_id=...] floating enable, resize set 640 480`, keeping Sway output at `1280×800` scale 1) -> `7.4.1-header-narrow.png`; drag empty header region and re-query `swaymsg -t get_tree` rect.
- **Readiness & pass:** Container PID & `640×480` rect match; floating `rect.x`/`y` changes on drag; Window menu lists `W1` & `W2`; cite `7.1.1-E` for `EON-C32` order and `venus/src/accessibility.rs:2497` for tree-order tests. **Human:** Eon icon survives 8-tab overflow, Stack tab 1-card gap, Window menu content, narrow hiding order `disk -> ram -> cpu -> quota`.
- **Cleanup:** Stop secondary root `s1` cleanly.

### `7.4.1-A (AT-SPI)` — Installed accessible activation
- **Status:** `needs-new-capability` (`at-spi-activation`) / desk-routed `human` (`10 min` in [VISUAL-SITTING.md](VISUAL-SITTING.md)).
- **Procedure:** Invoke installed AT-SPI accessible activation on the Eon icon / Window menu item in an isolated AT-SPI-enabled session and confirm the menu opens and activates. Do not substitute `venus/src/accessibility.rs:2497` (tree-order unit test) or PNG inspection for installed activation.

### `7.4.1-B` — `VEN-C21` braille badge & `animate_working_badge`
- **Status:** `agent-run by hand` (until `eon-e1zhe.8`) + `human` (`5 min`, 1 PNG).
- **Setup & commands:** `s1` (`[session] animate_working_badge = false`), `p1` emits OSC 7501 `state=working:app=claude-code`, second session `s2` emits `state=blocked`; focus `s1`, poll `eon session --json`, capture `7.4.1-working-badge.png`.
- **Pass & cleanup:** `p1.attention.state == "working"` & `s2` `needs-input`. **Human:** static `⠋` badge on tab/pane & `◆` on session label (10 Hz animation stays hardware/unit-tested). Stop secondary root `s1` cleanly.

### `7.4.1-C` — Demoted quota pace colours (5%/10%/25%, min history, re-anchor, exhausted, stale)
- **Status:** `agent-run by hand` (until `eon-e1zhe.8`, live Codex poll re-anchor uncompletable on the installed wrapper due to `flake.nix:1316` `--set EON_CODEXBAR`) + `human` (`15 min`, 3 PNGs).
- **Setup:** `s1` with `[bar] widgets = ["codex_quota_5h","codex_quota_7d","claude_quota_5h","claude_quota_7d","claude_quota_scoped","clock","version"]` and seeded `0600` `$XDG_STATE_HOME/eon/quota/{codex,claude}.json` + future `claude.schedule`: Scenario 1 (healthy / yellow ~6% / orange ~12% / red `>= 30%` shortfall / blue: a Claude 7d window with a `scope`, 72% left and its reset 3d12h away, about 45% unused), Scenario 2 (`s2` with fresh `0600` `codex.json` for below-min-history `<30m` & `<5%` used and exhausted-fresh `0%`, plus stale `0600` `claude.json` at `observed_at = now - 3700` for reset-less `resets_at: null` and unexpired stale `resets_at = now + 3600`), Scenario 3 (atomic `+20m` `resets_at` update to `claude.json` reloaded live per `quota.rs:805-811`, while live Codex poll re-anchor remains uncompletable on the installed wrapper due to `flake.nix:1316` `--set EON_CODEXBAR`).
- **Commands, pass & cleanup:** Poll `eon session --json` for exact `remaining_percent`/`resets_at`/`state`; capture `7.4.1-pace-{grades,edges,reanchored}.png`. Cite `bar.rs:847` for `Blocked`/`Unknown`. **Human:** dots, red outline only `>= 25%`, yellow-only exhausted-fresh, `old` stale, reserved space on stale and reset-less, blue on a 7d window with 25% or more unused, hollow ring below minimum history and after re-anchor. Stop secondary roots `s1` and `s2` cleanly.

### `7.4.1-D` — `EON-C32` system chip icons & grades (60/75/90%)
- **Status:** `human` (`12 min`, 3 PNGs; runnable sample-frame capture command today via `$BENCH/share/eon-bench/proof/lib.sh` + `focus-pid` + `capture-wait`; deterministic host-independent 60/75/90% crossing automation without lowered thresholds would require `quota-and-fault-fixtures`).
- **Setup & commands:** Resolve `$CANDIDATE`, `$BENCH`, and `$WORK` per [README.md](README.md), plus Nix Bash (`BASH=$(head -n1 "$BENCH/share/eon-bench/proof/lib.sh" | cut -c3-)`) for `lib.sh`, then run:
  ```bash
  RUN=$(mktemp -d "$WORK/7.4.1-d.XXXXXX")
  BASH=$(head -n1 "$BENCH/share/eon-bench/proof/lib.sh" | cut -c3-)
  "$BENCH/bin/eon-bench" installed \
    --eon "$CANDIDATE/bin/eon" \
    --scratch "$RUN/scratch" \
    --evidence "$RUN/evidence" \
    --timeout 300 \
    -- "$BASH" -euo pipefail -c '
      eon=$1; bench=$2; lib=$3; out=/tmp/p/out; mkdir -p "$out"; SEC_OUT="$out"
      source "$lib"
      trap sec_cleanup_all EXIT
      trap "exit 129" HUP
      timeout --foreground -k 0.2s 5s swaymsg -t get_outputs -r >"$out/outputs.json"
      sec_init s1; sec_init s2; sec_init s3
      for n in s2 s3; do if grep -q "^\[bar\]" "/tmp/p/$n/c/config.toml"; then exit 1; fi; done
      printf "\n[bar]\nram_notice_percent = 1\ncpu_notice_percent = 1\ncpu_warning_percent = 1\ndisk_notice_percent = 1\ndisk_warning_percent = 1\ndisk_critical_percent = 1\n" >>/tmp/p/s2/c/config.toml
      printf "\n[bar]\ndisk_path = \"/tmp/p/missing\"\n" >>/tmp/p/s3/c/config.toml
      for pair in "s1:default" "s2:graded" "s3:missing-disk"; do
        n=${pair%%:*}; label=${pair#*:}
        sec_env "$n" timeout --foreground -k 0.2s 10s "$eon" config check --json >"$out/config-$n.json"
        sec_start "$n" "$eon" --dir "/tmp/p/$n/h" --no-anima
        sec_ready "$n" >"$out/$n-ready.json"
        timeout --foreground -k 0.2s 12s "$bench" proof-helper focus-pid "$(<"/tmp/p/$n/pid")" eon >"$out/focus-$n.json"
        timeout --foreground -k 0.2s 5s grim -t png "$out/base-$n.png"
        timeout --foreground -k 0.2s 15s "$bench" proof-helper capture-wait \
          "$out/7.4.1-chips-$label.png" "$out/base-$n.png" "$out/focus-$n.json" full-header 64 >"$out/capture-$n.json"
        sec_stop "$n"
      done
    ' bash "$CANDIDATE/bin/eon" "$BENCH/bin/eon-bench" "$BENCH/share/eon-bench/proof/lib.sh"
  ```
- **Pass & cleanup:** `outer-exit.txt` records `outer_exit=0`, `harness_exit=0`, `driver_exit=0`; `outputs.json` is retained as the `1280×800` scale-1 mode receipt; `eon config check --json` exits `0` under `set -e` and saves `config-s{1,2,3}.json` (`"valid":true`); per-root `base-$n.png` + `capture-wait ... full-header 64` waits boundedly (no `sleep`) for a `>= 64`-pixel header repaint (`capture-s{1,2,3}.json`), collecting sample frames for human inspection (an unrelated header repaint can satisfy 64 px, so the human reviewer verifies CPU/RAM/Disk chip presence on the PNGs; `s2:graded` lowers thresholds to `1%` to display notice/warning/critical styling while default 60/75/90% crossings on `s1:default` reflect host load). **Human (`7.4.1-chips-{default,graded,missing-disk}.png`):** bundled Nerd Font icons, aligned boxes, CPU/RAM/Disk chips present, yellow/orange/red dots with red outline only on critical (`graded`), and omitted missing disk (never `0%`). Checked `sec_stop` closes `s1`, `s2`, and `s3` cleanly.
