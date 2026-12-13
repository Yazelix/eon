# `eon-igae.7.5.8` — Typed Tab, Pane, Popup & Session CLI

- **Contracts:** [`EON-C10`](../CONTRACTS.md#eon-c10--typed-workspace-control), [`EON-C33`](../CONTRACTS.md#eon-c33--several-sessions-in-one-window), Tutor CLI.
- **Mode:** Automated (`AUTO`). [`7.5.8-smoke.sh`](../../eon/tools/eon-bench/proof/7.5.8-smoke.sh) expects the harness default `EON-proof>` prompt (not `--configured-shell`).

## `7.5.8-smoke` — Full Harness Loop (Implemented in `eon-e1zhe.1`)

1. **Setup:** `eon-bench installed --evidence DIR --timeout 120` (`1280×800` scale 1, Lavapipe) with `$EON_BENCH_WINDOW` and `$EON_BENCH_PANE` ready.
2. **Commands** (`timeout --foreground -k 0.2s 10s` per `eon`/`grim` call):
   - `eon session --window "$EON_BENCH_WINDOW" --json`, then `grim -t png /tmp/p/out/base-t1.png`
   - `eon tab create --window "$EON_BENCH_WINDOW" --dir "$HOME" --no-focus --json`, then `eon tab switch t2 --window "$EON_BENCH_WINDOW" --json`
   - `eon focus t1 --window "$EON_BENCH_WINDOW" --json` (scoped refusal)
   - `eon-bench proof-helper wait-pane "$EON_BENCH_WINDOW" p2 'EON-proof>'`
   - `eon pane send p2 --window "$EON_BENCH_WINDOW" --enter --json -- "printf '\033[48;2;255;0;255m%60s\033[0m\n' '' '' '' '' '' ''"`
   - `eon-bench proof-helper capture-wait /tmp/p/out/7.5.8-smoke-t2.png /tmp/p/out/base-t1.png`
3. **Readiness / wait:** Harness split-nonce readiness for `p1`, then `proof-helper wait-pane` polls `eon pane read p2 --json` under one 10 s deadline (`min(5 s, remaining)` per call, rejecting late replies). `capture-wait` enforces one 10 s deadline across baseline decode, `grim`, `magick`, and acceptance.
4. **Output predicate:** `tab create --no-focus` emits `"created":{"tab":"t2","pane":"p2"}` while `"active_tab":"t1"` and `t1`'s `"selected_pane"` stays `$EON_BENCH_PANE`. `tab switch t2` sets `"active_tab":"t2"` with `"selected_pane":"p2"`. `focus t1` exits `2` naming `eon tab switch t1`. `capture-wait` confirms `1280×800` baseline and frame and emits JSON with `new_marker_pixels >= 64` (magenta pixels absent from baseline) and `non_background_share > 0.002`. `outer-exit.txt` records `outer_exit=0`, `harness_exit=0`, `driver_exit=0`, `timed_out=false`, and `interrupted=false`.
5. **Failure injection:** Scoped refusal `eon focus t1 --json` (exit `2`) runs inside `7.5.8-smoke.sh`. Separate one-line harness injections pass `-- /bin/sh -c 'mkdir -p /tmp/p/out; echo ok >/tmp/p/out/exit3.txt; exit 3'` (true exit `3`), `--timeout 8 -- /bin/sh -c 'trap "exit 129" HUP; timeout --foreground -k 0.2s 60s sleep 60'` (timeout `124`), `-- /bin/sh -c 'mkdir -p /tmp/p/out; grim -t png /tmp/p/out/b.png && "$0" proof-helper capture-wait /tmp/p/out/f.png /tmp/p/out/b.png' "$BENCH/bin/eon-bench"` (missing-sentinel red), preexisting/missing-parent `--evidence` (exit `2`), and `SIGINT` to the harness mid-`7.5.8-smoke.sh` (exit `1`, `interrupted=true`).
6. **Cleanup & human eyes:** Inner harness stops the private window, then outer harness moves regular files from `$SCRATCH/out` into `--evidence DIR`, removes `$SCRATCH`, and writes `outer-exit.txt`. No human eyes needed.

## Planned `.7.5.8` Matrix Rows (`eon-e1zhe.2`)

- **`7.5.8-A` (planned):** Inside- and outside-Eon `pane create --tab`, `popup show --tab` (unchanged active tab/session/focus, duplicate `unavailable` refusal), `focus uN`, directional focus, unknown tab/pane exit `3`.
- **`7.5.8-B` (planned, `EON-C33`):** `session new/switch/ls/rename/close`, stale typed ID `s2` next to session named `"s2"` exiting `3` (`unknown-session`), `name:s2` selecting `s3`, ambiguous `name:` exit `1`.
- **`7.5.8-C` (planned, RC item 9 tutor fixture):** `eon tutor list/1/next/--reset --json`, `0600`/`0700` state modes, corrupt/`version: 2` preservation, `eon tutor check --json` exit `2`, and `eon-bench journey --case tutor`.
