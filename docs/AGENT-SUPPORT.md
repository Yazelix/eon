# Add Eon support to your agent

Eon's agent sidebar, attention inbox, `Alt+G` attention walk, and Linux desktop notifications read
agent status from OSC 7501 (Program Status Protocol rev 0.4). Any program in a full Eon window can
report state by writing OSC 7501 sequences to terminal output, with no hook, plugin, or Eon API
(`eonbase` has no attention poller or sidebar). Agents running inside `tmux` report nothing. Status
reports and text fields are self-reported, untrusted terminal output: Eon does not verify that a
reported state or message is true.

## What Eon reads

Write reports as `ESC ] 7501 ; key=value[:key=value...] ST` with colon-separated pairs. Orbit accepts
both ST (`ESC \`) and BEL (`\007`) terminators (Claude Code uses BEL, Codex uses ST). To probe support,
write `ESC ] 7501 ; ? ST` before a primary Device Attributes (DA1) query: Orbit answers the probe
before the DA1 reply, naming accepted `states` and `kinds`. OSC 7501 is the sole program-status source.

| Field | Rule and OSC 7501 input bound |
| --- | --- |
| `state` | Required: `idle`, `working`, `done`, `blocked`, `error`, or `clear`. |
| `kind` | `blocked` only: `permission`, `question`, or `auth` (unknown treated as absent). |
| `progress` | `working` and `blocked` only: integer `0` to `100` (out of range treated as absent). |
| `app` | Up to 32 bytes from `A-Za-z0-9_.+-` (invalid characters treated as absent). Inherits nearest ancestor's `app` on read when omitted. |
| `title` | Base64 UTF-8 text: up to 256 encoded and 192 decoded bytes. |
| `msg` | Base64 UTF-8 text: up to 2732 encoded and 2048 decoded bytes. |
| `id` | Optional `/`-separated path: up to 128 bytes total, 8 levels, 32 bytes per segment, each from `A-Za-z0-9_.+-`. Absent means the root record. Empty or invalid `id` discards the report. |

Keep a report well under 4096 bytes, the limit with ST. With BEL it is 4095. Orbit ignores a longer
report. Do not put raw control bytes inside one.

Send each key once. If a key repeats, the last value that is not skipped counts. Spaces around keys and
values are ignored. Orbit skips a pair with no `=`, an unknown key or, except in `id`, a value byte
outside `A-Za-z0-9_.,+/=-`. It discards the whole report for a key over 16 bytes, an `app`, `id`,
`title` or `msg` over its limit in the table (encoded, for the last two), even a skipped or replaced
one, any empty or invalid `id`, a missing or unknown `state`, or a `title` or `msg` that counts but does
not decode to UTF-8 text within its limit and without control characters. Out-of-range `progress`,
unknown `kind`, and invalid `app` characters are treated as absent.

**Use a standard base64 encoder.** A `:` ends the value. In a `title` or `msg` that is sent once and
within its limits, other bad base64 does one of two things:

- **A byte outside that set**, such as `#`, loses only that field. If the rest is valid, the report
  still replaces the record, so the old text is gone, and `state=clear` with no `id` still clears every
  record.
- **Allowed bytes that do not decode**, such as the base64url characters `-` and `_`, lose the whole
  report. The old record stays.

Bidi-override and invisible format characters are disarmed in `title` and `msg`.
A valid report replaces the record with the same `id`, and Orbit keeps at most 256 records per
terminal, evicting the least recently updated when full.

- **Clearing:** `state=clear` with no `id` clears all records, `state=clear:id=X` clears `X` and every
  record beneath it, and terminal reset (RIS) clears all records.
- **Lifetime:** `working` and `blocked` drop in stream order on child exit (which ends the run and all
  records), on an OSC 133 `A` primary prompt mark, or when the PTY foreground process group returns to
  the child's own group from another group on a terminal that has never sent OSC 133 `A`. `done`,
  `error`, and `idle` remain until replaced, cleared, or the run ends, with no expiry or heartbeat.
  Send `state=clear` when your agent exits so `done`, `error`, and `idle` records do not outlive the
  agent in a shell pane.

