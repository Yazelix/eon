# Orbit contract index

This is the canonical index of Orbit's accepted behavioral contracts,
ownership boundaries, proof status, and remaining gaps. `AGENTS.md` governs how
agents work, Beads govern authorized changes, and this index records what the
system must preserve.

Orbit builds `libghostty-vt` and `libghostty-vt-sys` 0.2.1 from the
upstream `Uzaaft/libghostty-rs` commit that [`CRATES.md`](CRATES.md) records. The
native build explicitly passes `-Dcpu=baseline` by default, building Ghostty
as pinned in [`CRATES.md`](CRATES.md), with ORBF v3 / ORBS v16. This
preserves the headless terminal contract checks; it does not establish
older-CPU compatibility for a published cache artifact.

## Status

- **Planned:** accepted contract with no sufficient implementation evidence
- **Candidate:** implemented and verified without an accepted proof-bearing
  revision
- **Partially proved:** useful evidence exists, but a required behavior,
  integration boundary, review, or decision remains open
- **Proved:** the owning Bead is accepted and the listed immutable revision and
  checks cover the contract
- **Retired:** the user explicitly replaced, removed, or demoted the contract
  to a feature; its ID is never reused

Proofs cite revisions of this repository. "Pending re-proof in this
repository" marks an earlier proof that was not repeated after consolidation;
it is re-proved when that platform or feature is next touched.

Canonical ORBF v3 carries two little-endian `u64` fields after cursor metadata
and before rows: `ScrollPosition.rows_from_live` and
`ScrollPosition.history_rows`. The latter excludes the active viewport; the
former cannot exceed it and is zero at live bottom. Both are zero on the
alternate screen. Counts describe current wrapped display rows, not stable
logical lines, and are extracted with each complete frame through the existing
synchronized publication owner. Output, scrolling, reflow, pruning,
clear/reset, screen switches and reattachment therefore carry position at that
frame's revision. Failed engine extraction does not fabricate zero or publish a
partial frame. The 100,000-cell bound and the 4 MiB frame budget for the
header, rows, cells and links remain; ORBF v3's graphics block lies outside
that budget under its own bound (ORB-C16).

ORBS v7 through v16 are breaking, exact-version boundaries with no
compatibility window or adapter. Orbit's real-PTY and lifecycle tests, Venus,
Eon Runtime and Eon consume the canonical crate in this repository. Outside
embedders are a further consumer class under ORB-C19.
ORBS v15 carries ORBF v3, including ORB-C16's graphics, and adds a direction
to the host-selection tick (ORB-C8 and ORB-C9). ORB-C16's PTY pixel size
rule keeps its wire representation. ORBS v16 adds the typed failure for a
superseded preview (ORB-C8).

## ORB-C1 — Session survival across client loss

- **Status:** Proved
- **Consumer:** One local graphical client, or one local terminal embedder
  through ORB-C19, attached to a running Orbit Session. ORB-C19 holds the
  embedder's open proof.
- **Trigger:** The client disconnects and a later client attaches.
- **Result:**
  - The PTY and foreground process remain live while Orbit remains running.
  - The later client reaches the same live Session.
- **Important failures:** Transient Linux PTY close/reopen, portable PTY EOF,
  partial final writes, and simultaneous stale socket claims recover or fail
  explicitly without losing the reachable owner.
- **Owner:** Orbit's Bend session policy, which decides attachment and the
  lifecycle, and its Rust host, which owns the PTY child and its mechanics.
- **Boundary:** Persistence across Orbit or machine restart is excluded.
- **Proof:** the `eon-awmq.3` import commit
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified);
    Apple M2 macOS 26.7.1 native `cargo test --locked -p yazelix-orbit -p
    orbit-protocol` of the previous Rust server at
    `4910b81e9d68942a65ad96ad21e03385de7144f5` (`eon-orb-c14-mac-reproof-l8rz`)
  - **Evidence:**
    - [`transient_pty_eio_recovers_when_the_live_child_reopens_the_terminal`](../tests/lifecycle.rs)
    - [`simultaneous_stale_socket_claim_has_one_reachable_owner`](../tests/lifecycle.rs)
    - [`shell_survives_detach_and_one_client_reattaches`](../tests/lifecycle.rs)
    - Real-PTY checks [`orbit-three-attach`](../tests/real_pty/three_attach.rs),
      [`orbit-pty-reopen`](../tests/real_pty/pty_reopen.rs) and
      [`orbit-stale-socket`](../tests/real_pty/stale_socket.rs)
    - Laws [`detach_preserves_pid`](../LAWS.bend),
      [`reconnect_preserves_pid`](../LAWS.bend) and
      [`lifecycle_follows_its_contracts`](../LAWS.bend) (`orbit-laws`).
      `eon-sw60s` removed the two process-ID laws, and no current law replaces
      them.
    - Workspace suite
    - On macOS the stale-socket check passed for the previous Rust server; the
      transient PTY EIO check is Linux-only.
  - Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-9ef7p.2`: a terminal embedder in Consumer. The Result is unchanged.

## ORB-C2 — Sole terminal-state authority

- **Status:** Proved
- **Consumer:** Every Orbit runtime and attached client.
- **Trigger:** PTY bytes, client interaction, or terminal-generated responses
  change terminal state.
- **Result:**
  - Orbit alone owns libghostty terminal state and alone sends
    terminal-generated responses to the PTY.
  - A launcher can supply a foreground and background RGB pair as the
    terminal's initial and reset defaults. If omitted, those defaults are
    white foreground and black background. The pair is independent of the
    ANSI palette.
  - A single-colour OSC 10 (foreground) or OSC 11 (background) set changes
    the corresponding default for drawing. OSC 110 and OSC 111 restore the
    respective launch values. Each operation leaves the other slot and the
    ANSI palette intact.
  - An OSC 10 or OSC 11 query returns the slot's current RGB value to the
    same PTY, including before any override and after a reset. Queries work
    whether a client is attached or detached.
  - A resize or later attachment to the same live terminal retains these
    colours. The first complete frame after attachment reflects the live
    values under ORB-C4. Each fresh terminal starts from its own launch
    defaults.
- **Important failures:**
  - An invalid supplied pair refuses terminal launch before starting a PTY.
  - Client failure cannot duplicate a terminal response or transfer parser
    authority.
- **Owner:** Orbit's Rust host, the sole holder of libghostty terminal state.
- **Boundary:** Ordered client-visible effects beyond the current transport
  contract remain unproved.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.1` commit
  for the palette reset and the `eon-jjix` commit for launch colors.
  - **Environment:**
    - `eon-awmq.3` import on x86_64 Linux. `nix flake check -L` covered
      `orbit-laws`, `orbit-boundary`, `orbit-terminfo` and every
      `orbit-<name>` real-PTY check. Sandboxed `nix develop -c eon-test`
      ran the workspace and installer suites with `tests/lifecycle.rs`
      unmodified.
    - `eon-jjix` on x86_64 Linux. The packaged `orbit-command-line` check
      and sandboxed workspace and installer suites passed with libghostty-rs
      `9b598d6528c08c013407052767bb2e885ba869ba` and Ghostty
      `0fa3d577a5614150ff8e2c152de5fb9d5c6d2dec`.
  - **Evidence:**
    - [`palettes_are_exactly_sixteen_hex_colors`](../src/cli.rs)
    - [`ansi_palette_launch_is_visible_and_survives_reattachment`](../tests/lifecycle.rs)
    - [`orbit-command-line`](../tests/real_pty/command_line.rs) checks the
      launch palette, supplied default colors, exact replies, resets, resize
      and reattachment.
    - [`conformance_c2_parser_state_and_terminal_replies_survive_client_failure`](../tests/lifecycle.rs)
    - [`orbit-terminal-replies`](../tests/real_pty/terminal_replies.rs)
    - [`orbit-palette-reset`](../tests/real_pty/palette_reset.rs)
    - The [lifecycle cases](../tests/lifecycle.rs) exercise the standalone
      fallback and rejection before child launch.
    - Workspace suite

## ORB-C3 — Bounded interactive and metadata attachment

- **Status:** Partially proved
- **Consumer:** One local input-capable client, which in a run with management
  is the process the lease holder names (ORB-C13 `AttachAllow`), and one local
  read-only metadata observer.
- **Trigger:** A peer negotiates an explicit role on the private presentation
  endpoint.
- **Result:**
  - Orbit reserves presentation socket basenames beginning with the ASCII byte
    `~` for internal publication. Orbit rejects these basenames in public
    presentation addresses, and supported clients exclude them from connection
    and discovery. Orbit publishes a new presentation pathname only after its
    private mode-0600 stream socket is listening. If the host cannot stage and
    publish the endpoint within the platform's pathname limit, startup fails
    explicitly. Accept-queue pressure, process exit, and role admission keep
    their existing outcomes.
  - One client may own input while one observer receives only initial and changed
    terminal-authored title, raw working directory, presentation revision, and
    lifecycle.
  - The observer cannot send terminal, presentation, process, or lifecycle
    mutations.
  - **Interactive admission.** A run with management admits the input-capable
    client only from the process its current lease holder last named,
    matching the peer's process ID and process start identity, read from the
    connecting socket's credentials, at the `Hello`. Any other peer is
    answered `Busy` and closed, as a second client is. While no lease is held,
    or before the holder names a process, no peer is admitted. A run without
    management admits the first peer, as before. Naming never ends an
    existing attachment, and metadata-observer admission is unchanged.
- **Important failures:**
  - Excess roles, incompatible or malformed peers, slow readers, disconnect,
    and exit fail deterministically without disturbing the PTY, child, other
    role, or cleanup.
  - Invalid UTF-8 terminal metadata, such as a title libghostty cuts inside a
    character or a non-UTF-8 OSC 7 directory, reaches the client and observer
    as empty and never ends the terminal.
  - A peer whose credentials or process start cannot be read, or differ from
    the named process, is refused with `Busy`, changes no state, and leaves
    the slot free for the named process. A recycled process ID cannot match,
    because its start identity differs.
- **Owner:** Orbit's Bend admission policy and Rust socket transport with
  canonical `eon-orbit-protocol` ORBS v16; the named process comes from management
  v11 (ORB-C13), and the peer process ID and start identity come from Orbit's
  isolated Linux and Darwin peer-credential and process-start mechanics.
- **Consumes:** Canonical ORBS v7 behavior, preserved through ORBS v16; Venus
  and Eon consume it in this repository.
- **Boundary:** Visible text over ORBS, agent observation, multiple observers,
  multiple interactive clients, remote access, and process authority are
  excluded. The management lease holder reads visible text and history
  through ORB-C17 and sends paste, Enter and non-text key input through ORB-C5, without either ORBS role.
  Admission tells processes apart, not people or agents: same-user code that
  controls the named process or the lease holder is out of scope, since no
  same-UID sandbox is promised (ORB-C13).
