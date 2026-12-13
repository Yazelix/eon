# `eon-igae.7.5.2` — Launch, Composition, Platform, `eonbase` & App Identity

- **Contracts:** `EON-C1`..`EON-C4`, `EON-C7`+`VEN-C16`, `EON-C12`, `EON-C16`+`VEN-C17`, RC item 10. (`EON-C5`/`EON-C6` live in `eon-igae.15.3`; see [README.md](README.md).)
- **Artifacts & root:** Resolve at one `candidate_rev` in a fresh `$WORK` using out-links distinct from `README.md`'s `$WORK/pkg`:
  ```bash
  WORK=$(mktemp -d -t eon-proof-752.XXXXXX)
  nix build .#default .#no-helix .#eonbase --out-link "$WORK/art"
  nix build .#bench --out-link "$WORK/bench"
  CANDIDATE=$(readlink -f "$WORK/art")
  NO_HELIX=$(readlink -f "$WORK/art-1")
  EONBASE=$(readlink -f "$WORK/art-2")
  BENCH=$(readlink -f "$WORK/bench")
  ```
  Primary + secondary root `s1` (`secondary-root-helper`).
- **Check statuses:** `7.5.2-A` `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`); `7.5.2-B (no-helix closure)` **`runnable-now`**; `7.5.2-B (manifest JSON)` `needs-new-capability` (`cli-json-verifiers`); `7.5.2-C (Wayland)` **`runnable-now`**; `7.5.2-C (no-X11)` `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`); `7.5.2-D` `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`); `7.5.2-E` `out-of-epic` (**Preflight P5**). **New captures:** `0` PNGs (reuses `journey first-launch`).

## Checks

### `7.5.2-A` — `EON-C1` `eon doctor` & `eon report` redaction
- **Status:** `needs-new-capability` (`secondary-root-helper`, `quota-and-fault-fixtures`).
- **Setup:** Secondary root `s1` with fake `agy` (`--version -> 2.4.1`) on absolute `PATH`, `[bar] widgets` including Google quota, `MY_SECRET_TOKEN=supersecretvalue123456`, `USER=proofuser`.
- **Commands:** Snapshot directory tree before/after `eon doctor`, `eon doctor --json`, and `eon report`; repeat `eon doctor --json` without `agy`.
- **Pass:** `doctor --json` exits `0`, `schema_version == 1`, all 8 `checks[]` entries, zero `status == "FAIL"`, `id == "gpu"` has `status == "WARN"`, `id == "quota"` names `"2.4.1"` with `status == "PASS"` (or `"WARN"` without `agy`); `report` exits `0`, redacts `$HOME`/`proofuser`/`supersecretvalue123456`, zero filesystem writes, zero network (`--unshare-net`).
- **Failure & cleanup:** `eon doctor --bogus --json` exits `2` JSON on stdout; broken `config.toml` sets `id == "config"` to `"FAIL"` and exits `1`. Clean `s1`.

### `7.5.2-B` — `EON-C2`/`C3`/`C4` `no-helix` closure receipt & manifest/ownership evidence
- **Status:** `7.5.2-B (no-helix closure)` **`runnable-now`** via `nix/no-helix-closure.nix`; `7.5.2-B (manifest JSON)` automated `versions`-vs-`components/eon-v5.json` comparison is `needs-new-capability` (`cli-json-verifiers`).
- **Commands:**
  ```bash
  mkdir -p "$WORK/ev-7.5.2-B"
  nix build .#checks.x86_64-linux.no-helix-closure --out-link "$WORK/ev-7.5.2-B/no-helix-closure"
  cp "$CANDIDATE/share/eon-source-receipt.json" "$WORK/ev-7.5.2-B/default-source-receipt.json"
  cp "$NO_HELIX/share/eon-source-receipt.json" "$WORK/ev-7.5.2-B/no-helix-source-receipt.json"
  "$CANDIDATE/bin/eon" versions > "$WORK/ev-7.5.2-B/default-versions.txt"
  EON_HX=/tmp/fake "$NO_HELIX/bin/eon" versions > "$WORK/ev-7.5.2-B/no-helix-versions.txt"
  ```
