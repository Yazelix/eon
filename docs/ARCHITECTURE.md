# Architecture

## Product boundary

Eon owns product composition and distribution. It ships
Eon as the full managed product and eonbase as the reusable terminal product
while preserving the boundaries of the projects it composes.

This repository holds Orbit, Venus, Eon Runtime with EONW, and Eon as one Cargo
workspace. The [component manifest](../components/eon-v5.json) names each
in-tree component's workspace path and each external source's exact revision;
the [runtime library boundary](#runtime-library-boundary) records the runtime
seam.

| Repository | Subsystem owner | Owns | Eon consumes |
|---|---|---|---|
| Eon (`orbit/`) | Orbit | Persistent terminals, PTYs, terminal state, attachment, transport | A versioned session and attachment contract |
| Eon (`venus/`) | Venus | Native windows, surfaces, input, rendering, desktop integration | A versioned client artifact and launch contract |
| Anima | Anima | Terminal animations, style selection, input dismissal, and playback timing | A pinned executable for startup, CLI, and transient popup |
| Nushell | Nushell | Shell language, execution, and native configuration | A pinned shell artifact and vendor-autoload input |
| Starship | Starship | Prompt rendering, native modules, and configuration discovery | A pinned prompt artifact and guarded native initialization |
| Zoxide and fzf | Zoxide and fzf | Directory ranking, storage, shell integration, and interactive fuzzy selection | Pinned artifacts, generated Zoxide initialization, and the quick-search command boundary |
| Helix | Helix | Editing, language integration, editor state | A relocatable editor artifact and explicit configuration inputs |
| Yazi | Yazi | File management and navigation | A relocatable file-manager artifact and launch contract |
| LazyGit | LazyGit | Git TUI behavior and configuration | A pinned executable and native configuration inputs |
| Ratconfig | Ratconfig | User-facing configuration editing | A schema-aware configuration artifact and output contract |
| Eon | Eon orchestrator | Eon and eonbase assembly, version, defaults, component selection, updates, integration checks, distribution | In-tree subsystems, exact external revisions, and their declared artifacts |
| Eon (`runtime/`) | Runtime library and EONW | Invocation, terminal lifecycle, session topology, strict configuration parsing, generation identity and canonical EONW codecs | In-tree runtime and canonical codec packages |

Rune is Venus's only native host (`eon-yp6vg.54`). Eon's fork,
`Yazelix/eon-rune`, runs on Eon's pinned `winit` and provides native windowing
and the AccessKit tree. Venus retains the terminal grid and painted chrome
including the Eon Bar and Agents sidebar. Releases through `v0.1.29` use the
earlier direct Winit host. See the [Rune dependency](../venus/docs/CRATES.md#rune-dependency)
and [staged renderer migration](#path-to-rune-only-rendering).

Nova stays independent. Eon may reuse proven ideas from Nova through explicit
contracts, but the repositories do not share release identity or require each
other at runtime.

## Naming boundary

Public documentation presents the full composition as **Eon** and its reusable
terminal product as **eonbase**. Their only command spellings are `eon` and
`eonbase`. A **session** contains **tabs** and **panes**. Each tab groups
panes around a launch directory and arranges them in up to four side-by-side
**columns**, each a vertical stack with one expanded pane; a pane is a view of
a persistent **terminal**.
Orbit owns that terminal's process, PTY and terminal state. Detaching its window
(Alt+Shift+D) keeps the terminal; closing the window or explicitly stopping it
ends the terminal.
Under [EON-C33](CONTRACTS.md#eon-c33--several-sessions-in-one-window),
an Eon **window** holds one or more sessions and shows one at a time;
switching the shown session keeps every terminal running. A session may
have a name, but its `sN` identity identifies it.

Product text uses these terms without requiring subsystem names. Each terminal
has a `terminal-N` identity, which also names its Orbit socket
(`terminal-N.sock`). In CLI JSON, `session` names a session and `terminal` a
terminal; Orbit socket paths and raw EONW, ORBS, ORBF and ORBM frames are
INTERNAL component interfaces that CLI output omits (EON-C10).
[ORB-C19](../orbit/docs/CONTRACTS.md#orb-c19--standalone-embedder-distribution)
names the Experimental exceptions for apps that embed Orbit outside Eon.
Orbit calls one terminal's run a Session. Eon product text says
terminal. Protocol names remain unchanged.

Documentation names the subsystems **Orbit**, **Venus** and **Eon Runtime**
when ownership matters; engineering documentation may say **Eon orchestrator**,
**Venus client**, and **Orbit terminal runtime**. Venus and the Orbit inside
Eon are subsystems, not additional public products. The standalone Orbit
libraries are a separate product for outside embedders (ORB-C19).

Platform qualifiers describe Eon rather than Venus. Use **Eon for desktop** for
the implemented desktop surface. If later surfaces are implemented, use **Eon
for mobile** and **Eon for the web**, with `eon-mobile` and `eon-web` as their
repository names.

## Sequencing

Coupled greenfield projects make simultaneous dogfooding expensive. Eon
therefore uses one active implementation frontier:

1. Orbit proves its persistent local terminals, attachment, and client-facing
   protocol against a simple reference client.
2. Venus proves its native graphical interaction against an accepted Orbit.
3. Eon composes accepted Orbit and Venus with its managed interactive
   environment and Ratconfig through Nix.

This order lets each project use a substitute peer. Orbit can use a small CLI or
test client before Venus exists. Venus can use recorded protocol fixtures and a
reference Orbit server before Eon exists. Eon can use pinned component
artifacts and command-line checks before it gains a polished installer.

Nix is Eon's one composition channel and its first installation channel. From
v0.2.0 Eon also publishes a signed Nix-free Linux archive and installer, which
Nix builds from the same component graph
([distribution](DISTRIBUTION.md#goals)). Publishing any other channel needs
accepted delivery proof and a separate user decision.

The Apple Silicon macOS expansion reuses the same frontier: Orbit proves
`ORB-C14`, Venus extends `VEN-C16` against that exact revision, and Eon then
proves `EON-C7` through the canonical component graph. Later frontiers remain
planning-only while the preceding native proof is open.

## Ownership rules

Eon may adapt paths, environment, configuration, and process launch at its
boundary. It must not implement shell behavior, prompt rendering, directory
ranking, terminal parsing, multiplexer state, native rendering, editor behavior,
file management, Git TUI behavior, or a second configuration schema.

A cross-project defect belongs to the project that owns the violated contract.
Eon may pin a known-good revision while the owner fixes the defect. Compatibility
shims require an explicit user decision, a removal condition, and a bead.

EONW is the one versioned workspace boundary for independently released Eon
clients. Its dependency-free owner crate defines semantic actions, complete
snapshots, supervisor lifecycle results, structured failures, and bounded
framing. EONW v53 carries Eon-owned raw tab launch directories, each tab's
zero to four pane columns, each pane's semantic label, optional pin and tag,
the popup catalog, tab-scoped popup terminals, explicit retarget actions, which commit a pending tab, and
an optional pending tab's absent pane selection without interpreting Orbit
terminal metadata. Workspace and
lifecycle results are separate types, so the pinned
Venus consumer remains source- and wire-compatible with additive lifecycle
tags it never requests. The running Eon supervisor remains the only live
topology, action, launch-mode, presentation-process, and generation-lifecycle
owner; the CLI and Venus never infer state from each other, terminal output, or
the wire format. An idempotent presentation action sends one bounded private
presentation signal to the supervisor's live Venus child, or starts one replacement
after detachment with the supervisor's original native-decoration choice. Venus
alone translates that signal into a native presentation request.
A side-effect-free presentation-capability inspection leaves existing runtime
reports unchanged. In eonbase mode the same private EONW endpoint retains
lifecycle authority but returns `session-unavailable` to topology actions,
while Venus receives only Orbit's endpoint. EONW carries opaque Orbit endpoint
bytes but no terminal content, except a program's own bounded status report
text and its terminal's title (EON-C31), and, since v26, the visible text,
title and working directory that EON-C35 reads and the input that EON-C36
sends.

Since v20, `workspace` names the workspace described by `tabs` and `active_tab`,
and `active_workspace` names the one shown in the window. A request carrying a
validated caller projects that terminal's workspace; a request without a caller
projects the shown workspace. The four workspace requests operate on Runtime's
workspace set. The `eon session ls` and `eon session new|switch|rename|close`
CLI is their front end, and the Sessions picker (`eon-sessions`,
Alt+Shift+S) and the Commands session entries run that CLI as the popup's
caller.
`RenamePane` targets an explicit pane in that addressed workspace.
Runtime's independent read-only ORBS observers cover live panes, including
those in background tabs and hidden sessions. A stopped placeholder has no
process to observe. The live observers supply title/directory display data;
Runtime combines it with its pane pin and launch-directory context into `label`.
The pin is separate from terminal title and attention, follows the pane object,
and returns with that object on exact checkpoint recovery. Venus consumes the label without a
second metadata observer or naming policy.

EONW v53 is the current Eon source boundary. The CLI and codec share one
grammar for window, generation, session, tab, pane and popup IDs.
Session targets and subscription filters distinguish names, local IDs and
persistent IDs in tagged fields. Persistent IDs use `ps-` on the wire and
in CLI output. The registry and EONR retain the raw bodies. An independent
window is `w-` plus its existing eight hex digits. The CLI projects a
default-namespace lifetime as `w-g1-` plus its lifetime hex. Orbit owns the
grammar for terminal and run IDs. EONW carries them as bounded strings. Window snapshots carry the
input-lock state and toggle alongside v48's fixed-shortcut releases. Runtime
owns input-lock mutations and Venus applies the accepted state to native keys.
Both pane creations share one request with an optional tab, so `pane create --tab`
adds a pane to a named tab of the addressed session without changing the active
tab. v46 adds
creation-only popup Show
in any addressed tab and exact popup-ID selection, preserving the v45 keyboard focus inspection,
canonical native focus reports and focused send targets with guarded Enter.
v44 separates lifetime, creation
build and active build facts, adds retained-host inventory to Runtime, and
defines the `updating` End reason. Independent lifetime allocation and in-place
Update remain planned. v43 carries independent Google quota fact/failure slots
alongside Codex and Claude. v42 adds optional pane tags to rename actions,
pane data and pane-renamed events. v41 distinguishes popup edit
results from pane creation while retaining the v40 layout. v40 adds Venus-only reload and
the presenting Venus path to runtime inspection. v39 adds consent-bound column
close: Runtime answers with every run it would stop and only stops on matching
generation, run IDs and consequence, without a generation sweep. `SetSidebar`
sets the Runtime-owned visibility for state-naming commands. v38 carries
persistent session identities in ordinary and subscription snapshots and session events, and
typed selector/ID targets. v37 removes the versioned Stop
and its `Stopped` reply: every Stop is the Reserved Stop (`stop.rs`), whose
bytes, like the 6-byte prefix of every EONW message, no revision changes
(EON-C11). v36 changes no message layout: session IDs become `sN` (were `wN`), terminal IDs `terminal-N` (were
`session-N`), the session error codes `unknown-session`, `ambiguous-session`,
`session-limit`, `session-close-failed` and `session-unavailable`, an unknown
terminal `unknown-terminal` and one that fails to start `terminal-start`, and
the picker's popup entry `sessions`. v35 changes no message: its version
tells a later build that this build's `eon` takes `window stop ID` and
`window attach ID` in place of `stop GENERATION` and `attach GENERATION`
(EON-C11, Delegation). v34 adds `EditTerminalHistory` and its `Editing`
reply for EON-C35's `eon pane history --edit`. v33 adds
`ReadTerminalHistory` and its `History` reply for EON-C35, the one message
allowed past 2 MiB. v32
carries the `SendTerminal` `force` flag for EON-C36. v31 gives a pending tab the tab's
Files popup, the directory pair of EON-C18, instead of a Project popup, removes
`CommitDirectory`, and makes `SetTabDirectory` on a pending tab commit the
tab's first pane. v30 adds the codec for the EON-C39 event subscription: a
`Subscribe` request whose connection then carries a `SUBSCRIBED` reply,
`TABS`, `EVENT` and `GAP` messages and a final `END`, with a snapshot's tabs
split one workspace per `TABS` message so each fits the 2 MiB frame. The
supervisor keeps each subscription's connection and writes to it without
waiting, so a slow subscriber never delays its loop. v29 adds each window's
busy terminals (EON-C11). v28 adds the running-windows summary and supervisor
name and start time (EON-C23). v27 adds scoped quota windows and
each provider's last failed quota read (EON-C27). v26 adds `ReadTerminal` and
`SendTerminal`, which read a pane's or popup's visible text and paste text or
send Enter to it in any workspace of the window, with their `Text` and `Sent`
replies (EON-C35, EON-C36). v25 adds the window-wide EON-C31 `attention_queue`
in Runtime's total order. v24 adds `LaunchTab`, which starts a non-pending tab
at an explicit directory with the default pane or an exact argv from a calling
terminal, optionally preserving focus (EON-C10). v23 adds the background
attention state, for an agent that reported done or idle while processes it
started still run, ranked between working and idle (EON-C31). v22 gives each
workspace summary its attention rollup and its recency rank, which the
Sessions picker orders by and the Eon Bar label's badge reads (EON-C33). v21
gives each popup entry a shortcut, or none because the configuration unbound
it or because another entry holds its default shortcut (EON-C10). v20 adds the
window's ordered workspace summaries, shown identity and caller projection,
and requests to create, switch, rename and close a workspace (EON-C33). v19
adds the attention `name`, the terminal title that tells agents apart in the
sidebar (EON-C31). v18 adds EON-C31 agent attention: each pane and popup's
normalized attention with its most urgent record, each tab's rollup, the
window's sidebar visibility, and the `ToggleSidebar`, `FocusAttention`,
`NextAttention` and `PreviousAttention` actions. v17 adds one reply, `Ended`,
which answers a tab or pane close that stopped the window's last terminal,
since a snapshot cannot carry an empty workspace. v16 adds a focus flag to
both pane-create requests, so a pane can be added without selecting it or
dismissing the tab's popup. v15 adds one request that runs an exact argv, with
no shell, in a new pane, and the runtime accepts it only from a calling
terminal; it is the one request that carries a command. v14 adds one request
that opens an absolute file path in a new pane running the editor, which the
runtime chooses. Since v13 each request may name its calling terminal, whose
tab and pane replace the active selection for pane create, edit, move and
close actions and tab moves; the CLI sends the terminal's `EON_TERMINAL`,
Venus sends none, and the supervisor resolves it against its live Orbit runs.
v12 adds one request that moves the selected pane into the neighbouring
column; v11 adds one request that closes a pane by its stable identity. v10
arranges each tab's panes into up to four columns, each with one expanded
pane, ahead of the unchanged v9 snapshot of the flattened panes. The current
snapshot retains v6's optional, bounded Codex quota field with fresh, stale,
blocked, or unknown state and up to two normalized windows. Pinned CodexBar
CLI owns Codex and Claude collection; Runtime validates and ages its readings,
while Venus alone presents the optional chips. v9 permits absent provider
resets. Credentials, account identity, provider payloads, and provider
lifecycle stay out of EONW and Venus. v7 also permits distinct pending Project
pickers in separate tabs. Eon provides no version negotiation layer. Existing
live supervisors retain their generation until explicitly stopped; the updated
executable starts a separate generation. Composed activation requires an exact
v53 Venus consumer.

The optional Claude observation adds only bounded presentation facts. Under
EON-C27, pinned CodexBar collects it; Runtime owns bounded subprocesses,
validation, observation age and expiry, and Venus owns its native chips.
Credential contents, account identity and raw provider output stay
outside EONW and Venus.

Within one exact runtime generation, Eon consumes Orbit's canonical private
management records and lease stream. Orbit owns the `terminal-N` and `run-…`
grammars. EONW carries these IDs as bounded opaque strings. Runtime uses Orbit's
validators on focused-send and close-consent guards before dispatch, and checks
the complete live identity before acquiring a lease. It acquires every lease
before publishing EONW or Venus. Same-boot supervisor replacement retains
the exact Orbit runs and maps
their numeric terminal identities into one synthetic `t1` whose launch directory
is fresh replacement policy; it does not reconstruct prior topology or launch
directories. Whole-generation stop is EONW-owned product
policy routed through Orbit-owned Stop and terminal records. Venus is tied to
its Eon owner by a private stream and exits on owner EOF.

## Repository subsystem boundaries

Eon's internal boundaries follow owned invariants rather than delivery phases.
They route changes and audits without creating additional product scope.
Paths below are relative to the repository root.

### Product assembly

- **Owning surfaces:** `eon/crates/eon/src/product.rs` and
  `eon/crates/eon/build.rs`, which digests the source tree
- **Owns:** Product version, validated component facts, chosen shell/terminal/Anima
  and popup defaults, palette, Agent preference order, program fallbacks, opaque
  launch inputs, and the immutable assembly contribution to build identity
- **Invocation:** `main.rs` passes concrete inputs to `eon_runtime::run`;
  graph failures are consumed only at required preflight in private `cli.rs`

### CLI and executable boundary

- **Owning surfaces:** `runtime/crates/eon-runtime/src/cli.rs` and `eon/crates/eon/src/main.rs`
- **Owns:** `cli.rs` owns invocation selection, CLI argument and output projection, and
  managed-tool dispatch; `main.rs` owns executable composition and top-level error-to-exit
  mapping
- **Does not own:** Supervisor lifecycle, generation policy, EONW transport, session
  state, child mechanisms, or rendering
- **Agent parity:** The CLI is the agent's projection of every Runtime session action.
  Each EONW `Action` a client can send has a CLI command or a named exception;
  `runtime/crates/eon-runtime/src/cli/parity.rs` maps them, and its test checks
  each action's CLI path against the full index and checks how action commands
  parse. Venus-local view state is listed as an exception and has no EONW
  action. See [Humans and Agents](AGENT-RULES.md#humans-and-agents). Open
  gaps: `eon-agent-parity-a9g0`.
- **CLI discovery** draws on Git and GitHub CLI. One Runtime catalog feeds
  the common command list, full index and command-specific usage.

### Runtime and supervisor lifecycle

- **Owning surfaces:** `runtime/crates/eon-runtime/src/supervisor.rs`
- **Owns:** Launch mode, private configuration and product runtime roots, startup
  serialization, supervisor composition, presentation policy, and child
  lifecycle coordination
- **Does not own:** CLI parsing, generation discovery policy, EONW transport, Orbit terminal
  mechanisms, PTYs, terminal state, native rendering, persistent topology, or managed-tool
  behavior

### EONW transport

- **Owning surfaces:** `runtime/crates/eon-runtime/src/control.rs`
- **Owns:** Owned mode-`0600` endpoint validation, bounded client connection and
  length-delimited request/response I/O, listener lifetime, socket identity, protocol
  failure projection, and concrete client probes
- **Does not own:** Session or supervisor action policy, Orbit lifecycle, EONW values and
  codec, authorization, or rendering

### Generation lifecycle

- **Owning surfaces:** `runtime/crates/eon-runtime/src/generation.rs`
- **Owns:** Build identity hashing the supplied assembly contribution,
  independent full-Eon lifetime allocation and namespace arbitration,
  generation-directory projection, bounded discovery
  and classification, list output, explicit attachment selection, and validated owner-routed
  stop initiation
- **Does not own:** EONW transport, Orbit terminal lifecycle, component launch, topology, or
  CLI dispatch

### Orbit terminal lifecycle adapter

- **Owning surfaces:** `runtime/crates/eon-runtime/src/sessions.rs`
- **Owns:** Ready-claim authority, management-record and peer validation, lease acquisition,
  same-boot recovery, Orbit launch and rollback, management Stop, terminal-record and
  endpoint reconciliation, durable and transient terminal cleanup, and live terminal
  bookkeeping
- **Does not own:** Orbit-owned shutdown mechanics and terminal state, session topology,
  EONW transport, Venus presentation, or generation discovery

### Workspace state

- **Owning surfaces:** `runtime/crates/eon-runtime/src/workspace.rs`
- **Owns:** Live ordered tabs and panes, stable identities, authoritative tab launch
  directories, active selection, terminal-to-endpoint mapping, each pending tab's
  directory pair, deterministic recovered-terminal projection, semantic action
  results, and complete snapshots
- **Does not own:** EONW encoding, Orbit state, prior-topology persistence, shell-CWD
  inference, quick-search or Yazi rendering, or Venus geometry

### Session registry

`runtime/crates/eon-runtime/src/session_registry.rs` owns durable session IDs
and optional, non-unique names under `$XDG_STATE_HOME/eon/sessions`, with
`~/.local/state/eon/sessions` as the fallback. Its versioned allocator consumes
an ID durably before publishing a registration. Mutations use a stable private
lock, atomic file replacement and file/directory sync; reads validate the
whole registry without repairing it. A single Runtime worker performs registry
I/O while the control loop services other clients. Contention returns
`registry-busy` before allocation for interactive create/rename. Startup and
recovery retry transient busy results on that worker for up to two seconds;
list/lookup share a read lock. Registry setup failure is a recovered diagnostic,
independent of recovery and control binding. Registration precedes fresh terminal startup;
rename persistence precedes memory and events. Closing or pruning a member
retains its registration.

A window's `sN` maps explicitly to its persistent ID. The registry stores no
membership, layout, PID or liveness. Reconnecting to the same supervisor keeps
its mapping. Checkpoint recovery looks up the original registered IDs. Extras share a
fresh Recovered member. This member stays usable by its local handle
while registration is pending or failed: `persistent_id` is null and
`registration_error` carries any failure. Confirmation assigns a fresh ID to
the same member and emits `session-registered`; failure emits
`session-registration-failed`. Old registrations remain queryable and do not
imply recoverability. State is scoped to the current user's configured state
directory; different `XDG_STATE_HOME` values select different registries.

### EONW boundary

- **Owning surfaces:** `runtime/crates/eon-workspace-protocol`
- **Owns:** Versioned values, bounded message codec, validation, complete workspace
  snapshots, supervisor identity and capabilities, presentation and stop results, and
  structured failures
- **Does not own:** Live topology, lifecycle policy, transport ownership, authorization, or
  rendering

### Component graph

- **Owning surfaces:** `components/eon-v5.json` and `eon/crates/eon-manifest`
- **Owns:** Stable component identity, the targets each component supports,
  compatibility requirements, abstract artifact declarations, graph validation, and
  version reporting
- **Does not own:** Resolved package paths, launch policy, or package construction

### Managed environment

- **Owning surfaces:** `runtime/crates/eon-runtime/src/managed_environment.rs` and `nix/shell-environment.nix`
- **Owns:** Stable managed command names, private configuration projection, strict
  configuration parsing, validation and overrides of assembly-supplied defaults;
  Nix generates the selected tools' startup files
- **Does not own:** Shell, prompt, editor, file-manager, or Git-TUI native behavior
- **Configurability:** Runtime is the only configuration parser. Venus and
  Orbit receive resolved values as launch inputs or over EONW and parse none.
  Each user-visible value must be a documented setting or recorded as fixed
  with a reason. See
  [Configurability](AGENT-RULES.md#configurability). Open gaps:
  `eon-configurability-qkq8`.

### Remote build execution (`eon-boat`)

- **Owning surfaces:** `eon/crates/eon-boat` (Linux-only, opt-in)
- **Owns:** `[slots.boat]` configuration validation, command-shape routing
  (`NixGate`, `CargoBuild`, `CargoClippy`, `EonTest`, `EonDarwinClippy`),
  remote Boat VM provisioning, up to three parallel remote leases, run
  receipts, log and result collection, budget/teardown bounds, and VM
  retirement
- **Does not own:** Slot admission, local queueing, or quiet-window policy
  (the local slot scheduler in `rota` remains the admission owner), macOS
  execution, or product runtime state

### Nix composition

- **Owning surfaces:** `flake.nix`
- **Owns:** In-tree workspace builds, exact external source resolution, opaque launch-path injection, full Eon
  desktop packaging, and the slim eonbase package
- **Does not own:** Runtime product semantics or a second component graph

The supervisor is the composition root for runtime policy. An opaque source-
and-graph digest identifies its build; an independent lifetime ID selects its
private generation directory. Bare launch selects by active build under a
namespace lock, reusing the sole validated owner or allocating a fresh lifetime.
Candidate directories
locate control endpoints, but only a bounded EONW response establishes live
identity and capabilities. A bare launch never adopts or stops work controlled
by another build. Session and lifecycle state cross process boundaries only through
EONW for Eon clients; canonical Orbit management records and leases remain the
private child-lifecycle boundary. Nix resolves the canonical component graph and
injects paths without becoming a runtime owner. A subsystem review includes its
direct callers and consumers; a repository-wide integration review reconciles
invariants that cross these boundaries.

## Runtime library boundary

**Status: in-tree composition on x86_64 Linux native Wayland.** Eon and
eonbase build Eon Runtime, EONW, Orbit and Venus from this workspace.

Eon's actual executable and Nix packager consume the in-tree runtime library and
codec as an in-process Rust library, with no daemon or IPC boundary between
them. Invalid graph or package inputs fail at their required boundary.

### Ownership and invocation

| Owner | Responsibility |
|---|---|
| Eon | Product contracts/version/default values, actual executable and exit/error mapping, canonical component graph and `eon-manifest`, assets, component selection, Nix translation and distribution |
| `eon-runtime` | The `attention`, `cli`, `quota`, `control`, `generation`, `managed_environment`, `running`, `sessions`, `supervisor`, `windows` and `workspace` mechanisms, private state/invariants and one strict config parser |
| `eon-workspace-protocol` in `runtime/crates/` | Canonical EONW package/API/codec v53 (package `0.1.0`, Rust `1.95`, Apache-2.0) |
| Orbit and Venus | Their terminal and native-client authority |

Eon calls one concrete library entry point. Runtime handles invocation selection,
CLI projection and managed dispatch; Eon's real `main` retains process exit
mapping. Public inputs carry product
data, not access to private runtime operations. Rust type and function spellings
remain implementation choices; the repository revision defines the accepted API
pair.

| Eon-supplied input | Required meaning |
|---|---|
| Product version | Version from `eon/crates/eon/Cargo.toml`, used by CLI and EONW runtime diagnostics; library and codec versions retain their own Cargo owners |
| Fallible validated component facts | The sole graph validator's report |
| Agent skill | `eon/skills/eon/SKILL.md`, embedded at build time, which `eon --skill` prints |
| Concrete defaults | Chosen shell/terminal/Anima settings, popup definitions/margins, palette, program fallbacks and Agent preference order |
| Immutable assembly contribution | Eon's source-tree digest; see [In-tree package selection](#in-tree-package-selection) |
| Opaque launch inputs | Component/program paths and environment/configuration projection, in their resolution and override order |

Eon may precompute graph validation without effects and pass its result.
Runtime consumes a failure only where the current command needs the graph,
before runtime ownership directories, sockets or children. It preserves
help/usage, version, managed-tool, `config path`, `config dir` and direct Anima
ordering; the entry point does not impose blanket graph
validation on them.

Source dependencies run from Eon to the library and selected Orbit/Venus
artifacts, from runtime to Orbit's canonical protocol, and from Venus to Orbit's
protocol and EONW. The library has no Eon dependency, graph, validator or
reverse source include. Its unit tests use independent, test-only input data;
the real Eon executable keeps its process integration tests.
`eon-runtime` builds and tests without the Eon crates.

### Defaults, overrides and generation

Eon supplies chosen default values; runtime parses and validates user overrides.
An absent config file, section or field inherits those supplied defaults.
Explicit values keep their meaning, including false values and empty
collections where accepted. Runtime preserves unknown-field rejection, popup
constraints and validation bounds. It reads shell config for each new implicit
shell terminal and terminal config when opening or reopening a surface; it
does not cache mutable config in the immutable assembly inputs.

Deadlines, framing limits, grammar, permissions, identity checks and native
admission bounds remain runtime/child constraints. Supplied defaults do not
turn those limits into product tuning options or introduce another parser.

Runtime owns the build digest and lifetime allocation, both in `g1-` format. It hashes only
the assembly contribution Eon supplies: a digest of the source tree that covers
runtime and EONW source, defaults, generated shell adapters and private command
projection. Identical inputs yield stable build identity; a change to any of
them selects a different build. Full-Eon lifetime IDs are independently
allocated with exclusive directory creation. Creation build stays fixed, active
build identifies the controlling Runtime, and namespace arbitration serializes
launch and private active-build publication. Public Update remains planned.
eonbase retains build-derived generation identity.
Source relocation may change identity. Store/profile paths, mutable config,
PIDs and live state do not enter it; normal runtime use evaluates no Nix.

### In-tree package selection

Orbit, Venus, `eon-runtime` and `eon-workspace-protocol` are in-tree graph
components with `workspace` sources: the repository revision identifies them, so
they carry no revision of their own. A requirement names its target and
interfaces, never a revision; the target alone owns its identity. Nix builds
Orbit and Venus from the in-tree crates and Eon from those crates plus the graph
and its Nix recipes, all with the root `Cargo.lock`. It checks that each
workspace component's path holds the expected Cargo package at the graph's
version.

Eon's build script digests the path and bytes of each file in the source tree
that [EON-C3](CONTRACTS.md#eon-c3--distribution-neutral-runtime-inputs) names.
That digest is Eon's assembly contribution, so a change in any in-tree component
selects a new build identity.
Orbit terminal records carry the runtime's generation ID as their component
generation. Mutable configuration, store and profile paths never enter the
digest.

## Composition unit

Each composed build consumes:

- a versioned component manifest;
- exact source or release revisions;
- declared abstract component artifacts;
- available checksums and provenance.

Nix resolves physical package paths in the Nix channel. Eon code receives those
paths as opaque launch inputs, owns launch and configuration policy, and does
not invoke a Nix evaluator during normal use. It does not construct store paths
or persist them as stable component identity.

The component manifest provides the canonical graph for the Nix channel, direct
bundles, and later package-manager channels. Package definitions translate that
graph instead of creating a second set of versions or policies. Relocatable
artifact requirements activate with direct-distribution work.

## Activation boundary

Planning can refine contracts, references, and Beads. Runtime work begins after
the user activates an implementation bead and its prerequisite proofs exist. The
active Eon slice launches one accepted Venus and Orbit pair, supplies the
accepted managed environment, preserves Eon component and native shell
configuration boundaries, reports component identity through one Nix-managed
path, and exposes its live sessions through EONW v53. Venus consumes a new EONW
version only after Eon Runtime's producer proof; the graph's interface versions
change only after Venus's consumer proof exists. Later slices earn their scope
through dogfooding. Direct distribution has its own activation gate.

## Remote access

**Status: EON-C38 persistent workspace identity and host registry implemented.
SSH attach and the remote supervisor planned and unproved (reserved EON-C34).**
On 2026-10-15 the user chose SSH as Eon's remote path. A local Eon window
keeps Venus on a local desktop while the supervisor, terminals, editor, Git
and agents run on a headless Linux server over SSH-forwarded sockets. Eon
opens no network listener and owns no login, authentication or encryption.
`eon-remote-workspaces-52i4` owns the plan. Slice 2a
(`eon-remote-workspaces-52i4.5`) implements the identity and host registry.
Its slice 2b local session recovery draft
([`LOCAL-SESSION-RECOVERY.md`](LOCAL-SESSION-RECOVERY.md)) is under review.
Remote launch, SSH attach and the remote supervisor remain planned and
unproved. EON-C15 excludes logout survival and remote authority.

| Owner | Responsibility |
|---|---|
| OpenSSH | Reachability, authentication, encryption, host configuration, keys and jump hosts |
| Eon | Remote launch policy and disconnect-versus-Stop policy |
| Eon Runtime | Remote supervisor start on the server, persistent workspace identity and host registry (EON-C38), and any Eon-owned survival mechanism |
| Orbit | Terminal authority over local Unix sockets. Any row-patch protocol for slow links is a separate decision |
| Venus | Local window presentation of sessions attached to a remote host |

## Path to Rune-only rendering

**Status: Stage 1 done; later stages planned (after v0.2.0 beta).**

### Today (at Rune pin `156ec07c`)

Venus reaches `wgpu` two ways:

1. Rune (`Yazelix/eon-rune` at `156ec07c`), which uses `wgpu 30` and its own
   text stack. Venus names `wgpu` only as `rune::wgpu` (`pub use wgpu`, so
   compositors stay on Rune's version and features): Rune selects `vulkan` on
   Linux and `metal` on macOS, and Venus enables Rune's `test-gpu-noop`
   feature on its Rune dev-dependency to give headless tests wgpu's `noop`
   backend.
2. `glyphon =0.12.0`, which pins `wgpu 30` and brings `cosmic-text 0.19.0`.
   Venus imports `glyphon` in `venus/src/render.rs`, `venus/src/render/cells.rs`,
   `venus/src/render/chrome.rs`, `venus/src/render/fonts.rs`, and
   `venus/src/contour.rs` (plus renderer and sidebar tests).

Rune defaults to `GpuLossPolicy::Recover`. At `9d49fef7`, Venus's own
renderer (`venus/src/render.rs` and `venus/src/render/*.rs` outside tests)
is 21,247 lines, plus 1,331 in `venus/src/contour.rs` and 10,631 in
`venus/src/render/tests/`.

### End state ("Without wgpu")

Venus has no `wgpu` at all, not even through `rune::wgpu`. Using `rune::wgpu`
in Milestone 1 is a stepping stone only. Venus keeps the model and scene and
hands Rune a view, with no render pipeline of its own. Rune alone talks to the
GPU.

Today `venus/src/application/rune_host.rs` checks `gpu_handle().is_lost()`,
and headless Venus tests use the `wgpu` `noop` backend. The final stage
handles device loss as a Rune event and uses Rune's headless test path.

### Stages

Everything below Stage 1 runs after v0.2.0 beta.

**Milestone 1 — Rune-only `wgpu` (stepping stone, Stages 1–3):**

1. **Stage 1 (`eon-qft5c`, done):** Venus imports `wgpu` through
   `rune::wgpu`, and `venus/Cargo.toml` has no `wgpu` dependency. Rune
   forwards every feature Venus needs: `vulkan` on Linux, `metal` on macOS,
   and `noop` through `test-gpu-noop` on the dev-dependency.
2. **Stage 2 (after beta, gated on `eon-728sk` text-perf numbers):** Chrome
   text (`venus/src/render/chrome.rs`, 11,079 lines: sidebar, tabs, pane
   headers, Eon Bar, dialogs) moves to Rune widgets and text, so `glyphon`
   leaves `chrome.rs`.
3. **Stage 3 (after Stage 2):** `glyphon` leaves terminal cells in one of two
   ways: **(a)** Rune text renders the grid if `eon-728sk` numbers allow, or
   **(b)** Venus keeps `cosmic-text` and `swash` for shaping and rasterizing
   while running its own glyph atlas on `rune::wgpu` (dropping `glyphon`'s
   `wgpu` pin). Prefer (a) and fall back to (b).

*Milestone 1 check:* `cargo tree -p eon-venus -i wgpu` shows `wgpu` only
through `rune`, with no `glyphon` in the tree.

**Stage 4 (after beta — full Rune-only rendering):**

Move the rest of Venus's drawing to Rune: terminal images
(`venus/src/render/images.rs`, 1,910 lines, onto Rune's image and media draw
support), cursor trail (`venus/src/render/cursor_trail.rs`), contours and
outlines (`venus/src/contour.rs`), hosted backdrop
(`venus/src/render/hosted_backdrop.rs`), any Venus-owned glyph atlas left if
Stage 3(b) shipped, device-loss handling as a Rune event, and Rune's headless
test path.

### Gates (every stage)

- `bench-gate` attached frame invariants pass, and `eon-bench` renderer
  comparisons show frame time, input latency, and memory no worse than the
  current renderer.
- Visual parity with [VISUAL-REFERENCES.md](VISUAL-REFERENCES.md).
- The `rune_candidate` fixture tests
  (`venus/src/render/tests/rune_candidate/differential.rs`) compare rendering
  paths. For later renderer stages, keep the replaced rendering path behind
  a switch until the new path holds for a release.

### Upstream engagement

- **First after-beta step:** open one umbrella issue on `anomalyco/rune`
  describing the whole plan before filing individual pieces.
- **Scope:** ask strictly for generic primitives (monospace text runs, per-row
  damage, atlas control, cursor and selection drawing, terminal-grade grid text
  tying into `eon-m0vq6` accessibility for terminal text, caret, and selection
  reading, plus image protocol support). Never ask for a terminal widget inside
  Rune.
- **Review:** every upstream issue goes through the 3-lab gate and to Lucca to
  post.

### Rule until then and done-when

- **Rule until then:** `wgpu` bumps happen only together with a Rune pin bump
  (see `eon-2rv1a` for `wgpu 31`, which also needs a compatible `glyphon`
  release while Venus still depends on `glyphon`).
- **Done when:** zero `wgpu::` or `rune::wgpu` in `venus/src`, zero `wgpu` in
  `venus/Cargo.toml`, `glyphon` gone from the tree, and automated checks keep
  it that way (a manifest/dependency check banning direct `wgpu` and `glyphon`
  on `eon-venus` while allowing Rune's transitive `wgpu`, plus a source check
  banning `wgpu::` and `rune::wgpu` in `venus/src`).

### Trade-offs

Milestone 1 alone gives fewer version pins (and one text stack if Stage 3(a)
ships; Stage 3(b) keeps `cosmic-text` and `swash` with a Venus-owned glyph
atlas until Stage 4 retires it), not much less code. Full Rune-only rendering
(Stage 4) is the largest after-beta Rune project. The payoff is one render and
text stack, accessibility from Rune, Rune performance work reaching Eon for
free, and much less renderer code. The risk is performance and design fidelity.
File no new beads beyond `eon-qft5c`, `eon-728sk`, and `eon-2rv1a` until
`eon-728sk` reports.
