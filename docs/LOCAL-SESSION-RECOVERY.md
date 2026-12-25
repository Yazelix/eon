# Slice 2b: recover original local sessions and layout

**Draft · slice 2b.** The runtime contracts are indexed in
[CONTRACTS.md](CONTRACTS.md). Yu approved visible safe degraded
recovery, original structure and safe selected state, and local same-boot
recovery without cross-version takeover. This revision incorporates Lucca's
[review](https://github.com/Yazelix/eon/pull/7#issuecomment-6768242579) and
[shared-checkpoint request](https://github.com/Yazelix/eon/pull/7#issuecomment-6838320943).
This revision also incorporates the [inline review](https://github.com/Yazelix/eon/pull/7#pullrequestreview-5896772508).
The startup, Stop and archive clauses below incorporate
[Lucca's decisions on the private store](https://github.com/Yazelix/eon/pull/13#issuecomment-7191553933).
The CLI's rule for reporting a durable clear follows
[Lucca's decision on concurrent cleanup](https://github.com/Yazelix/eon/pull/14#issuecomment-7210230809)
and [follow-up on CLI death](https://github.com/Yazelix/eon/pull/14#issuecomment-7283230536).
The implementation on [PR #13](https://github.com/Yazelix/eon/pull/13)
uses the corrected Stop lock order below.
The acceptance matrix defines the observations required for this slice.
The routine `eon-test` suite runs all of R9. The one case that uses the
historical CLI from upstream `8dde993e5953468ee19fc57fb907ed228acc5959`
runs separately in Linux's `eon-r9-compat` packaged check. For the executable
digest and old attach diagnostic, run `nix develop -c eon-test r9-compat`.

## Verified baseline and ownership

The November 14 design used EONW v44. This revision was checked against
`edge` at `851e5bb3e23c5f654783f32260fb78d250d8173c` (EONW v51).
The owning epic is `eon-remote-workspaces-52i4.6`; contract approval is `.11`
under `eon-remote-workspaces-52i4`, followed by `.6.1` checkpoint, `.6.2`
restore/reconcile and `.6.3` degraded/CLI/proof. Their existing splits and
assignment rules remain authoritative. Slice 2a is landed; the `eon-hyil8`
dependency has been removed. This slice needs neither a global session manager
nor migration between windows. The private identity writer and retention
prerequisite (`eon-t3fyd.14`) has landed. PR #13 connects the private
store and worker to the production supervisor.
Full Eon requires a committed lifetime identity before recovering any
surviving terminal, including a pending pair.

Runtime owns **one checkpoint format and writer** for recoverable window
state. C38 owns registrations and names, not membership/layout. Orbit alone
owns terminal state, process identity, Ready publication and lifecycle
admission. A checkpoint grants no attach, signal, deletion or build-adoption
authority. C15's full-set acquisition, lifecycle lock, lease, identity,
cleanup and bounds remain mandatory. eonbase recovery is unchanged.

Current C11 Reload replaces Venus while keeping Runtime/supervisor alive.
It is not supervisor recovery or Update. Planned in-place supervisor Update
may reuse this same Runtime checkpoint topology core, not invent a second
format. Its compatibility, stale-origin admission, lease handoff, rollback
and mutation-dedup state remain owned by the Update contracts and
`eon-t3fyd.10/.11`; sharing a format does not approve those transitions.
Rune presentation, SSH and later host/disconnected chrome are separate work.

## Proposed C15 amendment: checkpoint and durable mutations

### Location, validation and logical schema

Use **`<runtime>/generations/<generation>/recovery.checkpoint`**, beside the
management records in that generation directory; `<runtime>` is the namespace
root. This is same-boot/login state, not reboot
persistence. Use the existing secure runtime-directory ownership rules,
regular no-follow files owned by the user with mode 0600, and bounded reads.
Unknown versions, duplicate IDs/references, unsafe type/owner/mode, wrong
namespace/generation or malformed structure never become partial topology.

Format version 1 uses bounded little-endian binary, matching the existing
Orbit management records and the approved private `identity` record rather
than adding a text codec. It grants no wire or process authority. The envelope
is header + length-delimited core + named sections:

- Header, in order: `format` (four ASCII bytes `EONR`), `version` (u16, 1),
  `namespace` (length-prefixed UTF-8), `generation`, `created_build`,
  `active_build` (each exactly 35 ASCII bytes, canonical `g1-` plus lowercase hex).
- Core: u32 byte length followed by the fields below in the stated order.
- Sections: u16 count, then entries `{name, required, payload}` in that order:
  length-prefixed UTF-8 name, u8 required flag (0 or 1), u32 payload byte length,
  and those payload bytes. Names are nonempty, unique and use the existing
  128-byte identity bound. An unknown required section refuses recovery and
  leaves the file untouched; an unknown optional section is ignored but retained
  byte-for-byte, with its name/flag, through every rewrite. 2b adds no sections.

All integers are little endian. The three 35-byte header identities are
fixed-width, without a length prefix. All other strings/raw paths have a u16 byte length;
arrays a u16 count; nullable values a u8 0/1 presence tag followed by the value
only for 1. Reject other tags, truncation, duplicate section names and trailing
bytes, including within the core. Lengths/counts must pass the bounds below
before allocation. The core field order is `revision` (u64), `sessions`,
`selection`, `terminal_id_high_water` (u64); nested records use this order:

| Record | Fields in encoding order |
| --- | --- |
| Session | `id`, nullable `persistent_id`, `tabs`, `selection: {active_tab: null or tN}` |
| Tab | `id`, `launch_directory_policy` (u8 0 = `fixed`, the only v1 value), `directory` (raw absolute Unix bytes), `columns`, `popups`, `selection: {selected_pane: null or pN, selected_popup: null or uN}` |
| Column | `panes`, `expanded` (pN in that nonempty column) |
| Pane | `id`, nullable `pinned_name`, nullable `tag`, `run` |
| Popup | `id`, `entry` (catalog key), `label` (saved bounded UTF-8 display label), `launch_directory` (raw absolute Unix bytes), `run` |
| Run | `kind` (u8 0 = `start-intent`, 1 = `confirmed-run`), `terminal_id`, `run_id` |

All local IDs and references (`sN`, `tN`, `pN`, `uN`), persistent IDs,
terminal IDs and run IDs encode as u16-length-prefixed UTF-8 strings, not
numeric suffixes or raw UUIDs. Local IDs use the field's exact prefix and a
canonical positive decimal N fitting u64 (no sign, zero or leading zeros),
under C15. Persistent IDs use C38's 48 lowercase hexadecimal characters.
Terminal IDs use C15's canonical `terminal-N` with positive checked u64 N.
Run IDs remain opaque nonempty UTF-8 with Orbit management's 128-byte bound;
do not invent a UUID/hex grammar. Independently validate each field before
matching identities; text equality alone is not admission. Nullable pins and
tags contain C10's already-trimmed, nonempty plain text, at most 80 Unicode
characters and 320 UTF-8 bytes, with controls/invisible format characters
refused; cleared fields are null, not empty strings. Decode rejects rather
than silently normalizing invalid saved text.

Window `selection` is `{shown_session: null or sN}`; each session retains its
active tab and each tab its selected pane and shown popup, with null when
no target is selected at that level. References stay within their parent.
`selected_pane` must be the expanded pane of its column, matching Runtime
selection/expansion state. `fixed` restores the saved directory verbatim,
including for an inert tab; it never recomputes home, caller CWD or terminal
CWD. Popup labels and directories remain saved attributes when their catalog
entry disappears, not commands or launch authority.

The following required fields describe that core and header:

| Field | Meaning |
| --- | --- |
| `format`, `version`, `revision` | `EONR`, version 1; monotonically increasing checked u64 commit revision |
| `namespace`, `generation` | Exact C15 recovery target, validated independently |
| `created_build`, `active_build` | C10 lifetime provenance; not aliases for generation, identity or recovery permission |
| `sessions` | Ordered session entries: original local `sN`, recorded confirmed persistent ID or null, ordered tabs |
| `tabs` | Original `tN`, launch-directory policy and directory bytes, ordered columns, persistent popup slots, last valid selection |
| `columns` | Ordered pane references and expansion state, with current layout invariants |
| `panes` | Original `pN`, pinned-name state and tag, exact terminal/run reference and start-intent or confirmed-run evidence |
| `popups` | Original `uN`, catalog key and saved display label/directory attributes, exact terminal/run reference and start evidence |
| `selection` | Last committed shown session, active tab, selected pane/popup references, all checked against this topology |
| `terminal_id_high_water` | Maximum terminal identity allocated, including durable intents with no remaining record |

Arrays belong to their parent; references cannot cross sessions or duplicate
a terminal/run in two slots. Paths use length-prefixed raw Unix bytes,
not base64 or lossy display strings; bounds are the existing path bounds.
Each pane/popup has a required tagged `run` union:
`{kind: "start-intent", terminal_id, run_id}` or
`{kind: "confirmed-run", terminal_id, run_id}`. Both IDs are nonempty and
valid under their canonical identity grammar. `confirmed-run` is written only
after canonical Ready confirmation for that exact pair; a saved run kind is not
current liveness evidence. A successful confirmation replaces the intent kind
for the same slot/pair in a new revision. Missing/unknown run kinds, missing IDs,
multiple discriminators, unrecognized evidence fields or duplicate run pairs
invalidate the checkpoint. Separately, the writer must reject changing a
slot's pair without an explicit structural replacement; a single decoded
snapshot cannot prove that historical transition. There is no persisted boolean `live` or third unresolved variant. Following complete
C15 acquisition, no matching record maps `start-intent` to `start-unconfirmed`
and `confirmed-run` to `ended`; a validated matching run is live regardless of
which run kind was last committed. A discovered inadmissible record still refuses
the whole set instead of being treated as absent.

Session names come from the registry, not an authoritative checkpoint copy.
Terminal provenance (`origin_build`, `record_generation`, protocols) comes
from validated records; unknown provenance stays null, never inferred from
checkpoint build fields. No terminal screen/history, input, command to replay,
attention/read acknowledgement, device-local scroll/selection or transient
picker request is stored in the core. Orbit retains its live screen and history.

Use the current protocol structural bounds: 32 sessions, 64 tabs per session,
4 columns per tab, 32 popup entries per tab and at most 256 terminal slots
**including stopped slots**, plus existing string/path limits. Cap encoded
checkpoint size at 16 MiB and validate before allocation/decoding. Creation
preflights both logical and encoded limits before side effects. Bounds are
part of format version 1, not unbounded configuration. Overflow or exhausted
revision/terminal allocation refuses further writes/creation with `capacity`,
without wrapping or stopping existing work.

Restoring saved local IDs means restoring the **same objects**, never
retargeting them. Newly created objects, extras and degraded synthetic objects
use the replacement supervisor's fresh C15 boot-clock ID range, preserving
its lock/wait and exhaustion rules. Do not replace that scheme with a saved
local-ID allocator or add its forbidden allocator file. With a valid
checkpoint the next terminal ID exceeds both its high-water and acquired
records. Decode also rejects a high-water below any saved `terminal-N`,
including stopped slots and unconfirmed intents. A damaged checkpoint cannot
supply a trusted high-water; degraded
recovery uses C15's independently acquired terminal inventory. Exact run IDs
and fresh local handles, not an untrusted numeric claim, prevent retargeting.

### Commit and effect semantics

A durable commit writes a fresh temporary file, fsyncs it, atomically renames
it over the valid checkpoint, and syncs the parent directory **before** success
is replied. Runtime serializes revisions on bounded off-control-loop I/O;
stale completion cannot overwrite newer state or republish a closed target.
Terminal I/O, Inspect, navigation and canonical Stop remain serviceable.

Before Start, confirm the target session's exact C38 registration where
applicable and wait for the checkpoint commit described below.
A writable checkpoint does not satisfy registration. Existing terminals stay
usable while registration is pending or failed. After a registry List failure,
an explicit Start refuses and retries registration for the selected session
only. It looks up the saved ID or requests a registration when the session
has no ID. A failed Register that reserved an ID permits one exact lookup.
Without a reserved ID, a failed Register waits for the next explicit Start.
If Eon says registration is still in progress, wait a few seconds and retry
Start after confirmation. New-session creation keeps C38's
validation-before-registration order. A Start for a durable slot reserves its exact slot, terminal ID and opaque run ID and
commits that intent. Only then may Runtime create the empty management record
and spawn. Orbit publishes Ready, not Runtime. Confirming the same run updates
the checkpoint; recovery never repeats Start. Failure before durable intent
has no spawn effect. Failure after a process/registry effect reports the
actual effect with `durability: "failed" | "uncertain"`, exit 1 and
`code: "checkpoint-failed"`; it never claims rollback or invites blind retry.
A lost reply remains unknown outcome under C10, exit 4.

For the pending Files picker and a `keep_alive = false` popup, reserve the
terminal ID and commit a core whose `terminal_id_high_water` covers it.
Omit the temporary slot from the core. The registration gate still applies.
Even if the renamed checkpoint is already readable, Runtime must wait for
successful parent-directory sync before creating an Orbit management record
or spawning. A failed or uncertain commit leaves both operations undone.

Structural commits cover tab/pane/popup create and close, pane rename/pin/tag,
tab/pane reorder and cross-column pane moves (including resulting column
creation/removal), tab-directory changes (including C17/C18 picker completion), session
new/close/order, column expansion, and natural-exit pruning. A registry commit
followed by checkpoint failure reports that the registration exists or was
changed and that local durability failed; preserve the registration, reconcile
its exact ID on retry, never create a same-name replacement. A late picker,
registration or write completion after Stop cannot launch or republish the
removed target. Directory picks without an independently authorized Start do
not launch one.

Only selection changes may coalesce: fixed maximum 250 ms from the first
pending selection, with an explicit structural commit including the latest
valid selection. This bounded, non-configurable default avoids a new setting
and per-keystroke fsync; continuous changes cannot postpone it indefinitely.
Recovery promises the last committed selection, not the last visible click.

## Proposed C15/C33 amendment: reconcile and present

1. Acquire the complete discovered run set under C15 before publishing a
   recovered window. A discovered empty/unpublished, marked, malformed,
   mismatched or unsafe record still refuses the **whole set**. It cannot be
   ignored by calling its slot stopped. Preserve processes and diagnostic
   state; checkpoint failure grants no extra lifecycle authority.
2. Match saved slots by exact terminal **and** run ID to independently validated
   runs. Restore their original session IDs, ordering, tabs, columns, pinned
   names, tags, persistent popups and valid selection. Registry lookup failure does
   not hide live runs: retain the recorded identity internally, expose null
   persistent ID with `registration_error` until exact confirmation, and never
   substitute a registration by name/path.
3. After complete namespace enumeration, C15 record-before-spawn and
   dead-before-remove rules provide the absence evidence. A saved intent with
   no discovered record becomes `stopped`, reason `start-unconfirmed`; a
   previously confirmed run now definitively absent becomes `stopped`, reason
   `ended`. Neither is restarted. This rule does not turn any discovered
   inadmissible record into absence evidence.
4. Acquired runs not claimed by saved topology go into **one freshly registered
   Recovered session after the original sessions**. Registration failure or
   pending registration leaves its persistent ID null and visible registry
   diagnostic. Old registrations remain untouched; the new session does not
   impersonate them. Classify the acquired set before scheduling registration.
   An exact restore looks up the original IDs and creates zero registrations.
   Extras share one new registration. Degraded recovery likewise needs only one.
   If two saved runs match and a third healthy run is present, all three must
   remain usable. Ship the all-live and extra-run slices together if the
   intermediate implementation cannot present all three safely.

   In checkpoint recovery, this includes a validated picker or transient
   popup that outlived the supervisor. A Files layout marker (`.sock.pending`)
   identifies its former UI role. Expire the request and keep the acquired
   process, including when the picker is the sole survivor. Its PID and run ID
   appear once in Recovered. Do not stop it or start a replacement pane. An
   exited temporary popup has no replay slot or stopped placeholder.
5. Restore inert pane-free tabs as `content_state: "inert"`,
   `inert_reason: "saved-without-live-target"`, not as pending pickers. Normal
   tabs use `content_state: "normal"`, `inert_reason: null`. A saved picker is
   never resumed and selecting an inert tab starts no shell. A persistent
   popup with a validated live run survives catalog removal; expose
   `catalog_state: "missing"` (otherwise `"present"`), its saved label and
   exact run. It stays usable/closable, but catalog-dependent launch/relaunch
   refuses until an explicit valid configuration exists. It is not a helper
   to kill or an implicitly replayable command.
6. Missing targets remain stopped placeholders only alongside at least one
   acquired live run. If **no live run is acquired, do not open a recovered
   window**. Check the private identity and build agreement first. Under the
   lifecycle lock, sweep expired terminal markers, confirmed stale Editor
   sockets and expired scrollback snapshots. Settle the validated private
   publisher temporary file and archive any safe checkpoint. Release the
   lifetime once the directory contains only eligible metadata and verified
   archives. Once the absence of live runs and safe release are established,
   continue the same bare launch with a fresh lifetime and window. An exact
   attach to the retired lifetime reports that it ended, rather than redirecting
   to a different window. Damaged, unsafe or uncertain records still refuse
   rather than treating uncertainty as absence. If release
   is blocked, report the path of the retained generation and blocking residue.
7. A sibling natural exit prunes its own live target but preserves recovered
   stopped siblings. The **last live exit still ends the local window under
   C8**; no placeholder-only window or persistence-retry owner remains.
   Explicit placeholder close removes only structural state and sends no Stop.
   No global-session or future remote empty-window policy is introduced.

Selection restoration takes no desktop focus. Malformed saved references
(missing/cross-parent IDs or a selected pane that is not its column's expanded
pane) invalidate the checkpoint; they do not enter a selection fallback.
Only a structurally valid saved selection whose target becomes unavailable
during live reconciliation chooses the first surviving structural target in
stored session/tab/column order; input remains disabled on stopped/inert targets and is never redirected to
another run merely because the old target vanished.

### Damaged, missing or over-capacity checkpoint

Checkpoint recovery depends on the private-record writer (`eon-t3fyd.14`).
A missing private record with surviving hosts, pending pairs included,
refuses all recovery before stopping any host (EON-C11) and leaves the hosts
running; do not backfill the record or guess per-host provenance. For checkpoint recovery, require the checkpoint's `active_build`
to equal **both** the reader's build and the independently validated private
`identity.active_build`. Any disagreement refuses with exit 1,
`checkpoint-build-mismatch`, reporting all three build identities and the
canonical path. The diagnostic tells the user to verify the build mismatch
and move the checkpoint aside before a fresh launch if recovery is needed.
The checkpoint stays untouched, even when no run survives. Header namespace
must match the targeted namespace root;
generation and `created_build` must match the private record. Once
`active_build` matches both the reader and the private record, this build owns
the file, so a namespace, generation or creation-build conflict is damage: it
takes the preserve-and-fresh path below, and the degraded `invalid` reason's
detail names the conflicting field. The checkpoint has no checksum, so refusing
here would let one changed byte block recovery permanently. Among header
identity checks, only the active-build mismatch above leaves the checkpoint
untouched.
A corrupt or ambiguous private identity refuses checkpoint recovery with exit 1,
`checkpoint-unavailable`, without guessing. A missing one refuses all
recovery, as above. Once lifetimes allocate independently of build (in-place
update S2b, `eon-t3fyd.3`), crash recovery admits the **recorded active build**,
even when `created_build` differs; generation is a lifetime, not a build digest.
This grants no cross-build takeover.

When degraded recovery replaces a valid, owned checkpoint with fresh flat
topology, create a same-directory hard link named
`recovery.checkpoint.preserved.<nonce>` to its original inode, without
overwriting an existing name. Sync the directory before publishing the fresh
checkpoint by temp-file write, file sync, rename and directory sync.
If preservation or its sync fails, leave the canonical file in place.
Keep the archive name and the verified source while a sync is pending. On
the next Start, verify the archive, source and private directory again and
retry the sync without creating another archive. If the source or archive
has changed, keep write refusal. Whenever recovery has a valid checkpoint,
carry forward the greater of its saved high-water mark and the largest acquired
terminal number. Initialize the live allocator from that same bound.
If terminal 8 was reserved and only 7 survives, the next
Start must allocate above 8. An acquired number above the saved bound also wins.

An unknown version means valid `EONR` magic and a readable version other than 1;
it or an unknown required section refuses with exit 1, `checkpoint-unavailable`,
leaving the file untouched. A corrupt checkpoint of a matching build takes
the preserve-and-fresh path. This includes bad magic, a truncated header and
a namespace, generation or creation-build conflict. If the reader cannot
decode the header, the private record must establish that its active build
equals the reader's. If the file cannot be read safely, refuse writes.
Missing-file and topology-plus-extra capacity cases retain the rules below.

After matching-build admission and safe full-set C15 acquisition, checkpoint
damage, missing required core state or topology-plus-extra capacity overflow uses the same
**degraded** path: publish all acquired live runs in a synthetic Recovered
session with fresh registration and an explicit diagnostic. Do not fabricate
original grouping. A missing or invalid lifetime identity refuses recovery
before acquiring a management lease, stopping a pending pair, or publishing
an identity.
More than 256 live runs or any C15 acquisition violation still refuses the
whole recovery, never truncates it.

Preserve a damaged, user-owned mode-0600 regular checkpoint by a no-overwrite rename to a
unique sibling `recovery.checkpoint.preserved.<nonce>`, syncing the parent. Keep it, never
delete it. Then commit a fresh checkpoint for the synthetic topology before
allowing new durable structure/Start. A missing file needs no rename. If
preservation or fresh commit fails, keep the diagnostic and write refusal;
never overwrite an unpreserved damaged file. Leave a symlink, FIFO, directory,
wrong-owner or non-0600 checkpoint at its original path. Keep its verified
live terminals accessible. Report the path, the specific problem and how to
fix the entry or move it aside. Each explicit Start rechecks storage before
registration, process launch or layout changes. If the entry is gone, rebuild
from the current live topology. If an archive rename already succeeded but
its sync failed, verify and sync that archive before treating the canonical
path as missing. Report the archive path after its sync succeeds.
Existing terminal input and reads, Inspect, navigation, close and Reserved
Stop remain available. Successful preservation and a fresh commit reopen
checkpoint-gated mutations in the current layout. New Starts also wait for
confirmed C38 registration. The recovery diagnostic and preserved path remain
visible for this window's lifetime.

If an ordinary checkpoint rename succeeds but the directory sync fails, Eon
reports `save unconfirmed`. The next explicit structural change checks the
private identity, the checkpoint file and its exact bytes, syncs the file
and directory, and checks them again. If any check or sync fails, Eon refuses
the request and keeps the same version pending. Selection and terminal input
remain usable.

If another file or different contents occupy the checkpoint path, Eon names
the path. Move that file to a location you control outside this generation's
runtime directory, then retry in the same window. If the path is absent and
the supervisor still owns the checkpoint, its writer republishes the exact
pending version, including optional sections. A file placed at the path in
the meantime is preserved. The structural change proceeds only after Eon
confirms the saved version.

A close/Stop can have a real process effect despite failed persistence. Report
exact stopped targets and durability. After a completed canonical Stop, the
CLI reports `checkpoint_cleared: false` whenever it lacks evidence of a durable
clear for that request, even if clearing succeeded. **No persistence-retry
supervisor remains.** Only unfinished process cleanup keeps C15's current
cleanup owner/lease and retry rules. A stale surviving checkpoint never starts
those stopped processes again. No one else's registration is removed.

### Stop completion and archive-only lifetimes (C15/C10)

A Stop reservation protects the CLI's observation, not its authority to Stop.
Use a short-lived per-generation reservation guard separate from the supervisor
lifecycle lock. The guard has a stable identity outside the generation
directory; hold it only for local validation, reservation publication, or
cleanup/reuse decisions, never across confirmation, control I/O, or process
waits. A path taking both locks takes the lifecycle lock first and only tries
the guard without waiting. A CLI holding the guard never acquires the
lifecycle lock. No path waits on a reservation record's lock.

After confirmation and before sending Stop to a supervisor reporting the known
checkpoint-aware EONW version, the CLI tries the guard without taking the
lifecycle lock, which the target supervisor still owns. For older or unknown
versions it sends the same Reserved Stop without establishing a reservation,
and cannot claim durable checkpoint clearance. It
revalidates the exact target and committed identity. It creates a new empty
private reservation record inside that generation directory and takes an
exclusive nonblocking `flock`
before releasing the guard. Do not replace another live reservation or an
unsafe record. Keep the same close-on-exec descriptor exclusively in the CLI
through inspection: no helper, child or supervisor inherits or receives a
copy. CLI death releases the lock. Unsafe or unverifiable reservation state, lock
contention or reservation setup failure does not suppress the otherwise
valid Reserved Stop: keep the existing endpoint identity validation, send
one request, and report `checkpoint_cleared: false` on `Stopped` if no
reservation was established.

Cooperating exit, attach/discovery and inventory cleaners and lifetime reuse
take the guard under the lifecycle lock before acting on the directory.
Guard contention defers cleanup or reuse. Validate the reservation record and
try an exclusive nonblocking `flock`: a held lock preserves the generation
and its evidence; a successful lock means a surviving record is no longer
reserved. Revalidate the name against the locked object before removing it
as part of normal cleanup. An unexpected lock or validation error is not
proof of release. An unlocked valid record does not otherwise block reuse.

Under the lifecycle lock, finish stopping the processes, close the writer to
new work and drain its completions. Unlink `recovery.checkpoint` (already
absent is acceptable) and sync the generation directory. If either operation
fails, keep `identity` through supervisor exit. The exit cleanup may remove
dead sockets but must preserve this evidence while the reservation is live.
After the clear and sync succeed, the stopping supervisor checks all entries
under the lifecycle lock and reservation guard. Allowed entries are its
verified supervisor sockets, eligible metadata, validated archives and the
reservation. With a valid empty reservation it writes the single byte
`0x01` to that file and keeps the identity while the reservation is held.
Without a reservation it releases metadata in the order below.
Other residue, guard contention or inspection failure keeps the metadata
and leaves the reservation unconfirmed. A completed process Stop still
returns the existing Reserved Stop bytes, `Stopped { generation, terminals }`,
then the supervisor finishes socket teardown.

An independent cleaner must enumerate the entire directory under both locks
and establish that
both supervisor sockets are absent or safely removed as dead. Apart from
`identity` and `eon`, every entry must match the archive writer's exact
preserved-name grammar and pass `lstat` as a user-owned mode-0600 regular
file, or be the verified orphaned reservation. All three release paths
revalidate the parent and inspected objects, unlink `eon` if present, unlink
`identity` last, and sync the generation directory. Launcher unlink failure
keeps the identity. An error syncing after identity deletion is reported
without recreating the record. Then remove the verified reservation and sync
the change, remove an empty directory, and retain any valid archives.
A live host, the canonical checkpoint, a temp or pending marker,
`snapshots/`, an unknown entry, or any inspection error blocks removal of
metadata. Only the committed identity establishes build occupancy. An
identity-less directory with archives or unknown residue occupies no build
regardless of its name. A malformed identity makes lookup fail.

After receiving `Stopped`, the CLI acquires the lifecycle lock without
holding `launch.lock`, then tries the guard. It reports
`checkpoint_cleared: true` only if the reservation still names its locked
file and contains exactly `0x01`, the original identity remains, both
supervisor sockets and `recovery.checkpoint` are absent, and all other
entries pass inspection. Sync the inspected directory, release the
reservation's flock while retaining its name, then release metadata and
remove the reservation under both locks. Missing or replaced evidence,
an unconfirmed marker, other residue, or a lock, cleanup or sync error
yields `false`. In that case remove only the CLI's own verified reservation
when possible. A surviving unlocked record is left for the next cleaner.

For example, the checkpoint unlink can succeed but its first directory sync
can fail, so Stop leaves `identity` behind. An older `window attach` using
the proposal's base cleanup treats the unfamiliar in-directory reservation
as unknown residue and keeps the directory and `identity`; the CLI reports
`false`. If another older build erases the evidence instead, a missing
directory or reservation still yields `false`. Neither case sends Stop
again.

## Proposed C10/C39 projection and outcomes

Apply the same authoritative snapshot fields to Inspect, `session ls --json`,
C39 initial/gap snapshots and live events; adapters do not invent states:

- Window `recovery: null | {state: "restored" | "degraded", reason: {code,
  detail}, preserved_path}`. Use `checkpoint-restored` for successful restore;
  degraded reason distinguishes absent, invalid, over-capacity or
  I/O failure. `detail` obeys the current bounded diagnostic limit;
  `preserved_path` is null unless preservation actually succeeded. Display paths
  use the existing CLI path convention, not a made-up raw-byte JSON encoding.
- Pane/popup `state: "live" | "stopped"`, and
  `stopped_reason: null | "ended" | "start-unconfirmed"`. All process endpoints
  are null unless independently validated live; saved endpoints confer no
  authority. Inert-tab and popup-catalog fields follow the schema above.
- `registration_error` remains registry-only. It is not overloaded with
  checkpoint, process, directory or catalog failures.
- Checkpoint, reader and private-record active-build disagreement: exit 1,
  `checkpoint-build-mismatch`, reporting all three build identities, with the
  checkpoint untouched.
- Pre-effect write refusal: exit 1, `checkpoint-unavailable`. A refused action
  whose required stopped-slot edit was not persisted reports
  `stopped-not-persisted` and exact stopped target IDs. Post-effect persistence
  failure: exit 1, `checkpoint-failed`, actual effects and durability as above.
  Syntax remains exit 2, missing target 3, unreachable/lost reply 4. `capacity`
  is the existing bounded-resource refusal, not silent clipping.
- C39 adds `recovery-degraded` and `checkpoint-failed` with the same bounded
  diagnostic, target/effect and durability data as the snapshot/reply. Live
  event loss is repaired by initial/gap snapshots, not reconstructed history.
  Current C39 STREAM boundaries remain: recovery or supervisor re-exec starts
  a new stream even if PID/generation is unchanged. Planned `updating` is not
  terminal-ended success.

EONW v53 carries the recovery fields and events. C39 retains its bounded,
chunked snapshot framing and C10 retains the 2 MiB wire-frame ceiling.
The checkpoint has its own format version and a separate 16 MiB disk bound.

## Shared checkpoint boundary and contract routing

Crash recovery and the Update exchange share the EONR v1 topology core.
Only the private Update exchange carries the required `update` section with
transient popups, a pending picker, attention, recency, allocator ranges and
mutation-deduplication results. The on-disk recovery writer preserves unknown
optional sections. A reader refuses an unknown required section or an active
build mismatch. Crash recovery never replays input, commands or historical
events. Update admission and transfer of live leases remain subject to C11.
Before target window admission (S5a), the public Commit endpoint remains
unsupported. An internal cross-build Commit on a checkpoint-enabled window
receives an EONU v1 refusal from the current supervisor before any handoff.
The target's checkpoint save cannot be confirmed at this boundary. The
current supervisor continues serving the window and its terminals.

Amend C15/C33 for checkpoint/reconciliation; C8 for explicit consistency with
last-live exit, not a new empty-window exception; C10/C39 for shared projection
and outcomes; C17/C18 for durable structural action and no picker replay;
C38 for exact registration reconciliation. **C42 is already Planned on edge**:
a validated checkpoint restores tab launch-directory bytes, from which C42
derives worktree usage by resolving symlinks/`..` and checking equality or
containment within the worktree. There is no stored worktree/session tie.
A flat/degraded projection that lost those directories cannot certify that
no former tab used a worktree. This is a limitation of recovered evidence,
not a new removal gate: retain C42's current visibility limits, including its
exclusion of synthetic recovered tabs and no-window behavior with
`window_checked: false`. Do not claim that degraded recovery protects the old
worktree usage or reconstruct missing launch directories from process guesses.
Valid restoration makes original tabs/directories available to C42's existing
addressed-window check; no scan of other windows or new fail-closed removal
policy is added here. Session
registration Forget is unrelated and stays outside 2b; this draft adds no
Forget policy.
No new contract ID is allocated. Existing proofs keep their recorded scope.

## Acceptance matrix

PR #13 carries the production implementation and the validation record
for its candidate revision. The rows below define the acceptance observations.
Checkpoint cases require the landed and validated `eon-t3fyd.14` private
identity writer.
Implementation records exact revision/component/protocol versions, isolated
installed platform, commands, artifacts and observed identities/counters.

| ID | Required observation |
| --- | --- |
| R1 | Three registered sessions, tabs/columns, pin, tag, popup and selection survive exact supervisor SIGKILL and separately exit without Stop; identical run/PID/start identities and advancing counters |
| R2 | Crashes before intent commit, before record creation, after empty record creation, after Ready and after confirmation; absence evidence vs whole-set unsafe-record refusal; no duplicate Start. For a temporary popup, pause after rename but before directory sync and observe zero management records and spawns. Successful sync permits one Start. |
| R3 | A damaged private regular checkpoint is archived before replacement; a missing checkpoint is rebuilt. An unsafe entry stays untouched and the diagnostic gives its path and remedy. After repair, the same window rechecks the file, preserves a valid original before replacing its layout, and can Start once the checkpoint and registration are confirmed. Retrying archive sync retains the original inode and bytes in one archive. Independently verified runs remain usable throughout. |
| R4 | Valid topology plus extras exceeds capacity: same degraded path; too many live runs refuses whole set; no truncation, loss or extra Stop |
| R5 | Restored ended/start-unconfirmed placeholders, inert tabs and catalog-missing live popups; the sole surviving Files picker keeps its PID/run in Recovered with no replacement pane; no picker/command replay; close placeholder sends no Stop |
| R6 | Sibling exit preserves stopped slots; final live exit ends window; no-live acquisition opens no recovered window and preserves diagnostic |
| R7 | Inject failures at file write/fsync/rename/parent-sync and registry-then-checkpoint; report real effects/durability; stale worker/picker completion cannot republish after Stop |
| R8 | Every enumerated structural action commits before success; selection coalescing bounded under continuous changes; control-loop I/O, Inspect and Stop stay serviceable |
| R9 | Full/partial Stop reports the exact stopped targets; only unfinished process cleanup retains a retry owner. Pause publication after rename and verify Stop drains it before unlink or reply. With a live supervisor holding the lifecycle lock, verify the CLI can establish its reservation and send one Stop without waiting for that lock; assert the existing Reserved Stop reply bytes. Contend the reservation guard and verify one Stop still succeeds, with `checkpoint_cleared: false`. Inject failure of the first directory sync after checkpoint unlink, run the older attach cleaner, and verify it retains the directory and `identity` because of the unknown reservation; the CLI reports `false`. Separately verify `false` if the directory disappears, the reservation is missing or foreign, or the CLI's proof sync fails. The durable clear with an intact reservation and empty or validated archive-only residue yields `true`. In an archive-free durable clear, pause the CLI after `Stopped` and before inspection. Confirm the supervisor has torn down its sockets and released the lifecycle lock. Run a cooperating cleaner and verify it gets that lock but defers because of the CLI's `flock`. Start through the normal Workspace path with the same active build and prove it selects the original lifetime, defers reuse and releases both locks without creating another lifetime. Reap the probe and then kill and reap the CLI. Verify the next cleaner removes the generation and reservation and the actual active build can be allocated again. No CLI result is expected from the killed process. Each case sends at most one Stop; no new wire fields or persistence retry owner. |
| R10 | Invalid/missing/mixed run kinds and fields, confirmation crash before/after commit, duplicate/cross-session refs, wrong generation, exhausted revision/IDs/size, replacement local-ID ranges and terminal intent high-water. Exercise a real next Start with the saved high-water above and below the highest acquired number. Neither case reuses an ID. |
| R11 | Registry pending/failure/retry preserves exact IDs and old registrations; extras follow originals. After a failed List, select each member in turn and verify that its rejected Start submits only its Lookup or Register. A Register failure without a reserved ID waits for explicit retry. A pending registration refuses Start with a retry message and leaves the panes alone; Start after confirmation succeeds. Lost launch-directory evidence cannot certify C42 worktree non-use. |
| R12 | Inspect/list, initial/gap/live C39 projection and exit codes agree; null stopped endpoints, distinct diagnostics, fresh STREAM and no event/input replay |
| R13 | Shared v1 envelope review with Update owners; unknown optional section survives a rewrite unchanged; unknown required section/version refuses without touching the file; checkpoint/reader/private-record active-build disagreement refuses without preserve-and-replace; creation A / active B once lifetimes allocate independently of build (in-place update S2b, `eon-t3fyd.3`) admits reader B and refuses reader A; independent Update transition/dedup proofs remain pending and cannot be claimed by 2b proof |
| R14 | Missing private identity with surviving hosts, pending pairs included, refuses recovery, backfills nothing and leaves every host running; corrupt/ambiguous private identity refuses; with a matching active build, a namespace/generation/creation-build conflict is damage (R10) and takes preserve-and-fresh with the conflicting field named, never refuse-untouched |
| R15 | Malformed selection rejects the checkpoint; valid selection lost during reconciliation uses deterministic fallback without input redirection; malformed encodings, lengths, presence/kind tags, ID grammars and pin/tag bounds reject; unknown optional sections survive every successful rewrite byte-for-byte |

## Reference and verification notes

PR #2 is closed/superseded; its source at
`610b053c184f66144b75bcc9b73dc44f44a2561e` is reference for topology/checkpoint
ideas only, not imported implementation or transferable proof. Current edge
C10/C11/C15/C33/C38/C39/C42 and the owning beads take precedence over that
prototype and the previous draft. The [remote plan](REMOTE-WORKSPACES.md)
sequences 2b before SSH attach and later takeover. The implementation exercises
private test lifetimes and an isolated installed desktop. [PR #13](https://github.com/Yazelix/eon/pull/13)
records the candidate revision, review and platform results.
