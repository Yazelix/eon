# eonbase terminal scale: 100 → 1k → 10k (eon-uu133.1)

Single run, 2026-12-07, Eon `edge 851e5bb3` (`eon 0.1.29`, release build), harness
`lab/bench/eonbase_scale.py` as first committed (schema `eonbase-scale/1`). Every step tore
down cleanly (`cleanup_survivors = 0`).

The harness has since been tightened after review (schema `eonbase-scale/2`). A row is now
`ok` only when the live inventory (Orbit hosts, Bend workers, started shells) equals
`reached_n`. A detach counts only once the probe host releases the client's fd within 5 s.
Capacity stops are `limit`, and anything unrecognized is `error`, which exits 1.

The large rows below ran on `eonbase-scale/1` and were not re-run, so they do not prove
these stricter checks. Their recorded fields are consistent with them: host, worker and
shell counts equal `reached_n` in all ten rows, detach p95 is at most 0.80 ms, and both
stops carry a recognized tag. A bounded smoke of the `eonbase-scale/2` harness on yu-server
exercises the checks themselves. It used 4 terminals per track and mode, plus an injected
error run, and its receipt is in the bead's proof record.

## What was measured

eonbase hosts exactly one terminal by design: in eonbase mode EONW refuses topology
actions such as `pane create` (`docs/ARCHITECTURE.md:130-132`). "N terminals in one
eonbase" therefore has two honest readings, and both are reported:

- **supervisor**: one `eon` supervisor (Venus replaced by a stub) holding N panes created
  one at a time with `eon pane create --no-focus --json`.
- **orbit**: N standalone `eon-orbit serve` hosts, each one eonbase terminal without its
  window. This is the per-terminal cost floor.

Lucca ruled on 2026-12-07 that these two tracks satisfy the bead's acceptance:
the supervisor track (256 cap) and standalone Orbit hosts (~3,895 at the default
`kernel.pty.max = 4096`), with both numbers reported.

Modes: **idle** runs `sleep 86400`. **active** runs a bash loop printing one ~25-byte line,
then `read -t 0.5`, so about 2 lines/s per terminal. Terminal 1 echoes input and is the
probe pane in both modes.

Metrics per step, after a 5 s settle:

- RSS and PSS of Eon processes (supervisor, `eon-orbit` hosts, Bend workers) from
  `smaps_rollup`, divided by live terminals. Shells are reported separately.
- CPU % over a 5 s `/proc/<pid>/stat` window; 100 % is one core.
- Input-to-echo latency over 200 probes: an ORBS paste to the probe pane, timed until the
  frame containing its `EONACK` arrives.
- Attach (Hello → first frame) and detach (close → host fd released), median and p95 of 5
  cycles.

## Machine and commands

| | |
|---|---|
| Host | yu-server (shared build box, run under its job lock) |
| CPU | Intel Xeon Gold 5220R @ 2.20 GHz, 96 threads; run pinned to 48 (`taskset 0-47`), `nice 19` |
| RAM | 251 GiB; job scope `MemoryMax=64G`, `MemorySwapMax=0` |
| Kernel | Linux 6.18.24 x86_64; `pid_max` 4194304; `kernel.pty.max` **4096** |
| `RLIMIT_NOFILE` | soft 524288 / hard 524288 inside the dev shell (login shell soft is 1024) |
| Commit | `851e5bb3` + this harness |

Build and stage the package layout. Eon launches Orbit by absolute path, and
`eon-orbit` finds its worker under `../libexec`. `eonbase` must keep that file name,
because `eon` picks eonbase mode from `argv[0]`.

```
nix develop -c cargo build --release --locked -p eon -p eon-orbit
mkdir -p "$DIST/bin" "$DIST/libexec/eon-orbit"
install -m 755 "$CARGO_TARGET_DIR/release/eon" "$DIST/bin/eon"
install -m 755 "$CARGO_TARGET_DIR/release/eon" "$DIST/bin/eonbase"
install -m 755 "$CARGO_TARGET_DIR/release/eon-orbit" "$DIST/bin/eon-orbit"
install -m 755 "$(find "$CARGO_TARGET_DIR/release/build" -type f -name eon-orbit-worker -print -quit)" \
  "$DIST/libexec/eon-orbit/eon-orbit-worker"
```

Run it on the remote box only, with `$DIST` an absolute path, under the job guards (one
job at a time, a memory-capped user scope, `nice`, pinned CPUs, a 2 h timeout). Keep
`TMPDIR` short: each terminal's socket path must fit the 108-byte Unix socket limit.

