# Reviewing Eon changes

This page is for whoever reviews a slice of Eon: a fresh agent in a converge
round, a Codex run, or a person. It says what to read, how to report, and
what failure looks like in this repository. The binding rules stay in
[`AGENTS.md`](AGENTS.md) and
[`docs/AGENT-RULES.md`](docs/AGENT-RULES.md#proof-and-review); this page
does not override them.

## Read the evidence first

1. The bead (`br show --no-db <id>`): the intended outcome and its scope.
2. The proof record. It must name the exact candidate tree. Read its
   evidence (commands, exit status, summary lines, captures) before the
   diff, and check it against the required evidence below.
3. The tier output from `review-tier classify`, as the reviewer of record
   (the lead, who starts this review) ran it from a checkout of edge; the
   author's own run does not count. Its path lines show why the slice has
   its tier; review those paths hardest.
4. The diff, beside the author's converge `new_surface.py` report when
   present: take a fresh eyes and simplification pass over this diff, and
   judge each new dependency and `pub` item go or stay.

As a reviewing agent, do not build or run anything, `review-tier` included:
the tier run belongs to the reviewer of record. The author's recorded checks
and that tier output are the evidence; your job is to find what they do not
cover.

## How to report

One line per finding:

```
[blocker] path/to/file.rs:123 — what is wrong; the fix
[should-fix] path/to/file.rs:40-52 — what is wrong; the fix
[nit] docs/USAGE.md:9 — wording
```

- No file and line, no finding. A missing piece cites where it belongs: the
  line whose change requires it.
- **Blocker:** the slice would ship a defect, break a rule in AGENTS.md or
  docs/AGENT-RULES.md, or its proof does not cover the candidate tree.
- **Should-fix:** real, worth fixing in this slice, not dangerous.
- **Nit:** at most three per review. Nits never block.
- Name the mechanism, not the symptom: say what happens, to whom, and why
  ("the eon crate's test pins the old Venus argv, so the package tests fail"),
  not "this looks fragile".
- A problem in old code the diff does not touch gets at most one line,
  as a follow-up bead idea. It never blocks.
- End with `verdict: approve` or `verdict: changes needed`.

## What failure looks like in Eon

Each class names where it usually hides.

- **Live terminals killed** (rule 4). An error from one terminal, lease or
  tab propagating with `?` until it ends the supervisor; kill or stop paths
  that reach a running Orbit host; socket or generation changes that orphan
  running windows. Ask: does this failure end one terminal or the whole
  window?
- **Contract drift** (rule 1). Behavior in a contract's area that the
  contract text, status or proof record does not match; contract text that
  changed without a recorded approval; Orbit contract records the
  governance tool rejects.
- **Wire changes without a version bump.** EONW, ORBS, ORBF or ORBM
  encodings changed in place instead of under a new version.
- **CLI parity** (rule 5). A new window action without its `eon` CLI path or
  a named bead; state a person can see that an agent cannot read as data.
- **Configurability** (rule 6). A new key, size, threshold, timing, color,
  glyph, text or default that is fixed in code without configuration and a
  documented default, and without a recorded reason in its bead.
- **Small screens** (rule 11). A visible surface without a 1280×800 capture,
  or a layout that only fits the larger size.
- **Stale site pages.** An eonterm.com page or part that the site-impact
  check flags through `docs/site-impact.toml` and the handoff leaves
  unanswered: each needs `updated in eon-site <sha>` or
  `checked, still accurate`.
- **Desktop focus** (rule 9). Code that activates windows or takes focus
  where a background or non-activating surface would do.
- **Tier rules lowered** (always a blocker). A change to `review-tier`'s
  rules that lowers any tier (moves a pattern or token down, adds to the
  Medium or Low list, or removes a High pattern or token) without Lucca's
  recorded approval.
- **Companion code left behind.** An interface, argument list, offset or
  routing change whose dependents were not updated: a test in another crate
  that pins the old argv, derived widths sized for the old offset, a
  discovery path that assumed the old routing. Search for the other users
  of what changed.
- **False success.** An early return or fallback that reports success
  without doing the work.
- **macOS portability visible in the diff.** Unix socket paths that can
  exceed 104 bytes under `/private/tmp`; temp paths compared without
  canonicalizing (`/var` is `/private/var`); goldens that include a
  platform-specific label such as a key name; accepted sockets that inherit
  `O_NONBLOCK`.
- **Linux-only paths.** Block additions or extensions of Linux-only paths,
  dependencies or tools unless they ship with an `aarch64-darwin` alternative
  or have Lucca's recorded approval under [Platform Discipline](docs/AGENT-RULES.md#platform-discipline).
  Look for `cfg(target_os = "linux")`, Linux-only dependencies and tools,
  and Linux assumptions in shared code, scripts and tests.
- **Racy or load-bound tests.** Asserting a non-zero duration for trivial
  work; writing an executable and running it while parallel tests fork
  (`ETXTBSY`); fixed time bounds that fail under load; reading a file before
  its writer is known to have written it.
- **Gates that cannot fail.** A check whose failure path is unreachable,
  such as `! grep` under errexit in a Nix builder.
- **Release flips outside the cut.** Version or stage changes (`0.2.0`,
  Beta) on edge before the release cut.
- **Config forward compatibility.** A key that an older running build would
  reject, making it refuse the whole file.
- **New trust boundaries.** A new local listener, socket, file mode or
  launched process: who can connect or write, and what it can make Eon do.
- **Compatibility shims.** Aliases, fallbacks or polish for older builds;
  Eon keeps no legacy code.
- **Code bloat, missed deletions, and duplicate tests.** Verify the author's
  deletion check (and ask *"what can be deleted?"* on large diffs), check
  production and test net lines against the bead's separate line budgets, and
  challenge tests whose guarded failure duplicates existing coverage or
  belongs as a table row. Non-defect deletion, budget-overrun, and
  duplicate-test findings default to `[should-fix]`. Deleting a guard, an error
  path, a validation, or a boundary between concepts without naming the check
  that replaces it is a `[blocker]` that outranks any line saving.
- **Guards instead of deletion** (should-fix). A fix that wraps old code in a
  new guard or fallback without saying why the old path is not deleted.
- **Restated or clock-bound tests** (should-fix). Flag new tests that just
  restate a decision, or that use a real clock or real processes for logic.
  A new `sleep`-based wait in a logic test is a blocker.

## Plan reviews

Send a code bead's plan back when its plan check
([Beads](docs/AGENT-RULES.md#beads)) has no Step-1 table, a requirement or
clause nobody owns, no reuse or deletion search, no production and test
budgets, or planned tests that restate a decision. A plan for a High-tier
bead, a new subsystem or a hot path also needs each part of
[First-principles plans](docs/AGENT-RULES.md#first-principles-plans) that
applies: LIMITS in numbers with the bottleneck, measurable limits becoming
regression checks; METHOD with two or three sourced options,
dependency-first, a one-line reason for own code, and the picked method
recorded in existing docs; BUTTON (when adopting, replacing, rewriting,
forking or keeping a dependency, language or subsystem) with the
free-switch judgment and the transition cost; PROOF (for discrete decision
logic) with invariants, the strongest affordable checker, and, for a
decision-logic bug fix, the law that would have caught it.

## Required evidence

A missing author check is a blocker. Name the checks the lead must record
before landing and any checks due after landing. A missing pre-landing
result blocks landing.

| The change touches | Required check | Who |
| --- | --- | --- |
| any code, test or script | whole-workspace `nix develop -c eon-test` on the exact tree | author |
| Orbit or Venus crates | `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings` for the crate | author |
| `orbit/docs/CONTRACTS.md` or another Orbit contract record | `cargo run --locked --quiet -p orbit-governance` output | author |
| `Cargo.lock`, `nix/notices`, or new assets | `.#archive-notice-check` and `.#archive-source-check` | lead at landing |
| anything in the package | `nix build` of `.#default` and the Linux checks, including the eon-tests check | lead at landing |
| a new sandbox need (flock, bwrap, user namespaces) | the Nix check sandbox at landing, and a note on hosted runners | lead at landing |
| any Rust code or test, or an edge change marked `darwin: ci` or `darwin: proof` | green `nix develop -c eon-darwin-clippy` on the exact candidate and merged landing trees, plus the applicable Linux checks | author and lead at landing |
| an edge change marked `darwin: ci` or `darwin: proof` | no red native run on the reviewed candidate unless shown to be a runner failure, and no open Darwin P0 whose failing job or test covers the change (the fix-forward or revert itself may land); no landing waits for a native run to finish | lead before landing |
| an edge change marked `darwin: ci` or `darwin: proof` | immediately dispatch the listed `darwin-build.yml` jobs, including `workspace-tests`, on the exact landed `edge` commit, with `mac-proof.yml` for `darwin: proof` | lead after landing |
| promotion to `main` or creation of a release tag | green `darwin-build.yml` workspace tests and package build, and green `mac-proof.yml`, all on the exact release tree | lead before promotion or tagging |
| promotion to `main` or creation of a release tag | a release commit that headed an `edge` push, with a finished green `orbit-proofs` job in the `edge`-push `cachix.yml` run of that exact commit; a cancelled job is re-run, not waived | lead before promotion or tagging |
| a visible surface | a 1280×800 capture | author |
| an output or render path | the eon-bench gate from the Verification table | author |

What `darwin: proof` covers and the post-landing P0 rule are in
[Proof and Review](docs/AGENT-RULES.md#proof-and-review) (Darwin). Record
each native run's tested tree, run ID and result.

## Skip or skim

- Generated protocol files: `docs/AGENT-PROTOCOLS.md`, `.agent-protocols.json`
  and the generated parts of `AGENTS.md`. Review their sources instead.
- `Cargo.lock`: check only that it matches the manifest change.
- `.beads/issues.jsonl`: read beads with `br show --no-db`.
- `licenses/`, `THIRD_PARTY_NOTICES.md`, binary assets and captures.
- Goldens and fixtures: check only that the owning test explains the
  change.

## Per tier

- **High:** also check version bumps on wire changes, contract and proof
  records, and every path the tier output lists as High.
- **Medium:** the classes above, with weight on companion code and tests.
- **Low:** docs and planning only: check that the text is accurate and that
  nothing it names went stale.
