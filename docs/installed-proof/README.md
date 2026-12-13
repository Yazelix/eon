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

## Index

- [`eon-igae.7.5.8.md`](eon-igae.7.5.8.md) — Typed tab, pane, popup and session CLI (`EON-C10`, `EON-C33`, tutor progress).
- Remaining 13 open `eon-igae.7` child matrices and `VISUAL-SITTING.md` are planned in `eon-e1zhe.2`.
- `eon-igae.15.3` (`EON-C5`/`EON-C6` fresh-host release proof) stays with its release owner and is referenced here once published.