- **Pass & citations:** `no-helix-closure` (`$WORK/ev-7.5.2-B/no-helix-closure`) proves zero Helix store paths, absent `hx`/`eon-hx`/Helix license, `EON_HX` ignored, and `no-helix-source-receipt.json` `.attribute == "packages.x86_64-linux.no-helix"`. Cite exact candidate `eon-test` runs for `EON-C3` opaque-input assembly (`runtime/crates/eon-runtime/src/generation.rs`: `current_generation_consumes_supplied_assembly` and `generation_identity_is_stable_bounded_and_namespaced`) and `EON-C2` ownership (`orbit-governance`, `eon-manifest`); note `compat-v0-2-0` proves `EON-C37`, not `EON-C2`/`C3`. The saved `default-versions.txt` and `no-helix-versions.txt` dumps are retained as evidence-only; automated `versions`-vs-`components/eon-v5.json` verification awaits `cli-json-verifiers`.

### `7.5.2-C` — `EON-C7`+`VEN-C16` native Wayland & no-X11 refusal
- **Status:** `7.5.2-C (Wayland)` **`runnable-now`**; `7.5.2-C (no-X11)` `needs-new-capability` (`secondary-root-helper`, `cli-json-verifiers`).
- **Wayland (`runnable-now`):** Run `"$BENCH/bin/eon-bench" journey --eon "$CANDIDATE/bin/eon" --case first-launch --out "$WORK/ev-first-launch"` (native Wayland, `xwayland disable`, exits `0`). Retain `result.json` (Wayland `app_id`, source revision, cleanup result), `capture-picker.png`, `capture-pane.png`, and `sway-ipc.log` (observed `1280×800` output mode and scale).
- **No-X11 refusal (`needs-new-capability`):** In isolated secondary root `s1`, run `timeout --foreground -k 0.2s 10s env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET DISPLAY=:99 "$CANDIDATE/bin/eon" --dir "$HOME" --no-anima > /tmp/p/out/no-x11.out 2> /tmp/p/out/no-x11.err` recording exit code `rc`. Pass requires a normal refusal exit `0 < rc < 124` (rejecting both `0`, `timeout` `124`, and `SIGKILL` `137` hangs), stderr containing the literal Venus diagnostic `eon-venus needs a native Wayland display (X11 is not supported)` (`venus/src/lib.rs:23`), a successful `eon window ls --json > /tmp/p/out/no-x11-win.json` (`exit 0`, `"windows":[]`) in `s1`, a scoped process check confirming zero surviving candidate processes for `s1`'s runtime root, and retained `no-x11.{out,err,rc}` + `no-x11-win.json` receipts. Stop `s1` cleanly.

### `7.5.2-D` — `EON-C12` installed `eonbase`
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`).
- **Setup & commands:** `s1` + `$EONBASE/bin/eonbase`: launch `eonbase -- sh -c 'echo OK; sleep 60'`; `eonbase generations --json`; `Alt+Shift+D` detach; `eonbase attach`; verify session action returns `session-unavailable`; `eonbase stop --json`.
- **Pass & cleanup:** `swaymsg` `app_id == "eonbase"`, separate namespace, detach preserves process, attach restores, `stop` exits `0` with `0` survivors. `eonbase stop` in trap.

### `7.5.2-E` — `EON-C16`+`VEN-C17` App ID & RC item 10 desktop launcher grouping
- **Status:** `out-of-epic` (**Preflight P5** — real Linux desktop required).
- **Procedure:** On headless Sway, verify `app_id == "eon"`/`"eonbase"`, `$CANDIDATE/share/applications/eon.desktop` present (`eon-rune-preview.desktop` absent), and Nix `packages`/`apps` names vs `README.md`/`docs/DISTRIBUTION.md`; cite native Darwin `com.yazelix.eon` without widening Linux claim. **Grouping check (P5):** On GNOME/KDE/COSMIC, verify whether `StartupWMClass=eon-venus` vs Wayland `app_id=eon` groups cleanly; any `.desktop` fix or narrowed claim needs approval (lead routes it).
