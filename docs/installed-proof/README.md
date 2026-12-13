# Installed-Proof Matrices (`eon-igae.7`)

Runnable installed-proof matrices under isolated Linux headless Sway (`eon-bench installed`). Build `.#default` and `.#bench` as out-links, then resolve both to `/nix/store` paths before running (Bubblewrap masks `/home` and `/tmp`, so unresolved out-links under a checkout are invisible inside the namespace):

```bash
nix build .#default .#bench --out-link "$WORK/pkg"
CANDIDATE=$(readlink -f "$WORK/pkg")
BENCH=$(readlink -f "$WORK/pkg-1")
"$BENCH/bin/eon-bench" installed \
  --eon "$CANDIDATE/bin/eon" --scratch "$SCRATCH/7.5.8" \
  --evidence "$EVIDENCE/7.5.8" --timeout 120 -- \
  "$BENCH/share/eon-bench/proof/7.5.8-smoke.sh" "$FROZEN_REV" "$CANDIDATE/bin/eon"
```

- **Driver staging:** `DRIVER` must be an absolute path visible inside the namespace (`eon-bench installed` exits `2` on relative paths or invalid arguments). Packaged drivers live in `$BENCH/share/eon-bench/proof/` with Nix-pinned Bash shebangs.
- **Evidence & deadline:** `--evidence DIR` requires an existing parent directory, refuses preexisting or scratch-nested paths (exit `2`), moves only regular files from `$SCRATCH/out` into `DIR` after the private window stops and before scratch teardown, and writes `outer-exit.txt` (`outer_exit`, `harness_exit`, `driver_exit`, `timed_out`, `interrupted`, optional `error`) on every post-`DIR` path. `--timeout SECS` triggers cancellation (`cancel` -> `SIGHUP` -> scoped `Stop`, up to 60 s teardown grace) and exits `124`.
- **Keep harness Eon alive:** Never stop `EON_BENCH_WINDOW` inside a driver. Drivers run foreground tools with `timeout --foreground -k 0.2s` and trap `HUP` so group `SIGHUP` ends active tools and exits `129` within the 2 s grace window. Pre-driver or evidence-collection failures retain `$SCRATCH` for diagnostics.

## Region captures

Inside the installed driver, resolve the window and save its focus receipt before acquiring the baseline.
Use the harness's `EON_BENCH_PID` for the primary window and the private launch PID for a secondary window.

```bash
eon-bench proof-helper focus-pid "$PID" eon > "$OUT/focus.json"
eon-bench proof-helper capture-wait "$OUT/header.png" "$OUT/before.png" "$OUT/focus.json" full-header 64 > "$OUT/header-pixels.json"
```

Use `eonbase` as the app ID when selecting that client. For a full-size Eon capture, enable fullscreen on the focused private window with `swaymsg fullscreen enable` and refresh its focus receipt. The `full-` prefix requires 1280×800 content geometry before the capture starts. After a move, resize or reattach, get a new receipt and baseline. For the narrow-window check, use an unprefixed region and trigger fresh fixture paint after the resize and new baseline.

Available regions are `header`, `body`, `sidebar`, `center`, `bottom`, `notice-top`, and `notice-bottom`. The sidebar band requires room for the sidebar and the adjacent content in the default layout.
The threshold counts changed pixels. Append `RRGGBB TOL` to count only newly matching pixels within the inclusive per-channel tolerance. Save stdout as a flat JSON file alongside the baseline and full PNG. If the helper fails, the JSON holds the last measured counts, or `null` if no sample completed. Exit `0` means the predicate passed, `124` means the capture wait reached its deadline, and `1` reports a setup or tool error.
For change-only evidence, configure `[bar] widgets` to omit the clock and any polling telemetry unrelated to the action. A change marks capture readiness for visual review.

## Index

- [`eon-igae.7.5.8.md`](eon-igae.7.5.8.md) — Typed tab, pane, popup and session CLI (`EON-C10`, `EON-C33`, tutor progress).
- Remaining 13 open `eon-igae.7` child matrices and `VISUAL-SITTING.md` are planned in `eon-e1zhe.2`.
- `eon-igae.15.3` (`EON-C5`/`EON-C6` fresh-host release proof) stays with its release owner and is referenced here once published.
