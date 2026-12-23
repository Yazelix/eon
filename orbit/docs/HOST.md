# Host and worker

Bend's native effects are C only: the compiler splices an effect's `.c` file
into the program it generates. So that Orbit has no C of its own, the Rust
mechanisms run in their own process. The host ([src/host.rs](../src/host.rs))
owns the PTY child, the listener, the client sockets, libghostty and the event
loop. The Bend worker ([src/main.bend](../src/main.bend)) uses only Base's
`File` effects and decides every answer with the pure `step` of
[src/session.bend](../src/session.bend). [build.rs](../build.rs) compiles the
worker with the pinned Bend compiler and clang, and the package ships the host
as `bin/eon-orbit` and the worker as
`libexec/eon-orbit/eon-orbit-worker`. The host runs the worker it finds
there beside its own `bin`, or else the one its own build made, since a cargo
build has no package ([src/main.rs](../src/main.rs)).

## Processes and pipes

The host starts the worker with two inherited pipes: the worker reads facts on
its descriptor 3 (`/dev/fd/3`) and writes decisions on its descriptor 4
(`/dev/fd/4`). It exits when the fact pipe closes, and on Linux it also dies
with the host (`PR_SET_PDEATHSIG`). The host passes it the Bend runtime options
`+RTS --threads 1 -RTS`, since the policy is sequential, and leaves `BENDRTS`
out of its environment, so no other runtime option reaches it. The host
watches the decision pipe in every wait; if the worker dies or stalls, or the
host receives SIGINT, SIGTERM or SIGHUP, the host hangs up the child's group
and the terminal's foreground group, escalates to SIGKILL, reaps the child,
and removes the socket pathname. Once a signal's stop reaps the child cleanly, it
gives a live observer the finish bound to
take Exited with the child's code, writes a managed run's explicit tombstone
and exits 0; the interactive client closes without
Exited. If the tombstone cannot be written, the host exits 1 after one stderr
line naming the error and the run; as it exits it attempts to remove its own
live record, which stays if removal fails, as in a read-only directory. Wait
errors and non-benign signal errors during containment or management stop (with
an already-gone target and an unsignalable `EPERM` distinct foreground group
remaining benign so grace still runs and Stop completes with a tombstone) skip
the explicit-stop tombstone and end with bounded non-success even if a
termination signal is pending. A signal whose clean containment leaves the
child unreaped exits 128 plus the signal, a
dead worker exits with the worker's status after naming it on stderr (except an
exit-0 worker cannot mask a shutdown failure), and
after a stalled worker is killed the host exits 1. After a natural exit it exits
with the child's code, which Bend decides with `Finish` ([Command line](BEHAVIOR.md#command-line)).

The host runs one event loop. Each wait watches the attached client, the PTY
(and its room for input while some waits), the synchronized-output timer, the
metadata observer (for its close or a message, and for room while its queue
holds output), the listener, a peer
negotiating its role and its one-second deadline, and the management socket and
connection of a managed run. A connection accepted while a peer negotiates is
reported as fact Crowded for Bend to turn away; the wait then watches the turned-away
connection for its hang-up until the finish bound, so a client can still read Orbit's
process ID, which macOS reports only while connected. Timers are deadlines, not descriptors: the wait polls until the earliest
one, and each that has passed counts as a ready source. No wait lasts more
than 100 ms, so the host checks the direct child at least that often. Each turn serves one
ready source, starting after the one served last, so a source that stays
ready, such as a busy PTY, cannot starve the others.

Orbit binds the presentation listener at a reserved staging name, configures
it, then exclusively renames the listening socket to the requested pathname.
`getsockname` and `getpeername` retain the original staging pathname. Clients
connect to the published pathname. Management binds directly because a
supervisor carrying a lease checks its peer pathname against the record. The
host publishes that record after both listeners are configured.

