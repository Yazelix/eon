# `eon-igae.7.5.9` — Terminal Read & Send (`EON-C35`, `EON-C36` & `eon-pane-send-key-vlgu0`)

- **Contracts:** `EON-C35`, `EON-C36` (partially proved; `eon-pane-send-key-vlgu0` owns the real-TUI & pending Codex question).
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window + secondary root `s1` via `secondary-root-helper`). See [README.md](README.md).
- **Check statuses:** `7.5.9-A` `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`); `7.5.9-B(a,b,c)` `needs-new-capability` (`cli-json-verifiers`); `7.5.9-B(e)` `needs-new-capability` (`secondary-root-helper`, `auth-off-readiness`, `cli-json-verifiers`); `7.5.9-B(d,f)` `needs-new-capability` (`seat-and-clipboard`, `cli-json-verifiers`); `7.5.9-C (encoding)` `needs-new-capability` (`quota-and-fault-fixtures`); `7.5.9-C (real TUI)` `out-of-epic` (**Preflight P3**). **Human captures:** `0` PNGs.

## Checks

### `7.5.9-A` — `EON-C35` `pane read`, `pane history`, `--edit` & popup targets
- **Status:** `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`).
- **Setup:** `s1` with primary-screen `[popups.user-primary]` (`printf 'POPUP_PRIMARY_OK\n'; sleep 60`) and a temp git repo for `git` popup (`alternate` screen); `p1` prints 300 lines `HIST-001`..`HIST-300`; hidden session `s2` (`p2`).
- **Commands:** `eon pane read` on `p1`, `p2`, `u_primary`, `u_git`; `eon pane history p1 --json`; `eon pane history p1 --edit --json`.
- **Pass & failure:** `read`: `schema_version == 1`, `lossy == true`, `screen == "primary"` (`p1`/`p2`/`u_primary`) and `"alternate"` (`u_git`); `history`: `omitted_lines == 0`, `cut_bytes == 0`, `HIST-001`..`HIST-300`; `history --edit`: ONLY `schema_version == 1`, target identity, and `scrollback.{popup,terminal}` (no `lossy`/`screen`/`text`). Failure: `history "$p2" --edit` exits `1` (`not-active`); disabled scrollback & `p999` exit `3`. Stop secondary root `s1` cleanly.

### `7.5.9-B(a,b,c)` — `EON-C36` text, `--stdin`, `--enter`, `focused` & exit-`2` refusals
- **Status:** `needs-new-capability` (`cli-json-verifiers`).
- **Commands:** (a) `pane send p1 --enter --json -- "printf '%s%s\n' 'SEND_' 'TEXT_OK'"`; (b) no trailing `\n`: `printf '%s' "printf '%s%s\n' 'SEND_' 'STDIN_OK'" | eon pane send p1 --stdin --enter --json` (`bytes == 34`, `enter == true`, computed line `SEND_STDIN_OK`); (c) `pane send focused --enter --json -- "printf '%s%s\n' 'SEND_' 'FOCUSED_OK'"`.
- **Pass & failure:** `schema_version == 1`, `bytes`, `bracketed`, `enter`, `keys == 0`, `delivery_uncertain == false`. Refusals: `$'bad\x1btext'` (`invalid-text`), piped stdin without `--stdin` (`unread-stdin`), `>64 KiB` (`input-too-large`) all exit `2`. Cite `typed_id_cutover_refuses_live_legacy_and_delegates_dead_attach` & `workspace_control.rs:25777`.

### `7.5.9-B(e)` — `EON-C36` `terminal_access = "none"` authorization refusal
- **Status:** `needs-new-capability` (`secondary-root-helper`, `auth-off-readiness`, `cli-json-verifiers`).
- **Readiness constraint:** Under `[agents] terminal_access = "none"`, `docs/CONTRACTS.md:7270` refuses every `pane read` and `pane send`, so standard pane-probe readiness cannot pass. Use an independent fixture-side readiness sentinel written once the launched shell starts `cat >> /tmp/p/s1/recv.log` (with bounded timeout and last-observation diagnostics).
- **Commands, pass & cleanup:** Run `eon pane send p1 --force --json -- 'NOPE'` -> exit `1`, refusal envelope `terminal-access-off` (`delivery_uncertain == false`, omits `bytes`), and `/tmp/p/s1/recv.log` remains `0` bytes. Stop secondary root `s1` cleanly.

### `7.5.9-B(d,f)` — `EON-C36` `terminal-unfocused` (`Alt+/`) & `person-typing` (`exit 5`)
- **Status:** `needs-new-capability` (`seat-and-clipboard`, `cli-json-verifiers`).
- **Commands & pass:** (d) Open `Alt+/`, `eon pane send focused --json -- 'x'` -> exit `1`, `terminal-unfocused` (`delivery_uncertain == false`, omits `bytes`), target-side byte log stays `0` bytes. (f) Virtual key tap into `p1` immediately followed by `eon pane send p1 --json -- 'GUARD'` -> exit `5`, `person-typing` (`delivery_uncertain == false`, omits `bytes`, `0` bytes of `GUARD`); `--force` succeeds.

### `7.5.9-C` — `EON-C36` repeatable `--key` (synthetic encoding + Preflight P3 real TUI)
- **Status:** Encoding: `needs-new-capability` (`quota-and-fault-fixtures`); real TUI & pending Codex question: `out-of-epic` (**Preflight P3**).
- **Procedure:** In raw-mode legacy and Kitty (`\x1b[>1u`/`\x1b[>11u`) decoder, send `--key shift+left`, `--key down --key enter`, `--key escape`, `--key ctrl+c` (`keys == 1`/`2`, `delivery_uncertain == false`); `--key bogus`, 65 `--key`s, mixing `--key` + `TEXT` exit `2`. Schedule real legacy/Kitty TUI + pending Codex prompt via Preflight P3 (or narrow with approval; lead routes it).
