# 6. Attention: reported state becomes a useful signal

Verified source: `7acffda4be3e8503e9d992d5ac8a8223ea36fa61`.
<!-- owner-only:start -->
**Owner only.** Budget: idea 4 minutes, commands 3, code 6, critic 4, explain it back 3.
<!-- owner-only:end -->

## The idea

With several agents running, you need to know who needs input and who finished.
Runtime's attention owner polls program status off the request path. Orbit
owns the status records; Runtime derives what has finished, what needs input
and what the person has seen. The sidebar groups reporting terminals by tab
([attention.rs:1](../../runtime/crates/eon-runtime/src/attention.rs),
[docs/USAGE.md:1181](../USAGE.md)).

An agent that supports the Program Status Protocol writes a structured
**OSC 7501** report through its terminal output, including a state such as
`blocked`. OSC is a terminal control-message family. Orbit validates the
report and stores the record; Runtime reads it through Orbit's
management interface. Ordinary English output does not set Blocked
([ORB-C15 Consumer](../../orbit/docs/CONTRACTS.md#orb-c15--program-status-records),
[ORB-C15 Result, “Reports”](../../orbit/docs/CONTRACTS.md#orb-c15--program-status-records),
[ORB-C15 Result, “A valid report replaces the record”](../../orbit/docs/CONTRACTS.md#orb-c15--program-status-records),
[orbit/docs/BEHAVIOR.md:1212](../../orbit/docs/BEHAVIOR.md)).

The program's reported state and the displayed attention state differ. A
reported `Blocked` becomes NeedsInput. An unseen error becomes Error. Done or
Idle with background processes becomes Background. An unseen finish becomes
Finished when background work does not mask it. These are explicit cases in
one function, rather than a promise that Eon understands an agent's prose
([attention.rs:205](../../runtime/crates/eon-runtime/src/attention.rs)).

A **raise** here records a change that may need attention, including whether
the person has seen it. Keeping change time separate from poll time lets the
owner retain the event's time while observing it again
([attention.rs:184](../../runtime/crates/eon-runtime/src/attention.rs),
[attention.rs:194](../../runtime/crates/eon-runtime/src/attention.rs)).

## Run it

From the repository root, in Nushell:

```nu
^nl -ba runtime/crates/eon-runtime/src/attention.rs | ^sed -n '192,218p'
^nl -ba docs/USAGE.md | ^sed -n '1181,1230p'
```

## What to look at

Read the `match` cases in order. The Background case precedes the Finished
case. In the user documentation, find `status stale` and `status unavailable`:
absence of a fresh report is a condition the UI describes, not confirmation
that the agent has stopped
([attention.rs:207](../../runtime/crates/eon-runtime/src/attention.rs),
[docs/USAGE.md:1218](../USAGE.md)).

<!-- under-the-hood:start -->
<details>
<summary>Under the hood: code walkthrough (optional)</summary>

## Read the code

Walk [attention.rs:192-218](../../runtime/crates/eon-runtime/src/attention.rs):

- Lines 192–198 define the stored record: the program's report, the first
  observation time for its change, an optional raise and notification state.
- Lines 200–205 introduce normalization: take a record and a fact about
  background processes, then return an attention state with its ordering time.
- Line 206 keeps a raise only when it is unseen. `filter` removes the other
  case; it does not modify the stored record.
- Lines 207–209 prioritize blocked input and an unseen error.
- Lines 210–212 show Background for Done or Idle when background work remains.
- Line 213 shows Finished for Done or Idle with an unseen raise after the
  earlier cases have failed.
- Lines 214–218 keep Working, then default to Idle. Each case also returns a
  timestamp. The caller uses normalized state when choosing the most urgent
  record at [attention.rs:357](../../runtime/crates/eon-runtime/src/attention.rs).

The Background ordering is worth explaining aloud. “The agent reported done”
does not imply “the processes associated with its terminal are finished.” The
user docs describe Linux-only measured helper exemptions and a limit: work inside
an exempt REPL without a child process cannot be distinguished by that observation.
EON-C31 labels this helper interpretation Candidate, awaiting installed proof
([docs/USAGE.md:1211](../USAGE.md),
[EON-C31 Status](../CONTRACTS.md#eon-c31--agent-attention)).

</details>
<!-- under-the-hood:end -->

## The hardest question

> “How do you know the agent needs help rather than guess from its output?”

Point to the reported states and the normalization function. The sidebar can
display the needs-input question and label stale or unavailable reports. It
does not certify that an agent's claimed success is correct. Program reports,
titles and attention text remain untrusted data, and background-process
observation has named limits. The Linux helper interpretation remains Candidate,
awaiting installed proof
([docs/USAGE.md:1218](../USAGE.md),
[SECURITY.md:54](../../SECURITY.md),
[docs/USAGE.md:1211](../USAGE.md),
[EON-C31 Status](../CONTRACTS.md#eon-c31--agent-attention)).

<!-- owner-only:start -->
## Explain it back (owner only)

Walk through three reports: Blocked; Done with background work; Done with an
unseen raise and no background work. Name the displayed state and explain why
none proves the task's result is correct.
<!-- owner-only:end -->

## Going deeper

- [Agent attention, EON-C31](../CONTRACTS.md#eon-c31--agent-attention).
- [Sidebar behavior, docs/USAGE.md:1181](../USAGE.md).
- Next: [managed agents](07-managed-agents.md).
