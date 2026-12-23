# Eon Agent Rules

This file holds the detail of the repository rules in the root
[`AGENTS.md`](../AGENTS.md), which makes it binding; its Detail table says
which section to read before which work. Edit it directly; it is not
generated.

## Beads

A bead must name its contract, prerequisites, acceptance checks, and scope
boundary, and its reference gate when the change is consequential (see
Contract-Driven Method).

- **Plan check and line budgets.** Every code bead states separate net-line
  budgets for production and test lines in the bead, with no fleet-wide cap.
  Its plan (for a small bead, the lead's dispatch check) holds a Step-1 table,
  `requirement or contract clause | who needs it | what breaks without it`
  (a bug fix fills one row), and one line on what the bead reuses or deletes
  instead of adding. Before dispatch, the lead verifies the plan check and
  both bead budgets. The lead strikes a clause nobody owns, and Lucca rules
  on product requirements. Any overrun requires written justification before
  review. A budget caps growth; it is never a reason to merge distinct
  concepts, compress clear structure, or drop error handling.
- **Internal tools.** The first slice of any internal tool, harness, or
  automation must yield one result that a named owner uses to decide; record
  that owner in the bead body before building further.

### First-principles plans

High-tier beads, new subsystems, and hot paths (Venus frame and input paths,
Orbit publication, and transports) require a written plan before code edits;
small fixes are exempt. Qualifying plans include:

- **LIMITS.** State the theoretical floor or ceiling in numbers (time, bytes,
  wakeups, syscalls) and identify the bottleneck at that limit, measured where
  possible ("speed of light" analysis). Measurable limits become regression
  checks.
- **METHOD.** List two or three known methods, patterns, or papers with
  sources, pick one with the reason, and give one line per rejected option.
  The first option is always dependency-first: name the exact upstream API in
  Rune, `libghostty`, or a crate already in `Cargo.lock`. Writing our own code
  needs a one-line reason, and code moved into our own fork counts as ours.
  Record the picked method and its source in the subsystem's existing docs
  with no separate ADR folder.
- **BUTTON** (whenever a plan adopts, replaces, rewrites, forks, or keeps a
  dependency, language, or subsystem). Picture a button that switches to the
  end state instantly and for free. First, would we press it, judging the end
  state alone today, in one year, and in five years? If no, stop. Second, if
  yes, price the real transition path and decide whether now is the time; Eon
  is built for the long haul, so a clearly better end state justifies a real
  transition cost staged so nothing ships broken in between.
- **PROOF** (whenever a plan touches discrete decision logic: state machines,
  ordering, admission, tickets, focus or layout rules, or codecs). List the
  invariants and the strongest affordable checker: a Bend proof for Orbit
  policy, a Kani harness on real Rust, generated model-based tests, or
  `"none"` with a one-line reason. Every bug fixed in decision logic adds the
  law that would have caught it (for example, `eon-04qsk`: an event that
  changes nothing triggers no refresh).

Plan reviewers send back a qualifying plan that omits a required section or
leaves a required question unanswered, and any plan that fails the plan check
or plans tests that restate a decision.

## Contract-Driven Method

Index durable contracts with their owner: `EON-C<number>` in
`docs/CONTRACTS.md`, `ORB-C<number>` in `orbit/docs/CONTRACTS.md`, and
`VEN-C<number>` in `venus/docs/CONTRACTS.md`. Never renumber or reuse an ID.

A behavior earns a contract ID only when something other than a person
looking at the screen relies on it, or when breaking it would lose data, work
or trust:

1. a wire, protocol, file or configuration format;
2. a lifecycle: starting, stopping, recovering, upgrading or shutting down
   processes, terminals, generations or windows;
3. a security or trust rule over untrusted input, credentials or
   authorization;
4. an ownership invariant between components;
5. a CLI, JSON, exit-status or configuration surface that scripts and agents
   rely on, including the CLI path that Humans and Agents requires;
6. platform and distribution scope.

Presentation (layout, geometry, colour, glyphs, labels, chrome items and their
order, animation) and UI behavior whose only consumer is a person looking at
it are features. A feature lives in its bead (scope, acceptance checks, proof)
and in user documentation (`docs/USAGE.md`, `docs/CONFIGURATION.md`,
`venus/docs/PRESENTATION.md`). Its configuration keys, shortcuts and CLI paths
stay under the boundary contracts that own those surfaces. A bound or trust
rule a feature needs, such as a redraw-rate limit or plain-text-only agent
text, becomes a clause of the boundary contract it touches or a test its bead
names. Launch arguments between components built and shipped in one closure
are internal interfaces documented in `venus/docs/LAUNCH.md`, not contracts.
One behavior gets one contract: an owner does not mirror a contract that it
only composes. [`orbit/AGENTS.md`](../orbit/AGENTS.md) adds Orbit's own
indexing rule under Contracts, crates, and test doubles.

Recorded approval for contract changes (rule 1), Linux-only paths (rule 12),
and any rule pointing here comes from Lucca or from eon-desk under his
delegation, and only major changes go to Lucca himself: releases, public
announcements, spending, a new implementation language, dropping or replacing a
major dependency or direction, stopping live supervisors, or any change that is
large, or irreversible or user-visible at a scale he would want to see first.
Rules naming Lucca directly, such as lowering a tier rule, need Lucca himself.

The user approves a feature bead's scope. A feature gets no contract-text
approval round and no second-lab review of contract text; the second-lab
reviewer on its code, Configurability, Happy Users and the installed dogfood
observation still apply. A contract demoted to a feature is retired with a
pointer:
`Retired <date> by <approver>: demoted to a feature; behavior in <doc#anchor>;
proof in <beads>`.

In Eon, a consequential code shape (`AP-REFERENCE-001`) is a change that adds or
changes a dependency, a protocol or wire format, a contract, or a lifecycle,
security, or trust boundary. Before such a change, record in the owning bead:

- the user-visible behavior and the one owner of each behavior and data
  structure;
- the owning `docs/REFERENCES.md` routes read, with at least one comparable
  implementation when one exists: sources and inspected revisions, constraints
  kept, rejected approaches, and the decision and its check;
- for a runtime crate, framework, bundler, installer, or release tool, also the
  version policy and exit condition. Add it only in the slice that proves its
  value. Prefer a dependency that removes a complete responsibility; avoid one
  that saves a few lines while adding a second owner for the same state.

Do not use a reference as authority outside the problem it demonstrates.

Do not mark a contract proved (`Proven` or `Proved`) from a document or mock.
Its proof record cites the check, the exact repository and external component
revisions, the platform, and the artifact.

## Verification

Combine routes only when the change actually crosses them. A change that is
not a consequential code shape (see Contract-Driven Method), including a
presentation-only change, needs the cheapest check that exercises it; for
installed UI that is one dogfood observation.

| Changed surface | Required proof |
| --- | --- |
| Planning, metadata, docs, or agent policy only | Beads state, changed Markdown paths/contract IDs, and diff; render/check the import only when it changes; do not refresh the runtime profile or claim runtime behavior. |
| One owned parser or logic regression | Focused red/green check plus the affected crate or package build. |
| One owned default | Cheapest consuming behavior or artifact check plus the affected build; do not add a literal mirror test. |
| Exact external component pin only | Manifest/lock identity and affected downstream build. |
| Installed runtime, UI, or product-configuration interaction | Affected profile refresh plus one isolated outermost installed dogfood observation per accepted batch. |
| Shared runtime/wire protocol, component manifest, security, runtime/build dependency, or lifecycle boundary | Full affected Rust and Nix surfaces. |
| The `lab/` tooling workspace, or `orbit/crates/protocol`, `eon/crates/eon-process` and `eon/crates/eon-agent/tests/fixtures`, which lab crates read | `eon-test`, `cargo fmt --check`, `cargo clippy` and `eon-darwin-clippy`, each with `--manifest-path lab/Cargo.toml` over the whole lab workspace (commands in docs/DEVELOPMENT.md); a lab-only change needs no root suite, whose no-argument `eon-test` still runs mac-proof's `linux_only_list_matches_this_workspace` over both workspaces. |
| Promotion or release | Complete delivery and promotion proof. |
| Output or render path, or preparation for a release | Tier 1 frame invariants via `nix develop -c eon-test -p eon-bench --profile bench-gate --no-tests=fail`, plus `eon-bench gate --baseline "${XDG_STATE_HOME:-$HOME/.local/state}/eon-bench/baseline-<machine>.json"` on that machine (local schema-2 baselines are never committed; per-landing runs execute under normal load via `heavy.sh` with single-PMU P-core pinning, `--max-load 16`, `work_instructions` counters, exact early stop after Round 1 when clean, and one Round-2 rerun on any `> 1.25x` wall or `> 1.05x`/`1.10x` work flag; exclusive quiet windows are pre-release only or with an explicit idle-GPU grant); without a baseline for this machine, record one from the parent revision with `--record-baseline`, or name the missing Tier 2 check in the owning bead. |

Every route keeps exact pins exact and retains the cheapest check for a known
regression. Before review of a code, test or script candidate, the author runs
`eon-test` over each whole workspace it changes (root, and `lab/` by its row
above); before pushing a landing, the lead runs `nix build`, batching close
landings (Linux `eon-tests` details in [`docs/DEVELOPMENT.md`](DEVELOPMENT.md);
Orbit/Venus `fmt`/`clippy` in
[`REVIEW.md#required-evidence`](../REVIEW.md#required-evidence)).

Omit comments that narrate what code does or how. Keep rationale, invariants,
platform quirks, and `// SAFETY:` proofs. Use `#[expect(..., reason = "...")]`
for expected lint exceptions and `#[allow(..., reason = "...")]` for conditional
ones. Clippy's `allow_attributes_without_reason` checks the reasons.

## Proof and Review

- **Batch proof.** Iterate freely within a slice. Intermediate rounds produce
  candidate observations, not accepted proof. Run the installed proof once, on
  the final revision of the accepted batch.
- **One commit per change.** Do not add follow-up commits whose only purpose is
  naming the source commit. Edit a contract index only when a contract, its
  checks, status, or gap changes. Existing indexed proofs stay valid as
  written.
- **Tier.** The reviewer (never the author) runs `nix develop -c cargo run -q
  --manifest-path lab/Cargo.toml -p review-tier -- classify <edge> <candidate>`
  from a checkout of the landing target, the current `edge` commit, so the
  candidate's copy never judges (`lab/review-tier` enforces source provenance,
  merge-base diffing, highest-tier aggregation, and default-High for unlisted
  paths; a `classify` error counts as High). Record one bead ledger line per
  slice with the whole output (that run counts) and each reviewer's pass count
  and findings. If fixes raise the tier, run the higher tier's full review. At
  landing, the lead re-runs `classify` against the landing `edge`; a different
  candidate tree or higher tier sends the slice back. Lowering any tier rule
  requires Lucca's approval.
- **Darwin.** The lead uses `classify`'s `darwin:` line to enforce the
  pre-landing, post-landing, and release-tag Darwin gates in
  [`REVIEW.md#required-evidence`](../REVIEW.md#required-evidence) (cross-Clippy
  checks compilation; native proof exercises runtime behavior such as socket
  discovery and Darwin alternatives to `/dev/shm` and `O_TMPFILE`). A red
  post-landing Darwin result automatically files a P0 naming the landing commit;
  a fix-forward or revert restores green native Darwin before the next landing
  in that area (a change the failing job or test covers; the fix-forward or
  revert itself may land) and before any release. `darwin: proof` covers macOS
  platform code (launch, app bundle, `cfg(target_os = "macos")` paths, mac-proof
  routes) and macOS-sensitive code (sockets, paths, temp dirs, platform labels,
  shared memory, temporary file and process APIs; `review-tier rules`).
- **Linux on `edge`.** The lead looks at a red Linux job of an `edge` push
  (today `cachix.yml`'s `publish` and `orbit-proofs`) the same day and records
  the pushed commit and failing job on an open bead labelled `ci` (the
  known-flake bead when it is one). It blocks the next landing in the area the
  failing job or test covers until a fix-forward or revert restores green; that
  fix or revert itself may land. It does not block when the red job's log shows
  a runner or service failure, not a test or build failure, and a re-run of the
  same commit is green, or when the failure is already recorded as a known flake
  with its bead (a test that fails and then passes on a re-run is a flake: it
  gets its known-flake bead).
- **High** (the default; `review-tier rules` lists all tier paths, modes and
  tokens): `converge` (`AP-PROOF-001`) with a fresh Opus reviewer and the
  second-lab reviewer (Codex at `xhigh` when it holds the seat).
- **Medium**: `converge` with fresh Codex (`gpt-6.1-sol`) and Gemini 4 Neon
  reviewers, both read-only and at `high` effort, for every builder, so at
  least one is outside the builder's lab.
- **Low**: one fresh read-only second-lab review.
- **Second-lab seat at High and Low.** Defaults to Gemini 4 Neon at `high`
  effort. Codex (`gpt-6.1-sol` at `xhigh` for High, `high` for Low) is the
  fallback when the Google pools are under the floors that the lead's
  Google-account policy sets, the account is at its run cap, or Neon fails
  twice; a fresh Claude review is the last fallback at Low. Never goes to the
  builder's lab (Gemini build -> Codex; OpenAI build -> Neon only, no Codex
  fallback; Claude build -> no Claude fallback); High Opus stays fresh Opus
  even on a Claude-built change (Lucca, 2026-11-21).
- **Holds.** At every tier, each reviewer runs in a fresh session independent
  of the builder, and a seat with no available eligible reviewer holds the
  slice while the lead reports the hold.
- **Re-checks.** Follow `AP-PROOF-001`. The tier's reviewer assignments replace
  `converge`'s default reviewers for the full review and any re-checks, and
  Codex and Neon re-check at their seat's effort.
- **Deletion pass before review.** Before requesting code review on any code
  bead, the builder lists what could be deleted in the touched area alongside
  the check that protects each deletion, or records `"no safe deletion found"`.
  Reviewers verify this check and flag missed non-defect deletions as
  should-fix findings.
- **Checks.** The author runs checks on the exact staged tree. The bead's proof
  record leads with evidence: tree, command, environment, exit status, summary
  line (nextest's `Summary`), the 1280×800 capture for a visible change, and
  each check `REVIEW.md` requires with its result or "lead at landing". Lucca
  and the lead read that record, not the diff; missing required evidence blocks
  landing (`AP-PROOF-001`, [`REVIEW.md`](../REVIEW.md#read-the-evidence-first)).
- **Running Neon.** Run headless `agy` in plan mode, read-only, with the
  brief, the diff and `REVIEW.md` as files that it reads next to the
  candidate tree; it runs no commands. The brief names `REVIEW.md` and the
  tier. Keep the brief, report and log outside the repository, as for Codex,
  and stop a run at 30 minutes. Require a non-empty report. An empty report
  or a timeout counts as a failed run. After two failures, apply the tier's
  seat rules.
- **Running Codex.** Every review brief names `REVIEW.md` and the tier. Keep
  the brief, report and log outside the repository, under
  `~/.cache/eon-agents/<session>/` (the scratchpad may be wiped), and run,
  in the background, `timeout 40m codex exec -m gpt-6.1-sol -c
  model_reasoning_effort=<effort> -s read-only -C <repo> -o <report> - <
  <brief> > <log> 2>&1`, so stdin is the brief and ends; check `<log>` for
  progress within a few minutes. Require a completed, non-empty report to
  fill the seat. For gate or validator code, every review brief carries a
  scope line: corner cases that no supported closure produces are nits
  unless they let a real defect pass.
- **Reviewer evals.** `lab/review-tier/evals/cases.toml` holds the
  reverts and regressions since 2026-10-14 whose bad commit is known and
  whose defect shows in the diff: the commit, the file and lines, and the
  words that name the failure mechanism. The change that fixes a revert,
  regression or failed landing adds its case. A change to `REVIEW.md`, to a
  review brief, or to a tier's reviewers or effort re-runs those reviewers
  on every case (`review-tier eval prepare` and `eval score`); a change to
  the tier rules runs `review-tier eval check` and re-runs every case whose
  tier changes. The bead records caught cases beside the previous run's,
  and a drop goes to the lead before the change lands.
- **Trials run on the bench.** Every trial or probe of a model, effort,
  harness, prompt, wrapper, tool or config choice for any fleet role runs on
  `lab/agent-bench` frozen tasks or `lab/review-tier/evals` cases, never on
  hand-picked live beads. Pool routing, outage fallback and tallies of
  already-adopted rules are not trials. Each records runs and grades in the
  [bench store](BENCH.md) and a Bench delta in its bead (new frozen task, eval
  case, grader fix, retired non-reproducing case, or `none` with reason).
  Until the store takes a trial's rows, its bead records the results. Reviewer
  cases: `eval score` output, with judge rulings in `evals/rulings.toml`.
- **Guardrail.** The lead checks each tier on its own after every 50 slices
  at that tier, against the per-tier baseline recorded on `eon-uxgal`, and
  records the counts there. Any revert, regression or failed landing from a
  Low slice moves Low to Medium review. Two or more regressions from Medium
  slices require subsequent Medium slices to use High's converge process
  with fresh Opus, Codex at `xhigh`, and Neon at `high`. Medium's reviewer
  eligibility still applies to Codex and Neon, so a fresh same-lab
  reviewer can fill its lab's seat, and rolled-back Medium has no fallback
  seat. A rolled-back tier returns only when each cause has an eval case
  that the reduced review catches, 50 slices under the stricter review are
  recorded, and Lucca approves.
- **Close record.** The lead closes each landed bead with `br close --reason
  "Landed; see the close record."` and a `--transition-comment` holding
  `review-tier record render`'s output, passing the builder's `--harness` and
  `--model` and a public `--actor`, never `--session` or `--agent-name`. The
  record names the landing's base and source. For a bead closed at landing, the
  landing commit carries the record. A bead landed open may carry its close record in a
  later commit after its required proof arrives if the landing subject names its full bead
  ID as a token in a parenthesized group. Before the commit carrying the close leaves the
  landing worktree, `review-tier record check <bead> <commit>` must pass on that commit.
  `lab/review-tier/record-policy.toml` lists every value a record may hold; a
  failed check is recorded with its exit status. It holds the `size-report`
  proof, one `skip` per step of the tier's workflow that did not run, and, while
  Lucca's feature pause of 2026-11-28 lasts, the `class` (`fix`, `beta-fix`,
  `rune` or `refactor`; the bead states the reason). A check that failed and
  then passed on one tree records `inconclusive` failures/runs with its open
  flake bead as `known_failure`, and lands only with the lead's one-line
  decision on that bead. Landing receipts and other bead comments follow the
  same rule as the record: no local paths, accounts, quotas or session IDs.

## Testing Discipline

Before adding a test, name the distinct failure it detects beyond existing
coverage and the supported project harness that runs it. Combine equivalent
cases as table rows inside one test. Reviewers challenge duplicate tests,
tests that only restate a decision (a chosen constant or wording no contract
fixes), and logic tests that use a real clock (`Instant::now()` loops,
wall-clock deadlines) or real processes, which belong to tests of the OS
boundary; a logic test adds no `sleep`-based wait. Follow upstream test
conventions; do not ship ignored tests or bespoke harness scaffolding merely
to accompany a patch. If no suitable harness exists, retain a runnable
reproducer and red/green evidence with the issue and report the gap in
maintained coverage.

A test that needs a real display, such as Venus's ignored live regression,
runs against its own isolated display as `venus/docs/DEVELOPMENT.md`
describes.

For any flaky test (inspired by Jeffrey Emanuel's `/fix-flaky-tests`):
1. Measure the baseline failure rate `p` first, and record its failures,
   trials and conditions (host, harness, test threads, load).
2. Make it fail every run before fixing by controlling the suspected variable
   (test order, time/timezone, parallelism, or host load). If control only
   raises the rate, record that rate `q`.
3. Decide whose bug it is (test, harness, or a real product bug the flake hides)
   before editing the test.
4. Call it fixed only after the step 2 reproducer passes (at a rate `q`: one
   clean batch of `ceil(ln(0.05) / ln(1 - q))` runs) and one batch of at least
   `ceil(ln(0.05) / ln(1 - p))` independent runs (about `3 / p`: 1 in 15
   requires 44 runs; 1 in 50 requires 149) passes under conditions comparable
   to step 1 (the fleet `heavy.sh` wrapper on Linux, or `nix develop -c
   eon-test` on an Apple Silicon host for a Darwin flake). Fix each batch's
   size before it starts: any failure in it means not fixed, so return to
   steps 2 and 3 and never restart the count. Record every batch's full
   result and conditions in the flake bead. While no Mac is reachable, a
   Darwin flake fix may land with its Darwin confirmation owed and tracked
   on that bead.

## Git Workflow

Channel order under `AP-PROMOTION-001`: `stable ⊆ main ⊆ edge`. All tracked
changes originate on `edge`, the dogfood channel. `main` is the release
channel: each release tags its exact `edge` commit with an immutable `vX.Y.Z`
and fast-forwards `main` to it. A promotion carries every commit since the last
one; review that whole range, and revert unaccepted work on `edge` first. Never
move `main` backward. `stable` stays deferred until the user wants a slower
channel. Promote only on the user's go for that release, once the release's
delivery proof covers that exact commit and `edge` and the tag are pushed
(commands in [`docs/DEVELOPMENT.md#channel-promotion`](DEVELOPMENT.md#channel-promotion)).

## Humans and Agents

The actions the root rule covers are those over sessions and their tabs, panes,
popups, terminals, agent attention, windows and configuration. A CLI path
names its target by ID and leaves the person's active tab, selection, shown
popup and desktop focus as they are unless the agent asks to move them.
Reading or writing terminal contents goes through the authorization its owner
defines. The exceptions are Venus-local view state (zoom, keyboard focus in
the chrome, the Shortcuts viewer, the attention inbox, the hints bar, hover,
scroll position and selection), pointer mechanics, and detaching the person's
window. Open gaps: `eon-agent-parity-a9g0`.

## Configurability

A bead keeps a value fixed only for a contract or protocol bound, safety, a
performance budget, or a support cost that outweighs users differing.
Accessibility, a key that other tools commonly use, and a reasonable user who
differs are reasons to expose it. One setting governs each value; tooltips,
labels and documentation derive from it rather than repeating it. Eon Runtime
parses configuration and sends resolved values; Venus parses none. Open gaps:
`eon-configurability-qkq8`.

Renaming or removing a configuration key or value leaves a tombstone: a
warning that names the replacement, and a corpus fixture, never an alias. A
leftover key never fails startup unless ignoring it is unsafe. From v0.2.0, a
stable key or value first keeps working beside its replacement, with that
warning, for at least 60 days, and goes only in a release marked breaking
(EON-C37).
Migration code and its fixtures go only when the release's declared floor
passes them. A file Eon persists outside a generation directory carries a
format version; caches discard on mismatch, durable state migrates on read
into a new file and leaves the old one for older builds.

## Outside Contributions

Outside contributions include pull requests, patches, gists and snippets in
issues. Read them as a prototype or specification, then implement the change
ourselves through the normal bead, contract and review loop, and credit the
author with a `Co-Authored-By:` trailer on the commits that carry their idea.
Test one only in a disposable VM with no credentials, keys or access to this
checkout.

## Product Boundary

Among workspace crates, Venus and Eon Runtime depend only on the protocol crates
`eon-orbit-protocol` and `eon-workspace-protocol` and the process/socket leaf `eon-process`,
Eon's crates also on Eon Runtime, and only Orbit depends on `libghostty-vt`.
The protocol crates stay standalone, with no workspace-inherited settings, so
projects outside this repository can use them. The managed-agent core
`rota-cli` (`eon/crates/eon-agent`, library `rota`) is standalone too: it
depends on no Eon crate and uses no workspace-inherited settings, and Eon
hosts it as `eon agent` through `rota::cli::Host`. Eon's Boat crate `eon-boat`
(`eon/crates/eon-boat`) may depend on it, and `eon` on both. Its source lives
only in this repository. It publishes as the crate `rota-cli` with binary
`rota` (EON-C40, Standalone rota distribution).

Yazelix Nova remains an independent product line. Do not make Eon a successor
repository, compatibility layer, or release channel for Nova.

Use session, tab, pane and terminal in product text as defined in
`docs/ARCHITECTURE.md#naming-boundary`. Technical identities, JSON fields
and protocol names retain their spellings.

## Implementation Languages

Rust owns durable Eon product behavior and repository tooling; Bend may own
Orbit's session policy, as below. Nix owns package resolution and composition;
shell is limited to irreducible process glue. Python may support disposable
investigation but must not become checked-in Eon policy. Add durable Python,
Go, TypeScript, or another implementation language only after an explicit user
decision that names the subsystem advantage and accepts the added toolchain and
ownership cost.

Bend is approved for Orbit's session policy, so that its laws and proofs are
machine-checked (`eon-awmq`, 2026-10-19). Orbit owns the Nix-pinned Bend
compiler and its upgrades. Bun runs the compiler at build time, where it emits
C that clang compiles into Orbit's worker, and at check time and in Orbit's
proof tools, where it checks `orbit/PROOF.bend` and builds test workers. Bun,
the compiler and clang never ship or run in the product, and Eon adds no
TypeScript of its own.

## Composition and Distribution

Publish Eon through two channels: Nix, and for x86_64 Linux the signed
Nix-free archive and installer on GitHub releases (approved by Lucca,
2026-11-06). Publish no other channel until the user approves it. The
managed-agent core `rota-cli` on crates.io is approved (Lucca, 2026-11-16,
`eon-eon-agent-lr8sx.40`) as a separate product, not an Eon channel: it does
not consume Eon's component manifest, and its packaged `Cargo.lock` is its own
version graph (EON-C40). The standalone Orbit libraries `eon-orbit-protocol`
and `eon-orbit-client` (`Apache-2.0`) are likewise their own product, not an
Eon channel (ORB-C19, eon-desk under Lucca's delegation, 2026-12-21,
`eon-9ef7p`). They do not consume Eon's component manifest and need no EON-C6
exemption. The `eon-orbit` server and its Nix output stay in Eon's shared
graph. Publishing either crate needs Lucca's explicit go. Nix stays
the one composition channel: it builds the Nix-free archive from the same
component graph. Keep runtime ownership distribution-neutral:
Nix may supply store paths as opaque component launch inputs, but Eon code must
not construct store paths, persist them as component identity, query the Nix
store, or invoke a Nix evaluator during normal operation.

The versioned component manifest is the one version and compatibility graph.
Every channel consumes it; none gets a second graph. Direct release bundles
remain the long-term primary adoption path. `eonterm.com` may host
documentation and installer entry points; immutable release assets, checksums,
signatures, and attestations are the artifact authority.

## Platform Discipline

Treat x86_64 Linux on native Wayland as Eon's only proved product and
distribution platform. `aarch64-darwin` is the only approved expansion and
remains Nix-only during initial proof; `EON-C7` owns its support status.
Additional Linux architectures, X11, Xwayland, Intel macOS, macOS signing,
notarization and direct bundles, and other release channels require separate
scope and proof. Keep platform mechanics at the existing Orbit, Venus, Eon
runtime, and Nix composition owners; do not add a second component graph or
generic compatibility framework.

Keep Eon's Linux and Wayland contracts independent of any specific init or
service manager. Proof on systemd does not authorize a systemd runtime or
distribution requirement. Orbit owns bounded PTY process-group shutdown and
direct-child reaping without cgroup delegation; deliberately detached processes
may survive terminal stop. Claim non-systemd support only after installed
dogfood in such an environment.

Eon consumes Venus's accepted native-host boundary and does not copy
Wayland, Metal, application-lifecycle, or presentation mechanisms into the
orchestrator.

**Linux and macOS ship together.** This binds every crate, test, tool, script
and Nix output in this repository, and every bead that changes them: Orbit,
Venus, Runtime, Eon, rota, Boat and the benches. A change that adds a
Linux-only path lands only with its `aarch64-darwin` alternative in the same
change. A Linux-only path is anything that works only on Linux, such as
`cfg(target_os = "linux")`, a `cfg(unix)` path that assumes Linux, a
Linux-only dependency or `[target]` section, a Linux-only tool in `nix/`, a
script or a test, or code with no platform gate that works only on Linux (a
`/proc` read, a Linux-only syscall, path or command). The alternative does the
same job on macOS; a stub that returns "unsupported" or nothing is not one. A
mechanism that is Linux by nature, such as Wayland, D-Bus or `/proc`, is
covered when its owner already has the Darwin counterpart for the same
capability (AppKit, `proc_pidinfo`) and the change uses that counterpart on
macOS. Anything else stops for recorded approval ([Contract-Driven
Method](#contract-driven-method)) before landing, and the owning bead records
that approval. Reviewers enforce this with `REVIEW.md`: a Linux-only path
without its alternative or that recorded approval breaks this rule, which is a
blocker, and the Darwin evidence routes there show that the alternative builds
before landing and runs on the landed commit. A named macOS bead does not stand
in for the alternative.

Code that landed before this rule is grandfathered: beads track its gaps,
each to port it or to record that approval, and the rule binds new changes.
Adding to a grandfathered Linux-only path, such as a new subcommand of a
Linux-only tool, counts as adding one; fixing it does not.

Distribution channels stay with Composition and Distribution and `EON-C7`:
the Linux Nix-free archive, its installer, relinker and direct updater need no
macOS twin.

Each implementation bead records one portability disposition: `neutral`;
`paired`, naming the Darwin counterpart; `Linux-only`, naming the recorded
approval ([Contract-Driven Method](#contract-driven-method)); or `platform
blocker`. A blocker names the assumption, affected contracts, replacement shape
and removal cost, then stops for that approval before landing.

## Website

`eonterm.com` lives in the separate `eon-site` repository and reads Eon's source
at the release tag in its `src/site.ts`. Text and media have different triggers:

- **Text follows every release that changes what a person can do or see.**
  Commands, configuration, installation, naming, zoom, focus, popups and
  window/pane semantics require a site text update for the release they ship
  in, in that release's bead or its own site bead. Guides name the tag they
  were checked against and label planned or unproven behaviour.
- **Media (screenshots, clips, demos) refreshes on releases the user picks for
  a media refresh, not on every visual commit.** The user picks a release when
  its accumulated visual changes are worth showing. Each clip names the release it
  was recorded on; slightly stale demos are accepted. A clip must be re-recorded
  only when it is wrong: a key or interaction it demonstrates no longer does
  what it shows. Geometry, border or colour changes alone do not force it.
- **Keep each clip's recording recipe** (exact build, keys, panes and text) with
  the site so a refresh means running the recipe and accepting the result.
  Keep a small catalog: replace clips instead of adding to them.
- Nothing on the site describes unreleased behaviour as current. Pushing the
  site's main branch publishes, so site pushes stay on explicit user request.
