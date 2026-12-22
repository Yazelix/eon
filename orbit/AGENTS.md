# Agent Guidelines for `orbit/`

These directory-local rules add to the repository root `AGENTS.md`, which
holds the protocol import and the repository-wide rules. Do not edit this
generated file directly. Edit `.agent-protocols.local.md` in this directory,
then render from the pinned source.

Orbit is Eon's terminal-session engine: the `eon-orbit` server, a Rust
host with a Bend policy worker, the standalone `eon-orbit-protocol` crate (ORBS
and ORBF), and the `orbit-governance` tool.

## Terminal authority

Orbit owns a real PTY process and the sole authoritative libghostty terminal
state. The process survives graphical-client exit or disconnection while Orbit
remains running. `ORB-C3` and `ORB-C13` bound which clients may attach and
manage a session. Attachment supplies one coherent complete host-authored
structured presentation frame followed by ordered frame revisions. The client
sends semantic input; Orbit encodes it against authoritative terminal state and
alone answers terminal queries.

Clients never reconstruct terminal authority from Formatter output or raw PTY
bytes. The presentation boundary accounts explicitly for rich terminal state,
such as styled graphemes, cursor, title, hyperlinks, and graphics resources or
capabilities, rather than becoming a plain-text grid ceiling. Persistence
across Orbit or machine restarts is outside the contract.

## Fixed boundaries

Orbit serves one terminal per session over a local Unix socket, only to the
clients `ORB-C3` and `ORB-C13` admit; multiplayer is a deliberate non-goal.
Orbit has no remote transport, Zellij compatibility, layouts, tabs, plugins, or
configuration framework. Broaden these only by explicit user decision.

Classify every `eon-orbit-protocol` change as compatible or breaking and name each
known consumer: Venus, Eon Runtime, Eon, and outside embedders (`ORB-C19`).
Breaking changes, adapters, and compatibility windows need an explicit user
choice. A consumer reports missing state or capability to Orbit instead of
compensating for it.

## Host and worker

The Bend worker decides every answer and the Rust host carries it out;
`docs/HOST.md` owns their protocol and `src/boundary.schema` (`orbit-boundary`
checks generated files). Orbit has no C of its own (user decision, 2026-10-17):
add no C and no custom Bend effect; the worker uses only Base's `File` effects.
Read `docs/BEND.md` before writing Bend and add lessons there. The user owns
`LAWS.bend`: show any new or changed law to the user before relying on its
`PROOF.bend` proof (`orbit-laws`, `docs/BEND.md`); each law gets a sensitivity
check breaking the policy in a scratch copy so the proof fails.

Keep `docs/BEHAVIOR.md` present-tense with each claim's real-PTY check, unit
test, or proof and any sensitivity check. Run `eon-bench orbit` throughput
measurements only on a quiet machine (check `/proc/loadavg`;
`../docs/DEVELOPMENT.md` documents `--max-load`) and record load beside results.

## Platform seam

Orbit runs on x86_64 Linux and, under `ORB-C14`, Apple Silicon macOS
(`VEN-C16` and `EON-C7` record Venus's and Eon's status; see
`Platform Discipline`). Keep PTY creation, process groups, signals, polling,
fd flags, socket paths/permissions, and platform EOF/error behavior behind one
narrow seam; keep Darwin mechanics to what `ORB-C14` requires and add no
speculative trait hierarchy, second owner loop, or other platform backend.

## Clean-room rule

Mars and Mars Next are behavioral references only. Do not port, copy, or adapt
their code or architecture. To reuse a piece, first state the contract it
satisfies and why a smaller implementation is insufficient, then let the user
choose.

## Contracts, crates, and test doubles

Index only user-visible behavior, correctness boundaries, ownership invariants,
and interfaces as `ORB-C*`, never functions, modules, dependencies,
configuration literals, individual tests, or speculative features.
`docs/CRATES.md` owns accepted crate decisions; studying a crate does not approve it.

A diagnostic client, recorded-frame corpus, or fake child process proves only
the boundary it exercises and never becomes another backend or owner. Test
clients consume the canonical wire representation, with no second handwritten
schema and no raw PTY reparsing. Mark lossy projections: a text projection
cannot prove `ORB-C6` rich-presentation fidelity.

Name Superlogical's published first product `Superlogical Rex` (`Rex` once
introduced); do not invent another name or research codename.