The exchange is synchronous. The host sends one fact as one line in one write
under `PIPE_BUF`, carrying every fact the decision needs, then reads decision
lines until `end`. The worker reads the fact with `File.read_line`, which
stops after its newline; `File.read` would wait for its whole buffer or the
pipe's end. The host waits at most two seconds for the decisions, a host
constant: it takes what the worker has written first, and a worker whose
answer still lacks `end` past that deadline has stalled; a termination signal
ends the wait, as it ends every wait ([Fatal-exit boundary](BEHAVIOR.md#fatal-exit-boundary)). A decision that needs more facts makes the host send a
follow-up fact before it waits for the next event. Before the first fact, the
worker writes the line `schema DIGEST`, which names the schema it was
generated from ([The boundary](#the-boundary)), then answers with its bounds alone (decision
`Bounds`), within the same deadline. The host compares that line with its own before it decodes any
decision. A worker whose first line differs is refused before the host binds
the socket or starts the child: the host kills it and exits 1 with a message
quoting both lines.

Client input and libghostty's replies to the child's terminal queries (cursor
position, device attributes, mode reports) wait for the PTY in one queue,
bounded at one maximum paste plus 16 bytes. The host
writes it whenever its loop turns and watches the PTY for room while bytes
remain, so a child that stops reading its input never stops the host from
reading its output. Input the queue cannot hold is refused whole (`Applied Full`);
a reply that does not fit fails the session rather than
send part of an answer.

## The boundary

[src/boundary.schema](../src/boundary.schema) is the only definition of the
facts and the decisions: each one's code, its fields and their meanings, and
the flags word's bits. `tools/boundary.rs` generates the host's `Fact` and
`Flags` types with their line encoder and its `Decision` type with a line
decoder ([src/boundary.rs](../src/boundary.rs)), and the worker's matching
types, fact decoder and decision encoder
([src/boundary.bend](../src/boundary.bend)). Both carry the schema's
identity, the 64-bit FNV-1a digest of the schema file in hex, so a host and a
worker from different schemas, after a partial update or a mixed closure,
refuse to pair instead of misreading each other's lines; the digest tells
builds apart and is no defense against an attacker. The flake's `orbit-boundary`
check fails while the committed files are stale. This document names facts and
decisions by their schema names, such as `Applied Full` for `Applied` with
the effect `Full`.

## Facts

A fact crosses the pipe as one line of numbers, `CODE FLAGS ARG...`, with one
word per field, so the stream stays readable while debugging. The
flags word carries every fact a decision may need; every flag but `held`,
`unanchored` and the observer's `metadata_changed` and `metadata_fresh` is set
only while a client is attached. The worker dies
on a line that does not decode to a fact, as the host's encoder never writes
one.

The host reports facts in an order that the laws over the whole step in
[LAWS.bend](../LAWS.bend) assume. `Started` comes first and only once. A fact
from the client (its input, close, pressure, requests, pointer phases and
their outcomes) comes only while one is attached. `Reaped`, `ExitedBeforeStop`
and `NotReaped` come only after Bend decides `Reap` or `ManageStop`; before
them come at most the observer losses, ticks and host-phase outcomes that the
same decisions queued, and `Resources` while the client stays attached. After
`Finish` comes only `Finished`. The laws check
nothing after a fact out of this order.

The observer's output waits in a queue under the client's bound. Rust
reports whether the title or working directory differs from the metadata last
queued (flag `metadata_changed`) and whether none was queued yet (flag
`metadata_fresh`); without an observer it reports both, for the one Bend may
admit. Bend publishes only a change, and queues an
observer's first metadata `ordered`, so it stays, while newer metadata
replaces queued metadata that has not started, so a slow observer converges
on the current title and directory. No answer queues metadata twice, and no
decision feeds the terminal, so the flags of a fact still hold when its
metadata is queued. The host never drops the observer on its own: metadata
the queue cannot take becomes `ObserverGone`, and Bend's `DropObserver` carries
out ORB-C7.

## Decisions

A decision crosses the pipe as one line of numbers, `CODE ARG...`, and the
worker ends each answer with a line `end`. The host fails the session, as a
protocol error, on a line that does not decode to a decision, which includes a
word with a sign or a leading zero (`src/boundary_tests.rs` states the
boundary's laws). A rejection carries a typed reason (`Reject PtyFull`); the
host owns each reason's Failure code and exact text for the request it answers
(`Reason::failure` in [src/host.rs](../src/host.rs)), so Bend never writes one.

Bend keeps the presentation revision as two U32 halves
([src/revision.bend](../src/revision.bend)), since it has no U64, and
advances it once for each change of presented state
(ORB-C4). One pass after each decision, `stamp` in
[src/session.bend](../src/session.bend), owns that rule. A fact the host applied
before Bend answers advances it first: a PTY turn that fed output to the
terminal or a `Resources` fact that delivered a resource, unless a
synchronized update was held at the previous fact, a resize, and a host
phase or tick that applied. Then each decision that changes
presented state advances it as it is carried out: a viewport move, and an
`Unselect` of a presented selection, unless the clear counts with
the change that caused or accompanied it: a resize, a viewport move, output
that lost the anchor, or the child's exit with drained output. Each decision
that publishes names the revision it presents, which Rust stamps without
computing; a tick's outcome
names the revision its move reaches. No decision advances it by publishing,
so a frame of unchanged state repeats the revision of the last one. A request
carries the revision of its frame, and Bend compares it with authority. Rust
carries out a decided viewport move even when it finds the client lost
meanwhile, so the revision never advances without a change.

While an interactive client is attached, the host captures the terminal's
clipboard writes during each PTY turn (ORB-C11).
Bend turns capture on with `Capture` when it attaches a client and off when
the client goes; libghostty asks synchronously, so Rust holds the bit. Each
write must carry exactly one nonempty UTF-8 `text/plain` text without NUL and
at most 1 MiB, so a clear or any other representation is refused. Writes
while capture is off are refused, and a turn's writes that are not sent are
discarded when the next turn starts, so none is retained or replayed. Bend
sends them before the frame of the same turn, even while a synchronized update
holds that frame, and answers a turn that passed the bound with `Detach`,
sending none of them.

While a client is attached, the host keeps its resource plane (ORB-C16):
the records of the resources its queued frames reference, the one
transfer's copy, and a resource queue beside the output queue, which holds
at most Bend's `resource_bytes` of chunk payload. Pixel bytes never cross
the pipe. Whenever the plane changed, the host reports fact `Resources` from
its wake, with whether a resource's last chunk was written since the last
report (`delivered`), whether the queue has room for a start: no transfer
in progress, its chunk payload below the bound and the child not exited
(`idle`), whether 1,024 resources are announced and not retired, counting
each until its retirement is written (`capped`), and whether a retirement
is due (`due`). The host owns these counts, and Bend keeps no copy of them.
Bend answers with the pure policy in
[src/resource.bend](../src/resource.bend): one `Transfer` whose `retire`
says, while the child runs, that a retirement is due, and whose `start`
says, while the child runs, that the queue has room and the cap leaves
room; once the stop begins, both are false. A delivered resource changes
presented state, so it advances the revision as output does, and Bend
publishes it as it publishes output.

Rust carries these out ([src/frame.rs](../src/frame.rs),
[src/socket.rs](../src/socket.rs)). Each frame extraction takes the next
serial, which the frame-bearing message built from it keeps in the output
queue. Once such a message is queued, its frame's pending references that
have not started become the candidates; a frame built but never queued makes
none. A `Transfer` with `start` takes the lowest-numbered candidate that a
current frame still numbers and that storage holds at its generation with
all its pixels, copies them, queues the announcement and as many chunks as
the bound admits, and queues the rest as written chunks free room; a
candidate whose copy fails loses its number, and the next one is tried. A
frame extraction that finds a started resource of the active screen gone
from its storage marks it gone after its serial, and a `Transfer` with
`retire` first queues one retirement for each such resource once a
frame-bearing message of that serial or later is written, unless its chunks
are still being queued. The client's writer finishes the one message it has
started; otherwise it writes the output queue first and the resource queue
only when the output queue is empty. Resource messages never count against
the output bound or make the client `Pressured`. When the host sees the
child exit, before Bend publishes anything for it, the resource queue drops
the copy and the messages it has not started writing and starts nothing
more; `Exited` follows the one partly written. A refused client's close
drops them the same way.

The host keeps the program status records of ORB-C15
([src/status.rs](../src/status.rs)). libghostty parses each OSC 7501 report,
enforces the skip and discard rules of ORB-C15 and answers the support probe;
Rust collects the turn's accepted reports, clears and primary prompt starts in
stream order. Before each read of a PTY turn the host samples the PTY's
foreground process group, and a sample that differs from the turn's first
ends the turn, so fact `Output` carries the sample that held for all of the
turn's output and whether the turn carried a prompt mark. Bend leads its
answer with `StatusLifetime`, which the host carries out: the foreground
return's drop first, then the turn's events in order, with a drop at each
prompt mark. Whether the terminal has ever sent a prompt mark, and the last
sample, live in Bend ([src/status.bend](../src/status.bend)). A management
`ProgramStatus` request arrives as fact `ProgramStatus` with a foreground
sample taken when the host reads it; Bend leads its answer with that sample's
`StatusLifetime`, then answers `ManageProgramStatus`, for which the host
builds the reply from the records, the terminal title, the foreground it
samples then and, while it holds a record, the background process count it
also samples then, with its bounded PID/start identities, completeness flag
and optional foreground group leader identity. Process metadata shares the
4 KiB record packing allowance. `ManageRefuse` sends Busy and keeps the lease.

Management v6's other requests arrive as fact `Management`. The host reads at
most one request at a time, within the largest request's bound (one lease
paste). A request stays in flight until its answer is fully written, and one
that arrives while another is in flight, while a read waits, before an answer
is fully written or in the same read as an earlier request, is declined as
below. A request that breaks framing, with a bad header or more than its
kind's bound, is event `Bad`, which ends the lease. A whole request that does
not decode is event `Invalid`, and so is a whole request in flight beside
another, and a read that brings more than one whole request: the host drops
every whole request in it and keeps a partial one that follows. Bend answers
`Invalid` under the lease with `ManageDecline`, for which the host sends
`Refused(InvalidRequest)` and keeps the lease. The refusal goes after any
answer being written; while it waits behind one, the host reads nothing more.
Each answer must be fully written within one second of being queued, the
negotiation bound, timed apart from that bound; a peer that does not read it
loses the connection, which is event `Gone`, so Bend frees the slot and the
named process with it. A slow peer delays nothing else.

A `ReadVisible` or `ReadHistory` request is event `Read` with the fact's
`held` flag; the host keeps which text the request asked for, and answers
Bend's `ManageRead` with that text (ORB-C17). The host reports it only once
no synchronized update is held: a request read during one is held and reported once the PTY ends the update or the host carries out
Bend's watchdog `Release`, and once the connection's output is written, so
its answer never meets a pending refusal. Meanwhile the host still reads the
connection: a request that arrives is event `Invalid`, which Bend declines
with `Refused(InvalidRequest)`, and the read stays held. The held request
goes with the connection, when it is refused, at a stop and at the child's
exit. Bend still refuses a read reported while an update is held
(`lease_authority_follows_its_contract`), so a host that broke this
order would send Busy, never partial text. Bend's `ManageRead` carries the
revision of the snapshot, which `presented_at` stamps as it stamps a frame;
the host extracts the active screen's live area with libghostty's plain-text
formatter, one row at a time ([src/visible.rs](../src/visible.rs)), and
sends it with the screen, size, title and directory the observer's metadata
would carry. Extraction only reads the terminal, and any failure is
`Refused(ReadFailed)`, never partial text.

A lease input request is event `Input`. The host keeps the decoded paste or
Enter and its quiet window while Bend decides, and `ManageInput` writes it or
refuses it, refusing it as `Typing` within its window after an attached
client's typing
([src/pty.rs](../src/pty.rs)), as [Lease input](BEHAVIOR.md#lease-input)
states.

An `AttachAllow` request is event `Allow`; `ManageAllow` records the named
process ID and start identity on the leased management connection, replacing
any earlier name, and answers `Allowed`. The name lives on that connection: it
goes when the connection goes and when Bend refuses it. In a managed run, the
host classifies each `Hello` as it reports it: it is first message `Stranger`
unless the connection holds the lease, is not closing and holds a name that
equals the peer's process ID, read from the socket's credentials
(`SO_PEERCRED` on Linux, `LOCAL_PEERPID` on macOS), and that process's start
identity, read then. A credential or start identity it cannot read makes the
peer a stranger. Bend answers `Stranger` with Busy and keeps both slots
(`admission_answers_are_accounted` and `lifecycle_follows_its_contracts`); a stranger that closed before its answer
just goes. A run without management reports `Hello` as before, and naming
never touches an attachment.

Bend's session holds the pointer sequence's route, whether a host selection
is presented, and whether a finished host sequence froze a copy. Rust keeps
libghostty's gesture and the frozen text, reports whether each host phase or
tick leaves a selection presented (fact `Selected`), and notes PTY output that
left the gesture without an anchor or newly enabled mouse tracking (flag
`unanchored`). Bend asks the proved policy in
[src/selection.bend](../src/selection.bend) which route a press takes and
whether a phase may run, and checks each route's room before anything moves.
Bend decides every clear with `Unselect`, which resets the gesture and clears
the selection: a Cancel, a
terminal press, a lost anchor, a closed PTY, a resize, a viewport move,
losing the client and the child's exit clear it; a
terminal press, losing the client and the child's exit also forget the copy.

Bend's state is explicit: the lifecycle of [src/lifecycle.bend](../src/lifecycle.bend),
whether a half-closed client stays attached, the observer slot, whether the
stop came through the management lease, which makes its `Finish` explicit, the vertical request waiting for a synchronized update to end, the
pointer state above, the management slot, and the presentation revision with
whether a synchronized update was held at the last fact. A
waiting request keeps what the host needs to carry it out: a preview's
direction, a scroll's rows, or a tick's position, which Bend never reads, so
Rust holds no vertical request between facts. `step` is a pure function from that state and one fact to the next
state and its decisions; admission answers come from the proved policy in
[src/admission.bend](../src/admission.bend), and vertical answers from the
proved policy in [src/vertical.bend](../src/vertical.bend). The management
slot is free, negotiating, leased, or closing, and the proved policy in
[src/management.bend](../src/management.bend) answers each management event
from it and gives the slot after Rust carries out the answer. Rust keeps the
connection, its one-second bound, which `ManageLease` ends, the bound on writing
each answer, the process its lease holder named, and every identity check; it
reads the negotiation bound only to time it and, after a termination signal,
which it handles without the worker, to answer the lease Stopped, after the rest
of any answer being written and within one second in all. Frames and metadata
wait while a synchronized update is open, every publication asks the vertical
policy, and a scroll without room for its outcome fails with Failure(Terminal)
before the viewport moves. A return to live output takes the same policy, with
the alternate screen counted as routed, and fails with Failure(InvalidInput)
while the terminal owns scrolling, or with Failure(Terminal) when the client's
queue has no room for a frame. A physical wheel is never deferred: routed, it
reaches the terminal; otherwise it fails with Failure(Terminal) while a
synchronized update is open or the client's queue has no room for a frame.

## What Rust holds

Every field the host and its mechanisms keep falls in one of four classes;
none holds session state that Bend decides from.

- Resource handles: the worker and its pipes, the listener and the
  management listener, record and connection, the attached client, the
  observer, a negotiating peer, a crowded connection and the last one turned
  away, refused clients still writing their last output, the PTY master and
  the direct child, libghostty's terminal, render state and gesture, whether
  its clipboard writes are captured, which Bend's `Capture` sets, the PTY input queue, each
  peer's socket, partial write and bounded output queue, the interactive
  client's resource queue with the one transfer's pixel copy (ORB-C16), and
  each management connection's buffers.
- Timers and loop scheduling: the peer's negotiation deadline, the half-close
  probe, the synchronized-output watchdog and whether it is armed, the
  management connection's one-second bound, a text read held
  until no synchronized update is and its connection's output is written, the
  source the next wait starts from, and each client's output bound. Bend
  chooses every bound.
- Raw observations: whether the PTY is still open, whether the host has reported
  the child's exit, the child's pid and cached exit status, the surface size, a
  terminal reply that overflowed, the turn's clipboard writes and their
  overflow, a lost gesture anchor, the frozen copy's text (Bend holds only its
  presence), the title and working directory last queued for the observer, the
  turn's program status events and the program status records with their neutral
  facts, a client's half-close, its unread bytes and negotiation phase, the
  identity a managed run publishes, a management peer's UID, the process ID and
  start identity the lease holder named, the containment fixture's fault, and
  the attachment's resource records: identity numbers by image generation, the
  started resources with their image id, screen, delivery and the serial after
  which storage no longer held them, the last queued frame's candidates, the
  last frame serial extracted and the highest written, and the plane last
  reported.
- Carry-out scratch, held only while Bend decides the current fact: the
  facts the host owes Bend before the next wait, a client's decoded or
  refused request, the wheel or pointer phase Bend is deciding on, a
  management connection awaiting admission or its refusal, the lease input
  or name Bend is deciding on, and the exit code
  Bend's `Finish` chose, which the host returns once the worker exits.
