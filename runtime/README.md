# Eon Runtime

The runtime library and canonical workspace protocol used by Eon and Venus.
Neither crate depends on the `eon` product crate.

| Package | Owns | Version |
|---|---|---|
| `eon-runtime` | Invocation, terminal lifecycle, session state, configuration parsing and generation identity | `0.1.0` |
| `eon-workspace-protocol` | EONW v53 types, the Reserved Stop and bounded codecs | `0.1.0` |

## Consumer boundary

Eon's actual executable calls `eon_runtime::run(inputs)`. The concrete root
exports construct `Inputs`, defaults and managed-program inputs. The
mechanism modules remain private. `run` returns the product label and exit
result. Eon retains process exit/error handling.
Agent attention consumes management v11's neutral background-process census.
On Linux one bounded worker validates the four measured Codex/ChatGPT helper
roles before excluding those processes from background interpretation. A
separate job, unknown identity or deadline miss keeps background. Darwin
keeps the raw-count interpretation. EON-C31 lists the support limits and
follow-ups.

The private CLI prints grouped Eon help for standalone `-h` and `--help`, and
one family's or command's lines of it after one or two command words,
with terminal-only color and concise usage errors; child options remain forwarded.

Popup configuration rejects Alt+Slash, reserved for the shortcut viewer, and
Alt+0 through Alt+9, reserved for tab positions, before creating session
state. A popup configured on Alt+H, Alt+J, Alt+K or Alt+L, reserved for moving
focus, loads without a key and logs a configuration warning naming the popup
and the key. A popup on the key of any other native binding takes that key.

Runtime parses `[bar] widgets` against the assembly-supplied widget names when
opening or reopening a window presentation and passes the list to Venus
unchanged; the version launch input, which carries the supervising product
version, goes only when the list names `version`.

Later tabs begin in the current user's native home directory, validated before
creation. Closing a pending tab's Files popup keeps the tab and starts its first
pane at that directory; an explicit tab close removes it without a replacement.
Initial session launch and explicit directory selection retain their own paths.
A failed first-pane fallback reports the error and leaves other tabs running.

Eon supplies its own product version, agent skill, chosen defaults, validated
component report, opaque executable paths, and immutable assembly contribution. The
runtime has no dependency on Eon, its component graph, validator, product
defaults, assets or Nix expressions.

Runtime hashes the supplied assembly contribution into a `g1-` build identity.
Full-Eon lifetimes have independently allocated `g1-` IDs, which Orbit terminal
records carry as their component generation. eonbase stays build-derived. The
contribution must cover the runtime and EONW source, as Eon's source-tree
digest does. Mutable configuration, live state and store/profile paths do not
become build identity. Orbit remains the terminal owner; Venus remains the
native presentation owner.

When an acquired Orbit dies without a final result, Runtime validates the dead
process and original Live record before retiring its exact residue. Healthy
terminals remain usable; owner loss is a local failure, not a successful Stop
or a fabricated terminal outcome.

A run that ends on its own while Stop holds it publishes its own `NaturalExit`
tombstone and closes its lease without a reply (ORB-C13).
`sessions::stop_managed_sessions` reconciles such a run as an exit and leaves
it out of the stopped IDs (EON-C15, EON-C8), but only when the lease closed
before the reply's first byte. A reply cut short, malformed or refused is not
such a close.

New terminals share a fifteen-second spawn, Ready and lease deadline. A failed
start gets a fresh five-second rollback deadline. Marked or published runs
remain management-only: unconfirmed cleanup retains the Child for reaping
outside workspace topology, and never authorizes fallback signals or automatic
command replay. The canonical protocol crate supplies the lifecycle budgets
consumed by Runtime and Venus; EONW and Reserved Stop bytes are unchanged.

Each popup Start consumes its `terminal-N` and endpoint, even on a retarget
timeout. The shared [`start_popup`](crates/eon-runtime/src/workspace.rs) path
handles failure. Successful registration assigns the popup instance ID (`uN`).

