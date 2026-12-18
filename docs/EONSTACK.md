# Eonstack

Eonstack is the set of open protocols Eon runs on, from the terminal's wire
formats to the rules its agents follow and the bench that tests them.

Eonstack is a plain index of how Eon and its agent fleet are built and run.
Each protocol keeps its own owner file, its own version and its own checker,
and Eonstack points to them without copying wire or tool version numbers. The
owner files and crates named below are the single source of truth for current
versions.

Some agent platforms switch models turn by turn on their own servers. In
Eonstack every agent runs a model you chose, on your machine, and you can see
which one.

## Public protocol families

| Family | Members | Owner file | Version location | Checker |
| --- | --- | --- | --- | --- |
| Product contracts | `EON-C`, `VEN-C`, `ORB-C` | [docs/CONTRACTS.md](CONTRACTS.md), [venus/docs/CONTRACTS.md](../venus/docs/CONTRACTS.md), [orbit/docs/CONTRACTS.md](../orbit/docs/CONTRACTS.md) | Stable IDs, status and "Amended on" lines in each index | Each contract's Proof field names its checks and evidence |
| Wire and file formats | `EONW`, `ORBS`, `ORBF`, `ORBM`/`ORBR`, `EONU`, `EONR`, `EONI` | [orbit/docs/PROTOCOL.md](../orbit/docs/PROTOCOL.md), [docs/ARCHITECTURE.md](ARCHITECTURE.md), [runtime/README.md](../runtime/README.md), [checkpoint.rs](../runtime/crates/eon-runtime/src/checkpoint.rs), [identity.rs](../runtime/crates/eon-runtime/src/generation/identity.rs) | 4-byte magic plus an exact integer version in each owner crate, while [components/eon-v5.json](../components/eon-v5.json) pins only the cross-component ORBF, ORBS and EONW versions | Workspace contract and protocol tests |
| Agent bench | `eon-bench-config/2`, `eon-bench-task/1`, `eon-bench-trial/1`, run and grade rows, review-tier eval cases | [docs/BENCH.md](BENCH.md), [record.rs](../lab/agent-bench/src/record.rs), [trial.rs](../lab/agent-bench/src/trial.rs), [rows.rs](../lab/agent-bench/src/rows.rs), [cases.toml](../lab/review-tier/evals/cases.toml) | `name/N` schema IDs in each owner file, and case IDs in `cases.toml` | `agent-bench trial check`, `review-tier eval check`, and the `check_run` and `check_grade` row validators in `rows.rs` |
| Eon agent | `eon agent` (the `eon-agent` crate, published as `rota-cli`) and its request inbox | [eon/crates/eon-agent/README.md](../eon/crates/eon-agent/README.md), [src/inbox.rs](../eon/crates/eon-agent/src/inbox.rs) | Cargo version in [Cargo.toml](../eon/crates/eon-agent/Cargo.toml) for the tool, and the inbox `schema` field for its request records (the inbox is nameless today) | Crate tests under `eon/crates/eon-agent/tests` |

The private fleet procedures index stays in private fleet history:
`FLEET-DECIDE`, `FLEET-SD`, `FLEET-RELAY`, `FLEET-TRIAL`, `FLEET-BEAD`,
`FLEET-PLAN`, `FLEET-REVIEW`, `FLEET-LAND` and `FLEET-PACE` are stable IDs
tracked there, while the public Atlas describes the method.

## Upstream dependency

**Starcompass** is an upstream dependency, not a member of Eonstack. It is the
public `AP-*` agent-rules protocol with integer versions and SHA-256 hashes,
imported through [AGENTS.md](../AGENTS.md) and
[docs/AGENT-PROTOCOLS.md](AGENT-PROTOCOLS.md), and it serves projects outside
Eon.

## No release number

Eonstack has no release number of its own because each protocol keeps its own
version, owner and checker. Revisit that choice when someone outside the
maintainer machine adopts several Eonstack protocols together, using dated
opt-in sets like Rust editions.