```
flock ~/eon-work/.lock \
  systemd-run --user --scope --expand-environment=no -p MemoryMax=64G -p MemorySwapMax=0 -- \
  timeout -k 60 7200 nice -n 19 taskset -c 0-47 \
  nix develop -c env TMPDIR=/tmp/uNNNN python3 lab/bench/eonbase_scale.py \
    --eon "$DIST/bin/eon" --eonbase "$DIST/bin/eonbase" --orbit "$DIST/bin/eon-orbit" \
    --commit 851e5bb3 --steps 100,1000,10000 --modes idle,active --tracks supervisor \
    --out-json "$JOB_DIR/out.json"          # then again with --tracks orbit
```

`--expand-environment=no` stops `systemd-run` from expanding `$VAR`s in the harness
arguments. The driver also measured the job's disk use every minute, stopping the scope past 30 GB
of job data, and removed the job directory and scope on exit.

Defaults: `--probes 200 --attach-cycles 5 --cpu-window 5 --settle 5`. The harness exits 2
on any OS but Linux and 3 on the maintainer laptop, before it spawns anything. It is
Linux-only by an approved Rule 12 exception (Lucca, 2026-12-07); there is no macOS port.

## Results

| Track / mode | N reached | Eon RSS / term | Eon PSS / term | Eon CPU % | Echo p50 / p99 ms | Attach / detach ms |
|---|---:|---:|---:|---:|---:|---:|
| supervisor idle 100 | 100 | 6.90 MiB | 862 KiB | 8.3 | 5.09 / 6.45 | 4.29 / 0.66 |
| supervisor idle 1k | **256** (fail at 257) | 6.84 MiB | 798 KiB | 22.9 | 5.10 / 5.68 | 4.57 / 0.69 |
| supervisor active 100 | 100 | 7.03 MiB | 872 KiB | 18.9 | 5.10 / 5.26 | 4.51 / 0.68 |
| supervisor active 1k | **256** (fail at 257) | 7.02 MiB | 817 KiB | 89.4 | 5.13 / 5.52 | 4.52 / 0.69 |
| orbit idle 100 | 100 | 6.67 MiB | 764 KiB | 0.4 | 5.13 / 5.42 | 5.78 / 0.69 |
| orbit idle 1k | 1,000 | 6.61 MiB | 681 KiB | 3.1 | 5.19 / 5.62 | 4.61 / 0.67 |
| orbit idle 10k | **3,895** (fail at 3,896) | 6.60 MiB | 673 KiB | 9.5 | 4.99 / 5.35 | 4.69 / 0.69 |
| orbit active 100 | 100 | 6.81 MiB | 772 KiB | 1.2 | 5.08 / 5.58 | 4.28 / 0.67 |
| orbit active 1k | 1,000 | 6.74 MiB | 689 KiB | 29.4 | 5.08 / 5.74 | 4.58 / 0.68 |
| orbit active 10k | **3,895** (fail at 3,896) | 6.74 MiB | 685 KiB | **684.7** | 4.91 / 5.75 | 4.67 / 0.69 |

Where the RSS per terminal goes, at 3,895 terminals:

- `eon-orbit` host: 3.9 MiB
- Bend worker: 2.7 MiB
- shell (not counted above): 3.4 MiB

Shared pages make RSS overstate real use, so PSS is the fair memory figure. The supervisor
itself is small: 13.9 MiB RSS with 781 fds at 256 terminals, about 3 fds per terminal.
Creating the 256 panes took 12.6 s, about 49 ms per sequential `pane create`.

Failures:

- **supervisor, 1k step**: `{"code":"terminal-start","detail":"session is limited to 256 terminals"}`,
  tagged `eon-limit`.
- **orbit, 10k step**: `orbit: No space left on device (os error 28)`, tagged `env-limit`.
  The kernel PTY pool (`kernel.pty.max = 4096`, less the PTYs already open on the box) ran
  out. That is a property of the box, not of Eon. **A 10k standalone run needs a raised
  `kernel.pty.max`.** Yu's kernel settings were deliberately left unchanged (Lucca,
  2026-12-07).

## First bottleneck

**A session holds at most 256 terminals.**

- The constant: `runtime/crates/eon-workspace-protocol/src/v51.rs:82`
  (`pub const MAX_SESSIONS: usize = 256;`).
- The error observed: `runtime/crates/eon-runtime/src/workspace.rs:3641-3643`
  (`check_session_capacity`).
- The same cap applies window-wide at `workspace.rs:428-437`.