Runtime gives an ordinary pane close one fifteen-second completion budget for
Stop and reconciliation. A close of the final tab's last pane uses the
five-second tab-close budget. Tab close and generation cleanup each retain
their own five-second budget. Orbit confirms the end of the exact run, and
Runtime reconciles that result before answering the waiting client. This
follows the [lifecycle reference route](../docs/REFERENCES.md#how-should-eon-separate-live-terminal-continuity-from-workspace-reconstruction-after-the-terminal-owner-exits)
and the division of authority in [systemd v257's synchronous job wait](https://github.com/systemd/systemd/blob/v257/src/systemctl/systemctl-start-unit.c).

Eon's `eon/crates/eon/src/product.rs` supplies the concrete inputs and
`eon/crates/eon/build.rs` digests the source tree into the assembly
contribution.
Consumers in this workspace use path dependencies; crates are not published to
a registry. Eon owns product composition and distribution.

CodexBar CLI owns Codex and Claude quota collection and credential access.
Eon supplies its opaque executable path. Independent workers use explicit Codex
CLI and Claude OAuth sources, with no browser fallback or inference. Each read
has a ten-second deadline, 64 KiB output cap and process-group cleanup; Codex
reads start at least one minute apart and Claude reads at least five minutes
apart. Raw provider JSON and identities are discarded.
Supervisors share one Claude read every five minutes through a locked schedule
beside the stored readings; one that cannot use it keeps its own. After the
provider refuses a Claude read (for example a rate limit), the next one waits
five minutes plus up to one minute of jitter when it is the first refusal since
a successful read, then 30 minutes after a second refusal, an hour after a
third and two hours after each later one, until a read succeeds.

Runtime validates timestamps, actual periods and percentages, rounding remaining
percentages down once. Failed reads keep last-good facts unchanged;
observations become stale after one hour and disappear after 24 hours.
Windows disappear at a supplied reset; missing reset times remain unknown.
Successful missing quota clears prior facts.
Eon's [EON-C27](../docs/CONTRACTS.md#eon-c27--agent-subscription-quota-collection)
owns product policy and installed acceptance.

EONW v53 carries restored, degraded and stopped workspace state, including inert
tabs and missing popup catalog entries.

Google quota has independent optional Snapshot fact and failure slots.
Its fresh/stale reading carries at most six windows, all scoped by the exact
Google model group, with only 300/10080-minute periods and unique scope/period
pairs. Scope and value/reset bounds are canonical. EONW timestamps are Unix
seconds; CLI JSON projects milliseconds. Runtime collects Google only when an exact Google selector is listed, including
an unreported scope. All active groups reach Snapshot and CLI JSON regardless of
selection; Venus shows the selected active windows as Google chips.
The collector resolves agy through absolute PATH entries only, runs it with
`-p /usage --output-format json` and admits a read by its report alone, with no
version check (EON-C27). The usage command has a ten-second deadline and a
64 KiB stdout cap, null stdin,
sanitized session context, private empty cwd and process-group cleanup. No
inference or alternative source is attempted. agy owns authentication; Eon never
reads credentials or changes provider settings.
Google explicitly reuses Claude's schedule/backoff implementation through its
own slot policy and separate stored schedule. The versioned stored reading
retains normalized last-good facts across supervisors and restart. Failure keeps
facts; valid empty clears them. Unlisting cancels the worker and clears memory,
while disk retention and minimum spacing remain. Google follows the same
one-hour stale / 24-hour expiry and per-reset window expiry policy.
Codex/Claude provider bounds stay unchanged.

## Protocol

EONW is the workspace protocol at version 53 in
`crates/eon-workspace-protocol/src/v53.rs`. Every message starts with a
12-byte header followed by its payload, and the six-byte prefix layout is
fixed (`EONW` and little-endian `u16` wire revision), while Reserved Stop uses
version zero (EON-C11). The envelope limit is 2 MiB
except the `History` response, which carries up to 8 MiB of text plus framing
(EON-C10). The frozen Reserved Stop in
`crates/eon-workspace-protocol/src/stop.rs`
remains usable across versions, and no revision changes its bytes or the
six-byte prefix (EON-C11). EONW v53 retains tagged session selectors and typed
IDs. A different wire version is rejected, never reinterpreted, and live
generations are not stopped by a wire upgrade. The CLI inspects supervisors
at its own EONW version, lists any other as incompatible and stops every one
with the Reserved Stop. Column closes always require consent bound to the
generation, exact run IDs and close scope (EON-C8, EON-C10). Recovery refuses
surviving hosts without identity records and never backfills them (EON-C11).
Reload follows EON-C11, and ordinary presentation after Reload or clean
detach can reuse the last accepted Venus in that supervisor.

## Packages

Runtime and codec have separate package manifests and version owners. Runtime
depends on the in-tree `eon-workspace-protocol`, `eon-orbit-protocol` and
`eon-process` crates, plus `eon-test-support` for tests.

EONW's complete package under `crates/eon-workspace-protocol/` is its
`Cargo.toml` and its tracked files `src/lib.rs`, `src/ids.rs`, `src/launch.rs`,
`src/shortcuts.rs`, `src/stop.rs`, `src/update.rs`, `src/update/tests.rs`,
`src/v53.rs`, `src/v53/subscription.rs`, `src/v53/tests/laws.rs` and
`testdata/google-quota-selectors.json`. `src/v53.rs` defines `VERSION = 53`
and the bounded EONW v53 codec, with `src/v53/subscription.rs` carrying the
EON-C39 subscription messages. `src/update.rs` owns the independent EONU
version 1 update control format (EON-C11). The remaining modules hold the
canonical identity grammar in `src/ids.rs`, the Venus launch boundary in
`src/launch.rs` and shared shortcut descriptors in `src/shortcuts.rs`, with
tests in `src/update/tests.rs` and `src/v53/tests/laws.rs` and the quota
selector fixture in `testdata/google-quota-selectors.json`. The package has no
runtime dependencies or feature declarations, uses `proptest` only for tests,
has no build script and uses no workspace-inherited settings.

Runtime evolution has one owner here. Eon owns product composition and
installed-product proof.

## Development

Use Rust 1.95 or later. From the repository root:

```sh
cargo fmt --check -p eon-runtime -p eon-workspace-protocol
cargo check --locked -p eon-runtime -p eon-workspace-protocol
nix develop -c eon-test -p eon-runtime -p eon-workspace-protocol
cargo clippy --locked -p eon-runtime -p eon-workspace-protocol --all-targets -- -D warnings
```

`eon-test` runs the tests in the isolated sandbox that `nix/test-sandbox.nix`
defines.
Tests use independent supplied inputs. Eon's actual executable integration
tests stay with Eon in `eon/crates/eon/tests`.
The composed product is proved on x86_64 Linux native Wayland. On Apple Silicon
macOS, Eon is a preview; the [README](../README.md#status-and-limits) lists its
known issues.

The CLI writes JSON with serde. `crates/eon-runtime/src/workspace.rs`'s `object!`
macro writes an object as an anonymous `#[derive(Serialize)]` struct, so its
keys keep the written order (serde_json's `Map` sorts them, since
`preserve_order` is off).
`json_text` serializes through a `Formatter` that writes every control
character except line feed, carriage return and tab as `\u00xx`, so DEL and C1
in its output cannot drive a terminal, and writes popup margins as Rust prints
them. The quota facts, set-aside's `validation_error`, `eon keys --json` and
the column-close refusal keep serde_json's default escaping, which passes DEL
and C1 through.

## License

[Apache-2.0](LICENSE), with the attribution in [NOTICE](NOTICE).
Eon assets and their unrelated third-party notices are not part of this source
library.

## Running-window cache

Full-Eon supervisors cache the running-windows summary off the control loop.
An existing loop tick checks directory mtimes and held lifecycle locks at most
once per second; unchanged fingerprints send no requests. The worker blocks on
a channel, probes peers in batches of at most 32 with one-second
per-peer deadlines, and keeps its previous result on a scan error, retrying at
the next gate. Discovery opens existing locks read-only and never cleans up
another generation. The owner updates its generation directory mtime when its
name or terminal count changes so peers can observe those changes without an
idle polling worker.
Compatible terminal-only supervisors have no session name and are excluded,
including when an explicit `EON_RUNTIME_DIR` is shared with full Eon.
Discovery retains inactive generation watch identities so a supervisor recovered
in an existing directory is found again. When a blocked control loop resumes,
its one-second gate publishes readiness and refreshes its cached peer health;
healthy idle supervisors do not send periodic health probes.
Queued control requests run without an idle sleep between them, so simultaneous
peer inspections can meet their one-second deadlines. The idle loop retains its
25 ms sleep; snapshot building never performs discovery.
The worker publishes its pre-probe fingerprint with the inventory, avoiding a
second scan solely because new watch identities were discovered. Unsafe entries
are skipped with one diagnostic; a failed scan invalidates its fingerprint so
it cannot freeze the last result. Lifecycle lock reads are nonblocking.
