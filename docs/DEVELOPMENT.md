# Development

Eon owns orchestration, product configuration, component selection, updates,
and distribution. Orbit owns persistent terminal state and attachment; Venus
owns native presentation and input. Yazelix Nova remains a separate
product line.

## Agent manager tests

The `rota-cli` package (`eon/crates/eon-agent`) keeps rota's library and test-driver name `rota`.
Its ordinary tests run through `nix develop -c eon-test -p rota-cli`. Eon's
Boat route (`eon/crates/eon-boat`) holds Boat and the slot suites that need a
route; they run through `nix develop -c eon-test -p eon-boat`.
Its slot namespace test needs Bubblewrap with working PID namespaces and fails if
its probe cannot run; on a host without them, `ROTA_TEST_ALLOW_NO_BWRAP=1` lets
it skip with a diagnostic.
Twenty existing headless cleanup/execution tests need a real systemd user
manager and cgroup v2. They are marked ignored because eon-test's isolated
namespaces hide the bus and cannot supply delegated cgroups. The Nix check
runs the crate's ordinary tests and excludes the facility tests from its
ignored-test step; this does not prove the facility tests. One existing slot
test (in `eon-boat`) also needs the host PID namespace: /proc/locks in a nested PID namespace
hides the legacy helper's lock after the helper exits. That test uses the same
facility route. Three pre-existing ignored cleanup helpers are called by their
parent tests, never as standalone tests; both routes exclude those helper names.

Run those tests separately under the coordinating session's heavy-run wrapper.
First try a private systemd user manager with a private bus, runtime directory
and delegated cgroup (maximum 30 minutes to establish it). When the coordinator
explicitly authorizes use of an existing manager, retain only its runtime/bus
variables, create only uniquely named transient rota scopes, and verify those
scopes are absent afterwards. Never operate on another unit or Eon supervisor.
A missing manager fails these tests; there is no automatic skip.

From a pinned `nix develop` shell in the workspace, with `heavy_runner`
naming the coordinator's wrapper,
`manager_runtime` and `manager_bus` naming the chosen manager, and
`CARGO_TARGET_DIR` naming the already built test target, the test command is:

```sh
task_root=$(mktemp -d)
task_cargo=${CARGO_HOME:-$HOME/.cargo}
mkdir -p "$task_root"/{home,config,state,cache,data,tmp}
bash "$heavy_runner" nix develop -c env -i PATH="$PATH" \
  HOME="$task_root/home" XDG_CONFIG_HOME="$task_root/config" \
  XDG_STATE_HOME="$task_root/state" XDG_CACHE_HOME="$task_root/cache" \
  XDG_DATA_HOME="$task_root/data" TMPDIR="$task_root/tmp" \
  XDG_RUNTIME_DIR="$manager_runtime" DBUS_SESSION_BUS_ADDRESS="$manager_bus" \
  CARGO_HOME="$task_cargo" CARGO_TARGET_DIR="$CARGO_TARGET_DIR" \
  CARGO_BUILD_JOBS=6 CARGO_PROFILE_DEV_DEBUG=line-tables-only \
  cargo nextest run --locked --offline -p rota-cli -p eon-boat \
  --run-ignored only --test-threads 1 --no-tests fail \
  -E 'not (test(=cleanup::tests::nondumpable_child) | test(=cleanup::tests::interrupted_removal_child) | test(=cleanup::tests::mount_boundary_child))'
```

Use the development shell's PATH for that command. The empty environment
clears inherited EON_* and ROTA_* controls. Record the exact tree, manager,
command, nextest result and before/after
`systemctl --user list-units --all --plain --no-pager 'rota-*.scope'` output.
When other rota users share the manager, identify this run's exact unit names
and verify those names, preserving every pre-existing or unrelated scope.
The two unit tests use `rota-unit-test-<random>.scope`; execution tests use
`rota-<session>-<random>.scope`.

## Development shell