- **Proof:** Earlier admission versions have the evidence below. Management
  v11 admission needs the re-proof named in Open proof.
  The `eon-awmq.3` import commit, with the
  `eon-title-utf8-ends-terminal-atq2` commit for invalid metadata and the
  `eon-agent-parity-a9g0.15` commit (`9c90032`) for interactive admission,
  proved installed by the `eon-agent-parity-a9g0.19` commit and on Darwin at
  `6ea9181` (`eon-mac-launch-kz4p.47`).
  Amended on 2026-11-27 (desk Rule 1 approval under Lucca's 2026-11-13 delegation) by `eon-fsxwy`: the publication change.
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified). For admission: `nix build --keep-going` of
    every `orbit-*` check on tree `7b02ce4` and 53 real-PTY checks again on
    `a75917e`, as `eon-agent-parity-a9g0.15` records, and an isolated
    installed Eon built from edge `acc29d2`
    (`/nix/store/n9qkzdwngqvcbxfpla66k57vjsqdwgga-eon-0.1.9`, Orbit
    `/nix/store/c6xzav8mbqbwp4dm4niyqy4n4s5774pr-yazelix-orbit-0.1.0`) in a
    private headless Sway 1.12. Darwin: `mac-proof.yml` run
    [41254939912](https://github.com/Yazelix/eon/actions/runs/41254939912) on
    edge `6ea9181` (tree `62b7f53`), a GitHub `macos-15` runner (Apple M1
    virtual machine `VirtualMac2,1`, 3 CPUs, 7 GiB, macOS 15.8.2 (24H232),
    Nix 2.35.2 without sandbox) in its logged-in GUI session, with the Eon
    built there (`/nix/store/p3vnvzr45lw8pbfl35w9ljfnkc3imj7d-eon-0.1.9`).
    For `eon-fsxwy`, exact-tree `x86_64-linux` workspace `eon-test` passed 2812/2812
    and optimized attach stress passed 200/200. Native `aarch64-darwin` runs are recorded at landing.
  - **Evidence:**
    - [`metadata_observer_is_canonical_read_only_and_reports_changes`](../src/socket.rs)
    - [`nonreading_observer_converges_on_the_latest_metadata`](../src/socket.rs)
    - [`metadata_observer_streams_inactive_title_and_cwd_without_owning_input`](../tests/lifecycle.rs)
    - Real-PTY checks [`orbit-slow-observer`](../tests/real_pty/slow_observer.rs),
      [`orbit-late-observer`](../tests/real_pty/late_observer.rs),
      [`orbit-detached-observer`](../tests/real_pty/detached_observer.rs),
      [`orbit-unsupported`](../tests/real_pty/unsupported.rs),
      [`orbit-silent-peer`](../tests/real_pty/silent_peer.rs) and
      [`orbit-attach-allow`](../tests/real_pty/attach_allow.rs)
    - Laws [`admission_answers_are_accounted`](../LAWS.bend),
      [`lifecycle_follows_its_contracts`](../LAWS.bend) and
      [`lease_authority_follows_its_contract`](../LAWS.bend) (`orbit-laws`)
    - Workspace suite
    - [`listener_publishes_only_after_listen`](../src/socket.rs)
    - [`listener_preserves_conflicts_and_cleans_up_failed_publication`](../src/socket.rs)
    - [`listener_reclaims_only_proven_stale_staging_sockets`](../src/socket.rs)
    - [`listener_validates_public_names_and_the_platform_path_limit`](../src/socket.rs)
    - [`standalone_rejects_reserved_presentation_name`](../../venus/src/launch.rs)
    - Installed: the `eon-ahzkt` ORBS probe's `Hello` got `Busy`, so its
      command was never sent, on a hidden tab's terminal, a hidden
      keep-alive popup's terminal, and the shown tab's terminal while the
      window was detached (on the eon 0.1.8 build
      `/nix/store/8s4gif4cdj6l70akszv87z1iyikc6ixc-eon-0.1.8`, before
      `9c90032`, it attached and the command ran). Venus attached at
      launch, to a later tab, a hidden workspace's tab and the popup when
      shown, and to each again after detach and `eon attach`; typing reached
      the later tab, the hidden workspace's tab and the popup.
    - Darwin: `orbit-attach-allow` passed natively, through Darwin's
      `LOCAL_PEERPID` peer process ID and `proc_pidinfo` process start. In
      the `admission` scenario step, an ORBS client that is not Eon got
      `Busy` and was closed with no further bytes on a hidden tab's terminal,
      a hidden keep-alive popup's terminal, and the shown tab's terminal
      while Venus was detached. Text Venus pasted reached a new tab's shell,
      the popup's shell and the tab's shell again after `eon attach`, each
      read back with `eon pane read`, and `eon pane send --enter` ran a
      command in the hidden shell.
  - Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: ORBS v15 and management v10 in Owner.
  - Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: typed IDs.
    User value: a valid management v11 lease still names the sole interactive
    peer, with unchanged ORBS framing. Estimated Rust cost shared with
    Child A, +105 production / +132 test.
- **Open proof:** Re-run `orbit-attach-allow` with a management v11 launch and
  lease on Linux and Apple Silicon Darwin. The ORBS Hello/Attached and
  metadata-observer fixtures must retain their framing and admission behavior.

## ORB-C4 — Coherent ordered presentation

- **Status:** Proved
- **Consumer:** One attached exact-version presentation client.
- **Trigger:** Attachment begins or authoritative terminal state changes.
- **Result:** Attachment starts with one complete frame at revision N and then
  receives strictly ordered later complete-frame revisions with no stale final
  presentation.
- **Important failures:** Split or synchronized output and a slow reader cannot
  publish partial state or violate final convergence.
- **Owner:** Orbit's Bend session policy, which decides each publication and
  its revision, and its Rust host's frame extraction and socket transport, with
  canonical session and complete-frame codecs.
- **Consumes:** Canonical ORBF v3 in ORBS v16; Venus and Eon consume it in this
  repository.
- **Boundary:** Native presentation quality remains Venus-owned.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.2` commit
  for held attachment and exact reattachment
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified)
  - **Evidence:**
    - [`orbit-synchronized-output`](../tests/real_pty/synchronized_output.rs)
      holds a split update, bounds it with the watchdog, and releases it at
      child exit.
    - [`orbit-three-attach`](../tests/real_pty/three_attach.rs)
    - [`orbit-held-attach`](../tests/real_pty/held_attach.rs) attaches during
      a held update, whose first frame waits for the release or the watchdog,
      and reattaches to a rich alternate screen with an identical frame.
    - [`output_queue_replaces_unstarted_presentations_within_its_bound`](../src/socket.rs)
    - Laws [`revision_next_is_ahead`](../LAWS.bend) and
      [`scrolling_and_selection_follow_their_contracts`](../LAWS.bend) (`orbit-laws`).
      `eon-yojgk` replaced the second law with
      [`requests_and_view_follow_their_contracts`](../LAWS.bend).
    - Workspace suite

## ORB-C5 — Semantic terminal interaction

- **Status:** Partially proved
- **Consumer:** Attached clients sending key, mouse, focus, paste, or resize
  interaction, and the management lease holder (ORB-C13) sending paste, Enter
  or semantic key input with a quiet window.
- **Trigger:** Orbit accepts one canonical semantic input message or begins one
  revision-bound left-pointer sequence, or Orbit accepts one management lease
  input request: a paste of up to 64 KiB, one Enter key, or one semantic key
  from Orbit's bounded 74-key lease set, each with a quiet window of 0 to
  65,535 ms.
- **Result:**
  - Orbit encodes terminal interaction against its authoritative terminal
    state.
  - When mouse tracking is active and Shift is absent, Orbit pins the
    left-pointer sequence to terminal input and encodes each positional phase
    once through its existing terminal-aware mouse encoder.
  - Otherwise Orbit pins the sequence to host selection; Shift always selects
    host text.
  - Lease input is encoded exactly as an attached client's input would be:
    - a lease paste as an attached client's `Paste`, bracketed when the
      program enabled bracketed paste;
    - a lease Enter as an unmodified Enter press, plus its release when the
      terminal's keyboard mode reports releases;
    - a lease key as that key's press and release (when the keyboard mode
      reports releases) with its modifiers and canonical layout metadata:
      the 26 functional keys (`F1`–`F12`, arrows, `Home`, `End`, `PageUp`,
      `PageDown`, `Insert`, `Delete`, `Escape`, `Enter`, `Tab`, `Backspace`)
      carry no printable text, no unshifted codepoint and no consumed
      modifiers; `Space` and the 47 US-QWERTY printable ASCII keys carry
      their canonical unshifted codepoint, printable layout text (shifted
      when `Shift` is set, unshifted otherwise) on both press and release,
      and consumed `Shift` only when `Shift` alone changes the character
      (`Space` consumes none). The encoder governs Kitty associated text
      independently (suppressing associated text on every release and under
      modifiers that prevent text, while retaining printable metadata for
      `modifyOtherKeys`, control chords such as `Ctrl+Shift+-`, and Kitty
      shifted alternates on both press and release). Orbit encodes these
      canonical `KeyEvent`s identically to equivalent canonical attached-
      client events (note: pinned macOS Winit supplies no text on release,
      so a native macOS `Shift+r` release omits the shifted `:82` alternate
      in Kitty mode 31 that this canonical synthetic release carries).
  - Each lease paste is written whole, in owner-loop order with the attached
    client's input, never interleaved with it.
  - Lease input needs no attachment, works whether or not a client is
    attached, and changes no presentation, viewport, selection or attachment
    state.
  - Orbit keeps the time an attached client's input last wrote to the PTY,
    counting a key press or repeat and a paste. A key release, focus, mouse,
    wheel, selection or resize does not count. Lease input never counts.
    Lease input that arrives with a nonzero quiet window, less than that
    window after that time or while such input still waits in Orbit's queue
    for the PTY, is refused (`typing`) and writes nothing. Orbit
    tests this and writes the input in one step, so no client input lands
    between the test and the write. A zero window never refuses for typing.
  - The reply acknowledges that Orbit accepted the encoded bytes into its
    ordered PTY write queue (the encoding may be empty in the active keyboard
    mode, and queued bytes are discarded if the PTY closes before draining)
    and says whether a paste was bracketed.
- **Important failures:** Invalid or terminal-forbidden input fails without
  fallback text or duplicate insertion. Invalid phase order, pressure, cancel,
  endpoint loss, or a terminal-mode change cannot switch an active sequence,
  emit partial input, or synthesize terminal input. Lease input after child
  exit is impossible because the run has ended (ORB-C13). Orbit first decodes
  the lease request, including the requirement for nonempty UTF-8 paste
  text. For a decoded request, it checks the typing quiet window before
  semantic checks such as paste mode, the key allowlist, and modifiers. A
  quiet-window refusal (`typing`) writes nothing and keeps the lease. Once
  the quiet window is satisfied (or zero), a lease
  paste containing a line feed or carriage return while the program has not
  enabled bracketed paste is refused (`unbracketed-newline`) and writes
  nothing, and a lease key outside the 74-key set or carrying any modifier
  bit outside Shift, Ctrl, Alt and Super (including lock, side or unknown
  bits, even when a side bit is paired with its base modifier) is refused
  (`invalid-input`), writes nothing, and keeps the lease.
- **Owner:** Canonical platform-neutral `eon-orbit-protocol` values, Orbit's Bend
  selection policy for the pointer route, and its Rust host's libghostty input
  encoding.
- **Consumes:** Canonical ORBS v9 semantic input, preserved through ORBS v16,
  and management v11 lease input; Venus and Eon consume it in this repository.
- **Boundary:** Candidate-list IME and native input quality remain Venus-owned.
  Lease input admits only the 74 canonical keys (F1–F12, arrows, Home, End,
  PageUp, PageDown, Insert, Delete, Escape, Enter, Tab, Backspace, Space, and
  the 47 US-QWERTY ASCII letter, digit and punctuation keys) with Shift,
  Ctrl, Alt and Super modifiers; it carries no other keys, lock or side
  modifier bits, multi-key sequences, mouse, focus or resize, and raw bytes are
  never written. Orbit tells an attached client's input from lease input, not
  a person from a program. Whatever drives the attached client, such as a
  synthetic keystroke from code running as the same user, counts as typing.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.1` commit
  for the Kitty release and the `eon-agent-parity-a9g0.15` commit
  (`9c90032`) for lease input, proved installed by the
  `eon-agent-parity-a9g0.19` commit, and the `eon-buys1.1` commit for the
  quiet window. Historical management v9 evidence (`eon-260mh.2.4`, approved
  on 2026-11-17 by eon-lead under Lucca's delegation): management v9 first
  added the 22 non-text lease keys (F1-F12, arrows, Home, End, PageUp,
  PageDown, Insert, Delete) with Shift, Ctrl, Alt and Super, built with no
  text and no unshifted codepoint, refusing all other keys and modifier bits
  (`invalid-input`); that v9 slice was proved by the `eon-260mh.2.4` commit's
  `orbit-lease-input` check (`a_lease_key_is_a_client_key_without_text`), and
  the rest kept its proof. Management v10 widens the set to 74 keys with
  canonical US-QWERTY printable metadata above (management v10 evidence below).
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified). For lease input: `nix build --keep-going`
    of every `orbit-*` check on tree `7b02ce4` and 53 real-PTY checks again
    on `a75917e`, as `eon-agent-parity-a9g0.15` records, and the isolated
    installed Eon recorded under ORB-C3. For the quiet window: on tree
    `0f4ec83`, `nix build --keep-going` of every `orbit-*` check with
    `default`, `bundle-relink`, `bundle-launch`, `eonbase-closure` and
    `managed-command-path`, and sandboxed `nix develop -c eon-test`
    (workspace and installer), as `eon-buys1.1` records
  - **Evidence:**
    - [`canonical_input_uses_libghostty_encoding`](../src/input.rs)
    - [`kitty_release_never_falls_back_to_text`](../src/input.rs)
    - [`conformance_c5_authoritative_input_modes_and_resize_survive_detach`](../tests/lifecycle.rs)
    - Real-PTY checks [`orbit-selection`](../tests/real_pty/selection.rs),
      [`orbit-mouse`](../tests/real_pty/mouse.rs),
      [`orbit-key-live`](../tests/real_pty/key_live.rs),
      [`orbit-paste-flood`](../tests/real_pty/paste_flood.rs) and
      [`orbit-lease-input`](../tests/real_pty/lease_input.rs), whose
      quiet-window cases and their three sensitivity checks
      [BEHAVIOR.md](BEHAVIOR.md#lease-input) records
    - Laws [`requests_and_view_follow_their_contracts`](../LAWS.bend) and
      [`lease_authority_follows_its_contract`](../LAWS.bend) (`orbit-laws`)
    - Workspace suite
    - Installed, through `eon pane send`: lease pastes reached a hidden
      tab's nushell, a hidden workspace's nushell and a hidden popup's bash
      bracketed, and `cat` unbracketed; a line break for `cat` was refused
      and wrote nothing; the lease Enter ran each shell line and submitted
      prompts to Claude Code 2.1.303 and Codex 0.166.0, which answered them.
    - Management v10 expanded 74-key lease input
      (`eon-pane-send-key-vlgu0`, `eon-0um2b`): exhaustive 74-key × 16-modifier
      `orbit-protocol` and `libghostty-vt` unit checks with platform-aware
      independent byte expectations (`Ctrl+C`, `Ctrl+Shift+-`, shifted
      press/release `R` and `?`, `Shift+Left` Kitty mode 31 press/release,
      zero associated text on the 26 functional keys in Kitty mode 31, `Alt`/
      `Super` platform expectations matching `Options::fromTerminal`, and parity
      with Venus for equivalent canonical `KeyEvent`s across legacy, DECCKM,
      modifyOtherKeys mode 2 and Kitty modes 1, 3 and 31 — noting that pinned
      macOS Winit supplies no text on release, so a native macOS `Shift+r`
      release lacks the shifted `:82` alternate that the synthetic release
      carries in Kitty mode 31) plus `orbit-lease-input` real-PTY checks
      verifying quiet-window-satisfied `invalid-input` and `typing` precedence
      on `LeaseInput::Key`.
      Landed in `c6e9762b`. Darwin candidate run `45695256680` covers
      the real-PTY suite on its candidate tree.
  - Amended on 2026-12-01 (approved by eon-desk, item 18) by `eon-28737`: lease input validation order.

## ORB-C6 — Rich presentation without silent degradation

- **Status:** Proved
- **Consumer:** Every canonical presentation client.
- **Trigger:** Orbit extracts or encodes terminal presentation state.
- **Result:** The boundary carries rich terminal state or explicitly declares an
  unsupported capability; it never silently collapses to a plain-text grid.
- **Important failures:**
  - Malformed cell-width topology fails at every admission boundary.
  - A hyperlink URI that is not valid UTF-8 reaches the client as no link: the
    cell keeps its text, in frames and previews, and the terminal keeps
    running.
  - When a frame or a preview would pass the frame budget, every cell keeps
    its first codepoint; full cell text and then hyperlinks are kept in
    reading order while they fit; the rest reach the client as their first
    codepoint and as no link, and the terminal keeps running.
- **Owner:** Orbit's authoritative extraction and synchronized publication with
  canonical `eon-orbit-protocol` values and codecs.
- **Consumes:** Canonical ORBF v3 in ORBS v16; Venus and Eon consume it in this
  repository.
- **Boundary:** A frame states `kitty_graphics` true exactly when it carries
  ORB-C16's graphics state; one that does not, such as every ORBF v2 frame,
  declares Kitty graphics unsupported. Kitty features outside ORB-C16 are its
  recorded gaps, and ORB-C16's Boundary names each, including those nothing
  marks.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.2` commit
  for direct rows, width roles, protection and reflow, the
  `eon-osc8-invalid-utf8-ymts` commit for invalid hyperlink URIs, and the
  `eon-frame-budget-links-m62b` and `eon-frame-budget-text-kzze` commits for
  hyperlinks and cell text past the frame budget, and the `eon-57t2p.13`
  commit for previews past it.
  Amended on 2026-12-08 (approved by eon-desk under Lucca's delegation) by `eon-57t2p.13`: the budget clause covers
  previews.
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified). For `eon-57t2p.13`: sandboxed
    workspace `eon-test` and the `nix build` of the `orbit-held-attach`,
    `orbit-late-observer` and `orbit-preview` checks with the other
    real-PTY checks ORB-C8 lists
  - **Evidence:**
    - [`terminal_frame_uses_the_canonical_protocol_owner`](../src/frame.rs)
    - [`vertical_preview_reads_history_nearest_first`](../src/frame.rs)
    - [`direct_rows_match_rich_canonical_frame_rows`](../src/frame.rs)
    - [`orbit-held-attach`](../tests/real_pty/held_attach.rs) reads bold, a
      hyperlink, wide and combining graphemes and the cursor from a real PTY's
      rich alternate screen, and reattaches to an identical frame.
    - [`orbf_v2_cell_width_topology_is_validated_at_every_acceptance_boundary`](../crates/protocol/src/lib.rs)
    - [`orbit-late-observer`](../tests/real_pty/late_observer.rs) prints an
      OSC 8 link whose URI is not UTF-8 and reads its text without the link,
      with the terminal running; `vertical_preview_reads_history_nearest_first`
      reads the same in a preview row.
    - [`hyperlinks_over_the_frame_budget_keep_the_frame`](../src/frame.rs)
      reads a frame whose 2,000-byte links over most of the screen exceed
      the budget: every cell keeps its text and a reading-order prefix of
      the links, and one more link would not encode. A preview of the same
      rows once in history keeps all 24 rows, every cell's text and a
      nearest-first prefix of the links as long as the encoded rows allow:
      one more link would not encode.
    - [`cell_text_over_the_frame_budget_keeps_first_codepoints`](../src/frame.rs)
      reads cells with 64 combining marks against a budget their text
      exceeds: full text in reading order while it fits, the first codepoint
      in the rest, and links only after the text.
    - Canonical ORBF-in-ORBS codec checks in the workspace suite
    - Amended on 2026-10-27 (under Lucca's standing approval of 2026-10-26, relayed by eon-overseer) by `orb-j2i.2`: static graphics joined
      this contract, and the proof above predates them. From `orb-j2i.11`,
      frames state `kitty_graphics` true, carry placement entries and blank
      placeholder cells, and Venus draws the images. ORB-C16's proof covers
      that: its real-PTY checks on Orbit's side, and `orb-j2i.12`'s installed
      proof of Yazi's previews.

## ORB-C7 — Bounded attachment pressure

- **Status:** Proved
- **Consumer:** Interactive attachments and metadata observers.
- **Trigger:** A client reads slowly, breaks, or disconnects while Orbit continues
  processing PTY state.
- **Result:** Authoritative PTY processing, the other role, and cleanup remain
  live with bounded output buffering and history. One partially transmitted
  maximum frame still leaves bounded capacity for one atomic maximum scroll
  outcome.
- **Important failures:** Pressure disconnects the failing client instead of
  blocking the owner loop or admitting a partial result.
- **Owner:** Orbit's Rust socket transport, with output bounds and pressure
  decisions from its Bend session policy.
- **Boundary:** The proof covers one local input client plus one metadata
  observer.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.2` commit
  for the worker's output bound
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified)
  - **Evidence:**
    - [`output_queue_replaces_unstarted_presentations_within_its_bound`](../src/socket.rs)
    - [`output_queue_keeps_scroll_outcomes_and_admits_them_before_moving`](../src/socket.rs)
    - [`pressured_interactive_client_is_reported_without_waiting`](../src/socket.rs)
    - [`worker_bound_admits_a_maximum_scroll_outcome_behind_a_started_maximum_frame`](../src/socket.rs),
      at the bound the built worker sends
    - [`observer_pressure_is_metadata_its_queue_cannot_take`](../src/socket.rs)
    - [`authoritative_viewport_survives_detach_and_slow_reader_pressure`](../tests/lifecycle.rs)
    - [`metadata_observer_streams_inactive_title_and_cwd_without_owning_input`](../tests/lifecycle.rs)
    - Real-PTY checks
      [`orbit-interactive-pressure`](../tests/real_pty/interactive_pressure.rs),
      [`orbit-slow-observer`](../tests/real_pty/slow_observer.rs),
      [`orbit-refused-flush`](../tests/real_pty/refused_flush.rs),
      [`orbit-lifecycle`](../tests/real_pty/lifecycle.rs) and
      [`orbit-scroll`](../tests/real_pty/scroll.rs)
    - Workspace suite

## ORB-C8 — Retained history and authoritative scrolling

- **Status:** Partially proved
- **Consumer:** One healthy exact-version attached client.
- **Trigger:** The client previews or commits relative vertical movement from a
  complete-frame revision it has presented, or requests an absolute return to
  live output, or ticks an active host selection at the top or bottom row;
  PTY output may advance Orbit before the request is handled.
- **Result:**
  - Each Session configures libghostty with a 16 MiB primary-history byte budget;
    retained rows are content-dependent and the active viewport may exceed it.
  - Every complete frame includes the bounded display-row position described
    above, including frames carried in wheel and signed-scroll outcomes.
  - Preview returns up to one active viewport of canonical rows, nearest first
    in the requested direction, without mutation, and names the current
    authoritative revision whose state it inspected.
    Once admitted to the client output queue, a preview answer is sent in order
    or the attachment ends, unless the output queue cannot hold it within its
    byte cap alongside a newer frame; then the newer frame can replace an
    unstarted preview answer and the client asks again.
    After that replacement, for a client with one outstanding preview, Orbit
    protects the next admitted preview answer on that attachment until it is
    written or the attachment ends. Orbit coalesces newer pending frames and
    resumes sending them after the protected answer drains, subject to
    synchronized output and the existing byte cap.
    During protection Orbit can hold one newer preview before Bend decides it.
    A later preview replaces the held request, and Bend rejects the displaced
    request with `Failure(PreviewSuperseded)`, which clients may ignore.
    After the interactive output queue drains, Bend decides the latest held
    request against current authority and routing. A held request ends with
    the attachment. Other request kinds can reach Bend while it waits.
  - Commit accepts a nonzero signed distance from -1,024 through 1,024 rows,
    resolves it against current authoritative terminal state, applies it once,
    clears active selection, advances authority once, and returns requested and
    applied rows, one authoritative frame, and the next bounded row window or
    edge.
  - During DEC 2026 synchronized output, Orbit holds at most one unresolved
    preview or commit until DEC 2026 ends or the existing one-second watchdog
    fires. Orbit then re-evaluates authoritative routing and resolves the
    request once without exposing partial state.
  - Negative movement goes toward older history, positive movement goes toward
    the live area, and movement clamps at history boundaries.
  - An explicit return-to-live action moves any retained primary viewport to
    zero in one authoritative complete frame without sending PTY input. It
    clears host selection and does not require a client-side row counter.
  - During an active primary-screen host selection, one ORBS v16 selection
    tick moves at most one row in its requested direction. Up from the top
    row moves toward older retained history. Down from the bottom row moves
    toward live output. Orbit returns the signed requested and applied
    distance, one complete frame, and the next bounded preview in that
    direction, preserving the tracked gesture. Zero applied rows reports
    the oldest edge for up or the live edge for down.
  - A successful semantic key or paste that emits PTY bytes returns primary
    history to the live area; management lease input does not; detach does
    not transfer, reconstruct, or reset viewport ownership.
- **Important failures:**
  - Terminal-owned mouse tracking or alternate-screen mode 1007 returns
    terminal-owned without PTY input, mutation, or revision advance.
  - A preview resolves with an answer or a failure, subject to the queue
    replacement and attachment-end rules above. Future authority, malformed or
    out-of-range distance, and pressure fail before mutation. Bend rejects a
    second non-terminal-routed request that reaches its occupied synchronized
    output slot. Lagging relative preview,
    scroll, and selection revisions resolve against current authority; future
    revisions and unrelated coordinate- or phase-bound input remain strict.
  - Return-to-live rejects terminal-owned or alternate-screen routing; under
    synchronized output it waits for the existing release/watchdog boundary,
    and full client output pressure fails before viewport mutation.
  - A selection tick rejects absent or terminal-routed gestures, positions
    outside the row for its direction, and alternate-screen state without PTY
    input or viewport mutation. Synchronized output holds at most one unresolved
    tick, and bounded output pressure fails before movement.
- **Owner:** Orbit's Bend vertical policy and its Rust host's synchronized
  output handling, with libghostty's native viewport, byte-budgeted history,
  one canonical row extractor, and bounded output queue.
- **Consumes:** Canonical ORBF v3 in accepted ORBS v16; Venus and Eon consume
  it in this repository.
- **Boundary:** Arbitrary line-count guarantees, gesture cadence, velocity,
  kinetic effects, graphics, and restart persistence are excluded. Physical
  wheels retain their typed terminal-routed or one-row behavior. This does
  not accept Eonova, or any
  ORBS v16 client on Apple Silicon (Venus or Eon); ORB-C14 covers Orbit's own
  native behavior.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.3` commit
  for scroll position, selection clearing and granular ticks.
  Amended on 2026-11-26 (approved by eon-desk under Lucca's standing 2026-11-13 delegation) by `eon-41sxd`: a successful semantic paste that emits PTY
  bytes returns primary history to the live area, while management lease
  input does not. The `eon-41sxd` commit proves it.
  Amended on 2026-12-02 (approved by eon-desk) by `eon-preview-answer-survives-frames-u979`: protected preview delivery under pressure, with proof in the `eon-preview-answer-survives-frames-u979` landing commit.
  Amended on 2026-12-04 (approved by the chief of staff and Lucca) by `eon-preview-answer-survives-frames-u979`: account for superseded held previews through Bend and ORBS v16, with proof in the same landing commit.
  Re-proved at the `eon-57t2p.13` commit, whose previews keep every row and
  degrade under ORB-C6's frame budget instead of leaving out the rows past
  it.
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified). For `eon-41sxd`: the `orbit-laws` and
    `orbit-boundary` checks, 52 of 54 real-PTY checks (every ORB-C8 one)
    against release Orbit through `eon-test`, and sandboxed workspace
    `eon-test`; `orbit-schema-mismatch` and `orbit-terminal-identity` need
    Nix fixtures and run in the landing `nix build` of the `orbit-*` checks.
    For `eon-57t2p.13`: sandboxed workspace `eon-test` and the `nix build`
    of the real-PTY checks below
  - **Evidence:**
    - Real-PTY checks [`orbit-history`](../tests/real_pty/history.rs),
      [`orbit-preview`](../tests/real_pty/preview.rs),
      [`orbit-scroll`](../tests/real_pty/scroll.rs),
      [`orbit-return-to-live`](../tests/real_pty/return_to_live.rs),
      [`orbit-mouse`](../tests/real_pty/mouse.rs),
      [`orbit-key-live`](../tests/real_pty/key_live.rs),
      [`orbit-lease-input`](../tests/real_pty/lease_input.rs) (lease input
      leaves the viewport in history) and
      [`orbit-selection-tick`](../tests/real_pty/selection_tick.rs)
    - [`orbit-selection-tick`](../tests/real_pty/selection_tick.rs) also
      finds a presented selection cleared by a commit toward live and by a
      return to live, with rows of it still in view.
    - [`paste_and_keys_that_write_return_to_live`](../src/pty.rs)
    - [`vertical_preview_reads_history_nearest_first`](../src/frame.rs) and,
      for a preview past the frame budget,
      [`hyperlinks_over_the_frame_budget_keep_the_frame`](../src/frame.rs)
    - [`scroll_position_follows_reflow_eviction_and_clears`](../src/frame.rs)
      follows the position through output below a held viewport, the alternate
      screen, reflow, byte-budget eviction, `CSI 3 J` and reset.
    - [`upward_ticks_extend_cells_spans_and_lines_with_unicode_copy`](../src/pointer.rs)
    - [`output_queue_keeps_scroll_outcomes_and_admits_them_before_moving`](../src/socket.rs)
    - [`output_queue_replaces_unstarted_presentations_within_its_bound`](../src/socket.rs),
      [`protected_preview_replays_on_wake_and_exit`](../src/host.rs), and Venus's
      [`terminal_scroll_keeps_one_preview_outstanding_across_frames`](../../venus/src/application/scroll.rs).
    - [`superseded_preview_preserves_the_current_gesture_without_a_notice`](../../venus/src/application/tests/retry.rs)
      checks Venus's handling of the typed failure.
    - Laws [`vertical_answers_are_accounted`](../LAWS.bend),
      [`vertical_future_requests_fail`](../LAWS.bend),
      [`vertical_routed_requests_answer_at_once`](../LAWS.bend),
      [`vertical_nothing_resolves_while_held`](../LAWS.bend),
      [`vertical_release_resolves_waiting`](../LAWS.bend) and
      [`scrolling_and_selection_follow_their_contracts`](../LAWS.bend)
      (`orbit-laws`). `eon-yojgk` replaced these laws, except
      `vertical_nothing_resolves_while_held`, with
      [`requests_and_view_follow_their_contracts`](../LAWS.bend).
    - [`scroll_position_is_canonical_at_every_acceptance_boundary`](../crates/protocol/src/lib.rs)
    - [`vertical_scroll_batches_are_bounded_and_canonical`](../crates/protocol/src/session/tests.rs)
    - [`return_to_live_has_zero_payload`](../crates/protocol/src/session/tests.rs)
    - [`authoritative_viewport_survives_detach_and_slow_reader_pressure`](../tests/lifecycle.rs)
    - Workspace suite
- **Open proof:**
  - Pending re-proof in this repository: installed scrollback and
    ReturnToLive through Venus (`eon-monorepo-2oko.6` dogfood item 9 was not
    exercised).

## ORB-C9 — Authoritative bounded selection and copy

- **Status:** Partially proved
- **Consumer:** One healthy exact-version ORBS v16 attachment.
- **Trigger:** The client begins, updates, finishes, cancels, or copies one
  left-pointer sequence. A held host gesture may tick upward with a top-row
  surface position or downward with a bottom-row surface position. Pointer
  phases carry current modifiers. Begin names a frame the client presented
  and a monotonic press timestamp.
- **Result:**
  - Orbit chooses host selection when authoritative terminal mouse tracking is
    absent or Shift is present, and keeps that route through Finish or Cancel.
  - Orbit alone resolves pointer positions, click repetition, cell, word,
    space-delimited span, and logical-line boundaries, selected presentation,
    and copied text through libghostty's tracked gesture APIs.
  - A Begin from an already-presented, non-future revision resolves once against
    current authoritative terminal state, so intervening PTY output cannot
    starve selection admission.
  - One press-drag selects cells, two select words using unchanged default word
    boundaries, three select space-delimited spans including punctuation, and
    four or more select logical lines. Drags extend at the corresponding
    granularity; spans and logical lines cross soft wraps. ASCII space/tab,
    unwritten cells, and hard line breaks delimit spans; other Unicode
    whitespace remains text. Clicking written space/tab selects its contiguous
    delimiter run, subject to the existing copy trimming. The repeat distance
    is one cell width and the repeat interval is 500 milliseconds.
  - Release freezes one bounded plain-text value that later output, resize,
    reflow, or screen transition cannot reinterpret or erase, and returns it
    for the semantic selection clipboard. Explicit Copy returns the same frozen
    text for the ordinary clipboard.
  - The selected presentation marks what the copy keeps. On each row Orbit marks
    the selected cells up to the last one whose text the trimmed copy keeps,
    with the second cell of a wide character; trailing unwritten cells and
    spaces stay unmarked. A soft-wrapped row stays marked to the end of its
    selected range while copied text follows on its logical line. Where later
    copied text follows, a soft-wrapped row with no text in its selected range
    ends the copy's line, so it shows only its first selected cell. Where the
    trimmed copy includes a hard line break after the row, Orbit also marks the
    first selected cell after the row's kept text, or the first selected cell of
    a row with none, which shows the break, so a blank line inside the selection
    shows only that cell; a row whose kept text reaches the end of its selected
    range has none. A selection that copies nothing marks no cell. For a
    selection that continues below the viewport, Orbit reads its remainder to
    decide the same. Orbit marks no cell outside the selected range libghostty
    presents except the second cell of a selected wide character.
  - An accepted Finish returns one ordered typed completion naming the
    authoritative presentation revision at sequence completion. A client may
    send another press immediately when it already presented that revision;
    otherwise it waits for the exact frame.
  - Orbit discards wholly unsent presentation frames from earlier host drag
    phases before publishing the current phase, so release cannot replay an
    obsolete selection-frame backlog.
  - Compatible PTY output preserves an active host gesture, repeat-click
    classification, and libghostty-tracked selection as content moves, including
    into scrollback. Output that newly enables terminal mouse tracking or leaves
    no valid tracked gesture anchor, including on a different active screen,
    clears the active host selection and resets gesture state; read-only preview
    does not.
  - An explicit tick while the host gesture is held extends that same
    libghostty-tracked selection into the newly visible top or bottom row in
    its requested direction (ORB-C8), including across multiple viewports.
    Release freezes the resulting exact text.
  - An ordered client cancel resets an abandoned gesture and clears its partial
    selected presentation without producing copied text.
  - A newer valid press replaces prior selected presentation and frozen text;
    client loss or exit clears them without resetting the ORB-C8 viewport.
- **Important failures:**
  - A backwards press timestamp safely starts a new single-click sequence.
  - Future revisions, invalid surface coordinates or phase order, formatting
    overflow, pressure, focus loss, or pointer capture loss reject or explicitly
    cancel the gesture without partial state, text, mixed routing, or invented
    terminal input.
  - Synchronized output may defer a host Finish frame or a terminal Begin frame
    that clears prior host selection; the completion preserves the exact held
    revision until presentation resumes or the attachment ends.
  - Selection work and buffering remain bounded and cannot block authoritative
    PTY processing or cleanup.
  - A partially written frame remains ordered and completes before a newer
    selection frame.
  - A tick with no valid host gesture or a position outside the row for its
    direction fails without movement or PTY input. An invalidated tracked
    anchor cancels the gesture.
- **Owner:** Orbit's Bend selection policy and its Rust host's pointer
  mechanism, with authoritative mouse modes, libghostty current-viewport
  gesture selection, and canonical ORBS v16. Venus owns native event delivery
  and clipboard effects.
- **Consumes:** Accepted ORBS v16 and ORB-C7 bounded-pressure behavior; Venus
  and Eon consume it in this repository.
- **Boundary:** Configurable word separators or click thresholds, block selection,
  cadence, semantic command-output selection, search, graphics, and restart
  persistence are excluded.
  Spans retain native word-selection limits: a wide-character trailing spacer
  can stop the selected span (`a;界,é` selects `a;界`). This inherited
  libghostty limitation is outside the click-ladder correction.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.3` commit
  for history, span delimiters, drag-back, highlighted cells and pressure, and
  the `eon-jur9p` commit for the trimmed highlight.
  Amended on 2026-11-28 (approved by desk under Lucca's 2026-11-13 delegation; the empty soft-wrapped row sentence, conditioned on later copied text, and "the selected range libghostty presents" approved by desk on 2026-11-28 under the same delegation) by `eon-jur9p`: trimmed highlight.
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified)
  - **Evidence:**
    - [`the_click_ladder_selects_cells_words_spans_and_lines_across_wraps`](../src/pointer.rs)
      checks soft wraps, compatible live output between press and release,
      fourth/fifth clicks, a late reset and exactly which cells are
      highlighted.
    - [`spans_end_only_at_ascii_space_tab_and_unwritten_cells`](../src/pointer.rs),
      [`a_drag_back_to_the_press_cell_clears_the_selection`](../src/pointer.rs)
      and [`a_held_gesture_survives_output_that_scrolls_it_into_history`](../src/pointer.rs)
    - [`the_highlight_spells_the_copy_with_one_stub_per_line_break`](../src/frame.rs)
      rebuilds the copied text from the marked cells for short lines, reversed
      selections, a blank line, printed trailing spaces, soft wraps, wide text at
      both selection edges and across a wrap, tabs, combining marks, a graphics
      placeholder, a wrapped row erased afterwards and selections ending on the
      wrap's wide spacer, asserts each row's exact marks, and checks every mark
      lies in the row's selected range as libghostty renders it or is the second
      cell of a marked wide character.
    - [`a_selection_past_the_viewport_bottom_keeps_only_what_follows`](../src/frame.rs)
      reads text, unwritten rows, spaces, soft-wrap continuations and a wide
      character wrapped below the viewport, and keeps those facts until they are
      cleared or the selection's end changes.
    - [`pty_output_renews_the_selection_below_the_viewport`](../src/pty.rs)
      shows a real child's output below the viewport in the next frame, through
      the PTY read that clears those facts.
    - [`orbit-selection`](../tests/real_pty/selection.rs) checks the route,
      Shift, Cancel, the click ladder's frozen text for both copy effects,
      Finish revisions, terminal-routed mouse bytes and client-scoped copy
      through canonical messages, and that the child's exit clears a
      presented selection.
    - [`orbit-selection-tick`](../tests/real_pty/selection_tick.rs) covers more
      than one viewport, synchronized deferral, oldest-edge stop, and exact
      release copy.
    - [`orbit-return-to-live`](../tests/real_pty/return_to_live.rs) refuses
      a host press for output pressure, leaving no sequence.
    - [`output_that_enables_mouse_tracking_unanchors_the_host_selection`](../src/pointer.rs)
    - [`output_queue_replaces_unstarted_presentations_within_its_bound`](../src/socket.rs)
    - Laws [`selection_answers_are_accounted`](../LAWS.bend),
      [`selection_shift_selects_on_the_host`](../LAWS.bend),
      [`selection_future_press_fails`](../LAWS.bend) and
      [`scrolling_and_selection_follow_their_contracts`](../LAWS.bend)
      (`orbit-laws`). `eon-sw60s` and `eon-yojgk` replaced these laws with
      [`requests_and_view_follow_their_contracts`](../LAWS.bend).
    - [`every_client_message_round_trips`](../crates/protocol/src/session/tests.rs)
      and [`malformed_typed_payloads_are_rejected`](../crates/protocol/src/session/tests.rs)
      cover the exact ORBS v13 action and invalid positions.
    - [`conformance_c9_selection_copy_is_authoritative_bounded_and_client_scoped`](../tests/lifecycle.rs)
    - Workspace suite
- **Open proof:**
  - Pending re-proof in this repository: the installed click selection
    ladder, drag selection and copy/paste through Venus
    (`eon-monorepo-2oko.6` dogfood item 9 was not exercised).

## ORB-C10 — Eon terminal identity

- **Status:** Partially proved
- **Consumer:** Every Orbit-owned PTY child and its launch environment.
- **Trigger:** Orbit launches a PTY child.
- **Result:** The child receives `TERM=eon` and `COLORTERM=truecolor`; the launch
  environment supplies the repository-owned compiled `eon` terminfo entry
  inheriting `xterm-256color`, so lookup and `clear` succeed. On Linux the
  entry advertises `Smulx` for underline styles 0 (off), 1 (single), 2
  (double), 3 (curly), 4 (dotted) and 5 (dashed), and `Setulc` for an
  independent 24-bit RGB underline colour supplied as a packed `0xRRGGBB`
  parameter. The macOS entry does not advertise these extensions; its
  existing capabilities and 4096-byte legacy-entry bound remain unchanged
  (follow-up `eon-nbjco`). On macOS the
  entry is also readable by the system's ncurses, so programs such as
  `/bin/zsh` and `less` resolve `eon` too: it is written in the legacy
  terminfo format, which caps `pairs` at 32767 where `xterm-256color` has
  65536, and found under both the `e/` and `65/` directory names.
- **Important failures:** Missing or invalid terminfo is exposed by lookup and
  real-PTY behavior checks rather than hidden by a fallback identity.
- **Owner:** Orbit's Rust host, which spawns the PTY child, and
  [`terminfo/eon.terminfo`](../terminfo/eon.terminfo) on Linux and
  [`terminfo/eon-darwin.terminfo`](../terminfo/eon-darwin.terminfo) on macOS;
  Eon installs the entry.
- **Boundary:** Other distribution formats remain outside this contract's proof.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-khndw` commit
  (`5f54ea1`) for the Linux underlines
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified). For the Linux underlines: the exact
    candidate and Linux environment, as `eon-khndw` records
  - **Evidence:**
    - `orbit-terminfo` checks that the Nix build's `tic`-compiled entry, with
      only the package's `share/terminfo`, resolves through `infocmp -x eon`
      and that `TERM=eon tput clear` emits the clear sequence it inherits from
      `xterm-256color`; without that directory `eon` is unknown.
    - [`orbit-terminal-identity`](../tests/real_pty/terminal_identity.rs)
      checks through a real PTY that the child sees `TERM=eon`,
      `COLORTERM=truecolor` and only the package's terminfo, and that `clear`
      exits 0 and blanks the next frame. The host sets `TERM` and `COLORTERM`
      when it spawns the child in [`src/pty.rs`](../src/pty.rs).
    - Linux underlines, at the `eon-khndw` commit:
      - `orbit-terminfo` expands every style and RGB channel boundaries from
        the compiled entry; `orbit-terminal-identity` sends its `tput` output
        through a real PTY and reads a curly RGB underline, independent
        foreground and reset from the canonical frame.
      - [`styled_underlines_keep_independent_colors_and_resets`](../src/frame.rs)
        covers styles 0–5, both RGB separator forms and style/colour resets.
      - Isolated native Helix/Neovim diagnostic captures for installed proof,
        as `eon-khndw` records.
