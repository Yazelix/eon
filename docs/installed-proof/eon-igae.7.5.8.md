# `eon-igae.7.5.8` — Typed Tab, Pane, Popup & Session CLI + Tutor Progress Fixture

- **Contracts:** [`EON-C10`](../CONTRACTS.md#eon-c10--typed-workspace-control), [`EON-C33`](../CONTRACTS.md#eon-c33--several-sessions-in-one-window), Tutor CLI ([`EON-C10`, "Tutor CLI and progress"](../CONTRACTS.md#tutor-cli-and-progress), RC item 9).
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window `EON_BENCH_WINDOW`, `EON_BENCH_PANE`). [`7.5.8-smoke.sh`](../../eon/tools/eon-bench/proof/7.5.8-smoke.sh) expects the harness default `EON-proof>` prompt (not `--configured-shell`). See [README.md](README.md).
- **Check statuses:** `7.5.8-A (smoke)` **`runnable-now`** (`$BENCH/share/eon-bench/proof/7.5.8-smoke.sh`), `7.5.8-A (full)`, `7.5.8-B`, `7.5.8-C` `agent-run by hand` (`cli-json-verifiers` unbuilt, `eon-bench journey --case tutor` receipt is already runnable).

## Checks

### `7.5.8-A (smoke)` — Full Harness Loop (Implemented in `eon-e1zhe.1`)
- **Status:** **`runnable-now`** via `$BENCH/share/eon-bench/proof/7.5.8-smoke.sh`.
- **Commands:** (`timeout --foreground -k 0.2s 10s` per `eon`/`grim` call): `eon session --window "$EON_BENCH_WINDOW" --json`, `grim -t png /tmp/p/out/base-t1.png`, `eon tab create --window "$EON_BENCH_WINDOW" --dir "$HOME" --no-focus --json`, `eon tab switch t2 --window "$EON_BENCH_WINDOW" --json`, `eon focus t1 --window "$EON_BENCH_WINDOW" --json`, `eon-bench proof-helper wait-pane "$EON_BENCH_WINDOW" p2 'EON-proof>'`, `eon pane send p2 --window "$EON_BENCH_WINDOW" --enter --json -- "printf '\033[48;2;255;0;255m%60s\033[0m\n' '' '' '' '' '' ''"`, `eon-bench proof-helper capture-wait /tmp/p/out/7.5.8-smoke-t2.png /tmp/p/out/base-t1.png`.
- **Readiness & pass:** Harness split-nonce readiness for `p1`, `wait-pane` 10 s deadline (`min(5 s, remaining)` per call), `capture-wait` 10 s deadline confirming `1280×800`, `new_marker_pixels >= 64`, `non_background_share > 0.002`; `tab create --no-focus` keeps `t1`/`p1` active, `tab switch t2` activates `t2`/`p2`, `focus t1` exits `2` naming `eon tab switch t1`, `outer-exit.txt` records `outer_exit=0`, `harness_exit=0`, `driver_exit=0`, `timed_out=false`, `interrupted=false`.
- **Failure injection:** Scoped `focus t1` refusal (`2`); one-liners for `-- /bin/sh -c 'mkdir -p /tmp/p/out; echo ok >/tmp/p/out/exit3.txt; exit 3'` (`3`), `--timeout 8 -- /bin/sh -c 'trap "exit 129" HUP; timeout --foreground -k 0.2s 60s sleep 60'` (`124`), `-- /bin/sh -c 'mkdir -p /tmp/p/out; grim -t png /tmp/p/out/b.png && "$0" proof-helper capture-wait /tmp/p/out/f.png /tmp/p/out/b.png' "$BENCH/bin/eon-bench"` (`1`), preexisting/missing-parent `--evidence` (`2`), and mid-run `SIGINT` (`1`, `interrupted=true`). No human eyes needed.

### `7.5.8-A (full)` — Inside-pane CLI, background-tab targeting & exact popup focus
- **Status:** `agent-run by hand` (`cli-json-verifiers` unbuilt).
- **Commands:** Run outside and inside `p1`: `eon pane create --tab t2 --no-focus --json` (`p3`); `eon popup show git --tab t2 --json` (`u1`, inside a temp git repo); verify shown session, `active_tab == "t1"`, focus unchanged; `eon tab switch t2 --json`; `eon focus "$u1" --json` (same `terminal` ID); `eon focus left --json` / `eon focus "$p3" --json`.
- **Pass, failure & cleanup:** `schema_version == 1`; duplicate `popup show git --tab t2` exits `1` (`unavailable`, naming `u1` & `eon focus u1`); `tab switch bad` exits `2`; `tab switch t999` / `focus p999` exits `3`. Close `t2`.

### `7.5.8-B` — `EON-C33` multi-session & stale typed ID vs same-spelled name
- **Status:** `agent-run by hand` (`cli-json-verifiers` unbuilt).
- **Commands:** `eon session new --name alpha --no-focus --json` (`s2`); `switch "$s2"`; `ls`; `rename "$s2" renamed`; `close "$s2"`; create `s3` named `"s2"`; run `eon session switch s2 --json`, then `eon session switch name:s2 --json`.
- **Pass, failure & cleanup:** `switch s2` exits `3` (`unknown-session`), does not select `s3`, leaves active session unchanged; `switch name:s2` selects `s3`; ambiguous `name:dup` exits `1` (`ambiguous-session`). Cite `typed_session_targets_never_fall_back_to_names`. Close `s3`.

### `7.5.8-C` — RC item 9 tutor progress fixture
- **Status:** `agent-run by hand` (`cli-json-verifiers` unbuilt, `eon-bench journey --case tutor` receipt at `1280×800` & `1728×1117` is already runnable).
- **Commands:** Fresh `XDG_STATE_HOME`: `eon tutor list --json` (does not create `tutor-v1.json`); `eon tutor 1 --json`; `eon tutor next --json`; verify `0600`/`0700` modes; `eon tutor --reset --json`; write corrupt JSON & `version: 2` -> `eon tutor 1 --json` refuses with SHA-256 unchanged; `eon tutor check --json` exits `2` with `error.message`.
- **Pass & cleanup:** `schema_version == 1`, `catalog_version == 1`, `check_available == false`. Auto-cleaned with scratch.
