# Development and performance checks

## Local checks

Run these from the repository root:

```sh
cargo fmt --check -p eon-orbit -p eon-orbit-protocol -p eon-orbit-client \
  -p orbit-governance
cargo clippy --locked -p eon-orbit -p eon-orbit-protocol -p eon-orbit-client \
  -p orbit-governance --all-targets -- -D warnings
cargo run --locked --quiet -p orbit-governance
git diff --check
br ready
```

Cargo builds of `eon-orbit` run [build.rs](../build.rs), which compiles
the Bend worker with the pinned Bend compiler (`BEND_SOURCE_DIR`), the bun at
`BEND_BUN`, and the clang at `BEND_CLANG`; `nix develop` supplies all three.

`nix develop -c eon-test` runs Orbit's unit tests and its
black-box suite, [tests/lifecycle.rs](../tests/lifecycle.rs), with the rest of
the workspace in the isolated sandbox that `nix/test-sandbox.nix` defines.
`nix flake check -L` runs Orbit's Bend proofs, its boundary, terminfo and
[governance](#governance-check) checks and every real-PTY check; [BEHAVIOR.md](BEHAVIOR.md#check) describes them and
how to run the real-PTY checks without Nix's sandbox. After a change to
[src/session.bend](../src/session.bend) or a law's automaton, regenerate the
per-fact lemmas in `proof/` with [tools/step-proof.rs](../tools/step-proof.rs),
whose header gives its usage.

Beads contain the dependency-ordered plan.

### `orbit-ratatui-example`

The [Ratatui example](../../examples/orbit-ratatui) is its own workspace, so no
root check or Nix check builds it. A change to `eon-orbit-client`,
`eon-orbit-protocol` (version bumps included), or the example lands only after
this passes in the ordinary networked Cargo environment:

```sh
nix develop -c cargo check --locked --manifest-path examples/orbit-ratatui/Cargo.toml
```

A version bump of either crate also updates the example's `Cargo.lock`. The lead
checks the recorded result at landing.

### Throughput benchmarks

From the repository root, `nix run .#bench -- orbit --out DIR` measures
release Orbit throughput detached and with a discarding client, including
frame and CPU counters. `nix run .#bench -- terminals --eon CANDIDATE/bin/eon
--source-tree STAGED_TREE_HASH --out DIR` compares Eon and Nix-pinned reference terminals with rendering
enabled on the shared isolated headless Sway launcher. The candidate is built
with an out-link; neither suite uses the live desktop or installed profile.

[Eon's development guide](../../docs/DEVELOPMENT.md#benchmark-harness)
describes the methods and `eon-bench COMMAND --help` lists their controls.
[BEHAVIOR.md](BEHAVIOR.md#throughput) preserves the earlier measurements.
The former `orbit-venus-baseline.sh` is retired: `headless` replaces its
lifecycle mode and `terminals` replaces its throughput mode. The old CPU/RSS
thresholds and desktop resize/reattachment workloads are not carried forward.
Native input-to-visible response remains `eon-bench response`.

## CI

Hosted workflows belong to the repository root. Pull-request checks run
`git diff --check` and build `orbit-laws`, `orbit-laws-sensitivity`,
`orbit-boundary` and `orbit-terminfo-darwin` on Linux. Pushes to `edge`
schedule builds of `orbit-laws` and `orbit-laws-sensitivity` on Linux, in
the `orbit-proofs` job of [cachix.yml](../../.github/workflows/cachix.yml).
Only the head of a push is checked. A newer push, or a manual dispatch from
`edge` (which skips the job), can cancel a run in progress, and a
commit-message skip instruction starts no run. A later green run says nothing
about an earlier tree. On Apple Silicon runners,
[darwin-build.yml](../../.github/workflows/darwin-build.yml) builds the
package and, on manual dispatch, runs Orbit's tests, Darwin clippy and
real-PTY tests, and [mac-proof.yml](../../.github/workflows/mac-proof.yml) runs the
[macOS proof harness](../../docs/DEVELOPMENT.md#macos-proof-harness).
[DISTRIBUTION.md](../../docs/DISTRIBUTION.md#optional-binary-cache) describes
the Linux and Darwin cache workflows.

## Governance check

Run from the repository root, the governance command reads Orbit's contract
and crate records under `orbit/docs/` and the shared `.beads/issues.jsonl`. It
checks only deterministic repository facts:

- Contract sections and crate-decision records retain their canonical labeled
  fields. Contract sections use unique `ORB-C*` IDs and a known status; proved
  sections name a full Git commit or the known Bead whose commit is the proof,
  and a check or evidence. `CONTRACTS.md`,
  `CRATES.md`, and Beads cannot refer to an unknown contract.
- Selected crate decisions name an exact version or commit, alternatives, and
  an existing evidence Bead from the shared tracker. Selected, planned,
  candidate, and deferred decisions remain distinct.
- Beads JSON must parse so those contract and crate-evidence links can be
  checked. `br doctor` owns tracker schema, duplicate IDs, storage, and
  integrity.

The check does not classify implementation work or interpret execution,
reference, crate, closure, portability, or protocol-exception prose;
`AGENTS.md` and applicability-aware review own that policy. It cannot establish
that an agent read a reference, that evidence is truthful, or that a runtime
contract actually passes. It deliberately does not parse `.agent-protocols.*`
or generated `AGENTS.md`: Starcompass owns that interpretation.

`nix flake check` runs the tool as the `orbit-governance` check
(`nix build --no-link .#checks.x86_64-linux.orbit-governance` alone), over
`orbit/docs/` and `.beads/issues.jsonl`; an edit to either reruns only the
check, not the tool's build. Because it reads the whole shared tracker, any
bead can fail it, often not the one a landing changed:

- `error: <bead-id>: unknown contract reference ORB-C<N>`: a bead that is not
  deferred names an unindexed `ORB-C` ID in its description, design,
  acceptance criteria, notes or close reason. Correct or remove the reference
  with `br update`, mark a speculative proposal's bead deferred, or, once the
  contract is approved, index it in `CONTRACTS.md`. The same error with
  `orbit/docs/CONTRACTS.md` or `orbit/docs/CRATES.md` in place of the bead ID
  is an unindexed reference in that record.
- `error: orbit/docs/CONTRACTS.md: Proved ORB-C<N> requires a full proof
  commit or its owning Bead` or `error: orbit/docs/CRATES.md: selected <X>
  decision lacks an existing evidence Bead`, when the cited bead was deleted
  or renamed: restore the bead or update the record's citation.
- `error: .beads/issues.jsonl:<line>: invalid issue JSON: ...`: the tracker
  export is malformed; `br doctor` diagnoses it.

Nix prints only the tail of a failing build's log; `nix log` on the check, or
`cargo run --locked --quiet -p orbit-governance` from the repository root,
lists every error.

The tool's test, run by `nix develop -c eon-test`, also enforces the workspace
dependency direction in the root [agent
rules](../../docs/AGENT-RULES.md#product-boundary), including that the protocol
crates' manifests inherit no workspace settings. It reads `cargo metadata` and
checks every kind of direct declared dependency, not code semantics or crates
reached through third-party packages. Every workspace member needs a rule;
the `lab/` tooling workspace's crates are not members, so a tool moved back
into the root workspace fails until it gets one.
Beyond the root rule, the test lets `eon` depend on `eon-manifest`, limits
Orbit to `eon-orbit-protocol` (`eon-monorepo-2oko.8`) and the leaf `eon-process`
(`eon-8k2gm`), limits this governance tool to no workspace crate, limits
`eon-bench`, whose `orbit` suite speaks Orbit's wire format, to `eon-orbit-protocol`
(`eon-benchmarks-xl2bp.4`), lets it and `eon-boat` use the leaf `eon-process`
(`eon-57t2p.4`), allows non-standalone workspace crates to depend on
`eon-test-support` as a `dev-dependency` only (`eon-o0a5j`), and fails a new
member until the test gives it one. Orbit must keep its direct `libghostty-vt`
dependency, so renaming the engine crate fails the test instead of disabling
the rule.

## Documentation map

The [contract index](CONTRACTS.md) is the durable behavioral source of
truth. [BEHAVIOR.md](BEHAVIOR.md) states the implementation's behavior claim
by claim with the check that covers each, [HOST.md](HOST.md) the host and
worker protocol, and [BEND.md](BEND.md) the practices for writing Bend. The [design rationale](RATIONALE.md) records where the idea came
from, the ownership hypothesis, relevant prior art, tradeoffs, and explicit
graduation and stop criteria. The [reference map](REFERENCES.md) connects
existing projects and crates to the implementation slice where their evidence
is useful. The [crate decision index](CRATES.md) records which direct or
architecture-shaping dependencies are selected, rejected, or still pending.
The [Eon technology boundaries](STACK.md) record the cross-stack
language, WebAssembly, extension, and client-framework posture without
authorizing those deferred features. The [changelog](../CHANGELOG.md) records
accepted user- and consumer-visible changes without duplicating candidate
evidence or internal development work.
References are studied when a slice begins; they do not authorize additional
features or dependencies.

The [root `AGENTS.md`](../../AGENTS.md) with its
[detail](../../docs/AGENT-RULES.md) and the [Orbit `AGENTS.md`](../AGENTS.md)
own implementation policy: reference and dependency gates, proof tied to exact
commits, protocol exceptions, and the platform seam.
