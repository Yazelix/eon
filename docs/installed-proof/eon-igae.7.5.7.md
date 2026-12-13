# `eon-igae.7.5.7` — Generations, Lifetime IDs & Independent Windows

- **Contracts:** `EON-C11`, `EON-C23`, `VEN-C23`. Shares Reserved Stop evidence with [eon-igae.7.5.1](eon-igae.7.5.1.md).
- **Artifact & root:** `$CANDIDATE/bin/eon` (plus optional `$PREV_EON/bin/eon`, EONW `>= 37`, supplied as an input to the future secondary-root driver) via `eon-bench installed` + secondary roots `s1`..`s3` (`secondary-root-helper`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.7-A` `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`); `7.5.7-B` `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`); `7.5.7-C` `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`5 min`, 1 optional PNG).

## Checks

### `7.5.7-A` — `EON-C11`+`EON-C23` lifetime IDs, `created_build`/`active_build`, `w-default` & prefixes
- **Status:** `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`).
- **Setup & commands:** `s1` (`W1` `w-g1-<32hex>`): `eon window ls --json`; `eon window new --dir "$HOME" --no-anima` (`W2` `w-<8hex>`); target `W2` via 4-hex prefix (`eon session --window "${W2:0:6}" --json`); target `w-default`; detach + `eon window attach "$W2"`; `eon window stop "$W2" --json`; `eon window stop all --json` (on `s1`).
- **Pass:** `W1` matches `^w-g1-[0-9a-f]{32}$`, `short_id == "w-default"`, `default == true`, non-empty `created_build`/`active_build`; `W2` matches `^w-[0-9a-f]{8}$`; `stop` returns `schema_version == 1`.
- **Failure & cleanup:** Short `w-ab` -> exit `2`; missing `w-deadbeef` -> exit `3` (`unknown-window`); colliding prefix -> exit `3` (`ambiguous-window-id`); 2 default lifetimes -> exit `1` (`ambiguous-window`, candidate names, no action); overlong runtime dir -> exit `1`. Stop secondary root `s1` cleanly.

### `7.5.7-B` — `EON-C11` cross-build `active_build` & Reserved Stop
- **Status:** `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`; else cite candidate `eon-test` `workspace_control.rs:1214,19363-20958`).
- **Setup & commands:** `s1` with both `$PREV_EON` and `$CANDIDATE` live: `eon window ls --json` (distinct `active_build`), bare launch selects active build, `eon window stop previous --json` stops only older build via 49-byte Reserved Stop.
- **Pass, failure & cleanup:** Older build stopped, current build untouched; share receipt with `7.5.1-D`. Cite `typed_id_cutover_refuses_live_legacy_and_delegates_dead_attach`. Stop secondary root `s1` cleanly.

### `7.5.7-C` — `VEN-C23` `Alt+Shift+N` shortcut, override & failure notice
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`5 min`, 1 optional PNG).
- **Setup & commands:** `s1`: `Alt+Shift+N` -> `window ls` count `== 2`; open `Alt+/` and press `Alt+Shift+N` -> bypass spawns `W3`. `s2` with `[popups.user-nw] keybinding = "Alt+Shift+N"`: opens popup instead. `s3` with `EON_NEW_WINDOW_EXECUTABLE=/tmp/p/missing`: `Alt+Shift+N` -> optional `7.5.7-nw-failure.png` & verify `p1` remains usable.
- **Pass & cleanup:** Shortcut, Shortcuts-open bypass, override, and failure notice all hold. Stop secondary roots `s1`, `s2`, and `s3` cleanly.
