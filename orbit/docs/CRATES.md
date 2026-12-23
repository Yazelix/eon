# Orbit crate decisions

Orbit, Venus, Eon and Eon Runtime commit hashes from before 2026-10-14 in this
file identify revisions outside this repository: history, not proof.
Upstream project revisions keep their usual meaning.

This is the durable index of direct and architecture-shaping crate decisions.
The [reference map](REFERENCES.md) records projects worth studying; appearance
there does not approve a dependency. The root
[agent rules](../../docs/AGENT-RULES.md#contract-driven-method) define the
dependency gate, and Beads retain the full candidate evidence.

## Current decisions

### Authoritative terminal semantics

- **Selected shape:** `libghostty-vt` and `libghostty-vt-sys` 0.2.1 from upstream
  `Uzaaft/libghostty-rs` master at `4466c0f45f51f964f86d1974a50502dbec7cb0de`, building
  pinned Ghostty vt-1.0.2 `573c4a21e02311ae87844af26b6a7a179f82858e` with Zig 0.17
  and Rust 1.100.0
- **Status:** Selected for the experiment
- **Credible alternatives:** Formatter reconstruction with the same crate; waiting for a
  crates.io release that builds Ghostty `8c425a7bd`; replacement by `rio-vt`.
  Lucca chose to stay on `libghostty-vt` (2026-10-29, `eon-j0md`); report:
  `~/pjs/refs/vt-core-research-2026-10/report.md`. Revisit if (1) Zig or libghostty fails
  to build on x86_64 Linux, aarch64-darwin, or the Nix-free build, and
  no Nix-level fix resolves it within one session; (2) a Rust engine shows near-parity: a
  published esctest2 tally at or above libghostty-vt's on a comparable harness, headless
  Kitty placements, key/mouse encoders, and OSC 7501 or a hook for Orbit to own it; (3)
  libghostty has no upstream commits to `src/terminal` for 6 months, changes license, or
  the binding is abandoned with no successor; (4) upstream offers Zig-free consumption,
  such as prebuilt archives in a tagged release, favoring staying through the binding's
  `pkg-config` feature.
  **Far-future possibility:** Lucca (2026-11-13, `orb-quh`) on rio-vt:
  "either forking it or starting from scratch into eon-vt, with the win of letting
  us have more control, and using rust instead of zig". **Far future, may never
  happen.** `libghostty-vt` remains selected.
- **Why:** The binding supplies the chosen sole terminal authority and state-aware
  input. Its Formatter cannot provide exact client reconstruction, so Orbit keeps authority
  server-side and uses its public presentation surface.
  Eon enables `pkg-config` to link a prebuilt Nix `libghostty-vt` static archive
  (`-Dcpu=baseline`, `ReleaseFast`); vendored fallback builds also select Zig's
  `baseline` CPU by default (`LIBGHOSTTY_VT_SYS_CPU` overrides it). Rust-only CPU
  flags do not control this Zig build. No owned runtime logic is added.
  OSC 7501 program status needs Ghostty `8c425a7bd` or later, which no release of the
  binding builds. Upstream master, which replaced the `Yazelix/libghostty-rs` fork
  Orbit used before, carries the program-status and semantic-prompt callbacks and the
  render-state image iterator, as well as the 0.2.2 release's soundness,
  Windows-linking and baseline-CPU fixes. Lucca approved a git pin, an
  exception to `orb-ze3`'s rule against unpublished Git dependencies, for this
  dependency only (`eon-a9tr.1`, 2026-10-21), and approved moving it from the fork to an
  exact upstream master commit (`eon-9rtt.4`, 2026-10-26). Lucca approved the Ghostty 1.0 upstream git
  update before v0.2.0 (`eon-9rtt.9`, 2026-11-08) and the vt-1.0.2 update
  (`eon-zw2qz`, 2026-11-24). The pin moves only by a
  bead. Exit condition: return to crates.io with the first release whose
  `GHOSTTY_COMMIT` contains vt-1.0.2 and whose API has both callback wrappers and
  the image iterator (`eon-9rtt.3`).
- **Evidence:** `orb-bi4.1` and its immutable negative corpus; accepted `orb-bi4.3`
  proof; portable build adoption with downstream acceptance tracked by Eon
  `eon-portable-orbit-cpu-omxq`. Those Beads record the pre-consolidation
  revisions. `eon-a9tr.1` measured the bump and chose the fork; `eon-a9tr.2`
  landed it; `eon-9rtt.4` moved the pin to upstream; `eon-9rtt.9` adopts
  upstream's Ghostty 1.0 API and the pinned Rust 1.96 toolchain; `eon-zw2qz` moves
  to vt-1.0.2 and the reorganized binding modules.

### Platform-specific PTY and local-runtime mechanics

- **Selected shape:** `rustix` 1.1.4, pinned `=1.1.4` with default features off
  and `event`, `net`, `process`, `pty` (which enables `fs`), `std`, `termios` and
  `time`, plus Linux-only `param` and `std::io::pipe` on both platforms, in the host's one platform seam,
  [`src/platform.rs`](../src/platform.rs). `errno` pinned to `=0.3.14` saves and restores
  the interrupted thread's errno. `libc` 0.2.189 remains for fixed-fd
  worker dup2, signal dispositions and forwarding,
  Darwin foreground groups and child listing, and errno names; the host's opt-in trace uses rustix's
  monotonic clock. Fork-hook registration uses std's `CommandExt::pre_exec`. Peer
  credentials and process-start queries live in the shared leaf crate `eon-process`
  (below).
- **Status:** Selected for ordinary and managed Sessions on x86_64 Linux and
  Apple Silicon macOS, with the proof status of [ORB-C1](CONTRACTS.md),
  [ORB-C13](CONTRACTS.md) and [ORB-C14](CONTRACTS.md); ORB-C14's accepted
  native proof at `0e47d26` ran this seam on direct `libc`, before rustix
- **Credible alternatives:** Retain direct libc; handwritten C ABI with no crate;
  `pty-process` 0.5.3; `nix` 0.31.3 with narrow `fs`, `poll`, `process`, `signal`,
  and `term` features; `portable-pty` 0.9.0; `rustix-openpty` 0.2.0; `signal-hook`
- **Why:** The host's mechanisms own PTY setup, process groups, descriptors, polling,
  signals, socket paths and permissions, and platform EOF classification; the Bend worker
  sees only facts. Safe rustix calls own UID, descriptor flags, polling, terminal
  geometry, Linux foreground groups, clocks, signal sending and empty socket sends;
  std supplies owned close-on-exec pipe ends on Linux and Darwin. This replaces
  21 of the 22 unsafe inventory sites and Linux's half of the foreground-group
  lookup, without moving PTY authority or lifecycle policy. Darwin retains its
  guarded libc foreground lookup: rustix 1.1.4 constructs an invalid NonZero PID
  from a valid zero/no-group result before the caller can check it. `eon-ojwmi`
  tracks replacing this seam when a sound wrapper is available.
  The Rust diff adds 112 net lines, including descriptor ownership and
  regression checks; no additional runtime abstraction or platform backend is
  introduced.
  Lucca approved replacing the direct-libc decision in `eon-c828u` (2026-11-10).
  The workspace already locked rustix, bitflags 2.13.1, errno 0.3.14 and Linux's
  linux-raw-sys 0.12.1 when Orbit adopted rustix. That change added rustix and
  linux-raw-sys to Orbit's normal graph on Linux and rustix and errno on Darwin.
  Bitflags and libc are already in Orbit's graph through
  its existing dependencies. Build cost is unmeasured.
  Rustix is licensed MIT OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception. Exit is
  a per-call replacement; version changes require a bead and Linux/Darwin proof.
  The `pty` feature uses the existing `fs` feature and adds no package. Safe
  owned descriptors replace `openpty`: Linux opens `/dev/ptmx` through `fs::open`
  to preserve ENOSPC (rustix 1.1.4 `openpt` translates it to EAGAIN), tries
  TIOCGPTPEER and falls back to the slave path on failure; Darwin uses
  openpt/grantpt/unlockpt/ptsname/open. Both preserve kernel termios, ignore
  initial window-size ioctl failure as libc does, and apply the same descriptor
  flags afterwards. Pinned rustix interprets Apple's `ptsname_r` failure (-1
  with errno set) as OS error -1; `eon-c828u.10` records the accepted narrow
  failure-detail difference, with startup failure and descriptor cleanup intact.
  The test seam retains Darwin mkfifo because this pin exposes neither mknodat
  nor mkfifoat on Apple.
  In `eon-30imz`, `errno` (MIT OR Apache-2.0) becomes a direct dependency on
  both platforms, adding one Linux runtime crate and no lockfile packages.
  Its Unix accessors only load and store through `__errno_location` on Linux
  and `__error` on Darwin. The termination handler borrows the permanent writer
  via `SIGNAL_PIPE.get()` and calls `rustix::io::write` once (Linux syscall,
  Darwin `write`). Neither path allocates or locks. A full pipe already wakes
  the reader. This removes the raw descriptor copy and three unsafe blocks.
  `signal-hook` would add registration machinery for handlers Orbit already
  installs. Recheck these paths on upgrades and drop `errno` if std or rustix
  supplies equivalent signal-safe access.
  The earlier `orb-bi4.2` gate measured a separate Orbit lockfile: its rustix
  candidate also included rustix-openpty and new packages, while direct libc
  kept Cargo unchanged. Those historical package/LOC comparisons do not describe
  the consolidated graph. Portable-pty's trait model and eleven-package graph
  remain broader than needed; the measured nix shape added nix, cfg-if and a
  build dependency without reducing net owned LOC. A later pty-process trial
  passed 13 tests and removed 44 lines but added three normal packages; adopting
  it remains a separate gate. Darwin's zero-length master-read closure still
  maps to `Closed`, with no second PTY implementation; its peer and process-start
  identity mechanisms retain their existing platform seam.
