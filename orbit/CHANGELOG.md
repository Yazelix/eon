# Changelog

Orbit records accepted user- and consumer-visible changes here. Contracts
remain canonical in `docs/CONTRACTS.md`, dependency decisions in
`docs/CRATES.md`, and implementation evidence in Beads.

## Unreleased

- New library crate `eon-orbit-client` 0.2.0 launches and attaches to
  `eon-orbit` sessions from an outside Rust app, using only `std` and the
  protocol crate. It comes with a plain example, a Ratatui one and an
  [embed guide](docs/EMBEDDING.md) (`eon-9ef7p.5`). The protocol
  crate `orbit-protocol` 0.1.0 is now `eon-orbit-protocol` 0.2.0; its Rust name
  stays `orbit_protocol`. Both are `Apache-2.0` and not yet published
  (`eon-9ef7p.4`, ORB-C19). The protocol crate's changes, by compatibility:

  - Breaking for Cargo manifests: the package rename. A manifest that names
    `orbit-protocol` must name `eon-orbit-protocol`. The known consumers, Venus,
    Eon Runtime and Eon, are updated here. Outside embedders have had no
    published version to move from.
  - Compatible, API: the new constructor `session::KeyEvent::us_qwerty` builds
    the event a US-QWERTY keyboard sends. Management leases and
    `eon-orbit-client` share it, and lease keys encode as before.
  - Compatible, wire: ORBS v16, ORBF v3 and ORBM v11 are unchanged.
- Desk approved clearer ORB-C15 report rules on 2026-12-22 (`eon-ajk0u`,
  `eon-ffne8`): which pairs are skipped, that an otherwise valid report with a
  skipped pair still replaces its record, or clears the same records as without
  that pair, which values are checked, and a limit of 4096 bytes with ST or 4095
  with BEL. Orbit's behaviour, ORBS, ORBF and management are unchanged. Venus,
  Eon Runtime and Eon need no change.

- The flake exports the standalone server as `packages.<system>.orbit` and an
  embedder's shell as `devShells.<system>.orbit` (`eon-9ef7p.3`). The server
  puts its own `eon` terminfo entry on `TERMINFO_DIRS`. ORB-C19, standalone
  embedder distribution, is indexed as Partially proved, with its native macOS
  proof open. ORB-C1 names a terminal embedder as a consumer, and ORBS and ORBF
  become an Experimental interface for outside embedders (`eon-9ef7p.2`). Orbit
  code and the ORBS, ORBF and management wire protocols are unchanged.

- Managed Orbit runs use ORBM and ORBR v11. Launch with `--management-v11`,
  a positive `terminal-N` ID, and a `run-…` ID. V11 refuses v10 messages,
  live records, and tombstones. ORBS stays v16 and ORBF stays v3
  (`eon-tlam2.1`, ORB-C3 and ORB-C13).

- `eon-orbit serve` accepts `--resume-stops`, running a minimal session-leader
  job-control parent that places the command in its own non-orphaned foreground
  group, preserves `ORB-C15` `Foreground::Child`, resumes `SIGTSTP`/`SIGTTIN`/
  `SIGTTOU` stops with `SIGCONT` (never `SIGSTOP`), forwards `SIGHUP` and
  `SIGTERM` unchanged, relays shutdown escalation (`SIGUSR1` with `SIGCONT`) as
  `SIGKILL` to the command's group without Orbit `SIGKILL`ing the job parent,
  and propagates exit status or terminating signal (`eon-m7x9h`, ORB-C12 and
  ORB-C15; ORBS, ORBF, and management wire protocols unchanged).

- `ReadVisible` no longer answers empty text when the bottom rows alone pass
  1 MiB: the newest row that does not fit keeps its last part, with any blank
  rows below it, and counts among `omitted_rows`, as `ReadHistory` already
  cut its newest line. Vertical previews past the 4 MiB frame budget keep
  every row and degrade text and links like a frame instead of leaving out
  the rows past it. ORB-C17 and ORB-C6 amended (desk, `eon-57t2p.13`);
  ORBS, ORBF and management wire protocols are unchanged.

