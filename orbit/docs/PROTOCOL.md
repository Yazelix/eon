# Session protocol

ORBS carries exact-version session messages. ORBF carries complete terminal
frames inside those messages; [`eon-orbit-protocol`](../crates/protocol) owns both
codecs.

The ORBS and ORBF versions that the standalone Orbit API speaks are an
Experimental, exact-version interface for outside embedders under
[ORB-C19](CONTRACTS.md#orb-c19--standalone-embedder-distribution).
A peer of any other version is refused. ORBM and the sockets that Eon itself
runs stay INTERNAL. Scripts that drive Eon use the `eon` CLI (EON-C10).

## Framing and validation

ORBS v16 starts with a 12-byte little-endian header: `ORBS` magic, exact
revision, typed message kind, zero reserved flags, and bounded payload length.
The incremental decoder rejects unsupported versions, wrong-role or unknown
kinds, and impossible message declarations before payload-sized buffering. It
then checks typed values, truncation, and trailing bytes.

## Semantic messages

- Paste bytes stay opaque. Keys retain physical identity, action, modifiers,
  composition, text, and an optional unshifted codepoint.
- Left-pointer phases carry bounded surface positions and modifiers. Begin adds
  the presented frame revision and monotonic press time. Orbit chooses terminal
  or host routing; libghostty handles cell, word, and logical-line host selection.
- A vertical preview names an already-presented frame. Orbit returns up to one
  viewport of nearest-first rows from current state without moving the viewport
  or writing to the PTY. Finish reports the authoritative presentation revision.
  Answers stay in queue order after admission. Only a newer frame needing room within the byte
  cap can replace an unstarted answer. The client asks again. With one preview
  outstanding, the next admitted answer after replacement is protected until
  written or the attachment ends. Later pending frames coalesce and resume
  after it drains, subject to synchronized output and the cap.
  While a protected answer drains, one newer preview request can wait outside
  the output queue. A later preview replaces that request and the displaced
  request receives `Failure(PreviewSuperseded)`, which clients may ignore.
  Bend decides the latest held request after interactive output drains.
  Other request kinds can reach Bend while the preview waits. ORBS has no
  per-request identifier.
- A wheel result is either terminal-routed or an applied row count plus a newer
  complete frame. A signed viewport commit moves at most 1,024 rows and returns
  requested/applied distance, a newer frame, and a bounded row window or edge.
  Requests claiming a future revision fail before mutation.
- `ReturnToLive` jumps an eligible primary viewport to live output in one frame.
  Terminal-owned and alternate-screen routing reject it; synchronized output
  defers it; output pressure fails before mutation.
- `Autoscroll` carries a direction byte (0 up, 1 down) before its two surface
  coordinates. A tick from the corresponding edge row moves at most one row
  and extends the active host selection. A signed scroll outcome reports zero
  at the oldest edge for up and at live for down. Ordinary signed scrolling
  clears selection.
- ORBF v3 frames that state the Kitty graphics capability end with a graphics
  block: the cell size in pixels, an omitted-placements flag and up to 4,096
  placement entries in drawing order, referencing at most 256 resources.
  Resource announcements, chunks of 262,144 bytes and retirements carry
  ORB-C16's decoded pixels; the codec checks that an announcement's byte length
  and chunk count follow from its format and size.

The session layer embeds canonical ORBF frames without interpreting them again.
Copy and gesture cancellation remain explicit; terminal authority stays in Orbit.

## Contract

Orbit keeps a real terminal process and the sole authoritative libghostty state
alive independently of its graphical client. One local input-capable client
may attach at a time, while one read-only metadata observer may coexist. On
attachment, the input-capable client receives a coherent complete structured
presentation frame at one revision followed by later frame revisions in order.
The observer receives only live title, working directory, revision, and
lifecycle metadata. The client sends semantic input for Orbit to encode against
authoritative terminal state. The contract covers surviving client and
observer exits and disconnections while Orbit continues running; it does not
cover Orbit or machine restarts.

ORBS and ORBF are exact-version: no adapter, feature probe, dual-version
support, or compatibility window exists. [CHANGELOG.md](../CHANGELOG.md)
records accepted wire changes from ORBS v13 on, [CRATES.md](CRATES.md) and
[TERMINAL.md](TERMINAL.md) keep the source revisions of earlier versions, and
the [contract index](CONTRACTS.md) owns proof status.

Management messages (ORBM) and records (ORBR) use their own exact version,
currently v11. The canonical codec and the managed launcher share the
`terminal-N` and `run-…` validators under ORB-C13. Recovery consumes the same
validated identities. Orbit derives `ProgramStatus` reply size accounting from
the encoder path through a counting `WriteBytes` sink.

### Embedding

An outside terminal app embeds Orbit through this protocol
([ORB-C19](CONTRACTS.md#orb-c19--standalone-embedder-distribution)).
[`eon-orbit-client`](../crates/client) launches `eon-orbit serve SOCKET --
COMMAND`, attaches with `Hello`, and exchanges the messages above over blocking
I/O. The model is Neovim's remote UI: the server is the authority, and the
client holds nothing but the latest frame. Two other shapes were rejected. A
shared codec with a full multiplexer, as in WezTerm, is a far larger surface.
An in-process engine and widget cannot outlive the app.

- A run without management admits the first peer. Another peer gets `Busy`.
- A client of another ORBS version is dropped without an answer. It sees the
  connection close before `Attached`.
- `Accepted` answers each input in order, so frames on both sides of an answer
  cannot coalesce. A client that stops reading therefore queues up to one frame
  per input until it passes ORB-C7's output bound, and the server disconnects
  it. An embedder drains messages on their own thread and draws only the newest
  frame.

### Replication boundary

Complete frames prove convergence and define the attach boundary. Any later patch protocol keeps a complete frame as its resync
fallback. The preferred later replication shape uses revisioned row patches
during steady operation, bounded history pages, and a separate ordered stream
for terminal effects. That direction changes no current contract and requires a user-approved protocol
decision plus measured evidence before implementation. The
[design rationale](RATIONALE.md#replication-boundary) records the model and
its recovery rules.

The [contract index](CONTRACTS.md) assigns stable `ORB-C*` identities to
accepted behavior and records its owner, proof status, checks, and remaining
gap. Candidate implementation evidence does not become proved until its owning
Bead is accepted and the exact proof-bearing commit is recorded.