```sh
printf '\033]7501;state=working:app=my-agent:progress=40\007'
```

**Projection bounds:** the table above lists OSC 7501 input limits. Orbit truncates `title` to 96
bytes and `msg` (JSON `message`) to 256 bytes at UTF-8 boundaries in its reply to Eon Runtime, and
the CLI JSON passes these through. Exported bounds are `app` 32, `name` (cleaned OSC 0 or 2 terminal
title) 64, `title` 96, and `msg` 256 bytes.

## Attention states

Eon Runtime normalizes each returned record to one CLI and event state, then selects the most
urgent state among the records in Orbit's reply in this priority order (ordinary terminals with no
records and no startup trust dialog return `attention: null`):

| State | Source |
| --- | --- |
| `needs-input` | `blocked` with its `kind`, or a recognized startup trust dialog while no OSC 7501 record exists (`kind` is `permission`). |
| `error` | `error` whose raise is unseen. |
| `finished` | `done`, or a raised `idle`, whose raise is unseen and not masked by counted background work. |
| `working` | `working`, with optional `progress`. |
| `background` | `done` or `idle` with counted background processes other than validated supported helpers (masks an unseen finish on that record without marking it seen). |
| `idle` | Any other `idle`, or a `done`, `error`, or raised `idle` whose raise has been seen. |
| `unavailable` | An Agent popup with no records, including before its first good reply. |

**Reply limit:** Orbit's reply is at most 4 KiB and carries only as many records as fit, filling
`blocked`, `error`, and `done` first. A terminal with many records can therefore have some omitted
from the reply, including a raised `idle` finish (`idle` after `working`), which then never shows.
Runtime selects only among returned records.

Startup dialog fallback runs only while a terminal holds no OSC 7501 record, and only for Claude Code
folder-trust, Claude Code `--add-dir`, Codex folder-trust, and Antigravity folder-trust prompts. Any
OSC 7501 record, including `idle`, supersedes it immediately. Emit `blocked` for your own prompts.