- Desk approved under Lucca's delegation listing Eon Runtime's `EON-C31`
  startup trust-dialog check as an `ORB-C17` `ReadVisible` consumer on
  2026-12-07 (`eon-3872z`). ORBS, ORBF, and management wire protocols are
  unchanged; Orbit code needs no change.

- Orbit keeps queued scroll previews when a newer frame fits. After a pressure
  eviction it protects the next preview and coalesces pending frames until the
  answer drains. Exact-version ORBS v16 adds `PreviewSuperseded` for a held
  preview replaced by a newer one (ORB-C8, `eon-preview-answer-survives-frames-u979`).

- Shutdown containment and management Stop report wait errors and non-benign
  signal errors as bounded non-success instead of writing an explicit-stop
  tombstone or exiting 0, while already-gone targets (`ESRCH`) and distinct
  foreground groups Orbit lacks permission to signal (`EPERM`) stay benign so
  grace runs and Stop completes with a tombstone (ORB-C12, `eon-wdknp`). ORBS,
  ORBF and management stay unchanged; Venus, Eon Runtime and Eon need no change.

- The Orbit host ships as `eon-orbit` with its worker at
  `libexec/eon-orbit/eon-orbit-worker`. The default standalone endpoint is
  `$XDG_RUNTIME_DIR/eon-orbit/orbit.sock` for an absolute runtime directory,
  or `/tmp/eon-orbit-UID/orbit.sock` otherwise (`eon-e3zjn`).
  The new default breaks implicit pairing across the rename. A compatible
  mixed pair can use an explicit socket path. ORBS, ORBF and management stay
  unchanged. Venus follows the new default. Eon Runtime and Eon already pass
  explicit managed sockets.

- Desk approved current protocol versions in ORB-C3 and ORB-C11, the PTY and
  identity call notes in ORB-C14, and removal of the macOS deferral in ORB-C15
  on 2026-12-01 (`eon-grp8v`).

- Desk approved the lease input validation order (ORB-C5),
  interactive resource writes on exit (ORB-C16), and malformed requests and
  raw directory bytes in lease reads (ORB-C17) on 2026-12-01 (`eon-28737`).

- Orbit publishes a private presentation socket after it starts listening and
  reserves basenames beginning with `~` for that setup (ORB-C3, `eon-fsxwy`).
  ORBS v15, ORBF v3 and management v10 stay unchanged. `orbit-protocol` adds
  the compatible `reserved_presentation_basename` helper. Standalone Venus
  rejects `~` basenames. Eon Runtime and Eon need no changes.
- A selection's presentation marks only what its copy keeps, plus one cell
  for each line break the copy holds; short rows no longer light up to the
  right edge (ORB-C9, `eon-jur9p`). ORBS and ORBF are unchanged; Venus, Eon
  Runtime and Eon need no change.

- A paste that writes PTY bytes returns a scrolled-back primary viewport to
  live output, as a key does; management lease input still never moves it
  (ORB-C8, `eon-41sxd`). ORBS, ORBF and the management wire are unchanged;
  Venus, Eon Runtime and Eon need no change.

- Management generation 10 widens the lease key input to 74 keys: F1-F12,
  arrows, Home, End, PageUp, PageDown, Insert, Delete, Escape, Enter, Tab,
  Backspace, Space and the 47 US-QWERTY letter, digit and punctuation keys,
  with only Shift, Ctrl, Alt and Super. Printable keys carry canonical
  US-QWERTY text and unshifted codepoint, so each encodes as an equivalent
  attached client's press and release would; other keys and modifier bits
  are refused as `invalid-input` after the quiet window (ORB-C5). The wire
  layout is unchanged, but v10 frames reject v9 messages and `ORBR` records,
  so v10 recovery and live update refuse v9 runs (ORB-C13).
  `--management-v10` replaces v9 without an alias; Venus is unaffected and
  Eon Runtime and Eon move together. ORBS and ORBF stay unchanged
  (`eon-pane-send-key-vlgu0`).

- Orbit accepts a foreground and background pair at launch. OSC 10/11
  query and change the current colors, and OSC 110/111 restore the launch
  values. Eon supplies its default white on black (`eon-jjix`, ORB-C2).
- ORBS v15 adds direction to the selection tick. A held host selection can
  extend one row toward live output from the bottom row or one row into
  history from the top row. Zero applied rows marks the requested edge.
  Venus, Eon Runtime and Eon use the same exact version (ORB-C8, ORB-C9,
  `eon-fojjj`).

