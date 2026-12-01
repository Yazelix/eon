# Eon Runtime

The runtime library and canonical workspace protocol used by Eon and Venus.
Both crates build and test without the Eon crates.

| Package | Owns | Version |
|---|---|---|
| `eon-runtime` | Invocation, terminal lifecycle, session state, configuration parsing and generation identity | `0.1.0` |
| `eon-workspace-protocol` | EONW v52 types, the Reserved Stop and bounded codecs | `0.1.0` |

## Consumer boundary

Eon's actual executable calls `eon_runtime::run(inputs)`. The concrete root
exports construct `Inputs`, defaults and managed-program inputs; the ten
mechanism modules remain private. `run` returns the product label and exit
result. Eon retains process exit/error handling.
Agent attention consumes management v10's neutral background-process census.
On Linux one bounded worker validates the four measured Codex/ChatGPT helper
roles before excluding those processes from background interpretation. A
separate job, unknown identity or deadline miss keeps background. EONW stays
v41; Darwin keeps the raw-count interpretation. EON-C31 lists the support
limits and follow-ups.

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

Eon's `eon/crates/eon/src/product.rs` supplies the concrete inputs; its
`build.rs` digests the source tree into the assembly contribution.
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

EONW v40 adds the `ReloadPresentation` lifecycle action and the presenting
Venus path in `Runtime`. EON-C11 owns its exact-version, focused-window
replacement and rollback rules.

EONW v52 carries restored, degraded and stopped workspace state, including inert tabs and missing popup catalog entries. EONW v51 added named keys to the terminal send request (EON-C36).
EONW v50 adds the Files reveal request (EON-C10).
EONW v49 carries window input-lock actions, the accepted toggle chord and live
input-lock state.
EONW v48 snapshots report the fixed shortcuts released to terminal input.
EONW v47 put both pane creations on one request with an optional tab:
an empty argv starts the default pane, a command runs as an exact argv for a
calling terminal, and a named tab of the addressed session replaces the
caller's or active tab without changing the active tab or shown session. The
v46 requests are rejected, never migrated.

EONW v46 adds creation-only `InvokeIntent::Show` with no expected instance.
Runtime can create in any addressed tab without changing the session's active
tab or shown session. Exact popup-ID focus selects the existing terminal without
launching, retargeting, switching the Files pair or sending picker input. A
covering transient refuses both paths; Scrollback Show and exact focus obey
`agents.terminal_access` even without a calling terminal. The previous v45
requests are rejected, never migrated. `eon popup show ENTRY [--tab TAB]`
creates only when absent, and `eon focus uN` selects an exact instance.
CLI and isolated installed proof are recorded by `eon-agent-parity-a9g0.1.2`,
including background Show, exact popup focus and covering-transient refusal.

EONW v45 carries ordinary session keyboard focus and canonical native focus
reports. The existing send action distinguishes explicit terminal IDs from the
opt-in focused target, with an expected terminal for delayed Enter. Unknown
window focus is nullable; stale or nonterminal focus refuses a focused send.

Since EONW v44, `generation`, `created_build` and `active_build` are separate in
public snapshots and lifecycle inspection, with per-run launch inventory and
the `updating` subscription End value. Full-Eon windows retain a private format-1 `identity`
record binding lifetime, creation build, active build and optional launcher.
It commits before fresh hosts start; recordless surviving hosts retain exact-run
recovery without backfilling the record. Bare launch selects the invoked active
build under namespace arbitration, reuses its sole validated live/recoverable
lifetime or allocates a fresh ID, and refuses ambiguity. Caller-free control
prefers the sole active-build match, otherwise the sole live lifetime. Explicit
attach recovers a retained exact lifetime through its active launcher. In-place
Update remains planned. Reserved Stop stays byte-identical.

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
own slot policy and separate `google.schedule`. The versioned `google.json`
retains normalized last-good facts across supervisors and restart. Failure keeps
facts; valid empty clears them. Unlisting cancels the worker and clears memory,
while disk retention and minimum spacing remain. Google follows the same
one-hour stale / 24-hour expiry and per-reset window expiry policy.
Codex/Claude provider bounds stay unchanged. The prior wire version is rejected,
never reinterpreted, and live generations are not stopped by a wire upgrade.

EONW v42 carries an optional pane tag separately from its pinned name. Rename
actions distinguish omitted tags (preserve), empty tags (clear), and set tags.
Runtime validates the complete mutation before changing either field. Pane JSON,
subscription snapshots and gaps, and pane-renamed events carry the nullable tag.
Tags require a fresh window with matching Runtime, CLI and Venus.

EONW v41 keeps the v40 layout and distinguishes `eon edit`'s Editor-popup
result from the earlier assumption that an edit creates a pane. The supervisor
owns the editor's private socket exchange; command and socket never cross EONW.

EONW v39 adds `CloseColumn` and `Confirm`: Runtime always asks, binds consent
to generation, exact run IDs and the end (column, session or window), and
never stops an unlisted run. `eon column close PANE --yes [--json]` uses this
boundary; without `--yes` it reports the scope and refuses without reading
stdin. A late-ready unlisted run leaves the window for an explicit Stop.
`SetSidebar` lets show/hide set Runtime's value directly; a disabled workspace
sidebar accepts Hide unchanged and rejects Show and Toggle. Eonbase retains
`session-unavailable` for all workspace actions.

