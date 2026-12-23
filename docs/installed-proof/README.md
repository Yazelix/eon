# Installed-Proof Matrices (`eon-igae.7`)

Runnable installed-proof matrices, capability classification, preflight gates, and the human visual checklist for the `eon-igae.7` beta re-proof batch on x86_64 Linux native Wayland.

## Running a Proof Driver

Build `.#default` and `.#bench` as out-links under a writable scratch directory `$WORK` outside the checkout, then resolve both to `/nix/store` paths before running (Bubblewrap masks `/home` and `/tmp`, so unresolved out-links under a checkout are invisible inside the namespace). The runnable packaged smoke invocation (`7.5.8-A (smoke)`) is:

```bash
WORK=$(mktemp -d -t eon-proof.XXXXXX)   # fresh per run so prior receipts stay intact
FROZEN_REV=$(git rev-parse HEAD)
nix build .#default .#bench --out-link "$WORK/pkg"
CANDIDATE=$(readlink -f "$WORK/pkg")
BENCH=$(readlink -f "$WORK/pkg-1")
"$BENCH/bin/eon-bench" installed \
  --eon "$CANDIDATE/bin/eon" \
  --scratch "$WORK/7.5.8-smoke-scratch" \
  --evidence "$WORK/7.5.8-smoke-evidence" \
  --timeout 120 \
  -- "$BENCH/share/eon-bench/proof/7.5.8-smoke.sh" "$FROZEN_REV" "$CANDIDATE/bin/eon"
```

Expected evidence in `$WORK/7.5.8-smoke-evidence/`: `meta.txt`, `transcript.txt`, `base-t1.png`, `7.5.8-smoke-t2.png`, and `outer-exit.txt` (`outer_exit=0`, `harness_exit=0`, `driver_exit=0`, `timed_out=false`, `interrupted=false`). Future drivers that test the user's configured shell pass `--configured-shell` before `--`; `7.5.8-smoke.sh` omits it because it waits on the harness default `EON-proof>` prompt.