- Management generation 9 adds a lease key input (kind 3: quiet window,
  physical key, modifiers): one key that produces no text (F1-F12, arrows,
  Home, End, PageUp, PageDown, Insert, Delete) with only Shift, Ctrl, Alt and
  Super, encoded as an attached client's press and release with no text;
  other keys and modifier bits are refused as `invalid-input` (ORB-C5).
  `--management-v9` replaces v8 without an alias; Runtime and test consumers
  move together. ORBS, ORBF and EONW stay unchanged (`eon-260mh.2.4`).

- Linux's `eon` terminfo advertises `Smulx` underline styles 0–5 and `Setulc`
  packed RGB underline colours (ORB-C10). Orbit's existing rich frames keep
  both independently from the foreground. Darwin keeps its existing entry
  and 4096-byte bound; extensions await `eon-nbjco` (`eon-khndw`).

- Management generation 8 adds up to 16 counted PID/start identities, their
  completeness flag and the optional foreground leader identity to ProgramStatus
  within 4 KiB (ORB-C15). The raw background count and 512/255 bounds stay.
  Status packing reserves process metadata, guaranteeing six full records at
  14 held records and three at 256. `--management-v8` replaces v7 without an
  alias; Runtime and test consumers move together. ORBS, ORBF and EONW stay
  unchanged (`eon-v0gvq`).

- ORB-C13 distinguishes Eon's fifteen-second new-terminal start allowance
  from five-second recovery and fresh five-second failed-start rollback.
  Ready marking and management-only authority after marking are unchanged
  (`eon-g3vdz`, `eon-l4e7s`).

- Management moves to generation 7, a breaking change with no compatibility
  window (`eon-u5bvd.2`). It adds the `ReadHistory` request (8) and its
  `History` reply (76): the active screen's retained history followed by its
  live area, oldest first, as lossy plain text, one line per logical line with
  soft wraps joined, at one presentation revision, with the `Visible` reply's
  screen, size, title and directory. The alternate screen reads its live area
  alone. The text is at most 8 MiB; past it the leading whole lines are left
  out and counted in `omitted_lines`, and when the newest line alone passes
  it, its tail is kept from a character boundary and `cut_bytes` counts what
  was cut. The reply's frame bound is the header, its fixed fields, the
  `Metadata` bound and 8 MiB; every other bound is unchanged. ORBS and ORBF
  are unchanged. `--management-v6` becomes `--management-v7`, so Eon Runtime
  moves to generation 7 in the same change; Venus does not use management.
  As before, a new Eon Runtime cannot acquire or recover the lease of an
  Orbit run that an older build started (ORB-C13), and a live window an
  older build started keeps its own supervisor. ORB-C17 becomes "Bounded
  terminal text reads" and covers both reads; ORB-C13 lists the request and
  its bound.

- Management moves to generation 6, a breaking change with no compatibility
  window (`eon-buys1.1`). The lease `Input` request carries a quiet window, a
  little-endian `u16` of milliseconds after its kind byte, and `Refused` gains
  `Typing` (7). Orbit keeps the time an attached client's key press or
  repeat, or paste, last wrote to the PTY, and refuses lease input with a
  nonzero window less than that window after it, in the same owner-loop step
  that would write it; a zero window never refuses for typing, and lease
  input never counts as typing. ORBS and ORBF are unchanged.
  `--management-v5` becomes `--management-v6`, so Eon Runtime moves to
  generation 6 in the same change and sends a zero window, which leaves
  `eon pane send` unchanged until `eon-buys1.2`; Venus does not use
  management. As with generation 5, a new Eon Runtime cannot acquire or
  recover the lease of an Orbit run that an older build started (ORB-C13), and
  a live window an older build started keeps its own supervisor, which still
  speaks generation 5 to its runs. EONW is unchanged, so the new `eon` still
  reaches that window. ORB-C5 gains the quiet window and ORB-C13 lists it.