- **Open proof:** The macOS clause has one native read, outside this
  contract's accepted proof: ORB-C14's `mac-proof final` at `0e47d26`
  (`eon-mac-launch-kz4p.12`) ran the system's `/usr/bin/infocmp eon` and
  `TERM=eon /usr/bin/tput clear` with an empty `HOME`. With only the package's
  `share/terminfo` on `TERMINFO_DIRS`, `infocmp` printed the entry and
  `tput clear` matched `xterm-256color`'s; without it, `infocmp` found no
  `eon`. That entry predates `orbit/terminfo/eon-darwin.terminfo`
  (`eon-khndw`), which keeps its content and build. From Linux,
  `orbit-terminfo-darwin` (`eon-mac-launch-kz4p.20`) builds the macOS entry and
  checks that it starts with the legacy magic 0432, fits the legacy reader's
  4096 bytes, is reachable as `e/eon` and `65/eon`, and differs from the Linux
  entry only in `pairs` and the Linux-only `Smulx`/`Setulc` extensions.
  Programs other than `infocmp` and `tput`, such as `/bin/zsh` and `less`,
  have no native check.

## ORB-C11 — Ordered terminal-authored clipboard writes

- **Status:** Proved
- **Consumer:** One healthy ORBS v16 attachment and its native clipboard owner.
- **Trigger:** The terminal emits one clipboard write with exactly one nonempty
  UTF-8 `text/plain` representation.