- **Driver staging:** `DRIVER` must be an absolute path visible inside the namespace (`eon-bench installed` exits `2` on relative paths or invalid arguments). Packaged drivers live in `$BENCH/share/eon-bench/proof/` with Nix-pinned Bash shebangs (`7.5.8-smoke.sh`, `seat-smoke.sh`, `lib.sh`, `secondary-restart-smoke.sh`).
- **Evidence, mode observation & deadline:** `--evidence DIR` requires an existing parent directory, refuses preexisting or scratch-nested paths (exit `2`), moves only regular files (excluding `outer-exit.txt`) from `$SCRATCH/out` into `DIR` after the inner harness confirms driver reap, and writes `outer-exit.txt` (`outer_exit`, `harness_exit`, `driver_exit`, `timed_out`, `interrupted`, optional `error`) on every post-`DIR` path. `--timeout SECS` triggers cancellation (`cancel` -> `SIGHUP` -> scoped `Stop`, up to 60 s outer teardown grace) and exits `124`. Scratch is removed only after a fully green run with confirmed driver reap; any other outcome retains `$SCRATCH` as diagnostic evidence. Drivers run foreground tools with `timeout --foreground -k 0.2s`, trap `HUP` to exit `129` (completing any cleanup within the harness's 2 s HUP grace), and drivers that verify `1280×800` scale-1 output mode without a PNG capture save `swaymsg -t get_outputs -r > /tmp/p/out/outputs.json`.
- **Secondary private roots (`secondary-root-helper`, available):** Never stop `EON_BENCH_WINDOW` inside a driver. Destructive, restart, or custom-config checks source `$BENCH/share/eon-bench/proof/lib.sh` backed by `eon-bench proof-helper` (`secondary-init`, `secondary-check`, `secondary-ready [--configured-shell]`, `secondary-stop`, `secondary-wait-exit`, `secondary-id`, `check-restart`; registry fixtures `fx-harness`, `registry-seed`, `check-registry`): strict `^s[0-9][a-z0-9_-]{0,10}$` name grammar, atomic fresh `0700` dirs under `/tmp/p/` with per-run UUID token bound to the root and `r/` device/inode in `.sec-owned` (`sun_path <= 107 B`), Rust ancestor/non-symlink/canonical/dev-ino/token verification (`secondary-check`), direct `env ... "$eon" &` launch keeping one PID and stop counter in shell state (checked parent + process group before, during, and after readiness, plus primary-generation separation), multi-root checked `sec_stop` (`secondary-stop` verifies the ready receipt PID/start/generation != primary before running generation-scoped `window stop ID --generation GEN --json` and bounded exit polling before `wait`), and a separate EXIT trap (`sec_cleanup_all`, no-op on pass; 1 s best-effort generation-scoped Stop per verified surviving registered root on abort, zero `wait`, zero helper signals; `installed.rs` process-group KILL sweeps leftovers). Threat model: guards against bugs, stale state, symlinks, wrong or copied roots, and accidental primary-runtime mix-ups; does not guard against an active concurrent same-user process editing the run's private `0700` root mid-syscall.
- **Concurrency:** At most 3 parallel roots when `MemAvailable >= 8 GiB` (~450–700 MiB RSS each), each with distinct `--scratch` and `--evidence`.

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

## Virtual seat and clipboard

Inside the Linux installed driver, run `eon-bench proof-helper focus-pid "$EON_BENCH_PID" eon` before sending input. Use `eon-bench proof-helper seat` with one of these verbs.

| Verb | Action |
| --- | --- |
| `key CHORD...` | Tap lowercase letters, digits, or unshifted punctuation on a US layout. Named keys are `Escape`, `BackSpace`, `Tab`, `Return`, `space`, `F6`, `Up`, `Down`, `Left`, `Right`, and `XF86Paste`. Join modifiers `ctrl`, `shift`, `alt`, and `super` with `+`, as in `ctrl+shift+v`. The last chord stays down across nested verbs and can repeat if the hold outlasts the repeat delay. |
| `pointer STEP...` | Move to `X,Y` on the 1280×800 output, press or release the left button with `down` or `up`, `click`, or `scroll` up one step. A button left down stays held across nested verbs and releases on exit. |
| `ime PREEDIT COMMIT` | Hold the preedit across nested verbs, then commit text. Empty strings omit text for that phase. |
| `serve MIME FILE SENDS` | Own the regular selection until nested verbs succeed and the given number of requests complete. Prints `sends=N short=M` and signals a short transfer with exit `1`. |
| `clip-read [--primary] OUT [SUBSTR]` | Save `text/plain;charset=utf-8` selection bytes to OUT after the optional substring matches. |

Append `-- VERB ARGS` for each nested proof-helper call, such as `seat key x -- wait-pane "$EON_BENCH_WINDOW" "$EON_BENCH_PANE" xxxxxxxx`. Waiting for a selection match, requested send count, or IME activation returns `124` at its deadline. Run the packaged `seat-smoke.sh REV ARTIFACT` driver with `--timeout 240` to collect bounded red and green evidence.

## Check Status Labels

| Label | Meaning |
| --- | --- |
| `runnable-now` | End-to-end executable today with a complete verified oracle (`eon-bench installed` + `7.5.8-smoke.sh` / `secondary-restart-smoke.sh` / `seat-smoke.sh`, `lib.sh rc`/`i2`, `nix/no-helix-closure.nix`, or existing Rust `journey`). |
| `agent-run by hand` | Run by an agent directly from the matrix commands with the same evidence receipts as an automated row (desk-approved for pre-freeze rehearsal and the Dec 24–29 frozen candidate until post-beta automation lands). Any uncompletable subcheck is reported honestly, never passed silently. |
| `human` | Requires human judgment, listed with exact criteria, prerequisites, evidence to record, and minutes in [VISUAL-SITTING.md](VISUAL-SITTING.md). |
| `needs-new-capability` | Awaits a named harness/Rust capability routed by the lead to desk (`cli-json-verifiers`, `auth-off-readiness`, `gated-slot-fifo-fixture`, `quota-and-fault-fixtures` owned by `eon-e1zhe.8`, `schema-validator-and-compat-staging`, `at-spi-activation`, `presentation-timing-oracle`, `notification-service`). (`action-region-capture` in `a450f20e`, `seat-and-clipboard` in `eon-e1zhe.5`, `lib.sh rc`/`i2` in `eon-e1zhe.6`, and `secondary-root-helper` in `eon-e1zhe.7` are **available**.) |
| `out-of-epic` | Requires an external host, desktop, VM, or real application outside headless Sway (Preflight P2–P5). |

## Matrices (14 Open Children of `eon-igae.7`)

| Child | Scope | Runnable Now / Agent-Run | Visual / External / Capability Gates |
| --- | --- | --- | --- |
| [eon-igae.7.1.1](eon-igae.7.1.1.md) | Recovery, `--dir`, typography, quota, crash continuation, bar order | `7.1.1-A/B/D/E` (`agent-run by hand`), `C` capture setup | `human` (5 PNGs), live `codexbar` wrapper limit on `D` |
| [eon-igae.7.1.2](eon-igae.7.1.2.md) | `EON-C38` registry identity, atomicity, refusals, RC format-1 | `I1` (`secondary-restart-smoke.sh`, runnable now), `RC`/`I2` (`lib.sh`, runnable now), `I3` (`agent-run by hand`) | Fault tests cited from `eon-test` |
| [eon-igae.7.4.1](eon-igae.7.4.1.md) | Eon Bar, hints bar, header, quota pace, system chips | `7.4.1-B/C` (`agent-run by hand`), `D` (`lib.sh` + `capture-wait`) | `human` (10 PNGs + AT-SPI), `at-spi-activation`, `A` driver |
| [eon-igae.7.4.2](eon-igae.7.4.2.md) | Agent attention, `ORB-C15`, Agents sidebar, Attention inbox | `7.4.2-A` steps 1–4a, `B`, `C` (`agent-run by hand`) | `notification-service` (P6), `human` (5 PNGs + notify) |
| [eon-igae.7.5.1](eon-igae.7.5.1.md) | Close, detach, Quit, `VEN-C8` prompts, `VEN-C14` focus | `7.5.1-C` (`agent-run by hand`) | `presentation-timing-oracle`, `A/B/D` drivers, `human` (5 PNGs + guard) |
| [eon-igae.7.5.2](eon-igae.7.5.2.md) | Launch, composition, platform, `eonbase`, App ID, RC item 10 | `7.5.2-B` (closure + manifest), `C` (Wayland + no-X11), `A` (`agent-run by hand`) | `D` driver, `out-of-epic` (P5 desktop grouping) |
| [eon-igae.7.5.3](eon-igae.7.5.3.md) | Frame fidelity, links, history/selection, static Kitty images | `7.5.3-A` (`capture-wait`), `B`/`D` capture setup (`agent-run by hand`) | `C` driver, `human` (7 PNGs) |
| [eon-igae.7.5.4](eon-igae.7.5.4.md) | Semantic input, dead keys, native paste, OSC 52 | `7.5.4-A`, `C` (`agent-run by hand`), `B` rehearsed via `seat` | `human` (3 PNGs on `B`) |
| [eon-igae.7.5.5](eon-igae.7.5.5.md) | Shortcuts, overrides, input lock, picker, popups | `7.5.5-A`, `B` capture setup (`agent-run by hand`) | `human` (5 PNGs) |
| [eon-igae.7.5.6](eon-igae.7.5.6.md) | Managed shells (`full`+`no-helix`), client recovery, notices | `7.5.6-A`, `B` (`agent-run by hand`) | `C` driver, `human` (3 PNGs) |
| [eon-igae.7.5.7](eon-igae.7.5.7.md) | Generations, lifetime IDs, independent windows, `VEN-C23` | `7.5.7-A`, `B` (`agent-run by hand`) | `C` driver, `human` (1 opt PNG) |
| [eon-igae.7.5.8](eon-igae.7.5.8.md) | Typed tab/pane/popup/session CLI, RC item 9 tutor fixture | `7.5.8-A` (smoke + full), `B`, `C` (`agent-run by hand`, cites `journey tutor`) | — |
| [eon-igae.7.5.9](eon-igae.7.5.9.md) | Terminal read & send (`EON-C35`, `EON-C36`, `vlgu0`) | `7.5.9-A`, `B(a-f)`, `C (encoding)` (`agent-run by hand`) | `out-of-epic` (P3 real TUI) |
| [eon-igae.7.5.10](eon-igae.7.5.10.md) | `eon events`, `eon agent`, `eon agent slot`, `eon config schema` | `7.5.10-A`, `B (CLI)`, `C` (`agent-run by hand`) | `out-of-epic` (P2 systemd), `human` (`D` schema spot-check) |

## Check-by-Check Classification Ledger

| Matrix | Check | Status | Human (min) | Oracle / Missing Capability |
| --- | --- | --- | ---: | --- |
| `7.1.1` | `A`, `B` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt (incl. pending-picker readiness for `s2`) |
| `7.1.1` | `C` | `agent-run by hand` (capture setup) + `human` | 12 | `cli-json-verifiers` unbuilt, 3 PNGs |
| `7.1.1` | `D` | `agent-run by hand` | — | Until `eon-e1zhe.8` (live `codexbar` uncompletable on installed wrapper, Google + seeded stale run by hand) |
| `7.1.1` | `E` | `agent-run by hand` + `human` | 8 | Until `eon-e1zhe.8` (seeded Codex state), 2 PNGs |
| `7.1.2` | `I1` | **`runnable-now`** | — | `secondary-restart-smoke.sh` (`27` receipts incl. `outputs.json`, primary `session ls`, `ambiguous-session` refusals, live `session ls`, handle + `ps-` ID rename, real restart survival) |
| `7.1.2` | `I2` | **`runnable-now`** | — | `lib.sh i2` (`proof-helper check-registry i2`, 8 parallel creations, fault tests cited from candidate `eon-test`) |
| `7.1.2` | `I3` | `agent-run by hand` | — | Until `eon-e1zhe.8` (fault tests cited from candidate `eon-test`) |
| `7.1.2` | `RC` | **`runnable-now`** | — | `lib.sh rc` (`proof-helper registry-seed` + `check-registry rc`, offline format-1 store unchanged) |
| `7.4.1` | `A` | `needs-new-capability` + `human` | 15 | `seat-and-clipboard` available, awaiting driver + 3 PNGs |
| `7.4.1` | `A (AT-SPI)` | `needs-new-capability` / `human` | 10* | `at-spi-activation` (desk-routed human check on isolated AT-SPI seat) |
| `7.4.1` | `B`, `C` | `agent-run by hand` + `human` | 5 + 15 | Until `eon-e1zhe.8` (4 PNGs, `7.4.1-C` live Codex poll re-anchor uncompletable on installed wrapper) |
| `7.4.1` | `D` | `human` | 12 | Secondary-root captures via `lib.sh` + `focus-pid` + `capture-wait` (`full-header`), 3 PNGs |
| `7.4.2` | `A` | `agent-run by hand` (steps 1–4) / `human` | 10* | Steps 1–4a run by hand, step 4b `notification-service` (P6 / desk-routed human) |
| `7.4.2` | `B`, `C` | `agent-run by hand` + `human` | 12 + 12 | Until `eon-e1zhe.8` (`7.4.2-C` stale-target refusal partial on installed Venus, cites `chrome.rs:1404`), 5 PNGs |
| `7.5.1` | `A`, `D` | `needs-new-capability` + `human` | 12 + 5 | `seat-and-clipboard` available, awaiting driver + 4 PNGs |
| `7.5.1` | `B` | `needs-new-capability` + `human` | 5 + 10* | `presentation-timing-oracle` (qualitative desk-routed human + `chrome.rs:2116`), 1 PNG |
| `7.5.1` | `C` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt |
| `7.5.2` | `A` | `agent-run by hand` | — | Until `eon-e1zhe.8` |
| `7.5.2` | `B (no-helix closure)` | **`runnable-now`** | — | `nix build .#checks.x86_64-linux.no-helix-closure` + retained closure/source receipts + `eon-test` `EON-C2`/`C3` cites |
| `7.5.2` | `B (manifest JSON)` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt (`versions` vs `components/eon-v5.json` check) |
| `7.5.2` | `C (Wayland)` | **`runnable-now`** | — | `eon-bench journey --eon "$CANDIDATE/bin/eon" --case first-launch --out DIR` (`result.json`, PNGs, `sway-ipc.log`) |
| `7.5.2` | `C (no-X11)` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt (unset `WAYLAND_DISPLAY` & `WAYLAND_SOCKET`, `0 < rc < 124`, literal Venus diagnostic, empty `window ls` + process check) |
| `7.5.2` | `D` | `needs-new-capability` | — | `seat-and-clipboard` available, awaiting driver |
| `7.5.2` | `E` | `out-of-epic` | — | Preflight P5 (real Linux desktop grouping) |
| `7.5.3` | `A` | `human` | 8 | Primary capture via `grim` baseline + `capture-wait` + `outputs.json`, 1 PNG (steady block cursor) |
| `7.5.3` | `B` | `agent-run by hand` (capture setup) + `human` | 8 | Until `eon-e1zhe.8`, 2 PNGs |
| `7.5.3` | `C` | `needs-new-capability` + `human` | 12 | `seat-and-clipboard` available, awaiting driver + 3 PNGs |
| `7.5.3` | `D` | `agent-run by hand` (capture setup) + `human` | 8 | Until `eon-e1zhe.8`, 1 PNG |
| `7.5.4` | `A` | `agent-run by hand` | — | Until `eon-e1zhe.8` |
| `7.5.4` | `B` | `agent-run by hand` + `human` | 12 | Rehearsed via `seat` (`eon-e1zhe.3`), 3 PNGs |
| `7.5.4` | `C` | `agent-run by hand` | — | No human judgment needed |
| `7.5.5` | `A`, `B` | `agent-run by hand` (capture setup) + `human` | 10 + 12 | `cli-json-verifiers` unbuilt, 5 PNGs |
| `7.5.6` | `A`, `B` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt |
| `7.5.6` | `C` | `needs-new-capability` + `human` | 10 | `seat-and-clipboard` available, awaiting driver + 3 PNGs |
| `7.5.7` | `A`, `B` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt (`A`, two foreign defaults need 3rd distinct build), cross-build Reserved Stop (`B`) |
| `7.5.7` | `C` | `needs-new-capability` + `human` | 5 | `seat-and-clipboard` available, awaiting driver + 1 optional PNG |
| `7.5.8` | `A (smoke)` | **`runnable-now`** | — | `7.5.8-smoke.sh` (`wait-pane` + `capture-wait` on `7.5.8-smoke-t2.png`) |
| `7.5.8` | `A (full)`, `B`, `C` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt (`journey tutor` receipt is already runnable) |
| `7.5.9` | `A` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt |
| `7.5.9` | `B(a,b,c)` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt |
| `7.5.9` | `B(e)` | `agent-run by hand` | — | `auth-off-readiness` & `cli-json-verifiers` unbuilt (`terminal_access = "none"` refuses read/send) |
| `7.5.9` | `B(d,f)` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt |
| `7.5.9` | `C` | `agent-run by hand` / `out-of-epic` | — | Encoding `agent-run by hand` until `eon-e1zhe.8`, real TUI + Codex via Preflight P3 |
| `7.5.10` | `A` | `agent-run by hand` | — | `schema-validator-and-compat-staging` unbuilt |
| `7.5.10` | `B (CLI)` | `agent-run by hand` | — | `cli-json-verifiers` unbuilt |
| `7.5.10` | `B (run)` | `out-of-epic` | — | Preflight P2 (private systemd user manager) |
| `7.5.10` | `C` | `agent-run by hand` | — | `gated-slot-fifo-fixture` & `cli-json-verifiers` unbuilt |
| `7.5.10` | `D` | `needs-new-capability` / `human` | 5* | `schema-validator-and-compat-staging` (desk-routed human check + `eon-test` cite) |
| `15.3` | Fedora bundle | `out-of-epic` + `human` | 10 | Preflight P4, spare-slot Fedora Venus PNG |

*\*Desk-routed human checks (`5 + 10 + 10 + 10 = 35 min`) added to primary (`198 min`) + spare (`10 min`) = **`243 min` (4 h 03 m)** total in [VISUAL-SITTING.md](VISUAL-SITTING.md). `action-region-capture` (`a450f20e`), `seat-and-clipboard` (`eon-e1zhe.5`), `lib.sh rc`/`i2` (`eon-e1zhe.6`), and `secondary-root-helper` (`eon-e1zhe.7`) are **available**.*

## Cross-Reference: `eon-igae.15.3` (`EON-C5` & `EON-C6`, Closed `.7.3`)

`eon-igae.15.3` owns the published Nix-free Linux bundle proof on a fresh Fedora 44 VM (**Preflight P4**):
- Verifies the GitHub pre-release `immutable` flag, independently provisioned `allowed_signers`, `ssh-keygen -Y verify`, `sha256sum -c`, and `gh attestation verify FILE -R eonterm/eon --signer-workflow eonterm/eon/.github/workflows/release.yml --source-digest FULL_RELEASE_SHA` (inspecting certificate identity and subject digest) on each of the four workflow-attested files: the bundle archive `eon-VERSION-x86_64-linux.tar.zst`, the source companion `eon-VERSION-x86_64-linux-sources.tar.zst`, `eon-install-x86_64-linux` and `SHA256SUMS`. The maintainer adds `SHA256SUMS.sig` after the workflow, so it has no attestation and is verified with `ssh-keygen -Y verify` only. The proof also records the HTTPS archive URL the installer accepts (`installer/src/main.rs:363`) and covers tampered-asset rejection before install.
- Exercises `eon-install install`, `rollback`, `remove`, and selector inspection (`$PREFIX/current` + `env -i "$PREFIX/bin/eon" versions`, preserving live work and RC item 9 selector isolation; cites `eon-bench journey --case update-direct` and `installer/src/tests.rs` where exact).
- Runs `lm9p.3` terminal checks (`NoNewPrivs`, `id`, `sudo -n true`), adds conditional `lm9p.4` Orbit steps if Orbit changed since `2e4a914`, records `EON-C6` Nix-vs-bundle graph/lock parity (+ Nix-only `no-helix` omission), captures 1 Fedora Venus PNG for the spare slot in [VISUAL-SITTING.md](VISUAL-SITTING.md), and preserves the VM for `eon-igae.15.5`.

## Preflight List (External Environments & Pre-Freeze Gates)

| # | Gate / Environment | Owning Child | Accountable Owner | If Unavailable |
| --- | --- | --- | --- | --- |
| **P2** | Disposable Linux host with working private systemd user manager (`docs/DEVELOPMENT.md:27-64`) for `EON-C40` `eon agent run` receipts | `eon-igae.7.5.10` (`7.5.10-B`) | Release lead | Narrow `EON-C40` `run`-receipt claim (needs approval; lead routes it). |
| **P3** | Controlled real legacy/Kitty TUI + pending Codex question (`eon-pane-send-key-vlgu0`, [`EON-C36`](../CONTRACTS.md#eon-c36--sending-input-to-a-terminal-from-the-cli) Open proof, "Named keys") | `eon-igae.7.5.9` (`7.5.9-C`) | Release lead | Synthetic encoding only; narrowing `EON-C36` needs approval (lead routes it). |
| **P4** | Fresh Nix-free Fedora 44 VM + published candidate pre-release | `eon-igae.15.3` (blocks `.7`) | Release lead | Blocks `EON-C5`/`EON-C6` proof records; Fedora PNG uses spare sitting slot. |
| **P5** | Real Linux desktop (GNOME/KDE/COSMIC) for RC item 10 desktop-launcher grouping (`eon.desktop` `StartupWMClass=eon`, fixed in `eon-a6d19`, matching `app_id=eon`) | `eon-igae.7.5.2` (`7.5.2-E`) | Release lead | Confirm launcher grouping on GNOME/KDE/COSMIC or narrow RC item 10 (needs approval, lead routes it). |
| **P6** | Working private `org.freedesktop.Notifications` service (e.g. Nix `mako`) or exact reusable landing receipt (`eon-2kvr.2`) | `eon-igae.7.4.2` (`7.4.2-A`) | Release lead | Human isolated check in [VISUAL-SITTING.md](VISUAL-SITTING.md) or narrow `EON-C31` (needs approval; lead routes it). |

## Measured Rehearsal Timings

Measured in `eon-e1zhe.3` on x86_64 Linux inside headless Sway + Lavapipe (`eon-bench installed`, serial execution, warm Nix store) against rehearsed artifact revision `447122b8cab796e8e54504050378f1d1f9712501` (`default` `g1-a9763789`, `prev_eon` `g1-cfef722a`, `eonw 52`). Wall times exclude one-time driver debugging retries and reflect software rendering on this host (expect lower frame cost on GPU hardware and higher build time on a cold Nix cache).

| Phase | Runs | Scope | Measured Wall |
| --- | ---: | --- | ---: |
| Phase 0 — Nix artifact builds | 4 builds | `default` + `no-helix` + `eonbase` (`8.7 s`), `bench` (`39.9 s`), `no-helix-closure` (`8.3 s`), `prev_eon` store reuse (`0.0 s`) | `56.9 s` |
| Phase 1 — Shipped baselines | 6 | `7.5.8-A` smoke (`5.8 s`), `7.1.2-I1` restart (`6.8 s`), `RC` (`2.9 s`), `I2` (`5.8 s`), `seat-smoke.sh` (`97.0 s`), `7.5.2-C` first-launch (`5.6 s`) | `123.8 s` |
| Phase 2 — Core hard routes | 6 | `7.5.4-B` clipboard RTL (`6.9 s`), `7.4.1-D` 3-root visual sequence (`14.6 s`), `7.5.3-A` capture (`3.5 s`), failing driver (`2.9 s`), failed copy handoff (`3.0 s`), outer timeout (`25.2 s`) | `56.0 s` |
| Phase 3 — Rename persistence | 1 | `7.1.2-I1` rename + duplicate-name refusal across real `.7` restart (`agent-run by hand`) | `6.9 s` |
| Phase 4 — Agent-run Group 1 | 19 | `7.1.1-A/B`, `7.5.1-C`, `7.5.2-B/C`, `7.5.6-A/B`, `7.5.7-A`, `7.5.8-A/B/C`, `7.5.9-A/B`, `7.5.10-A/B(CLI)/C` (18 full pass, `7.5.7-A` two-foreign-defaults partial) | `127.1 s` |
| Phase 5 — Agent-run Group 2 | 11 | `7.1.2-I3`, `7.5.2-A`, `7.5.9-C`, `7.1.1-D/E`, `7.4.1-B/C`, `7.4.2-B/C`, `7.5.4-A`, `7.5.3-D` (8 full pass, 3 partial: `7.1.1-D`/`7.4.1-C` live `codexbar`, `7.4.2-C` stale-target refusal) | `116.2 s` |
| Phase 6 — Agent-run Group 3 | 7 | `7.5.4-C`, `7.5.7-B`, `7.4.2-A` steps 1–4a (step 4b P6 partial), capture setup for `7.1.1-C`, `7.5.3-B`, `7.5.5-A/B` | `81.8 s` |
| **Total (Phases 0–6)** | **50 runs** | **Full pre-freeze installed rehearsal (45 pass, 5 partial, Phases 1–6 = `511.7 s` / `8.5 min`)** | **`568.6 s` (`9.5 min`)** |

Partial or uncompletable subchecks (`7.5.7-A` two-foreign-defaults ambiguity needing a third distinct build, `7.1.1-D` and `7.4.1-C` live `codexbar` collection blocked by `flake.nix:1316` `--set EON_CODEXBAR`, `7.4.2-C` stale-target rejected-jump notice prevented by live snapshot refresh in `venus/src/application.rs:2328`, and `7.4.2-A` step 4b notification delivery routed via Preflight P6) are recorded as `partial` rather than passed silently. Human visual sitting time remains `243 min` in [VISUAL-SITTING.md](VISUAL-SITTING.md).