- Management moves to generation 5, a breaking change with no compatibility
  window (`eon-7cf0y.8`). The `ProgramStatus` reply gains a one-byte
  foreground after the background count, sampled with `tcgetpgrp` on the PTY
  for every reply, records or not: `child` when the PTY's foreground process
  group is the child's own, `other` when it is another group, and `unknown`
  when there is none or Orbit cannot read it. Orbit gives it no status
  meaning. A reply still holds 7 records at their bounds while the terminal
  holds 14 or fewer, now with no byte to spare. ORBS and ORBF are unchanged.
  `--management-v4` becomes `--management-v5`, and the live record and
  tombstone are framed as generation 5, so Eon Runtime and Eon move to
  generation 5 in the same change; Venus does not use management. A new Eon
  Runtime cannot itself acquire or recover the management lease of an Orbit
  run that an older build started: ORB-C13 fails it closed. A live window an
  older build started stays stoppable as EON-C11 says, because its own
  supervisor stops its Orbit runs through the leases it already holds; this
  change leaves EONW unchanged, so the new `eon` still asks a window that
  speaks the current EONW to stop. ORB-C15 gains the foreground.

- ORB-C3's interactive admission is proved on Darwin: on a GitHub macOS
  runner, `orbit-attach-allow` passed natively, and on the installed Eon a
  `Hello` from a process other than Venus got `Busy` on hidden terminals and
  while the window was detached, while Venus still attached. Wire and
  behavior are unchanged (`eon-mac-launch-kz4p.47`).

- ORB-C17 becomes Proved, and ORB-C3, ORB-C5 and ORB-C13 become Proved
  again: on the installed Eon, Eon Runtime's management lease read and pasted
  into hidden terminals, and a `Hello` from a process other than Venus got
  `Busy` on hidden terminals and while the window was detached. Darwin's
  admission mechanics still only compile. Wire and behavior are
  unchanged (`eon-agent-parity-a9g0.19`).

- Orbit's implementation is a Rust host plus a Bend session-policy worker,
  imported from bend-orbit `e03926274203d78b76f49337e9f6670d2dd6e97d`. The
  ORBS v13 and ORBF v2 wire, the `yazelix-orbit serve` command line, the
  sockets and the management records are unchanged, so the change is
  compatible for Venus, Eon Runtime and Eon. The package ships the worker as
  `libexec/yazelix-orbit/yazelix-orbit-worker` beside `bin/yazelix-orbit`, and
  Bend's Apache-2.0 license under `share/licenses/orbit/bend`. The old Orbit's
  `client` diagnostic subcommand is removed. The old single-process server is
  kept at the tag `orbit-rust-final`. Contract proof moves to the import:
  ORB-C10 becomes Proved; ORB-C2, ORB-C4 to ORB-C9, ORB-C11 and ORB-C13 become
  Partially proved, since some behavior the old unit tests checked has no
  check yet (`eon-awmq.7`); ORB-C14's native macOS proof covers only the old
  server, so macOS is unproved for this Orbit until it is re-proved.
- ORB-C2 and ORB-C5 return to Proved: a real-PTY check covers a whole-palette
  OSC 104 reset and the colors above 15, and a host unit test covers a Kitty
  release of an unidentified key (`eon-awmq.7.1`).
- ORB-C11 and ORB-C13 return to Proved: real-PTY checks cover clipboard writes
  that fill a client's queue, and untrusted records and runtime directories
  refused before publishing (`eon-awmq.7.4`). A wrong-mode record was already
  refused at publish time, not only at lease acquisition as the import noted.
- ORB-C4, ORB-C6 and ORB-C7 return to Proved: a real-PTY check covers
  attachment during a held update and exact reattachment to a rich alternate
  screen, and host unit tests cover direct rows against frame rows through
  reflow and the scroll-outcome room at the worker's output bound
  (`eon-awmq.7.2`).
- Orbit builds Ghostty `521cf2c5d30bd48028ca61546c64e7913764073d` with Zig
  0.17, through the upstream `Uzaaft/libghostty-rs` commit that
  `docs/CRATES.md` records (`eon-a9tr.2`, `eon-9rtt.4`). The ORBS v13 and
  ORBF v2 wire is unchanged, so the change is compatible for Venus, Eon
  Runtime and Eon. Terminal behavior follows upstream: cursor positioning in
  origin mode and DECRQM reports take Ghostty's fixes, and Orbit answers
  DECXCPR queries.
