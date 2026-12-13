# `eon-igae.7.5.3` — Frame Fidelity, Hyperlinks, History/Selection & Static Kitty Images

- **Contracts:** `VEN-C1`, `VEN-C5`, `VEN-C7`, `VEN-C31`+`ORB-C16`. (Native paste and OSC 52 are in [eon-igae.7.5.4](eon-igae.7.5.4.md).)
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window `t2` for `A`/`C`/`D`, secondary root `s1` via `secondary-root-helper` for `B`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.3-A` `human` (`8 min`, captured via `eon-bench installed` + `eon-bench proof-helper` for steady-block cursor; `action-region-capture` landed in `a450f20e` is available for named-region / RGB checks); `7.5.3-B` `needs-new-capability` + `human` (`8 min`); `7.5.3-C` `needs-new-capability` + `human` (`12 min`); `7.5.3-D` `needs-new-capability` + `human` (`8 min`).

## Checks

### `7.5.3-A` — `VEN-C1` frame fidelity, steady-block cursor & wide cells
- **Status:** `human` (`8 min`, 1 PNG; runnable capture command today via `eon-bench installed` + `eon-bench proof-helper`; `action-region-capture` landed in `a450f20e` is available for named-region / RGB checks, while bar/underline cursor shapes would require separate captures).
- **Setup & commands:** Resolve `$CANDIDATE`, `$BENCH`, and `$WORK` per [README.md](README.md), then allocate a fresh per-run directory so repeated captures never collide:
  ```bash
  RUN=$(mktemp -d "$WORK/7.5.3-a.XXXXXX")
  "$BENCH/bin/eon-bench" installed \
    --eon "$CANDIDATE/bin/eon" \
    --scratch "$RUN/scratch" \
    --evidence "$RUN/evidence" \
    --timeout 120 \
    -- /bin/sh -eu -c '
      trap "exit 129" HUP
      bench=$1; w=$EON_BENCH_WINDOW; out=/tmp/p/out; mkdir -p "$out"
      run() { timeout --foreground -k 0.2s 10s "$@"; }
      run swaymsg -t get_outputs >"$out/outputs.json"
      run eon tab create --window "$w" --dir "$HOME" --json >"$out/tab-create.json"
      timeout --foreground -k 0.2s 12s "$bench" proof-helper wait-pane "$w" p2 "EON-proof>"
      run grim -t png "$out/7.5.3-base.png"
      run eon pane send p2 --window "$w" --enter --json -- \
        "printf '\''\\033[40m0\\033[41m1\\033[42m2\\033[43m3\\033[44m4\\033[45m5\\033[46m6\\033[47m7\\033[100m8\\033[101m9\\033[102mA\\033[103mB\\033[104mC\\033[105mD\\033[106mE\\033[107mF\\033[0m\\n\\033[1mB\\033[0m \\033[3mI\\033[0m \\033[4mU\\033[0m 界🚀\\n\\033[48;2;255;0;255m%80s\\033[0m\\n\\033[48;2;255;0;255m%80s\\033[0m\\n\\033[48;2;255;0;255m%80s\\033[0m\\n\\033[48;2;255;0;255m%80s\\033[0m\\n\\033[2 q%s%s\\n'\'' '\'''\'' '\'''\'' '\'''\'' '\'''\'' '\''FRAME_'\'' '\''READY'\''" \
        >"$out/pane-send.json"
      timeout --foreground -k 0.2s 12s "$bench" proof-helper wait-pane "$w" p2 "FRAME_READY"
      timeout --foreground -k 0.2s 15s "$bench" proof-helper capture-wait \
        "$out/7.5.3-frame-cursor.png" "$out/7.5.3-base.png" >"$out/capture-verdict.json"
    ' sh "$BENCH/bin/eon-bench"
  ```
- **Pass & cleanup:** `outer-exit.txt` records `outer_exit=0`, `harness_exit=0`, `driver_exit=0`; `outputs.json` records `1280×800` scale 1; `capture-verdict.json` records `new_marker_pixels >= 64` and `non_background_share > 0.002` (split `'FRAME_' 'READY'` prevents echoed command text from satisfying `wait-pane`). **Human (`7.5.3-frame-cursor.png`):** crisp 16-colour ANSI & 24-bit RGB magenta blocks, bold/italic/underline styles, CJK/emoji (`界🚀`) wide-cell alignment, and visible steady-block cursor (`\033[2 q`) edge. (Proving bar `\033[6 q` and underline `\033[4 q` requires separate captures `7.5.3-cursor-{bar,underline}.png`.) Outer harness tears down the private window and scratch on green exit.

### `7.5.3-B` — `VEN-C5` OSC 8, plain URLs & loopback `localhost:PORT` via fake `gio`
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`, `quota-and-fault-fixtures`) + `human` (`8 min`, 2 PNGs).
- **Setup:** Secondary root `s1` with fake `gio` on `PATH` logging `$@` to `gio.log` (exit `0`), `detect_local_hosts = true`.
- **Commands:** Focus `s1`; print OSC 8 `https://example.test/osc8`, plain `https://example.test/plain.`, `localhost:8080/health`, `127.0.0.1:3000`; hover -> `7.5.3-link-hover.png`; `Ctrl+click` each; hover plain & `Ctrl+Shift+C` -> read regular clipboard. Switch fake `gio` to exit `1`, `Ctrl+click` -> `7.5.3-link-error.png`.
- **Readiness, pass & failure:** Poll `gio.log` (`<= 5 s`) and clipboard. Pass: `gio.log` records exact 4 `open -- <URI>` calls (trailing `.` trimmed, loopback prefixed `http://`); clipboard == `https://example.test/plain`; failing/missing `gio` shows persistent error notice. **Human:** underline/hover feedback and failure notice.
- **Cleanup:** Stop secondary root `s1` cleanly.

### `7.5.3-C` — `VEN-C7` scrollback pill, click ladder, drag autoscroll & copy/primary
- **Status:** `needs-new-capability` (`seat-and-clipboard`) + `human` (`12 min`, 3 PNGs).
- **Setup & commands:** Primary window (`t2`). Print 250 lines `LINE-001`..`LINE-250` (`word_alpha foo.bar`); scroll up 5 steps -> `7.5.3-scrollback-pill.png`; double-click `word_alpha`, triple-click `foo.bar`, drag past bottom edge (downward autoscroll) -> `7.5.3-selection.png`; read regular and primary clipboards; click `↓ N rows` pill -> `7.5.3-returned-live.png`.
- **Pass & cleanup:** Both clipboards match selected text; pill returns viewport to live (`LINE-250` visible). **Human:** pill, selection highlight, autoscroll, live bottom. Close `t2`.

### `7.5.3-D` — `VEN-C31`+`ORB-C16` static Kitty images (direct & `U+10EEEE` placeholder)
- **Status:** `needs-new-capability` (`quota-and-fault-fixtures`) + `human` (`8 min`, 1 PNG).
- **Setup & commands:** Primary window (`t2`). Rust Kitty emitter (adapted from `orbit/tests/real_pty/kitty.rs:32-171`) transmits 30×40 RGB direct image (`a=T,f=24`) and RGBA `U+10EEEE` placeholder image with sentinels `IMG_DIRECT_OK` / `IMG_PLACEHOLDER_OK` plus boundary placement; capture `7.5.3-kitty-images.png`.
- **Pass & failure:** RGB colour block inside image bounds, zero bleed outside pane card. Failure: freed/unknown placement ID renders missing-image marker without crash. **Human:** direct & placeholder images crisp, below text, clipped cleanly.
- **Cleanup:** Emit `\x1b_Ga=d,d=A\x1b\\`, close `t2`.