EONW v38 adds persistent session IDs to ordinary and subscription snapshots
and session events, and typed selector/ID targets for inspect, switch, rename
and close (EON-C38). The host registry stores only identity and optional name;
window membership stays with each supervisor. Recovered members remain usable
with a null ID while registration is pending or failed, with a bounded nullable
`registration_error`. Confirmation emits `session-registered`; failure emits
`session-registration-failed`. Registry I/O runs on one worker; interactive contention
returns `registry-busy` before allocation, and inspection and Stop keep working.
Startup/recovery registration retries transient busy for up to two seconds on
that worker; interactive mutations remain immediate. Registry reads share a
lock. State-directory or worker setup failure is exposed on recovered members.
The registry is scoped to the current user's configured state directory.

EONW v37 removes the versioned Stop and its `Stopped` reply: every Stop is
the Reserved Stop in `src/stop.rs`, whose bytes, like the 6-byte prefix of
every EONW message, no revision changes (EON-C11). v36 changes no message
layout: session IDs become `sN` (were `wN`),
terminal IDs `terminal-N` (were `session-N`), the session error codes
`unknown-session`, `ambiguous-session`, `session-limit`,
`session-close-failed` and `session-unavailable`, an unknown terminal
`unknown-terminal` and one that fails to start `terminal-start`, and the
picker's popup entry `sessions`. v35 changes no message; its version tells a
later build that this build's `eon` takes `window stop ID` and
`window attach ID` (EON-C11, Delegation). v34 adds `EditTerminalHistory` and its `Editing` reply for
EON-C35's `eon pane history --edit`, which opens the history in a Scrollback
popup (EON-C10). v33 adds `ReadTerminalHistory` and its `History` reply for
`eon pane history`; that reply alone may exceed the 2 MiB message bound, up to
8 MiB of text plus its metadata, and only the CLI's reader admits it. v32
carries the `SendTerminal` force flag for EON-C36. v31 gives a
pending tab the tab's Files popup, the directory pair of EON-C18, instead of
a Project popup, removes `CommitDirectory`, and makes `SetTabDirectory` on a
pending tab commit the tab's first pane.
v30 adds the codec for the EON-C39 event subscription: a `Subscribe`
request with its filter and resume point, after which the connection carries
a `SUBSCRIBED` reply, one `TABS` message per workspace with admitted tabs,
then `EVENT` and `GAP` messages and a final `END`, each one frame. The
supervisor keeps each subscription's connection and writes to it without
waiting. v29 carries each window's busy terminals in its snapshot
and lifecycle inspection (EON-C11). v28 adds the running-windows summary and
supervisor name and start time (EON-C23). v27 adds a scope to quota windows
and each provider's last failed quota read (EON-C27). v26 adds terminal reads
and sends for EON-C35 and EON-C36: a request that reads a pane's or popup's
visible text in any session of the window, one that pastes text or sends
Enter to it, and their replies. v25 adds the window-wide
EON-C31 `attention_queue` in Runtime's total order; consumers never sort it.
v24 adds a directory-based tab launch request,
optionally carrying an exact argv from a calling terminal. v23 adds the background attention state, ranked
between working and idle.
v22 gives each workspace summary its attention rollup and recency rank. v21
gives each popup entry a shortcut, or none because the configuration
unbound it or because another entry holds its default shortcut. v20 adds the
ordered workspace summaries, shown and projected workspace
identities, create/switch/rename/close workspace requests, and pane labels,
nullable pins and `RenamePane`. Runtime observes existing ORBS metadata for all
workspace panes and owns label composition; clients render that bounded text. v19 adds the
attention `name`, the terminal title Orbit reports beside
the status records; v18 adds EON-C31 agent attention on panes, popups and
tabs, the window's sidebar visibility, and the sidebar and attention-focus
actions; v17 adds an
`Ended` reply to tab and pane close, sent when the close ended the window;
v16 lets both pane-create requests add a pane without taking focus; v15 adds
a request that runs an exact command in a new pane for a calling terminal; v14
adds a request that opens a file in a new editor pane; v13 lets a request name
its calling terminal; v12 adds a request that
moves the selected pane into the neighbouring column; v11 adds a request that
closes one pane by its stable identity; v10 arranges each tab's panes into up
to four columns; v9 permits genuinely absent provider resets, including stale
observations. Only v47 remains: the CLI
inspects supervisors that use it, lists any other as incompatible and stops
every one with the Reserved Stop, and ordinary presentation remains bound to the
original exact executable; explicit Reload follows EON-C11.

## Packages

Runtime and codec have separate package manifests and version owners. Runtime
depends on the in-tree Orbit protocol crate.

EONW's complete package is its Cargo manifest, `src/lib.rs`, `src/stop.rs`,
`src/v47.rs` and its `src/v47/subscription.rs` module. It has no external dependencies,
feature declarations, build script or workspace-inherited settings.

Runtime evolution has one owner here; Eon owns product composition and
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

The CLI writes JSON with serde. `workspace.rs`'s `object!` macro writes an
object as an anonymous `#[derive(Serialize)]` struct, so its keys keep the
written order (serde_json's `Map` sorts them, since `preserve_order` is off).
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

## LOC scorecard

Tracked handwritten text and code; excludes Git data, lock files and generated
artifacts.

| Surface | Lines |
|---|---:|
| Rust source and tests | 13,601 |
| Cargo manifests | 24 |
| Agent guidelines | 37 |
| README | 127 |
| License and notice | 209 |
| **Total** | **13,998** |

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