- ORB-C15 enters the index as Planned. Orbit answers the OSC 7501 program
  status probe, so programs such as Claude Code 2.1.295 or later start
  reporting, and it keeps each terminal's reports as records whose working
  and blocked ones a prompt mark or a return to the child's foreground group
  drops (`eon-agent-sidebar-yx8.4`). Nothing reads the records yet;
  management serves them from `eon-agent-sidebar-yx8.5`. The worker boundary
  gains fact fields and a decision, which Orbit's host and worker ship
  together, so the ORBS v13 and ORBF v2 wire and every consumer are
  unaffected.
- Management moves to generation 2, a breaking change with no compatibility
  window (`eon-agent-sidebar-yx8.5`). Under the lease, the `ProgramStatus`
  request (client tag 4) reads a terminal's OSC 7501 records: the reply
  (server tag 69), at most 4 KiB, carries the record count, the latest update
  sequence, the count omitted for size, and the records with their neutral
  facts, blocked, error and done first, each group most recent change first.
  Orbit answers while the child runs; its policy refuses with Busy once a
  stop has begun, which no request reaches today. `--management-v1` becomes
  `--management-v2`. The live record and tombstone are framed as generation
  2 too, and a generation-1 peer or record is refused by the exact-generation
  rule, so Eon Runtime and Eon move to generation 2 in the same change; Venus
  does not use management. A new Eon cannot stop or recover a run started by
  a generation-1 Orbit. ORB-C15 is Proved.
- ORB-C15's `ProgramStatus` reply moves from server tag 69 to 70, a breaking
  change for its one consumer, Eon Runtime, with no compatibility window
  (`eon-agent-sidebar-yx8.12`). Each record carries its creation sequence:
  the update sequence of the report that created it. After the omitted count
  the reply carries the creation sequence of each record omitted for size,
  inside the same 4 KiB, so the Runtime can tell an omitted record from a
  removed one. Management stays generation 2: a tag-69 reply from an older
  generation-2 Orbit is refused as an unknown tag, so that terminal's
  attention stays stale; if the Runtime never had a good reply, it has none,
  and an Agent popup shows unavailable. Stop and recovery are unaffected.
  Venus and Eon do not read the reply.
- ORB-C15's `ProgramStatus` reply carries the terminal title, the window
  title that ORBS metadata publishes, after the update sequence: without
  control or invisible format characters, cut to 64 bytes at a UTF-8
  boundary, and empty when the terminal has none or its title is not valid
  UTF-8. It counts toward the 4 KiB, so at their bounds 7 records fit while
  the terminal holds 14 or fewer. The reply moves from server tag 70 to 71,
  a breaking change for its one consumer, Eon Runtime, with no compatibility
  window (`eon-agent-sidebar-yx8.11`). Management stays generation 2; a
  tag-70 reply from an older Orbit is refused as an unknown tag, as yx8.12's
  tag-69 reply was. Stop and recovery are unaffected.
- ORB-C3 adds a failure: invalid UTF-8 terminal metadata, such as a title
  libghostty cuts inside a character or a non-UTF-8 OSC 7 directory, reaches
  the client and observer as empty and never ends the terminal. Before, either
  ended the terminal while a client or observer was attached
  (`eon-title-utf8-ends-terminal-atq2`).
- ORB-C6 adds a failure: a hyperlink URI that is not valid UTF-8 reaches the
  client as no link, the cell keeps its text in frames and previews, and the
  terminal keeps running. Before, such a link ended the terminal while a
  client was attached (`eon-osc8-invalid-utf8-ymts`).
- ORB-C6 adds a failure: when a frame's hyperlinks would take it past the
  frame budget, every cell keeps its text, links are kept in reading order
  while they fit, and the rest reach the client as no link. Before, such a
  frame ended the terminal while a client was attached
  (`eon-frame-budget-links-m62b`).
- ORB-C6 widens that failure to cell text: when a frame would pass the frame
  budget, every cell keeps its first codepoint; full cell text and then
  hyperlinks are kept in reading order while they fit, and the rest reach the
  client as their first codepoint and as no link. Before, a screen of cells
  heavy with combining marks ended the terminal while a client was attached
  (`eon-frame-budget-text-kzze`).