- **Result:** Orbit transports the normalized standard, selection, or primary
  destination once and in order before the complete frame from the same PTY
  turn; Orbit owns interpretation and transport while the client owns native
  policy and delivery.
- **Important failures:** Invalid UTF-8 or NUL text, clears, unsupported
  representations, payloads above 1 MiB, detached writes, and bounded pressure
  fail without retention, replay, or silent coalescing; pressure disconnects the
  client.
- **Owner:** Orbit's Rust host, which captures and transports the writes, and
  its Bend session policy, which orders and bounds them, with libghostty
  normalized effects and canonical ORBS v16.
- **Consumes:** Canonical ORBS v16.
- **Boundary:** Ordinary clipboard delivery, Wayland without data-control,
  broader compositors, and non-Linux policy remain unproved.
- **Proof:** the `eon-awmq.3` import commit, with the `eon-awmq.7.4` commit
  for clipboard writes under output pressure
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified)
  - **Evidence:**
    - [`src/socket.rs`](../src/socket.rs) ordered bounded output checks
    - [`orbit-clipboard`](../tests/real_pty/clipboard.rs) checks order before
      the frame of the same read, a write during a held update, refused clear
      and detached writes, and an overflowing read that ends the attachment
      with no write and no replay.
    - [`clipboard_capture_is_attached_typed_and_bounded`](../src/pty.rs)
    - [`orbit-clipboard-pressure`](../tests/real_pty/clipboard_pressure.rs)
      fills a non-reading client's queue with writes, which ends the
      attachment; a new client receives none of them.
    - Workspace suite
  - Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: ORBS v15 in Owner.

## ORB-C12 — Bounded Session shutdown

- **Status:** Partially proved
- **Consumer:** Orbit lifecycle signals and canonical management Stop.
- **Trigger:** Orbit accepts SIGINT, SIGTERM, SIGHUP, or management Stop after
  launching one PTY Session, or a command launched with `--resume-stops` stops
  on a POSIX job-control signal.
- **Result:**
  - Orbit succeeds only after reaping its direct PTY child.
  - An already-exited child is reaped without signaling a recyclable PID.
  - Otherwise Orbit sends SIGHUP to the initial PTY process group and, when
    distinct and available, the terminal's current foreground process group,
    then gives the direct child up to 500 ms to exit.
  - If the child remains unreaped, Orbit SIGKILLs its still-stable initial
    group (except under `--resume-stops`, where escalation goes through the job
    parent as below) and rereads the current foreground group before
    escalation. If the child exits during grace, Orbit sends no later signal to
    a cached foreground-group number.
  - After escalation, management Stop succeeds once the direct child is reaped;
    a child not reaped within two seconds keeps the run and its live record
    until it is reaped, then Stop succeeds with its outcome. After a
    termination signal, Orbit requires the direct child to be reaped within two
    seconds.
  - When launched with `--resume-stops`, Orbit runs a minimal session-leader
    job-control parent as its direct PTY child. That parent starts the command
    in its own non-orphaned foreground process group, forwards `SIGHUP` to that
    group, propagates the command's exit status or terminating signal, and
    resumes the command's group with `SIGCONT` whenever the command stops on
    `SIGTSTP`, `SIGTTIN` or `SIGTTOU` (never `SIGSTOP`). Startup fails with the
    command's spawn error if the command cannot start. On escalation Orbit
    signals the job parent (SIGUSR1 with SIGCONT), which SIGKILLs the
    command's group, reaps it and re-raises SIGKILL. Orbit does not SIGKILL
    the job parent. A parent that cannot relay ends in bounded non-success.
    The parent forwards SIGHUP and SIGTERM to the command group unchanged.
- **Important failures:**
  - An already-gone signal target is benign; every other signaling or reaping
    failure is bounded non-success.
  - PID reuse, foreground-group changes, child exit during grace, and writing
    descendants cannot cause delayed signaling, and only a child the kernel
    never releases after a management Stop extends server lifetime.
  - Client disconnection remains the non-destructive ORB-C1 detach path.
- **Owner:** Orbit's Bend session policy decides the stop and its result; its
  Rust host carries out graceful timing, escalation, and direct-child reaping
  with its Unix PTY and process-group mechanics.
- **Boundary:**
  - Deliberately detached processes, non-foreground groups outside the initial
    group, and SIGHUP-ignoring foreground jobs whose shell exits during grace may
    survive. A distinct foreground process group that Orbit lacks permission to
    signal (EPERM) is treated the same way: the grace period still runs and Stop
    completes with a tombstone once the direct child is reaped, while every
    other non-benign signal or wait error remains bounded non-success.
  - Orbit scans no process names, ancestry, session IDs, or procfs and claims no
    whole-descendant cleanup. Direct-child HUP and reaping were proved natively
    on Apple Silicon macOS for the previous Rust server (ORB-C14); the special
    detached and foreground-group topology remains Linux-proved only.
- **Proof:** the `eon-awmq.3` import commit, with the
  `eon-orbit-stop-not-reaped-7vb4` commit for a management Stop whose child is
  reaped after escalation; the `eon-wdknp` commit covers shutdown wait/signal
  failure reporting, bounded worker cleanup, and the unsignalable (`EPERM`)
  distinct foreground-group clause inside the host/platform helpers by unit
  fault injection only
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer,
    `tests/lifecycle.rs` unmodified);
    the previous Rust server installed as
    `/nix/store/gg71kiz3k854f4xihasr1pwligypznl3-eon-0.1.0` driven
    headlessly by a Kinestra recipe on a private headless Sway (wlroots, pixman);
    Apple M2 macOS 26.7.1 native `cargo test --locked -p yazelix-orbit -p
    orbit-protocol` of the previous Rust server at
    `4910b81e9d68942a65ad96ad21e03385de7144f5` (`eon-orb-c14-mac-reproof-l8rz`)
  - **Evidence:**
    - [`shutdown_hups_the_unreaped_direct_child`](../tests/lifecycle.rs)
    - [`shutdown_escalates_foreground_and_permits_a_detached_process`](../tests/lifecycle.rs)
    - [`stale_socket_and_safe_signal_shutdown`](../tests/lifecycle.rs)
    - [`writing_descendant_cannot_hold_server_open_after_known_child_exit`](../tests/lifecycle.rs)
    - Real-PTY checks
      [`orbit-guardian-containment`](../tests/real_pty/guardian_containment.rs),
      [`orbit-descendant-exit`](../tests/real_pty/descendant_exit.rs),
      [`orbit-observer-finish`](../tests/real_pty/observer_finish.rs),
      [`orbit-stopped-client-exit`](../tests/real_pty/stopped_client_exit.rs),
      [`orbit-unreaped-stop`](../tests/real_pty/unreaped_stop.rs) and
      [`orbit-job-control`](../tests/real_pty/job_control.rs)
    - Laws [`bounded_stop_preserves_pid`](../LAWS.bend),
      [`pre_reap_events_preserve_stopped`](../LAWS.bend) and
      [`lifecycle_follows_its_contracts`](../LAWS.bend) (`orbit-laws`).
      `eon-sw60s` removed `bounded_stop_preserves_pid`, which no current law
      replaces, and folded `pre_reap_events_preserve_stopped` into
      `lifecycle_follows_its_contracts`, which checks nothing after the
      session has stopped.
    - Workspace suite
    - Eon consumes this shutdown boundary; `eon-monorepo-2oko.6` dogfood
      checklist item 12 stops the installed generation.
    - On macOS the direct-child HUP, safe signal shutdown and management Stop
      checks passed for the previous Rust server; the escalation and
      writing-descendant checks are Linux-only.
    - [`containment_reports_wait_and_signal_failures`](../src/host.rs) and
      [`signals_validate_ids_and_fall_back_to_the_direct_child`](../src/platform.rs)
      exercise wait errors, non-benign signal errors, bounded worker cleanup,
      and the unsignalable (`EPERM`) distinct foreground-group boundary inside
      the host/platform helpers by unit fault injection only (an unprivileged
      harness cannot raise kernel `EPERM` at the OS boundary).
  - Amended on 2026-12-04 (approved by eon-desk) by `eon-wdknp`: unsignalable (EPERM) distinct foreground process group in Boundary.
  - Amended on 2026-12-10 (approved under the owner's delegation) by `eon-m7x9h`: ORB-C12 `--resume-stops`.
- **Open proof:**
  - Real OS-boundary proof of a kernel-raised `EPERM` on a distinct foreground
    process group (requires a cross-UID or privileged foreground job outside
    unprivileged test sandboxes); `eon-wdknp` exercises the `EPERM` path only
    in unit fault injection inside the shared helpers.

## ORB-C13 — Same-boot management ownership

- **Status:** Partially proved
- **Consumer:** One local Eon launcher and one later replacement on the same boot
  and login.
- **Trigger:** A launcher prepares an owned mode-0600 record, Orbit crosses Ready,
  the original supervisor disappears, or a replacement acquires management.
- **Result:**
  - The launcher may retain an empty exact owned mode-0600 record inode before
    spawn. Orbit serializes Ready by attempting one exclusive lock; a held claim
    stops startup without marking or publishing.
  - After winning, Orbit revalidates and marks the retained inode, then
    atomically replaces its pathname with the canonical live record.
  - Only a launcher winning the still-empty retained inode may use pre-Ready
    local-child rollback.
  - After Ready, supervisor loss does not stop or hold open the Orbit run.
  - One replacement may acquire the sole private management lease only after
    a live handshake matches:
    - the canonical logical Session ID `terminal-N` and fresh run ID `run-…`;
    - the exact record plus component and management generations;
    - Orbit PID and start identity, both endpoint identities, and expected peer
      UID.
  - N is a positive unsigned 64-bit integer in ASCII decimal with no leading
    zero or sign. A run ID is `run-` followed by one or more groups of lowercase
    ASCII letters and digits, separated by single hyphens, at most 128 bytes
    including the prefix. Launch, management message and record codecs require
    canonical IDs in their respective fields.
  - Files and process metadata locate or corroborate a candidate but never
    authorize attach or Stop.
  - Lease disconnect before Stop is non-destructive. Two replacements produce
    one winner and one Busy loser; accepted Stop is not cancelled by disconnect.
  - Management carries only bounded identity, live status, the ORB-C15
    `ProgramStatus` request, the ORB-C17 `ReadVisible` and `ReadHistory`
    requests, the ORB-C5
    lease input request with its quiet window, the ORB-C3 `AttachAllow`
    request, and explicit Stop,
    with one request and response in flight.
  - `AttachAllow` names one process, by process ID and process start
    identity, as the only peer ORB-C3 may admit as the interactive client.
    Orbit records the name without checking that the process exists; ORB-C3
    matches it at admission. A later `AttachAllow` replaces the name. The name
    belongs to the lease that set it: when that lease ends, no process is
    named until the next lease holder names one.
  - Canonical ORBS remains a separate one-input-client plus
    one-metadata-observer boundary retaining ORB-C1 through ORB-C11.
  - Stop succeeds only through the validated lease after ORB-C12 succeeds.
  - Natural child exit and successful Stop atomically replace the live record
    with one non-authoritative terminal tombstone containing termination reason
    and exact exit-code-or-signal outcome, then remove only exact endpoints.
- **Important failures:**
  - Untyped, malformed and wrong-kind live IDs are rejected. Launch validates
    them before spawning the child or publishing Ready. A malformed message or
    record cannot authorize adoption, attachment or Stop. Validation or transport
    failure authorizes no PID, process group, process name, pathname, procfs scan,
    cgroup, or pidfd fallback.
  - Bounds are explicit:
    - Eon new-terminal spawn, Ready and lease acquisition: fifteen seconds;
      recovery: five seconds; failed-start rollback: a fresh five seconds;
    - Orbit incomplete handshake: one second;
    - each management message and record: 4 KiB, except one ORB-C17
      `ReadVisible` reply, whose text is at most 1 MiB, one ORB-C17
      `History` reply, whose text is at most 8 MiB, and one ORB-C5 lease
      input request, whose pasted text is at most 64 KiB;
    - each identity: 128 UTF-8 bytes;
    - failure detail: 1 KiB.
  - Runtime directories must be exact UID-owned mode-0700 directories; sockets
    and regular records must be exact UID-owned mode-0600 objects.
  - Symlinks, unexpected types, wrong ownership or mode, replacement, overflow,
    malformed or incompatible state, and slow peers fail closed without blocking
    PTY, presentation, child observation, or shutdown.
  - Management messages (`ORBM`) and records (`ORBR` live records and
    tombstones) carry management version 11 in their frame header and reject
    other versions with `UnsupportedVersion`. `RECORD_GENERATION` remains 1.
    Mixed-version recovery fails closed and Eon's live update refuses a
    mismatched host before handoff. Presentation uses its own wire versions.
- **Owner:** Orbit's private management owner and canonical protocol package
  own the logical Session and run grammars and validate their fields. Platform
  mechanics remain isolated. Eon owns consumer policy and supplies the IDs.
- **Consumes:** Canonical management v11, ORB-C12, ORB-C3, ORB-C5 and ORB-C17.
- **Boundary:**
  - The contract is per live Orbit run. Eon retains topology, enumeration,
    cleanup, and recovery policy.
  - No workspace topology, retained log, Orbit or machine restart, logout or
    reboot survival, multiplayer, remote access, public protocol,
    service-manager requirement, or same-UID sandbox is promised.
  - Platform-neutral identity, lease, status, and failure values use shared
    endpoint, permission, record, and polling mechanics with isolated Linux and
    Darwin peer-credential and process-start identity mechanisms.
- **Proof:** The evidence below applies to its named earlier versions. V11
  codec, launch and mixed-version recovery proof is pending under Open proof.
  The `eon-awmq.3` import commit, with the `eon-awmq.7.4` commit
  for untrusted records and runtime directories, the
  `eon-agent-sidebar-yx8.5` commit for management v2, and the
  `eon-agent-parity-a9g0.15` commit (`9c90032`) for the management v4
  requests, proved installed by the `eon-agent-parity-a9g0.19` commit, and
  the `eon-7cf0y.8` commit for management v5 (the `ProgramStatus`
  foreground), the `eon-buys1.1` commit for management v6 (the lease
  input quiet window), and the `eon-u5bvd.2` commit for management v7
  (`ReadHistory`).
  Amended on 2026-11-11 (approved by Lucca, relayed by eon-overseer) by `eon-g3vdz` / `eon-l4e7s`: distinguish the
  fifteen-second new-terminal budget from five-second recovery and fresh
  five-second rollback. Ready marking and management-only cleanup authority
  remain unchanged. Proof is limited to the beads' exact-tree checks and
  isolated Linux observations; these consumer-budget checks do not broaden
  Orbit's proved platform scope.
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, `orbit-terminfo`, every `orbit-<name>` real-PTY
    check); sandboxed `nix develop -c eon-test` (workspace and installer;
    `tests/lifecycle.rs` unmodified by the import, and changed only for the
    `--management-v2` flag in `eon-agent-sidebar-yx8.5`);
    Apple M2 macOS 26.7.1 native `cargo test --locked -p yazelix-orbit -p
    orbit-protocol` of the previous Rust server at
    `4910b81e9d68942a65ad96ad21e03385de7144f5` (`eon-orb-c14-mac-reproof-l8rz`)
  - **Evidence:**
    - [`managed_run_survives_launcher_loss_and_has_one_replacement_owner`](../tests/lifecycle.rs)
    - [`management_authority_negatives_fail_closed_without_stopping_session`](../tests/lifecycle.rs)
    - Real-PTY checks
      [`orbit-management-record`](../tests/real_pty/management_record.rs),
      which also refuses symlinked, FIFO, wrong-mode and directory records and
      wrong-mode or symlinked runtime directories before publishing, and
      [`orbit-management-lease`](../tests/real_pty/management_lease.rs)
    - Laws [`lease_authority_follows_its_contract`](../LAWS.bend) and
      [`lifecycle_follows_its_contracts`](../LAWS.bend) (`orbit-laws`)
    - Workspace suite
    - Eon consumed management v2 in this repository at the
      `eon-agent-sidebar-yx8.5` commit.
    - Both lifecycle checks passed on macOS for the previous Rust server; the
      managed run's `/proc` check that the PTY child inherits no Orbit
      listener is Linux-only.
    - Management v4 (`eon-agent-parity-a9g0.15`): real-PTY checks
      [`orbit-attach-allow`](../tests/real_pty/attach_allow.rs),
      [`orbit-visible-text`](../tests/real_pty/visible_text.rs) and
      [`orbit-lease-input`](../tests/real_pty/lease_input.rs), the law
      `management_allow_needs_the_lease`, and the changed audits under
      `management_answers_are_accounted` and
      `management_follows_its_contract`: all `orbit-*` checks on tree
      `7b02ce4` and 53 real-PTY checks again on `a75917e`, as that bead
      records. `eon-mu63o` replaces those laws with
      [`lease_authority_follows_its_contract`](../LAWS.bend).
    - Installed (`eon-agent-parity-a9g0.19`, the Eon recorded under ORB-C3):
      Eon Runtime's lease served `eon pane read` and `eon pane send` for
      hidden terminals, and its `AttachAllow` let only Venus attach. With one
      terminal's Orbit stopped (`SIGSTOP`), a read failed after 2 s while
      other terminals answered; after `SIGCONT` the lease served the
      next read and send.
    - Management v10 (`eon-pane-send-key-vlgu0`, `c6e9762b`): the codec
      rejects v9-framed `ORBR` live records and tombstones
      (`UnsupportedVersion`). Update preflight refuses v9 hosts
      (`HostProtocol`) before handoff.
  - Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: typed IDs.
    User value: Orbit validates each live identity kind before allowing
    management. Estimated Rust cost shared with Child A, +105 production /
    +132 test.
