# eon-57jc3.1 proof (Fix 2)

- Branch: `eon-57jc3.1`
- Base: `2135bdfd64f2944bf1a6610a1d65719b72b9abcb`
- Commit: `0ac205618a6f68797fce41ecd41a9cf3b024466a` (one commit above base;
  Fix 2 amend of `f9914094`)
- Tree: `3eadd0aae08f421ead291b66cda431459995ef7d`
- `git status --short`: empty before and after the checks (`final-head.txt`:
  `HEAD 0ac20561... tree 3eadd0aa... status_lines 0` / `AFTER 0ac20561... status_lines 0`)
- Environment: x86_64 Linux, `nix develop`.
- Runner: `run-fix2.sh` (the targeted `eon-runtime` run, then `run-checks.sh`)
  in this directory, one log per check here. Fix 1 proof: `proof-fix1.md`,
  logs in `fix1-logs/`.
- Tier: high (`review-r2/classify.txt`, against `edge` `6a217835`); Darwin
  path: proof (`workspace-tests`).

## Fix 2 delta (Codex `gpt-6.2-sol xhigh` r2 findings, Chief `[ruling]` 2026-12-06 16:14 BRT)

1. `[blocker]` `[popups.workspaces]`: under the ruling, the table is an ordinary
   custom popup. New test
   `managed_environment::tests::retired_workspaces_popup_table_is_an_ordinary_custom_popup`
   loads a `[popups.workspaces]` table that has only `label`, and one that has
   only `keybinding`. For each, it asserts `popups.workspaces.command is required`
   from `validate_configuration_text` (the `eon config check` path) and from
   `popup_catalog` (the startup path). No production change. On base, the
   tombstone ignored the table with a warning, so both `unwrap_err` calls would
   panic there.
2. `[should-fix]` `docs/DISTRIBUTION.md`: a paragraph after the tombstone policy
   says the v0.2.0 floor (`eon-57jc3.1`, EON-C37) retired the pre-beta aliases
   and tombstones. It names how `[bar] show_version`, `[workspace]` and
   `[popups.workspaces]` now load, and says warnings that name a replacement
   apply to keys renamed or removed from v0.2.0 on. The commit message's
   documentation list now includes `docs/DISTRIBUTION.md`.
3. `[blocker]` proof: this record, with the lead-at-landing and post-landing
   rows below.

## Author checks on the exact tree `3eadd0aa`

| # | Command | Exit | Result |
| --- | --- | ---: | --- |
| 1 | `git diff --check 2135bdfd64f2944bf1a6610a1d65719b72b9abcb HEAD` | 0 | no output (`diff-check.log`) |
| 2 | `nice -n 19 nix develop -c cargo fmt --all -- --check` | 0 | no diff (`fmt.log`) |
| 3 | `nix develop -c cargo clippy --locked --workspace --all-targets -- -D warnings` | 0 | `Finished dev profile ... in 57.60s`; only flake-config notices, no Clippy warnings (`clippy.log`) |
| 4a | `nix develop -c eon-test -p eon-runtime` | 0 | `Summary [28.058s] 791 tests run: 791 passed, 3 skipped` (`eon-test-runtime.log`) |
| 4b | `nix develop -c eon-test` | 0 | root `Summary [122.072s] 2617 tests run: 2617 passed, 95 skipped` (one more than Fix 1's 2616: the new test); then `1 test run: 1 passed, 68 skipped` and `11 tests run: 11 passed, 0 skipped` (`eon-test.log`) |
| 5 | `nix develop -c eon-darwin-clippy` | 0 | aarch64-apple-darwin Clippy `Finished` twice. The only notes are Cargo `unused dependency` manifest notes for `eon-boat` and `rota-cli`; the slice changes no `Cargo.toml` (`git diff --name-only 2135bdfd HEAD \| grep -c Cargo` = 0) (`darwin-clippy.log`) |
| 6 | `python3 size-report.py diff 2135bdfd... HEAD --class refactor --budget-prod 0 --budget-test 0` | 0 | `budget-prod: ON BUDGET (-233 vs +0)`, `budget-test: ON BUDGET (-143 vs +0)`, `class: refactor`, no F1-F5 fails (`size.log`) |
| 7 | `python3 privacy-guard.py .` | 0 | 0 hits, no output (`privacy.log`) |

Focused pre-amend run: `eon-test -p eon-runtime -E 'test(retired_workspaces_popup) | test(popup_configuration_owns)'`
exit 0, `2 tests run: 2 passed, 792 skipped` (`fix2-focused.log`).

## Lead at landing (due; not run by the builder)

| Due | Owner | Status |
| --- | --- | --- |
| `nix build .#default` on the exact landing tree | lead | due |
| Linux checks on the landing tree, including the `eon-tests` package check | lead | due |
| `eon-darwin-clippy` on the landing tree (after any rebase onto `edge`) | lead | due |
| `review-tier classify` against the current landing `edge` (r2 ran against `edge` `6a217835`) | lead | due |
| No unexplained red native result on the candidate, and no open Darwin P0 covering the change | lead | due |
| Contract confirmation (EON-C10, EON-C32, EON-C37 amendments approved by Lucca under `eon-57jc3`, 2026-12-06), the Chief ruling on `[popups.workspaces]` (2026-12-06 16:14 BRT), and this candidate evidence recorded in the owning bead with `br` | lead (builder has no `br` write) | due |

## Post landing (due)

| Due | Owner | Status |
| --- | --- | --- |
| Dispatch `darwin-build.yml` (`workspace-tests`) on the exact landed commit; record run ID, tested tree and result | lead | due |
| Dispatch `mac-proof.yml` on the exact landed commit; record run ID, tested tree and result | lead | due |
| Rule 4 / `AP-DELIVERY-001`: refresh the active `eon` Nix profile element from the landed tree, verify it resolves to the just-built store artifact, and record one isolated installed `eon config check` without stopping or restarting any live supervisor | lead | due |

## Red/green history on this slice

- Implementation and Fix 1 history: see `proof-fix1.md` (final Fix 1 tree
  `d7b383c0`, all green).
- Fix 2: the focused run on the working tree was green before the amend. The
  amend to `0ac20561` was then green on every check above the first time.