- ORB-C12 changes a failure: a management Stop whose child is not reaped
  within two seconds of SIGKILL keeps the run and its live record until the
  child is reaped, then succeeds with the child's outcome. Before, the Bend
  worker died, and the run exited with no tombstone and removed its record. A
  termination signal still requires the reap within two seconds. Compatible
  for Venus, Eon Runtime and Eon: Eon Runtime's Stop still waits five seconds
  for the result, so a child reaped after that still fails its Stop there,
  and the tombstone comes later (`eon-orbit-stop-not-reaped-7vb4`).
- ORB-C16 enters the index as Planned: static Kitty images and Unicode
  placeholder placements will reach the client as decoded RGB or RGBA resources
  and per-frame placement entries on ORBF v3 in ORBS v14, a breaking revision
  for Venus, Eon Runtime and Eon. ORB-C6 becomes Partially proved: a frame that
  carries ORB-C16's state states Kitty graphics supported, and one that does
  not still declares them unsupported. Behavior and wire are unchanged until
  `orb-j2i.4` to `orb-j2i.7` land (`orb-j2i.2`).
- ORBF v3 in ORBS v14, a breaking, exact-version revision for Venus, Eon
  Runtime and Eon with no adapter. A frame that states the Kitty graphics
  capability ends with ORB-C16's graphics block: the cell size its geometry
  uses, an omitted-placements flag and up to 4,096 placement entries
  referencing at most 256 resources, outside the 4 MiB frame budget for cells
  and links. Rows drop the `kitty_virtual_placeholder` flag. ORBS v14 adds
  resource announcements, chunks of 262,144 bytes and retirements. The largest
  frame grows to 4,448,267 bytes and the largest payload to 8,642,584, so the
  worker's per-client output bound grows to 13,094,971 bytes and ORB-C7's room
  for a scroll outcome behind a started frame holds. Orbit still states Kitty
  graphics unsupported and sends no resources (`orb-j2i.5`).
- Orbit sets libghostty's Kitty storage rules from ORB-C16 explicitly:
  10,000,000 decoded bytes per screen, only the direct transmission medium,
  and no PNG decoder. These match libghostty's defaults, so storage behaves
  as before. Behind ORB-C16's internal switch, which
  only Orbit's real-PTY checks turn on (`ORBIT_KITTY_GRAPHICS=1`), frames
  state Kitty graphics and carry libghostty's placements as pending or
  unavailable entries, and placeholder cells are blank in frames and
  previews. The shipped wire is unchanged: the switch is off, so frames
  still state Kitty graphics unsupported, and Orbit sends no resources
  (`orb-j2i.6`).
- Behind ORB-C16's internal switch, Orbit sends the pixels of the images its
  queued frames reference: one announcement and chunks of 262,144 bytes per
  resource, one resource at a time, from a copy taken when the resource
  starts, through a resource queue beside the output queue that holds at
  most 1,048,576 bytes of chunk payload. Resource messages never count
  against the output bound or make a client pressured, and a frame waits at
  most for the rest of the one resource message being written. Entries turn
  ready once their resource's last chunk is written, in a frame Bend
  publishes at the next revision, and a resource that leaves its screen's
  storage is retired once a frame without it has been written. On exit the
  resource messages not started are dropped before Exited. The worker's
  bounds gain the resource queue's bound, and its boundary gains fact
  `Resources` and decision `Transfer`. ORB-C16's "Order and copies" now says
  a resource starts once Orbit has queued the first frame that references
  it. The shipped wire is unchanged: the switch is off, so Orbit still sends
  no resources (`orb-j2i.7`).

- ORB-C16's internal switch is on in the shipped build, in the same change
  that makes Venus draw images (VEN-C31): frames state Kitty graphics, carry
  placement entries and blank placeholder cells, and Orbit sends the
  referenced images' pixels. The temporary `ORBIT_KITTY_GRAPHICS`
  environment variable is gone (`orb-j2i.11`).

- ORB-C16 and ORB-C6 become Proved: on the installed Eon, Yazi's RGB and
  RGBA image previews drew in a pane and in the Files popup and, in the pane,
  across resizing, deletion, the alternate screen, detach and reattach; a
  directly placed image scrolled with its rows and back from history. Wire and behavior are
  unchanged (`orb-j2i.12`).