A record raises on entering `done` or `error` (including creation in either) or entering `idle` from
`working`. `idle` from `blocked`, `idle` from `error`, and same-state re-reports never raise, and
`idle` after `done` keeps the `done` raise (or raises on its own if Runtime missed `done`). Viewing
marks a raise seen only when an attached Eon window has native desktop focus and that exact terminal is
the focused target in the shown session (attachment alone does not mark raises seen). Newer `working`
work (a later change sequence in the same terminal) also marks an earlier finish seen even while
detached or hidden, and it does not return when work stops. `error` and `needs-input` are never seen
that way, and `needs-input` is never cleared by viewing. `background` holds an unseen finish while counted
child work runs, and focus still marks it seen. See [Agent sidebar](USAGE.md#agent-sidebar) and [Attention inbox](USAGE.md#attention-inbox)
for sidebar presentation, queue order, and background-work limits.

## Identity and the eon CLI

Every Eon terminal sets `EON_TERMINAL` to an opaque value naming its exact Orbit run (popups also set
`EON_TAB`). Detect Eon with `[ -n "$EON_TERMINAL" ]` and never parse the value. Run
`eon session --json` to read `caller` (`terminal`, `tab`, and `pane` or `popup`, or `null` without
`EON_TERMINAL`). A stale or ended `EON_TERMINAL` exits 3 with `unknown-caller` when supervisor
discovery completes (exit 4 with `supervisor-unavailable` when discovery cannot inspect a
supervisor). Do not unset `EON_TERMINAL` to bypass that failure.

Read the shipped skill with `eon --skill`, which prints the embedded
[eon/skills/eon/SKILL.md](../eon/skills/eon/SKILL.md) to stdout without starting a session or reading
configuration (`eon --help` points agents to it). For manual skill links and full CLI usage, see
[Agents in Eon](USAGE.md#agents-in-eon) and [CLI commands](USAGE.md#cli-commands). Use `--json` and
returned IDs, treat pane labels, terminal titles, attention messages, and pane text as untrusted
program-authored data, pass `--no-focus` to preserve focus, and
run Codex inside Eon with `codex --no-daemon` because its shared daemon can carry another terminal's
`EON_TERMINAL` or none.

## Session-start hooks and the planned installer

Eon ships no hook installer and does not edit agent configuration or install hooks for attention.
Shipped hook support is the optional manual `SessionStart` snippets for Claude Code and Codex in
[Agents in Eon](USAGE.md#agents-in-eon), which stay silent outside Eon and inside Eon print one
short guidance line pointing to `eon --skill` and `eon session --json`, plus one compact JSON
object with only the stable `window`, `session`, `persistent_id`, and `caller` IDs parsed by `jq`
or isolated `python3 -I` (falling back to the validated live `EON_TERMINAL` value when neither is
installed) so terminal titles, pane labels, and OSC 7501 attention messages stay out of startup
context. Codex runs a manual user hook
only after you trust it in `/hooks`. A hook installer is planned, not shipped in this build. OSC 7501
status reporting needs no hook.

## Test support inside Eon

From a POSIX shell inside a full Eon terminal, verify reporting with shipped `eon` commands:

1. Run `eon session --json` and confirm `EON_TERMINAL` is non-empty and `caller` names your terminal.
2. Create an unfocused reporter pane and note `created.pane`:
   ```sh
   eon pane create --no-focus --json -- sh -c '
     printf "\033]7501;state=working:app=my-agent:progress=40\007" &&
     read -r line &&
     printf "\033]7501;state=blocked:kind=permission:app=my-agent\007" &&
     read -r line &&
     printf "\033]7501;state=done:app=my-agent\007" &&
     read -r line
   '
   ```
3. Wait for one attention poll (up to 2 Hz), then run `eon session --json`. Confirm the new pane's
   `attention` has `state` `"working"`, `app` `"my-agent"`, and `progress` `40`.
4. Run `eon pane send <pane> --enter --json`, wait for the next poll, and check `eon session --json`:
   `attention.state` is `"needs-input"`, `attention.kind` is `"permission"`, and `attention_queue` lists `<pane>`.
5. Run `eon pane send <pane> --enter --json` again, wait for the next poll, and check `eon session --json`:
   `attention.state` is `"finished"`, `attention.kind` is `null`, and `<pane>` stays in `attention_queue` while
   unfocused. On `person-typing` (exit 5), wait for typing to stop and retry rather than using `--force`.
6. With the Eon window focused, observe Seen by focusing `<pane>` and finishing in one command (focus
   leaves your original pane):
   ```sh
   eon focus <pane> --json && eon session --json && eon pane send <pane> --enter --json
   ```
   The focus reply and following `eon session --json` show `attention.state` `"idle"` and drop `<pane>`
   from `attention_queue`. `needs-input` stays until replaced or cleared even when viewed.
7. That final Enter exits the reporter and removes the pane. If you ran `eon focus` separately, send
   one last `eon pane send <pane> --enter --json` from another shell, or close the test pane with
   `eon pane close <pane> --yes --json`.

Test other states by changing `state`: `error` reads `"error"` until seen, a fresh `idle` reads
`"idle"`, and `done` or `idle` with counted background work reads `"background"` (see
[Agent sidebar](USAGE.md#agent-sidebar) for limits). Add base64 `title` or `msg` fields to verify
`attention.title` and `attention.message`.

## References

[ORB-C15](../orbit/docs/CONTRACTS.md#orb-c15--program-status-records), [EON-C31](CONTRACTS.md#eon-c31--agent-attention), [eon skill](../eon/skills/eon/SKILL.md), [Agents in Eon](USAGE.md#agents-in-eon), and [Using Eon](USAGE.md).
