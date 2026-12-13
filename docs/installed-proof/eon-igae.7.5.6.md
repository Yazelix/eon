# `eon-igae.7.5.6` — Managed Shells (`full` + `no-helix`), Client Recovery & Failure Notices

- **Contracts:** `EON-C9`, `VEN-C3`, `VEN-C4`. Cites [eon-igae.7.5.2](eon-igae.7.5.2.md) (`7.5.2-B`) and `nix/managed-command-checks.nix` for `no-helix` closure/receipt evidence.
- **Artifacts & root:** `$CANDIDATE` (`.#default`) + `$NO_HELIX` (`.#no-helix`) via `eon-bench installed --configured-shell` + secondary roots `s1`/`s2` (`secondary-root-helper`, with configured-shell readiness support). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.6-A` `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`, `cli-json-verifiers`); `7.5.6-B` `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`); `7.5.6-C` `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`10 min`, 3 PNGs).

## Checks

### `7.5.6-A` — `EON-C9` managed `eon-nu`/`eon-bash`, `clip copy` & `no-helix`
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`, `cli-json-verifiers`).
- **Setup:** Primary run with `--configured-shell` (Nushell) + polluted ambient `CLAUDECODE=1`, `CODEX_CI=1`, `NVIM=/tmp/x`; `s1` with `[shell] command = "eon-bash"`; `s2` launching `$NO_HELIX/bin/eon` (first unset `VISUAL`/`EDITOR`, then `EDITOR=/bin/true`).
- **Commands:** In `eon-nu`: verify stripped ambient vars, `which eon hx`, `'CLIP_NU_OK' | clip copy` verified via clipboard reader, `clc`/`clp`. In `eon-bash`: verify stripped vars & `eon`/`hx`. In `no-helix`: confirm `hx`/`eon-hx` absent from Eon bin; `eon edit /tmp/p/f.txt --json` refuses without `VISUAL`/`EDITOR`, succeeds with `EDITOR=/bin/true`.
- **Pass & cleanup:** Polluted vars stripped, `clip copy == "CLIP_NU_OK"`, `no-helix` refusal names `[editor] command`. Stop secondary roots `s1` and `s2` cleanly.

### `7.5.6-B` — `VEN-C3` client crash survival & reattach
- **Status:** `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`; `eon-bench journey --case tutor` already proves tutor layout reattach).
- **Setup & commands:** `s1` with 2 panes exporting `ALIVE_TOKEN=v3_ok`. `SIGKILL` `s1`'s Venus PID; poll `eon window ls --json` for `state == "live"` with `venus == null`; run `eon window attach "$W"`; verify `printf '%s\n' "$ALIVE_TOKEN"` -> `v3_ok`.
- **Pass & failure:** Orbit & shell survive Venus `SIGKILL`; reattach restores layout & env. Failure: standalone `eonbase` second attach `Busy` stays terminal. Stop secondary root `s1` cleanly.

### `7.5.6-C` — `VEN-C4` bounded failure notices & recoverable input-encoding failure
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`) + `human` (`10 min`, 3 PNGs).
- **Setup & commands:** `s1` quiet routine open -> `7.5.6-quiet.png`. Attach virtual IME (`zwp_input_method_v2`), wait `Echo::active()`, send 4097-byte commit `"x".repeat(4097)` (`venus/src/input.rs:924`) -> `7.5.6-ime-notice.png`; send `'AFTER_IME_OK'` via virtual keyboard and verify `eon pane read` receives `AFTER_IME_OK` on the same live attachment; also test `\u{0007}` commit. Trigger lost-transport notice in `s2` (`SIGKILL` `s2` supervisor while Venus open or standalone `eonbase` busy) -> `7.5.6-bounded-notice.png`.
- **Pass & cleanup:** Recoverable `"Venus could not encode input: ..."` leaves attachment usable; quiet workspace has zero startup notice. **Human:** quiet workspace, legible bounded notices, intact grid. Stop secondary roots `s1` and `s2` cleanly.
