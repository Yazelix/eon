# Orbit behavior

Orbit is two processes built and shipped together: a Rust host runs every
mechanism and asks a Bend worker, which uses only Bend's Base effects, for
every decision. Orbit has no C of its own. This document states what Orbit
does, claim by claim, and names the real-PTY check, unit test or law that
covers each claim; [Check](#check) says how they run. The
[contracts](CONTRACTS.md) remain the canonical statement of what consumers may
rely on. [BEND.md](BEND.md) collects the practices for writing Bend 2 that
Orbit's development and Bend's own sources established.

Orbit's Bend implementation was developed in the separate bend-orbit
repository and imported at its revision
`e03926274203d78b76f49337e9f6670d2dd6e97d`; that repository keeps its history.
The throughput measurements name the old Orbit: the single-process Rust
server Orbit replaced, kept at the tag `orbit-rust-final`. References of the
form lj8.N name the issues `borb-orbit-in-bend-lj8.N` in bend-orbit's
tracker. The imported sensitivity checks, each of which broke the code or a law
in a scratch copy to show that a check or proof can fail, ran in bend-orbit
before the import.

## Ownership

- The [Bend worker](../src/main.bend) decides every answer: attachment, detach,
  publication and holding, releases, shutdown sequencing, metadata, and every
  peer's admission. Its state is explicit and its step
  ([src/session.bend](../src/session.bend)) is a pure function of that state and
  one fact, using the proved policies in
  [src/lifecycle.bend](../src/lifecycle.bend),
  [src/admission.bend](../src/admission.bend) and
  [src/vertical.bend](../src/vertical.bend).
- The [Rust host](../src/host.rs) is the process callers start. It directly
  parents the PTY child, owns the private socket pathname, the listener, the
  client sockets and libghostty, runs the event loop, reports one fact per event
  to the worker, and carries out the worker's decisions. It contains the child
  and removes the socket pathname if the worker dies or stops answering.
- Rust mechanisms implement the PTY child and terminal
  ([src/pty.rs](../src/pty.rs)), the listener, peer negotiation and output queues
  ([src/socket.rs](../src/socket.rs)), libghostty frames and history
  ([src/frame.rs](../src/frame.rs)), and input encoding
  ([src/input.rs](../src/input.rs)), with canonical protocol encoding and
  decoding throughout.

[HOST.md](HOST.md) states the fact and decision protocol between the
two processes. Their boundary code is generated from one schema, whose digest
the worker names first: a host paired with a worker from another schema exits
with status 1 and a message naming both digests, before it binds the socket or
starts the child. The real-PTY schema-mismatch check pairs the host with a
worker generated from the schema plus one flag; it fails with the host's
comparison removed, with the host reading no schema line, or with a digest
blind to the schema.

## Command line

`eon-orbit` takes this command line:

```sh
eon-orbit serve [SOCKET] [--management-v11 SESSION_ID RUN_ID COMPONENT_GENERATION]
                [--ansi-palette-v1 RGB,...] [--default-colors-v1 FG,BG]
                [--resume-stops] [-- COMMAND ...]
```

It runs COMMAND, or `$SHELL`, or `/bin/sh`, as its PTY child, and peers may
connect as soon as the child starts. Without SOCKET it listens on
`orbit.sock` in a private `eon-orbit` directory under an absolute
`$XDG_RUNTIME_DIR` (or `/tmp/eon-orbit-UID`), as
`default_socket_directory_ignores_empty_and_relative_runtime_dir` checks. The palette replaces the
terminal's 16 default ANSI colors, which a palette reset restores. After the
child exits, the server exits with the child's code, 1 for a child killed by a
signal, the code `Exited` carries; it prints nothing on success. A bad command
line or a command that cannot start fails with status 1 and a message
prefixed `orbit: `. The real-PTY command-line and lifecycle
checks cover the palette in frames, the child's arguments, exit codes, and
both failures. When neither the packaged nor build-time worker is available,
Orbit names the expected sibling worker path in the startup error, as
`missing_worker_names_package_path` checks.
Only SOCKET and launch flags precede the command separator;
any other argument there, including a command without `--`, is a bad command
line (`serve_takes_the_command_line_arguments`). A lone token before `--` that
is not a launch flag is SOCKET, so `eon-orbit serve sh` listens on `./sh`
and runs the shell, and such a token beginning with `-` is a bad command
line: write a relative socket path such as `-run/orbit.sock` as
`./-run/orbit.sock`. Launch flags take their values
from adjacent arguments before the command separator. Another launch flag in a required value slot makes the
option incomplete. The lifecycle test
`launch_rejects_invalid_color_values_before_starting_child` checks that Orbit
reports the incomplete color option without starting the child. The real-PTY
palette-reset check has the child override colors
0, 1 and 200, then send an OSC 104 that names no index: every color returns
to the supplied 16 and xterm's defaults above them. Installing the palette as
current colors instead of defaults made it fail.

The launch pair sets the terminal's default foreground and background. A
standalone launch without it starts white on black. OSC 10 and 11 change
their respective colors, and OSC 110 and 111 restore the respective launch
values. Queries return the current value on the PTY, including while
detached. Resize and reattachment to the same Orbit process retain the live
colors. Each fresh Orbit starts with its own launch defaults.

With `--resume-stops`, Orbit runs a minimal session-leader job-control parent
above the command so POSIX job-control stops (`SIGTSTP`, `SIGTTIN`, `SIGTTOU`)
resume the command's group with `SIGCONT` whenever the command stops, while
leaving `SIGSTOP` and shell `set -m` job control unchanged (`ORB-C12`). Because
the job parent waits only on its own child, a TUI running as a grandchild under
a wrapper such as `sh -c` or `npx` is not resumed if it stops (same as before
`--resume-stops`; follow-up `eon-qc8w8`). The real-PTY check `orbit-job-control`
exercises self-raised `SIGTSTP` recovery, `SIGTTIN` terminal handback before
`SIGCONT`, outside `SIGTERM` forwarding as `SIGTERM`, `SIGHUP` forwarding and
`SIGKILL` escalation for a `SIGHUP`-ignoring command behind a foreground
sub-job (including while the job parent is held in `SIGSTOP`), `ORB-C15`
`Foreground::Child` preservation, missing-command `ENOENT` and invalid fd-3
refusals, exit-code and signal propagation, and interactive `bash`
Ctrl+Z/`bg`/`fg`; unit tests cover the `SIGSTOP` non-resume decision,
`run_job_parent` fd-3 refusal, retire-before-reap ordering, and core-dump
suppression. The zombie-group PID retry is covered by
`signals_validate_ids_and_fall_back_to_the_direct_child`, whose unreaped-child
row fails without the retry on Darwin.

The `orbit-command-line` check exercises distinct launch colors, exact PTY
replies and canonical frames through sets, resize, detachment,
reattachment and resets. The lifecycle tests cover the omitted-pair
defaults and launch refusal before the child starts (ORB-C2). Substituting
the standalone background for the supplied one in a scratch build makes
the initial PTY query fail.

A start replaces a stale socket pathname, a private socket nobody listens on,
under a lock on its private directory, so one of two racing starts wins
(ORB-C1). The other fails with status 1 and the message "socket
claim already in progress at PATH" while the lock is held, or "server already
listening at PATH". The real-PTY stale-socket check replaces a stale pathname,
gets each message from a start beside the live server, and finds that server
keeps its pathname and exits with its child's code. The socket unit test
`listener_keeps_a_live_socket_whose_accept_queue_is_full` refuses a start beside
a listener with a full accept queue without stalling, keeps its pathname, and
replaces it once that listener closes; Darwin workspace tests run it on macOS.
The presentation socket pathname appears after the host starts listening.
Basenames beginning with `~` are reserved for publication (ORB-C3). The
socket unit test `listener_publishes_only_after_listen` checks the first
connection and the published socket's mode and identity.

## Terminal identity

The PTY child gets `TERM=eon` and `COLORTERM=truecolor`
(ORB-C10). The package carries the compiled `eon` entry, which inherits
`xterm-256color`, in `share/terminfo`: the flake compiles
[orbit/terminfo/eon.terminfo](../terminfo/eon.terminfo) with `tic -x` on Linux.
The Linux entry advertises `Smulx` for underline styles 0–5 (off, single,
double, curly, dotted and dashed), and `Setulc` for an independent underline
colour supplied as a packed `0xRRGGBB` parameter. Editors discover these
capabilities through terminfo. Orbit preserves the style and colour in its
canonical frames and Venus draws them. Nothing
falls back to another identity, so the launch environment must put that
directory on `TERMINFO_DIRS`, as Eon's wrappers do; without it, lookup and
`clear` fail visibly.

For a macOS package, the flake compiles
[eon-darwin.terminfo](../terminfo/eon-darwin.terminfo) with `pairs#0x7fff`
added before `use=xterm-256color`. This lets the system's ncurses read the
entry too, since it reads only the legacy terminfo format and looks under hex
directory names. With every number within the legacy format's 0x7fff, `tic`
writes that format. The package installs `e/eon` with a `65 -> e` link.
Its existing capabilities stay within the 4096-byte legacy-entry bound;
`Smulx` and `Setulc` are not advertised on macOS (`eon-nbjco`).

The terminfo check resolves `eon` with only the package's directory on
`TERMINFO_DIRS`, gets `xterm-256color`'s clear sequence from
`TERM=eon tput clear`, and finds no `eon` without that directory. The
real-PTY terminal-identity check gives the child only the package's
directory: the child reports its `TERM`, `COLORTERM` and `TERMINFO_DIRS`,
`clear` exits 0, and the next frame is blank but for what the child prints
after it. On Linux the child also uses `tput Smulx 3` and `tput Setulc
1193046` from that entry; the check expects a curly underline in RGB(18,52,86)
with a separate foreground, and plain text after reset. The frame unit test
`styled_underlines_keep_independent_colors_and_resets` covers styles 0–5,
both RGB separator forms and independent style/colour resets. With the entry
removed, the original lookup/clear check failed.

The Darwin terminfo check builds the macOS entry on Linux and finds the legacy
magic 0432, at most 4096 bytes, the same file at `65/eon`, and, from
`infocmp`, no difference from the Linux entry but `pairs` and the Linux-only
underline extensions. Without the cap,
the check failed. ORB-C14's native proof at `0e47d26` read the entry with
macOS's own `infocmp` and `tput` (ORB-C10).

Orbit starts with grapheme clustering (DEC mode 2027) on, and a full reset
keeps it on. An emoji modifier, flag or ZWJ sequence occupies one wide cell
and reaches the client as one grapheme. Orbit leaves libghostty's standard
mode handling in place: programs may set or reset the mode themselves; no
Orbit check covers that. The `orbit-held-attach` check covers 👍🏽, 🇯🇵 and 👨‍👩‍👧 on
an alternate screen and after RIS. Without the mode set, its alternate-screen
column 10 text assertion failed with `👍` instead of `👍🏽`; using `set_mode`
instead of `set_default_mode` failed the after-reset column 0 assertion the
same way.

## Management record

`--management-v11` makes the run managed (ORB-C13).
The session ID is `terminal-N`, with a positive ASCII decimal u64 without a
sign or leading zero. The run ID is `run-` followed by nonempty lowercase
ASCII alphanumeric groups separated by single hyphens, up to 128 bytes
including the prefix. The component generation takes 1 to 128 UTF-8 bytes.
`live_identity_requires_canonical_kinds` checks the grammar at the codec boundary.
Before the child starts, Rust opens a private management socket at
`SOCKET.management`. At Ready it publishes an exact user-owned 0600 live
record at `SOCKET.record` naming the three identities, both protocol
generations, the host's PID and kernel start time,
the UID, and the path and inode of both sockets, written through a private
temporary file and one rename. When a launcher retained an empty 0600 record
there, Rust first claims it with an exclusive lock and marks it, so a run
whose claim is held stops before publishing anything. Rust takes that lock on
any existing owned 0600 record, stops with EBUSY while another holder has it,
and keeps it through the rename. When it found no record, it publishes with a
no-replace rename: a record that appears before the last check of the path
stops it with EBUSY, and one that appears between that check and the rename
stops it with EEXIST. `publish_refuses_locked_record_and_replaces_when_free`
checks these cases, and
`direct_orbit_cannot_replace_record_during_cleanup_window` checks the EBUSY
refusal while Eon Runtime removes an ended record. On a filesystem without a
no-replace rename, publishing onto an absent path is refused.

For failed-run cleanup and tombstone publication, Orbit checks the opened
file's identity before trying to lock it. If another run publishes a valid
record between the pathname check and open, Orbit returns `ESTALE`.
`record_guard_rejects_replacement_before_locking` swaps in a locked record
and gets `EBUSY` instead when the lock attempt comes first.
A record published between that identity check and the lock attempt also ends
in `ESTALE` once its publisher has released the old record's lock. Until then
the lock attempt gets `EBUSY`. The same test sees the new record overwritten
without the pathname recheck under the lock.
If another holder locks the run's own record, tombstone publication fails
with `EBUSY` and cleanup leaves the record untouched while the lock is
held, as `record_guard_leaves_busy_and_replaced_records_alone` checks.

Under the lock, Orbit rechecks the bounded contents and pathname identity
and keeps the lock through unlink or rename. Without that lock,
`record_guard_excludes_publication_after_identity_check` shows cleanup
deleting a replacement and tombstone publication overwriting it.

On child exit or a termination signal, a successful tombstone publication
replaces the live record with the natural or explicit reason and the child's
exact exit code or signal. Orbit then removes both owned sockets and keeps
the tombstone. If a signal stops the run and the tombstone write fails,
Orbit exits 1 after one stderr line naming the error and the run. It
attempts to remove its own live record, which stays if removal fails, as
in a read-only directory. Orbit leaves a replaced record alone. If only a
socket pathname has been replaced, Orbit leaves the new endpoint alone
and still exits with the child's code.

The real-PTY management-record check decodes the live record with the
canonical management codec, checks every identity and mode and that the
child inherits neither socket, reads the natural and explicit tombstones,
finds that a SIGTERM with the runtime directory made read-only exits 1 with
that one line and keeps the live record, replaces the socket pathname with
another listener before the child exits 5
and finds the server exits 5, the replacement intact, the management socket
gone and the natural tombstone,
refuses a start whose retained record is locked and claims it once it is
free. It also verifies that untyped, wrong-kind, and overlong IDs are refused
before the child starts. Deferring kind validation to record publication or
removing the launcher's run-ID byte limit makes its diagnostic check fail.

Rust checks the runtime directory and any object at `SOCKET.record` before it
publishes: the directory must be an exact user-owned 0700 directory, reached
without a symlink, and an existing record an exact user-owned 0600 regular
file. Otherwise the start is refused with nothing published, and the object
stays as it was. The management-record check refuses a symlinked record, a
FIFO, an empty 0700 file, a 0640 file, a directory in the record's place, a
1700 runtime directory, and a symlink to a private runtime directory holding
an empty retained record. Ignoring the record's mode made it fail, and so did
ignoring the directory's mode both when binding the socket and when
publishing; either directory check alone suffices.

## Management lease

The management socket takes one connection at a time. Bend decides every
answer with the pure policy in [src/management.bend](../src/management.bend): a
connection is admitted only while no other holds the slot and gets Busy
otherwise; it must acquire the lease within one second; Acquire is granted only
when Rust found the expected identity, the record's exact inode and contents,
the peer's UID and both sockets all equal to this run's, and fails with
`InvalidIdentity` and closes otherwise; Status, ProgramStatus,
[ReadVisible](#visible-text), [ReadHistory](#history-text),
[lease input](#lease-input),
[AttachAllow](#interactive-admission) and Stop are answered only under the
lease. A request out of place, or one that breaks framing, with a bad header
or more than its kind's bound (4 KiB, or one lease paste), fails with
`InvalidRequest` and closes. A request is in flight until its answer is fully
written. A whole request that does not decode, or one in flight beside
another, which arrives while a read waits, before an answer is fully written
or in the same read as an earlier one, fails the same way before the lease,
and under it gets `Refused(InvalidRequest)`, after any answer being written,
and keeps the lease; the whole requests in that read are dropped and a
partial one after them is kept. Each answer must be fully written within one
second of being queued, so a holder that does not read its answer loses the
connection, and the lease and named process with it, while the PTY and the
attached client go on. A refused connection keeps the slot until its Failure
is written and it closes, so a connection meanwhile is Busy. Bend's session
holds the slot and whether a stop came through the lease, which makes the finish
explicit; Rust keeps the connection, its one-second bounds and the identity
checks. Losing the lease does not stop the run. An accepted Stop begins the
reap-gated stop: the host hangs up and reaps the child with the bounded shutdown
of ORB-C12, the tombstone records the explicit stop and the exact signal, the
lease hears `Stopped` with it, after the rest of any answer being written and
within one second, the observer hears the exit, the interactive client closes
without `Exited`, and the server exits 0. A child that the escalation leaves
unreaped, such as one the kernel holds in uninterruptible sleep, keeps the
run, its live record and the pending Stop: Bend answers `NotReaped` with
another `Reap`, so the host waits again, two seconds at a time and serving
nothing else, until the child is reaped and the Stop completes as above. A
SIGKILL that fails ends the run as a host failure instead, and a termination
signal during the wait takes the fatal-exit path. The real-PTY
check [`orbit-unreaped-stop`](../tests/real_pty/unreaped_stop.rs), which runs
on Linux only, traces the child with `PTRACE_SEIZE`, so its zombie stays
hidden from Orbit past the escalation, then
releases it and sees the Stop complete with SIGKILL; in a second run, SIGTERM
during the wait ends Orbit with 143 and no record. Files and process
metadata never authorize anything.

A ProgramStatus request (ORB-C15) reaches Bend as the fact `ProgramStatus`,
which carries a foreground sample, so a return to the child's group drops the
`working` and `blocked` records in the same exchange, before the answer
([Program status](#program-status)). Bend answers it with the records while
the child runs and refuses it with Busy, keeping the lease, once a stop has
begun or the child has exited; it never defers. The host reports no
management event after a stop begins, since the stop and the reap run without
returning to the loop, so the Busy answer is unreachable today and keeps the
policy total.

[LAWS.bend](../LAWS.bend) states, and [PROOF.bend](../PROOF.bend) proves, that over
any list of facts with their flags, from any session state, management answers
in both live and post-stop phases satisfy the management audit owned in
[LAWS.bend](../LAWS.bend) (`lease_authority_follows_its_contract`): a
connection is admitted only
into a free slot and is Busy otherwise, a lease is granted only for a valid
identity during negotiation, Status, Stop and AttachAllow are carried out only
under the lease, ProgramStatus and lease input are answered under the lease
while the child runs and refused with Busy under it after, ReadVisible is
answered under the lease while the child runs and no synchronized update is
held and refused with Busy under it otherwise, a whole request that does not
decode is declined under the lease, which stays, anything out of place is
refused and keeps the slot until it closes, and a refused connection is
answered nothing more. Four sensitivity
checks, one that stopped the run during negotiation, one that admitted a
second connection under the lease, one that freed the slot at a refusal and
one that admitted a connection while a refused one closed, made the proof
fail. So did answering ProgramStatus with the records during negotiation,
which the [management law](#management-law) over `step` caught, and after the
child's run under the lease, which the audit caught. For
management v4, in scratch copies of `eon-agent-parity-a9g0.15`'s tree,
answering a read with text during a held update, writing lease input after
the child's run and recording a name during negotiation each made the proof
fail, through the [management law](#management-law) and the audit. So did ending the lease at a
declined request and refusing a request that does not decode under the lease
as before, both of which the management law caught.

The real-PTY management-lease check refuses a wrong identity, holds the slot
with a silent connection so a contender is Busy until the one-second bound
closes it, refuses Status before the lease, an oversized request and an
Acquire after the record's mode changed, grants a lease that reports Status,
keeps the run and the attachment of the client it named after the lease
goes, lets one of two racing replacements win while the other is Busy, and
stops the run through the lease with an explicit tombstone and exit 0. The
real-PTY [lease-input](#lease-input) check refuses, under the lease, an
`AttachAllow` naming process 0, an empty paste and two requests in one write,
answers the Status whose second half follows, ends the lease at a header over
the input bound with nothing written, and refuses an undecodable request
before the lease and closes.

### Visible text

A `ReadVisible` request (ORB-C17) is answered under the lease with one snapshot
at the presentation revision of its decision: the active screen, primary or
alternate, its rows and columns, the title and working directory the observer's
metadata carries, and the screen's live area as plain text, one line per row
joined by line feeds, trailing blanks trimmed, a soft wrap ending its row,
wide-cell spacers left out and combining marks kept, with every other control
character replaced by U+FFFD. The text covers the live area whatever a client's
viewport, and is marked lossy. Past 1 MiB, the leading whole rows are left out
and counted. When that would leave only blank rows or none, the newest row
that does not fit keeps its last part, cut at a character boundary, with the
blank rows after it, and is counted too, through the same cut as history
text. The host extracts it with libghostty's plain-text formatter
([src/visible.rs](../src/visible.rs)); a failure is refused with
`Refused(ReadFailed)`, never partial text. Reading writes nothing to the PTY and
sends a client nothing. A request that arrives while a synchronized update is
held waits for its release or the watchdog ([HOST.md](HOST.md#decisions)), and
one still waiting when the run ends gets no text. A request that arrives while
it waits is in flight beside it and gets `Refused(InvalidRequest)`; the read
stays held. Visible text, history text and selection copy all go through
`plain_text` in [src/frame.rs](../src/frame.rs), which trims only real
trailing spaces, since the formatter's own trim drops a combining mark that
sits on a blank cell; its unit test
`plain_lines_trim_spaces_and_replace_controls` covers the trimming and the
replacement of control characters. The unit tests in
[src/visible.rs](../src/visible.rs) cover the row layout, a combining mark on
a space inside and at the end of a row, a viewport scrolled into history, the
alternate screen and a row past 1 MiB with no, one and two blank rows below
it; the history unit tests cover the shared cut.

The real-PTY visible-text check, with no client attached, reads a title, a
directory, trailing blanks, wide and combining text and a soft-wrapped row,
and matches the observer's title and directory; reads the alternate screen
and the primary screen intact after it; reads the live area with the
revision of an attached client's latest frame while that client is scrolled
ten rows into history, sends it nothing, and finds its viewport still there
and the PTY input empty. On a 400 by 250 terminal whose cells each hold an
`e` and five combining accents, it gets the last 240 rows and 10 omitted. A
read during a held update stays unanswered for 0.3 s, a Status and a Stop
sent then each get `Refused(InvalidRequest)` at once, the read then sees the
whole update once the child ends it, and the lease answers Status after.
Another sees the update the watchdog released, its wait no sooner than 0.5 s
and before the shared 30 s hang ceiling. A read held when a termination signal
stops the run, or when the child exits, gets no text, and lease input
afterwards finds the connection closed. Fifty reads during a PTY flood each
answer before the shared 30 s hang ceiling, with one line per row and no
control character, at revisions that never go back, while the flood moves on.
With the 1 MiB live area, whose answer outgrows a socket's buffer, a paste sent
while the answer is partly unread gets `Refused(InvalidRequest)` after the
whole answer and writes nothing. A holder that stops reading keeps the lease
until it is evicted, confirmed by a management-socket `Busy` check taken after
the title arrives, then loses it no sooner than 0.9 s and in under 5 s after
asking. A title the child sets once the answer begins to arrive reaches the
attached client before the same 30 s hang ceiling, where the old 1 s title
bound no longer applies, and another connection takes the lease. A termination
signal while the answer is partly unread finishes it before `Stopped`.
Sensitivity checks each made the check fail: reporting a read during a held
update (Bend refused it with Busy), not reading the connection while a read
waits, not reading it while an answer is written (the paste ran), no bound on
writing an answer (the lease stayed), writing `Stopped` without the rest of the
answer (the answer did not decode), and holding the owner loop until an unread
answer's bound passed (the management-socket `Busy` check no longer confirmed
the holder).

### History text

A `ReadHistory` request (ORB-C17) is admitted, held for a synchronized update
and answered exactly as `ReadVisible` is: Bend decides both reads alike as
event `Read`, and the host keeps which text the request asked for. The answer
is one snapshot at the presentation revision of its decision with the same
screen, size, title and working directory, and the active screen's retained
history followed by its live area, oldest first, as plain text: one line per
logical line, so a soft-wrapped line is joined, trailing blanks and trailing
blank lines trimmed, wide-cell spacers left out and combining marks kept,
every control character but line feeds replaced by U+FFFD, and marked lossy.
The alternate screen retains no history, so it reads its live area alone, and
output the history budget evicted is not reported. Past 8 MiB, the leading
whole lines are left out and counted (`omitted_lines`); when the newest line
alone passes 8 MiB, its tail is kept from a character boundary and the bytes
cut from it are reported (`cut_bytes`), so the text is never empty because of
the bound. The host extracts it with one pass of libghostty's plain-text
formatter over the whole screen ([src/history.rs](../src/history.rs)); a
failure is refused with `Refused(ReadFailed)`. The unit tests in
[src/history.rs](../src/history.rs) cover the order and layout, a combining
mark on a space inside and at the end of a line, empty history,
a viewport scrolled to the top, the alternate screen, eviction at the earliest
retained line, the 8 MiB cut of leading lines, and the cut newest line with a
three-byte character straddling the cut.

The real-PTY history-text check reads sixty lines, a 100-cell line wrapped on
an 80-column screen as one line, wide and combining text, the title and the
directory, at the revision of an attached client's latest frame. It reads the
same text while that client is scrolled ten rows into history, sends it
nothing, finds its viewport still there and the PTY input empty. It reads the
alternate screen's line alone and the primary history whole after it. A
history read during a held update stays unanswered for 0.3 s, a `ReadVisible`
sent then gets `Refused(InvalidRequest)`, and the read then sees the whole
update. On a 200 by 50 terminal filled with 16,000 lines of four-byte
characters, the history budget keeps 9,476 lines, 7,448,135 bytes of text with
none omitted, observed in 87 to 156 ms (idle, and beside 12 CPU burners at load
7.95 to 10.17), with each full read bounded by the shared 30 s hang ceiling.
Filled with two-byte characters, the 3,752,495-byte answer left unread lets a
title the child sets once the answer begins to arrive reach the attached
client before the same 30 s hang ceiling, where the old 1 s title bound no
longer applies. A management-socket `Busy` check taken after the title arrives
first confirms the unread answer still holds the lease, and the holder then
loses that lease no sooner than 0.9 s and in under 5 s after asking. During
back-to-back full reads of up to 181 ms, keystroke echo in another Orbit took
at most 12.9 ms, against at most 5.3 ms idle. The check proves a full read
overlaps the echo stream, and fails when no read spans it, when an echo takes
as long as the slowest read, or when a read reaches the shared 30 s hang
ceiling. The lease-input check refuses a `ReadHistory` pipelined before
another request.

### Lease input

A lease input request (ORB-C5) writes one paste of up to 64 KiB, or one Enter,
while the child runs. Each request carries a quiet window of 0 to 65,535 ms.
The host keeps the time an attached client's key press or repeat, or paste,
last wrote to the PTY ([src/pty.rs](../src/pty.rs), `apply` and
`flush_writes`): typing that waits in Orbit's PTY queue, behind a child that
is not reading, counts from when its last byte is written. A key release,
focus, mouse, wheel, selection or resize does not count, nor does lease input,
nor a key that writes nothing. Input with a nonzero window that arrives while
such typing still waits, or less than the window after it was written, is
refused first (`Refused(Typing)`), in the same owner-loop step that would
write it, so no client input lands between the test and the write; a zero
window never refuses for typing. The host refuses a paste that holds a control
character other than tab, line feed and carriage return, and a lease key
outside its 74 keys or with a modifier other than Shift, Ctrl, Alt and Super,
a value that names no key or modifier included (`Refused(InvalidInput)`), and
a paste that holds a line feed or carriage return while the program has not
enabled bracketed paste (`Refused(UnbracketedNewline)`). Otherwise it encodes
the paste as an attached client's `Paste`, bracketed when the program enabled
bracketed paste, Enter as an unmodified Enter press and its release, or the
lease key as an attached client's press and release of it, which the keyboard
mode encodes or drops: a functional key carries no text, and Space and the
printable keys carry their US-QWERTY text and unshifted codepoint, consuming
Shift only alone (`KeyEvent::us_qwerty` in
[the protocol crate](../crates/protocol/src/session/mod.rs); unit test
`lease_key_encoding_and_venus_parity_across_modes` checks every key and
modifier subset, and independent bytes in legacy, DECCKM, modifyOtherKeys and
Kitty modes), and queues the bytes whole for the PTY, answering `Input` with
whether the paste was bracketed; input the queue cannot take whole is refused
with `Refused(InputFull)`, and input after the PTY closed while the child runs
with `Refused(Closed)`. A refusal writes nothing, and lease input needs no
attachment, sends a client nothing and moves no viewport.

The real-PTY lease-input check pastes and presses Enter with no client
attached and finds exactly those bytes at the child, after refusing newlines,
carriage returns, ESC, BEL, DEL and a C1 control. An attached client's same
paste and Enter write the same bytes; with bracketed paste on, a lease paste
of two lines is bracketed and equals the client's, and leaves the client,
scrolled ten rows into history, unsent to and still scrolled; with Kitty
key-release reporting on, a lease Enter writes its press and its release and
equals the client's. A 64 KiB lease paste sent while the client types reaches
the child whole between its keys. Once the child stops reading, lease pastes
fill the queue until one is refused with `InputFull`, and the lease still
answers Status. With a 1.5 s window, two lease pastes in a row are both
written; after a client's key press reaches the child, a lease paste and a
lease Enter are refused and a zero-window paste is written; 1.7 s later a
paste is written; after a client's paste, a paste is refused, and the child
received none of the refused input. When the child stops reading, a client's
64 KiB paste waits in the queue, and a windowed paste 1.7 s later is refused;
once the child reads again and the paste has arrived, a windowed paste is
still refused, and 1.7 s later one is written. With Kitty key-release and
focus reporting on, a client's key release and focus change write to the child
and the next windowed paste is still written. A sensitivity check that
returned the viewport to live output at lease input made the check fail, and
so did one that counted every attached client's input as typing (it refused
the paste after the release and focus change), one that counted lease input as
typing (it refused the second paste in a row), and one that timed typing from
when it was queued rather than written (it wrote the paste while the typing
still waited).

## Host and worker split

Bend owns session policy and state transitions; Rust owns the OS, libghostty,
the canonical protocol and resource ownership. Decisions belong to Bend even
when Rust carries out their effects.

Bend's native effects are C only: the compiler splices an effect's C file into
the program it generates. The worker therefore runs in its own process and
talks to the host over two inherited pipes with Base's `File` effects, so
Orbit has no C of its own, and a Bend update cannot break a native adapter.
Each decision costs a pipe round trip; lj8.40 measured that cost against the
old Orbit, and [Throughput](#throughput) records the result. Bend alone still
lacks the PTY, Unix socket and terminal interfaces the Orbit contracts
require. Revisit the split if the round trip shows in the measurements, if
fatal-exit containment or macOS behavior changes it, or if Bend gains native
interfaces that change the tradeoff.

## Reap-gated Stop

`lifecycle_follows_its_contracts` in [LAWS.bend](../LAWS.bend) owns the
reap-gated stop proof over `Session.step` ([src/session.bend](../src/session.bend)).
At every in-order step, `run` checks both `step`'s lifecycle decisions and
stepwise phase agreement (`align_phase`) against `phase(after(step))`: no
pre-reap fact in a `Live` or `Stopping` session transitions `Session.life` to
`Stopped` or emits `Finish`, and only `Reaped` or `ExitedBeforeStop` after a
stop begins finishes the session and reaches `Stopped`.
[PROOF.bend](../PROOF.bend) proves this by induction over fact lists using
[proof/step.bend](../proof/step.bend) ([Lifecycle law](#lifecycle-law)).

The running paths use that policy. The run ends when the direct child exits,
not when the PTY closes (ORB-C12): the host checks the
child with `Child::try_wait` every turn and at least every 100 ms, so a
descendant that holds the PTY open, idle or writing, cannot hide the exit.
Once the child is reaped, the host feeds the PTY's remaining output, at most
four reads, to the terminal; Bend clears a presented selection (Selection and
copy), publishes the result, begins the stop and asks the host to reap the
child, whose status the host reports from that wait. Only then does Bend call
`finish_stop` and decide the exit, and the server exits
with the child's code after the host reports that the clients heard it and the
socket pathname is gone. Nothing signals the descendants after a natural exit;
a writing one fails once the PTY master closes.

The Bend proof covers its transitions, not the truth of the host's facts or
the full ORB-C12 shutdown contract. The real-PTY checks cover the
connection to Rust and the OS: they receive Exited and confirm that the child
PID is absent after the server finishes, but they do not observe the child at
the instant Exited is sent. A one-time sensitivity check changed `BeginStop`
on an attached session to return `Stopped`; the Bend proof failed, and the
change was restored.

Linux reports EIO on the PTY master while no process holds the terminal open,
which a live child may do briefly before reopening `/dev/tty`.
Rust reports the PTY closed only on end of file or once the
direct child has exited; until then EIO pauses reading for 10 ms (ORB-C1). A
PTY that reaches end of file while the child lives, as a portable PTY may, is
read and written no more: queued input is discarded, a pointer sequence ends,
every later request fails with `Failure(Terminal)` "PTY is closed" and keeps
the client, and the run waits for the child's exit. The real-PTY
descendant-exit check runs a writing descendant, a
HUP-ignoring job that keeps writing to the PTY after the child exits 3: the
server exits 3 within three seconds with its socket gone, and the job is gone
soon after. A managed run whose idle HUP-ignoring job holds the PTY ends
within a second of its child's exit with the natural tombstone. A sensitivity
check that waited for the PTY to close instead made it hang. The
real-PTY pty-reopen check has an attached child close every terminal
descriptor for 2.5 seconds, longer than the reap bound, and then reopen its
terminal; its later output reaches the client and it exits with its own status.

## Observer pressure

An observer send never waits. Rust queues the
observer's output under the same bound as the interactive client's and writes
what its socket takes. Bend publishes metadata only when its title or working
directory differs from the metadata last queued, which Rust reports; the first
metadata stays, and newer metadata replaces queued metadata that has not
started, as Bend decides, so an observer that falls behind converges on the
current title and working directory. Only metadata the queue
cannot take is pressure, which Rust reports; an I/O error is reported
separately. Bend drops a pressured observer, as ORB-C7 requires, so it never
parks the session loop. The real-PTY slow-observer check stops reading while
the child changes its title a thousand times; the observer stays attached,
receives fewer changes in order and then the latest, hears nothing for later
output under the same title, and hears the exit; a sensitivity check that
published metadata without a change made it fail. The
lifecycle check runs one interactive client beside a nonreading metadata
observer to completion. This establishes behavior for these checks, not
general multi-client fairness.

Every stop tells a live observer how the run ended
(ORB-C3): at child exit, at a management Stop, and once a termination signal's
stop has reaped the child, before the explicit tombstone, the observer gets
Exited with the child's code, 1 for a signal, behind its queued metadata, and
one second, the finish bound, to take them before its socket closes. The
real-PTY observer-finish check sends SIGTERM to a managed run with an
interactive client and an observer attached: the observer reads `Exited` with
code 1 and then the end of the stream, the client closes without `Exited`, the
server exits 0 and the tombstone records the explicit stop. It also fills an
observer's socket with a thousand title changes and reads it again only after
the child is reaped; the observer still receives the latest title and
`Exited`. Sensitivity checks that closed the observer without the finish bound,
or sent it nothing after the signal, made it fail.

## Interactive pressure

Rust queues every message to the interactive client and writes only what the
socket takes, so a slow or stopped client never parks Bend's loop.
Newer frames and viewport-bearing outcomes coalesce unstarted trailing frames.
If they need more room under the byte cap, they can replace an unstarted preview
and the client asks again. With one preview outstanding, the next admitted
answer after replacement is protected until written or the attachment ends.
Orbit coalesces later pending frames and resumes with the latest eligible frame
after the answer drains, subject to synchronized output and the cap.
While the protected answer drains, the host holds one newer preview before
Bend evaluates it. A later preview replaces the held request and Bend rejects
the displaced request with `Failure(PreviewSuperseded)`. After the interactive
output queue empties, the latest held request reaches Bend. Other request kinds
can reach Bend while it waits. An undecided held preview ends with the
attachment, including natural exit. On a synchronized update the host drops a
deferred frame stamp the release will supersede, so the resource lane can
continue.
`output_queue_replaces_unstarted_presentations_within_its_bound` and
`output_queue_keeps_scroll_outcomes_and_admits_them_before_moving` check
retention with room and eviction at the cap.
`protected_preview_replays_on_wake_and_exit` checks byte order, supersession,
the blocked retry, the synchronized resource lane, and replay at wake and
natural exit. The parent replay and natural-exit regressions fail before their
respective fixes.
An attached client that falls behind can skip intermediate revisions. What it
receives stays in order, and while the attachment lasts and the client reads,
the latest frame arrives. eon-bench's `attached_quick_corpora_obey_frame_invariants` checks
this on the wire against the revisions Orbit published. Bend sets
the queue's bound at attachment to 13,094,971 bytes: one maximum
frame, one maximum payload, two headers, and 4 KiB. A message that would pass
the bound is not queued. The session's next wait reports the pressure, and
Bend detaches the client (ORB-C7) while the child, listener, and observer keep
running. The client keeps the whole messages already written, with at most one
cut message at the end. If its requests are still unread when the socket
closes, the client may see a reset instead.

The real-PTY interactive-pressure check attaches a client that stops reading
and sends upward selection ticks with no gesture, which Bend answers with Failure, while
the child keeps printing and changing its title. The observer receives the
changed titles while that output builds. After 82,000 to 120,000 requests Bend
detaches the client; a new client then attaches to the same child and receives
a current frame.

At child exit, Bend gives the interactive client one second, the
finish timeout, to take its remaining output and Exited, and then closes it
without the rest. The real-PTY stopped-client check floods a client that has
stopped reading; the server finishes about one second after the child exits,
with the child reaped and the socket pathname removed.

The client's output bound, which Bend sends at start, is one maximum frame,
one maximum payload, two headers and 4 KiB, so a maximum frame the client has
begun to read still leaves room for one maximum scroll outcome (ORB-C7). The
host unit test `worker_bound_admits_a_maximum_scroll_outcome_behind_a_started_maximum_frame`
reads the bound from the built worker, writes one byte of a maximum frame,
and queues a maximum scroll outcome behind it; a worker bound without the
frame's share made it fail.

## PTY input

Client input and the terminal's replies to the child's queries reach the PTY
through one queue bounded at one maximum paste plus 16
bytes. libghostty generates each reply, such as the cursor position or device
attributes, and Rust queues it whether or not a client is attached, so Orbit
alone answers terminal queries (ORB-C2). Rust accepts input once it is queued
and writes it as the PTY drains, while the loop keeps reading PTY output, so a
child that prints what it reads cannot stall the session on a large paste.
Input that does not fit is refused whole: Bend answers `Failure(Terminal)` and
ends that attachment, and the child keeps running. A
client Bend refuses this way, or for a repeated role or a request that fails
to decode, is closed only once its queued output, the Failure included, is
written, within the one-second finish bound; its slot is free at once. A
client under output pressure is dropped at once (ORB-C7). The real-PTY
refused-flush check floods a client that stops reading, overflows its input,
and reads only whole messages ending in the Failure; on macOS, whose socket
buffers are small, a sensitivity check that dropped the client at once cut a
frame and made it fail.

The real-PTY paste-flood check sends two 600,000-byte pastes to a child that
reads nothing: the first is accepted, the second fails and ends the attachment.
A new client then attaches, the child starts copying its input to its output,
and the queued paste and a third one reach it in order, line for line, while
frames keep arriving. The real-PTY terminal-replies check has the child ask for
its cursor position before any client attaches, and for its cursor position and
device attributes while one is, and receive each answer.

No reply returns text a program chose, except one bounded id. libghostty keeps
title reports (CSI 21t) and screen checksums (DECRQCRA) off, and Orbit installs
no answerback, version, colour-scheme or clipboard-read callback, so those
requests, OSC 52 reads and OSC 72 drag-and-drop requests, which libghostty's
C API ignores, get no answer, and XTVERSION names `libghostty`. The
other replies carry numbers, colours as `rgb:` values, fixed text, or names
from fixed tables. The Kitty clipboard protocol (OSC 5522) echoes the
request's `id` inside its reply after libghostty reduces it to letters,
digits and `-_+.`, at most 512 of them: it cannot submit a line or start a
separate shell word, though a modal line editor can read its letters as
commands (eon-z7ghx.4). With raw input on its terminal, the check's child
sends titles, DECRQSS, XTGETTCAP, colour, OSC 7, OSC 52 and 5522, OSC 7501
reports, Kitty graphics, Glyph and OSC 72 requests holding shell syntax,
quotes, a backslash, CR, LF, ^C, ^U, DEL, the end of a bracketed paste and C1
controls, both before and
while a client attaches. It reads every byte that comes back, through a device
attributes answer, and compares the bytes exactly. A sensitivity check that
turned on title reports made it fail with the hostile title, DEL and UTF-8 C1
controls included, in the child's input.

## PTY pixel size

The PTY's pixel fields hold the text area, the columns times the cell width by
the rows times the cell height of the client's last size, without its padding
(ORB-C16). libghostty answers CSI 14t, 16t, 18t and 19t, and mode 2048's
in-band size report when a program sets the mode, through a callback that
returns the size Orbit last gave the PTY, so the answers and the PTY agree. A
program's own switch to 132 or 80 columns (DECCOLM, with mode 40 set) resizes
libghostty's grid but changes neither. A switch that would pass the
100,000-cell limit gets fewer columns, such as 125 at 800 rows. Pointer input
follows the grid as it is now. Orbit starts the child at 80x24 before any
client sends a size, and no cell size is known until one does: the pixel fields
and the pixel answers are then zero, so a program that reads its size at
startup, such as the first program in a popup, sees the real size only after
the SIGWINCH that the client's size brings.

The real-PTY pixel-size check reads the PTY's size with `TIOCGWINSZ` from the
child's terminal, 80x24 with zero pixels before any client size, and has the
child ask CSI 14t, 16t, 18t and 19t and set mode 2048, which answer zero
pixels and 80x24. A client then sends a 50x20 surface of 9x17 cells inside
padding: the PTY holds 450x340 pixels, and the same questions answer 450x340,
9x17 and 50x20, before and after the child switches to 132 columns. With the
padded surface in the pixel fields, without the callback, or with a callback
that derives the cell size from libghostty's grid, the check failed.

Two DECCOLM tests in [tests/lifecycle.rs](../tests/lifecycle.rs) check the
125 columns at 800 rows, the word under a double-click after a switch, and a
mouse report past the client's own width.

## Kitty graphics placements

libghostty alone parses Kitty graphics and stores images. Orbit sets its
storage limit to 10,000,000 decoded bytes on each screen, keeps the file,
temporary-file and shared-memory mediums off, and installs no PNG decoder, so
it stores only images sent in the escape sequence itself (ORB-C16). These
settings match libghostty's defaults. Orbit sets them explicitly so that a
change in those defaults cannot widen what a program may make Orbit read.
The real-PTY kitty-placements check below covers the file medium. No check
covers the other settings.
ORB-C16's internal switch is on: the host builds every terminal's frame
extractor with Kitty graphics. It is not configuration, and nothing outside
Orbit's source can turn it off. Only unit tests build an extractor with it
off, whose frames state Kitty graphics unsupported and keep placeholder cells
as they are.

While the switch is on, every complete frame carries a graphics block:
- the cell size libghostty's geometry uses: its pixel width and height,
  which a client's size sets, divided by its columns and rows. Before any
  client size it is 1, and the list is empty;
- each placement that libghostty's render state lists for the viewport, with
  no overscan rows. Unicode placeholder images come as one entry per run of
  cells in a row. Entries are sorted by layer, z-index and Kitty image id,
  and ties keep libghostty's order.

The list stops at the first entry that would pass 4,096 entries or 256
resources, and the frame then says placements were omitted. Each image
generation that a frame references takes the attachment's next identity
number. It keeps that number while frames keep referencing it, or from the
start of its resource until it retires, and a new attachment starts again.
An entry is ready once its resource's last chunk has been written in this
attachment, and pending until then. It is unavailable when its image is not
8-bit RGB or RGBA, 1 to 4,096 pixels on each side and at most 10,000,000
bytes, or when the storage cannot look the image up. Placeholder cells
(U+10EEEE) are blank in frames and previews. They keep their width, colors,
inverse, selection and protection, and drop their text, link, underline and
other text attributes.

The frame unit test `placeholder_rows_are_pending_entries_over_blank_cells`
covers Yazi's placeholder stream:
- before a client size there is no cell size and no entry;
- after one, two rows give two pending 3x1 entries cut from the image, over
  blank cells without their underline or link, in the frame and in a preview
  row;
- new pixels under the same id take a new identity, and so does an image
  that left the frames and returns;
- a new attachment starts its numbering again;
- with the switch off, there is no graphics block, and the placeholder text
  and link stay.

`placements_are_ordered_and_capped` covers the order by layer, z-index and
image id, an unavailable image 4,097 pixels wide, and the cut with the
omitted flag at 256 resources and at 4,096 entries. Without the sort, the
order check failed.

While a client is attached and the switch is on, Orbit sends the pixels
through a resource queue beside the client's output queue. Once a frame is
queued for the client, its pending references that have not started become
the candidates; a frame built but never queued makes none. A resource starts
only while the queue has room: no transfer is in progress and its chunk
payload is below Bend's 1,048,576 bytes. When Bend decides a `Transfer` that
starts, Orbit copies the lowest-numbered candidate's pixels out of storage
once, queues its announcement, and queues its chunks of 262,144 bytes, the
last carrying the rest, while their payload stays within the bound; written
chunks make room for the rest. A candidate whose copy fails starts nothing;
its entries stay pending under the old number until a later frame gives the
resource a fresh one. The writer finishes the message it has started;
otherwise it writes the output queue first, so a frame waits at most for the
rest of one resource message. Resource messages never count against the
output bound and never make the client pressured. Once a resource's last
chunk is written, Bend publishes a frame at the next revision in which its
entries are ready. A frame extraction that finds a started resource gone
from its screen's storage marks it gone, and Orbit retires it with one
message once a frame from that extraction or later has been written and its
chunks are all queued. A resource counts toward the 1,024 announced and not
retired until its retirement message is written whole, so a slow client
cannot gather more. When Orbit sees the child exit, before Bend publishes
anything for it, the resource queue drops the copy and the messages it has
not started writing and starts nothing more; it finishes the one it is
writing, and Exited follows.

[src/resource.bend](../src/resource.bend) computes Bend's `Transfer` answer from
the plane Orbit reports; the unit tests below cover how the host computes
`idle`, `capped` and `due`.

The socket unit tests cover the queue:
- `a_frame_waits_only_for_the_started_resource_message`: a frame queued
  while a chunk is partly written follows that chunk and precedes the
  resource's other chunks;
- `resource_chunks_stay_within_the_lane_bound`: a 1,024,000-byte resource
  under a 600,000-byte bound never queues more chunk payload than the bound,
  arrives as one announcement and four chunks in order, and drops its copy
  once its last chunk is queued;
- `lane_room_retirements_and_stop`: a resource whose chunk fills the bound
  leaves no room for a start until that chunk is written; a queued
  retirement counts until it is written whole; stopping the queue at exit
  keeps only the partly written retirement and leaves no room;
- `resource_messages_never_pressure_the_client_and_end_before_exited`: a
  4 MiB resource that the client does not read leaves its output bound
  untouched and the client unpressured, and at exit the partly written chunk
  finishes, the rest is dropped, and Exited comes last.

The frame unit tests cover the records:
- `resources_are_ready_once_delivered_and_retire_after_a_written_frame`: an
  extracted frame that was not queued makes nothing startable; a queued one
  starts its image with a copy of its pixels; its entry turns ready only after
  the delivery; once the image and its pixels are deleted, the resource is
  due only after a frame from that extraction is written and its chunks are
  queued, and then retires;
- `retirements_count_toward_the_cap_until_written`: 1,024 resources whose
  retirements are queued but not written keep the plane capped and refuse a
  start, and one written retirement leaves room for one;
- `a_failed_copy_takes_a_fresh_number`: a candidate that the active screen's
  storage does not hold starts nothing, and the next frame numbers it afresh.

The real-PTY kitty-placements check runs the shipped Orbit. After a
client gives a 10x20-pixel cell, the child sends Yazi's stream for a 300x400
RGB image in Kitty chunks, then, in one synchronized update, its 3x2
placeholder cells and a file-medium image with its own placeholder cell.
The first frame carries the two expected pending entries for one resource
and blank placeholder cells, and nothing for the file-medium image. With the
file medium allowed, that image showed up as a third entry and the check
failed. The image then arrives as one announcement and two chunks in order,
of 262,144 and 97,856 bytes, holding its pixels. Without further output from
the child, a frame at a later revision shows both entries ready.

Eight more real-PTY checks prove the image lifecycle. Each runs Orbit with
the shipped switch and a child that plays prepared Kitty steps, each ending in a
synchronized update that names the terminal, under a client of 10x20-pixel
cells. A client holds a transfer of a 9,000,000-byte image by not reading,
which needs the kernel's default socket send buffer
(`net.core.wmem_default`, 212,992 bytes unless tuned) to stay well below
the image; the checks assert at most 2,000,000 bytes when they can read
it. Where a check must know that Orbit handled a step while its client is
not reading, a metadata observer hears the step's title, which Orbit
publishes with the frame. One ledger, [tests/real_pty/kitty.rs](../tests/real_pty/kitty.rs),
reads every frame and resource message and checks on each that:
- an announcement names a resource that a frame has referenced;
  announcements carry strictly increasing identities and each starts once,
  after the previous resource's last chunk;
- chunks come in order, each of 262,144 bytes but the last, and hold the
  announced length;
- a retirement names a resource whose chunks have all arrived, which the last
  frame does not reference;
- every frame carries graphics, and no entry references a retired resource,
  is ready before its resource's last chunk, or reuses a number that left the
  frames before its resource started.

Each check adds:
- kitty-replacement: new pixels under the same Kitty id are a new resource
  with a greater number, sent, and the old one retires. When the replacement
  comes while the client holds a 9,000,000-byte transfer, the frame naming
  the new resource pending arrives first, the transfer finishes with the old
  pixels, the old resource retires, and only then the new one is announced.
- kitty-erase: clearing the screen, and Yazi's hide (spaces, then
  `a=d,d=A`), remove the entries but keep the image stored, so printing the
  cells again shows the sent resource ready at once. `a=d,d=A` while the
  cells remain keeps the entries, since it deletes no virtual placement.
  `a=d,d=I` while the cells remain blanks them with no entry (ORB-C16's
  recorded gap), and the resource then retires. Nothing is sent twice.
- kitty-scroll: a new cell size gives entries of the new geometry, 36x24
  pixels for 12x24 cells, without sending again. Output that scrolls moves
  the entries up with their cells and drops them once off the viewport. A
  viewport scrolled into history shows them at their rows, and returning to
  the bottom drops them again.
- kitty-screens: on the alternate screen, the primary screen's image id
  shows nothing, and the alternate screen's own image is sent. Leaving and
  re-entering the alternate screen shows each screen's sent resource ready
  at once; nothing is sent again or retired.
- kitty-reattach: a client that leaves during a transfer, and one that
  leaves after both images arrived, are each followed by an attachment whose
  first frame lists every entry pending and which receives both images again
  from storage.
- kitty-pressure: while the client holds a 9,000,000-byte transfer, the
  child erases one waiting image's cells, deletes another image and shows a
  third. The frame showing the third pending arrives during the transfer.
  Afterwards only the third image is sent: neither the erased image nor the
  deleted one.
- kitty-exit: the child exits while the client holds a 9,000,000-byte
  transfer, and the client reads again once Orbit has reaped the child. It
  reads the chunk Orbit was writing whole, then Exited and the end of the
  stream; the transfer stays cut short and the waiting small image is never
  announced. The socket unit test
  `resource_messages_never_pressure_the_client_and_end_before_exited` covers
  which queued chunks are dropped.
- kitty-cap: 1,025 one-pixel images stay stored. Four frames of 256 send
  1,024 resources, then the 1,025th waits pending and nothing arrives for a
  second. Deleting image 1 retires its resource, and then the 1,025th is
  announced and turns ready.

Scratch mutations, each restored, failed these checks:
- an attachment keeping the previous attachment's resources: kitty-reattach
  (a first-frame entry ready before its chunks);
- extraction never marking a resource gone: kitty-replacement and
  kitty-erase (no retirement);
- a cap of 1,025: kitty-cap (an announcement while it waited);
- resources recorded against the other screen: kitty-screens (the primary
  image pending under a fresh number on return);
- exit dropping the partly written resource message: kitty-exit (a broken
  message);
- the writer emptying the resource queue before frames: kitty-pressure and
  kitty-replacement (the next resource announced before the frame that
  references it arrived).

## Resource plane law

Bend decides when a resource starts and when retirements are queued, with
the pure policy in [src/resource.bend](../src/resource.bend). The host
reports fact `Resources` whenever the attached client's resource plane
changed, with whether a resource was delivered, whether no transfer is in
progress, whether 1,024 resources are announced and not retired, and whether
a retirement is due ([HOST.md](HOST.md#decisions)). While the child runs,
Bend answers one `Transfer` that retires when one is due and starts when no
transfer is in progress and the cap leaves room. Once the stop begins, it
does neither. A delivered resource advances the revision as output does
and publishes as output does, so its frame waits for a synchronized update
to end. The lifecycle law covers that `Resources` never ends the
attachment, and the scrolling and selection law covers the delivered
resource's advance and its frame.

A sensitivity check made `step` answer `Resources` with `Detach` as well, and
the lifecycle law's proof for `Resources` failed on an attached session,
expecting the automaton's `Broken` where the state `step` reached is attached.
As with the other laws, the proof covers Bend's decisions, not the truth of
Rust's facts or their delivery.

## PTY output wake

The attached Venus loop waits on the client socket, PTY master, and listener.
Rust reports requests, PTY readiness, disconnects, and negotiated peers. Bend
chooses when to read the PTY and publish a canonical frame. The real-PTY
delayed-output check receives a frame while the client is idle, then sends an
enabled Focus event and three inputs on the same connection. The Focus event
produces no output. The first input produces output, the second produces none,
and the third is accepted before final output and Exited reach the half-closed
client. The request half-close check holds child output after enabled Focus and
Resize until the client closes its write side. An accepted PTY write or Resize
keeps that client attached for later child output; a full close detaches.
An attached client's complete requests queued before a full close are applied
even when a preceding reply detects the disconnect. The same request-half-close check sends
ReturnToLive followed by focus-out without waiting for replies, closes both
socket directions, and checks that the child receives CSI O only with focus
reporting enabled; another attachment then reaches the surviving session.
The socket unit test `failed_interactive_send_keeps_queued_input_before_full_close`
checks that a failed reply preserves an attached client's queued input;
`disconnect_before_attached_never_reads_pipelined_input` keeps clients that never
reached Attached outside that drain path.
The reconnect check proves the server survives a partial Hello, a close before
Attached, and a partial request. Three interactive clients then attach in
sequence; the check preserves the child PID and detached title, and confirms a
later full close frees a client that had half-closed after input.

While an interactive client is attached, Bend also accepts a later metadata
observer and chooses whether to admit that role or return canonical Busy to an
overlapping interactive client. Rust keeps one pending role negotiation
nonblocking and expires a silent or partial peer after Bend's one-second bound;
a peer still negotiating when the client detaches keeps negotiating.
The real-PTY late-observer check proves initial and changed title metadata,
live interactive input, Busy, and timeout without losing the child. It also
has an observer send Focus: the observer reads `Failure(Protocol)` and the end
of the stream, and a new observer is then admitted. Without the refusal, the
check failed.

Rust reads the title and working directory through one fallback: when
either is not valid UTF-8, frames and the observer's
metadata carry it empty, and so does the ProgramStatus reply for the title,
so the terminal keeps running.
The late-observer check sets a title of 1023 ASCII bytes and `é`, which
libghostty's 1024-byte cut splits, then a non-UTF-8 OSC 7 directory beside a
new title; the client and the observer read each as empty and the child
goes on. Without the fallback, the title step ended the terminal; with it for
the title only, the directory step did.

A hyperlink URI is no link when it is not valid UTF-8, which libghostty
stores unchecked from OSC 8: the cell keeps its text in frames and previews,
and the terminal keeps running. The late-observer check prints such a link and
reads its text without it in the client's frame, and
`vertical_preview_reads_history_nearest_first` reads the same in a preview
row. Without the fallback, the late-observer step ended the terminal.

A frame budgets every cell's first codepoint, then keeps full cell text and
then links in reading order while they fit its 4 MiB budget. From the first
cell whose text does not fit, cells keep only their first codepoint; from the
first link that does not fit, cells have no link; the terminal keeps running.
Each linked cell carries its URI, so one long link over much of the screen
is enough to pass the budget.
`hyperlinks_over_the_frame_budget_keep_the_frame` reads a 100x24 frame with
one 2,000-byte link over 2399 cells and gets every cell's text and a
reading-order prefix of the links, one link short of failing to encode. Without the budget order, the frame failed and the
terminal ended. Libghostty keeps up to 64 extra codepoints a cell, so a
screen of about 19k cells with 64 combining marks each passes the budget on
text alone. `cell_text_over_the_frame_budget_keeps_first_codepoints` reads
such a 10x5 screen against a small budget and gets full text in the first
cells, the first codepoint in the rest, and no link even on the first cell.
Before, such text failed the frame and ended the terminal. A vertical
preview's rows stay within the same budget in the same way, in their
nearest-first reading order, and a preview reads a link only while the links
read so far fit. A preview carries no frame header, so its rows alone use the
whole budget. The same test scrolls its 24 linked rows into history and
previews them: all 24 rows, every cell's text and a prefix of the links,
encoded within the budget and one link short of failing to encode. Before, the preview left out every row past the
budget.

While detached and awaiting a connection, Bend waits on the listener, the PTY
and the synchronized-output timer. It keeps reading PTY output, sends a
metadata observer each change, and, when the direct child exits, reaps it before
closing the listener and removing its socket pathname. The real-PTY check
covers exit before the first attachment, and after a client disconnects. During the first Hello, Bend also waits on the peer, the
PTY and the synchronized-output timer, and keeps the observer current. A peer
that sends no role within Bend's one-second bound is closed unanswered, as
while attached, and the next connection then negotiates. A connection that
arrives meanwhile hears Busy at once and is closed. If
the child exits while the peer is silent, Bend closes that
unnegotiated socket, reaps the child, and removes the listener pathname. The
same check holds a silent accepted peer connected through child exit and
verifies it receives no exit event. The real-PTY silent-peer check connects a
peer that never sends a role, before the first attachment and again while a
client is attached: a connection behind it reads Busy and the end of the
stream, the silent peer is closed once the bound passes, and a client then
attaches to the same child. Without the Busy answer, the check failed.

A peer's first role message decides what it is, so a metadata observer may also
connect while no interactive client is attached. Bend admits it to a free
observer slot or returns Busy, and keeps waiting detached. The real-PTY
detached-observer check admits an observer before any attachment and turns away
a second. The observer receives changed titles before the first client
attaches and after it leaves, and receives a title held by a synchronized
update once the watchdog ends it. A second client then attaches to the same
child.

## Synchronized output

While libghostty reports DEC 2026 synchronized output, Bend holds attached
frames, the initial attach frame, and observer metadata. Rust reports the mode
and arms a one-shot timer with Bend's one-second bound the first time Bend sees
the mode set. When the update ends, Bend publishes one complete frame. If the
timer expires first, Bend clears the mode through Rust and publishes the
current frame; child exit does the same before `Exited`. While detached, the
same timer ends an update that holds observer metadata. The real-PTY
synchronized-output check splits one update across reads, accepts input while
it is held, and covers the watchdog and exit release with one interactive
client and one metadata observer.

A client that attaches while an update is held receives its first frame only
when the update ends (ORB-C4). The real-PTY held-attach check attaches during
a held update and receives nothing until the child releases it, then a first
frame with the title the update set; it attaches during one that is never
released, checks that the attachment stays quiet for 0.3 seconds, then
receives the first frame from the watchdog within two seconds of observing the
child's mark. It then detaches from a rich alternate screen (styles, a
hyperlink, wide, combining and emoji graphemes, a moved cursor), and a new
client's first frame equals the last one exactly. After a full reset, it
receives the emoji modifier, flag and ZWJ sequences as one wide cell each.
Not reporting the held update to Bend made it fail, and so did a three-second
watchdog.

## Revisions

Bend keeps the presentation revision, a 64-bit counter held as two U32
halves in [src/revision.bend](../src/revision.bend), since Bend has no U64. It
advances the revision once for each change of presented state
(ORB-C4): a PTY turn that feeds output to the terminal, a resize, a
viewport move, an applied host selection phase or tick, a Cancel, and a
cleared selection. Each decision that publishes names its revision, which
Rust stamps on the frame, outcome or metadata, and Bend compares the revision
a request names with its own. A
synchronized update advances it once, at its first turn, so the frame that
ends the update carries that revision. Publishing advances nothing: an
attachment's first frame, a frame the watchdog releases and any other frame
of unchanged state carry the current revision. Output while no client is
attached still advances it, and a metadata observer hears it. The real-PTY
three-attach check reattaches after the last frame with no output between,
receives that frame again, revision included, and then a later revision for
the child's next output.

[LAWS.bend](../LAWS.bend) states, and [PROOF.bend](../PROOF.bend) proves, that the
next revision is always ahead of the current one, except after the last,
where the counter wraps to 0 after 2^64 changes, which no session reaches. Two
sensitivity checks, one that dropped the carry into the high half and one that
compared the low halves before the high ones, made the proof fail. The
scrolling and selection law below covers where `step` advances it, except
which clears do, and the real-PTY checks named in each section cover the
frames that carry it.

## History

libghostty keeps primary history under a 16 MiB byte budget, and each
frame's scroll position comes from libghostty's scrollbar. The
real-PTY history check prints 20,000 lines and reads the same history rows,
at the live position, from a reconnected client. The host unit test
`scroll_position_follows_reflow_eviction_and_clears` follows the frame's
position through output below a held viewport, which keeps its rows, the
alternate screen and back, a reflow to fewer columns, eviction under a small
byte budget with the viewport held at the oldest row, `CSI 3 J` and reset
(ORB-C8); counting `rows_from_live` from the top instead made it fail.

The host schedules libghostty's lossless compression of cold history 250 ms
after observing history activity or access. Further output and ordinary frames
do not postpone a scheduled pass, so periodic redraws leave cold history
compressible. Ready input, output and ordinary timers take precedence. Each
idle turn performs at most one incremental step, with 10 ms between
continuations; a completed pass sleeps until activity returns. History reads
and previews rearm the delay even when restoring pages does not change
libghostty's activity token. Input, scroll, selection and resize also rearm it.
The library keeps visible and active pages resident and retains the same
logical history budget. Unsupported compression disables this maintenance;
an API error disables it with a diagnostic. The unit test
`compression_unsupported_and_api_errors_disable_maintenance` checks both
returned results disarm maintenance while the terminal remains usable. This
does not cover a libghostty decode failure while restoring a page: the pinned
PageList's `Node.restore` panics on that failure and the host aborts.
The fixed delays are internal performance budgets (`eon-ypy0a.1`).
`cold_history_recompresses_only_after_the_idle_deadline` checks scheduling,
completion, history-read recompression and resize.
`compressed_history_evicts_oldest_lines_under_the_byte_budget` compresses
history, writes beyond the unchanged 16 MiB budget, and checks the exact
surviving lines after eviction and recompression.
`compression_preserves_rich_history_selection_and_images` checks exact rich
rows, Unicode graphemes, tracked selection, Kitty pixels and history text
through compression, reads and reflow on Linux. Darwin savings remain unproved.
The real-PTY `history-text` check also observes the host's anonymous resident
memory fall by more than 4 MiB after 10,000 lines, after a history read restores
the pages, during an attached alternate-screen spinner redrawing every 100 ms,
and after 10,000 further lines go idle; all 20,000 lines remain exact. Its
post-idle input echoes must each complete within a 100 ms regression bound.

Rows read directly from libghostty's screen, as previews and history reads
do, equal the canonical frame's rows (ORB-C6). The host unit test
`direct_rows_match_rich_canonical_frame_rows` writes protected, styled,
hyperlinked text with wide, combining and spacer-head cells that wraps, and
compares every frame row with its direct read, before and after a resize to
fewer columns reflows it; reading the direct row one line off made it fail.

## Clipboard writes

While an interactive client is attached, Bend has Rust capture the
terminal's clipboard writes from each PTY turn
(ORB-C11): one
nonempty UTF-8 `text/plain` text without NUL, at most 1 MiB, for the
standard, selection or primary clipboard. Clears, other representations and
writes while detached are refused, and nothing is retained for a later turn.
Bend sends the turn's writes in order before its frame, even while a
synchronized update holds the frame, and no later frame replaces them in the
client's queue. A turn with more than 64 writes or 1 MiB of text ends the
attachment without sending any; a write the client's queue cannot take ends
it as other output pressure does (ORB-C7).

The real-PTY clipboard check drops a write made before the first attachment
and a clear, receives a standard and a primary write before the frame of
their read, receives a selection write while a synchronized update holds its
frame, and ends the attachment on a read with 300 writes; a new client then
attaches to the same child and receives none of them. A sensitivity check
that sent the writes after the frame made it fail, and so did one in which
Bend never turned capture on at attachment.

The real-PTY clipboard-pressure check attaches a client that stops reading
after its first frame, while the child sends 40 writes of 512 KiB, one at a
time, paced by a metadata observer. The writes fill the client's queue, which
ends the attachment after fewer than 40 whole writes; a new client then hears
none of them. Ignoring the queue's bound made it fail, and so did keeping
each turn's writes for later turns. Letting only ordered messages past the
bound did not: the frame queued behind them still overflowed it.

## Program status

Rust keeps one record per id for the OSC 7501 program status reports the
terminal accepts (ORB-C15), with libghostty's rules. A pair with no `=`, an
unknown key or, except in an id, a value byte outside the spec's set is skipped,
and the last remaining value of a key counts. Spaces around keys and values are
ignored. A sequence over 4096 bytes with ST or 4095 with BEL (raw control bytes
inside it do not count), a key or value over its limit before decoding, even a
skipped or replaced one, any invalid id, a missing or unknown state, or a title
or message that counts but does not decode to UTF-8 text within its limit and
without control characters discards a report. In a report that still applies,
text sent only in a skipped pair leaves the record without that text. An unknown
kind or out-of-range progress reads as absent. A report replaces its record; a
clear removes the id and every record beneath it, and a clear without an id, or
RIS, removes them all. A report without an id is about the root record, while an
explicitly empty id is invalid. Past 256 records, a new one evicts the record
updated longest ago. Each record keeps the update sequence and time of its last
report and of its last state change, which a same-state report keeps, and the
state before that change; the terminal's update sequence advances on each report
and clear, and on each drop that removes a record. Titles and messages lose
Unicode format characters, such as bidi overrides and zero-width spaces, and a
record without an app shows its nearest ancestor's.
[`drops_apply_in_stream_order`](../src/status.rs),
`records_keep_neutral_facts`, `clears_remove_subtrees_and_reset_removes_all`,
`apps_inherit_and_text_is_disarmed`,
`eviction_keeps_the_most_recently_updated` and
`libghostty_enforces_the_report_rules` feed real libghostty terminals.

Each PTY turn's fact `Output` carries the foreground group sampled before its
first read and whether its output carried a primary prompt start; a different
sample before a later read ends the turn. Bend answers with `StatusLifetime`
first. A prompt mark drops the `working` and `blocked` records that exist at
that point in the stream. On a terminal that has never sent a prompt mark, a
sample that finds the child's own group after one that found another drops
them before the turn's output, once per return; a sample that finds no group
keeps the last one. The multi-turn law `status_prompt_marks_end_foreground_drops`
states this across arbitrary turn sequences
([src/status.bend](../src/status.bend)), and `drops_apply_in_stream_order`
checks that the host applies the drops in stream order; applying the
foreground drop after the turn's output made it fail, and so did dropping at
the end of a marked turn instead of at its mark.
[`the_worker_leads_each_output_with_its_status_lifetime`](../src/host.rs)
sends `Output` facts to the built worker and checks the `StatusLifetime`
that leads each answer as the tracker moves; passing no marks in `step`,
and keeping the starting tracker, each made it fail.
`a_pty_childs_reports_reach_the_records` runs a shell with job control in a
real PTY: its reports and prompt mark reach the records through `Orbit`'s
callbacks, and the samples find the shell's group, then a foreground job's,
then the shell's again. Sensitivity checks broke the policy in a scratch copy
and made the proof fail: ignoring the latch, dropping at every sample that
finds the child, forgetting the last sample when none is found, never setting
the latch, and resetting the latch when another group leads.

A ProgramStatus request's fact carries a foreground sample like a turn's,
without prompt marks, so a return to the child's group drops the `working`
and `blocked` records before the answer.
`the_worker_leads_each_output_with_its_status_lifetime` sends the built
worker a request that finds the child's group after a turn that found
another, and sees the drop lead the worker's decisions for it; removing the
request's case from `lifetime_of` made it fail. The answer holds as many
records as fit in one 4 KiB message: first `blocked`, `error` and `done`,
then the rest, each group most recent change first, with `title` and `msg`
cut to 96 and 256 bytes at UTF-8 boundaries; `omitted` holds the creation
sequence of each of the rest, in the same order, and room for them is set
aside first. `replies_fill_by_group_then_most_recent_change` checks the
order, the cuts and the omitted creation sequences, and reversing the groups
made it fail; `records_keep_neutral_facts` checks that a record keeps its
creation sequence through a state change and gets a new one after a clear.
The protocol test `program_status_replies_keep_their_bounds` shows that
six records at their bounds fit beside eight omitted creation sequences,
and seven do not, with the maximum process census. Three fit beside 253
creation sequences and a fourth does not, each beside a 64-byte terminal title.

The reply also carries the terminal title, the window title that ORBS
metadata publishes, without control or invisible format characters and cut
to 64 bytes at a UTF-8 boundary; its bytes come out of the records' room.
`replies_carry_the_sanitized_terminal_title` sets the title with OSC 0 and
OSC 2 on a real libghostty terminal and checks the cleaning and the cut, and
that twenty records with 252-byte messages fit thirteen beside an empty title
and twelve beside a 64-byte one. Leaving the title out of the fill made it
fail, and so did keeping the invisible characters.

While the terminal holds a record, the reply also counts the terminal's
background processes, sampled as the host builds it: the processes below the
PTY child that descend, by parent process, from a member of the PTY's
foreground process group, are outside that group, are neither stopped nor
zombies (Linux states `T`, `t`, `Z` and `X`; macOS `SSTOP` and `SZOMB`) and
started at least 1 s before the request. With no record, or once the child is
reaped, the count is 0 and nothing is walked. The walk follows parent links
from the child down, through `/proc/<pid>/task/<tid>/children` and
`/proc/<pid>/stat` on Linux (start times against `CLOCK_BOOTTIME`) and
`proc_listchildpids` and `proc_pidinfo` on macOS (start times against the
wall clock), and skips a process whose parent no longer matches, so a reused
pid is not followed. It counts at most 255, and a walk that reaches 512
processes or 255 counted ones reports 255; it lists no more children than
that bound leaves room for. On Linux it reads one children list per thread
of each walked process, so a sample costs walked processes times their
threads in file reads, on the host loop. It reads the stat fields after the
process name as bytes, since a name the kernel cut mid-character is not
UTF-8. ORB-C14's native proof at `0e47d26` ran the macOS walk through
`orbit-program-status` on Apple Silicon; the identities below and the
foreground postdate it. Management v8 also carries up to 16 counted
PID/start identities, their completeness flag, and the optional foreground
group leader identity. Missing identities, a seventeenth identity or either
walk/count bound makes the list incomplete; it never changes the raw count.
The identities have no agent/helper meaning in Orbit. Metadata shares the
4 KiB bound: `program_status_replies_keep_their_bounds` checks six full
records beside eight omitted sequences (3747 bytes) and three beside 253
(4015 bytes) with the maximum 207-byte census envelope.

Every reply also carries the terminal's foreground, sampled with `tcgetpgrp`
on the PTY as the host builds it, records or not: `child` when the PTY's
foreground process group is the child's own, `other` when it is another
group, and `unknown` when there is none or the sample fails. It takes one
byte after the process census (the foreground tag dates to management v5).
`program_status_carries_the_foreground` pins each value's byte, round-trips
it and refuses any other tag. Orbit gives the foreground no status meaning.

The real-PTY program-status check reads the records through a
`--management-v11` lease:

- One write carrying `working`, `blocked` and `done` reports, a prompt mark
  and a `working` report leaves the `done` record and the last report. The
  reply before it carries an empty terminal title, and the reply after it the
  title the child set with OSC 0 in the same write. A later write sets a
  title of 1023 ASCII bytes and `é`, which libghostty's 1024-byte cut leaves
  invalid UTF-8, and the next reply carries an empty title and the run goes
  on.
- A Bash with job control starts a job of its own, then a foreground job.
  The foreground job starts a process in its group, then, with job control,
  one in its own group that stops itself and one in its own group that, on
  Linux, renames itself to bytes that are not UTF-8. After that one has run for
  1.1 s and the stopped one is stopped, a reply before any report counts 0.
  The job then starts a second process in its own group and reports `done`:
  the reply counts 1 while the second is under 1 s old (checked only when
  the reply came that soon; otherwise the check says so), then 2, and still
  2 a moment later, so the shell's own job, the in-group process and the
  stopped one never count. Once both exit it counts 0.
- A foreground job starts, with job control, two processes in their own
  groups, the second with a child in its group, reports `done` and execs
  `cat`, which never waits on them. Once `cat` runs, the first exits and
  stays a zombie; after the second and its child have run for 1.1 s the
  reply counts 2, so the zombie neither counts nor hides its live sibling or
  the sibling's child, and once those exit too it counts 0. The check is
  built for Linux and macOS and passed natively on Apple Silicon in ORB-C14's
  proof at `0e47d26`. On macOS, XNU's source
  (xnu-12377.1.9, read on `eon-mac-launch-kz4p.2`) has `proc_pidinfo` with a
  zero argument, as the walk calls it, return no record for a zombie, so the
  walk skips it, and has `proc_listchildpids` list a zombie after its live
  siblings, so the walk meets it with the sibling's child still to walk. On
  Linux, counting state `Z` as running made the check fail with 3. With
  zombies skipped the way the macOS walk does, it passed; ending the walk's
  loop over a parent's children at the skipped zombie made it fail with 0;
  and with each list reversed so the zombie comes last, ending the whole walk
  there made it fail with 1.
- In a Bash with job control and no prompt marks, a request while a job leads
  keeps a `working` record and reads the foreground `other`; the request
  after the job returns drops it, advances the update sequence by one and
  reads `child`; a report after the return survives the next request.
- The [detached real-PTY step](../tests/real_pty/program_status.rs) waits for
  a terminal reply before asking ProgramStatus. The foreground job's
  `blocked` record drops, its `done` record survives, and the shell's new
  `working` record survives. The [host test](../src/host.rs) schedules the
  return between two available reads and checks that the second read starts
  a new turn.
- With the child flooding the PTY, 200 requests are each answered within the
  worker-stall bound of two seconds; the check prints their distribution.
  On 2026-10-22, on the x86_64 Linux development machine at a load average
  near 1, with the child running `yes`, the answers took a median of 0.15 ms,
  a 99th percentile of 1.1 ms and at most 1.7 ms, far inside the 250 ms
  target. A request is answered between turns, after at most one detached
  turn of 64 reads, and needs one exchange with the worker.

The real-PTY terminal-replies check has the child send the support probe and
then a device attributes query before any client attaches: the probe's answer,
naming the accepted states and kinds, arrives before the device attributes
reply.

Inside an isolated Orbit on 2026-10-21, Claude Code 2.1.303 sent the probe
and then a device attributes query, received the probe's answer first, and
reported `idle` before its first prompt, then `working` and `done`, each with
`app=claude-code` and ended by BEL; it sent no `idle` after `done`. Codex
0.163.0 sent no probe and reported `idle`, `working` and `idle` with
`app=codex`, ended by ST, and never `done`. `real_agent_reports_keep_their_records`
feeds those reports.

## Vertical preview

An attached client can ask for a read-only `PreviewVertical` from a frame
revision it has presented. Rust reports facts: the revision the request
names, whether mouse tracking or alternate-screen mode 1007 routes the wheel
to the terminal, and whether a synchronized update is open. Bend compares the
revision with authority and passes the facts, with its own slot, to the pure
policy in
[src/vertical.bend](../src/vertical.bend), in this order: a
future revision fails, a terminal-routed request is answered at once, and
otherwise one preview may wait while an update is held. Bend rejects a second
non-terminal-routed request that reaches its occupied slot. The host's earlier
hold behind a protected answer is separate. A preview replaced in that hold
gets `Failure(PreviewSuperseded)`, which Venus consumes without resetting
the gesture or displaying a notice. Bend
asks the same policy after every published frame, which resolves the waiting
preview with routing evaluated again. Bend's session holds the waiting
preview and its direction, and Rust carries out each answer from the decision
that names it. The answer names the current revision and carries up
to one viewport of canonical history rows, nearest first, read by the frame
extractor from libghostty. A preview sends no PTY input or frame and does not
move the viewport.

## Authoritative scroll

An attached client can commit a signed `ScrollVertical` of -1,024 to 1,024 rows
from a presented revision; the decoder refuses any other distance. The commit
takes the preview's path: Rust reports the same facts and the same proved
policy answers it, so a future revision fails, a terminal-owned wheel gets
`TerminalOwned` at once without moving anything, and one request, preview or
scroll, may wait while an update is held. A lagging revision resolves against
current authority. Before the viewport moves, Rust checks that the client's
queue can take an outcome of any size; if not, Bend answers `Failure(Terminal)`
and the client stays attached. Otherwise libghostty
moves the viewport, clamped at the history edges, authority advances once, and
one `ScrollOutcome` carries the requested and applied rows, the frame, and the
next window in the scroll's direction. No PTY input is sent, and a host
selection is cleared, as for every viewport move. A viewport scroll outcome
uses the frame coalescing and byte-cap rules and stays ordered once queued.

The real-PTY scroll check covers an upward commit and a lagging downward one,
both history edges, a future revision, deferral during synchronized output with
a refused second request, the terminal-owned answer, and a commit that fails
under output pressure without moving the viewport. The child confirms that the
first input it reads is the final paste.

## Return to live

An attached client's `ReturnToLive` takes the scroll's path to the same proved
policy, with no revision to check. The alternate screen, and mouse tracking or
mode 1007 routing the wheel, own scrolling, so Bend answers
`Failure(InvalidInput)` at once and nothing moves; otherwise one return may
wait while an update is held, and a second request fails. Before the viewport
moves, Rust checks that the client's queue can take a frame of any size; if
not, Bend answers `Failure(Terminal)` and the client stays attached. Otherwise
libghostty moves the viewport to the bottom from any depth, beyond the 1,024
rows one scroll may move, authority advances once, and one canonical frame
with `rows_from_live` zero is published. No PTY input is sent.

The real-PTY return-to-live check reaches more than 1,024 rows from live with
two scroll commits and returns in one frame. It covers deferral during
synchronized output with a refused second request, refusal under mouse tracking
and on the alternate screen without moving the viewport, and a client that
stops reading until its queue lacks room for a frame: that return fails with
`Failure(Terminal)`, as does a host selection press behind it; a later update
finds no sequence, a later scroll shows the viewport did not move, and the
client then returns to live. Admitting the press without room made it fail.
The child confirms that the first input it reads is a focus report sent after
every return.

A key or paste that writes PTY bytes also returns a scrolled-back primary
viewport to live output: Rust reports it as a key and whether the viewport is
above live, and Bend answers Accepted, moves the viewport, clearing any host
selection, and publishes the frame, which waits like any other while an
update is held. Other input, such as a focus report, and a key or paste that
writes nothing leave the viewport where it is. An empty paste writes nothing
unbracketed; bracketed, it writes the empty brackets and returns. Management
lease input never moves the viewport, as the real-PTY lease-input check
finds ([Lease input](#lease-input)). The host unit test
`paste_and_keys_that_write_return_to_live` checks which input reports a key.
The real-PTY key-live check scrolls up, sends a key release that leaves the
viewport in history, then a paste that brings it back, scrolls up again, and
sends a key press that brings it back; the child confirms the paste arrived
bracketed. Reporting a paste as other input made both fail.

A key release keeps its text only when the encoder knows the key's unshifted
codepoint, so a Kitty-mode release of an unidentified key writes nothing
rather than falling back to its text (ORB-C5). The host unit test
`kitty_release_never_falls_back_to_text` encodes a space release and an
unidentified release carrying `!`; keeping the text on every release made it
fail.

## Mouse and wheel

Rust encodes mouse input with libghostty's mouse encoder from the terminal's
modes and the client's surface size, and queues it
for the PTY like other input (ORB-C5); while the child tracks no mouse the
encoder writes nothing and Bend answers Accepted. A physical vertical wheel is
Bend's to decide (ORB-C8). While mouse tracking, or mode 1007 on the alternate
screen, owns it, the wheel reaches the child as its mouse event or as an arrow
key and Bend answers `WheelOutcome::TerminalRouted`. Otherwise Bend moves the
viewport one row, clamped at the history edges, and authority advances once
with the frame in `WheelOutcome::Viewport`, which the client's queue treats as
a frame. Unlike a vertical request, a wheel is never deferred: during
synchronized output, or when the client's queue has no room for a frame, it
fails with `Failure(Terminal)` and nothing moves. Rust reports whether the
routed input encodes to nothing, which fails with `Failure(InvalidInput)`, and
whether the client's queue or the PTY input queue could take it; a full PTY
queue ends the attachment, as for other input.

The real-PTY mouse check sends an untracked click, which the child never reads,
moves the viewport up, down and against live output one row at a time, and
fails a wheel during synchronized output without moving the viewport. Under SGR
mouse tracking the child reads a press, a release and the wheel, while motion
with no button writes nothing; on the alternate screen with mode 1007 it reads
the wheel as an arrow key.

## Vertical request laws

[LAWS.bend](../LAWS.bend) keeps one standalone law over `Vertical.answer`, and
[PROOF.bend](../PROOF.bend) proves it: no published frame resolves a request
while a synchronized update is held (`vertical_nothing_resolves_while_held`).
Because `Session.publish` suppresses held publication and `Session.resolution`
always passes `False{}` for `held`, this standalone law pins the held branch of
`Vertical.publish` directly; `orbit-laws-sensitivity` mutates that branch
(`vertical-resolves-held`) and confirms the proof fails.

All session-level vertical request invariants — future rejection, immediate
routed reply, busy rejection while occupied, silent deferral while held, and
resolution on the first frame after release — are proved directly over
`Session.step` by `requests_and_view_follow_their_contracts`
([Requests and view law](#requests-and-view-law)). The answer type has no
PTY-input constructor, so no answer sends input; only a committed scroll or a
return to live, which Rust carries out, moves the viewport, and Bend advances
the revision once for it. The proofs cover Bend's decisions, not the truth of
Rust's facts or delivery.

## Role admission

Rust reads each peer's first message and reports it as `Hello`,
`ObserveMetadata`, a refused message, or an unsupported version; it no longer
compares a role against an expected one. A peer that goes before its first
message, outlives the peer bound, or fails while a client is attached is
reported as an unsupported version, so Bend drops it too. Every admission decision goes to the
pure policy in [src/admission.bend](../src/admission.bend), for ORB-C3's one
interactive client and one metadata observer: a role is admitted while its slot
is free and gets Busy otherwise, a role repeated by the attached client ends
that attachment with `Failure(Protocol)`, a malformed first message gets
`Failure(Protocol)`, an unsupported version gets nothing, and a connection
that arrives while another peer negotiates is turned away with Busy, which
Rust writes without waiting before it shuts its write side. Rust holds the
last turned-away connection until the client hangs up, for at most the finish
bound, and a later turn-away closes it, so the client can still read Orbit's
process ID, which macOS reports only while connected; the unit test
`a_turned_away_client_reads_orbits_identity_until_it_hangs_up_or_the_bound`
checks the Busy, end of file, readable identity, hang-up and bound, and each
fails when its part is removed. An observer may
send nothing: once a whole header arrives from it
Rust reports a message, and Bend answers `Failure(Protocol)` "metadata
observers cannot send messages", or the decoder's detail for a malformed
header, and frees the observer slot; Rust closes the observer once the failure
is written, within the finish bound. A header of another ORBS version drops
the observer silently. The Venus loop
asks the policy at each decision point, where its position gives the
interactive slot and Bend's observer handle the observer slot, and carries out
the answer. Rust still records the role Bend admitted, because frames and
metadata use different output mechanisms.

[LAWS.bend](../LAWS.bend) states, and [PROOF.bend](../PROOF.bend) proves, that over
any list of first messages and repeated roles, from any slots, the
answers satisfy an audit kept apart from the policy: a role is admitted only
into a free slot, Busy is answered only when the asked slot is taken, a valid
request on a free slot is never turned away, a reject only ends an attached
client, a bad first message is refused or dropped, and a connection that
arrives during another's negotiation is turned away without changing either
slot, and only an observer is expelled for a message, which frees its slot.
Three sensitivity checks, one that admitted a second interactive client, one
that answered a crowded connection as the negotiating peer's Busy, and one
that kept an observer that sent a message, made the proof fail. As with the vertical
laws, the proof covers Bend's decisions, not Rust's decoding or delivery;
departures never reach the policy, as Bend's position already reflects them.

### Interactive admission

In a run with management, Rust reports a `Hello` as `Stranger` unless the
management connection holds the lease and a name, and the peer's process ID
from the socket's credentials and that process's start identity, read at the
`Hello`, equal the name ([HOST.md](HOST.md#decisions)). The lease holder sets
the name with `AttachAllow`, which replaces any earlier one, and the name ends
with the lease. Bend answers a stranger Busy and changes neither slot
([src/admission.bend](../src/admission.bend)), so the named process can still
attach. A run without management admits the first peer. The admission audit in
[LAWS.bend](../LAWS.bend) (`admission_answers_are_accounted` and
`lifecycle_follows_its_contracts`) proves the Busy answer from any slots while
keeping both slots; a sensitivity check that admitted a stranger
into a free slot failed both laws, one
that let a stranger take the slot failed the audit, and one in `step` that
heard a stranger as a `Hello` failed the lifecycle law.

The real-PTY attach-allow check reproduces eon-ahzkt's probe: a peer sends
`Hello` and, once attached, pastes a word and presses Enter for a child that
logs each line. Without management the first peer attaches and its word arrives.
In a managed run the peer is Busy and closed before any lease, under a lease
that named no process, with this process's ID and another start identity named,
with another process named, with no lease after the naming one ended, and under
a new lease; then the named process attaches and its words arrive, and renaming
leaves its attachment working. The child's log ends holding only the named
client's words. On the edge tree before management v4, the first managed probe
attached and its word reached the shell. Sensitivity checks that never reported
a stranger, that ignored the start identity, and that admitted any peer while a
connection named nobody each made the check fail at that case.

## Lifecycle law

The laws above prove the pure policies; this one proves the whole `step` of
[src/session.bend](../src/session.bend), which composes them with the session's
state. [LAWS.bend](../LAWS.bend) states an automaton for the lifecycle
obligations of ORB-C1, C3, C7, C11, C12, C15 and C16 that Bend decides, written
from the contracts and kept apart from the policy. It reads the lifecycle
decisions among `step`'s answers: admissions, Busy and refusals, observer drops,
clipboard `Capture`, `StatusLifetime`, resource `Transfer`, the end of an
attachment (`Detach` or `Dismiss`), `Reap`, `ManageStop` and `Finish` (including
its `explicit` bit). The law says that over any list of facts with their flags,
from any session state, `step`'s decisions never break the automaton and each
in-order step's resulting session phase (`phase(after(step))`, tracking
`written` while live and `explicit` while stopping) agrees with the automaton's
phase (`align_phase`):

- Peers are admitted as the admission audit in [LAWS.bend](../LAWS.bend)
  requires: one interactive client and one observer, Busy only for a taken slot
  or a stranger ([Interactive admission](#interactive-admission)), `Attach`
  enables clipboard capture (`Capture{True}`), a repeated role disables capture
  and ends the attachment, and an observer that speaks is expelled.
- Every detach or dismiss disables clipboard capture first (`Capture{False}`).
  `Closed{True}`, `Closed{False}` before accepted input or resize
  (`written=False`), `Pressured`, `Refused`, `Applied{EffectFull}`,
  routed `Wheel{WheelInputPtyFull}`, and attached `Output` with
  `clipboard_overflow` must end the attachment; `Closed{False}` after writes
  (`written=True`), non-overflowing client facts, and non-`Stop` management
  events (including lease loss `Gone`, `Bad`, and `Allow`) keep it live;
  the law lets an attached `Selection` end it (`Capture{False}`, then the
  detach). Policy ends it only on terminal-routed PTY overflow; the view law
  checks the route and does not read `pty_full`.
- `Output` and `ProgramStatus` answers carry `StatusLifetime` (ORB-C15). The
  built-worker test `the_worker_leads_each_output_with_its_status_lifetime`
  ([src/host.rs](../src/host.rs)) checks that it leads and its exact
  `(edge, marks)`; `status_prompt_marks_end_foreground_drops` checks `edge`.
- `Resources` emits `Transfer` and never ends the attachment (ORB-C16): live
  with `delivered=False` checks `Resource.answer`'s exact budget
  (`start = idle && !capped`, `retire = due`), live with `delivered=True` checks
  `Transfer` presence, and `Stopping` requires `Transfer{False, False}` on both
  `delivered` values. Nothing a client does stops the session, and a closed PTY
  alone does not either (ORB-C1).
- A stop begins only from `ChildExited` (`Stopping{False}`, asking for `Reap`)
  or a leased management `Stop` (`Stopping{True}`). Once stopping, `NotReaped`
  asks for another `Reap`, `Reaped` finishes with `(status, explicit)`, and
  `ExitedBeforeStop` always finishes with `(status, False)` (ORB-C12).

The automaton assumes the host's fact order, which
[HOST.md](HOST.md) states; after a fact out of that order it
checks nothing more. [PROOF.bend](../PROOF.bend) proves the law by induction
over the facts, and [proof/step.bend](../proof/step.bend) shows for each fact
that the automaton's next phase is the phase of the state `step` reaches.
`step-proof lifecycle` ([tools/step-proof.rs](../tools/step-proof.rs), whose
header says how to build and run it) generates that file. Bend reduces a call
only once the values it matches on are constructors, so each lemma splits
cases until every leaf computes; the tool finds those splits by asking Bend
which variable a failing leaf waits on. Rerun it after changing `step` or the
automaton.

`orbit-laws-sensitivity` ([nix/orbit-laws-sensitivity.rs](../../nix/orbit-laws-sensitivity.rs))
breaks `step`, `admission`, `lifecycle`, and `resource` across 17 lifecycle
mutations (`admission-busy-when-free`, `lifecycle-detach-sticks`,
`session-pty-closed-stops`, `finish-explicit-always-false`,
`exited-before-stop-keeps-explicit`, `attach-drops-capture`,
`detach-drops-capture`, `begun-drops-status-lifetime`,
`resources-drops-transfer`, `resources-transfer-poststop-true`,
`resources-transfer-live-budget`, `pressured-no-detach`, `refused-no-detach`,
`closed-half-unwritten-no-detach`, `closed-half-written-falsely-detaches`,
`stranger-admitted-in-session`, and `lease-loss-detaches-client`) and confirms
each fails `PROOF.bend`. As with the other laws, the proof covers Bend's
decisions, not the truth of Rust's facts or their delivery.

## Selection and copy

An attached client's left-pointer sequence (`Selection` Begin, Update and
Finish) takes one route from its press to its finish or cancel, which Bend
chooses with the pure policy in [src/selection.bend](../src/selection.bend)
(ORB-C9): host selection when the terminal does not track
the mouse or Shift is held, and the terminal otherwise. A press from a future
revision, a press during a sequence, and an update or finish without one fail
with `Failure(InvalidInput)`. On the host route Rust resolves each position
through libghostty's tracked gesture APIs, after Bend checks that the position
lies in the viewport and that the client's queue has room, drops unstarted
frames from earlier phases, and publishes the selected presentation; the finish
names the revision of its frame in `SelectionFinished`, freezes the selected
plain text, at most 1 MiB, and returns it as `CopiedText` for the selection
clipboard. `Copy` returns the same text for the standard clipboard, and fails
when nothing is frozen. On the terminal route each phase reaches the child as a
left-button mouse event, and a finish names the current revision. `Cancel`
ends either route and clears the presentation but keeps the copy; a resize or
viewport move clears the selection, and losing the client also forgets the
copy. The child's exit ends either route and clears a presented selection;
the last frame before `Exited` shows it cleared whether the host reaps the
child first or the PTY reports end of file first. Bend publishes the clear on
`PtyClosed` as on `ChildExited`. Bend's session holds the route
and whether a selection is presented or a copy exists, and Bend decides each
of these clears; Rust keeps libghostty's gesture and the frozen text.

Presses repeat within 500 ms and one cell width: one press
and drag selects cells, two select words with libghostty's default
boundaries, three select a span delimited only by ASCII space, tab, unwritten
cells and hard line breaks, and four or more select the logical line; spans
and lines cross soft wraps, and drags extend at the same granularity.
libghostty counts at most three clicks, so Rust gives the third press word
events with space and tab as the only boundaries. Compatible PTY output keeps
the gesture, its click count and the tracked selection as content moves,
including into history; output that newly enables mouse tracking, or leaves
no valid anchor, clears them, which Rust reports and Bend decides, and a later
phase of that sequence fails.

While a host sequence is held on the primary screen, a selection tick from
the top or bottom row extends the same tracked selection up into older
history or down toward live output. Each tick advances authority once. Its
`ScrollOutcome` carries the signed movement, the frame and the next window
in the same direction. Zero applied rows marks the oldest or live edge.
A tick without a host gesture, on the alternate screen or outside the
requested edge row fails with `Failure(InvalidInput)`. A lost anchor also
ends the sequence. Bend rejects the tick with `Failure(Terminal)` when the
client's queue lacks room for the whole outcome. A tick held through
synchronized output is checked again before it runs, preserving its direction.

[Requests and view law](#requests-and-view-law) proves the pointer routing
contract directly over `Session.step` in [LAWS.bend](../LAWS.bend) without
calling `Selection.answer`: a phase runs only on the route its sequence began
with, a sequence begins only from idle and from a presented revision (on the
host when Shift is held or mouse tracking is off), and only an existing copy is
returned. As with the other laws, the proof covers Bend's decisions, not
libghostty's selection.

`host_selection_discards_unsent_drag_frames_across_ordered_messages` checks
that superseded frames are dropped across ordered replies and a started frame
finishes in order. Restoring selection's suffix-only removal makes it fail.
`host_selection_marks_queued_drag_snapshots` covers intervening PTY frames and
clipboard writes, plus the return to ordinary frames after a release or clear.

The real-PTY selection check refuses a copy, an update and a future press
before any sequence, selects and copies `HELLO` on the host, refuses a second
press during it, cancels while keeping the copy, climbs the click ladder from
`beta/gamma` to `alpha:beta/gamma` to the whole line, ends a host sequence
when the child enables mouse tracking, sends a sequence to a child that tracks
the mouse as SGR press and release reports, selects `WORLD` on the host with
Shift while the child tracks the mouse, and finds the copy gone for a new
client, which selects `WORLD` again before the child exits: the last frame
before `Exited` presents no selection, and a `step` that kept the selection
when the child is reaped made it fail. It takes whichever order the platform
gives; no real-PTY check forces the end-of-file order, since Linux reports
EIO, which Orbit treats as closed only after the reap. The host's worker unit
test `a_closed_pty_publishes_the_clear_of_a_presented_selection` sends
`PtyClosed` with a presented selection and requires the published clear; the
base `ended`, which cleared without publishing, made it fail. The real-PTY
selection-tick check refuses a tick without a gesture and one away from the
top row, defers one during a synchronized update and refuses a second, then
ticks through all 37 history rows and four more at the oldest row, and copies
exactly `line 01` to `line 42`. It then commits 35 rows toward live and finds
the presented selection cleared though rows of it stay in view, selects
again two rows above live and returns to live with that selection cleared
(ORB-C8); dropping the clear from either move made it fail. A unit test
replays a click-ladder stimulus on a wrapped line with output between each
press and release, and checks that exactly the copied text's cells are
highlighted; giving the third press libghostty's native events instead of
span events made it fail, and so did presenting no cell as selected.

The highlight marks what the copy keeps (ORB-C9). libghostty reports each row's
selected range; while reading the frame, Rust notes the last of those cells
with text, a written space included, and the last whose text the copy's trim
keeps (text other than spaces alone, so a combining mark on a space counts, and
a graphics placeholder, counted before the frame blanks it), then walks the
rows bottom up. A row marks up to its last kept cell and a wide character's
second cell; a soft-wrapped row marks to its range's end while kept text
follows on its logical line before a hard break; a row that ends its line, or
has no text in its range, marks one more cell for the break when kept text
follows, as the copy's newlines do, and the break drops the written spaces
waiting before it. Unwritten cells after a row's last text are no written
spaces: the formatter carries them past empty rows' breaks and writes them as
spaces before the next text when that text's row continues the wrap, so a
soft-wrapped row marks them, but not a wide character's spacer, which the
formatter skips, when every row down to that text continues the wrap and that
text's line keeps text. When an unwrapped read (`frame::plain_text`, shared by
selection copy and `history::read`) encounters a hard break or region scroll
before a wrap-continuation row, Orbit splits the formatter around that broken
wrap so copy and history stop carrying unwritten cells at the same boundary as
the highlight (`plain_text_drops_unwritten_cells_across_hard_breaks`).
A first row that starts on a wrapped wide character's spacer marks nothing, as
the formatter skips it. This follows kitty's per-line limit (`xlimit_for_line`)
with VS Code's one-character line-break stub, since libghostty exposes the
ranges but not the formatter's point map. When the selection continues below
the viewport, its end taken past a wide character's spacer at the wrap as
libghostty copies it, the copy's formatter reads the rest in row chunks
doubling from 64 (`PROBE_ROWS`); the copy trims only trailing spaces and line
breaks, so any other byte is kept text. Only for a soft-wrapped bottom row, a
read of its logical line says whether the copy's first line of text below, past
any empty rows' breaks, keeps text, and whether no break comes first: it stops
at the first chunk with kept text, or at the line's end. A chunk that ends on
an empty row ends the line it reads, since the copy writes that row's break
only before the next text. A read to the selection's end says whether kept text
follows: it stops at the first chunk with kept text. The frame extractor keeps
both until the selection's end, the viewport or the width changes, or a PTY
read clears them, so a selection reaching thousands of rows below costs a frame
no more than one inside the viewport; a libghostty failure there counts as kept
text, so the highlight never fails a frame.
`the_highlight_spells_the_copy_with_one_stub_per_line_break` rebuilds the
copied text from the marked cells for every row of its table, checks each row's
exact marks, and checks every mark lies in the row's selected range as
libghostty renders it or is a marked wide character's second cell;
`a_selection_past_the_viewport_bottom_keeps_only_what_follows` covers the rest
below the viewport and its cache, and
`pty_output_renews_the_selection_below_the_viewport` the clear on a real PTY
read. Marking to each range's end, dropping the stub, assuming text below the
viewport, carrying kept text across a hard break, keeping written spaces across
an empty wrapped row or dropping its break, dropping the unwritten cells it
carries, carrying them across a hard break or onto a wide character's spacer,
losing an empty row's break at a chunk's end, letting spaces keep a break,
taking a combining mark on a space as blank, skipping the wide character's
second cell, marking a first row that starts on a wrapped wide character's
spacer, ending below the viewport at the spacer, reading past a line break
below for the bottom row's line, counting spaces below as kept text, ignoring
the cache's key, or not clearing it on a PTY read made them fail.

Unit tests in [src/pointer.rs](../src/pointer.rs) cover the rest of the
gesture mechanism (ORB-C9). `spans_end_only_at_ascii_space_tab_and_unwritten_cells`
triple-clicks punctuation, a space run, which selects and copies as empty,
the text after a tab and the unwritten cells the tab skips, which select
nothing, a non-breaking space and a combining mark; making the non-breaking
space a boundary made it fail.
`a_copy_keeps_a_combining_mark_on_a_trailing_space` copies rows that end in a
space carrying a combining mark, real trailing spaces and a row of spaces, and
gets the marks without the spaces or a trailing line feed; the formatter's own
trim, the code before `eon-0nn1p.14`, made it fail.
`the_copy_bound_counts_trimmed_text` copies rows whose padding passes 1 MiB
but whose trimmed text does not, and refuses a copy whose text passes it.
`a_drag_back_to_the_press_cell_clears_the_selection` drags away and back and
finds nothing presented or highlighted; keeping the last selection when a drag
selects nothing made it fail.
`a_held_gesture_survives_output_that_scrolls_it_into_history` scrolls a held
selection's row into history, checks that its selected text survives the output,
and copies from there on release; unanchoring on output that grows history
made it fail.
`upward_ticks_extend_cells_spans_and_lines_with_unicode_copy` ticks a held
cell, span and line gesture from mid-row through more than one viewport to the
oldest row and copies the exact text with its wide characters (ORB-C8); not
recognizing the span made it fail. `downward_tick_extends_a_held_selection`
covers the same granularities and exact Unicode copy while moving toward live.
Both use padded surfaces and verify zero movement at their edge.
`a_single_row_can_tick_in_both_directions` verifies both explicit directions
when they share one viewport row. The real-PTY selection tick check also
exercises deferred downward movement with Shift, normal mouse routing,
alternate-screen rejection, and an empty preview at the live edge.

## Requests and view law

The lifecycle law covers who attaches and when the run stops;
`requests_and_view_follow_their_contracts` proves the whole `step` for ORB-C4,
C5, C8, C9, and C17, where it composes vertical requests, wheel handling,
pointer routing, client-request replies, copy lifetime, and revision stamping.
[LAWS.bend](../LAWS.bend) states a view automaton, written from the contracts
and kept apart from `step`, `Vertical.answer`, and `Selection.answer`. It
tracks whether a client is attached, which kind of vertical request waits, the
pointer route, whether a copy exists, authority's revision, and whether a
synchronized update was held. Over any list of facts with their flags, from any
session state, `step`'s decisions never break the automaton:

- A preview, scroll, return to live, or fitting selection tick follows the
  independent `expected_vertical` contract in [LAWS.bend](../LAWS.bend): a
  future revision fails, a terminal-routed request answers at once without
  moving, an occupied slot fails busy, and a clear slot defers silently while a
  synchronized update is held or answers at once otherwise.
- No `Frame` is published while a synchronized update is held, until
  `Release`, and a frame published while a request waits is followed at once
  (with at most `Metadata` in between) by that request's answer, which empties
  the slot.
- Every revision-bearing decision — `Frame`, `Metadata`, `ManageRead`,
  `PreviewAnswer`, `ScrollAnswer`, `LiveAnswer`, `WheelAnswer`,
  `SelectionFinished`, and `TickAnswer` — carries the exact authoritative
  revision (`Revision.next` for `TickAnswer` and post-move scroll, live, and
  wheel answers).
- A preview and a tick never move. A scroll moves only while the terminal does
  not own scrolling and the client has room for its outcome, and a return to
  live only while neither terminal routing nor the alternate screen owns
  scrolling and the client has room for a frame; a clear followed by a move
  counts as moving. Once a request is answered, nothing else in that fact
  clears the selection or moves the viewport.
- A wheel moves the viewport only outside terminal routing and a held update,
  with room for a frame, and every wheel produces one typed outcome or refusal.
- Every client request (`Applied`, `Wheel`, `Selected` except `SelectedTicked`,
  current-version `Refused`, `Selection`, `Tick`, `RoleRepeated`,
  `PreviewSuperseded`, and vertical requests) produces one expected answer or
  refusal (or defers into the waiting slot / delegates via `SelectHost`).
- A pointer phase follows the independent `expected_selection` contract in
  [LAWS.bend](../LAWS.bend). A phase refused for its position or room keeps its
  route, a terminal press clears the host selection and forgets the copy, and a
  Cancel clears the selection and replies `Accepted`.
- A copy is returned only for `Copy` while one exists, to the standard
  clipboard, or once at a host finish that presented a selection, to the
  selection clipboard; a host press, a terminal press and losing the client
  forget it.
- A clear ends a host sequence and keeps a terminal one. An unanchored note
  clears before the fact is decided; a closed PTY and a resize end the
  sequence on either route, and a failed host phase and a lost anchor end the
  host's; a tick needs a held host gesture on the primary screen.
- Authority advances once for each viewport move and not for a
  terminal-owned wheel; once for output fed and for a resource delivered
  (ORB-C16) outside a held update, a resize, and an applied host phase or
  tick (ORB-C4); and once for each clear that `step` marks as advancing. A
  request is from the future when it names a revision ahead of the automaton's
  own.

Once a stop begins, the view automaton checks nothing more, as the lifecycle
law covers the rest. [PROOF.bend](../PROOF.bend) proves it by induction, and
[proof/view.bend](../proof/view.bend), which `step-proof view` generates, holds
each fact's lemma. `orbit-laws-sensitivity` gates the view law continuously
against regressions in held deferral (`vertical-held-rejects`,
`session-preview-replies-held`), release resolution
(`vertical-publish-stays-quiet`), revision stamping
(`session-frame-unstamped`), wheel movement and silence
(`session-wheel-moves-held`, `session-wheel-silent`, `session-wheel-still-bottoms`), empty-copy selection
(`selection-copy-when-empty`), and dropped client answers
(`session-applied-drop-accepted`, `session-selected-drop-finished`,
`session-refused-drop-request`). As with the other laws, the proof covers
Bend's decisions, not the truth of Rust's facts or their delivery.

## Management law

`lease_authority_follows_its_contract` in [LAWS.bend](../LAWS.bend) proves that
`step`, which keeps the management slot in Bend's session, carries out the
management policy for ORB-C13, C3, C5, C15 and C17 across both live and
post-stop phases. It keeps `Leasing{live, slot}` apart from `step`, reads the management
answers among `step`'s decisions (`ManageAdmit`, `ManageBusy`, `ManageLease`,
`ManageRejectIdentity`, `ManageReject`, `ManageStatus`, `ManageProgramStatus`,
`ManageRefuse`, `ManageRead`, `ManageInput`, `ManageAllow`, `ManageDecline` and
`ManageStop`), and enforces stepwise agreement (`align_lease`) against
`lease(after(step))`:

- Each `Management` event and `ProgramStatus` fact gets at most one answer,
  checked by `management_audit_slot` with `live=True` before stop and
  `live=False` once a stop begins: a connection is admitted only into a free
  slot and is Busy otherwise; a lease is granted only for a valid identity
  during negotiation; `Status`, `Stop` and `AttachAllow` (`ManageAllow`) run
  only under `Leased`; `ProgramStatus` and lease `Input` are answered under
  `Leased` while `live=True` and refused (`ManageRefuse`) when `live=False`;
  `Read` (`ManageRead`) is answered only under `Leased` while `live=True` and
  `held=False` and refused otherwise (with stamped revision checked in every
  live state by `requests_and_view_follow_their_contracts`); an invalid request
  is declined under `Leased`, which stays; anything out of place is refused and
  holds the slot until `Gone`; and a closing slot answers nothing more.
- `ManageStop` answers `Stop` exactly when `Leased` and flips `live` to
  `False`; `ChildExited` also flips `live` to `False` with no management reply.
- Every other in-order fact, including all valid post-stop facts (`Reaped`,
  `ExitedBeforeStop`, `NotReaped`, `ObserverGone`, `Tick`, `Selected`,
  `Resources`, `Finished`), emits no management answer; out-of-order facts move
  the automaton to `Disordered`. Paired with `lifecycle_follows_its_contracts`,
  `Stranger` peers always get `Busy` and lease loss (`Gone`/`Bad`/`Allow`)
  never detaches an attached interactive client.

[PROOF.bend](../PROOF.bend) proves the law by induction over fact lists using
[proof/lease.bend](../proof/lease.bend), generated by `step-proof management`;
rerun it after changing `step` or this automaton. `orbit-laws-sensitivity`
([nix/orbit-laws-sensitivity.rs](../../nix/orbit-laws-sensitivity.rs)) breaks
both live and post-stop lease paths (`management-stop-unleased`,
`session-stop-drops-quiet`, `poststop-mgmt-read-input-live`,
`poststop-program-status-live`, `poststop-reaped-spurious-mgmt`, plus
`manage-read-unstamped-revision` in `view`) and confirms each fails `PROOF.bend`.
As with the other laws, the proof covers Bend's decisions, not the truth of
Rust's facts or their delivery.

## Refused requests

Orbit answers every canonical request. A repeated `Hello` or
`ObserveMetadata` gets `Failure(Protocol)`,
and Bend then ends that attachment while the child keeps
running. A request that fails to decode, such as a scroll distance outside
-1,024 to 1,024, does the same with the decoder's detail, and a message with
another ORBS version ends the attachment silently.

A bad first message ends only its peer, whether or not a client is attached,
and Bend answers it: an unsupported ORBS version is
dropped silently, and a malformed header or a message other than `Hello` or
`ObserveMetadata` gets `Failure(Protocol)`. Rust discards a refused message's
payload that has already arrived, so the peer reads the failure rather than a
reset. The real-PTY unsupported-request check covers all three refusals before
the first attachment and again while a client is attached, a failing request
that keeps the client, the repeated, malformed and other-version requests, and
then reattaches to the same child.

## Fatal-exit boundary

A fatal Bend exit cannot leak the child or the socket: the worker holds
neither. The host owns both, watches the worker's decision pipe in every wait,
and when the worker dies or the host is terminated it stops the child
(ORB-C12): a child that has already exited is reaped
without a signal; otherwise its process group and the terminal's foreground
group, when distinct, get SIGHUP, then after 500 ms SIGKILL, with the
foreground group read again, and the direct child must be reaped within two
seconds. It checks the socket's recorded identity before unlinking and leaves
an observed replacement. A termination signal is an orderly stop, so the host
then exits 0 once the child is reaped cleanly and any tombstone written, 1 if the
tombstone fails, or 128 plus the signal if clean containment leaves the child
unreaped; a wait error or non-benign signal error during containment or management
stop skips the explicit-stop tombstone and ends with bounded non-success, while
an already-gone signal target (`ESRCH`) and a distinct foreground group Orbit
lacks permission to signal (`EPERM`) stay benign (the grace period still runs
and Stop completes with a tombstone once the direct child is reaped). On an
unrelated host error where containment succeeded cleanly and no Stop failed, a
dead worker's status remains the host's. Before it exits with that status, the host
writes one stderr line naming how the worker ended, the error the host saw,
and the run: a managed run's Session and run IDs, otherwise the socket
pathname, such as `orbit: worker ended (signal: 9 (SIGKILL)); the host saw:
Broken pipe (os error 32); session S, run R`. The worker exits when its fact
pipe closes, and on Linux it also dies with the host (`PR_SET_PDEATHSIG`), so
it never outlives its pipes.

While the host waits for the direct child after the hang-up, it reads and
discards the PTY's output, because a macOS session leader's exit waits until
its terminal's output is read. The `orbit-program-status` real-PTY check's
[`answer_time_under_load`](../tests/real_pty/program_status.rs) stops a run
whose child floods the PTY with `yes`, covering this wait on macOS; Linux
does not wait this way, so there the check covers only a non-regression.

A worker that stops answering, such as one stopped by SIGSTOP or wedged by a
runtime defect, is treated as dead. The host waits at most two seconds for the
worker's whole answer to one fact, and for its schema line and bounds at
startup. The deadline is a host constant, not a Bend decision, since a stalled
worker cannot decide; answers took at most 7 ms in a vtebench run and in the
paste-flood and pressure checks at a load average near 10 (lj8.80). The host
takes whatever the worker has written before it judges the deadline, so a
complete answer is accepted even when the host itself was paused past it, and
it judges again after each read, so a worker that keeps writing without
finishing its answer is cut off. A worker whose answer is still incomplete
past the deadline has stalled: the host contains the child as for a dead worker,
performs bounded worker cleanup, and exits 1 with a report naming the stalled
worker. At startup it gives up before it binds the socket or starts the
child. A termination signal ends the wait as it ends every other, so a
stalled worker cannot delay the orderly stop; before the child starts, the
host kills the worker and exits 0.

The real-PTY containment check exercises the worker's `IO.die`, SIGKILL of
the worker with an interactive client and a metadata observer attached,
SIGTERM of the host with a
HUP-ignoring shell, and SIGTERM with a HUP-ignoring foreground job that the
shell runs in its own process group. Each removes the direct child, the job and
the socket within the check's deadline. After the worker's SIGKILL the host's
stderr is one line naming the signal and the socket; without that line the
case fails on an empty stderr (sensitivity check). The `IO.die` case runs
managed, and the host's one stderr line there names exit status 1 and the
Session and run IDs. That case sets
`ORBIT_GUARDIAN_FAULT=1`, an environment variable outside Orbit's
command line, because no client message can make the proved policy fail. Two
cases stop the worker with SIGSTOP and then send a peer's Hello: in one, the
deadline passes, and the host exits 1 naming the stall with the child, the
socket and the worker gone; in the other, SIGTERM 0.3 s after the Hello reaps
the child before the deadline and the host exits 0. A unit check shows that an
answer already written or read is accepted after the deadline, and that a
worker writing decisions without its end line is cut off at it; it fails when
the deadline is judged before what is ready, and hangs when a pipe that stays
ready is never judged (sensitivity checks). With a
script worker that never answers, the host exits 1 after the deadline without
binding the socket or starting the child, and exits 0 at once when the script
sends it SIGTERM. Without the deadline the first SIGSTOP case hangs, and with a
wait that ignores signals the second reaps the child only after the deadline
(sensitivity checks). The observer-finish check covers what the peers hear
after a termination signal. Deterministic unit checks
(`signals_validate_ids_and_fall_back_to_the_direct_child` and
`containment_reports_wait_and_signal_failures`) verify invalid group IDs, benign
`ESRCH`, permission-denied (`EPERM`) distinct foreground groups keeping the grace
period and completing with a tombstone, other non-benign foreground-group errors
preserving grace while failing containment, direct-child signal and wait errors
across all three containment phases and post-`NotReaped` `Reap` waits,
timed-containment deadline precedence, bounded worker cleanup in the shared
`reap_worker_with` helper that the startup, normal-exit, and error paths call
(pre-kill and post-kill polling bounded by a monotonic deadline that also
counts time lost during a probe, and no post-kill polling after a failed
kill), survival of a failed management stop
through the shared `stop_explicitly_with` latch helper that
`Decision::ManageStop` calls under a pending termination signal without writing
an explicit-stop tombstone, shutdown diagnostics naming the operation, run, and
host error, and keeping a clean exit-0 worker status on unrelated host errors
while failing when containment or management stop failed; each helper fault case
fails without its fix (sensitivity check). The zombie-group row checks the
job-parent PID retry and a plain `SIGCONT`. Removing the retry or its guard fails
the row on Darwin, where the plain group signal returns `EPERM`. Linux accepts
the group signal.

When the worker dies, each attached peer's connection ends with nothing to
read; Orbit closes them once the child is contained, about 0.5 s after the
worker's SIGKILL with the HUP-ignoring shell. With the decision pipe left out
of the wait the peers stay connected, and with the observer told Exited, as
after a termination signal, the case fails (sensitivity checks).

`encoder_error_contains_the_pty_child` injects EIO at the key encoder after
a valid attached-client key request and runs the real host through failure
cleanup. It checks that the HUP-ignoring direct PTY child is reaped and the
socket disappears before the child's natural-completion marker is written.
A host that waits for natural exit fails the marker check. Skipping
containment leaves the child unreaped, and disarming the injection returns
ordinary child exit (sensitivity checks).

The host's own SIGKILL runs none of its cleanup. The
containment check SIGKILLs the host with both peers attached and a shell child
that exits on SIGHUP: each peer's connection ends with nothing to read, the
closed PTY hangs up the child, and on Linux its `PR_SET_PDEATHSIG` sends it
SIGHUP too, so it is gone within two seconds; the worker dies within two
seconds, and the socket pathname stays until the next start reclaims it as a
stale socket and a client reaches the new session. A child that ignores SIGHUP
survives the host's SIGKILL, since no process is left to escalate. The case
fails when the next start leaves a stale pathname in place, when the child
loses its death signal and holds the PTY master open, and when the worker loses
its death signal and holds its own fact pipe open; with only the death signal
removed it passes, since the closed PTY or fact pipe still ends the child or
the worker (sensitivity checks).

Machine failure and detached descendants remain outside this proof. The
identity check is not atomic against a malicious same-UID pathname swap.

## macOS evidence

The host runs the same loop on Apple Silicon macOS. Its deadlines, the
synchronized-output watchdog and both negotiation bounds, are instants the
wait polls until, not timer descriptors. Pipes are owned close-on-exec ends
from `std::io::pipe` on both platforms, with nonblocking mode set through
rustix in the seam. The management lease reads the management peer's UID with
`getpeereid` and checks it at lease acquisition, while `LOCAL_PEERPID`
identifies the interactive client at `Hello` by process ID and start
identity. The host's own start identity in the live record comes from
`proc_pidinfo`. Only Linux gets `PR_SET_PDEATHSIG`, and elsewhere the worker
exits when its fact pipe closes, while closing the PTY hangs up the child.
macOS reports POLLHUP for a client's half-close as well as for its
full close, so the host tells them apart with a zero-length send, which fails
only once the client can no longer read, and checks a half-closed client
every 100 ms. The OS branches behind these go through the host's platform
seam, [src/platform.rs](../src/platform.rs), or the shared `eon-process` leaf
it delegates peer credentials and process-start identities to. The
[platform-specific mechanics entry](CRATES.md#platform-specific-pty-and-local-runtime-mechanics)
records the crate decision. [build.rs](../build.rs) passes
`-Wl,-z,noexecstack` to clang only on Linux.

ORB-C14's accepted native proof is `mac-proof final` at `0e47d26`, on an
Apple M2 Mac mini with macOS 27.2, every `checks.aarch64-darwin` output
built on that Mac. At that revision `orbit-laws` passed; the 49 real-PTY
checks its macOS build compiled, all but `orbit-unreaped-stop`, passed; and
native `cargo test` passed Orbit's 55 unit tests and 15 of
`tests/lifecycle.rs`'s tests.
[ORB-C14](CONTRACTS.md) holds the environment, the earlier runs of the
previous Rust server and of bend-orbit, and the open items; changes after
`0e47d26` are outside that proof.

The real-PTY checks find processes with `pgrep` and `ps` and read `/proc` only
on Linux, using `lsof` elsewhere. macOS applies no read timeout to a peek and
refuses socket options on a connection its peer has closed, so the harness
polls before it peeks and ignores a refused timeout.

## Throughput

`eon-bench orbit` ([Benchmark harness](../../docs/DEVELOPMENT.md#benchmark-harness);
`nix run .#bench -- orbit --out DIR` from the repository root) measures a
release Orbit to completion without a desktop. Each sample runs a fresh
`eon-orbit serve` whose child holds the workload until the harness is
ready: the corpora, vtebench's benchmarks, or `kitten __benchmark__`. It runs
detached, the harness's client closed once attached, and attached, with a
client that decodes and discards every message as fast as it can. Time runs
from the first write to Orbit's reply to the writer's status query, or is
kitten's own. Counters come from the wire and `/proc`; Orbit is not
instrumented.

### Orbit at Eon 31d08902

Recorded 2026-11-08 with the bench package's release Orbit (Eon 31d08902,
Bend 2.0.40), vtebench ead80032 and kitty 0.47.4, on CPUs 6-11 of the
i5-13450HX, at `nice 19`, ten samples after two warmups per cell, in two
rounds with harness builds that differ only in setup and cleanup handling.
Every sample started at a 1-minute load of at most 4 (the suite's default
for this machine's 16 CPUs, `--max-load`); the medians of the sample loads
were 3.7 and 2.5 (58x93), 2.8 and 2.8 (24x80) and 2.4 (kitten, first round
only). Other agents' work ran throughout; between rounds the detached cells
moved by up to 5 ms on the light benchmarks and 41 ms on the scrolling
ones.

At the 58x93 grid of [bend-orbit's harness](#bend-orbits-harness), beside
the Bend columns of its first table, bend-orbit at b017e4f0 (milliseconds,
medians, first and second round; frames and host time per frame from the
second):

| Benchmark | b017e4f0 detached | Detached | b017e4f0 attached | Attached | Frames/MiB | KB/frame | Host µs/frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| cursor_motion | 6 | 8, 12 | 196 | 193, 190 | 256 | 136 | 604 |
| dense_cells | 27 | 25, 28 | 698 | 622, 593 | 256 | 136 | 617 |
| light_cells | 3 | 3, 6 | 175 | 169, 173 | 257 | 136 | 600 |
| medium_cells | 7 | 9, 11 | 165 | 165, 169 | 257 | 133 | 620 |
| scrolling | 193 | 191, 223 | 282 | 255, 271 | 372 | 130 | 710 |
| scrolling_bottom_region | 191 | 174, 215 | 305 | 286, 274 | 402 | 130 | 663 |
| scrolling_bottom_small_region | 192 | 205, 213 | 293 | 269, 292 | 439 | 130 | 646 |
| scrolling_fullscreen | 7 | 8, 13 | 169 | 163, 170 | 259 | 136 | 622 |
| scrolling_top_region | 187 | 195, 221 | 294 | 269, 290 | 425 | 130 | 663 |
| scrolling_top_small_region | 186 | 210, 222 | 301 | 270, 294 | 436 | 130 | 653 |
| sync_medium_cells | 7 | 9, 12 | 15 | 19, 32 | 10 | 131 | 2,383 |
| unicode | 3 | 4, 8 | 158 | 164, 167 | 257 | 139 | 590 |

The suite reproduces that table within its own run-to-run spread, though it
times to Orbit's reply where bend-orbit's harness timed vtebench's blocking
write. Detached, the light benchmarks took 3 to 13 ms against 3 to 7 ms, and
the scrolling ones 174 to 223 ms against 186 to 193 ms. Attached, the light
ones are within 6% of b017e4f0, `dense_cells` is 11 and 15% faster, and the
scrolling ones up to 10% faster; `sync_medium_cells` took 19 and 32 ms
against 15. vtebench writes its setup untimed, and so does the suite; timing
the scrolling setups' 200 KB once made `scrolling_fullscreen` take 49 ms
detached.

The attached cost is frame production. Attached, a turn reads at most 8 KiB
(detached, up to 512 KiB), and Bend publishes a full-grid frame per output
turn. On the non-scrolling benchmarks the client read about 257 frames per
MiB, so a turn averaged at most 4 KiB, and the host's voluntary context
switches were the frames plus two in most samples. At 58x93 a frame is
about 135 KB and costs the host 575 to 650 µs, so 257 frames cost about
155 ms per MiB: the measured attached minus detached time on those
benchmarks was 150 to 165 ms per MiB (`light_cells`: 167 ms, against 160 ms
more host CPU). At 24x80, 48 KB frames cost 200 to 280 µs, and the gap falls
to 52 to 62 ms per MiB: the cost per frame follows the grid's area (5,394
cells against 1,920). The worker's share is small, 30 to 40 µs per frame.
The scrolling benchmarks already take about 175 to 225 ms detached, while
the host switches 5,000 to 10,000 times; attached, the slower host lets the
writer get ahead, so the host switches only 350 to 440 times per MiB, and
the gap is 48 to 112 ms. `sync_medium_cells` shows the cost without frames:
synchronized updates hold them back to about 10 per MiB, but the host still
switches about 262 times per MiB, and the attached extra was 10 to 20 ms per
MiB of host and worker CPU.

The decoding client is close to keeping up, no more. At 58x93 it used a
median 42% of the sample's wall time in CPU, and up to 74%. In 3 of the 600
attached vtebench and corpus samples (two cells at 58x93 and one at 24x80,
all in the first round), six frames skipped revisions, hiding ten in all
(3, 2 and 5 per sample): Orbit replaced queued frames because the client
had fallen behind. In the others every
revision after the go reached the client once and in order. Orbit does not
pace frames otherwise: the frame rate follows the output turns, so
coalescing frames, or pacing them to a display rate, bounds the attached
time near the detached one.

Completion hides at most one frame. In 574 of the 600 attached samples
exactly one frame arrived after the writer's reply, the frame of the turn
that read the query, since the host writes the reply after that turn's
frame: 80 to 230 µs after the reply at 58x93 (cell medians) and 30 to 70 µs
at 24x80. In the other 26 (2 at 58x93, 24 at 24x80) no frame followed the
reply, which came 4 to 953 µs after the last frame. The handshake and first
frame take 1.2 to 4 ms at 58x93 and 0.4 to 1.8 ms at 24x80, before the timed
region.

At the default 24x80 grid, second round, the corpora and vtebench (MB/s;
frames and host time per frame from the attached samples):

| Workload | Detached | Attached | Attached extra | Frames/MiB | Host µs/frame |
| --- | ---: | ---: | ---: | ---: | ---: |
| ascii | 98.0 | 18.6 | 730 ms | 260 | 203 |
| styled-light | 118.0 | 16.9 | 850 ms | 259 | 226 |
| styled-heavy | 67.0 | 14.0 | 946 ms | 257 | 278 |
| unicode | 55.9 | 13.8 | 916 ms | 258 | 281 |
| cursor | 135.1 | 18.7 | 773 ms | 256 | 206 |
| cat64 | 99.4 | 18.8 | 2,894 ms | 260 | 201 |
| vtebench-cursor_motion | 107.2 | 16.4 | 66 ms | 257 | 236 |
| vtebench-dense_cells | 112.4 | 14.7 | 80 ms | 257 | 262 |
| vtebench-light_cells | 219.0 | 17.0 | 57 ms | 257 | 224 |
| vtebench-medium_cells | 83.6 | 16.0 | 54 ms | 258 | 239 |
| vtebench-scrolling | 4.8 | 4.0 | 44 ms | 1,032 | 237 |
| vtebench-scrolling_bottom_region | 4.7 | 3.9 | 44 ms | 1,120 | 223 |
| vtebench-scrolling_bottom_small_region | 4.7 | 3.9 | 48 ms | 1,180 | 214 |
| vtebench-scrolling_fullscreen | 100.1 | 16.7 | 52 ms | 259 | 226 |
| vtebench-scrolling_top_region | 5.1 | 4.0 | 53 ms | 1,146 | 214 |
| vtebench-scrolling_top_small_region | 4.8 | 3.9 | 52 ms | 1,134 | 221 |
| vtebench-sync_medium_cells | 90.6 | 40.3 | 15 ms | 9 | 2,435 |
| vtebench-unicode | 135.0 | 17.3 | 56 ms | 257 | 219 |

The corpora are 16 MiB (cat64 64 MiB), so their extra time is 45 to 59 ms
per MiB. At 24x80 the scrolling ones read 1,030 to 1,180 frames per MiB
attached, so their turns average under 1 KiB.

`kitten __benchmark__` at 24x80, first round, 50 repetitions
(`--kitten-repetitions 50`; kitty's default is 100), with kitten's own times
and rates:

| Benchmark | MiB | Detached MB/s | Attached MB/s | Attached extra | Frames | Host switches detached | Host switches attached | Worker CPU extra |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ascii | 100 | 241.3 | 131.5 | 362 ms | 4 | 458 | 25,688 | 380 ms |
| unicode | 90 | 265.3 | 136.4 | 338 ms | 4 | 402 | 23,246 | 351 ms |
| csi | 50 | 107.7 | 77.5 | 190 ms | 4 | 254 | 12,852 | 194 ms |
| long_escape_codes | 392 | 492.9 | 179.6 | 1,456 ms | 1,532 | 17,554 | 100,558 | 1,530 ms |
| images | 267 | 461.0 | 182.8 | 923 ms | 804 | 9,519 | 68,426 | 1,045 ms |

kitten wraps its data in synchronized updates, so Bend publishes almost no
frames, yet attached throughput still falls by 28 to 64%. The cost is in the
host's smaller turns: detached it drains up to 512 KiB per turn, attached at
most 8 KiB, and each turn makes a round trip through the worker. Attached
the host switched about 257 times per MiB here too, against 458 times in all
of `ascii`'s 100 MiB detached; the worker used 380 ms more CPU and the run
took 362 ms longer, about 14 µs per extra switch. Coalescing frames alone
would leave this per-turn cost.

### bend-orbit's harness

The tables below predate the import and come from the bend-orbit
repository. Its harness ran vtebench itself, which times only its blocking
write of each sample, detached and with a client that read and discarded
every message, and counted the runnable threads outside the benchmark once a
second. In both tables, Bend is bend-orbit at the named revision and Old is
the old Orbit at Eon 1d287440. The first table measures bend-orbit at b017e4f0
against the old Orbit, both built by bend-orbit's flake, with
vtebench ead80032 at a 58x93 grid on CPUs 6-11 of an i5-13450HX. It comes from
three runs, each of three interleaved repetitions of five samples, and each
cell is the median of the three runs' medians. Each run started below a 1-min
load of 2, but other work kept running: in the third run, the threads outside
the benchmark averaged 1.28 runnable, and the benchmark's own 1.65. From run
to run, the old Orbit's own median for one benchmark moves by up to 40%
(`scrolling_bottom_region` detached, 170 to 238 ms), and a single run can put
either server more than 10% ahead:

| Benchmark | Old detached | Bend detached | Old attached | Bend attached |
| --- | ---: | ---: | ---: | ---: |
| cursor_motion | 6 ms | 6 ms | 219 ms | 196 ms |
| dense_cells | 28 ms | 27 ms | 721 ms | 698 ms |
| light_cells | 3 ms | 3 ms | 185 ms | 175 ms |
| medium_cells | 8 ms | 7 ms | 169 ms | 165 ms |
| scrolling | 196 ms | 193 ms | 303 ms | 282 ms |
| scrolling_bottom_region | 205 ms | 191 ms | 298 ms | 305 ms |
| scrolling_bottom_small_region | 203 ms | 192 ms | 308 ms | 293 ms |
| scrolling_fullscreen | 8 ms | 7 ms | 184 ms | 169 ms |
| scrolling_top_region | 216 ms | 187 ms | 309 ms | 294 ms |
| scrolling_top_small_region | 203 ms | 186 ms | 294 ms | 301 ms |
| sync_medium_cells | 8 ms | 7 ms | 11 ms | 15 ms |
| unicode | 3 ms | 3 ms | 159 ms | 158 ms |

By the median of the three runs' paired gaps, Bend stays within 10% or 5 ms of
the old Orbit on every benchmark, detached and attached. Detached, it matches
the old Orbit within 1 ms on the light benchmarks and is 2 to 13% faster on the
scrolling ones. Each fact costs a round trip through the worker, so while no
client is attached the host drains the PTY, up to 512 KiB, before asking Bend
([HOST.md](HOST.md)); when the host asked once per 64 KiB at most, the scrolling
benchmarks were up to 27% slower than the old Orbit. With a client attached, both
servers publish a frame for every PTY read, so frame production dominates:
Bend is at most 3% slower on every benchmark but one, and up to 11% faster.
That one is `sync_medium_cells`, 4 ms slower in the median and 3 to 5 ms slower
in every run, where both stay close to their detached times. Its client reads
about 3.6 GB per run against the old Orbit's 3.7 GB. The harness also counts the
frames the client reads and keeps the last frame's revision; in these 18
attached runs every revision reached the client (the frame count is the last
revision plus one) and frames averaged 133 KB from both servers, but
bend-orbit took 26,752 PTY turns on average against the old Orbit's 27,668. Both
read at most 8 KiB per turn and publish one frame for each, and vtebench
writes the same output to both, so bend-orbit's reads are fuller on average,
likely because each of its turns also waits for a round trip through the
worker. ORB-C4 orders complete frames without fixing their number, so this is
no contract difference. The last in-process build (`9ef0e61f`), where Bend
called the Rust mechanisms through a C adapter, was 15 to 28% faster than the
old Orbit on the detached scrolling benchmarks in the same conditions. Neither the move to
libghostty-vt 0.2.2 nor the host's later restructuring explains that
difference, and bend-orbit did not pursue it. The client does not
render, so this does not replace the harness run with Venus.

The historical `orbit-venus-baseline.sh` desktop harness ran unchanged with
native Venus (Eon a14a90cc) on the same
CPUs, at Venus's 54x90 grid, for the old Orbit and for bend-orbit at
f096691c, each starting below the harness's load limit (1.77 and 1.27) and
under its compositor CPU limit. Medians of 15 samples:

| Benchmark | Old detached | Bend detached | Old attached | Bend attached |
| --- | ---: | ---: | ---: | ---: |
| cursor_motion | 5 ms | 5 ms | 168 ms | 158 ms |
| dense_cells | 25 ms | 23 ms | 582 ms | 598 ms |
| light_cells | 3 ms | 3 ms | 165 ms | 169 ms |
| medium_cells | 7 ms | 7 ms | 150 ms | 150 ms |
| scrolling | 219 ms | 195 ms | 260 ms | 258 ms |
| scrolling_bottom_region | 207 ms | 192 ms | 259 ms | 253 ms |
| scrolling_bottom_small_region | 216 ms | 189 ms | 255 ms | 251 ms |
| scrolling_fullscreen | 8 ms | 8 ms | 162 ms | 161 ms |
| scrolling_top_region | 202 ms | 207 ms | 273 ms | 235 ms |
| scrolling_top_small_region | 208 ms | 189 ms | 267 ms | 241 ms |
| sync_medium_cells | 7 ms | 7 ms | 11 ms | 15 ms |
| unicode | 3 ms | 3 ms | 133 ms | 147 ms |

With Venus rendering, the two stay within 3% on most attached benchmarks.
Bend is 10% slower on `unicode` and 4 ms slower on `sync_medium_cells`, the latter as
in the headless runs, and 4 to 14% faster on the top-region scrolling ones;
detached, it matches the old Orbit and is up to 13% faster on scrolling. Each
server ran once, not interleaved, so drift between the two runs stays in
these numbers. The retired desktop harness is no longer the reproduction path.
`eon-bench terminals` compares rendered terminals on isolated headless Sway;
`eon-bench orbit` measures attached and detached Orbit. Their corpora,
completion timing and environments differ from this historical vtebench table;
[Eon's development guide](../../docs/DEVELOPMENT.md#benchmark-harness)
documents the current methods.

## Check

`nix flake check -L` from the repository root runs Orbit's checks, from
[nix/orbit-checks.nix](../../nix/orbit-checks.nix), with the rest of Eon's:

- `orbit-laws` checks [PROOF.bend](../PROOF.bend) with `--verdict` and the
  offline BendTT kernel. It splits the sources at declaration boundaries
  and runs the core, step, view and lease groups in sequence. Each group
  must exit 0 with exactly `ALL PROOFS CHECK` and empty stderr.
- `orbit-laws-sensitivity` ([nix/orbit-laws-sensitivity.rs](../../nix/orbit-laws-sensitivity.rs))
  applies 37 semantic mutations across nine policy modules in `orbit/src/`
  across the same four groups in writable scratch copies, with a no-op
  control. Each mutation must exit 1 with `SOME PROOFS FAIL`, the expected
  `Location:`, and its sentinel in the mismatch. The standalone `fake_false`
  proof must also fail with `BendTT: out of scope`.
- `orbit-boundary` regenerates the boundary from
  [src/boundary.schema](../src/boundary.schema) and fails while the committed
  [src/boundary.rs](../src/boundary.rs) or
  [src/boundary.bend](../src/boundary.bend) is stale.
- `orbit-governance` runs the governance tool over `orbit/docs/` and
  `.beads/issues.jsonl` ([Governance check](DEVELOPMENT.md#governance-check)).
- `orbit-terminfo` checks the package's `eon` entry, and
  `orbit-terminfo-darwin` the macOS entry
  ([Terminal identity](#terminal-identity)).
- `orbit-standalone-package` checks that the server from
  `packages.<system>.orbit` starts its worker and a child that resolves `eon`,
  and that Eon's closure excludes that package.
- `orbit-NAME` runs the real-PTY check NAME against the package, for each
  real-PTY check this document names: lifecycle, guardian-containment,
  delayed-output, request-half-close, detached-exit,
  three-attach, late-observer, detached-observer, synchronized-output,
  held-attach, history, preview, scroll, return-to-live, schema-mismatch,
  paste-flood, terminal-replies, pixel-size, kitty-placements,
  kitty-replacement, kitty-erase, kitty-scroll, kitty-screens,
  kitty-reattach, kitty-pressure, kitty-exit, kitty-cap, silent-peer,
  pty-reopen,
  descendant-exit, unsupported, interactive-pressure, key-live, mouse,
  slow-observer, observer-finish, stale-socket, clipboard, clipboard-pressure,
  command-line, palette-reset, selection, selection-tick, refused-flush,
  management-record, management-lease, program-status, attach-allow,
  visible-text, history-text, lease-input, terminal-identity and
  stopped-client-exit.

Building the package runs the Rust unit tests. The real-PTY checks are Rust
integration tests in [tests/real_pty](../tests/real_pty). They encode every
request and decode every answer, frame and management record with the
canonical `eon-orbit-protocol` codec, as clients do. One harness,
[tests/real_pty/support.rs](../tests/real_pty/support.rs), starts the server on
Orbit's command line, finds its PTY child with `pgrep` and `ps`, opens the FIFO
gates the child scripts (tests/NAME-shell.sh) wait on, and checks how the
session ends. `cargo test` builds them and leaves them ignored. The package
keeps their test binary in its `tests` output, and each flake check runs one
test with the child script and timeout its table entry names. A check that
runs for three minutes terminates the servers it started and ends the run.

Inside `nix develop`, from the repository root, cargo builds the host and
[build.rs](../build.rs) builds the worker with the pinned Bend compiler and
clang. The real-PTY checks then run one at a time in `eon-test`'s sandbox,
which passes `ORBIT_*` and `MISMATCHED_WORKER` through,
against a cargo-built host, which runs its build's worker, and take each child
script from the source tree:

```sh
cargo build --release --locked -p eon-orbit
ORBIT_BIN=$PWD/target/release/eon-orbit \
  eon-test --release -p eon-orbit --test real_pty --run-ignored only
```

The terminal-identity check also needs the `eon` entry in `share/terminfo`
beside the directory that holds `ORBIT_BIN`, as in the package, and a plain
`bash` in `ORBIT_BASH`, since a wrapper that changes `TERMINFO_DIRS`, as Eon's
does, fails it. The schema-mismatch check needs `MISMATCHED_WORKER`, a worker
generated from the schema plus one flag:

```sh
rustc --edition 2024 orbit/tools/boundary.rs -o target/boundary
cp -R orbit/src/. target/mismatched
echo 'flag 31 spare' >> target/mismatched/boundary.schema
target/boundary target/mismatched/boundary.schema target/mismatched
(cd target/mismatched && bun "$BEND_SOURCE_DIR/bend2/main.ts" main.bend -o ../mismatched.c)
"$BEND_CLANG" -std=c11 -O2 target/mismatched.c -lpthread -lm -o target/mismatched-worker
export MISMATCHED_WORKER=$PWD/target/mismatched-worker
```

The black-box suite, [tests/lifecycle.rs](../tests/lifecycle.rs),
runs unmodified against Orbit with Eon's workspace suites, or alone:

```sh
nix develop -c eon-test -p eon-orbit --test lifecycle
```
