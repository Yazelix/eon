# 8. Updates: installation and live work have different owners

Verified source: `7acffda4be3e8503e9d992d5ac8a8223ea36fa61`.
<!-- owner-only:start -->
**Owner only.** Budget: idea 4 minutes, commands 3, code 6, critic 4, explain it back 3.
<!-- owner-only:end -->

## The idea

An **installation** selects the executable for fresh launches. A running window
already has a supervisor and terminal processes. EON-C41 separates package
maintenance from live adoption: installation selection does not replace the
controller of existing work. Its Running work clause says Check, refusal,
failure and successful selection do not stop/re-exec a supervisor, replace
Venus or move terminals ([EON-C41 Result, “Running work”](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance)).

Package maintenance has implemented slices for Nix profiles and installer-owned
Linux prefixes. Nix is the package build/composition system; a profile selects
installed packages, and a prefix is an installation directory. The contract's
overall status remains Planned, with those
slices listed. Full in-place Update remains planned in the current usage
documentation. Do not describe a completed package update as proof of live
controller adoption ([EON-C41 Status](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance),
[docs/USAGE.md:1438](../USAGE.md)).

A subtle case arises inside an older window. Its internal command directory
can still name the window's build, while the person's external PATH selects a
newer installation. The **handoff** function sends untargeted package
maintenance to an external launcher, with a guard against handing off twice.
The process it replaces is this maintenance CLI, not the workspace supervisor
([update.rs:228](../../eon/crates/eon/src/update.rs),
[EON-C41 Result, “One target”](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance)).

Workspace commands do not hand off: a pane in an Eon window has that window's
own `eon` first on PATH, so after a profile refresh `eon window reload` run from
a pane runs the old binary; reloading presentation must call the profile's
`eon`: `~/.nix-profile/bin/eon window reload default` (the plain Nix profile
path is `~/.nix-profile` on macOS too)
([sessions.rs:2796](../../runtime/crates/eon-runtime/src/sessions.rs),
[managed_environment.rs:2527](../../runtime/crates/eon-runtime/src/managed_environment.rs),
[managed_environment.rs:3068](../../runtime/crates/eon-runtime/src/managed_environment.rs),
[docs/USAGE.md:1652](../USAGE.md),
[docs/DISTRIBUTION.md:226](../DISTRIBUTION.md)).

## Run it

From the repository root, in Nushell. Read the mechanism and its live-work
boundary; no installation changes in this exercise:

```nu
^nl -ba eon/crates/eon/src/update.rs | ^sed -n '238,275p'
^nl -ba docs/CONTRACTS.md | ^sed -n '9601,9609p'
```

## What to look at

Find the configured-target early return, the `HANDOFF_MARKER` check in
`maintenance_launcher` and `command.exec()`. Then read “installed for fresh
launches” in the contract. The caller's `exec` is a process replacement, but
it is not replacement of the window's Runtime
([update.rs:238](../../eon/crates/eon/src/update.rs),
[update.rs:271](../../eon/crates/eon/src/update.rs),
[EON-C41 Result, “installed for fresh launches”](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance)).

<!-- under-the-hood:start -->
<details>
<summary>Under the hood: code walkthrough (optional)</summary>

## Read the code

Earlier guards restrict handoff to an untargeted internal launcher: `handoff`
returns early unless `started_in_session_bin` holds and no explicit target
flag is present ([update.rs:229-237](../../eon/crates/eon/src/update.rs),
[update.rs:258](../../eon/crates/eon/src/update.rs)). Walk the remaining
[update.rs:238-275](../../eon/crates/eon/src/update.rs):

- Lines 238–242 retain normal processing when update configuration already
  supplies a target. A configuration error propagates instead of guessing.
- Lines 243–245 prepare guidance and select an external launcher through
  `maintenance_launcher`, which refuses a second handoff whenever
  `HANDOFF_MARKER` exists at lines 270–275. This bounds a possible launcher
  loop. The `external_launcher` helper defines the detailed PATH checks at
  [update.rs:281](../../eon/crates/eon/src/update.rs).
- Lines 246–250 forward the arguments, set the marker and remove the named
  build-locator environment variables. The receiving package should supply
  its own component paths.
- Lines 251–255 call `exec`. On success, the CLI process continues as the
  chosen launcher. On failure, return a selection error naming it.

This function explains maintenance routing. It does not alone establish every
installer cancellation, trust or rollback property; EON-C41 names those other
obligations and its proof records ([EON-C41](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance)).

</details>
<!-- under-the-hood:end -->

## The hardest question

> “Can you update Eon without killing or silently replacing the work?”

EON-C41 requires preserving running work during installation selection, but
its overall status remains Planned
([EON-C41 Result, “Running work”](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance),
[EON-C41 Status](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance)).

Recorded live-work proof covers Nix-profile installs; prefix and native macOS
Install/HTTPS proof remain open
([EON-C41 Proof, “2026-11-08 isolated Linux observation”](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance),
[EON-C41 Proof, “Prefix and native macOS Install/HTTPS proof remain open”](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance)).

Full in-place Update remains planned. Presentation reload replaces only Venus,
not the whole Runtime/terminal set
([docs/USAGE.md:1438](../USAGE.md),
[EON-C1 Result, “EON-C11 Reload may replace only Venus”](../CONTRACTS.md#eon-c1--exact-compatible-component-launch)).

<!-- owner-only:start -->
## Explain it back (owner only)

An old window reports a successful package update. Explain why its running
version badge (the version label in the bottom hints bar) can remain old,
which process the handoff replaced, and what you still cannot claim about
live adoption ([docs/USAGE.md:847](../USAGE.md)).
<!-- owner-only:end -->

## Going deeper

- [Installation update ownership, EON-C41](../CONTRACTS.md#eon-c41--installation-update-ownership-and-provenance).
- [User-facing update behavior, docs/USAGE.md:279](../USAGE.md).
- Next: [security boundaries](09-security-boundaries.md).