- Management moves to generation 3, a breaking change with no compatibility
  window (`eon-agent-background-work-yte0.1`). The `ProgramStatus` reply
  gains a one-byte background process count after the record count: while
  the terminal holds a record, the processes below the PTY child that
  descend from a member of the foreground process group, sit outside it,
  are neither stopped nor zombies and started at least 1 s before the
  request, at most 255. Linux reads `/proc`; macOS uses libproc and is
  unproved. `--management-v2` becomes `--management-v3`, and the live record
  and tombstone are framed as generation 3, so Eon Runtime and Eon move to
  generation 3 in the same change; Venus does not use management. A new Eon
  cannot stop or recover a run started by a generation-2 Orbit. ORB-C15
  gains the count.
- ORB-C14's native macOS re-proof runs every real-PTY check except
  `orbit-unreaped-stop`, which holds the child unreaped with Linux's
  `PTRACE_SEIZE`, so a Stop whose child cannot be reaped is checked on Linux
  only. Orbit's tests compile for `aarch64-apple-darwin`
  (`eon-mac-launch-kz4p.18`).
- ORB-C10 adds a macOS clause. A macOS package's `eon` entry is written in
  the legacy terminfo format, with `pairs` capped at 32767, and found under
  both `e/` and `65/`, so the system's ncurses reads it too. Linux's entry is
  unchanged. ORB-C10 is Partially proved until a native macOS run reads the
  entry (`eon-mac-launch-kz4p.20`).
- ORB-C14 becomes Proved for this Orbit. On a rented Apple M2 Mac mini with
  macOS 27.2, `mac-proof final` at `0e47d26df690c7ff4b2f1a000e174b307a17e656`
  passed `orbit-laws`, every real-PTY check except `orbit-unreaped-stop`,
  and the unit and lifecycle tests natively (`eon-mac-launch-kz4p.12`).
- Management moves to generation 4, a breaking change with no compatibility
  window (`eon-agent-parity-a9g0.15`). Under the lease, `ReadVisible` answers
  `Visible`: the active screen's live area as lossy plain text of at most 1 MiB,
  with its revision, screen, size, title, directory and the count of leading
  rows the bound left out. `Input` writes one paste of at most 64 KiB, bracketed
  when the program enabled bracketed paste, or one Enter, encoded as an attached
  client's would be, and answers `Input` with whether the paste was bracketed.
  `AttachAllow` names the one process, by process ID and start identity, that
  may attach as the interactive client, and answers `Allowed`. `Refused` carries
  a typed refusal that keeps the lease: an invalid request, an unbracketed
  newline, a control character, a full input queue, a failed read or a closed
  PTY. A whole request that does not decode, or one sent while another is in
  flight, until its answer is fully written, is now refused this way instead of
  ending the lease, or waiting; a request that breaks framing still ends it.
  Each answer must be fully written within one second, so a holder that stops
  reading loses the lease. ORBS and ORBF are unchanged, but a managed run
  answers `Busy` to a `Hello` from any process other than the named one, and to
  every `Hello` while no lease is held or no process is named; an unmanaged run
  admits the first peer as before. Linux reads the peer's process ID from
  `SO_PEERCRED`; macOS uses `LOCAL_PEERPID` and is unproved. `--management-v3`
  becomes `--management-v4`, and the live record and tombstone are framed as
  generation 4, so Eon Runtime and Eon move to generation 4 in the same change;
  Venus does not use management. A new Eon cannot stop or recover a run started
  by a generation-3 Orbit. ORB-C17 is indexed as Planned, and ORB-C3, ORB-C5 and
  ORB-C13 gain the approved clauses, a recorded gap until the installed proof
  `eon-agent-parity-a9g0.19`.

## Before this repository

Orbit was developed as Eon Sessions until 2026-10-14; that history is kept in a
private archive. It arrives here with ORBF v2 and exact-version ORBS v13 on
libghostty-vt 0.2.2 built for the portable baseline CPU: one real PTY with
authoritative terminal state, bounded attachment and metadata observation,
retained history and authoritative scrolling, the native selection ladder and
copy, terminal-authored clipboard writes, the Eon terminal identity, bounded
Session shutdown, same-boot management ownership, and the Apple Silicon
macOS platform seam.
