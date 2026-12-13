# `eon-igae.7.1.1` — Recovery, Directory, Typography, Quota, Crash Continuation & Bar Order

- **Contracts / features:** `EON-C15`, `EON-C17`, `EON-C19`+`VEN-C19`, `EON-C27`, `EON-C8` (selected-Orbit crash continuation & rejected-action notice), retained bar order (demoted `VEN-C29`; recorded here and in `venus/docs/PRESENTATION.md#eon-bar`, cited by [eon-igae.7.4.1](eon-igae.7.4.1.md)).
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` + secondary roots (`$BENCH/share/eon-bench/proof/lib.sh`, `/tmp/p/s1`, `/tmp/p/s2`). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.1.1-A/B` `agent-run by hand`, `7.1.1-C` `agent-run by hand` (capture setup) + `human` (`12 min`), `7.1.1-D` `agent-run by hand`, `7.1.1-E` `agent-run by hand` + `human` (`8 min`).

## Checks

### `7.1.1-A` — `EON-C17` explicit `--dir` & directory pair
- **Status:** `agent-run by hand` (`cli-json-verifiers` unbuilt, incl. pending-picker readiness for `s2`).
- **Setup:** Secondary root `s1` (`/tmp/p/dirA`, `/tmp/p/dirB`, `$EON --dir /tmp/p/dirA --no-anima`) and `s2` (bare `$EON --no-anima`, credit [eon-igae.7.5.5](eon-igae.7.5.5.md) for shared chooser).
- **Commands:** `eon session --json`, `eon tab create --json` (`t2`), `eon tab directory t2 --json -- /tmp/p/dirB`, send `pwd` to `t2`'s pane and `eon pane read`.
- **Readiness & pass:** Secondary readiness on `s1`, pending-picker readiness (`t1.pending == true`, live `u1`) on `s2`, poll `t2.pending == true -> false` + split-nonce `pwd`. Pass: `t1.directory == /tmp/p/dirA` (never pending), `t2.directory == /tmp/p/dirB`, `pwd == /tmp/p/dirB`, `s2` starts pending with picker popup `u1`.
- **Failure & cleanup:** `eon tab directory t2 --json -- /tmp/p/nope` exits `1` leaving `t2` unchanged. Stop secondary roots `s1` and `s2` cleanly.

### `7.1.1-B` — `EON-C15` recovery & `EON-C8` Orbit crash isolation
- **Status:** `agent-run by hand` (`cli-json-verifiers` unbuilt).
- **Setup:** Secondary root `s1` with `p1`, `p2` exporting `EON_SURVIVE=p1`/`p2`.
- **Commands:** `SIGKILL` `p1`'s Orbit PID; verify `p2` outputs `p2`; create `p3`; `SIGKILL` `s1`'s supervisor PID; relaunch `$EON --dir "$HOME" --no-anima` on `s1`; `eon session --json` + `eon pane read`.
- **Readiness & pass:** Poll `eon session --json` until `p1` pruned (`<= 10 s`); after relaunch poll adopted synthetic tab (`2` live terminals with `ID > 1048576`). Pass: `p1` crash leaves `p2` intact; relaunch adopts `p2`/`p3` with `EON_SURVIVE` intact and `t1.directory == "$HOME"`.
- **Failure & cleanup:** Cite candidate `eon-test` (`discovery_fails_closed_on_a_management_v10_record`, `old_management_host_is_refused_before_handoff`). Stop secondary root `s1` cleanly.

### `7.1.1-C` — `EON-C19`+`VEN-C19` typography, grid, fallback & reopen
- **Status:** `agent-run by hand` (capture setup) + `human` (`12 min`, 3 PNGs).
- **Setup:** Secondary root `s1` (packaged monospace `font_family="DejaVu Sans Mono"`, `font_size=18`, `line_height=1.25`, `columns=100`, `rows=30`, `ui_font_family="Open Sans"`).
- **Commands:** Focus `s1`; record `rows`/`columns`; capture `7.1.1-typo-open.png`; detach (`Alt+Shift+D`), verify Venus gone, `eon window attach`, capture `7.1.1-typo-reopen.png`; set `font_size=14`, `eon window reload $W --json`, capture `7.1.1-typo-reload.png`.
- **Readiness & pass:** Secondary readiness, `reload.accepted == true`, `rows`/`columns` increase on same `terminal` ID. **Human:** legible fonts, denser grid, no clipping.
- **Failure & cleanup:** `s2` with `ui_font_family="NoSuchFont999"` starts cleanly with stderr diagnostic; `font_size=2` refused by `eon config check --json`. Stop secondary roots `s1` and `s2` cleanly.

### `7.1.1-D` — `EON-C27` quota collection, Google `agy`, retry & retention
- **Status:** `agent-run by hand` (until `eon-e1zhe.8`, live `codexbar` injection uncompletable on the installed wrapper due to `flake.nix:1316` `--set EON_CODEXBAR`).
- **Setup:** Success root `s1` (fresh Google quota via fake `agy` on absolute `PATH` with `--version -> 9.9.9`, `agy-usage-1.5.17.json` rebased relative to `now`, rounding `0.29`/`0.57`/`0.299`/`0.09999999999999999`), and failure root `s2` (seeded `0600` retained `{claude,google}.json` with `observed_at = now - 3700` & `>= 1` unexpired window `resets_at = now + 3600`, due schedule `next_at <= now_ms`, failing `agy` error envelope, live `codexbar` injection uncompletable through the installed wrapper due to `flake.nix:1316` `--set EON_CODEXBAR`).
- **Commands & readiness:** Poll `eon session --json` (`<= 15 s`) and read `{claude,google}.schedule` in `s2`.
- **Pass:** `s1` shows `*_quota.state == "fresh"`, Google floors `29`/`57`/`29`/`9`, `agy 9.9.9` admitted; `s2` shows `stale`, `reason == "provider_error"`, `failures == 1`, `failure_sec * 1000 + 300_000 <= next_at <= (failure_sec + 1) * 1000 + 360_000`. Cite `quota.rs:2350`, `google_collection_tests.rs:507`, `bar.rs:847`; keep Google account-class/plan-tier gap distinct.
- **Failure & cleanup:** Valid error envelopes + zero-turn Google report. Stop secondary roots `s1` and `s2` cleanly.

### `7.1.1-E` — `EON-C8` rejected-action notice & retained `VEN-C29` bar order
- **Status:** `agent-run by hand` (until `eon-e1zhe.8`) + `human` (`8 min`, 2 PNGs).
- **Setup:** `s1` with `[bar] widgets = ["ram","cpu","disk","codex_quota_5h","clock","version"]` and seeded `0600` `$XDG_STATE_HOME/eon/quota/codex.json` (`flake.nix:1316` hard-sets `EON_CODEXBAR` on the installed wrapper).
- **Commands & readiness:** Wait CPU (`>= 2.5 s`) & `codex_quota.state == "fresh"`; send `Alt+G` on empty queue -> `7.1.1-bar-order-notice.png`; verify persistence across 2 s poll; `eon tab create --dir "$HOME" --json` -> `7.1.1-notice-retired.png`.
- **Pass & cleanup:** Notice persists across unchanged poll, clears on `tab create`, typing still reaches `p1`. **Human:** exact order, clock bottom-left, read-only version bottom-right. Stop secondary root `s1` cleanly.