- **Evidence:** Safe-wrapper gate and inventory in `eon-c828u.9`, parent approval
  in `eon-c828u`; safe PTY/fork/errno proof and feature approval in
  `eon-c828u.10`; retroactive crate gate in `orb-bi4.2`; exact Apple, Ghostty, portable-pty,
  and libc sources plus the portability disposition are recorded in `orb-pmp`;
  post-candidate `pty-process` evidence is recorded there for a future decision. This
  host's native ORB-C14 proof is recorded in `eon-mac-launch-kz4p.12`, the old Orbit's
  in `eon-orb-c14-mac-reproof-l8rz`, and the host's import in `eon-awmq.3`.

### Shared peer, process identity, and Unix sockets

- **Selected shape:** Private `eon-process` 0.1.0 workspace leaf crate (`rustix` 1.1.4 and
  `libc` 0.2.189 only; no dependencies on other Eon crates)
- **Status:** Selected for Linux and Apple Silicon macOS peer credentials (`SO_PEERCRED`
  preserving PID 0, `LOCAL_PEERPID`, `getpeereid`), process-start/status queries
  (`/proc/<pid>/stat`, `proc_pidinfo(PROC_PIDTBSDINFO)`), and shared local Unix-socket
  helpers (`SOCKET_PATH_BYTES`, `socket_path_fits`, `probe_stream_socket`,
  `remove_stale_socket`, `unlink_owned_socket`, `stream_socket`, `connect_unix_stream`,
  and `bound_io`)