Enter the pinned x86_64-linux development environment with `nix develop`.
It provides Rust/Cargo 1.100.0, formatting and lint tools, Git, `br` 0.7.2,
`bv` 0.25.2, the prebuilt pinned `libghostty-vt` static library (the shipped
`ReleaseFast` `-Dcpu=baseline` build via `pkg-config`, deliberately shared by
dev and tests), native libraries and fonts for Orbit and Venus, Nushell (for
runtime tests that paste printed commands into Eon's Nushell), Bun, and
`eon-test`.
The Beads binaries come from hash-verified release archives and retain their
full upstream licenses under `share/licenses/<tool>/LICENSE`, including the
OpenAI/Anthropic rider.
The shell sets `CARGO_PROFILE_DEV_DEBUG=line-tables-only`: backtraces keep
file and line, target directories are about a third smaller and links are
faster, but debuggers see no variables. The shell sets the variable, so
prefixing `nix develop` has no effect: run
`nix develop -c env CARGO_PROFILE_DEV_DEBUG=full eon-test ...` or export it
inside the shell. Switching the value rebuilds the target directory once, and
backtraces keep file and line but drop module prefixes from function names.

Run `nix develop -c eon-darwin-clippy` from the repository root before review.
It checks the root Cargo workspace with default features, linting all targets
for `aarch64-apple-darwin` and treating warnings as errors. The Linux dev shell
supplies the Darwin Rust standard library. The Apple Silicon dev shell uses
its native standard library. Pass Cargo options for a single focused check,
for example `nix develop -c eon-darwin-clippy -p eon-bench`.
Standalone Cargo workspaces have separate proof routes. Native builds and
test execution use the macOS proof routes below.

### The lab workspace

Fleet tooling lives in `lab/`, a Cargo workspace apart from the root one, with
its own `lab/Cargo.lock`: `agent-bench`, `agent-jail`, `bench-footprint`,
`review-tier` and `mac-proof`. It uses Cargo's own workspace mechanism, as `installer/` does:
Cargo finds a package's workspace as the nearest enclosing `[workspace]`, and
`--manifest-path` selects one ([The Cargo Book: Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)).
Root `eon-test`, Clippy and `eon-darwin-clippy` therefore skip these crates,
and their source and lock stay out of Eon's crate inputs and audited
dependency graphs. A change to `lab/`, or to `orbit/crates/protocol`,
`eon/crates/eon-process` and `eon/crates/eon-agent/tests/fixtures`, which lab
crates read, is proved with:

```sh
nix develop -c eon-test --manifest-path lab/Cargo.toml --workspace
nix develop -c cargo fmt --manifest-path lab/Cargo.toml --all --check
nix develop -c cargo clippy --locked --manifest-path lab/Cargo.toml --workspace --all-targets -- -D warnings
nix develop -c eon-darwin-clippy --manifest-path lab/Cargo.toml --workspace
```

`examples/orbit-ratatui` is a third such workspace. Its landing check,
[`orbit-ratatui-example`](../orbit/docs/DEVELOPMENT.md#orbit-ratatui-example),
covers changes to it and to the two Orbit library crates it uses.

`eon-test` fetches `lab/Cargo.lock` before its offline run, and its
no-argument run includes mac-proof's `linux_only_list_matches_this_workspace`,
which reads both workspaces and checks that lab reaches the root tree only
through `mac-proof`'s `eon-orbit-protocol` path dependency and the `eon-process`
path dependency of `agent-bench`, `agent-jail` and `mac-proof`. Their batch
children (usage reads, jail hooks and probes, mac-proof steps) run through
`eon-process`: the child leads its own process group, its exit decides even
while a descendant holds its pipes (usage reads also wait for both pipes'
end, failing closed at the deadline), every return stops that group, a clean
exit included, and the caller is its only waiter. `mac-proof remote`'s own
children, the run over ssh (or a local shell) and the transfers, stay in
mac-proof's group, so a terminal's Ctrl-C reaches them. Darwin's
`workspace-tests` job runs the lab suite too, and `mac-proof run` tests each
root and lab package with its own manifest. Run review-tier as
`nix develop -c cargo run --locked -q --manifest-path lab/Cargo.toml -p review-tier -- …`.

`bench-footprint` measures benchmarks #9 and #10 of `eon-uu133.3`: closure,
NAR, bundle and binary sizes, and cached install, update and bundle
download/verify/extract times, for Eon and its same-nixpkgs peers. Run it from
a clean checkout on the machine being measured:

```sh
nix develop -c cargo build --locked --release --manifest-path lab/Cargo.toml -p bench-footprint
lab/target/release/bench-footprint --trials 3 --work-dir /path/on/the/measured/disk \
  --out-json footprint.json --out-md footprint.md
```

It needs Nix 2.33 or later, whose `nix path-info` has `--json-format`, plus
`git`, `curl`, `tar` with zstd and an authenticated `gh` for CI history and
releases. Uncommitted tracked changes are refused because Metric #9 evaluates
the checkout. Flags and defaults:

- `--repo <dir>` (`.`) is the Eon checkout; `--work-dir <dir>` (the system
  temporary directory) holds the scratch stores. Put it on the disk you mean
  to measure.
- `--trials <n>` (3) sets the rounds per timed target.
- `--skip-remote` (off) skips the timed substitutions, the CI history and
  release lookups and the bundle download. Setup can still fetch inputs:
  evaluating nixpkgs, building or substituting missing packages, and the
  Darwin CI log unless `--no-darwin-ci` is also given.
- `--no-build` (off) fails with the exact `nix build` command instead of
  building missing Eon packages.
- `--no-darwin-ci` (off) skips reading the newest `cachix-darwin.yml` closure
  report.
- `--cached-rev <sha>` and `--prev-cached-rev <sha>` (newest and older
  revisions Eon's Cachix serves, found by scanning up to 10 successful
  `cachix.yml` or `cachix-darwin.yml` commits) fix the revisions Metric #10
  times.
- `--bundle-url <url>` with `--checksums-url <url>` (the latest published
  release's host archive and `SHA256SUMS`, else the local `.#release` output
  with no download leg) set the bundle source. They take `https://` URLs, or
  `file://` ones for an offline fixture, the only kind `--skip-remote` accepts.
- `--allow-dirty` (off) measures a dirty checkout and names it `<sha>-dirty`.
- `--out-json <file>` and `--out-md <file>` (none) write the reports; the
  Markdown also goes to stdout.

One Cargo workspace holds Orbit (`orbit/`), Venus (`venus/`), Eon Runtime with
EONW (`runtime/`) and Eon (`eon/`). `eon/crates/eon` owns executable assembly
and defaults; `runtime/` owns the runtime mechanisms behind `run(Inputs)` and
the canonical EONW package. `eon/crates/eon/tests/workspace_control.rs`
exercises the real Eon binary, aliases and self-launches.

The package's wrapper supplies each component's path in an `EON_*` variable.
`EON_VENUS` names the packaged `eon-venus`, which every Eon window opens.
Full-Eon and no-Helix wrappers record their environment changes in
`share/eon/launch-environment` and pass original values through private
`EON_LAUNCH_*` entries. Eon consumes these at single-threaded process entry,
before product initialization or agent dispatch; they never reach terminal
programs. Runtime retains the validated launch inputs in memory. Ordinary
unwrapped invocations work but are ineligible as Update targets. The focused
`checks.x86_64-linux.eon-update-launch-environment` check uses generated fixture
wrappers and the production capture code; actual supervisor re-exec is a later
proof boundary.
Same-lifetime target preparation replays that lifetime's saved inputs. A fresh
launch from an Eon terminal captures its current environment, including inherited
entries and deliberate edits; it does not infer an ancestor's environment.
Repeated wrapper calls preserve an already-present terminfo prefix and user order.

An `eon` started without `EON_HX`, such as a `cargo run` or the unwrapped
executable outside an Eon terminal (Eon terminals inherit the variable), runs
as the build without Helix: `[editor] command` has no default, and `hx` and
`eon-hx` refuse. The integration tests' `eon_command` sets `EON_HX`, so a test
means the full product unless it removes the variable.

Run the test suites with `nix develop -c eon-test`. It fetches locked crates,
then runs `cargo nextest run --locked --offline --no-fail-fast` through the
wrapper in `nix/test-sandbox.nix`. On Linux it runs in a bubblewrap sandbox that
hides Wayland, D-Bus, and Eon sockets, so it can run from inside a live Eon
terminal. On macOS there is no bubblewrap: `eon-test` refuses while a same-user
Eon supervisor is running and shares host processes, network, and files outside
its private `HOME`, `TMPDIR`, and runtime root. Both platforms export
`EON_TEST_SANDBOX=1`, which `require_test_sandbox` checks; never run Rust suites
directly inside a live Eon session's environment because they start supervisors
and helper processes.
Without arguments it runs the workspace executable tests, workspace doctests
through `cargo test --doc`, then the installer's executable tests. A failed step
prevents later steps. Nextest finishes all selected tests within its step and
retries a failure once when the test has a bead-linked retry exception.
Executable-test counts appear in nextest's
`Summary [...] N tests run: N passed, M skipped` lines; `test result:` lines
belong to the separate doctest step. Executable test failures exit 100; build
failures exit 101. Use the exit status to decide whether the run passed.
A test that passes on its bead-linked retry still appears as `FLAKY` and counts
toward `(K flaky)` in the summary, and the proof record names it with its flake bead.

On Linux, `checks.x86_64-linux.eon-tests` runs the regular packaged tests
and produces the test inventory that the Linux product packages require.
`checks.x86_64-linux.eon-r9-compat` runs the single R9 case that exercises
the Stop reservation with the historical CLI. To run both packaged checks:

```sh
nix build --no-link .#checks.x86_64-linux.eon-tests .#checks.x86_64-linux.eon-r9-compat
```

Both `eon-test` and Darwin's `workspace-tests` job run the full R9 coverage.
They supply the CLI built from the pinned old source and its Cargo lock
automatically. Product builds and installations have no historical CLI
dependency.

Stress runs (`--stress-count`, `--stress-duration`) invoke the pinned patched
`cargo-nextest` directly with the default `--no-fail-fast`, which an explicit
failure control before `--` overrides, printing `Summary [...] ...
stress run iterations: P passed[, F failed]` on stderr. They exit non-zero
(`100` for test failures, `105` for setup-script failures) whenever any
iteration fails—even if the final iteration passes—via
`nix/cargo-nextest-stress-exit.patch` (eval assert forces removal at `0.9.148`).

Arguments pass to nextest, for example `eon-test -p eon-venus`.
`eon-test list --workspace --message-format json` lists tests and ignored status;
`eon-test --doc -p eon-runtime` selects doctests separately. Focused executable
runs do not include doctests. `list` and `--doc` must be the first argument to
`eon-test`. A caller's `--no-fail-fast`, `--fail-fast`, `--max-fail`,
`--no-run`, `--nff` or `--ff` replaces the runner's default `--no-fail-fast`.
Use `eon-test list` to build and discover tests without executing them.
Use native nextest controls: `--run-ignored only`, `--test-threads N` and
`--no-capture` before `--`, and `--cargo-profile NAME` for the Cargo profile.
By default `eon-test` (across the root, `lab/`, and `installer/` workspaces) and
`eon-darwin-clippy` quiet routine Cargo output. Nextest's `status-level = "leak"`
keeps slow tests, retries, failures, leaks, and `Summary` lines visible.
The final status level stays at `"slow"`, and `failure-output = "immediate-final"`
prints failure output both immediately and at the end of the run.
Set `EON_TEST_VERBOSE=1` for full Cargo and per-test `PASS` output.
`.config/nextest.toml` defines workspace test locks, Orbit's metadata observer timing,
and which tests have a bead-linked retry exception. An initial failure outside
those exceptions still fails the run even when an explicitly requested retry passes.
The change that fixes a flake also deletes its retry exception from `.config/nextest.toml`.
Separate `--manifest-path` workspaces use their own config. Default workspace runs
exclude eon-bench's `gate` binary (profile `bench-gate`) and soak-named tests (profile `soak`).

Quarantine new real-process, PTY, Boat or VM tests in `mod soak`, `mod soak_*`
or `soak_*` functions. Update name-keyed overrides in `.config/nextest.toml` in the same rename.
Graduate after three consecutive scheduled passes that ran the test and record their run IDs in its bead.
For Darwin, also pass `nix develop -c eon-test --workspace --profile soak --no-tests=fail`
on an isolated Apple Silicon host. Quarantining a package's only macOS tests makes mac-proof's
per-package `eon-test` exit 4. A failed, skipped or missing night or a material change resets the streak.
The lead records red soak nights in the owning bead. For a red nightly Tier 1 run, the lead files a bug
naming the tested SHA and blocks the next release until the gate is green.

The runner invokes cargo-nextest directly from the flake's patched nixpkgs pin. Its sandbox
environment, namespaces, sockets and writable paths are the same for nextest and
doctests. It needs unprivileged user namespaces and supports
x86_64 Linux only. It is proved on a non-NixOS host; on NixOS the hidden `/run`
also hides `/run/current-system` and `/run/wrappers`. The Apple Silicon dev
shell has an unproven macOS branch without namespaces: it refuses while an Eon
supervisor of the same user runs, gives the suites a private HOME, TMPDIR and
runtime root, and skips the Linux-only installer suite.

On Linux, `eon-test` also mounts private passwd/NSS files: the effective user's
OS account home is `/tmp/eon-slot-account`, distinct from `HOME=/tmp/home`.
A private read-only `/etc` preserves the host's other entries and symlinks,
but replaces `passwd` and `nsswitch.conf` with ordinary read-only files. This
also handles NixOS links through `/etc/static` without masking their store
targets or exposing the hidden `/run`. A host UID above 9999 becomes UID 1000
in the sandbox, because the runtime root of `eon-bench` has room for four
digits. The startup probe checks OS account lookup as well as canonical-home
mount isolation before starting tests.
Existing canonical-account `.config/eon` and `.local/state/eon` directories are
hidden with private mounts. Writable checkout, Cargo cache and target paths
inside those directories or containing them are refused before directory
creation or fetching, even when the canonical Eon directory does not exist yet.
Other caller-supplied paths, including `ORBIT_BIN`, remain visible read-only.
The runner also passes the dev shell's `EON_TEST_QUICK_FZF`, `_YAZI`, `_ZOXIDE`,
`_FILES_CONFIG` and `_YAZI_KEYMAP`: Eon Runtime's quick search tests compose those
real tools under a real Orbit, check packaged keymaps, and fail when they are unset.
A synthetic sentinel check verifies mount ordering and write isolation before
any test executable runs; it never places a sentinel in the real account home.
This protects EON-C43's internal host-policy tests; `eon slot` remains Planned.

Pure slot-policy and injected-home tests run in every supported test harness.
Canonical-home disk tests run only when the OS database and mounts identify the
private Linux account; otherwise they print a skip reason and access no slot
policy/state. This includes direct Cargo and Nix package-test harnesses, whose
OS account database is not remapped by this runner. The macOS runner is unchanged,
and canonical slot-home resolution returns an explicit Unsupported error there.

### Deterministic test helper (`eon-test-support`)

For deterministic virtual-time and OS-boundary readiness waits, add
`eon-test-support` under `[dev-dependencies]` only (never `[dependencies]` or
`[build-dependencies]`; enforced by orbit-governance's dependency-direction
test (`eon-test`), and forbidden for standalone crates `eon-orbit-protocol`,
`eon-orbit-client`, `eon-workspace-protocol`, and `rota-cli`):

```toml
[dev-dependencies]
eon-test-support = { path = "<relative>/eon/crates/eon-test-support" }
```

Import `eon_test_support::{FakeClock, poll_until, probe_guard, require_test_sandbox, wait_unix_connect}`:

- `require_test_sandbox()`: panics with a single-line message naming
  `nix develop -c eon-test` whenever any live Eon session variable
  (`EON_TERMINAL`, `EON_WINDOW_RUNTIME_DIR`, `EON_TAB`) is set and non-empty
  while `EON_TEST_SANDBOX` is not `"1"`. The guard runs at `poll_until` (and
  `wait_unix_connect`) and at the shared pre-spawn helpers in `eon-runtime`
  (`supervisor::temporary_directory`), `eon` (`workspace_control`'s
  `temporary_directory` and `eon_command`), `eon-process` (`tests::sh`), and
  `eon-orbit` (`tests/lifecycle.rs` `server_command`). Tests that spawn before
  reaching one of these helpers (for example direct spawns in `eon-process`,
  `eon-orbit`'s `lifecycle.rs`, `eon-boat`, `eon-runtime`, or `eon`'s other
  integration tests) are not covered, and crates or targets that do not call
  these helpers (`eon-orbit` unit/`real_pty` tests, `eon-venus`, `rota-cli`
  (`eon/crates/eon-agent`), `eon-bench`, `eon-boat/tests/slot.rs`,
  `eon-orbit-protocol`, `eon-workspace-protocol`, `eon-manifest`, `orbit-governance`,
  `archive-notices`, and the standalone `installer/` and `lab/` workspaces) are
  not covered. `probe_guard(test, body)` re-enters a `soak_*` test via
  `EON_TEST_GUARD_PROBE=1` to assert `body` passes with the runner's
  `EON_TEST_SANDBOX` and refuses without it.

- `FakeClock`: thread-safe virtual clock (`FakeClock::new(false)` parks
  `sleep` waiters for lockstep `advance` / `advance_to` /
  `advance_to_next_waiter` / `wait_for_waiters`; `FakeClock::new(true)`
  advances virtual time immediately on `sleep` with zero wall-clock wait).
  In lockstep `thread::scope` tests, place a tiny RAII `Drop` guard at the top
  of the scope body whose `Drop` calls `clock.advance(Duration::MAX)` so any
  assertion panic or `wait_for_waiters` timeout unblocks parked sleepers
  instead of hanging `thread::scope`.
- `poll_until(label, timeout, probe)`: adaptive backoff (`1, 2, 4, 8, 16,
  25 ms`, clamped to remaining budget), passing `remaining: Duration` into
  `probe` and guaranteeing one final probe with `remaining == Duration::ZERO`
  at or after expiry. Blocking probes must recompute the remaining budget
  before each blocking operation (`deadline.saturating_duration_since(Instant::now())`)
  and either clamp `remaining.max(Duration::from_millis(1))` or perform no
  blocking I/O on the final `remaining == Duration::ZERO` probe
  (`set_read_timeout(Some(Duration::ZERO))` returns `InvalidInput`). Return
  `Ok(Err(e))` from `probe` to abort early on fatal states.
- `wait_unix_connect(path, timeout)` (`#[cfg(unix)]`): connects to a local
  Unix socket via `poll_until`, retrying transient startup errors (`NotFound`,
  `ConnectionRefused`, `Interrupted`, `WouldBlock`) and failing fast on
  permanent errors (such as `PermissionDenied` or paths longer than the
  platform's `sun_path`). `timeout` bounds retry/backoff polling (`NotFound`,
  `ConnectionRefused`, etc.) and does not bound a single kernel-blocked
  `UnixStream::connect` against a full Linux accept queue.

Boat's remote-path deadlines and waits (`eon/crates/eon-boat`, `lib.rs` and
`attach.rs`) read time through its private `now()` and `pause()`. Its unit
tests swap both for a `FakeClock` and answer
`Client::invoke` from a script (`tests::sim`), so its timing laws
(backoff, patience, budgets, stop and teardown deadlines) run in
milliseconds at their real production values. In the slot suite, only one
end-to-end test still waits on a production timer: the 30 s budget re-read.

Runtime's unit tests share `runtime/crates/eon-runtime/src/test_support.rs`:
`TempDir` (a `temporary_directory()` root removed on drop; a failed removal
fails a passing test), `ChildGuard` (killed and reaped on drop, `finish` for a
checked stop) and `wait_until`/`wait_for` over `poll_until`, each call keeping
its own bound. Executable mock scripts go through `sessions::tests::script`,
which a child shell writes, so a child forked meanwhile by a parallel test
never holds the file open for writing and exec cannot fail with ETXTBSY
(`eon-1fxc`).

## macOS proof harness

### CI failure collection

Filtered pushes to `edge` run only `build`. The lead's landing tooling uses
the `darwin:` line from `review-tier classify`:

- `none` skips native Darwin.
- `ci` and `proof` land with green Linux checks and `eon-darwin-clippy`;
  no landing waits for a native macOS run to finish. After pushing `edge`,
  the landing helper dispatches the listed jobs on a scratch ref pinned to
  the landed commit so a later push cannot change the tested tree or cancel
  its run.
  It records the run ID and monitors the result. A red run opens a P0 bug
  naming the commit; a fix-forward or revert restores green before the
  next landing in that area (a change the failing job or test covers; the
  fix-forward or revert itself may land) and before any release. Set
  `LAND_POST_MAC_PROOF=1` for a `proof` landing so mac-proof runs too.
  `proof` covers native macOS surfaces and sensitive socket, path,
  temporary file, platform label, shared-memory and process changes.

For an early signal during review, push the reviewed commit to `ci/<bead>`
and dispatch the listed jobs. Choose `workspace-tests` for the workspace suite,
`build` for the package, or `both` for both jobs. These runs are early
signal: a red one blocks the landing until it is fixed or shown to be a
runner failure.

```sh
candidate=FULL_COMMIT_SHA
branch=ci/BEAD
git push origin "$candidate:refs/heads/$branch"
gh workflow run darwin-build.yml --repo eonterm/eon --ref "$branch" -f legs=workspace-tests
```

If an amended candidate cannot fast-forward its scratch branch, delete the
scratch branch before pushing the replacement.

For `darwin: proof`, also dispatch `mac-proof` on the candidate branch with
the full commit SHA. Use `--ref edge` for proofs of `edge` itself.

```sh
gh workflow run mac-proof.yml --repo eonterm/eon --ref "$branch" -f "rev=$candidate"
```

GitHub allows five concurrent macOS jobs on eonterm's Free plan. Reserve three
for the Darwin package build on `edge`, its proof, and the Darwin cache build.
Check current macOS jobs across eonterm before dispatching. When dispatching
both Darwin jobs and the proof for one candidate, wait for a Darwin job to
finish before starting the proof. [GitHub Actions limits](https://docs.github.com/en/actions/reference/limits)

Record the run IDs with the reviewed commit. After landing, delete the scratch
branch with `git push origin --delete "$branch"`.

For a release, use the lead's `land-darwin-ci.sh dispatch-release BEAD REV`
and `release-check BEAD REV` before tagging or promoting. The release check
requires green workspace tests, package build and mac-proof on the exact
release tree. It also checks the outstanding post-landing Darwin results
and the P0 beads they opened. Then confirm the `orbit-proofs` job that
[`REVIEW.md`](../REVIEW.md#required-evidence) requires; only an `edge` push
runs it, so push the release commit as its own `edge` tip with no skip
instruction. Re-run within 30 days ([GitHub](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs))
and while `edge` is quiet: the later of a re-run and another `edge` run
cancels the earlier. A commit that cannot get that green job is not released.

```sh
run=$(gh run list --repo eonterm/eon --workflow cachix.yml --event push --branch edge --commit REV --json databaseId --jq '.[0].databaseId')
gh run view "$run" --repo eonterm/eon --json jobs --jq '.jobs[] | select(.name == "orbit-proofs") | "\(.databaseId) \(.status) \(.conclusion)"'
gh run rerun --repo eonterm/eon --job JOB_ID  # if cancelled
```

The `build` job keeps the strict Nix package gate and read-only cache access.
With `legs=both`, the jobs use separate Apple Silicon runners and finish
independently. Both jobs have a 120-minute timeout, which also covers the cold
fallback build for `workspace-tests`. `mac-proof.yml` replaces earlier runs on
the same ref; `darwin-build.yml` scopes concurrency by event, ref, and check,
so `push` to `edge` (`build`) cannot cancel a `workflow_dispatch --ref edge`
run, and other refs keep their own groups.

`workspace-tests` caches a `file://` Nix binary cache (`darwin-nix-v1-`) of the
`yazi`, `fzf`, `zoxide`, and `cargo-nextest` runtime closures, keyed by the
SHA-256 of their evaluated `aarch64-darwin` store paths. Routine `ci/edge-<sha>`
and `ci/<bead>` runs restore `edge`'s entry and skip upload on exact hits; seed
`edge` via `workflow_dispatch --ref edge -f legs=workspace-tests` (or `both`)
initially, after Nixpkgs/Yazi/`fzf`/`zoxide`/`cargo-nextest` bumps, or after
eviction. Warm-up, export, and explicit save run before Orbit `cargo build` and
tests, so later failures keep the seed and Cargo scripts never run before upload.
Fork PRs can read `edge` caches (keep contents public); writes are ref-scoped
(not `permissions`-gated), so ref isolation (not `nix store verify --no-trust`,
which checks integrity only) supplies provenance before step-scoped `?trusted=1`
with `fallback = true`. Cache key, restore, export, and save are best effort,
never failing or skipping builds or tests: bad restores drop to cold source
builds, prefix hits (`restore-keys`) reuse unchanged tools and save under the
new key while old entries expire, and a persistently corrupt exact hit stays
cold until cleared with `gh cache delete` or a `darwin-nix-v1-` namespace bump.

`workspace-tests` builds release Orbit directly from source and supplies it as
`ORBIT_BIN`, so a failing package dependency cannot block test collection. It
runs release-profile ordinary workspace executable tests through `eon-test`
and nextest without fail-fast, then Tier 1 via `bench-gate` and workspace doctests without fail-fast,
then ignored tests from `eon` and `eon-runtime`, then Orbit's Darwin clippy,
then Orbit's ignored `real_pty` checks, each ignored set one at a time. Later
phases still run after a test failure; any failed phase keeps the job failed.
Read each collection step's log for its failure list and summary. The package
job's log remains the authority for its packaged release configuration.

This does not enable ignored display or host-facility tests elsewhere in the
workspace, or the Linux-only installer.
Darwin `eon-test` provides private HOME, TMPDIR and runtime directories and
refuses a running Eon supervisor, but shares the runner's host processes,
network and files; it does not provide Linux namespace isolation. A build
failure, cancellation or timeout can prevent complete test collection.

### Remote proof harness

`nix run .#mac-proof -- remote --host USER@HOST --out DIR`, run on Linux inside
the checkout, proves a tree on an Apple Silicon Mac over SSH. It sends `git
archive` of HEAD, or of the candidate tree when the checkout has uncommitted
or untracked files, into a fresh `~/eon-proof/<run>/src` on the Mac. There it
runs `mac-proof run` from that tree and copies the evidence folder back into
`DIR`. `run` checks that the Mac holds exactly the sent tree. It builds the
aarch64-darwin package, checks Orbit's terminfo with macOS's own ncurses
(ORB-C10), lists the Darwin flake checks in `check-list` and builds their
shared inputs once in `check-inputs`. It then builds each check, skipping
checks whose inputs failed (or whose input status is unknown). If combined
derivation evaluation fails, paths are evaluated individually; checks that
still fail evaluation run their own build. It runs `eon-test` once per root
and lab package, with that package's workspace manifest, including compilation
of the Linux-only packages' Darwin stubs and test targets. Only packages listed in mac-proof's
`LINUX_ONLY_TEST_PACKAGES` (`agent-jail`, `eon-boat`, `rota-cli`) may report
`not-applicable`, and only on exit 4 with nextest's `no tests to run` diagnostic.
If a listed package gains macOS tests, or its name disappears from workspace
metadata, the run fails so the exclusion must be removed. An unlisted package
with no tests still fails. mac-proof's own tests, which the no-argument
`eon-test` runs on Linux too, read every root and lab package's source, with
the default features the Mac builds it with, and require the list to equal the packages
that are gated with `#![cfg(target_os = "linux")]` and compile no tests on
macOS, so a new Linux-only package fails there until it is listed. Listing a
package removes it from the macOS proof. Not-applicable has a recorded reason,
permits a passing verdict, leaves no check for Yu, and does not satisfy another
step's prerequisite.
Each step has its own deadline, log and status. `--rev`
picks another commit, `--timeout` is the run's time limit on the Mac (12
hours by default; `remote` waits 30 minutes more) and `--dry-run` runs only
the source step. `remote --local DIR` stands this machine in for the Mac,
with `DIR` as its HOME.

The evidence folder holds `summary.txt` (one line per step: status, duration,
first failing line), `summary.json` (the same, with the system and tree),
`steps/NN-<step>.log` and the Linux side's `remote.log`; `mac-proof run --help`
lists the steps and fields. The tool exits 0 when every step passed, was planned
in a dry run, or was skipped for Yu; 1 when any step failed, timed out or was
skipped for another reason; and 2 when the round trip itself failed or the run's
outcome is unknown. Until the last step has run, the summaries' result reads
`incomplete`.

The Mac needs SSH key login with its host key already in `known_hosts` (the
tool runs ssh in batch mode), macOS 14 or later and Nix 2.20 or later,
installed once with sudo by the
[official installer](https://nixos.org/download/#nix-install-macos)
or Determinate Systems' installer; the tool enables flakes itself. Keep Nix's
macOS default `sandbox = false`: only unsandboxed Darwin builds are proved;
`eon-zuou` owns a sandboxed build. Nix uses the flake's Cachix substituter only
for a user named in `trusted-users`; otherwise the Mac builds everything. The
run keeps going if SSH drops, and the tool then prints the command that fetches
its evidence again. Otherwise its last line names the cleanup command:
`ssh USER@HOST rm -rf eon-proof/<run>`, then `nix-collect-garbage` on the Mac
to free the store paths it built; `eon-test` also fills the Mac's `~/.cargo`
with the locked crates. A Darwin build that fails mid-test can leave a
`/tmp/e<c>` directory; the `leftovers` step names any it finds.

Without a Mac, the hand-dispatched
[macOS proof workflow](../.github/workflows/mac-proof.yml) runs `mac-proof run`
on a GitHub-hosted Apple Silicon runner with a 320-minute limit. The revision
must already be on GitHub. Pushing stays on the maintainer's request.
`gh workflow run mac-proof.yml --ref edge -f rev=<full commit SHA>` starts it.
Checkout requires the full SHA. Use `gh run list --workflow mac-proof.yml` to
find the run and `gh run download <run-id> --name mac-proof --dir <dir>` to
fetch evidence, which GitHub keeps for 14 days. The workflow provides ORB-C14
suite proof and candidate observations for the automated stages it exercises.
Physical Mac observations use the final check below.

`run` ends with a GUI scenario on the package it built, and `mac-proof scenario
--package PATH --out DIR` runs that scenario alone. It needs the tool's user
logged in to the Mac's screen; without a person at the Mac, turn on automatic
login with `sysadminctl -autologin` (FileVault off) and restart. It launches
full Eon with a private HOME, configuration and runtime root, then checks
version identity and Stop. With Screen Recording, the scenario shows a solid
backdrop below every window on the main display during its captures. With
Accessibility, which lets it post key events, it also dismisses the first tab's
picker, which takes a key, and drives Eon through the `eon` CLI, a driver in
its first pane and keys sent to Venus. That covers panes, tabs, focus, `eon
edit` (the fixture's contents in the selected Editor popup, with the same popup
still selected afterwards and the pane set unchanged), a pane's environment
and size, the Files popup, Command+V, detach,
Orbit's refusal of an attaching client that is not Eon, `eon pane read` and
`eon pane send`, a Venus crash and supervisor adoption. With both
Accessibility and Screen Recording, captures of Venus's window also check its
background translucency over the backdrop, a Kitty image, zoom and the
Shortcuts dialog. Granting either permission takes a click in System
Settings. `window-lifecycle`'s `1280×800` resize also uses System Events
Automation (Apple Events), which cannot be pre-added in System Settings: macOS
prompts on the first Apple Event (`mac-proof final` triggers this at start;
System Settings lists the app only afterwards), and over SSH macOS refuses
immediately with `-1743` so `window-lifecycle` skips resize, records
`resize_error`, and is left for Yu. A step that lacks what it
needs is skipped and listed for Yu in `summary.txt`. A run whose only non-passing
steps are these skips passes and reports how many steps were left for Yu; each
step's status stays skipped. Command+C on a pointer selection, the Eon Bar's chips
(until `eon-agent-parity-a9g0.12` lets the CLI read them), VoiceOver, Kotoeri
and blur are always left to Yu. Retina is too, unless the main display runs at
scale 2, offers a HiDPI mode the step can switch to, or `mac-proof run` (CI and
the rented Mac) can use a temporary HiDPI virtual display. `mac-proof final`
never creates one on a person's own Mac; macOS keeps one ColorSync profile for
the virtual display's fixed identity, which `leftovers` logs.
`mac-proof scenario --help` lists the steps and what each needs.

The `app-bundle` step uses LaunchServices (`open`) to start the package's
`Applications/Eon.app` with the system-only PATH, private HOME/configuration/
runtime roots and no shell-startup marker. A fixture login profile exposes a
command only in `~/.nix-profile/bin`. The managed shell must resolve that
command and the candidate's packaged `eon` and `hx`; the step then types
`hx`, observes the Helix process, captures it when permitted and stops its
private workspace. When the step fails while its window still runs, its log
ends with the session, each pane's text, the step's processes and, when
permitted, a capture; a personal Mac's pane text and screen stay out. The main
CLI/driver scenario runs separately. The `window-lifecycle` step checks packaged
`eon window new --no-anima` launch of `eon-venus` (`client: "shipping"`, the
default Rune presenter), live capture, focus before reload, kill and attach,
reload with terminal liveness, attention on Present, native Quit and clean
Stop as permissions allow. [VEN-C8](../venus/docs/CONTRACTS.md#ven-c8--eon-workspace-presentation)
records the hosted lifecycle receipt and remaining proof. Managed-command
resolution requires its own passing `app-bundle` result.

The `macos-app` Nix check builds the bundle and tests the CLI wrapper with a
relative symlink and a copied wrapper file on Linux and Darwin. The fixture
checks that each resolves Venus from its own `Contents/MacOS`. Linux also
tests the 250 ms dispatcher handoff, inherited PATH fallback, argument
forwarding and late stderr in `app-launch.log`. The log resets on open at
1 MiB or larger. It also builds `Eon.app/Contents/Resources/Eon.icns`
deterministically from `assets/eon-macos.png` with `pkgs.imagemagick` and
`pkgs.libicns`, checking all seven icon sizes.

The `app-lifecycle` step (`needs: GUI`, so it runs on `macos-15` without
Accessibility) copies `Applications/Eon.app` dereferenced with a unique
`CFBundleIdentifier` and a private-environment wrapper that forwards empty
and non-empty argv untouched. On hosted `macos-15` without Accessibility it
proves no-argument LaunchServices (`open -a`) cold launch, bundled
`Contents/MacOS/.eon-venus-wrapped` + `Regular` Dock activation policy +
single-Dock-app identity under a kernel-pinned supervisor identity, reopen
while running (behind Finder and hidden), Venus-loss (`SIGKILL`)
crash-relaunch over surviving supervisor and terminals, and native Quit busy
deferral (verifying the busy prompt takes terminal focus while the window
stays alive) plus CLI Stop and cold idle native Quit with full cleanup.
When Accessibility keys are available, it also checks minimized reopen, keyed
`Alt+Shift+D` Detach and no-argument relaunch, and busy-Quit `Escape` cancel
and `Return` confirm. Failed-Stop (`stop-incomplete`) recovery has the unit
check `macos_quit_follows_the_close_policy_and_quits_only_an_exiting_venus` in
`venus/src/application/rune_host/tests.rs`. Post-landing acceptance requires
`app-lifecycle=pass` on the exact tree. Missing GUI login skips that stage.
[EON-C7](CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos)
records the hosted lifecycle receipt. Physical Finder and Dock observations
stay under `eon-mac-launch-kz4p.67`. Runtime relaunch routes (`update`, `window
new`, recovery and CLI-first) stay under `eon-j320j`.

### Yu's final check

Run `nix run github:eonterm/eon/<rev>#mac-proof -- final` on the Apple Silicon
Mac. Grant the terminal app Screen Recording (window captures) and
Accessibility (automatic keys) in System Settings > Privacy & Security;
the command opens missing grants' panes and asks you to quit and reopen the
terminal app before rerunning. Automation for System Events (Apple Events
window resize in `window-lifecycle`) cannot be pre-added in System Settings: macOS
prompts on the first Apple Event and lists the app only afterwards (over SSH,
macOS refuses immediately with `-1743` so `window-lifecycle` skips resize and
records `resize_error`). `mac-proof final` sends one harmless System Events
query at start so you can choose Allow while present.

On macOS 27 or later, macOS asks once whether your terminal app may "bypass the
system private window picker and directly access your screen and audio". The
check takes one throwaway screen capture at the start so the dialog comes
then; choose Allow. Screen Recording does not answer it; left open, it covers
Eon in every capture and the translucency check is skipped.

The automatic part captures whole screens, every connected display included,
and the desktop before launch: close or hide windows you would not send before
starting. The check asks you to hide desktop widgets (System Settings > Desktop
& Dock) and turn on Do Not Disturb (Control Center > Focus), then press Enter.
The end-of-run notification may be silent; the terminal bell still rings.
The archive replaces the home path with `~` and per-account temporary paths with
`/var/folders/<id>`. It replaces the account name with `<user>` in logs and text
files. The check's own `summary.txt` and `final.json` keep their wording, with your
notes and its errors redacted; other JSON files keep their keys. Names that match
status words or hashes stay unchanged, with a terminal warning. Captures (pixels)
can show your account name in the tab opened in HOME, and a per-account temporary
path such as `/private/var/folders/<id>/...` in Project and Yazi. Look inside the
archive before sending it.

The automatic part runs first and takes hours. Leave the Mac awake and
untouched until it rings: the GUI scenario types into Eon. The nine manual
items are Look, Second display (answer s to skip if you have only one), Typing
and input methods, Fonts, Keyboard, Yazi images, Agent, Copy out, and Finder
and Dock. Physical acceptance is tracked by `eon-mac-launch-kz4p.67`.
`eon-vkxta` owns the subsequent README and EON-C7 re-check. The last item
uses the private test app printed by the check:
restart it from Finder and the Dock, verify `which eon hx`, and open Helix
with `hx`. Remove this temporary app from the Dock afterward. Its wrapper
retains the check's private roots even after all its windows are stopped;
it invokes the candidate's actual app launcher and packaged composition.
`mac-proof final --help` prints each action and expected result. Eon uses the
default configuration with private state, while keeping your HOME and shell
environment so your logged-in Claude Code works.
During the check, Eon's Starship prompt hides the host and user names. A prompt
your own shell configuration sets replaces Eon's Starship prompt and shows as
usual; check the captures for host or user names before sending. The check keeps
Cargo's downloads out of HOME. At the end, its HOME report offers entries named
for Eon's components, CodexBar included, for removal with your consent; other
new entries are counted in the archive and listed by path only on the terminal.
On the rented Mac, upstream [CodexBar](https://github.com/steipete/CodexBar)
wrote `~/.codexbar`, `~/.config/codexbar` and `~/Library/Application Support/CodexBar`
in the real HOME despite the automatic scenario's private `$HOME`
(`eon-mac-launch-kz4p.45`). The HOME report also checks for its
`~/Library/Preferences/com.steipete.codexbar.plist`.
If you already use Nushell, Atuin or Zoxide, the check's commands join their
existing history; the check removes only whole entries it created.

Each item waits for Enter, captures only Eon's largest window without changing
focus, then asks for pass, fail or skip and an optional note. Other windows may
cover Eon. The evidence folder defaults to
`~/eon-mac-final-<rev12>-<UTC date>` (with a numeric suffix if taken);
`--out DIR` chooses a fresh folder; its name is the archive's top folder and shows
in its paths, so choose one without your name. The archive is `<out>.tar.gz` beside it.
Look inside before sending it to Lucca. `--dry-run` walks the items without
launching or capturing on any system; it proves no Mac behavior. Ctrl-C
stops the check; a rerun starts over, and leftovers may need
`eon window stop all` with the private runtime environment recorded in
`manual/final.log`.

## Benchmark harness

`nix run .#bench -- <suite> --out DIR` runs `eon-bench` (`eon/tools/eon-bench`), a development
tool outside Eon's closure. Default `eon-test` runs its ordinary tests. Run the [Tier 1 gate](#output-regression-gate) explicitly.
`libc` supplies PTYs, termios and the machine facts, whose
layouts differ by platform, and the in-tree `eon-orbit-protocol` crate its Orbit
client's wire format; it has no other dependency. `eon-bench COMMAND --help`
documents each command, its flags and defaults.

`corpus` writes the benchmark corpora to `DIR/<id>.vt` with a
`DIR/SHA256SUMS` that `sha256sum -c` checks: `ascii`, `styled-light`,
`styled-heavy`, `unicode` and `cursor` (16 MiB each) and `cat64` (64 MiB of
the `ascii` generator). Each is generated from a fixed seed, ends on a whole
line or escape sequence, uses CRLF line ends (a PTY's ONLCR delivers them as
CR CR LF), and must match the length and SHA-256 recorded in `src/corpus.rs`;
the run fails otherwise. `cursor` addresses an 80x24 grid. `--only ID` writes
one corpus, and `eon-bench corpus --help` lists them with their hashes. Corpus
files are outputs; keep them out of the repository.

`write FILE --report REPORT` is the completion writer, run inside a terminal:
it discards queued input, writes FILE, asks for a status report (DSR,
`ESC[5n`) and stops its clock at the terminal's reply, so a terminal cannot
score by skipping work. Without a reply within 60 s it fails; either way it
restores the terminal's mode. REPORT gets the bytes and seconds.

`floor --layer pty` is the kernel floor: each corpus drained from a bare 80x24
PTY by eon-bench, in nonblocking reads that wait only when the PTY is empty,
while the writer writes it. Linux requires exactly the corpus, one CR per LF
and the query. Apple also accepts CRs duplicated by ONLCR before LF, checking
the captured content after timing; capturing adds one copy per read on Apple.
`pty_bytes` counts all delivered bytes, including duplicates; throughput uses
corpus bytes. A sample fails after 60 s of silence. Before each sample it waits while the
1-minute load is above `--max-load` (online CPUs / 4 by default), for at most
10 minutes (`--load-wait MINUTES`); `--cpus LIST` pins it on Linux. Two warmup rounds, then ten
sample rounds, each running every corpus once (`--quick`: one and three).
Throughput is MB (10^6 bytes) of corpus per second.

`orbit` is Orbit's throughput to completion. Each sample starts a fresh
release `eon-orbit serve` (`--orbit PATH`; `nix run .#bench` supplies the
flake's) at the grid (`--grid ROWSxCOLS`, 24x80 by default), whose child is
`eon-bench child`: it waits until its terminal reports the grid and the
harness says go, runs the workload, and holds the session open afterwards
until released, so the harness reads Orbit's processes before Orbit exits.
The harness attaches with the `eon-orbit-protocol` codec (Hello, then a resize
to the grid), and a thread decodes and discards every message from then on.
Once the child has the grid and has sent any setup, and the client has read
nothing for 100 ms (at most 2 s, or the sample fails), `detached` mode closes
the client and waits until Orbit has dropped it, and `attached` mode starts
counting; it stops when the client has again read nothing for 100 ms, at
most 2 s after the workload. Both modes run by default, interleaved with the
workloads in each round. The workloads are the corpora, `vtebench-<name>`
for vtebench's twelve benchmarks, and `kitten-<name>` for the five
benchmarks of kitty 0.47.4's `kitten __benchmark__` (`--kitten-repetitions`,
its default of 100 unless set). A vtebench workload is a vtebench sample at the grid, generated by
running its scripts once with a controlling terminal of that size: a reset
and the setup, which the child sends untimed before the go, as vtebench
does, then the benchmark repeated to `--vtebench-bytes` (1 MiB, as
vtebench's `--min-bytes 1048576` in Orbit's earlier tables), which is timed;
its SHA-256 is recorded, not pinned, since it depends on the grid.
The bench package pins vtebench's scripts, the tools they call, and kitty's
`kitten` output. A corpus or vtebench sample is timed by the completion
writer; kitten times itself to its own status-report replies and reports its
MiB/s and time, from which the cell's bytes come. Counters per sample:
`attach_us` (the handshake, outside the time); attached, `setup_frames` and
`setup_last_revision` (read before the go and not counted after it; the
attach frame's revision when no frame followed it),
`frames`, `frame_bytes`, `other_bytes`, `first_revision`, `last_revision`,
`revision_gaps` (a revision skipped: Orbit replaced a queued frame, which it
does when the client falls behind), `revision_repeats` and
`revision_regressions` (a revision again, or one behind an earlier one: Orbit
sends neither), `frames_after_reply`, `last_frame_after_reply_us`,
`reply_after_last_frame_us` (from the writer's monotonic stamps) and
`client_cpu_us`; `work_instructions` (retired instructions of Orbit's host and
its Bend worker over `[go, done]` plus client quiet wait: user-space retired
instructions via Linux `perf_event_open(2)` with `exclude_kernel | exclude_hv`
on the matched single CPU PMU without an external `perf` binary, or task-wide
retired instructions via macOS `proc_pid_rusage(RUSAGE_INFO_V4)`
`ri_instructions`); on Linux, `host_cpu_us`, `worker_cpu_us`,
`host_context_switches` and `worker_context_switches`: CPU time and voluntary
context switches of Orbit's host and its Bend worker over the workload. The
table adds attached minus detached time and, per attached frame or MiB,
frames, frame size, host and worker CPU, and host context switches. Orbit is
not instrumented: every counter comes from the wire, `/proc`, or OS performance
counters (`perf_event_open` on Linux, `proc_pid_rusage` on macOS), and none
counts Orbit's turns directly.

The completion writer has no deadline on its write. A suite that runs it
inside a terminal owns the deadline: `orbit` kills Orbit by its PID when a
sample passes `--deadline` (300 s; 60 s with `--quick`), and the hangup ends
the child and the workload. On Linux Orbit, and the commands the harness runs
while preparing (`kitten --version`, the vtebench scripts, the environment
probes), also get SIGKILL when the harness dies, however it dies. Once samples start, SIGINT, SIGTERM or SIGHUP stops
`orbit` within about a second through the same teardown, removing the
sample's directory and keeping no `result.json`, and the harness then ends by
that signal; before then, and for a second signal, the default action ends
it.

A suite writes `DIR/result.json`, schema 1: the suite, its settings and start
and end times; `environment` (OS and version, CPU, online, pinned and
allowed CPUs, governor, kernel, 1-minute load at start and end, grid, tool
versions, and `build`: the running eon-bench's path, SHA-256 and profile,
with the Eon commit and dirty flag that `nix build .#bench` recorded, or that
a Cargo build's checkout holds when the run starts, marked
`checkout-at-run`); and one cell per workload, layer and subject with every
sample's seconds, load and counters, plus `stats`
(count, median, nearest-rank p95, min and max of the seconds, and the
matching MB/s, whose `p95` is the slow tail) and a summary of each counter.
Below 20 samples the p95 is the slowest sample.
Samples are the data; the summaries are recomputed from them. The `pty` layer
counts `pty_bytes` and `pty_reads`.

### When a run needs a quiet window

Exclusive machine-wide quiet windows are **pre-release only** (release cuts,
pre-release wall-clock comparisons between revisions or subjects, or an
explicitly granted idle-GPU exception for hardware `frames` / `terminals`
cohorts). Prepare benchmark artifacts before any quiet window.

Per-landing Tier 2 `eon-bench gate` and its parent baseline recording do **not**
book a quiet window: run them under normal load through the coordinator's
ordinary heavy-command wrapper (`heavy.sh`) with P-core single-PMU pinning
(e.g. `--cpus 2,4,6,8`), `--max-load 16` (the `gate --record-baseline` default),
deterministic `work_instructions` counters, exact early stop after Round 1 when
clean, and one confirmation rerun on any Round-1 flag.

Run Tier 1 frame invariants, `frames --mode check` and other functional checks,
the `memory` suite and one-window memory measurements, and `response --pressure`
and other runs that generate their own load at normal resource caps without a
quiet-window booking.

For loaded flake and race reproductions that need CPU or test concurrency above
the default 800% CPU quota and 8-thread cap, raise the existing wrapper knobs
instead of requesting a quiet window. Pass `HEAVY_LOCAL=1` so `heavy.sh` runs
the job locally under `heavy-local.sh` instead of routing it off-host, and set
`HEAVY_CPU_QUOTA=<n>%` to set the job scope's `CPUQuota`. Pass
`--test-threads <n>` directly to `eon-test` to override nextest's thread count.
Both Linux and macOS forward `NEXTEST_TEST_THREADS` when it is a positive
integer or `num-cpus`, and silently ignore other values. They forward
`RUST_TEST_THREADS=<n>` for `cargo test` and doctests. For example,
`HEAVY_LOCAL=1 HEAVY_CPU_QUOTA=1600% RUST_TEST_THREADS=16 heavy.sh nix develop -c eon-test -p <package> --test-threads 16`
runs locally at a 1600% CPU quota with nextest and doctests capped at 16
threads. All existing memory caps (`MemoryMax`, `MemorySwapMax=0`,
`OOMPolicy=kill`) still apply. Do not set `HEAVY_QUIET_EXEMPT=1`, which stays
reserved strictly for granted timing runs.

### Output regression gate

Run Tier 1 with `nix develop -c eon-test -p eon-bench --profile bench-gate --no-tests=fail`. Darwin `workspace-tests` includes it.
For standalone mac-proof, run Tier 1 separately on the same Mac and tree.
This timing-free attached-Orbit check drives six seeded 64 KiB whole-unit prefixes
at 80x24, paced by status replies and client drains. Published revisions must be contiguous, and the client
must receive a strictly increasing selection of them, never one twice, that
ends at the last one published, after every chunk and at the end (ORB-C4). A
client that falls behind may skip revisions, because Orbit replaces a queued
frame that has not started to send (`orbit/docs/BEHAVIOR.md`, Interactive
pressure). The recorded Linux runs of this check skipped none. On macOS it is
routine: mac-proof run 42809718166 lost the middle frame of 29 of the 32 ascii
chunks. The likely
cause, inferred from the frame counts and reproduced on Linux but not measured
on a Mac, is PTY reads of at most 1,024 bytes and a local socket that takes a
frame in several writes. Published frames may not exceed attached PTY reads,
each delivered frame stays within 128 KiB, and published frames per MiB stay
below 4,096 plus four endpoint frames. The last screen
must match its fixed text oracle. The generous count ceiling allows fragmented
PTY reads; it is a performance budget for these inputs, not an ORBF limit.
A text projection does not prove style/graphics fidelity.

The text oracles are frozen captures from the accepted Orbit. After an approved
terminal-behavior change, run
`nix develop -c eon-test -p eon-bench --profile bench-gate --no-tests=fail --no-capture`.
A mismatch prints replacement text between `ACTUAL-BEGIN` and
`ACTUAL-END`; verify it against the intended behavior, update only that corpus's
`eon/tools/eon-bench/tests/fixtures/gate/<id>.txt`, then rerun for the next case.
Record the producer revision, corpus seed/version and 80x24 grid in the bead.
Re-capture is a deliberate oracle update, not a way to dismiss a regression.
Tier 1 sets `EON_BENCH_TRACE_BLOCKING=1` only on its isolated Orbit: diagnostics
backpressure the host until the raw receive thread drains them into a channel.
The gate removes this override from timed children. Ordinary diagnostics stay
nonblocking by default; do not enable blocking mode for timing.
On macOS, Orbit retries ENOBUFS/EAGAIN with a 1 ms pause for at most 60 seconds
per record. After the first timeout it stays in drop mode for the rest of the
process, so a collector that never drains cannot repeatedly stall the host.
Permanent errors and timeouts count as lost records and invalidate evidence.
macOS defaults to a 2048-byte Unix datagram limit (`net.local.dgram.maxdgram`);
EMSGSIZE is a permanent, counted failure even below the trace's 4096-byte cap.

`gate` compares release builds on the same Linux machine under normal load via
the coordinator's ordinary heavy-command wrapper (`heavy.sh`), without booking a
quiet window. It runs the six full corpora through detached and attached Orbit,
then `terminals --subject eon` (cat64 and the five kitten workloads) on private
Sway with lavapipe, using ten samples after two warmups per cell and ten kitten
repetitions. Every sample records both elapsed seconds and deterministic
`work_instructions` (retired user-space instructions from direct
`perf_event_open(2)` with `inherit | exclude_kernel | exclude_hv`, requiring
`>= 90%` PMU active duty cycle; Orbit counts host + Bend worker, Terminals
counts the Eon application tree excluding the held workload). On hybrid Linux
hosts, `--cpus` must be a non-empty subset of a single hybrid PMU's CPU list
(for example `--cpus 2,4,6,8` on a 16-CPU Intel hybrid host: four distinct
physical P-cores), verified by an untimed `perf_event_open` self-probe before
launching suites.

A comparison uses exact early stop and at most two rounds:

- **Round 1 early stop:** if zero cells flag wall-clock (`p50 > 1.25x` AND
  nearest-rank `p95 > 1.25x` baseline) or work-counter (`work_instructions_p50
  > 1.05x` on `orbit/*`, `> 1.10x` on `terminals/*`), `gate` stops immediately
  after Round 1 (`early_stop: true`, `rounds_run: 1`) and passes.
- **One confirmation rerun (Round 2):** if one or more cells flag in Round 1
  (including a noisy `> 1.25x` wall-clock spike whose `work_instructions_p50`
  stays flat within `<= 1.02x` baseline), `gate` runs Round 2 once. A noisy
  Round-1 wall flag with flat work counter clears into `noise_cleared` if Round
  2 has neither a wall nor a work flag on that cell.
- **Confirmed failure:** `gate` fails when the **same cell** confirms wall-clock
  regression (`p50 > 1.25x` and `p95 > 1.25x` in both rounds) or work-counter
  regression (`work_instructions_p50 > 1.05x` Orbit / `> 1.10x` Terminals in
  both rounds). Equality, one slow statistic, different cells across rounds, or
  a single-round spike does not confirm a regression. A failed or incomplete
  suite, missing/zero/multiplexed `work_instructions`, invalid sample, changed
  machine, or different fixed conditions fails the check.

Each complete run records Linux Mains supplies at start and end in
`run-N-power.json`; unavailable AC state, an endpoint change or a difference
from the baseline invalidates timing before any regression decision. A machine
without an observable Linux `Mains` power supply cannot pass Tier 2; record
the missing check in the owning bead. An interrupted run retains a null end.
Endpoint checks cannot detect unplugging and reconnecting entirely between
observations. Rendered completion is not pixel/frame latency; GPU hardware
timing is outside this baseline. No hosted timing job runs on shared CI
machines.

Build both revisions' Eon and Orbit release artifacts and the candidate's
release bench first. Use that bench for both runs so they share the same cell
keys. Record the parent into a fresh baseline (`--record-baseline` defaults
`--max-load` to `16` and requires `--cpus` pinned to one core class). Find the
parent Orbit executable in its package's `bin/` directory. `--source-tree`
identifies the measured build. The receipt records the bench build separately.
Run both baseline recording and candidate comparison through `heavy.sh` under
normal load (see [When a run needs a quiet window](#when-a-run-needs-a-quiet-window)).

```sh
baseline_dir="${XDG_STATE_HOME:-$HOME/.local/state}/eon-bench"
mkdir -p "$baseline_dir"
CANDIDATE_BENCH/bin/eon-bench gate --baseline "$baseline_dir/baseline-MACHINE-eon-orbit.json" \
  --record-baseline --eon PARENT_EON/bin/eon --orbit PARENT_ORBIT_EXECUTABLE \
  --source-tree PARENT_TREE \
  --cpus 2,4,6,8 --max-load 16 --out /absolute/fresh/baseline-evidence
# Candidate revision: inherits the baseline's affinity and load ceiling.
CANDIDATE_BENCH/bin/eon-bench gate --baseline "$baseline_dir/baseline-MACHINE-eon-orbit.json" \
  --eon CANDIDATE_EON/bin/eon --orbit CANDIDATE_ORBIT/bin/eon-orbit \
  --source-tree CANDIDATE_TREE \
  --out /absolute/fresh/gate-evidence
```

Without `--out`, the command creates a fresh directory under
`~/.cache/eon-bench/`. Baseline schema 2 (`eon-bench-gate`) contains the hashed
local machine ID, fixed machine/suite/corpus/tool/font conditions, 18 cells
with sample count, `p50`/`p95` seconds, and `work_instructions_p50`/`p95`,
required `ac_power.start`/`end` maps of Mains supply names to online booleans,
source tree and artifact identities, and the raw evidence location. Schema-1
baselines are rejected with an upgrade message naming `--record-baseline`. Raw
samples remain in each suite's `result.json`; statistics are recomputed from
them. Untimed preflight checks the baseline destination or its cell keys, single
hybrid PMU homogeneity and `perf_event_open` self-probe, and machine/tool/adapter
conditions (including the Vulkan ICD and Sway identity from the isolated adapter
probe). Comparisons retain each run's candidate build/tool artifacts and write
one or two snapshots plus a schema-2 `result.json` recording `early_stop`,
`rounds_run`, `regressions`, `work_regressions`, and `noise_cleared`. Recording
uses create-new semantics; keep each machine's baseline in
`$XDG_STATE_HOME/eon-bench/` (default `~/.local/state/eon-bench/`), never in the
repository. Keep benchmark numbers and the baseline's SHA-256 in the owning
bead; explain any replacement there. Each machine records its own baseline.
Without a baseline for this machine, record the parent revision first or record
the missing Tier 2 proof in the owning bead. macOS has no rendered timing
baseline yet (macOS `orbit` collects `work_instructions` via
`proc_pid_rusage(RUSAGE_INFO_V4)` when supported by hardware).

### Memory

`nix run .#bench -- memory --eon CANDIDATE/bin/eon --out DIR` measures Linux PSS, with RSS and
anonymous PSS alongside it, at 80×24. Eon, tmux and Zellij are interleaved
by round: two warmup rounds, then ten samples per cell. `--quick` is smoke
only. `--subject eon|tmux|zellij` selects subjects; the wrapper supplies
Nix-pinned tools. Absolute `--orbit`, `--eonbase`, `--tmux` and `--zellij`
paths override them. `--eonbase` names the unwrapped executable so the harness
can supply its private Orbit and diagnostic presentation. `--eon` is required
when Eon is selected and names a candidate built with `nix build --out-link`;
no installed profile is used. `--renderer lavapipe` selects software Vulkan;
`--renderer /dev/dri/renderD128` selects a hardware render node through the
shared headless launcher, rejecting software fallback.

Each subject/round has fresh empty and filled launches, private HOME/XDG
roots and sockets, and bubblewrap PID/network namespaces with
`--die-with-parent`. Root is read-only; output and private tmp/HOMEs are
writable. Spawned commands also use parent-death guards. Namespace teardown
contains daemonized servers after failure, interruption or harness death.
No ambient runtime, profile or desktop is used.

| Measure | Included process set / calculation |
|---|---|
| `server-start` | Server plus one empty terminal. Eon includes its real terminal-mode eonbase supervisor, its Orbit host and Bend worker; reference engines live inside their servers. |
| `empty-terminal`, `filled-terminal` | For every subject, `(total at 50 − total at 1) / 49`, with server and terminal engines included. Eon has one supervisor/first terminal plus 49 independent Orbit host/worker pairs; it measures a terminal-engine cohort, not 50 Eon workspace records. |
| `client-50-filled` | After `(server + native frontend)` minus before `(server)`, with 50 filled terminals, for tmux and Zellij on private PTYs. Eon uses the actual Venus workspace client on private Sway, with 50 filled tabs and one visible tab. Its native-client cohort has 50 real workspace records; the engine slopes above use independent hosts. The same supervisor and 50 Orbit host/worker pairs are included before/after, plus Venus after; workload, Sway, D-Bus and harness processes are excluded. |
| `diagnostic-supervisor-alone` | Eon supervisor only, separate from the startup comparison. |
| `diagnostic-codec-server-attach` | Eon server/engine PSS change for a diagnostic canonical-codec client attached to all 50 hosts. It excludes the diagnostic frontend, verifies every reader and connection around sampling, and is separate from native-client comparisons. |

Eon trails tmux in the recorded startup, empty-terminal and filled-terminal
PSS comparisons. `eon-ypy0a` owns reducing those gaps; published results retain
the losses and name that fix bead.

[Recorded Venus client rows](benchmarks/venus-client-memory-2026-11-08.md)
show software and Intel hardware beside the earlier tmux/Zellij cohort,
with raw result JSON and native process evidence.

Every workload child is excluded. The filled payload is exactly 10,000
numbered 72-column ASCII lines, CRLF-separated without a final newline. The
completion writer obtains a DSR reply before sampling; children verify their
PTY grid and hold the session open. The codec diagnostic checks all Orbit
viewports against the last 24 lines and records history counts. Native
clients are checked through client listings and the focused-viewport dump.
Tmux and Zellij use 10,000 history rows and no status/plugin panes; Orbit uses
its runtime byte budget. Equal emitted bytes do not guarantee equal retained
history. Venus process memory includes graphics allocations mapped into
`smaps_rollup`; GPU allocations outside those mappings and leak bounds are
outside this suite. Each native-client launch records its actual adapter, ICD,
compositor, private environment, process sets and raw trace. Publish software
and hardware cohorts separately whenever both are available.

Zellij is background-created with a layout. Its pinned background mode starts
at 50×50, so a temporary native client establishes 80×24 and detaches before
output. Setup allocations may remain; this is not a never-attached server.
Eon similarly uses its excluded diagnostic presentation to establish its first
grid, then detaches it before output.

`--settle-ms` defaults to 1000; `--deadline` bounds each subject launch at
300 s. Shared `--max-load`, `--load-wait` and `--cpus` controls apply. Memory
measurements need no quiet window. The suite records load with each sample
and snapshot.
Before isolation, `live-artifacts.json` records observed live executable-path
and backing-inode matches for the candidate Orbit/eonbase binaries (Nix may
hardlink identical executables under different store paths). Other mappings and background
applications remain uncontrolled. RSS sums double-count shared pages; PSS is
the primary comparison and anonymous PSS gives a second view.

`result.json` uses suite schema 1. For each metric (`pss_bytes`, `rss_bytes`,
`pss_anon_bytes`), sample counters `<metric>_before`, `<metric>_after` and
`denominator` define `(after − before) / denominator`; absolute measures use
zero before. Signed deltas are preserved. Seconds are collection time, not
throughput. `summary.md` reports MiB median and nearest-rank p05–p95 (with ten
samples, min–max), separating diagnostics from native-client comparisons.
`evidence/` retains exact commands/configuration, completion reports, oracle
records, PID/start-time/parent identities, process sets, and every raw
`smaps_rollup`. Empty sets, missing/reused processes, missing fields and
failed/disconnected diagnostic readers fail the run. Incomplete runs retain
evidence and remove result/summary. These Linux measures follow the four
axes of Superlogical Rex's comparison, not its macOS `phys_footprint` values.

### Headless display launcher

`nix run .#bench -- headless --eon PATH --out DIR` checks a Nix candidate on
an isolated Linux headless Sway at 1280×800. Build the candidate with an
out-link, never an installed profile. The shared `launcher.rs` owns Sway,
D-Bus, a cleared subject environment, HOME, configuration, state, short
runtime roots and process identity checks. The response, Venus memory and
terminal comparison suites use the same launcher.

Socket files alone do not admit clients: startup waits for a successful Sway
IPC output query within its existing deadline. `sway-ipc.log` retains the
last probe's status and reply.

The `headless` check reuses the memory suite's bubblewrap containment: private
PID/network namespaces, read-only host root, writable evidence and private
`/tmp` and `/run`. An interruption destroys the namespace, including daemonized
children. No ambient Wayland/D-Bus socket, activation token or Eon namespace
is inherited by a launched subject. Sway uses pixman for software mode;
Venus's GPU is recorded separately. `--renderer lavapipe` (default) selects the Nix-pinned Mesa Vulkan
ICD without hardware devices. `--renderer /dev/dri/renderD128` exposes only
that render node, uses a GLES Sway compositor to provide dmabuf, and rejects
software fallback. Mesa's EGL vendor file, GBM backend and DRI drivers are
supplied by the bench closure. Hardware mode pins `VK_DRIVER_FILES` to that
Mesa's Vulkan manifest directory; `result.json` records it (software mode
records the lavapipe manifest file). Available nodes vary by host.
The `headless` D-Bus uses a self-contained session policy without host service
activation and must be listening before Sway starts. Response keeps D-Bus's
`--session` configuration and startup ordering. The bench closure supplies
the compositor, bus and software renderer outside
the product closure. The smoke dismisses the startup picker through Eon's
`popup hide` CLI; it needs no input injector.

For an existing private artifact directory in `display_root`:

```sh
nix build .#default --out-link "$display_root/candidate"
nix build .#bench --out-link "$display_root/bench"
"$display_root/bench/bin/eon-bench" headless \
  --eon "$display_root/candidate/bin/eon" --out "$display_root/lavapipe"
"$display_root/bench/bin/eon-bench" headless \
  --eon "$display_root/candidate/bin/eon" --out "$display_root/hardware" \
  --renderer /dev/dri/renderD128
```

Use the active coordinator's heavy-command wrapper for builds and benchmark
runs. `--out` must not exist. `result.json` records the candidate, private roots,
Sway version, actual output mode, requested renderer and Venus's reported GPU,
load and startup/stop result. A presented terminal and the expected renderer
must be observed before Stop succeeds. Trace and process logs stay beside it.
This is a startup/cleanup check, without throughput, memory or latency claims.

### Installed journeys

`eon-bench journey --eon PATH --case compositor-close --out DIR` uses Sway's
`[con_id] kill` to send `xdg_toplevel.close` and passes if the window disappears,
the supervisor exits with status 0, and no candidate processes survive, all
without a teardown Stop.

On Linux, run `nix develop -c eon-test -p eon-bench --profile compositor-journey
--no-tests=fail` through the heavy-command wrapper to check real Sway close.
Set `EON_BENCH_CLOSE_BENCH` to the Nix `.#bench` output's `bin/eon-bench`,
`EON_BENCH_CLOSE_EON` to `.#default`'s `bin/eon`, and `EON_BENCH_CLOSE_OUT`
to a new directory under the sandbox-writable `CARGO_TARGET_DIR`. Build the
bench and product from the same clean checkout used to run the test so their
receipt revisions match. The default and `bench-gate` profiles skip this test. Failures leave
`result.json`, launch logs, and any pre-cleanup prompt capture in the output.

`eon-bench journey (--eon PATH | --bundle ARCHIVE) --case first-launch --out DIR`
runs one Eon window on the shared private 1280×800 Sway launcher. Use an
x86_64 Linux candidate and a fresh evidence directory. `--eon` names a Nix
candidate's `bin/eon`; `--bundle` names the Nix-free release archive (see
[Nix-free bundle journeys](#nix-free-bundle-journeys)). The case starts bare `eon` with two
projects in private Zoxide history. At picker readiness it checks that Sway's
Wayland app ID matches the installed `eon.desktop` filename stem. It selects a
project and checks that the first pane runs its shell there. The picker PNG
must show the prompt, tutor hint and both result rows. The pane PNG must show
non-background pixels in the pane text area. The run passes
after `eon window stop all --json`
acknowledges the observed generation and no candidate process remains.

`eon-bench journey --eon PATH --case tutor --out DIR --output-size WIDTHxHEIGHT`
uses the same private launcher with a synthetic Git project and a local Demo
agent. Run it at 1280×800 and 1728×1117. It walks the installed tutor with
`next` using the packaged interactive shell, checks each complete card and
returned prompt in the live two-column grid, and writes `capture-agents.png`
with the sidebar open. The receipt includes the catalog hash, actual grids,
compositor output and presentation evidence, navigation and cleanup. Inspect
both PNGs for the lesson, prompt, companion pane, Bar, hints and Agents. The
Nix bench wrapper supplies Git. The final step ends the private client and
checks that reattaching restores the same terminals and layout.

Use the active coordinator's heavy-command wrapper for all builds and journey
runs. In this example `journey_root` is an existing private artifact directory,
`heavy_runner` names that wrapper, and `CARGO_TARGET_DIR` names your own target.

```sh
bash "$heavy_runner" env CARGO_TARGET_DIR="$CARGO_TARGET_DIR" \
  nix build .#default --out-link "$journey_root/candidate"
bash "$heavy_runner" env CARGO_TARGET_DIR="$CARGO_TARGET_DIR" \
  nix build .#bench --out-link "$journey_root/bench"
bash "$heavy_runner" env CARGO_TARGET_DIR="$CARGO_TARGET_DIR" \
  "$journey_root/bench/bin/eon-bench" journey \
  --eon "$journey_root/candidate/bin/eon" --case first-launch --out "$journey_root/g1"
```

Exit 0 means the case and Stop passed. Exit 1 means a run failed. Exit 2
means the arguments were invalid. `DIR` must be new. `result.json` schema 1
records the case, the `mode` (`nix` or `bundle`), product root and its source
receipt when present, resolved Eon executable, bench build identity and
SHA-256, overall result and seconds.
The ordered `steps` array gives each attempted step's `name`, `kind`,
`result`, `seconds`, and `evidence` on success or `error` on failure. Before
case steps, the `versions` row records component identities and checks the Eon
build against the product's source receipt when present.

| Step kind | Evidence on success |
| --- | --- |
| `setup` | Case-specific fixture values, including the seeded project paths in first-launch |
| `cli` | Command output or its structured reply. A background launch has null `stdout` and writes `eon.log` |
| `send` | The candidate's `pane send --json` reply |
| `wait` | The matching session or terminal observation. First launch records `wayland_app_id` at picker readiness. A timed-out wait reports the last observation |
| `capture` | PNG `file`, `width`, `height`, and the case's `pixels` measurements |
| `check` | Case-specific state evidence, or a bundle origin audit with jailed process identities and the count of `outside` processes |
| `fit` | The live pane viewport, card dimensions, and presented terminal revision |
| `cleanup` | The Stop `reply` and `live_candidate_processes` count, or the removed bundle extraction |

Cases are Rust step lists under `eon/tools/eon-bench/src/journey/`. A step calls
the candidate CLI, sends to an explicit pane or popup ID, waits for an
`eon session --json` predicate with optional CLI reads, or captures with
`grim`. The first-launch case allows 45 seconds for the picker and 10 seconds
each for the filtered query, shell readiness, and each capture. The picker
budget includes the default animation. Predicates advance as soon as they
hold, and mutating calls are sent once. The image check measures the saved
1280×800 PNG at a fixed inset of each text area, excluding chrome and the
sidebar. The sandbox exposes the Nix store, private system files and the
new evidence directory at `/evidence`. It has its own terminal session, and
the outer runner tears down the namespace after 180 seconds.
For a beta proof, pass the out-link to the receipt-bearing product output.

#### Installed proof harness and matrices (`eon-igae.7`)

For interactive or multi-step installed-contract proofs on the same private
1280×800 Sway isolation, use `eon-bench installed` with packaged drivers under
`eon/tools/eon-bench/proof/` (`$BENCH/share/eon-bench/proof/`). See
[`docs/installed-proof/README.md`](installed-proof/README.md) for the outer
invocation, check classification across all 14 `eon-igae.7` proof matrices,
preflight gates, and the human checklist in
[`docs/installed-proof/VISUAL-SITTING.md`](installed-proof/VISUAL-SITTING.md).

#### Nix-free bundle journeys

`--bundle ARCHIVE` runs the same case against the Nix-free archive
(`eon-VERSION-x86_64-linux.tar.zst`, from `nix build .#manual-bundle`). Each
run extracts the archive into a fresh `/evidence/bundle`, hashing the same
bytes it feeds to tar. The extraction must hold one top-level directory, and
its `provenance.json`, product root, `eon` entrypoint and
`share/eon-source-receipt.json` must all resolve inside it; the receipt's
`build` is what the `versions` row must match.

```sh
bash "$heavy_runner" nix build .#manual-bundle --out-link "$journey_root/bundle"
bash "$heavy_runner" "$journey_root/bench/bin/eon-bench" journey \
  --bundle "$journey_root/bundle/eon-VERSION-x86_64-linux.tar.zst" \
  --case first-launch --out "$journey_root/g2"
```

Every candidate program (the launch, each `eon` CLI call, the Zoxide seed and
Stop) runs in one jail, while Sway, D-Bus, `grim` and ImageMagick stay in the
outer journey sandbox. Sway's command socket sits in a runtime directory no
jail bind reaches, because Sway runs whatever command that socket is sent
outside the jail; the jail keeps the Wayland and D-Bus sockets. The jail is one persistent PID namespace with a fresh
procfs, so `/nix` is absent even through `/proc/*/root`. Its only host files
are the bundle's declared host boundary ([MANUAL-BUNDLE.md](MANUAL-BUNDLE.md):
glibc, `libgcc_s`, `libwayland-client`), the host's Mesa lavapipe driver
(`/usr/share/vulkan/icd.d/lvp_icd.json` and the libraries the host loader lists
for it), `/etc/ld.so.cache` and `/bin/sh`. `PATH` is `/usr/bin:/bin`, whose
directories hold only `sh` and `dash`. `XDG_DATA_DIRS` and `XDG_CONFIG_DIRS`
point at empty private directories, and no environment value may name `/nix`.
The host's Vulkan loader is never mounted. The host therefore needs a merged
`/usr`, glibc at or above the archive's `relink.glibc_floor`, and Mesa
lavapipe; Ubuntu 24.04 qualifies, NixOS does not. The run fails readably
naming a missing prerequisite.

Bundle mode adds these rows to the receipt:

- `bundle` (`setup`): archive path, SHA-256 and size, the extraction, product
  root, entrypoint, provenance `package` and `glibc_floor`.
- `host` (`setup`): a probe inside the jail. It records the host loader and
  glibc, the PATH tools and the visible processes, and fails on any way to
  `/nix` or to Sway's command socket, any process outside the jail, a tool
  other than `sh` and `dash`, or a missing Wayland socket.
  It also records the host set.
- `origins-picker-ready` and `origins-first-shell` (`check`): audits of every
  live process in the journey sandbox, whatever its environment. Outside the jail, none may run from the extraction.
  Inside, each must run from the extraction or the host set, name no `/nix`
  in its environment, and map only files from the evidence directory, devices,
  memfds and the host set. Only Venus may map lavapipe's own libraries, and it
  must map the bundled `libvulkan.so.1` and the host driver. The picker audit
  requires live Yazi and fzf; the shell audit requires the supervisor, Venus,
  Orbit and Nushell.
- `doctor` (`cli`), after the case steps: `eon doctor --json` in the jail. It
  records the report and requires exit 0, no FAIL by check ID, and a passing
  `editor` check.
- `remove-bundle` (`cleanup`): the extraction, complete or partial, is
  removed once process cleanup succeeded and no process runs from or maps
  it. When the row keeps it, or the run limit stops the inner run, the outer
  run removes it after the journey sandbox's PID namespace is gone.

A failed `wait` row carries the last lines of `eon.log`.

The proof is that no store lookup succeeds and none is required; probes that
fail are not traced. That covers one host distribution and a software
renderer. Hardware GPUs and other distributions belong to the release's VM
proof. A release proof runs `--bundle` on the exact frozen archive, because
the archive embeds its source revision.

#### Nix-free direct update

`eon-bench journey --bundle A --next B --case update-direct --out DIR` proves
that an installed Nix-free archive updates itself and refuses a bad release.
A is the candidate archive; B is a second build of the same source and the
same bundle attribute with Eon's patch version raised by one. The case starts
no window: every step is a CLI call in the same jail as above, whose host set
adds the installer's declared host boundary ([INSTALLER.md](INSTALLER.md)),
`/usr/bin/ssh-keygen` and `/usr/bin/timeout` with the libraries the host
loader lists for them.

The release network is `eon-fake-curl` (`eon/tools/fake-curl`, built static by
`nix/fake-curl.nix` and named by `EON_BENCH_FAKE_CURL`). The jail binds it at
`/usr/bin/curl`, where the installer finds curl, and, after each install,
over every `nix/store/*/bin/curl` in the selected payload, where the bundle
launcher points `EON_CURL`. It serves the fixture's routes and logs each
request; any argument its two callers do not pass today exits 2. The journey
sandbox has no network, so nothing reaches GitHub. The release key is a
throwaway ed25519 key made in the sandbox's private `/tmp` and deleted once
the fixture is signed.

B needs its own build. From a checkout at the frozen revision `rev`:

```sh
bash "$heavy_runner" nix build .#manual-bundle --out-link "$journey_root/a"
mkdir "$journey_root/next-src"
git archive --format=tar "$rev" | tar -x -C "$journey_root/next-src"
# Raise eon's patch version (0.1.28 to 0.1.29, say) in
# "$journey_root/next-src/eon/crates/eon/Cargo.toml", then refresh its
# Cargo.lock entry; nothing else may change.
nix develop -c cargo metadata --offline --format-version 1 \
  --manifest-path "$journey_root/next-src/Cargo.toml" >/dev/null
bash "$heavy_runner" nix build "path:$journey_root/next-src#manual-bundle" --out-link "$journey_root/b"
bash "$heavy_runner" "$journey_root/bench/bin/eon-bench" journey \
  --bundle "$journey_root/a/eon-VERSION-x86_64-linux.tar.zst" \
  --next "$journey_root/b/eon-NEXT-x86_64-linux.tar.zst" \
  --case update-direct --out "$journey_root/g4"
```

B's build reruns the Linux `eon-tests` check, which the bundle's source
receipt depends on, so it costs about one package build. The case runs once
per release proof, not at landings. A source copy has no git metadata, so B's
receipt names no revision; the case refuses two receipts that name different
revisions.

The receipt's rows, in order:

- `bundle` and `next` (`setup`): each archive extracted and identified: the
  version from its top-level directory, the build and revision from its
  source receipt, the SHA-256 of its bytes. B's extraction is removed at
  once; B must be newer and a different build.
- `host` (`setup`): the jail probe, with the installer tools and the fake
  curl on `PATH` and no Wayland socket required.
- `release` (`setup`): the keys, `allowed_signers` (`eon-release
  namespaces="eon-bundle"`), installer-format `SHA256SUMS` for A and B signed
  with `ssh-keygen -Y sign -n eon-bundle`, the GitHub release listing, and
  three bad variants of B's release.
- `install-a` (`cli`): A's own bundled `eon-install` installs A into
  `/evidence/prefix` from A's signed release; `remove-installer-bundle` then
  removes A's extraction.
- `versions-a`, then `baseline`: the prefix exactly as A's installer left it,
  itself included: every entry's type and mode, each link's target and each
  file's SHA-256, by exact path.
- `configure` (`[updates] bundle_prefix` and `allowed_signers` in
  `config.toml`), and `check`: `eon update --check --json` reports B
  `available` at its exact archive URL, with install capability.
- Three `refusal` rows. Each runs `eon update --install --yes --json` against
  one bad release: `SHA256SUMS.sig` from a key not in
  `allowed_signers`; `SHA256SUMS` edited after signing; and B's archive with
  a zstd skippable frame appended (the same tree, other bytes, so only the
  installer's SHA-256 check can refuse it). Each must exit 1 and report
  `verification-failed` with the selection unchanged; fetch both checksum
  files, and the archive only in the third; and leave every entry of the
  prefix, payload file contents included, as it was. The one allowed change is
  the empty 0600 `.eon-update.lock` that `eon update --install` creates.
  `eon versions` still runs A. `remove-tampered-archive` then removes the
  tampered copy.
- `install-b`, `versions-b` and `check-current`: B's payload must be absent
  before its install, which then selects B
  and keeps A's payload, the next `eon versions` runs B's version and build
  as read from B's archive, and a fresh check reports `current`.
- `survivors`, then `remove-*` rows for the prefix and any kept extraction.

Not covered: the real bundled curl, TLS and the GitHub API; the release
workflow's three-file `SHA256SUMS` and real signature, which the release
proof checks on the published files; an update while an Eon window runs.

### Terminal comparison

The recorded comparison uses these explicit flags (replace `STAGED_TREE_HASH`
with `git write-tree` after staging the source used to build both packages):

```sh
nix run .#bench -- terminals --eon CANDIDATE/bin/eon --out NEW_DIR \
  --source-tree STAGED_TREE_HASH --renderer lavapipe \
  --samples 10 --warmups 2 --kitten-repetitions 10 \
  --cpus 2,4,6,8 --max-load 8 --load-wait 10 --deadline 180
```

The hardware cohort uses `--renderer /dev/dri/renderD128`. Use a fresh output
directory and, for pre-release cross-terminal comparisons (or an explicitly
granted idle-GPU cohort), a [quiet window](#when-a-run-needs-a-quiet-window).
This compares Eon, foot, Alacritty, kitty, Ghostty and WezTerm on the shared
headless launcher. The bench closure pins reference binaries through the
flake's nixpkgs lock, and Herdr's official app/core binary archives by version
URL and SHA-256. References stay outside the product closure. Herdr uses its
existing `space.new` CLI to open the workload after its native window and
status are ready. One owned asynchronous request allows grid calibration
while its reply is pending; creation is never retried. An optional subject's
failure is a gap, with incomplete cells excluded from statistics and the
run marked incomplete. Partial observations remain as evidence. Load-gate
timeouts abort as environment failures. One deadline covers sample setup,
startup, waits and workload; bounded cleanup still runs after failure.
Historical availability observations dated 2026-11-08 found no downloadable
Linux Tern build (closed beta) and no cheap existing pinned Termua package.
Their recorded check date is data; refresh availability before a future
comparison. Zed is out of scope for this comparison.

Each fresh subject reports an 80×24 grid from its PTY. Native window and
actual grid settle for one second before go. The child checks the grid at go,
where a resize withdraws the go and the rig settles again, failing the subject
after five admissions. It checks again after the workload, where a change
fails the sample as a grid change. Private Sway floating-window calibration
accounts for differing chrome and cell metrics. All subjects select the same
pinned DejaVu Sans Mono regular font at 16 logical pixels (12 points at
96 DPI), with the same Nix-pinned fallback font directories. Build the
candidate and bench from the same flake tree: the private namespace mounts
the bench's font-only configuration over the product wrapper's fontconfig
file, excluding host fonts without changing the installed package. The
candidate's Venus wrapper must name that exact fontconfig file. Host home
and per-user profile paths are masked; only explicit run inputs are bound
back. Each sample records its native Sway window dimensions and distinguishes
positive adapter identity from a check that merely saw no software renderer.
Reference configuration and logs stay beside every sample.
Scrollback limits are recorded by subject: Eon uses Orbit's fixed 16 MiB
budget; Ghostty uses a byte budget; line-based references use 10,000 lines.
They are distinct limits, so these are configured application comparisons,
not isolated renderer measurements.

Workloads are the shared 64 MiB `cat64` corpus and each pinned
`kitten __benchmark__ --render` workload. The writer's status reply or
kitten's own reply timer measures parser/PTY completion while rendering is
enabled, not delivery of the last pixel. Kitten reports rounded durations
and rates; its byte count is inferred, as in the Orbit suite. A final untimed
marker/status reply, Eon's visible-text CLI check and retained `final.png`
provide completion evidence. The images case times protocol consumption;
image-display support is not validated, so it is not an image-rendering rate.
Captures require visual inspection before
publishing a new terminal/version's results. No keystroke-latency claim.

Runs rotate subject order within each workload and interleave the default
two warmups and ten timed rounds. The shared load gate applies before each
sample; natural load immediately before/after its workload stays in the
sample evidence. `--quick` reduces kitten repetitions to one and selects the
shared one warmup/three samples; `cat64` keeps its pinned corpus. `--only`,
`--subject`, `--kitten-repetitions`, `--deadline`, and the shared suite flags
allow focused runs. A sample deadline covers blocked output writes as well
as terminal startup. Failures remain in `result.json` with no invented timing;
required-subject failures make the command fail. The output directory must
not exist and cannot be reused.

`result.json` keeps the common schema-1 cells/statistics (including
`work_instructions` for pinned Linux Eon throughput runs, counting the Eon
application tree excluding the held workload over `[go, done]`) plus
`observations`, `gaps`, `failures`, font identity and requested renderer.
Per-run directories retain actual grid, native config, logs, adapter evidence,
input hashes, load, completion reports and screenshots. `summary.tsv` is a
convenience projection. Run lavapipe and any explicit hardware render node
separately;
keep their labels and actual adapter evidence with every published table.
The suite runs the shared `headless` check once as an untimed Eon adapter
preflight and retains `adapter/result.json` and its trace. Timed subjects do
not enable EON_BENCH_TRACE; their Eon adapter identity explicitly cites this
preflight of the same candidate and requested renderer. GL references use
the pinned Mesa software stack in lavapipe mode; foot renders on the CPU.
Hardware samples exclude lavapipe from the Vulkan ICD list; detected
software fallback is an error. Native adapter logs are retained where the
reference exposes them. Use the
coordinator's heavy wrapper for builds and measured runs, and never the
active display, installed profile or a live Eon root.

#### Multiplexer overhead and one-window memory

The same `terminals` rig accepts opt-in `--subject foot-tmux` and
`--subject foot-zellij`. These run one pane inside the pinned foot, with
private mux configuration and sockets, status/pane chrome disabled, and the
same inner 80×24 PTY checks. Select bare foot in the same cohort to compute
`multiplexer.tsv`: the median native-VT status-reply time ratio to foot,
`100 * (ratio - 1)` percent overhead, and reciprocal completion-rate ratio.
The clock stops when foot answers for bare foot, tmux or Zellij answers for
the respective mux row, or Orbit answers for Eon. Foot's work on the mux's
redraws is mostly outside this timer, so the reported mux overhead may
understate the cost of the mux and foot together. Eon's row is an application
comparison; it does not isolate a renderer or mux cause.

```sh
nix run .#bench -- terminals --eon CANDIDATE/bin/eon --out NEW_DIR \
  --source-tree STAGED_TREE_HASH --renderer lavapipe \
  --subject foot --subject foot-tmux --subject foot-zellij --subject eon \
  --samples 10 --warmups 2 --kitten-repetitions 10 \
  --cpus 2,4,6,8 --max-load 8 --load-wait 10 --deadline 180
```

For per-window memory select `--only memory-empty --only memory-filled`
and explicitly select `--subject eon --subject foot --subject ghostty`.
`memory-filled` reuses memory's 10,000 numbered 72-column lines. Output
completion is followed by one second of settling, without clearing loaded
history. Empty clears the earlier setup text to leave a blank viewport.
Only Eon's screen content is checked in code, through an untimed `eon pane
read` before the one-second settle; foot/Ghostty have no programmatic content
oracle and their representative retained captures are inspected visually.
`window-memory.md` reports MiB PSS, RSS and anonymous PSS, median
and nearest-rank p05–p95, for each complete cell; `memory.json` retains raw
rollups and process identities. With ten samples this range is min–max.
Memory cells' `seconds` is collection duration, not output throughput;
their byte counters are the measures, and they are omitted from the
throughput TSV. The default comparison workloads and subjects are unchanged.

One fresh application's process tree counts as one window: Eon's supervisor,
Venus, Orbit hosts/Bend workers and support processes, or foot/Ghostty's
application processes. The held workload subtree, driver, compositor and
D-Bus are excluded. A separate Venus-only row is attribution. PID/start-time
and process-set checks reject churn during collection. This measures a
fresh window total, not the marginal cost of adding a second window or the
memory suite's native-client attachment delta. PSS depends on shared mappings
on the warm host, includes mapped graphics allocations and excludes GPU memory
outside process mappings; fresh launches establish no leak bound. Record both
requested renderer and available adapter evidence, as for throughput.

### Native idle input response

`eon-bench response --eon PATH --out DIR` is an on-demand Linux/Wayland test,
outside the default `eon-test` run. It starts its own headless Sway, virtual
keyboard/pointer primer, D-Bus, HOME, configuration, state and two short runtime
roots. It never uses the calling desktop's display, seat, D-Bus or Eon root.
The candidate must be a Nix store executable; build it with an out-link so GC
cannot remove it between build and observation. The probe does not build,
install or refresh a profile, and creates machine pressure only when
`--pressure` asks for it (see Pressure and telemetry below).

The bench wrapper supplies the Nix-pinned D-Bus session configuration;
the private response bus uses it without depending on `/etc/dbus-1/session.conf`.
Provide `wdotool` on PATH (it is not in the pinned nixpkgs). For example,
from the candidate checkout, with an existing private artifact directory in
`response_root`:

```sh
nix build .#default --out-link "$response_root/candidate"
nix build .#bench --out-link "$response_root/bench"
"$response_root/bench/bin/eon-bench" response \
  --eon "$response_root/candidate/bin/eon" --out "$response_root/idle" --samples 3
```

Follow the active machine coordinator's load gate and heavy-command wrapper for
the builds. `--out` must not exist. The probe creates private directories below
`/run/user/<uid>`; the Eon root must fit the existing 19-byte limit. No seed from
the person's Zoxide database is needed: the probe dismisses its startup picker
with the documented Escape action after the surface is presented. All terminals
run the benchmark's raw-input fixture, including its configured Git popup.

Cases cover tab clicks and Ctrl+Tab, pane clicks and Alt+J, column-terminal
clicks and Alt+L, popup opening, the Shortcuts header button and Alt+/,
an attention-inbox filter click, typing and an eight-key burst. A control
checks separate native ingress and consumption for the Shortcuts dialog key
and inside click, without leaking either into a terminal. Each tab, pane, popup
and column switch is followed by Escape (return keyboard focus from chrome,
without selecting or reattaching a terminal), then a typed key: only that fixture may
receive it, and its visible counter must increment.
The fixture draws its identity and response counter as high-contrast terminal
cells, beside the received key and count. The compositor capture must contain
the expected identity/counter; a model update or GPU submission alone cannot
pass. Local dialogs and expanded-column focus use image regions calibrated
against the opposite state.
Warm measurements capture only the response region to reduce copy and file I/O;
each sample records its screen rectangle. Calibration and the cold popup use
full-frame captures. The probe keeps setup inputs separate from measured inputs and never retries a
failed measured action. It continues collecting after a correlated visible
response with late or uncertain timing, and exits unsuccessfully at the end.
Missing, rejected or uncorrelated responses stop the run to keep later samples
from inheriting an unsettled action. Sway uses headless pixman rendering; Venus
selects its Vulkan adapter normally. The actual adapter and software flag are
recorded in result.json environment.gpu_adapters. A software-adapter run does
not establish hardware GPU, physical scanout, IME or stress performance.

The default is 100 repetitions per warm case and a 250 ms warm response budget,
overridable with `--samples` and `--bound-ms`. This is a test performance budget,
not a product latency guarantee or a runtime configuration default. Captures
bracket visible response time: an upper bound within budget passes, a lower
bound beyond budget is late, and an interval crossing the budget is inconclusive.
A cold popup observation runs once with a separate six-second budget. Each
burst records all eight send times and their common final cumulative response;
its upper bound covers every key in that burst. A missing response gets a
ten-second observation and thirty-second drain, then
fails with its last observed stages; absence alone does not prove permanent loss.

`DIR/result.json` uses the separate `eon-bench-response` schema 2. It records
settings, environment and artifact identities, every attempted sample and its
stage/capture timestamps, outcomes and median/nearest-rank p95/min/max visible
upper bounds. Absolute monotonic nanoseconds are strings to preserve precision.
`trace.tsv` retains the raw opt-in diagnostics; logs, reference images and failed
before/after PPM captures stay beside it. Fewer than twenty samples make p95 the
maximum. A failed or incomplete run exits 1 and retains its result; exit 2 is a
usage error. Compare cases separately; aggregate numbers mix different actions.

Four sensitivity runs must fail, detecting distinct causes:

```sh
eon-bench response --eon "$response_root/candidate/bin/eon" \
  --out "$response_root/drop" --samples 1 --sensitivity drop
eon-bench response --eon "$response_root/candidate/bin/eon" \
  --out "$response_root/missing" --samples 1 --sensitivity missing
eon-bench response --eon "$response_root/candidate/bin/eon" \
  --out "$response_root/delay" --samples 1 --sensitivity delay
eon-bench response --eon "$response_root/candidate/bin/eon" \
  --out "$response_root/invalid" --samples 1 --sensitivity invalid
```

`drop` records an explicit fixture discard (`fixture-dropped`). `missing`
records receipt but omits the visible effect without refusal (`missing-response`).
`delay` holds the response for twice the budget (`late`, or `inconclusive` if
capture timing straddles the budget). These faults arm only for the measured
typing case and change only the private fixture. `invalid` suppresses one driver send; it must report unobserved ingress
as a harness failure, without claiming a product drop. Production input routing
has no fault-injection switch. The retained
stages distinguish missing native ingress, explicit refusal, a received key with
no effect, and a late visible response. No trace, ambiguous visibility or a
trace sequence gap/loss is a failure, never proof that an input was dropped.

Venus, Runtime and Orbit emit diagnostics only when `EON_BENCH_TRACE` names the
probe's private nonblocking Unix datagram socket. The probe enables this only
for its own product processes. Orbit strips the variable at the PTY child
boundary; the private fixture receives its collector explicitly as an argument.
Input records contain coarse key/modifier/pointer classes and press/release
states, without key codes, typed characters or pointer coordinates. Other
records contain stage names, identities, counts, geometry and adapter metadata;
the fixture records its test counter. Captures include the private fixture's
visible test text and dialogs. Per-process sequences and ending/loss records
detect incomplete traces. Before Stop, every fixture must acknowledge a bounded
shutdown handshake carrying its final sequence and loss count; the collector
must have every record including its end. An
explicit exec handoff ends a producer before its replacement starts; lifecycle
validation keeps those sequences separate even when the PID stays the same.
Disabled hooks retain ordinary behavior. Instrumented idle measurements do not
establish tracing overhead or a performance improvement; stress profiles and
mitigations need separate scheduled proof.

Venus's separate `EON_VENUS_FRAME_TIMINGS` file diagnostic is described in
[`venus/docs/DEVELOPMENT.md`](../venus/docs/DEVELOPMENT.md#frame-timing-diagnostic).

#### Busy terminal topology screen

For the short natural-idle screen, use the same isolated Nix candidates and
a fresh output directory:

```sh
"$response_root/bench/bin/eon-bench" response --eon "$response_root/candidate/bin/eon" \
  --out "$response_root/topologies" --samples 1 --topology-screen yes
```

The screen follows the ordinary warm cases. It requires normal sensitivity
and no resource pressure. Each busy fixture requests 240 batches of 64 KiB of
deterministic terminal output (15728640 bytes per writer), without a pause.
Each batch must receive its own DSR status reply before the next one starts.
The final batch also draws a distinct barcode for the reveal check. Requested
bytes exclude the barcode and DSR query. Unexpected input in a writer's DSR
stream fails the run.

Every writer must be at work while the selected fixture responds, or the
attempt fails. Its terminal host must read output from it between the native
input and the first frame that shows the response, and its last batch must
end after the input plus `--bound-ms`. The response itself uses the existing
visible response and receipt checks.

A topology run turns the agent sidebar off, because three columns beside it
are too narrow for the barcode. Trace senders wait in a topology run when the
trace socket is full, so tracing can slow a writer, a terminal host or the
response. Both apply to its ordinary warm cases too, so do not compare its
times with those of an ordinary run. The `rationale` in its result says
`no sidebar`.

The screen tries `one_unfocused_column`, `two_unfocused_columns`,
`hidden_tab_collapsed_control` (one hidden tab and one collapsed writer),
`zoom_hidden_columns` and `popup_covered` in order. It reveals each writer,
checks its final barcode, and returns to the original selected pane before
the next topology. A response that is late, or whose time is inconclusive
against the bound, is kept as that attempt's status, the screen goes on with
the next topology, and the run fails at the end. Any other failure, such as a
response that does not correlate with its input, stops the screen, and its
attempt is retained with the status `fail`.

The representative workload is `two_unfocused_columns`. It was fixed in
advance and not measured as the best of the five: it has two busy writers
visible beside the selected pane, and the hidden and covered topologies are
its controls with the same number of writers. The screen selects it only when
all five are `on-time`. Otherwise `selected_topology` is null and `rationale`
says that the screen is inconclusive. Each topology gets one input sample, so
compare their times with care.

Schema 2 results also have `topology_screen` (null when disabled) with
`attempts`, `selected_topology` and `rationale`. Each attempt has its exact
topology ID, session layout, response samples, reveal marker, writer pane and
PID, requested bytes and sequences (0 for a writer that never started),
completed DSR trace records, completion flag, status, error and the exact
existing capture names in `artifacts`. Capture names are
`<topology>-setup.ppm`, `<topology>-0-before.ppm`, `<topology>-0-after.ppm` and
`<topology>-<pane>-reveal.ppm` (including p1 on return).
Each `completed_dsr` record's `detail` is the 1-based writer sequence.
The record's `sequence` is the trace packet index. A `busy_start` event in
`trace.tsv` with the writer PID and reveal marker identifies its start.
An early failure may leave some captures absent. The root result must pass
and `private_survivors` must be zero before using the selected topology in
the pressure matrix. A null survivor count means startup did not reach the
explicit cleanup scan.

#### Pressure and telemetry

Every response run writes `DIR/telemetry.tsv`: once a second, and at each warm
case's `begin`, `measure` (after warm-up), `stop` (before its workers are
signalled) and `end`, the host's CPU/IO/memory PSI totals, `pswpin`,
`pswpout`, `pgmajfault`, `MemAvailable`, `Dirty`, `Writeback`, `SwapFree`,
the bench's own cgroup memory, swap, `memory.swap.max`, OOM and
`memory.high` events, reclaimed pages (`pgsteal`) and anonymous refaults
(`workingset_refault_anon`), free space on the pressure filesystem, and per
command name the CPU ticks, major faults, RSS, swap and written bytes of the
processes the probe owns: those it launched and every
private process that sent a trace record (Venus, the supervisor, Orbit hosts,
Sway, D-Bus and fixtures), each checked against its recorded start time. It
reads no terminal contents and no other process's memory or environment.
`result.json` `pressure_cases` gives each warm case, over its measured span
from `measure_ns` to `stop_ns`, its stall time and share per PSI line,
swap-in/out pages, major faults, peak dirty/writeback, minimum available
memory, OOM and `memory.high` events, reclaimed pages, anonymous refaults,
owned-process deltas (per process, so one that exits mid-case keeps its
share) and peaks, and each worker's report. `begin_ns` and `end_ns` bound the
whole window. Peaks and minima cover samples read inside the span, and a
sample read across `measure` or `stop` stays out. For the memory profile,
`cgroup_reclaim_attained` is true when the cgroup both reclaimed pages and
refaulted anonymous pages back in over the span, and false when either count
stayed flat. It is null outside the memory profile, when the case never
measured, or when either count is unreadable. It is cgroup-wide evidence, the
hog included, and host-wide reclaim can produce it while the cgroup is below
`memory.high`. The `owned` `major_faults` and `peak_swap_kb` of Eon's
processes support it, but alone they do not prove that Eon swapped pages back
in. A case that failed before measuring (a refused start, a worker that did not
start, a guard that tripped during warm-up, or a failure just after its
`measure` snapshot) still keeps its record, with the reason in `aborted`, null
`measure_ns` and `stop_ns`, and deltas and peaks over the whole window, its
`begin` and warm-up included.

Each worker report gives its `work` and, from `/proc/self/io`, its
`write_bytes` and `cancelled_write_bytes`. The worker reads them after it has
closed its file, which cancels the file's remaining dirty pages, so
`write_bytes` minus `cancelled_write_bytes` is what went toward the disk,
while the writer's `work` counts bytes handed to the page cache. On macOS,
`write_bytes` comes from `proc_pid_rusage` and there is no cancelled count.

`--pressure` runs each warm case's samples inside its own pressure window; the
cold popup and dialog controls are not under pressure. Workers are separate
`eon-bench pressure-worker` processes that start with the window, warm up for
5 s, stop on SIGTERM at the case end (2 s grace, then SIGKILL) and stop by
themselves at the window deadline. A case whose samples outlast its window,
or whose worker ends early, fails rather than measuring without pressure. The
disk writer's file has no name while writing, so a killed response run leaves
at most one 4 KiB metadata file per worker behind.

| Profile | Load | Bounds |
| --- | --- | --- |
| `cpu-half`, `cpu-all` | spinning threads, half or all of the allowed CPUs | `--pressure-seconds` 10..120 (default 60) per case |
| `disk` | per worker pair: one buffered writer rewriting one file of at most 512 MiB in place, never truncating it, and one loop of 4 KiB file create, write, fsync, rename, directory fsync and removal | `--pressure-workers` 1..2 pairs, at most 2 GiB allocated; `DIR/pressure` must be on a real filesystem (not tmpfs) with 15 GiB free |
| `memory` | one process keeping `--pressure-memory-mib` of pages resident | refuses unless the bench's cgroup sets `memory.max` and `memory.swap.max`, `memory.high` reads as `max` or a byte count, the request plus the cgroup's current use and 512 MiB stays within `memory.max`, what the cgroup would hold above `memory.high` plus 512 MiB fits both the cgroup's remaining swap and host `SwapFree`, and host `MemAvailable` covers the request plus the guard and 512 MiB |

Run memory pressure inside a delegated scope so the hog, the driver and Eon
share one bounded hierarchy, for example
`systemd-run --user --scope -p MemoryHigh=4G -p MemoryMax=6G -p MemorySwapMax=4G eon-bench response ...`.
Above `MemoryHigh` the cgroup reclaims its own pages, and host-wide reclaim
can reach it below that too, so read `cgroup_reclaim_attained` as what the
span showed, whichever side of `MemoryHigh` the hog sat on.
The driver and capture then share that limit; record it with the result.
A window does not start when a guard already holds. While it runs, the
telemetry thread kills its workers at once, whatever the measurement is
doing, and the case and run fail with the reason (teardown continues), when
host `MemAvailable` falls to `--guard-available-mib` (default 6144; lower it
only inside a disposable VM), when the pressure filesystem drops below 10 GiB
free, on any new OOM event in the bench's cgroup, when memory pressure's swap
room in the cgroup or on the host falls to 256 MiB, when a counter a guard
needs becomes unreadable, or when telemetry falls more than 5 s behind or
cannot be written. The `measure` and `stop` snapshots go through the same
guards. A failed telemetry write fails a run without pressure too. The tool
needs no root, IO controller, sysctl, swap or scheduler change, and does not
use `ionice`, which has no effect under kyber. Pressure runs generate their own
load and run at normal caps without a quiet-window booking.

### Venus frames and idle CPU

`eon-bench frames` runs on the shared private Sway launcher. Obtain an explicit
GC-rooted Eon candidate and release bench package from the coordinator before
the run. The candidate must provide logger v2 (`EON_VENUS_FRAME_TIMINGS`),
`[session] animate_working_badge`, `[bar] widgets`, and the pane read/history
and session JSON used by the fixture. Missing capabilities fail with evidence;
there is no compatibility mode. An older candidate needs an explicitly recorded
diagnostic build.

```sh
BENCH/bin/eon-bench frames --eon edge=CANDIDATE/bin/eon \
  --revision edge=CANDIDATE_COMMIT --candidate-tree edge=CANDIDATE_TREE \
  --source-tree BENCH_TREE --out /absolute/fresh/frames-check \
  --mode check --quick --columns 1 --size 1280x720
```

Correctness checks and captures use the coordinator's heavy wrapper. Frames
refuses excessive load immediately and never waits while holding that slot;
measurement/control samples must pass the gate at both recorded load boundaries.
The shared `--load-wait` flag does not apply here. Use a pre-release
[quiet window](#when-a-run-needs-a-quiet-window) (or an explicitly granted
idle-GPU exception) for `--mode measure` and `--mode control`. After the
untimed check, use `--mode measure`, omit
`--quick`, and keep the recorded conditions.
`--eon`, `--revision` and `--candidate-tree` accept a second matching label to
interleave two candidates within each cell and round in the same booking.
The bench tree is independent of both candidate trees. Preserve all artifacts
and diagnostic patches needed to repeat a comparison.

The full matrix uses cat64 and all five pinned kitten workloads with `--render`
at a verified 80x24 grid, and dense numbered colored CJK/Nerd text for wheel,
pixel and idle workloads. Scroll/idle use one and four columns at 1280x720 and
2560x1440. The primary font is DejaVu Sans Mono at 16 pixels and line height
1.2; a separate pinned bench font configuration provides CJK and Nerd glyphs,
with coverage and exact file hashes recorded. It does not change other suites'
font conditions or the product closure. The working badge and animated bar
widgets are disabled; there are no working agents. Cursor escape sequences
choose blinking or steady block cursors.

Defaults are ten measured samples after two warmups, five seconds of scroll
input at 30 Hz (one wheel step or four native pixels per event), a separately
reported two-second kinetic tail after a pixel stop, and thirty seconds idle.
The input fixture checks retained history against an upper bound on all input
and momentum, refusing a run that could reach the top. Before/after terminal
body captures verify movement outside timing. Correctness mode observes native
Wayland discrete versus pixel/stop delivery. Shared sample/load/CPU flags and
`--only`, `--columns`, `--size`, `--scroll-seconds`, `--idle-seconds` and
`--kitten-repetitions` reproduce a selected cell; `frames --help` gives bounds.
Fixtures and conditions are versioned measurement inputs, not product settings.

Frame host work is `scene_ns + render_ns + submit_ns`; rebuild and prepare are
already inside render and are reported separately. Acquisition is separate
because it may wait. Frame statistics are per-frame p50/p95/p99/min/max with n;
p99 is null below 100 frames. Submit gaps exclude boundaries between separate
runs. Repeated terminal revisions represent real redraws. These host elapsed
intervals are not process CPU accounting, GPU completion or scanout latency.
Venus CPU uses process utime+stime ticks over the monotonic measurement window,
including all its threads; 100% means one core. Raw ticks and CLK_TCK preserve
quantization (at 100 Hz, thirty seconds resolves about 0.033 percentage points).
A healthy steady-cursor interval can contain zero frames, with null frame
distributions and a valid CPU sample.

Finite throughput samples retain the final terminal completion revision and
require its presentation inside the measured interval. A late or missing
completion presentation fails the sample instead of omitting its frame cost.
Logger-off controls compare process CPU and writer completion only; they
provide no frame baseline or presentation-completion proof.

Measurement enables the bounded frame logger. Its start record identifies the
private Venus PID and actual selected adapter; its clean-shutdown footer counts
all successful presentations, including dropped final rows. The last presentation
before measurement must include the fixture's selected revision. Compare matched `--mode control` CPU/completion observations with the logger
disabled in the same pre-release quiet window (or granted idle-GPU exception)
to quantify its overhead; control supplies no frame statistics.
Stage tracing is disabled in both modes. A clean exit, zero reported loss, one
start/footer, and one frame row per successful presentation are required. Logger
errors, malformed/truncated rows, missing tail rows or an incomplete cell withhold
its aggregate statistics and fail the run.

`result.json` uses the `eon-bench-frames` schema 1, with per-cell pooled frame
statistics and process CPU distributions; its run entries link hashed
`sample.json` files containing each run's distributions, actual grids, adapter
and clock boundaries. Raw JSONL records remain files, streamed during
analysis, with a 500,000-frame cap per sample and pooled cell, at most 1,000
runs, and a numeric working set below 128 MiB. `SHA256SUMS` covers the result
and retained regular evidence files, excluding itself. Store raw evidence in the
coordinator's evidence store and record identities/hashes in the owning bead;
add no benchmark tables or charts to the repository.

### Venus event-path fixtures

`eon-bench events` takes the same candidate, tree and `--renderer` flags as
`frames` and runs eight fixtures on the private Sway: static-echo,
moving-caret-30, moving-caret-60, held-repeat, configure-storm,
modifier-storm, seat-capability and key-dispatch (`--only` selects them). Each
uses a virtual keyboard and real fcitx5, or a bounded echo input method for
static-echo, seat-capability and key-dispatch. Seat-capability adds and removes
a virtual pointer, waits until Venus logs a `wl_pointer` release, then requires
the echo's preedit and commit to reach Venus with no text-input destroy. It is
the first events fixture without an AppKit twin: AppKit has no per-seat or
per-device text-input object, so no Darwin event can drive it, and the AppKit
static-echo and moving-caret twins cover marked text and commit. No other
fixture may cite it as precedent without its own recorded approval.
Key-dispatch verifies the Rune window hook end to end on Linux Wayland: it
drives a held key repeat, numpad keys (`KEY_KP1` and `KEY_KPENTER`), an
unidentified physical key (`KEY_UNKNOWN`), a remapped `XF86Paste` key
(`<FK13>`), and `Ctrl+Shift+V` (both held past paste completion) plus a fresh
`EONFENCE` paste tap over `zwlr_data_control_v1`, collecting `EON_BENCH_TRACE`
through `response::Collector` and matching the whole Kitty `\x1b[>11u` +
bracketed-paste PTY stream. Key-dispatch is Linux-only (`eon-f95zo`, approved
under the owner's delegation, 2026-12-11, with its macOS AppKit twin tracked
in `eon-wogyx`). Each cell writes `receipt.json` with pass, fail or error and
its window counts, judged from Venus's `WAYLAND_DEBUG=client` log (plus
`EON_BENCH_TRACE` and raw PTY bytes for key-dispatch); `result.json` gathers
the cells. A cell that leaves private processes behind stops the remaining
cells.

To run the same fixtures on Hyprland nested in the private Sway, use
`nix run .#bench-wayland -- events --compositor hyprland
--renderer /dev/dri/renderD128` with the same candidate and output flags.
Select a render node you can open read/write. The test package pins Hyprland
0.57.2 with Aquamarine 0.16 for the nested configure fix and a Sway parent
advertising xdg-shell v6. The configure fixture resizes the private parent and
checks the size at both compositors. Seat-capability and key-dispatch are
proven on Sway only; on Hyprland, select the other fixtures with `--only`.
Retire each pin or override once the baseline packages pass the same nested
receipts.

## Sources of truth

- [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) — naming, ownership, and sequencing;
- [`docs/CONTRACTS.md`](CONTRACTS.md) — indexed product contracts and proofs;
- [`docs/DISTRIBUTION.md`](DISTRIBUTION.md) — composition and release policy;
- [`docs/REFERENCES.md`](REFERENCES.md) — routed primary and comparable sources;
- [`docs/VISUAL-REFERENCES.md`](VISUAL-REFERENCES.md) — discovery-only visual references;
- [terminal memory benchmark](benchmarks/eon-zlf-2026-09-08.md) — the measured
  Eon, eonbase, Foot, and Ghostty comparison; and
- [`CHANGELOG.md`](../CHANGELOG.md) — accepted user-visible chronology.

## Checks

Every pull request runs the quick checks in
[`pr-checks.yml`](../.github/workflows/pr-checks.yml)
([Pull request checks](DISTRIBUTION.md#pull-request-checks)); run its
`nix build` and `nix eval` commands and `git diff --check edge` before opening
one. `nix build --no-link .#checks.x86_64-linux.lint` runs actionlint over the
workflows and ShellCheck over every `*.sh` and `*.bash` file. A script with no
shebang (a fragment Rust or Nix hands to bash) starts with `# shellcheck
shell=bash`; silence a finding only with a `# shellcheck disable=SCnnnn #
reason` comment on the line before it. `nix build --no-link
.#checks.x86_64-linux.pin-latest-release` runs the release pin script against
real Git tags and a stub `cachix`.
`nix build --no-link .#checks.x86_64-linux.orbit-governance` checks Orbit's
contract and crate records and every bead's `ORB-C` references, so a bead
that names an unknown contract fails it with
`<bead-id>: unknown contract reference ORB-C<N>`. Correct or remove the
reference with `br update`, mark a speculative proposal deferred, or index
the approved contract; [Orbit's governance
check](../orbit/docs/DEVELOPMENT.md#governance-check) lists every error and
its fix.

[`components/eon-v5.json`](../components/eon-v5.json) is the canonical
distribution-neutral component graph. Validate it with:

```sh
cargo run --locked -p eon-manifest -- components/eon-v5.json
```

Nix builds Orbit, Venus, Eon and eonbase from the in-tree crates with the root
`Cargo.lock`. A workspace component's path must hold the expected Cargo package
at its manifest version. Any in-tree change selects a new generation through
Eon's [source-tree digest](ARCHITECTURE.md#in-tree-package-selection); a Cargo
checkout also hashes its docs and assets. On Linux, Nix gives Orbit and Venus
their real crates and transitive workspace dependencies, with crane stand-ins
for the other members. An Eon or runtime-library source edit leaves Orbit and
Venus unchanged; EONW edits rebuild Venus. Manifest and target-structure changes
can still invalidate the shared dependency cache. Eon retains the full source
set for its generation digest, and Darwin retains its existing source path.

`nix build .#manual-bundle` assembles the Linux direct archive, the one each
release publishes, from the relinked tree described below. Its [manual delivery
contract](MANUAL-BUNDLE.md) records verification, host prerequisites, native
proof and publication limits. `nix build .#release` (`nix/release.nix`) adds
the static installer and one `SHA256SUMS` over both: the files the
[release workflow](INSTALLER.md#release-assets) attests and attaches.
`nix/linux-bundle.nix` owns archive assembly: the tree, an `eon` entrypoint
linked to the tree's launcher, and the receipts. `provenance.json` names the
glibc floor, the excluded store paths and the substitutes, and
`closure-paths.txt` lists the store paths the tree ships.

`nix build .#installer` builds the separate static Rust `installer/` workspace.
Its seven focused tests exercise real archive boundaries, filesystem
selection/removal, timeout child cleanup and CLI environment fallback;
`eon-test` runs them with the workspace suites. `nix/installer.nix` builds/tests the native musl artifact
and rejects a dynamic bootstrap. Signed TLS delivery and native active-work
proofs remain with `eon-prove-thin-linux-bundle-installer-8r7n`.
The [installer contract](INSTALLER.md) records target tools and recovery.

`nix build --no-link .#checks.x86_64-linux.bundle-relink` builds the
namespace-free tree the direct candidate ships. The separate
dependency-free Rust `relink/` workspace copies what Eon reaches without glibc,
Mesa and Wayland, points program interpreters at the x86-64 psABI path, makes
store RUNPATH entries `$ORIGIN`-relative and store symlinks relative, and drops
Venus's RUNPATH so the host GPU driver shares the host's gcc runtime. It then
checks that layout and gates every ELF on the glibc floor and on finding each
NEEDED library in the tree or among the declared host libraries. A substitute
ships a rebuild under a closure path's name: ncurses, built with
`nix/ncurses-termios-speed.h` so it needs no glibc 2.42 symbol.
`nix/bundle-relink.nix` owns that policy. The crate's tests run in that build
and with `eon-test --manifest-path relink/Cargo.toml`.

That build also replaces each makeWrapper script in the tree with a copy of the
static launcher from the separate `launcher/` workspace. `flake.nix` defines each
wrapper environment once: makeWrapper renders it for the Nix packages, and the
launcher compiles it in and applies it relative to the tree's location.
`nix build --no-link .#checks.x86_64-linux.bundle-launch` runs the tree from two
locations under bwrap, which stands in for a host without Nix. The stand-in host
glibc is the only store path visible, and the check fails if the tree looks up
any other besides the compiled-in data paths the tree stands in for. It also
compares each launcher's environment with makeWrapper's. It needs unprivileged
user namespaces inside the Nix build sandbox.

Build both installed products with `nix build --no-link .#default .#eonbase`.
eonbase installs Eon's built executable under its own name, so the eon crate
compiles once for both.

On Linux, `.#default`, `.#eonbase` and `.#checks.x86_64-linux.default` require
`.#checks.x86_64-linux.eon-tests` as a build-only dependency. This Crane check runs the default
profile's executable tests for Eon, Runtime, Rota and Boat under the workspace process locks,
then selected ignored tests one at a time against packaged release Orbit. Cargo runs their
doctests separately. The check retains `test-list.json`. Build it directly with
`nix build --out-link result-eon-tests .#checks.x86_64-linux.eon-tests`.
The Linux Nix check uses the `nix-eon-check` profile to allow up to four
independent Boat slot tests at a time. The default profile serializes them
to limit subprocess contention in development runs.

Eon's Linux package compiles the release executable with thin LTO.
The `eon-rust` derivation builds that executable independently of the selected
tools. A separate composition copies it and installs the wrapper, managed
commands, shell files, licenses, icons and, on macOS, Eon.app. Product
compositions share this Rust build; changing which tools are included does not
compile another executable.
The check executes dev-profile tests
using a separate reusable dependency cache and line-table debug information.
It retains debug assertions and overflow checks. Beyond the author's full
isolated `eon-test` gate, this check proves the suite in the Nix sandbox against
release Orbit, including the ignored lease timing measurement. Its artifacts
are build inputs only and do not ship in the runtime closure. Orbit and Venus
keep their package and specialized checks; Darwin keeps Eon's release-profile
package suite.

The Linux `eon-tests` check uses the sandbox's executable `/dev/shm` for ephemeral
test state, keeping lifecycle records and sockets off the builder's disk journal.
Sources and compilation stay in the ordinary build directory.

`nix build --no-link .#checks.x86_64-linux.helix-grammars` runs the pinned
Helix source-delivery check. It rejects built-in evaluator source fetches and
compiles every selected grammar through Helix's production builder. Grammar
sources use fixed-output fetchers with owned immutable archive URLs first and
upstream archive URLs second. `nix build --no-link .#helix-grammar-sources`
builds the complete source closure, including disabled grammars. The cache job
publishes and pins it separately from runtime closures so source outputs remain
available for substitution.

The Eon Runtime test suite loads the configuration corpus in
`runtime/crates/eon-runtime/testdata/config-corpus`: `config.toml` fixtures from
each release, each beside an `expected.json` of the resolved values and
warnings it must keep giving (on a mismatch the test prints what the fixture
resolves to). A release that adds or changes a configuration key adds or
updates its fixture. A rename or removal adds a tombstone, a warning naming the
replacement and a corpus fixture. Keep existing aliases, tombstones and their
fixtures until the declared migration floor passes them. The floor is
`MIGRATION_FLOOR` beside the corpus test in Eon Runtime's `managed_environment.rs`
and is also stated in `CHANGELOG.md`.
See [Configurability](AGENT-RULES.md#configurability).

Use Beads for implementation plans and deferred decisions:

```sh
bv --robot-triage
br ready
br show <id>
```

## Channel promotion

On the user's explicit go ([Git Workflow](AGENT-RULES.md#git-workflow)), fast-forward `main` to the proved `edge` `<sha>` (first promotion: fetch only `edge`, skip the first check, use the previous tag for `origin/main`):

```sh
git fetch origin edge main
git merge-base --is-ancestor origin/main <sha>
git merge-base --is-ancestor <sha> origin/edge
git log --oneline origin/main..<sha>
git diff origin/main <sha>
git push origin <sha>:refs/heads/main
```

## Demo media

From the repository root, `nix run .#record-demo` records a scripted Eon
session on an isolated Wayland display. Its four agents are scripted stand-ins
that report to Eon as Claude Code or Codex, so it needs no login and spends no
quota. The capture uses a soft focus wallpaper behind translucent terminals.
It writes the 1280x800 MP4 and PNG poster and an 800-pixel-wide GIF to
`assets/demo/`, and a 2560x1600 MP4 to `target/demo/eon-demo-2x.mp4`.

`nix run .#record-demo -- features` records the clips and stills behind
eonterm.com's Features page into `assets/demo/features/`, as web-encoded MP4
clips and WebP stills. The clips and the Eon Bar still show the live Codex and
Claude quota chips, so sign in to both first. The recorder reads those logins
in place through `CODEX_HOME` and `CLAUDE_CONFIG_DIR`. A Claude rate limit
hides or ages those chips, so re-record when it clears.