- **Open proof:** Re-prove the v11 ORBM/ORBR boundary with
  `live_identity_requires_canonical_kinds`, the managed-launch refusal and
  the real-PTY `orbit-management-record`/`orbit-management-lease` fixtures.
  Mixed-version recovery in Runtime is covered by EON-C15's pending
  `sessions::tests::discovery_fails_closed_on_a_management_v10_record`,
  replacing its v9 case. EON-C15 also requires old-host preflight refusal.

## ORB-C14 — Apple Silicon macOS platform

- **Status:** Proved
- **Consumer:** A native Orbit user on `aarch64-darwin`.
- **Trigger:** The Orbit server launches one ordinary or managed PTY Session
  with local Unix endpoints on Apple Silicon macOS.
- **Result:** The same Rust host, Bend worker, terminal authority, semantic
  input, canonical protocols, and presentation frames used on Linux preserve the
  native platform-sensitive parts of ORB-C1 through ORB-C13. Shared Unix logic
  owns PTY, process-group, signal, polling, descriptor, resize, EOF, socket,
  permission, and cleanup behavior. For PTY and identity work, rustix supplies
  the PTY ioctls, and libc supplies isolated Darwin peer, process-start and
  foreground-group calls. ORB-C13 management preserves the same
  platform-neutral authority and failure contract.
- **Important failures:** Unsupported Darwin mechanics, unsafe endpoint or peer
  identity, incompatible libghostty behavior, lifecycle mismatch, or incomplete
  native evidence fails explicitly. Target evaluation or compilation alone is
  not a runtime or support claim.
- **Owner:** Orbit's Rust host owns native mechanics; its Bend session policy
  and the protocol owners retain every product invariant.
- **Boundary:** The contract covers ordinary and managed Orbit Sessions,
  including bounded direct-child shutdown. Venus and Eon integration, Nix
  packaging, `x86_64-darwin`, signing, notarization, direct distribution,
  remote transport, and restart persistence remain unsupported.
- **Proof:** `0e47d26df690c7ff4b2f1a000e174b307a17e656` (Apple Silicon,
  native), `eon-mac-launch-kz4p.12`. Earlier native runs: the previous Rust
  server at `4910b81e9d68942a65ad96ad21e03385de7144f5`, and bend-orbit, which
  this tree imports, at `b017e4f02f2e85f2566957c6d503e330491aabd4`.
  - **Environment:** `0e47d26`: Apple M2 Mac mini (Mac14,3, 16 GiB) rented
    from Scaleway, macOS 27.2 (26B123), `aarch64-apple-darwin`, one 1920x1080
    scale-1 display. Nix 2.35.4; the dev shell's Rust 1.95.0, clang 21.1.8,
    zig 0.17.0 and bun 1.3.13; Bend
    `234cb9b950800f20b15feafcb4ce2f43e76e7fae`; Ghostty
    `521cf2c5d30bd48028ca61546c64e7913764073d` through ghostty-rs
    `9ede35b8ea94a55ed3608408d67e102883129f1e`. `mac-proof final` ran from
    `github:Yazelix/eon/0e47d26df690c7ff4b2f1a000e174b307a17e656` in a
    logged-in GUI session, driven over SSH. Every `checks.aarch64-darwin`
    output at this revision was built on that Mac, none substituted. Archive
    `eon-mac-final-0e47d26df690-2026-10-29.tar.gz`, sha256
    `1b9512a7e1330868dc94748cd3248626f01345e690cdc3032c0af703bdb3c652`.
    Earlier runs: Apple M2 (16 GiB), macOS 26.7.1 (25G241),
    `aarch64-apple-darwin`. The previous server: native
    `cargo test --locked -p yazelix-orbit -p orbit-protocol` with Rust 1.96.0,
    recorded in `eon-orb-c14-mac-reproof-l8rz`. bend-orbit: native build with
    Rust 1.95.0, zig 0.15.2, bun 1.3.13 and Bend
    `234cb9b950800f20b15feafcb4ce2f43e76e7fae`, recorded in
    `borb-orbit-in-bend-lj8.79` in the bend-orbit repository. Both used the
    macOS 15.4 Command Line Tools SDK and Ghostty
    `a887df42c56f6de86c0fe6da9c4eeca37931e083`.
  - **Evidence:**
    - At `0e47d26`:
      - `orbit-laws` passed. Its derivation is unchanged from the one the same
        Mac built natively in an earlier run that day, whose build log printed
        `ALL PROOFS CHECK` for `PROOF.bend`.
      - All 49 real-PTY checks that the macOS build compiles passed as
        `checks.aarch64-darwin.orbit-*`: every check except
        [`orbit-unreaped-stop`](../tests/real_pty/unreaped_stop.rs), including
        [`orbit-management-lease`](../tests/real_pty/management_lease.rs) and
        [`orbit-program-status`](../tests/real_pty/program_status.rs).
      - `orbit-boundary`, `orbit-terminfo` and `orbit-terminfo-darwin` passed.
      - `cargo test` passed natively for `yazelix-orbit`, with 55 unit tests
        and 15 of [`tests/lifecycle.rs`](../tests/lifecycle.rs)'s tests,
        including
        `managed_run_survives_launcher_loss_and_has_one_replacement_owner`;
        for `orbit-protocol` (29); and for `orbit-governance` (4). None
        failed.
    - Earlier runs:
      - The previous server passed all 74 protocol, management, unit and
        lifecycle tests natively, including the `conformance_` corpus.
      - bend-orbit printed `ALL PROOFS CHECK` for `PROOF.bend` and passed its
        24 Rust unit tests, all 36 real-PTY checks, and 15 of
        [`tests/lifecycle.rs`](../tests/lifecycle.rs)'s 18 tests; the other
        three are Linux-only.
    - [`managed_run_survives_launcher_loss_and_has_one_replacement_owner`](../tests/lifecycle.rs)
      checks a managed run's Darwin `proc_pidinfo` process-start identity
      against an independent read, and
      [`orbit-management-lease`](../tests/real_pty/management_lease.rs)
      exercises the Darwin `getpeereid` peer identity; on macOS the real-PTY
      checks use `lsof` where Linux reads `/proc`.
  - Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: PTY ioctls and Darwin identity calls.
- **Open proof:** [`orbit-unreaped-stop`](../tests/real_pty/unreaped_stop.rs)
  holds the child unreaped with Linux's `PTRACE_SEIZE`, which macOS lacks, so
  a Stop whose child cannot be reaped is checked on Linux only. Tests and
  assertions that read Linux-only process state do not run on macOS. Eon
  records its own macOS proof under `EON-C7` in
  [`docs/CONTRACTS.md`](../../docs/CONTRACTS.md). This proof predates
  management v4; ORB-C3 records the Darwin proof of its admission of only the
  named process (`eon-agent-parity-a9g0.15`), whose peer process ID and process
  start come from Darwin's `LOCAL_PEERPID` and `proc_pidinfo`.

## ORB-C15 — Program status records

- **Status:** Partially proved
- **Consumer:**
  - a program in an Orbit terminal that speaks the Program Status Protocol
    (OSC 7501, rev 0.4), such as Claude Code 2.1.295 or later, or Codex 0.163
    or later;
  - Eon Runtime, which reads the records through management (ORB-C13).
- **Trigger:**
  - PTY output carries the probe `OSC 7501 ; ? ST` or a report
    `OSC 7501 ; pairs ST`;
  - an OSC 133 `A` prompt mark arrives;
  - the PTY foreground process group changes;
  - the child exits;
  - RIS arrives, which libghostty reports as a program-status clear with an
    empty id;
  - a management `ProgramStatus` request arrives.