The cap is documented (`docs/LOCAL-SESSION-RECOVERY.md:156`) and bounded on the wire
([`EON-C10` Bounds/failures](../../docs/CONTRACTS.md#eon-c10--typed-workspace-control)
bounds subscription replies to 256 combined pane/popup terminals;
[`EON-C31`, `attention_queue`](../../docs/CONTRACTS.md#eon-c31--agent-attention)
bounds the window's attention list the same way). Raising it is a contract and
wire change.

Next in line, from these measurements and the source:

1. **Supervisor idle CPU grows with N.** The supervisor process alone uses 3.6 % at 100
   idle terminals and 9.5 % at 256, out of 8.3 % and 22.9 % for all Eon processes. That
   extrapolates (an estimate) to about 3.7 cores at 10k. The cause is a 25 ms idle turn
   (`runtime/crates/eon-runtime/src/supervisor.rs:80`) that runs O(N) work every turn:
   `tend`/`reconcile` at `supervisor.rs:2615-2643`, `attention.rs:597-599`,
   `pane_labels.rs:32-36`.
2. **Active output CPU per line is superlinear.** Orbit hosts spend about 0.15 ms of CPU
   per output line at 1k terminals and about 0.88 ms at 3,895, against roughly 2 lines/s
   per terminal. The cause is not profiled yet.
3. **One OS thread per pane in the supervisor** (`eon-pane-metadata`,
   `runtime/crates/eon-runtime/src/pane_labels.rs:125-127`).
4. **The supervisor needs about 3 fds per terminal** and never raises its soft
   `RLIMIT_NOFILE`. Started from a shell with soft 1024, it would hit EMFILE around 330
   terminals once the 256 cap is lifted. This run inherited 524288 from the dev shell.
5. **Each idle Orbit host wakes every 100 ms** (`orbit/src/host.rs:66`). That is 10
   wakeups/s per terminal and explains the 9.5 % idle CPU at 3.9k.

Latency held up: echo p50 stayed at 4.9–5.2 ms and p99 ≤ 6.5 ms at every step. Attach
stayed around 4–6 ms and detach around 0.7 ms. This box had headroom (48 cores, at most
6.9 busy), so these latency numbers say nothing about a 2-vCPU machine.

## Compared with Rex (not like-for-like)

Rex's public numbers come from its author's posts on X:

- 10,000 active terminals in 3.8 GB on his own NixOS machines
  (x.com/mitchellh/status/2107921488020127962, …/2107989683557085351).
- 100,000 live active terminals on a 2 vCPU / 4 GB machine
  (x.com/mitchellh/status/2128558480726594038).

Neither claim comes with a published harness, workload, output rate, latency, or a
statement of what "memory usage" covers. The Rex server also keeps no terminal state
("zero knowledge about terminals", …/2116309253845832094). Orbit keeps full emulator state
and a Bend worker for every terminal. With those caveats, the comparison. The runs differ in hardware, workload and memory
accounting, so every ratio below is an estimate, not a measurement:

| | Rex (claimed) | Eon `851e5bb3` (measured) |
|---|---|---|
| Terminals in one server/session | 10,000 measured; 100,000 claimed | **256** (hard cap) |
| Standalone terminals on one box | — | 3,895 (box PTY limit; no Eon failure) |
| Memory per terminal | ~380 KB at 10k; ≤ ~40 KB implied at 100k / 4 GB | 673–685 KiB PSS (Eon processes only, shells excluded); 6.6–6.7 MiB RSS |
| Memory at 10k | 3.8 GB | ~6.4 GiB PSS (estimate: extrapolated from 3,895), Eon processes only |
| CPU for active terminals | 100k on 2 vCPU | 6.8 cores for 3,895 active terminals at ~2 lines/s |

**Against Rex's published claims, and using the estimates above, Eon loses on every scale
axis Rex reports.**

- Measured: one Eon session stops at 256 terminals.
- Estimated: per terminal, Eon uses about 1.8× Rex's 10k memory figure by PSS, about 18×
  by RSS, and about 17× the memory implied by the 100k claim.
- Estimated: a 4 GB / 2 vCPU box likely could not hold 10k active Eon terminals. The
  extrapolated memory exceeds 4 GB, and the measured CPU (6.8 cores for 3,895 terminals)
  scaled to 10k far exceeds 2 vCPU at this output rate. Neither was run on such a box.

Eon's interactive latency stayed flat at about 5 ms p50 up to the largest N reached. Rex
publishes no latency figure to compare against.

## Caveats

- One run per step, with 5 s CPU windows.
- The host was shared but held under its job lock.
- This was not a quiet-slot run.
- Orbit-track spawning is harness-driven (32 hosts in parallel), not a product path.
- Probe latency is measured from a local ORBS client on the same box.
- The run used a one-off, lead-authorized ssh driver with the Yu job guards, because
  heavy.sh has no shape for a run-only benchmark (the lead is filing a follow-up for that).
