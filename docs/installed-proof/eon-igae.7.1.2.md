# `eon-igae.7.1.2` — `EON-C38` Host Registry Identity, Atomic Writes & Refusals

- **Contracts:** `EON-C38` (installed I1–I3 rows in `docs/REMOTE-WORKSPACES.md`, set-aside amendment, RC format-1 identity fixture from `eon-igae.7.5` item 9).
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` + secondary roots (`secondary-root-helper`, `/tmp/p/s1`, `/tmp/p/s2`). See [README.md](README.md).
- **Check statuses:** `7.1.2-I1` `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`); `7.1.2-I2`, `7.1.2-I3` `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`; fault-injecting tests cited from candidate `eon-test` per `EON-C38`); `7.1.2-RC` `needs-new-capability` (`quota-and-fault-fixtures`). **Human captures:** none (`0` PNGs).

## Checks

### `7.1.2-I1` — Duplicate names, rename preserving ID, offline registry & real restart survival
- **Status:** `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`).
- **Setup:** Fresh secondary root `s1` via `secondary-root-helper` (strict name pattern, fresh dir, real candidate PID, keeps `EON_BENCH_WINDOW` alive throughout).
- **Commands:** Record `swaymsg -t get_outputs > /tmp/p/out/outputs.json`; `eon session new --name dup --json` (`s2`, `s1-new-a.json`); `eon session new --name dup --json` (`s3`, `s1-new-b.json`); `eon session rename s3 renamed --json` (`s1-rename-b.json`); checked Stop + bounded `wait` on `s1`; `eon window ls --json` (`s1-win-offline.json`); offline `eon session registry --json` (`s1-reg-offline.json`); restart `$EON --dir "$HOME" --no-anima` on `s1`; wait for secondary readiness; `eon session --json` (`s1-after.json`); `eon session registry --json` (`s1-reg-after.json`); `eon session --window "$EON_BENCH_WINDOW" --json` (`primary-after.json`).
- **Readiness & pass:** Rust verifier asserts `schema_version == 1` on all replies, `s1-new-a`/`s1-new-b` create `s2`/`s3` both initially named `"dup"` with distinct `^ps-[0-9a-f]{48}$` IDs (`psA != psB`), `s1-rename-b` reports `session == "s3"`, `persistent_id == psB`, and `running.this.name == "renamed"`, `s1-win-offline` shows no live window, `s1-after` shows a live pane with a strictly newer `running.this.started_at` (proving a real supervisor restart), both `s1-reg-offline` and `s1-reg-after` contain `(psA, "dup")` and `(psB, "renamed")`, and `primary-after` confirms `EON_BENCH_WINDOW` stayed live.
- **Failure & cleanup:** Negative red checks reject wrong original name, wrong rename reply `session`/`persistent_id`/`name`, live window in `s1-win-offline`, non-advancing `started_at`, missing/reverted registration, and mismatched primary window. Stop secondary root `s1` cleanly (separate forced cleanup in trap without fixed `sleep`).

### `7.1.2-I2` — Concurrent mutations (full delta reconciliation) & fault-test citation
- **Status:** `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures` for Rust JSON set-delta verifier; fault cases stay in candidate `eon-test` per `EON-C38`).
- **Setup & commands:** Secondary root `s1`; snapshot `before_ids` from `eon session registry --json`; spawn 8 parallel `eon session new --name conc-$i --no-focus --json`; reap all 8; snapshot `after_ids`.
- **Pass:** At least 1 exits `0`; `after_ids \ before_ids` equals the exact set of returned `created_persistent_id` values (zero duplicates, zero unacknowledged partial records); every non-0 exits `1` with explicit registry error code. Cite candidate `eon-test` for `c38_creation_distinguishes_reservation_and_publication_failures`, `c38_rename_preserves_old_or_published_state_without_claiming_rollback`, `c38_process_exit_after_reservation_burns_the_sequence`, `c38_uncertain_creation_never_launches_or_replays`, `c38_pending_registry_io_services_inspection_and_stop_and_discards_late_creation`, and `lost_stop_response_still_finishes_the_supervisor`.
- **Failure & cleanup:** Real lock contention + cited fault-injecting tests. Stop secondary root `s1` cleanly.

### `7.1.2-I3` — Corrupt/unknown-format refusal, stale/ambiguous targets, set-aside & old-ID lookup
- **Status:** `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures` for Rust JSON `"format": 99` mutator & status/`set_aside` verifier).
- **Setup:** `s1` (record `old_ids` + SHA-256 of every file in `$XDG_STATE_HOME/eon/sessions/`); absent `s2`.
- **Commands:** (a) Valid `s1`: `eon session registry set-aside --json` -> `status == "valid"`. (b) Absent `s2`: `status == "absent"`. (c) Stale `ps-0000...0000` -> exit `3` (`unknown-session`); bare 48-hex -> exit `2`; ambiguous `name:dup` -> `eon session switch name:dup --json` exit `1` (`ambiguous-session`). (d) Corrupt `{bad` in `allocator.json` and unknown-format (valid allocator with only `"format": 99`): `eon session registry --json` & live `eon session new --json` exit `1` with every file's SHA-256 unchanged. (e) `eon session registry set-aside --json` -> exit `0`, `status == "set-aside"`, `set_aside` names the moved directory with exact pre-move SHA-256 bytes. (f) Live `s1`: `eon session new --name post-sa --json` returns a fresh ID not in `old_ids`, and `eon session registry "$old_id" --json` exits `3` (`unknown-session`) for every `old_id`.
- **Failure & cleanup:** Truncated JSON & `"format": 99`. Stop secondary root `s1` cleanly.

### `7.1.2-RC` — Format-1 identity & typed projection fixture (`eon-igae.7.5` item 9)
- **Status:** `needs-new-capability` (`quota-and-fault-fixtures`).
- **Setup & commands:** Temp `XDG_STATE_HOME` seeded with raw format-1 `allocator.json` + `<48hex>.json` (no `ps-` on disk); run `eon session registry --json` and `eon session registry ps-<48hex> --json`.
- **Pass & cleanup:** Disk bytes SHA-256 unchanged; JSON projects `persistent_id == "ps-<48hex>"`. Cite `c38_registry_queries_are_read_only_and_independent_of_windows` & `c38_typed_ids_round_trip_through_workspace_and_events`. Auto-cleaned with scratch.