- **Result:**
  - **Probe.** While Orbit sets libghostty's program-status callback and its
    PTY write callback, the library answers the probe. The answer is written
    before the reply to a DA1 query that follows the probe.
  - **Deviations from spec rev 0.4.** There are four:
    - the foreground-group drop under Lifetime, which is not a spec event;
    - child exit ends the Orbit run, so `done` and `error` records end with
      it, although the spec says they survive process exit (EON-C31 accepts
      this);
    - CLI read-back, which EON-C31 covers.
    - a `title` or `msg` that a later one in the same report replaces is not
      decoded, so bad base64, bad text or too many decoded bytes in it do not
      discard the report.
  - **Reports.** Everything else follows spec rev 0.4. These rules are for
    reports without raw control bytes, which do not belong in one.
    - Orbit ignores spaces around keys and values. It skips a pair with no `=`,
      an unknown key or, except in `id`, a value byte outside
      `A-Za-z0-9_.,+/=-`. If a key repeats, the last value that is not skipped
      counts.
    - A report with a skipped pair still applies, unless a rule below discards
      it. It replaces its record, so a `title` or `msg` sent only in a skipped
      pair becomes empty. A `state=clear` with no `id` still removes every
      record. The spec both skips such a pair and discards bad base64, and does
      not say which wins. Orbit skips the pair.
    - Orbit discards the whole report, and changes no record, in these cases:
      - In a pair with `=`, the key is over 16 bytes or the value is over the
        limit of its key, even if the pair is skipped or a later one replaces
        it: `msg` 2732 bytes, `title` 256, `app` 32, `id` 128 with 32 per
        segment and 8 levels.
      - Any `id` is empty or invalid. Orbit never falls back to the root record.
      - The `title` or `msg` that counts is not standard base64 (padding is
        optional), decodes to over 192 bytes (`title`) or 2048 (`msg`), is not
        UTF-8, or contains control characters.
      - `state` is missing, or the one that counts is unknown.
    - Some invalid values that count are treated as absent and do not discard
      the report: an `app` with characters outside its set, an unknown `kind`,
      and an out-of-range `progress`.
    - Orbit disarms bidi-override and invisible format characters.
    - A valid report replaces the record with its `id`; an absent `id` means
      the root record. A record holds `state`
      (`idle | working | done | blocked | error`), `kind` (blocked only),
      `progress`, `app`, `title` and `msg`. A record without `app` inherits
      the `app` of its nearest ancestor when Orbit answers.
    - OSC 7501 is the sole source of program status, so no precedence among
      sources applies.
  - **Clearing.** `state=clear:id=X` removes X and every record beneath it.
    `state=clear` with no `id` removes all records, and so does RIS.
  - **Neutral per-record facts.** Orbit derives no attention meaning.
    - **Update sequence.** One counter per terminal increases by one on each
      accepted report, clear and lifetime drop, so the Runtime sees removals.
    - **Creation sequence.** The update sequence of the report that created
      the record. Later reports keep it; a record that is cleared, dropped or
      evicted and then reported again is a new record with a new one.
    - **Change sequence.** The update sequence at which the record's state
      last changed. Creating a record counts as a change; a same-state
      re-report keeps it.
    - **Previous state.** The state before that change, or none for a newly
      created record.
    - **Ages.** The Orbit-monotonic ages, in milliseconds, of the last update
      and of the last state change.
  - **Background processes.** On each `ProgramStatus` request, while Orbit
    holds at least one record, Orbit counts the terminal's background
    processes: processes that descend, by parent process, from a member of
    the PTY foreground process group, are not in that group, are neither
    stopped nor zombies, and started at least 1 s before the request. Orbit
    walks at most 512 processes below its child and counts at most 255; a
    walk that reaches either bound reports the bound. Under ORB-C12
    `--resume-stops`, the child's own group means the launched command's group
    and the walk starts below the launched command. The count is 0 while
    Orbit holds no records. It is a neutral terminal fact, like the terminal
    title: Orbit gives it no status meaning. A process that leaves the tree,
    such as a double fork that init adopts, is not counted. Linux reads
    `/proc`; macOS uses libproc, which ORB-C14's native proof at `0e47d26`
    ran through `orbit-program-status`.
    Each reply also identifies the counted processes by PID and kernel
    process-start identity, in the same sample and under the same 512-process
    walk and 255-count bounds. It carries at most 16 distinct identities and
    an explicit completeness flag. Completeness is false if a counted identity
    could not be obtained, the identity list would exceed 16, or the walk or
    count reaches its bound. A count of 255 remains conservative and
    potentially incomplete. A consumer must not infer the absence of
    background work from an incomplete list. An unavailable process-start
    identity leaves that counted process unidentified.
    The reply also carries the sampled foreground group leader's PID and start
    identity, or none when that identity cannot be established.
    These facts give no process an agent, helper, idle or finished meaning.
    Orbit does not exclude helpers and does not expose process command lines
    or environments.
  - **Foreground.** Each `ProgramStatus` reply also carries the terminal's
    foreground: `child` when the PTY's foreground process group is the
    child's own group, `other` when it is another group, and `unknown` when
    the terminal has none or Orbit cannot read it. Under ORB-C12
    `--resume-stops`, the child's own group means the launched command's group.
    Orbit samples it
    (`tcgetpgrp` on the PTY) when it builds the reply, whether or not it
    holds records. It is a neutral terminal fact, like the terminal title and
    the background count: Orbit gives it no status meaning, and Eon decides
    what it means (EON-C11). It uses the same POSIX `tcgetpgrp` on Linux and
    macOS; ORB-C14's accepted native proof at `0e47d26` predates the
    foreground.
  - **Lifetime.** Orbit removes `working` and `blocked` records on any of
    these:
    - the child exits, which ends the run and every record with it;
    - an OSC 133 `A` prompt mark arrives;
    - the PTY foreground process group changes to the child's own group from
      a different group. Under ORB-C12 `--resume-stops`, the child's own group
      means the launched command's group.
      - This applies only on terminals that have never sent OSC 133 `A`. The
        latch is permanent, so one nested `nu` in a Bash pane turns the rule
        off for the rest of that run. This is accepted for 1.0.
      - It is edge-triggered. It is sampled at the start of each PTY read,
        before that read's bytes are processed, and on each `ProgramStatus`
        request. A report in the same read therefore comes after the edge and
        survives it.
      - A popup tool that is the child never triggers it while it keeps the
        foreground group.
      - With prompt marks (Nushell emits them natively), a shell script that
        reports its own work (`status working; rsync …; status done`) keeps
        its record until the prompt.
      - Without prompt marks (Eon's managed Bash today),
        `status working; make; make test` loses its `working` record when a
        job returns to the shell. Sampling can miss a short return, so this
        happens unpredictably. This is accepted for 1.0; shipping OSC 133 for
        Bash is a follow-up.

    Lifetime drops apply in byte-stream order: a prompt mark or foreground
    edge drops only the `working` and `blocked` records that exist at that
    point in the stream, and a report after it, even in the same PTY read,
    survives. `done`, `error` and `idle` records remain until the program
    replaces or clears them, or the run ends. Orbit uses no expiry and no
    heartbeat. The spec forbids requiring re-sends and leaves to the terminal
    when to stop showing `done` or `error`; EON-C31 decides that.
  - **ProgramStatus reply.** One request gets one reply of at most 4 KiB. It
    carries the record count, the background process count, up to 16 counted
    process identities, their completeness flag, the optional foreground group
    leader identity, the foreground, the terminal's latest update sequence,
    the terminal title, the creation sequence of each record omitted for size,
    and as many records as fit in a
    neutral fill order: first `blocked`, `error` and `done`, most recent
    change first; then every other record, most recent change first.
    Each record carries its full `id`, `state`, `kind`, `progress`, `app`
    (32 bytes or less), `title` (96 or less) and `msg` (256 or less), its
    update sequence, creation sequence, change sequence, previous state and
    both ages. Orbit truncates only `title` and `msg`, at UTF-8 boundaries.
    The process identities, their completeness flag, the optional foreground
    identity and omitted creation sequences count toward the 4 KiB; omitted
    creation sequences let a reader tell a record omitted for size from one
    Orbit no longer holds. The terminal title is the window title that ORBS
    metadata publishes (OSC 0
    and 2), empty when the terminal has none or its title is not valid
    UTF-8. Orbit removes its control characters and the invisible characters
    it removes from record text, and cuts it to 64 bytes at a UTF-8
    boundary. It is a neutral terminal fact, not a record, and Orbit gives
    it no status meaning. With every record and
    the terminal title at their bounds, the reply fits six records while the
    terminal holds 14 or fewer, even with all 16 process identities and the
    foreground identity present, and at least three when the terminal holds
    256. More records fit when their text or process metadata is smaller.
- **Important failures:**
  - Orbit ignores a report over 4096 bytes if it ends in ST, or over 4095 if it
    ends in BEL. The count runs from `ESC ]` through the ending, without raw
    control bytes in between. The spec allows a lower limit.
  - Past 256 records, Orbit evicts the least-recently-updated one.
  - Status work never blocks PTY reading. A report causes no frame or
    metadata publication beyond what the PTY read that carried it already
    causes (ORB-C4 unchanged).
- **Owner:**
  - The Rust host owns raw observation and mechanism
    ([HOST.md](HOST.md#what-rust-holds)): it parses reports through
    libghostty, stores records with their neutral facts, applies the spec's
    eviction, and assembles reply content, the terminal title and foreground
    included, by the fixed fill order.
  - The Bend worker decides from one-line numeric facts:
    - whether a prompt mark or foreground-group edge drops the `working` and
      `blocked` records;
    - whether to answer a `ProgramStatus` request or refuse it with Busy. It
      never defers. Orbit targets an answer within 250 ms. The worker-stall
      bound ([HOST.md](HOST.md#processes-and-pipes)) caps each fact and
      decision exchange at 2 s, and an answer needs at most two exchanges: a
      foreground-edge drop decision, then the answer. Host turn scheduling
      can add to that. A stalled worker ends that terminal's run, as it does
      for every exchange. The Runtime's own 250 ms poll deadline covers a
      miss: a miss keeps the last good result, and attention becomes stale
      only after 3 s without a good reply.

    Bend also holds the state its decisions read: whether the terminal has
    ever sent OSC 133 `A`, and the last sampled foreground group
    ([src/status.bend](../src/status.bend)). The host keeps no session state
    that Bend decides from.
  - The program owns what its report means.
- **Consumes:** libghostty-vt with its program-status and semantic-prompt
  options; ORB-C2's terminal authority.
- **Boundary:** No inference from the screen, process names or elapsed
  silence; no change to ORBS or ORB-C3; no event stream, no reading back by
  the program in Orbit, and no notifications; no OSC 9, 99 or 777 handling; no
  records across Orbit restarts. Portability: the background count uses an
  isolated Linux (`/proc`) and Darwin (libproc) mechanism in Orbit's platform
  seam. Everything else is POSIX (`tcgetpgrp`, the PTY).
- **Proof:** Approved on 2026-10-21 (draft 15 on
  `eon-agent-sidebar-yx8.1`). `eon-agent-sidebar-yx8.4` stores the records
  and decides their lifetime; `eon-agent-sidebar-yx8.5` serves the
  `ProgramStatus` reply; `eon-agent-sidebar-yx8.11` adds the terminal title
  to the reply.
  Amended on 2026-10-27 (approved by Lucca, relayed by eon-overseer) by `eon-agent-background-work-yte0`: the reply counts
  background processes.
  Amended on 2026-11-01 (approved under eon-7cf0y's approval mode, relayed by eon-overseer) by `eon-7cf0y.8`: the reply carries
  the foreground (management v5). The `eon-agent-sidebar-yx8.5` commit, with
  the `eon-agent-sidebar-yx8.4` commit for the records and their lifetime, the
  `eon-agent-sidebar-yx8.12` commit for creation sequences, the
  `eon-agent-sidebar-yx8.11` commit for the terminal title, the
  `eon-agent-background-work-yte0.1` commit for the background process count,
  the `eon-7cf0y.8` commit for the foreground and the `eon-7cf0y.12` commit
  for the installed check
  - **Environment:** x86_64 Linux; `nix flake check -L` (`orbit-laws`,
    `orbit-boundary`, every `orbit-<name>` real-PTY check); sandboxed
    `nix develop -c eon-test` (workspace and installer)
  - **Evidence:**
    - Real-PTY check [`orbit-program-status`](../tests/real_pty/program_status.rs):
      through a management lease, the reply carries the child's window title,
      a prompt mark drops in stream order, a foreground return drops once on
      a terminal without prompt marks, reports written after the foreground
      returns survive while pre-return active records drop, requests are
      answered within the worker-stall bound while the child floods the PTY
      ([BEHAVIOR.md](BEHAVIOR.md#program-status) records the measured
      answer times), and the reply counts a foreground job's processes in
      their own groups after 1 s and only while a record exists, never the
      shell's own job, an in-group or a stopped process
    - Real-PTY check [`orbit-terminal-replies`](../tests/real_pty/terminal_replies.rs):
      the probe's answer arrives before the device attributes reply
    - Host unit tests in [src/status.rs](../src/status.rs) on real libghostty
      terminals: the report rules, the size limit for each ending, what a
      skipped `title` or `msg` does to a record and to a clear, the neutral
      facts, clears and RIS, app inheritance and disarmed text, eviction past
      256 records, drops in stream order, a real PTY child's reports, Claude
      Code's and Codex's recorded reports, the reply's fill order, cuts and
      omitted creation sequences, and its cleaned and cut terminal title;
      `the_worker_leads_each_output_with_its_status_lifetime`
      ([src/host.rs](../src/host.rs)) against the built worker. The detached-turn
      test in [src/host.rs](../src/host.rs) schedules a foreground change between
      two available reads and checks that the second read starts a new turn.
    - Protocol test `program_status_replies_keep_their_bounds` and the
      management round trip ([crates/protocol/tests/management.rs](../crates/protocol/tests/management.rs))
    - Laws `status_prompt_marks_end_foreground_drops`,
      `lifecycle_follows_its_contracts` (`StatusLifetime` presence on `Output`
      and `ProgramStatus`) and `lease_authority_follows_its_contract`
      ([LAWS.bend](../LAWS.bend), `orbit-laws`); a turn's fact carries only its
      foreground sample and whether it had a prompt mark, so reports add no
      publication beyond the laws over `step` (ORB-C4)
    - Claude Code 2.1.303 and Codex 0.163.0 inside an isolated Orbit on
      2026-10-21 ([BEHAVIOR.md](BEHAVIOR.md#program-status))
    - Installed (`eon-agent-sidebar-yx8.9`). The run used the installed Eon
      package `/nix/store/m5mzxy8cikz3f6y7k0ldgf7qxmc64bji-eon-0.1.1` (edge
      `c8c62cb63938b145b13cfa4fe161ea5689807652`) under private headless
      Sway.
      - Through Eon's poll, Claude Code 2.1.303 and Codex 0.164.0 each
        reported working, blocked and a finish.
      - Claude Code 2.1.293 reported nothing.
      - A clear and an identical `done` sent back to back read as a new
        record.
      - A terminal host held under SIGSTOP answered nothing, and after
        SIGCONT it served its records unchanged, with its child still running.
    - Installed (`eon-agent-background-work-yte0.3`). The run used the
      candidate Eon package
      `/nix/store/4pw8bqg1vrdafkr2mpa90mssmcdaqk9b-eon-0.1.6`, built from that
      commit's tree on edge `8c42c73`, under private headless Sway. Claude Code
      2.1.303 started a background `sleep 25` and reported `done`; through
      Eon's poll the reply counted it, so the pane read `background`, and it
      read `finished` after the sleep ended.
    - Management v5 (`eon-7cf0y.8`): `orbit-program-status` reads `other`
      while a job-control job leads and `child` after it returns; the
      protocol round trip and canonical bytes cover each value
      (`program_status_carries_the_foreground`); Eon Runtime's poller reads
      both from a real Orbit (`the_poller_reads_a_real_foreground`).
      Installed (`eon-7cf0y.12`, see EON-C11): in an isolated installed Eon
      0.1.13 on x86_64 Linux
      (`/nix/store/rzx4c0kf162zv2k32rjh09iz7dpikf3d-eon-0.1.13`, private
      headless Sway), eon-nu's external `^sleep` made its default-shell
      terminal busy within about 1 s, inside the 3 s stale bound, so the
      reply no longer read `child`; the terminal read idle again when the
      command returned, and a Nushell builtin left it idle.
    - Management v8 census (`eon-v0gvq` #7347, landed in `6bae3c65`): an
      isolated installed x86_64 Linux observation of
      `/nix/store/z6pdcf51f6sa9i0rjr440m3d5qxqilcl-eon-0.1.23`, built from tree
      `063b64d5a43bc9a8bef563244986ef8fa682eb4d`.
  - Amended on 2026-12-01 (approved by eon-desk, item 3) by `eon-grp8v`: remove the macOS deferral.
    Darwin candidate run `45695256680` covered Orbit's real-PTY suite on the
    reviewed tree `c1ff6be0` for `eon-pane-send-key-vlgu0` (landed in
    `c6e9762b`). The `orbit-program-status` check covered status records,
    foreground sampling and the management census.
  - Amended on 2026-12-10 (approved under the owner's delegation) by `eon-m7x9h`: ORB-C15 `--resume-stops`.
  - Amended on 2026-12-22 (approved by eon-desk) by `eon-ajk0u` and `eon-ffne8`:
    skipped pairs and their effect, which values are checked, the fourth
    deviation, and the limit for BEL. Behaviour is unchanged.
- **Open proof:** Beta re-proof remains open in `eon-igae.7.4.2`.

## ORB-C16 — Static graphics resource plane

- **Status:** Proved
- **Consumer:**
  - a program in an Orbit terminal that shows static images through the Kitty
    graphics protocol, directly or with Unicode placeholders, such as Yazi
    image previews;
  - the one attached client, Venus, which draws them under VEN-C31.
- **Trigger:**
  - PTY output transmits, places, replaces or deletes a Kitty image, prints or
    erases Unicode placeholder cells, scrolls, clears, resets or switches
    between the primary and alternate screens;
  - the client attaches, resizes, scrolls the viewport, reads slowly, detaches
    or reattaches;
  - the child exits.
- **Result:**
  - **Storage.** libghostty alone parses Kitty graphics and stores images.
    Orbit sets its storage limit to 10,000,000 decoded bytes for each screen,
    accepts only the direct transmission medium, and installs no PNG decoder.
    A stored image is therefore 8-bit RGB or RGBA.
  - **Capability.** An internal Orbit switch, which is not user configuration,
    gates this contract. While it is on, every complete frame states
    `kitty_graphics` true and carries the graphics state below. While it is
    off, frames state false, carry no entries and keep placeholder cells as
    they are, and Orbit sends no resources. It is on in the shipped build
    from `orb-j2i.11`, the change that makes Venus draw images; only Orbit's
    unit tests build frames with it off. The PTY pixel size rule below does
    not depend on it.
  - **Placements.** Each frame lists the placements that libghostty's render
    state resolves for the viewport, with no overscan rows: fixed, relative and
    Unicode-placeholder placements, the latter as one entry per run of
    neighbouring placeholder cells in a row. Each entry gives:
    - the resource identity and libghostty's layer and z-index;
    - the viewport cell of its top-left corner, which for fixed and relative
      placements can lie above or left of the viewport;
    - its grid size in cells;
    - its pixel offset from that cell's top-left corner, which can exceed one
      cell when libghostty centres an image in its placeholder cells;
    - its drawn pixel size and its source rectangle in image pixels.
    The frame states the cell width and height in pixels that this geometry
    uses. Entries are listed in drawing order: by layer, then z-index, then
    Kitty image id, lower first (the specification's order for equal
    z-indexes), then libghostty's order.
  - **Entry states.** Each entry also carries a state:
    - **ready**, when its resource's last chunk has been written to the
      socket in this attachment;
    - **pending**, while that has not happened;
    - **unavailable**, when the image breaks the resource limits below and is
      never sent.
    When a pending resource's last chunk is written, Orbit publishes a new
    complete frame at the next revision (ORB-C4), after any synchronized
    output hold ends, so its entries become ready without further PTY output.
  - **Placeholder cells.** Rows no longer carry the ORBF v2
    `kitty_virtual_placeholder` flag. Frames and previews carry Unicode
    placeholder cells (U+10EEEE and their diacritics) as blank cells that keep
    only their background, so a client never draws or interprets placeholder
    codepoints or their decorations.
  - **Resources.** A resource is one image's decoded pixels at one libghostty
    image generation. Orbit assigns a resource its 64-bit identity number when
    it first queues a frame that references it. Numbers strictly increase
    within an attachment and are never reused, and Orbit starts resources in
    identity order, so announcements carry increasing identities. A resource
    that is skipped and later referenced again gets a fresh number. Replacing
    an image's pixels, even under the same Kitty image id, makes a new resource
    with a new identity.
    - **Sending.** Orbit sends a resource as one announcement, giving identity,
      libghostty generation, format (RGB or RGBA), width, height, byte length
      and chunk count, followed by its chunks in order. Each chunk names its
      resource's identity and its index, counting from 0. Every chunk except
      the last carries exactly 262,144 bytes, and the last carries the rest.
      Orbit sends one resource at a time: all of one resource's chunks precede
      the next announcement. Frames and other messages may arrive between
      chunks.
    - **Order and copies.** Orbit sends each resource at most once per
      attachment, and none before the attachment's first complete frame. After
      that it starts a resource once it has queued the first frame that
      references it, when the resource queue below has room. It copies the
      pixels out of libghostty storage once, when it starts the announcement,
      and finishes the transfer from that copy even if storage later replaces
      or drops the image.
    - **Pending.** While the resource queue is full, Orbit sends frames with
      the entry pending. Once room returns it starts the resource from
      libghostty storage if a current frame still references it, and starts
      nothing if storage has dropped that generation or no frame references it.
    - **Retirement.** When a sent resource leaves the storage of the screen
      that holds it, including when a new generation replaces it, Orbit retires
      it with one message. If that happens during its own transfer, Orbit
      finishes the transfer first. A retirement travels in the resource queue,
      in order with announcements and chunks. Orbit writes it only after it has
      written a complete frame that no longer references the resource, and
      writes no later frame that does. Orbit sees a screen's storage only while
      that screen is active, so a resource of the inactive screen stays
      unretired until the screen is active again or the attachment ends.
  - **Screens.** A frame references only the active screen's images. Each
    screen keeps its own storage, which survives switching away, so returning
    to a screen can reference images again that were sent earlier in the same
    attachment.
  - **PTY pixel size.** The PTY's pixel fields hold the text area, columns
    times cell width by rows times cell height, and Orbit answers CSI 14t,
    16t and 18t from the same measurements. A program that derives its cell
    size from them, such as Yazi, then sizes its placeholder grid to
    libghostty's cells.
  - **Limits.**
    - A resource is 1 to 4,096 pixels on each side and at most 10,000,000
      decoded bytes.
    - A frame carries at most 4,096 placement entries referencing at most 256
      resources. Entries do not count toward ORB-C6's frame budget for cells
      and links; ORBF v3 bounds them separately.
    - Per attachment, Orbit holds at most one resource copy outside
      libghostty storage, the one transfer in progress, whose queued chunks
      count toward the resource queue below.
    - Resource messages (announcements, chunks and retirements) wait in their
      own resource queue, apart from every other message. They never take
      ORB-C7's frame and scroll-outcome room. A frame waits at most for the
      rest of the one resource message already being written. At most 1,048,576
      bytes of chunk payload are queued per attachment, besides announcements
      and retirements, which the count below bounds. This bound is internal to
      Orbit; Venus does not check it.
    - At most 1,024 resources are announced and not retired per attachment. A
      resource that would pass that count is not started until one retires, so
      its entries stay pending.
- **Important failures:**
  - An image outside the limits stays in libghostty storage and is never
    sent. Its entries are unavailable, so the client marks them instead of
    dropping them silently.
  - Placements beyond 4,096 entries or 256 resources: the list stops at the
    first entry, in drawing order, that would pass either cap, and the frame
    states that placements were omitted.
  - A full resource queue makes entries pending. Resource messages never cause
    ORB-C7's disconnect, block PTY processing or grow the queue; every other
    message keeps ORB-C7's behavior unchanged.
  - Failed extraction publishes no partial frame; the frame fails as ORB-C6
    already requires. A failed copy starts no resource, so its entries stay
    pending; when Orbit tries again, the resource takes a fresh identity.
  - Detach discards every per-attachment identity and copy. The next
    attachment starts with no resources sent: its first complete frame lists
    every visible placement as pending or unavailable, and the resources
    follow as above.
  - On natural child exit, Orbit drops unstarted resource messages, finishes
    any write in progress within the finish bound and then sends `Exited` to
    the interactive client. Management Stop and termination
    signals close that connection and abandon its resource writes. Observer
    notification and managed cleanup follow their own lifecycle rules.
    Exit ends the run and its images. Nothing persists across an Orbit or
    machine restart.
- **Owner:** Orbit.
  - Its Bend session policy decides when resources start, which keeps entries
    pending until then, and decides retirement and pressure, within budgets
    that a law bounds.
  - Its Rust host reads libghostty's render-state image list and storage. It
    assigns identities, applies the fixed resource limits that make entries
    unavailable, copies pixels out of storage when the policy starts a resource
    (which needs no PTY output), and writes resources. Pixel bytes never cross
    the worker pipe.
  - Canonical `eon-orbit-protocol` values and codecs own the wire.
- **Consumes:**
  - libghostty-vt's render-state image iterator and Kitty graphics storage
    at the upstream `Uzaaft/libghostty-rs` commit that CRATES.md records;
    `orb-j2i.1` proved the interface at
    `9ede35b8ea94a55ed3608408d67e102883129f1e`;
  - the Kitty graphics protocol as specified at `kovidgoyal/kitty`
    `b2cb871254fbdac19a085188813c8dfb258b95cd`,
    `docs/graphics-protocol.rst`.
  - The graphics wire entered with ORBF v3 in ORBS v14 and is carried in
    exact-version ORBS v16. Venus, Eon Runtime and Eon consume it in this
    repository.
- **Boundary:**
  - Static images only. Orbit does not drive libghostty's animation tick, so
    an animated image shows whichever frame libghostty holds as current;
    animation playback and frame composition are not presented.
  - Clients draw every layer in one band, between cell backgrounds and text
    (VEN-C31). Kitty's other layers are a recorded gap: an image placed above
    text draws below it, and one placed below cell backgrounds draws above
    them.
  - Scrollback previews (ORB-C8) carry no placements and blank their
    placeholder cells. A viewport scrolled into history is a live frame and
    carries its placements.
  - A displayed image that libghostty's storage limit evicts disappears with
    its placements, and nothing marks it. This is a recorded gap.
  - Placeholder cells whose image libghostty cannot resolve, for example
    after the image is deleted, are blanked like any other placeholder cell
    and carry no entry, so nothing marks them. This is a recorded gap.
  - ORB-C9 copies text from libghostty, which keeps placeholder codepoints,
    so copying across placeholder cells yields U+10EEEE and its diacritics.
    This is a recorded gap.
  - At the cap of 1,024 unretired resources, entries of further resources
    stay pending until one retires. This is a recorded gap for programs that
    keep many images stored.
  - File, temporary-file and shared-memory transmission, PNG, Sixel, iTerm2
    images, a client request for a missing resource, content addressing and
    restart persistence are excluded.
- **Proof:** Adopted on 2026-10-27 under Lucca's standing
  approval of 2026-10-26, relayed by eon-overseer (`orb-j2i.2`).
  `orb-j2i.4` sizes the PTY; `orb-j2i.5` adds the wire revisions;
  `orb-j2i.6` and `orb-j2i.7` extract placements and send resources;
  `orb-j2i.8` proves the lifecycle. With the switch on, which it is in the
  shipped build from `orb-j2i.11`, the real-PTY checks
  [`orbit-kitty-placements`](../tests/real_pty/kitty_placements.rs),
  [`orbit-kitty-replacement`](../tests/real_pty/kitty_replacement.rs),
  [`orbit-kitty-erase`](../tests/real_pty/kitty_erase.rs),
  [`orbit-kitty-scroll`](../tests/real_pty/kitty_scroll.rs),
  [`orbit-kitty-screens`](../tests/real_pty/kitty_screens.rs),
  [`orbit-kitty-reattach`](../tests/real_pty/kitty_reattach.rs),
  [`orbit-kitty-pressure`](../tests/real_pty/kitty_pressure.rs),
  [`orbit-kitty-exit`](../tests/real_pty/kitty_exit.rs) and
  [`orbit-kitty-cap`](../tests/real_pty/kitty_cap.rs) cover transfer,
  replacement, deletion, clear, scroll, resize, both screens, reattachment,
  pressure, exit and the cap
  ([BEHAVIOR.md](BEHAVIOR.md#kitty-graphics-placements)). They passed for
  `orb-j2i.11`, landed in `7dc3509`, on the tree named under Environment.
  `orbit-laws` passed for `eon-mu63o`, landed in `13193b67`, on x86_64 Linux on
  tree `0448e180e43af0686f1e5e3e7fa793428e2563e7`. Law
  [`lifecycle_follows_its_contracts`](../LAWS.bend) (`orbit-laws`) proves
  `Transfer` presence live, `Resource.answer`'s live budget on
  `delivered=False` (`delivered=True` checks presence only), and
  `Transfer{False, False}` once stopping.
  - **Environment:** x86_64 Linux. Real-PTY checks: one `nix build` of
    `.#default` and every flake check on code tree
    `dd18b8729dbd2b98c10a9eacd0f48f494c72ddc3`. Installed: the package and
    isolated headless Sway named in Evidence.
  - **Evidence:** `orb-j2i.12` proved Yazi's previews on the installed Eon
    `/nix/store/77w9f35fj1p8a9hz89j5wdcbii2b8bhc-eon-0.1.5`, built from
    `7dc3509` with Orbit
    `/nix/store/bf4if4kd62xdrsvx6kb78bzf1kqdcdp7-yazelix-orbit-0.1.0` and
    Yazi 26.5.6 (`aa526434f00bb44e2e902d9a4ac5f810da1018b9`), on x86_64 Linux
    in an isolated headless Sway 1.12 on its Vulkan renderer. In a pane and in
    the Files popup, Yazi's previews of RGB and RGBA files reached Venus as RGB
    and RGBA resources, drew at Yazi's place and size, and went away on a text
    file, and in the pane when Yazi quit. A direct RGBA placement on the
    primary screen scrolled off with its rows, came back clipped when the
    viewport scrolled into history, stayed hidden while Yazi held the
    alternate screen, and came back when Yazi quit. Resizes, a tab switch and
    back, and window detach and reattach redrew Yazi's preview; hiding and
    showing the Files popup redrew the pane's image and then the popup's
    preview. A trace of Orbit's socket showed one announcement and its chunks
    for each resource, with byte and chunk counts that follow from its format
    and size, and one retirement for each replaced image; the bead records the
    measurements.
  - Amended on 2026-12-01 (approved by eon-desk, item 17) by `eon-28737`: interactive resource writes on exit.

## ORB-C17 — Bounded terminal text reads

- **Status:** Partially proved
- **Consumer:** The one validated management lease holder (ORB-C13); in Eon,
  Eon Runtime acting for `eon pane read` and `EON-C31` startup trust-dialog
  checks.
- **Trigger:** The lease holder sends one management `ReadVisible` or
  `ReadHistory` request.
- **Result:**
  - Orbit answers with one snapshot of the terminal at one presentation
    revision N. It holds:
    - N;
    - the active screen, `primary` or `alternate`;
    - the terminal's rows and columns;
    - its presentation-safe title and raw working-directory bytes, including
      non-UTF-8 bytes (ORB-C3 sanitizes invalid UTF-8 in presentation-client
      and observer metadata);
    - the active screen's live area as plain UTF-8 text.

    For `ReadHistory`, `omitted_lines` and `cut_bytes` replace
    `omitted_rows`.
  - **What the text covers.** `ReadVisible`: the rows a client at live
    bottom would see, whatever any client's scroll position. `ReadHistory`:
    the active screen's retained history followed by its live area, oldest
    first, as one text. On the alternate screen, which retains no history,
    that is its live area alone, and the reply names the alternate screen.
    Output that the ORB-C8 history budget already evicted is not part of
    the terminal and is not reported.
  - **How the text is laid out.** `ReadVisible`:
    - one line per display row, top to bottom, separated by line feeds;
    - trailing blanks are trimmed;
    - a soft-wrapped row ends in a line break like a hard one;
    - wide-cell spacers are omitted.

    `ReadHistory`: one line per logical line, so a soft-wrapped line is
    joined into one; a hard line break ends a line; trailing blanks on each
    line and trailing blank lines are trimmed; wide-cell spacers are
    omitted; combining marks and other grapheme parts are kept.
  - **What the text drops.** Styles, colours, hyperlinks, images, cursor and
    selection are dropped, and `ReadVisible` also drops history; the reply
    says the text is lossy. The text holds no control characters other than
    line feeds.
  - **Size bound.** `ReadVisible` text is at most 1 MiB; `ReadHistory` text
    at most 8 MiB. When the text would exceed its bound, Orbit keeps the
    last whole rows (`ReadVisible`) or lines (`ReadHistory`) that fit and
    reports how many leading ones it omitted, so the earliest retained
    lines are the ones left out. When the last whole rows or lines that fit
    would leave the text empty (the newest alone exceeds the bound, or, for
    `ReadVisible`, only blank bottom rows fit), Orbit keeps the last part of
    the newest row or line that does not fit, cut at a character boundary to
    fit, and any blank rows after it, and omits every earlier one.
    `ReadHistory` reports the omitted lines and the bytes cut from that line
    (`cut_bytes`, else 0); `ReadVisible` counts the cut row among
    `omitted_rows`. The text is never empty because of the bound.
  - **No side effects.** Reading sends nothing to the PTY and changes no
    terminal, viewport, selection, presentation or lifecycle state.
  - **No partial updates.** While a synchronized update is held, the read
    waits for its release or the watchdog, as attachment does (ORB-C4), so it
    never sees a partial update.
- **Important failures:**
  - A framing failure, including an invalid header or oversized declared
    frame, returns `InvalidRequest` and closes the management connection. A
    well-framed invalid request, or a request sent while one is in flight,
    returns a typed failure without text and keeps the lease.
  - Extraction failure is a typed failure, never empty or partial text.
  - A lease holder that does not read its reply loses the lease under
    ORB-C13's slow-peer rule. That never blocks PTY processing, presentation,
    the interactive client or cleanup.
  - After the child exits the run ends (ORB-C13 tombstone), and there is no
    snapshot.
- **Owner:**
  - Orbit's Bend management policy, which admits the request and orders the
    reply;
  - its Rust host, which extracts the text with libghostty's plain-text
    formatter;
  - canonical `eon-orbit-protocol` management v11.
- **Consumes:** ORB-C13 (lease, validation, slow-peer rule), ORB-C4 (held
  updates), ORB-C3 (title and directory values).
- **Boundary:**
  - No primary history while the alternate screen is active, semantic
    command regions, escapes, styles, raw PTY bytes or ORBF frames.
  - No input, resize, scroll or process authority; lease input is ORB-C5's.
  - No reader other than the lease holder, and no secret redaction.
  - The text cannot prove ORB-C6 fidelity.
  - Orbit identifies no agent; Eon owns agent policy.
- **Proof:** The earlier management versions were proved by the
  `eon-agent-parity-a9g0.15` commit (`9c90032`), proved installed by the
  `eon-agent-parity-a9g0.19` commit, with the `eon-u5bvd.2` commit (`9a2031d`)
  for `ReadHistory` and the `eon-57t2p.13` commit for a cut `ReadVisible` row.
  - **Environment:** x86_64 Linux; `nix build --keep-going` of every
    `orbit-*` check on tree `7b02ce4` and 53 real-PTY checks again on
    `a75917e`, as `eon-agent-parity-a9g0.15` records; sandboxed
    `nix develop -c eon-test` on that bead's final tree; the isolated
    installed Eon recorded under ORB-C3. For `ReadHistory`: `nix build
    --keep-going` of every `orbit-*` check on that commit's tree; sandboxed
    `nix develop -c eon-test`, with a release Orbit for the real-PTY runs,
    as `eon-u5bvd.2` records. For `eon-57t2p.13`: sandboxed workspace
    `eon-test` and the `nix build` of `orbit-visible-text`,
    `orbit-history-text` and `orbit-lease-input`
  - **Evidence:**
    - Real-PTY checks
      [`orbit-visible-text`](../tests/real_pty/visible_text.rs) and
      [`orbit-lease-input`](../tests/real_pty/lease_input.rs), which refuses
      malformed and pipelined requests under the lease
    - The unit tests in [`src/visible.rs`](../src/visible.rs), including
      `an_over_bound_bottom_row_keeps_its_tail` (a row past 1 MiB with no,
      one and two blank rows below it), and the management protocol
      tests in
      [`crates/protocol/tests/management.rs`](../crates/protocol/tests/management.rs)
    - Laws [`lease_authority_follows_its_contract`](../LAWS.bend) and
      [`requests_and_view_follow_their_contracts`](../LAWS.bend) (`orbit-laws`)
    - Installed, through `eon pane read`: the visible text of a hidden tab,
      a hidden workspace's tab, a hidden popup, and Claude Code's and
      Codex's screens, with no change to what Venus showed; the full JSON
      reply for the hidden tab (title, directory, size, revision, `lossy`).
      Under a `yes` flood in a shown pane, 20 reads of that pane took 73 to
      109 ms, each at a later revision; while the flood ran, Venus drew
      keystrokes in the pane beside it within 82 to 86 ms (bounded by the
      screen captures that measured it).
    - `ReadHistory`, at the `eon-u5bvd.2` commit:
      - Real-PTY check
        [`orbit-history-text`](../tests/real_pty/history_text.rs): history then
        the live area, a wrapped line joined, wide and combining text kept,
        the alternate screen alone and the primary history back, the client's
        scroll position and the PTY untouched, a held update waited for; a
        16 MiB history of four-byte characters at 200 columns read as 7.45 MB
        in 87 to 156 ms; a 3.75 MB answer left unread did not hold the PTY or
        the client and lost the lease within its bound; and keystroke echo in
        another Orbit stayed at most 12.9 ms, below the slowest read, during
        back-to-back full reads of up to 181 ms, idle and with 12 CPU burners
        (load 7.95 to 10.17)
      - [`orbit-lease-input`](../tests/real_pty/lease_input.rs), which refuses
        a pipelined `ReadHistory` under the lease
      - The unit tests in [`src/history.rs`](../src/history.rs) (order,
        unwrap, a combining mark on a space, eviction, the alternate screen, the 8 MiB bound and the cut
        newest line) and the management protocol tests in
        [`crates/protocol/tests/management.rs`](../crates/protocol/tests/management.rs)
      - Laws [`lease_authority_follows_its_contract`](../LAWS.bend) and
        [`requests_and_view_follow_their_contracts`](../LAWS.bend)
        (`orbit-laws`), which cover both reads
  - Amended on 2026-12-01 (approved by eon-desk, items 15 and 16) by `eon-28737`: framing failures and raw directory bytes.
  - Amended on 2026-12-07 (approved by eon-desk under Lucca's delegation 10:51 BRT) by `eon-3872z`: Eon Runtime startup trust-dialog check listed as an `ORB-C17` consumer.
  - Amended on 2026-12-08 (approved by eon-desk under Lucca's delegation) by `eon-57t2p.13`: when the whole rows or lines that fit would leave the text empty or only blank rows, the newest one that does not fit is cut; `ReadVisible` counts the cut row in `omitted_rows`.
- **Open proof:** Re-prove `ReadVisible` and `ReadHistory` on management v11
  (Child A of `eon-tlam2`). Use the indexed visible-text, history, lease-input,
  management codec and Bend law checks. Advance the proof revision once the
  v11 results are recorded.

## ORB-C19 — Standalone embedder distribution

- **Status:** Partially proved
- **Consumer:** A local outside Rust embedder.
- **Trigger:** Installing the server, depending on the libraries, launching or
  attaching to a session, detaching, or exiting.
- **Result:**
  1. **Separate product.** The library crates `eon-orbit-protocol` and
     `eon-orbit-client`, both `Apache-2.0`, publish from `orbit/` in this
     repository and nowhere else. They ship together as a separate product for
     outside embedders, following the `rota-cli` precedent (EON-C40), and need
     no EON-C6 exemption. An outside app can build either library with plain
     `cargo build` on Linux and macOS using a Rust toolchain alone, without
     Nix, a native toolchain or a `build.rs` build script. The server ships as
     the `eon-orbit` binary through the Nix outputs `packages.<system>.orbit`
     and `devShells.<system>.orbit` on every product target. The server and
     its standalone Nix output remain in the shared Eon component graph under
     EON-C6.
  2. **Exact versions.** Each crate minor version names exactly one
     ORBS/ORBF/ORBM triple. The crate-to-server table records compatible Eon
     server releases and the launch CLI from clause 8. There is no adapter and
     no compatibility window.
  3. **Version mismatch.** A mismatch is a typed client error and never a
     guessed decode. An ORBS v16 server that decodes an arriving peer's
     handshake and finds an unsupported version drops the connection with no
     bytes. A connection that closes with no bytes before `Attached` is
     `Error::Refused`, and the crate promises no server revision number in
     that case, because the server sends none. A connection that arrives while
     another peer is still negotiating receives Busy before Orbit reads its
     version. When a header does arrive, it determines the typed error:
     `Error::Busy` for Busy in the client's own revision, or
     `Error::Protocol(UnsupportedVersion { version })` for any header of
     another revision.
  4. **Attachment.** Outside clients get ORB-C3's attachment to a run without
     management. They use a UID-owned real mode-0700 socket parent and a
     non-reserved basename. Both launch and connect reject names beginning
     with ASCII `~` before touching the endpoint. A caller handing over an
     already-connected stream validates the address and peer according to its
     own policy before the handshake.
  5. **Exclusive launch.** A successful launcher returns only after observing
     a new listening socket identity and checking that its own child has not
     exited. The caller must exclusively coordinate all launchers and pathname
     publishers for that endpoint from before the initial identity read until
     launch returns, with no unrelated pathname replacement or mutation in
     that interval. Concurrent launch of the same endpoint, including by other
     programs, is outside the client guarantee, because identity polling can
     mistake a competing publisher's socket for this child's. ORB-C1 still
     governs the host's concurrent claims. The caller retains responsibility
     for later pathname changes. The launcher never consumes an attachment to
     probe readiness.
  6. **Survival.** On both product targets, a successfully launched server
     survives dropping the launch handle or attachment, ordinary embedder exit,
     and hangup of the embedder's controlling terminal, because the launcher
     isolates it from that hangup. The guarantee excludes the session's own
     end, when its command exits, as well as independent external shutdown and
     host termination. A later attachment reaches the same session while the
     server remains running. Restart persistence remains outside ORB-C1.
  7. **Reaping.** While the embedder lives, the launcher reaps its exited
     server without requiring the caller to hold a handle or poll. The caller
     must leave this child available for the launcher's wait, with no competing
     child waiter, SIGCHLD auto-reaping or disposition change, and launches an
     ordinary same-user compatible `eon-orbit` executable. After embedder exit,
     normal OS reparenting owns reaping. A returned PID is informational and
     may be reused after exit.
  8. **Launch CLI.** Each client minor version relies on the unmanaged CLI
     `eon-orbit serve SOCKET -- COMMAND`, with COMMAND and its arguments passed
     as an argv vector. Omitting the command or passing an empty argv omits
     `-- COMMAND` and uses Orbit's default shell, `$SHELL` or `/bin/sh` if
     unset. The crate-to-server table versions this CLI alongside the triple
     and names compatible server releases. A server that rejects these
     arguments and exits before readiness returns `Error::Exited(ExitStatus)`.
     An incompatible change to the relied-on CLI requires a client
     minor-version bump and an updated table.
- **Important failures:**
  - Busy, refused or incompatible handshake, bad address, startup exit, socket
    observation failure, timeout, and reaper startup failure are explicit
    errors.
  - After spawning, every unsuccessful launch, including a polling or
    reaper-thread startup failure, kills its own child if still live and waits
    for it before returning. It never kills a competing server or removes an
    unrelated socket.
  - The timeout bounds readiness polling, and cleanup may finish after it.
- **Owner:** Orbit. Its protocol crate `eon-orbit-protocol` owns wire values.
  Its client crate `eon-orbit-client` owns launch and attachment.
  The launcher owns only its direct server child, and the host retains its PTY
  and worker containment obligations.
- **Consumes:** ORB-C1 survival, ORB-C3 admission without management,
  ORB-C4 frames, and ORB-C10 terminal identity, all unchanged.
- **Boundary:** The exact triple and the versioned launch CLI define
  compatibility. Outside clients get no management and no ORB-C17 reads. A
  crates.io server is excluded (`eon-9ef7p.6`). Stability: the documented API
  of the two crates (excluding `orbit_protocol::management`), the ORBS and ORBF
  versions that API speaks, the standalone Orbit Nix outputs, and
  `eon-orbit serve SOCKET -- COMMAND` (also with the command omitted) on a
  socket the outside caller owns are Experimental on x86_64 Linux and
  aarch64-darwin. ORBM, `orbit_protocol::management`, EONW, every other
  component argument, and the socket paths, sockets and terminals that Eon
  itself runs stay Internal. ORBM appears in the triple only as a
  compatibility-table entry.
- **Proof:** the `eon-9ef7p.4` commit, with the `eon-9ef7p.3` commit for
  clause 1's Nix outputs
  - **Environment:** x86_64 Linux. `nix develop -c eon-test`,
    `nix build .#checks.x86_64-linux.orbit-client-embed`,
    `cargo package --locked` of both crates, with an outside project that builds
    the extracted packages, and both examples in a private PTY against the
    candidate's standalone server. For the Nix outputs: `nix build .#orbit`,
    `nix build .#checks.x86_64-linux.orbit-standalone-package`, and
    `nix develop .#orbit` finding `eon-orbit`, `cargo`, the static
    `libghostty-vt` and the Bend source, and running
    `cargo build --locked -p eon-orbit`
  - **Evidence:**
    - The real-PTY [`client_embed`](../tests/real_pty/client_embed.rs) check
      covers clauses 3 to 8 through the public client: Busy during another
      peer's negotiation and during an attachment, a refused revision, a stale
      socket, a launch that times out with and without one, a rejected launch,
      a relative socket named like an option, detaching while the receiver
      waits, survival of a dropped handle, an embedder's exit and its
      terminal's hangup, reaping, and both default-shell forms. It fails
      without the launcher's process group or its reaper. It also checks that
      Alt with a letter and with punctuation, and Ctrl with a letter under the
      Kitty keyboard protocol, reach the program.
    - [The client's unit tests](../crates/client/src/tests.rs) cover the typed
      handshake answers, private directories, reserved names, launch arguments,
      and cleanup after every failed launch step. `orbit-governance` checks that
      the client depends on `eon-orbit-protocol` alone.
    - `orbit-standalone-package` starts the standalone `eon-orbit` where `eon` is
      unknown. Its worker and child start, and the child sees ORB-C10's identity,
      resolves `eon` from the package's terminfo alone and clears as
      `xterm-256color` does. Eon's closure excludes the package.
    - The real-PTY [`lifecycle`](../tests/real_pty/lifecycle.rs) test, run with
      `ORBIT_BIN` set to the standalone wrapper.
    - The shell builds `eon-orbit` from this workspace, and the binary's RUNPATH
      names no path in the checkout.
    - Outside trial (`eon-9ef7p.5`, x86_64 Linux, 2026-12-23) at the public
      revision `96331612769963667f98b11cc3ef870b3ef5b73a`: an empty Nix store
      fetched `packages.x86_64-linux.orbit` from the public cache without a
      build. Against that server, `attach`, built with Rust 1.100 alone from the
      unpacked `.crate` files of the `eon-9ef7p.5` commit and again as a project
      that depends on the public Git revision, and the Ratatui example, built
      from a checkout of the revision, each launched a shell, detached and came
      back to it. The embed guide's Ratatui widget drew a live frame.
  - Approved on 2026-12-21 by eon-desk under Lucca's delegation, with the
    `Apache-2.0` license decided by Lucca (`eon-9ef7p.2`).
- **Open proof:**
  - Native `aarch64-darwin` runs of `orbit-standalone-package`,
    `nix build .#orbit`, `nix develop .#orbit`, the client's unit tests,
    `orbit-client-embed` and both examples (`eon-miu50`). Clause 6's hangup
    survival is therefore unproved on macOS.
  - The outside trial on native `aarch64-darwin` (`eon-miu50`).
  - Clean registry builds of the published versions, after Lucca approves
    crates.io publication.

## Focused terminal conformance corpus

The current corpus groups three accepted tests in
[`tests/lifecycle.rs`](../tests/lifecycle.rs) under one offline, headless
command without copying their stimuli or expectations:

```sh
nix develop -c eon-test -p eon-orbit --test lifecycle conformance_
```

The command runs the `libghostty-vt` and Ghostty pins recorded in
[`CRATES.md`](CRATES.md). Protocol-only checks remain in
the normal suite because they do not exercise that terminal engine.

| Case | Stimulus | Orbit-visible observation | Assertion policy | Owner |
| --- | --- | --- | --- | --- |
| `conformance_c2_parser_state_and_terminal_replies_survive_client_failure` | Split DEC 1049 input across client loss, then cursor visibility and position query | The authoritative parser completes the alternate-screen transition, emits one PTY response, and later restores primary | Exact reply bytes and single emission; semantic screen and cursor state | `ORB-C2` |
| `conformance_c5_authoritative_input_modes_and_resize_survive_detach` | Resize plus key, mouse, focus, paste, Kitty-keyboard, mode change, and reattach | The PTY receives terminal-state-aware input once and retains the requested dimensions | Exact PTY bytes and `stty` dimensions | `ORB-C5` |
| `conformance_c9_selection_copy_is_authoritative_bounded_and_client_scoped` | Wide and combining text, viewport movement, reversed selection, detach, alternate-screen output, and resize | Selected presentation is client-scoped while finished copy stays frozen across later terminal mutations | Exact copied Unicode text; semantic selection visibility, scope, and freeze | `ORB-C9` |

ORB-C4, ORB-C6 and ORB-C8 have no corpus case: the real-PTY checks
`orbit-three-attach`, `orbit-held-attach`, `orbit-mouse`, `orbit-scroll`,
`orbit-return-to-live` and `orbit-history`, and the host unit test
`direct_rows_match_rich_canonical_frame_rows`, exercise them; ORB-C8's open
proof names what they do not cover.

A mismatch is classified from the smallest reproducer: an Orbit regression if
the adapter or ownership path changed, an upstream behavior change or defect if
only the pinned engine changed, an unsupported candidate capability in a
separately authorized engine spike, or a corpus expectation error when the
assertion exceeds the indexed contract. A mismatch does not broaden product
compatibility; product fixes and upstream submissions require their own
authorized work.

The inventory is the minimum test-only boundary a future candidate-engine spike
may consume: stimulus, Orbit-visible observation, and assertion policy. It does
not authorize a shared runtime trait, production adapter, second engine, public
trace, golden corpus, or dependency. External VT and Unicode certification
remains owned by `orb-vt-unicode-baselines-i32`; performance remains owned by
`orb-1sd`.

## Rules

- Each contract uses one `## ORB-CN — Name` heading and the required fields
  `Status`, `Consumer`, `Trigger`, `Result`, `Important failures`, `Owner`,
  `Boundary`, and `Proof`.
- Add optional `Consumes` and `Open proof` fields when applicable; nest
  `Environment` and `Evidence` under `Proof`, and use nested bullets instead of
  prose table cells.
- Contract IDs are stable and repository-qualified. Never renumber or reuse an
  ID; mark an explicitly removed contract retired.
- Only user-approved behavior that meets the
  [contract criterion](../../docs/AGENT-RULES.md#contract-driven-method)
  receives a contract ID: a wire or format, lifecycle, trust rule, ownership
  invariant, script or agent surface, or platform scope. Presentation is a
  feature, kept in its bead and the user documentation.
- Do not index functions, modules, dependencies, configuration literals,
  individual tests, or speculative future features.
- Every product implementation Bead names the contract IDs it creates, changes,
  proves, consumes, hardens, or preserves. If requested behavior has no indexed
  contract, stop for user approval before changing code or the index.
- The Bead's Reference gate records how evidence constrains the implementation;
  this index records the durable contract rather than duplicating research
  notes.
- Closing an implementation Bead updates the status, owner, checks, and gap for
  every affected contract.
- A `Proved` contract names its exact proof-bearing commit, or its owning Bead
  when that Bead's own commit is the proof's revision, as in Eon's index. A later
  change to its owner or implementation surface reruns the indexed checks and
  advances that revision, or downgrades the status and records the gap.

## Consumer compatibility

A repository consuming Orbit records each contract ID and its exact accepted
proof revision. Boundary changes are classified as compatible or breaking and
name every known consumer and update order. A client does not hide an Orbit gap
behind an adapter, compatibility window, second decoder, or second source of
authority without an explicit user decision.

## Outside the initial index

Orbit's accepted long-term direction includes host-owned terminal-session state
and native, web, or mobile clients. Eon owns product workspace topology and
policy. Multiple sessions, windows, tabs, splits, restart recovery, remote
transport, web, mobile, and multiplayer are not initial Orbit contracts and
receive no IDs until the user authorizes their implementation scope. ORB-C14 is
the sole authorized platform expansion and covers Orbit alone; Venus and Eon
record their own macOS status under VEN-C16 and EON-C7.
