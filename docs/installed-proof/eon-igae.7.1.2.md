# `eon-igae.7.1.2` — `EON-C38` Host Registry Identity, Atomic Writes & Refusals

- **Contracts:** `EON-C38` (installed I1–I3 rows in `docs/REMOTE-WORKSPACES.md`, set-aside amendment, RC format-1 identity fixture from `eon-igae.7.5` item 9).
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` + secondary roots (`$BENCH/share/eon-bench/proof/lib.sh`, `/tmp/p/s1`, `/tmp/p/s2`). See [README.md](README.md).
- **Check statuses:** `7.1.2-I1` **`runnable-now`** (`$BENCH/share/eon-bench/proof/secondary-restart-smoke.sh`); `7.1.2-I2`, `7.1.2-I3` `needs-new-capability` (`quota-and-fault-fixtures`; fault-injecting tests cited from candidate `eon-test` per `EON-C38`); `7.1.2-RC` `needs-new-capability` (`quota-and-fault-fixtures`). **Human captures:** none (`0` PNGs).

## Checks

### `7.1.2-I1` — Duplicate names, offline registry & real restart survival (rename proof tracked in `eon-e1zhe.9`)
- **Status:** **`runnable-now`** for duplicate names, offline registry & real restart survival (`$BENCH/share/eon-bench/proof/secondary-restart-smoke.sh` + `eon-bench proof-helper check-restart`); rename-preserving-ID & live rename uniqueness move to `eon-e1zhe.9`.
- **Setup & command:** Resolve `$CANDIDATE`, `$BENCH`, `$FROZEN_REV`, and `$WORK` per [README.md](README.md), then run with fresh per-run paths:
  ```bash
  RUN=$(mktemp -d "$WORK/7.1.2-i1.XXXXXX")
  "$BENCH/bin/eon-bench" installed \
    --eon "$CANDIDATE/bin/eon" \
    --scratch "$RUN/scratch" \
    --evidence "$RUN/evidence" \
    --timeout 300 \
    -- "$BENCH/share/eon-bench/proof/secondary-restart-smoke.sh" "$FROZEN_REV" "$CANDIDATE/bin/eon"
  ```
- **Readiness & pass:** `outer-exit.txt` records `outer_exit=0`, `harness_exit=0`, `driver_exit=0`, `timed_out=false`, `interrupted=false`. Inside the driver, `secondary-init` creates a fresh `0700` `/tmp/p/s1` with a per-run UUID token bound to the root and `r/` device/inode in `.sec-owned`; `secondary-check` verifies non-symlink ancestors, `root`, `r`/`c`/`s`/`h`, `.sec-owned`, and metadata files (`pid`/`eon`/`start`/`ready`/`eon.log`), canonical containment under `/tmp/p`, non-primary runtime device/inode, and exact marker match; `secondary-ready` verifies `EON_RUNTIME_DIR == /tmp/p/s1/r`, supervisor parent + process group == driver PID (before, during, and after split-nonce readiness), and secondary generation != primary generation (`s1-ready-{1,2}.json`, `ready`); `sec_stop` passes one shell-held PID and stop counter to `secondary-stop`, which re-verifies ownership and ready-receipt identity (`pid`, `start`, `generation != primary`), runs generation-scoped `window stop ID --generation GEN --json` (`s1-stop-{1,2}.json`), waits boundedly (`s1-exit-{1,2}.txt`, failing closed on stale start ticks or unreadable `/proc`), and checks `wait` (`wait_status=0`). `check-restart` verifies all 14 artifacts: `outputs.json` (`1280×800` scale 1), `primary-before.json` vs `primary-after.json` (same `window` and non-empty `generation`, live pane), `s1-ready-2` advancing `generation`, `started_at` (Unix ms), and `proc_start` (ticks) over `s1-ready-1` with neither matching primary, both `s1-stop-{1,2}` and `s1-exit-{1,2}`, empty `s1-win-offline.json`, `s1-new-{a,b}` creating `s2`/`s3` with distinct `ps-<48hex>` IDs (`pa != pb`) and null `registration_error`, and both `s1-reg-offline` and `s1-reg-after` preserving `(pa, "dup")` and `(pb, "dup")`.
- **Failure & cleanup:** Unit tests and live reds reject `.`/`..`/absolute/preexisting roots, symlinked ancestors/root/subdir/marker/metadata aliases, forged or copied ownership markers, startup `setsid` pgrp escape, stale start ticks or unreadable `/proc` before `wait`, skipped restarts, missing/mismatched/non-zero exit receipts, live `s1-win-offline`, malformed or duplicate creation IDs, missing registry entries or bad schema version, restarted or dead primary, and wrong output scale. Checked final `sec_stop s1` runs before `check-restart`, leaving `sec_cleanup_all` a no-op on pass.

### `7.1.2-I2` — Concurrent mutations (full delta reconciliation) & fault-test citation
- **Status:** `needs-new-capability` (`quota-and-fault-fixtures` for Rust JSON set-delta verifier; fault cases stay in candidate `eon-test` per `EON-C38`).
- **Setup & commands:** Secondary root `s1`; snapshot `before_ids` from `eon session registry --json`; spawn 8 parallel `eon session new --name conc-$i --no-focus --json`; reap all 8; snapshot `after_ids`.
- **Pass:** At least 1 exits `0`; `after_ids \ before_ids` equals the exact set of returned `created_persistent_id` values (zero duplicates, zero unacknowledged partial records); every non-0 exits `1` with explicit registry error code. Cite candidate `eon-test` for `c38_creation_distinguishes_reservation_and_publication_failures`, `c38_rename_preserves_old_or_published_state_without_claiming_rollback`, `c38_process_exit_after_reservation_burns_the_sequence`, `c38_uncertain_creation_never_launches_or_replays`, `c38_pending_registry_io_services_inspection_and_stop_and_discards_late_creation`, and `lost_stop_response_still_finishes_the_supervisor`.
- **Failure & cleanup:** Real lock contention + cited fault-injecting tests. Stop secondary root `s1` cleanly.

### `7.1.2-I3` — Corrupt/unknown-format refusal, stale/ambiguous targets, set-aside & old-ID lookup
- **Status:** `needs-new-capability` (`quota-and-fault-fixtures` for Rust JSON `"format": 99` mutator & status/`set_aside` verifier).
- **Setup:** `s1` (record `old_ids` + SHA-256 of every file in `$XDG_STATE_HOME/eon/sessions/`); absent `s2`.
- **Commands:** (a) Valid `s1`: `eon session registry set-aside --json` -> `status == "valid"`. (b) Absent `s2`: `status == "absent"`. (c) Stale `ps-0000...0000` -> exit `3` (`unknown-session`); bare 48-hex -> exit `2`; ambiguous `name:dup` -> `eon session switch name:dup --json` exit `1` (`ambiguous-session`). (d) Corrupt `{bad` in `allocator.json` and unknown-format (valid allocator with only `"format": 99`): `eon session registry --json` & live `eon session new --json` exit `1` with every file's SHA-256 unchanged. (e) `eon session registry set-aside --json` -> exit `0`, `status == "set-aside"`, `set_aside` names the moved directory with exact pre-move SHA-256 bytes. (f) Live `s1`: `eon session new --name post-sa --json` returns a fresh ID not in `old_ids`, and `eon session registry "$old_id" --json` exits `3` (`unknown-session`) for every `old_id`.
- **Failure & cleanup:** Truncated JSON & `"format": 99`. Stop secondary root `s1` cleanly.

### `7.1.2-RC` — Format-1 identity & typed projection fixture (`eon-igae.7.5` item 9)
- **Status:** `needs-new-capability` (`quota-and-fault-fixtures`).
- **Setup & commands:** Temp `XDG_STATE_HOME` seeded with raw format-1 `allocator.json` + `<48hex>.json` (no `ps-` on disk); run `eon session registry --json` and `eon session registry ps-<48hex> --json`.
- **Pass & cleanup:** Disk bytes SHA-256 unchanged; JSON projects `persistent_id == "ps-<48hex>"`. Cite `c38_registry_queries_are_read_only_and_independent_of_windows` & `c38_typed_ids_round_trip_through_workspace_and_events`. Auto-cleaned with scratch.