- **Credible alternatives:** Duplicate peer-identity, process-start, and stale-socket code
  across Orbit, Eon Runtime, and Venus; introduce a new dedicated `eon-unix-io` crate; use
  `socket2` in `eon-process` (expands Orbit/Venus/lab dependency graphs and polls full
  Linux `AF_UNIX` queues to `POLLHUP`/`Other`); use `rustix` 1.1.4 `socket_peercred`
  (unsound on Linux PID 0, tracked by `eon-ojwmi`)
- **Why:** Orbit, Eon Runtime, Venus, and `eon-bench` share the same OS peer-credential,
  process-start, and local Unix-socket boundary on Linux and macOS. Consolidating these
  helpers into `eon-process` removes duplicate implementations (and removes `socket2` from
  `eon-runtime`'s shipped dependencies) with zero new crates or unsafe sites while keeping
  Venus's transport safe and platform-neutral. `eon-process` must stay a leaf crate with
  no dependencies on other Eon crates (enforced by `orbit-governance`'s
  `dependency_direction` test). Exit is moving the helpers back into `orbit/src/platform.rs`
  and `orbit/src/socket.rs`.
- **Evidence:** `eon-8k2gm` (desk approval 2026-12-04); `eon-ojwmi`; `eon-57t2p.8`

### Linux PTY Session shutdown

- **Selected shape:** `rustix` 1.1.4 process-group signals in the host's
  [`src/platform.rs`](../src/platform.rs) and direct-child reaping in
  [`src/pty.rs`](../src/pty.rs) and [`src/host.rs`](../src/host.rs)
- **Status:** Selected replacement candidate in `orb-portable-pty-shutdown-ke1`;
  safe signal sending in `eon-c828u.9` uses the platform dependency above, with
  no helper service, privilege or namespace requirement
- **Credible alternatives:** Retain mandatory cgroup v2; make cgroup cleanup optional; SID
  or `/proc` traversal with subreaping and pidfds; Linux 6.9+ group pidfds; privileged
  namespace or systemd supervision; a new process-management crate
- **Why:** Orbit already owns the initial PTY process group, current foreground group,
  direct child, signal seam, and bounded wait. Reusing those values removes 199 net
  production Rust lines and 171 net lifecycle-test lines from the current candidate. It
  gracefully targets the terminal-owned shell and foreground job, then force-targets process
  groups only while the direct child remains unreaped: no delayed SIGKILL uses a cached
  foreground-group number after the shell exits. A deliberately detached process or
  SIGHUP-ignoring foreground job may survive; the contract says so instead of scanning or
  guessing ownership. Optional cgroups retain nearly all lifecycle and proof cost while
  making Stop environment-dependent. PID/SID scans, subreaping, and ordinary pidfds still do
  not atomically discover every descendant; group pidfds would raise the minimum Linux
  kernel to 6.9 for a stronger contract the user did not choose. The accepted earlier cgroup
  proof remains evidence for the stronger retired behavior and its delegation cost, not
  current authority.
- **Evidence:** Replacement decision and reference gate in `orb-portable-pty-shutdown-ke1`;
  historical stronger proof `7f067b30e97d0b4787a7c6c0bbe3dd8a80a61c2c`

### Owner-loop scheduling and concurrency

- **Selected shape:** Owned synchronous poll event loop in the Rust host, which asks a
  separate Bend worker process for every decision over two pipes, imported from bend-orbit
  `e03926274203d78b76f49337e9f6670d2dd6e97d` ([HOST.md](HOST.md))
- **Status:** Selected for the current one-session proof; replacement requires measured
  pressure and a fresh gate
- **Credible alternatives:** Asupersync; Tokio; smol; a revised owned synchronous/event-loop
  design; the old Orbit's single-process loop at `e4fde443e625180d7332eff4dff366f64bee30a8`
- **Why:** The current shape keeps PTY reads, terminal authority, client writes, signals,
  and shutdown ordering explicit without an async-runtime dependency. Each wait serves one
  ready source, starting after the one served last, and lasts at most 100 ms; each fact is
  one synchronous round trip to the worker with a two-second deadline. Before changing it,
  compare cancellation and quiescence semantics, deterministic testing, ecosystem fit, owned
  LOC, transitive and build cost, macOS feasibility, and the exact contract failure or scale
  pressure that justifies migration. Asupersync is a candidate for region ownership, bounded
  cancellation, and deterministic replay; it is not preselected, and reference use does not
  bypass license or dependency review.
- **Evidence:** Accepted proof in `orb-bi4.3`; deferred replacement gate in `orb-m73`,
  triggered only by measured contract pressure; host and worker import in `eon-awmq.3`

### Bend session-policy worker

- **Selected shape:** Bend compiler `624dd9f4607cd29b0871a9b96d413bfb11e92f52` (release
  2.0.40), run by bun 1.3.13, whose C output clang 21.1.8 compiles; bun and clang come from
  nixpkgs `567a49d1913ce81ac6e9582e3553dd90a955875f`
- **Status:** Selected as build- and check-time tools for Orbit's worker; nothing from them
  runs at runtime except the compiled worker
- **Credible alternatives:** The old single-process Rust server; Bend in-process through an
  owned C adapter (bend-orbit `9ef0e61f`); custom Bend effects in C; shipping the Bend
  toolchain and compiling at runtime; a second worker derivation beside the host's build
- **Why:** Bend owns Orbit's session policy so that its laws and proofs are machine-checked
  (`LAWS.bend`, `PROOF.bend`). The worker uses only Base's `File` effects, so Orbit owns no
  C and a Bend update cannot break a native adapter. [`build.rs`](../build.rs) is the one
  recipe for cargo and Nix builds; `nix develop` and the package supply `BEND_SOURCE_DIR`,
  `BEND_BUN` and `BEND_CLANG`, with `BEND_NO_TELEMETRY=1`: without it the compiler contacts
  bend-lang.com once a day and writes `~/.bend`, and no Orbit build or check needs the
  network. Bend's runtime C is spliced into the worker, so Bend's Apache-2.0 license
  ships in `share/licenses/orbit/bend`. Upgrade the Bend pin only on purpose, with
  `PROOF.bend` and every real-PTY check rerun; bun and clang follow the nixpkgs pin. Exit:
  a rollback to `orbit-rust-final` removes all three.
  Lean 4.35.0 from the locked `nixpkgs-zig` input compiles the pinned BendTT
  source for `orbit-laws` and `orbit-laws-sensitivity` (eon-lxari). Both
  checks use the compiled `$BENDTT` offline. Recheck Lean when the input moves.
- **Evidence:** Language decision in `eon-awmq`; reference gate and import in `eon-awmq.3`;
  upgrade from 2.0.37 with its gate and A/B measurements in `eon-bend-2040-036p8`

### Repository governance metadata

- **Selected shape:** Private `orbit-governance` Rust workspace tool with `serde` 1.0.229
  and `serde_json` 1.0.151
- **Status:** Selected for repository checks; not a product dependency
- **Credible alternatives:** Python 3 standard library; an owned Rust JSON parser;
  `json` 0.12.4
- **Why:** Typed Beads input keeps Orbit's contract cross-links and crate-evidence checks in
  the Rust-owned stack, and the same crates decode `cargo metadata` for the workspace
  dependency-direction test. The tool does not compile or alter the Orbit runtime, and its two
  direct crates are already in the workspace graph at these versions. Fixed grammars use
  owned scanners, so regex, Markdown, CLI, error, hashing, and test-framework crates are
  unnecessary.
- **Evidence:** Crate and reference gates in `orb-9o6`; consolidated-tree record in
  `eon-monorepo-2oko.9`

### Codec law fuzzing

- **Selected shape:** `proptest` =1.12.0, default features off and `std` on, as a
  dev-dependency of `eon-orbit` and `eon-orbit-protocol` (and of `eon-workspace-protocol`)
- **Status:** Selected for test builds only; not a product dependency
- **Credible alternatives:** `cargo-fuzz` with `arbitrary`; `quickcheck`; a seeded generator
  with no shrinking
- **Why:** Shrinking gives each counterexample a minimal reproducer, and the tests run in
  `eon-test` on stable with a fixed seed. The `fork` and `timeout` features stay off, so
  `rusty-fork`, `tempfile` and `wait-timeout` do not enter the graph.
- **Evidence:** `eon-s6deb` (laws in `src/boundary_tests.rs` and
  `crates/protocol/tests/management/laws.rs`)

### Structured presentation extraction

- **Selected shape:** The `RenderState`, row/cell iterators, and terminal grid
  references of the `libghostty-vt` 0.2.1 binding pinned above
- **Status:** Selected for the headless proof
- **Credible alternatives:** A small approved binding extension; libghostty fork;
  replacement by `rio-vt`; secondary oracle using `vt100` or `termwiz`
- **Why:** The public safe API supplies coherent render snapshots, styled graphemes,
  resolved background-only cells, palette and cursor data, while grid references supply
  hyperlink URIs. The same binding exposes global and per-row dirty state, so a later patch
  experiment can reuse the selected dependency. Orbit selects no diff or serialization
  crate. Dirty tracking does not define patch composition, history, effects, or wire
  compatibility. A bounded encoder and output queue need no serialization, buffer, async,
  binding, or second-engine crate. In the old Orbit, the presentation implementation and
  co-located canonical proof occupied 650 lines in `src/presentation.rs`, and total owned
  Rust was 2,322 lines versus 1,554 before the proof; the host's extractor is
  [`src/frame.rs`](../src/frame.rs). The ten-package normal graph is unchanged, and the boundary stays
  platform-neutral above the accepted PTY seam. Ghostling
  `f9034e43a50a2f3a8101e35497f486090c1ddd6e` and libghostty-rs
  `72ac98f292879bf9f788fcbb11238c562a1eebe6` confirm render ownership; justerm
  `0e468a7fde4e75d307983258d09dd8dfbe26f81a` informs complete-frame ownership without
  becoming a dependency.
- **Evidence:** Accepted `orb-bi4.3` proof `e4fde443e625180d7332eff4dff366f64bee30a8`

### Canonical Orbit consumer codec

- **Selected shape:** `eon-orbit-protocol` 0.2.0 library with `std` only and no external
  dependency, named `orbit-protocol` 0.1.0 until `eon-9ef7p.4`. It is ready to publish
  (`Apache-2.0`) and not yet published
- **Status:** Selected for ORBF v3 in ORBS v16. Venus, Eon Runtime and Eon
  consume the in-tree crate. ORBF v3 carries ORB-C16's graphics block. ORBS
  carries its resource announcements, chunks and retirements since v14 (`orb-j2i.5`) and
  bidirectional selection ticks since v15 (`eon-fojjj`). Its ORBS v9 and v10
  proofs predate consolidation. Eonova is outside Eon's component graph
- **Credible alternatives:** Root library target with terminal features; a second Venus
  decoder; a second handwritten session schema; bincode 2.0.1; postcard 1.1.3; prost 0.14.4;
  rkyv 0.8.17; capnp 0.27.0; a separately published protocol repository
- **Why:** One package owns ORBF frame values and reduction plus exact-version ORBS
  attachment, metadata observation roles and bounded title/CWD values, frames, lifecycle,
  semantic input, authoritative terminal-versus-host left-pointer routing, selection and
  destination-tagged copy, terminal clipboard writes, bounded multi-row previews, typed
  vertical-wheel outcomes, bounded signed whole-row viewport commits, and private management
  identities, messages, and records. Both codecs use explicit little-endian bytes, strict
  pre-allocation and mapper-domain bounds, and no generated schema; Orbit alone maps
  accepted values into authoritative libghostty state and PTY resize.
  `cargo tree --locked -p eon-orbit-protocol` contains only the package, so a Venus build does
  not compile `libc`,
  libghostty, PTY, governance, native, build-script, or Nix surfaces. The platform-neutral
  package is credible for Linux, macOS, and a future separately authorized Wasm consumer.
  Checks cover rich frame fidelity and ordering, each message family and mouse button,
  exact-version attachment and metadata observation, revision-bound bounded multi-row
  previews, typed atomic vertical-wheel outcomes, one-request signed viewport batches with
  exact requested/applied rows and the next preview, terminal-forbidden key text, modifier
  and mouse canonicalization, routed bounded left-pointer sequences, Shift host bypass,
  libghostty-owned cell, word, and logical-line gestures, bounded Unicode copy destinations
  and terminal clipboard writes, fail-closed terminal and transport pressure, arbitrary
  paste bytes, malformed typed values, header-only role and message-length rejection,
  bounded management values, messages, and records, truncation, real-PTY input, detach, and
  reattach. General serializers either change accepted bytes or retain custom adapters;
  schema systems add generated/build and compatibility surfaces.
- **Evidence:** `orb-bi4.9`, `orb-bi4.10`, `orb-j0m.3`, `orb-ll1.1`,
  `orb-orbit-typed-wheel-outcomes-5nq`, `orb-orbit-signed-scroll-batch-x12`,
  `orb-orbit-multi-row-scroll-preview-ca7`, `orb-orbit-native-selection-gestures-qf3`,
  `orb-route-left-pointer-afz`, and `orb-implement-orbit-session-management-owner-91e`;
  accepted ORBS v2 proof `9d6d2bb37f20ab4ad9e186c7bc715eabef43e757`, v3
  `3ee7c80005f3d2bbe81e539799327803716f6174`, v4 `9c0617a97612cdd045ed67b5cd7c87244eb888e6`,
  v5 `69c402737799f03e615473956954a043647a4713`, v6
  `780f5d746175b4a9b71df57c51ed4bfcc4c4c375`, v7 `baf8aa28dcaa50484cd221aa7730defedc2356bb`,
  v8 `d9b22eb294f8f42b4f49324fd5467eab239c2917`, v9
  `aed0bcb7e9ad08c8e3e086c7dad0a0eb3ef16672`, and v10
  `59975e9176f5caf8b78dc3273e88d9ecbb75dc3f`; hardened v10 Venus consumer
  `bdd8b3628452b1dba8c4d4b2ad9bc2e802659d29` and Eon composition
  `71e8f5a8cac938ed7f065890c83d9376551f6014`; v10 Eonova composition
  `f4717efe7c68f6061209a225c2a551031da82060`

### Outside embedder client

- **Selected shape:** `eon-orbit-client` 0.2.0 library (`Apache-2.0`, not yet published) with
  `std` and `eon-orbit-protocol` 0.2.0 only, no `unsafe`, build script or platform `cfg`
- **Status:** Selected for ORB-C19. Its consumers are outside apps and Orbit's own
  `orbit-client-embed` check. Venus keeps its own reader
- **Credible alternatives:** `rustix` 1.1.4 for the user ID and `setsid`; `tokio` 1.x;
  publishing `eon-process` as well; a shared multiplexer codec, as in WezTerm; an in-process
  engine and widget, such as `vt100` with `tui-term`
- **Why:** `std` covers everything the client needs: Unix sockets, private directory modes,
  `process_group` and `wait`. A directory the client creates tells it the user ID.
  `process_group(0)` with null stdio keeps the server alive when the embedder's terminal hangs
  up, so `setsid` is not needed; native macOS proof is open. A blocking API leaves threads to
  the embedder. The one thread the crate starts reaps the server, on a 64 KiB stack. An
  in-process engine cannot outlive the app.
  `cargo tree --locked -p eon-orbit-client --edges normal` lists only the two crates, and
  `orbit-governance` enforces that.
  The Ratatui example pins `ratatui` =0.30.2 and `crossterm` =0.29.0 (both MIT, sources in
  [REFERENCES.md](REFERENCES.md#pty-and-session-lifetime)) in its own workspace. As a
  dev-dependency they would enter Eon's lock, vendor set and archive audit without shipping.
  0.30.2 uses Crossterm 0.29, so the example links one copy. It draws `Frame` cells straight
  into Ratatui's buffer and needs no terminal parser.
- **Evidence:** `eon-9ef7p.4`, on the session codec from `orb-bi4.10`; ORB-C19

### Native Venus window, font, and renderer

- **Selected shape:** Venus hosts its window through Eon's Rune fork on `winit` 0.30.13
  and pins `wgpu` 30.0.1, `glyphon` 0.12.0 with `cosmic-text` 0.19.0, `AccessKit` 0.25.2,
  and `pollster` 1.0.1. The proofs below used the earlier direct `winit` host with
  `accesskit_winit` ([Venus crate decisions](../../venus/docs/CRATES.md#native-host))
- **Status:** Selected in Venus; none are Orbit dependencies. Rune became Venus's only
  native host at `9dc0afd4` (`eon-yp6vg.54`); the qualification proofs below are historical
  and cover the earlier direct `winit` host
- **Credible alternatives:** An owned `cosmic-text` atlas; `softbuffer` plus `tiny-skia`;
  Vello plus Parley; Sugarloaf after a proved glyphon failure; no unnecessary `librio`,
  Ratatui, Qwertty, or full UI framework dependency
- **Why:** Venus owns native lifecycle, input, GPU presentation, text shaping, and
  accessibility while Orbit remains the sole terminal authority. Before consolidation the
  earlier direct `winit` stack passed the native consumer proof and the corrected sustained-output
  envelope at Venus `8929c9f9d151641a343813ddeb6005cb9c771286` without changing ORBS v1 or
  adding an Orbit dependency, and VEN-C16 proved Linux native Wayland at Venus
  `e033efadf023492ae02eb1e9036de98ad93d2f98`; VEN-C16 cites this repository and records Venus's
  partial Apple Silicon macOS proof. macOS, X11, Xwayland, and other native
  platforms remain unsupported. Broader Wayland compositor coverage remains unproved.
- **Evidence:** Venus `ven-upt.1`, `ven-upt.2`, `ven-39u`, and
  `ven-venus-linux-wayland-only-ndj` for the earlier host; Orbit acceptance in `orb-bi4.4`
  and `orb-bi4.5`; the Rune switch in `eon-yp6vg.54` at `9dc0afd4`

### Future Eon Web decoder bridge

- **Selected shape:** No selection; web scope remains unauthorized
- **Status:** Deferred until a separate web-client and transport decision
- **Credible alternatives:** Canonical Rust decoder compiled with `wasm-bindgen`; a
  browser-native decoder; a shared Wasm renderer; no web client
- **Why:** The preferred first comparison shares Orbit protocol interpretation while
  TypeScript owns browser APIs. Compiling the decoder to WebAssembly neither approves a full
  shared renderer nor creates a plugin system.
- **Evidence:** Post-graduation decision in `orb-bi4.7`; [`STACK.md`](STACK.md)

### Future cross-language extension host

- **Selected shape:** No embedded runtime or general plugin framework
- **Status:** Deferred until repeated user-approved extension cases establish a stable
  capability contract
- **Credible alternatives:** Versioned out-of-process standard-input/output messages; direct
  Wasmtime Components; Extism; another credible host; no general extension API
- **Why:** Specify capabilities and lifecycle in WIT before selecting a host. Orbit's
  authoritative owner loop remains plugin-free, and all sensitive capabilities are denied
  unless explicitly granted.
- **Evidence:** Post-graduation decision in `orb-bi4.7`; [`STACK.md`](STACK.md)

## Recording rules

- Record direct and architecture-shaping choices, not every transitive package.
- Include the no-new-crate or existing-dependency shape whenever it is credible.
- Exact releases or commits, accepted and rejected alternatives, dependency
  footprint, owned LOC effect, build implications, and evidence Bead belong in
  each completed decision.
- Record whether each candidate preserves a credible macOS implementation path
  and the platform seam it would require. This does not make portability more
  important than contract fit, ownership, LOC, or dependency cost.
- `Selected for the experiment` is not a permanent endorsement. A later Bead
  may preserve, replace, or remove the choice through a fresh crate gate and
  explicit user approval.
- Candidate code does not become an accepted crate decision merely because it
  builds or passes tests.
