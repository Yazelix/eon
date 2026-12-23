# Eon bench

This document defines the Bench v2 method (`eon-2r02l.11`) for paired,
leak-proof agent evaluations run through `agent-bench`
(`lab/agent-bench`). It covers builder and reviewer roles (planners share
the same record store) and is separate from `eon-bench`, the terminal
throughput and memory harness in
[DEVELOPMENT.md](DEVELOPMENT.md#benchmark-harness). The `eon-bench-*` JSON
schema ID family belongs to `agent-bench` and is unrelated to the `eon-bench`
terminal throughput harness.

Bench launch and scoring are **Linux-only** (recorded in a comment on
`eon-2r02l.11`, 2026-11-21, under Rule 12 / Platform Discipline), because
containment, transient user-scope resource caps, and host gates rely on Linux
namespaces, Bubblewrap, and systemd user scopes. Records, stream parsers, and
reports remain portable across Linux and `aarch64-darwin`.

`agent-bench` and its companion crates implement the hashed record store,
trial and lanes JSON schemas (`agent-bench trial check`), pre-start run gates
and usage readings (`lab/agent-bench/src/gate.rs`), stream parsers for
Claude Code, Codex CLI, `agy` and OpenCode (`lab/agent-bench/src/stream.rs`),
synthetic workspaces, warm task environments, fingerprint needles, and the
Linux jail today; later Bench v2 beads add the unified trial runner,
cost-beside-quality reporting, and the reviewer eval rework:

| Surface | Exists today | Owned by later Bench v2 beads |
| --- | --- | --- |
| Records, hashes, store, diff, pooling, trial check | `eon-bench-config/2` (with `eon-bench-config/1` readable for comparison), `eon-bench-task/1`, `eon-bench-run/1` (including Bench v2 fields), `eon-bench-grade/1`, `eon-bench-pooling/1`, `eon-bench-trial/1`, `eon-bench-lanes/1`, `eon-bench-registry/1`; CLI subcommands `record`, `config diff`, `pool declare`, `pool show`, `trial check`, `registry check` (`lab/agent-bench`) | — |
| Workspaces, task environments, run gates, stream parsers, trial runner, scoring, jail, leak checks | `workspace create`, `workspace check`, `tree-hash`, `fingerprints`, `task-env warm`, `agent_bench::gate` (`R5` run gates and before/after usage readings), and `agent_bench::stream` parsers for Claude Code, Codex CLI, and `agy` (`lab/agent-bench`); Linux no-network jail for Claude Code and Codex CLI (`lab/agent-jail`) | Follow-up beads under `eon-2r02l` (plan items `R2`, `R4`, `R6`–`R8b`, and `SC` of `eon-2r02l.11`), `eon-2r02l.4` (jail scorer), `eon-2r02l.7` (`jail` runner level), `eon-2r02l.8` (blind judges; `R7` is its automatic leak audit), `eon-j8iyd` (`agy` in `agent-jail`) |
| Cost-beside-quality reporting | — | Follow-up bead under `eon-2r02l` (plan item `R9` of `eon-2r02l.11`): `agent-bench report` |
| Reviewer evaluation | `review-tier eval check`, `eval prepare [--export-diff]`, `eval score` against `lab/review-tier/evals/cases.toml` and `rulings.toml` | Follow-up beads under `eon-2r02l` (plan items `E1a`, `E1b`, `E4`, `R10` of `eon-2r02l.11`): case audit/freeze, new cases, reviewer role runner and reviewer case task kind |
| Builder task catalog | [Task table](#task-table) (12 nested tasks and 3 reserves) | — |

Each bench trial is defined by two JSON inputs (`lab/agent-bench/src/trial.rs`),
validated and expanded into planned runs by `agent-bench trial check` today
(runner execution in plan items `R2`, `R4`, and `R6`–`R8b` remains planned):

- **Trial file (tracked JSON, `eon-bench-trial/1`):** names the role
  (`builder` or `reviewer`), the arms (inline `eon-bench-config/2` records or
  store hashes; an arm whose config enables `plan_review` requires
  `plan_review_lane` and `--store DIR` to resolve `reviewer_config`, even when
  the builder config itself is inline), `tasks` (for builders) or `cases` (for
  reviewers), starting and maximum repeats (`repeats.start` and `repeats.cap`),
  the containment level, the pairing window, and `budget_caps` per pool.
- **Lanes file (local JSON, `eon-bench-lanes/1`, never tracked):** optionally
  carries top-level `machine` limits (`max_load_1m`, `min_available_mem_mib`;
  required by `agent_bench::gate::RunGate`) and, per lane, supplies its public
  `pool`, optional `account` stagger group (defaulting to the lane name),
  launch template, usage-read command (with optional `in_slot_command` for
  held-slot refresh on serialized lock lanes; required by
  `agent_bench::gate::RunGate` on `lock_file` lanes), parser (`claude`, `codex`,
  `agy`, `key_value`, or `json`), and optional `group` (valid only with `agy`),
  quota pool floors, run cap, live-runs counter (`lock_file` or `caps_file`),
  optional `pool_live_runs_counter` (when the admission counter is shared
  across multiple quota pools on one account), stagger interval, heavy-queue
  command, context handoff threshold (or `null`), extra environment variable
  names, approved containment levels, and optional `home_settings_files` and
  `audit_dirs`. No field defaults to a machine path or account name, so tracked
  files and beads stay clean and other repositories can plug in their own lanes
  and tasks.

## The unit

The unit of evaluation is a complete **fleet configuration**, not a model name
alone. A trial compares full configurations — model, harness, effort, prompt
and rules, tools, containment level, and optional plan-review stage — on frozen
tasks taken from landed work.

### Configuration record and config hash

In `lab/agent-bench/src/record.rs`, every field of a configuration record
is required, unknown fields and duplicate JSON member names are refused, and
nullable fields must still appear explicitly as `null`. There is no partial
hash. The **config hash** is SHA-256 over the RFC 8785 canonical JSON (JCS) of
the validated record; the store keeps exact canonical bytes under
`configs/<hash>.json` (or `judges/<hash>.json` when `role = "judge"`) with no
trailing newline, and reports show the 12-character lowercase hex prefix.

`eon-bench-config/2` is the current configuration schema; historical
`eon-bench-config/1` records already in the store remain readable for
comparison and `agent-bench config diff`, but `Store::put` (`agent-bench
record`), `Store::append_run`, `Store::append_grade`, and `agent-bench trial
check` refuse `/1` records and `/1` never pools with `/2`. `eon-bench-config/2`
pins these dimensions:

- **`bench`**: `version` (semver) and `commit` (40- or 64-hex git commit ID).
- **`role`**: `builder`, `reviewer`, `planner`, or `judge`. A `judge`
  configuration requires `rubric_sha256`; every other role refuses
  `rubric_sha256`, even as `null`.
- **`containment`**: `clone` or `jail`. The four jail, proxy, and rota digests
  (`permissions.proxy_allowlist_sha256`, `tools.rota_commit`,
  `tools.rota_backend_sha256`, and `tools.jail_profile_sha256`) are required
  non-null at `jail` and must be `null` at `clone`, so a `clone` run never
  fakes them. (On historical `eon-bench-config/1` records, all four fields are
  required non-null and `containment` / `plan_review` are absent.)
- **`plan_review`**: `"none"`, or `{"reviewer_config": "<64-hex>",
  "max_rounds": <u64 >= 1>}`, so a plan-review arm's hash pins its reviewer.
  Enabled `plan_review` is allowed on `builder` and `planner` configurations
  and refused on `reviewer` and `judge` configurations.
- **`model`**: `family` and `id` (as passed to the harness, checked against the
  server-reported ID on each run).
- **`harness`**: `name`, `version`, and `binary_sha256`.
- **`effort`**: `value` (the harness-native effort value).
- **`prompt`**: `role_wrapper_sha256` (the wrapper template assembled with
  `task_text.md`), `fleet_rules` (list of `{name, sha256}` in load order,
  because load order can change behavior), and `repo_overlays` (list of
  `{path, sha256}`).
- **`harness_home`**: `manifest_sha256` (hashing settings, instructions,
  skills, plugins, MCP configuration, and hooks).
- **`permissions`**: harness-native text values for `mode`, `sandbox`, and
  `web_tools`, plus `proxy_allowlist_sha256` (non-null at `jail`, `null` at
  `clone`).
- **`limits`**: `wall_cap_multiplier` (above `0` and at most `1000`, with at
  most three decimal places) and `max_turns` (at least `1`, or `null` for no
  limit). `limits.wall_cap_multiplier` stays on the configuration record while
  `wall_cap_s` and `env.pass` / `env.exclude` stay on the task record rather
  than creating a second owner in the trial or lanes file.
- **`tools`**: `rota_commit`, `rota_backend_sha256`, `rtk` (`enabled` and
  `version`, where `version` is `null` if and only if `enabled` is `false`),
  `dcg` (`version` and `config_sha256`), `heavy_sh_sha256`, and
  `jail_profile_sha256` (the rota and jail fields are non-null at `jail` and
  `null` at `clone`).

Because `containment` and `plan_review` sit inside the hashed configuration
record, `clone` and `jail` runs or distinct plan-review setups never hash
together.

### Task record and task hash

A task record (`eon-bench-task/1`, implemented today in
`lab/agent-bench/src/record.rs`) uses the same strict validation and
SHA-256 over RFC 8785 canonical JSON (`tasks/<hash>.json`). It pins:

- Identity and git commits: `repo`, `role` (`builder`, `reviewer`, or
  `planner`; never `judge`), `task_id`, `tier_introduced` (`micro`, `mini`,
  `medium`, or `large`), `base_commit`, `snapshot_object_set_sha256` (from
  `agent-bench workspace create`), `landed_commit`, and `landed_at`.
- Task text (`task_text`): `sha256` of `task_text.md` (which never holds the
  role wrapper, so wrapper changes never alter a task hash), `source_commit`,
  `cutoff`, `cutoff_evidence`, and `addendum_sha256` (SHA-256 of empty bytes
  when absent).
- Hidden answer key (`key`): `files` (`{path, sha256}`), exact `f2p` test
  names, and exact `p2p` test names, alongside `key_edits_sha256` and
  `key_author_family`.
- Environment and execution: `env` (`dev_shell`, `exclude`, `pass`,
  `env_sha256`, `lockfiles`, and `warm_target_sha256`), `test` (`command`,
  `build`, and `junit_path`), `scope_paths`, `protected_paths`, `scorer`
  (`commit` and `command`), and `wall_cap_s` (seconds, at least `1`). Among the
  timeout and environment-filter settings, only `wall_cap_s` and
  `env.pass` / `env.exclude` belong to the task record; `wall_cap_multiplier`
  stays on the configuration's `limits`.
- Test contract: the validators refuse any argument whose file name is
  exactly `cargo` and any `eon-test` outside argument 0 (`cargo-nextest` and
  `/bin/sh` stay allowed), while scoring and admission enforce `eon-test`:
  `test.command` runs tests through it (never `list` or `--doc`) and
  `test.build` is `eon-test list ...`. Text inside `sh -c "..."`
  is not parsed here and admission catches those cases. `test.junit_path` is
  exactly `target/.agent-bench-scorer/junit.xml` relative to the task work
  directory, never the workspace root. `env.pass` keeps `FONTCONFIG_FILE`,
  `env.lockfiles` lists `Cargo.lock`, `installer/Cargo.lock` and `lab/Cargo.lock`,
  and `ORBIT_BIN` stays unset (`agent-jail` refuses it in `env.json`).

A follow-up bead under `eon-2r02l` (plan item `R10` of `eon-2r02l.11`) will add
a task record for reviewer cases. The `review` kind of the [task
list](#task-list) only points at a case.

### Task list

The task list (`eon-bench-registry/1`, implemented in
`lab/agent-bench/src/registry.rs`) says which tasks a trial may use. It is one
JSON file. The list, its task files and its answer keys stay in one folder on
the maintainer's machine and are never tracked. `trial check` does not read the
list yet (`eon-2r02l.49`). Every name and value below is invented, and `<64 hex>`
stands for a SHA-256:

```json
{
  "schema": "eon-bench-registry/1",
  "kinds": {
    "easy": {
      "task": {"fields": {"prompt": "text", "wall_cap_s": "seconds"}},
      "scoring": {
        "program": {"program": "file", "command": "texts"},
        "judge": {"judge_configs": "digests"}
      },
      "result": {"passed": "flag"}
    }
  },
  "tasks": [
    {
      "id": "easy-1",
      "other_names": ["lighthouse question"],
      "kind": "easy",
      "file": "tasks/easy-1.json",
      "sha256": "<64 hex>",
      "key": {"path": "keys/easy-1.txt", "sha256": "<64 hex>"},
      "hold_out": false,
      "retired": false,
      "approved_by": "Ada"
    }
  ],
  "versions": {
    "1": {
      "easy-1": {
        "task_sha256": "<64 hex>",
        "key_sha256": "<64 hex>",
        "kind_sha256": "<64 hex>"
      }
    }
  }
}
```

The file `tasks/easy-1.json`, scored by a judge because its key is prose:

```json
{
  "prompt": "Which colour is the lighthouse in the text?",
  "wall_cap_s": 60,
  "scoring": {"judge": {"judge_configs": ["<64 hex>"]}}
}
```

- **Rows:** every field is required. `sha256` is over the canonical JSON of the
  task file, so for a build task it equals the task hash of the run rows. The
  key's hash is over the bytes of its file, or for a build task the tree hash of
  its folder. Ids and other names are compared without case and spaces, and no
  two rows share one.
- **Files:** each path is relative to the list's folder, with plain names only.
  `..`, absolute paths and symlinks are refused, also a symlink anywhere inside
  the key folder of a build task.
- **Kinds are data.** A kind names the fields of its task file, the ways to
  score with their fields, and the fields of its result. No row uses `result`
  yet (`eon-2r02l.50`). A new kind is a new entry under `kinds` and needs no code
  or format version. The field types are `text` (not empty, and no space or
  newline at either end), `texts` (at least one), `flag`, `count` (0 or more),
  `seconds` (1 or more), `commit`, `digest`, `digests` (at least one), `file`
  (`{path, sha256}` in the list's folder) and `key_digest` (the hash of the row's
  own key).
- **Scoring:** a task names exactly one of its kind's ways to score. A task with
  none is refused.

`lab/agent-bench/src/fixtures/registry/list.json` is a complete invented list
that passes the check, with its task and key files beside it. It holds the
definitions of three kinds, to copy into a real list:

- **`easy`:** a prompt and a wall cap, scored by a `program` in the list's folder
  or by a `judge`. The program has to be one self-contained file, because only
  that file is hashed. The check cannot see whether it is: `command` is only text,
  and any other file that it or the program uses can change unnoticed.
  `judge_configs` holds the hashes of the judge configurations that may score the
  task. More than one lets a trial take a judge from another lab than the tested
  model.
- **`review`:** the ID of a `review-tier` case and the hash of the cases file.
  That file is the row's key. The scorer is fixed by its commit.
- **`build`:** the task file is an `eon-bench-task/1` record with the role
  `builder`, which holds its own scorer. The key is a folder with the record's
  `key.files`, and its hash is what `agent-bench tree-hash` prints. A kind for
  another role of that record changes only `role`.

**Bench versions.** A version fixes each of its tasks by three hashes: task
file, key and kind definition. The task file names the way to score and the kind
defines it, so the choice of scorer and its fields are fixed too, and of a
scoring program its one file. A published version must stay as it is. A changed
task or key gets a new id, a changed kind a new name, and both need a new
version. The old rows stay on the list, so an old version can still be checked.
`registry check` accepts a retired row. The trial check of `eon-2r02l.49`
refuses a trial that uses one.

A version does not fix a row's `other_names`, `approved_by`, `retired` and
`hold_out`, the paths of its task file and key, or the name of its kind. Each can
change while the version and its hash stay the same. Only the hash of the whole
list shows such a change.

The check reads one list and knows no earlier one. It refuses a row that no
longer matches its version, but it cannot see that the version entry itself was
edited: a task added or removed, or a row and its version rewritten together.
Only the printed hashes show that, so compare them with the hashes noted when the
version was published. A version name alone proves nothing.

`agent-bench registry check FILE` recomputes every hash, also for retired tasks.
It exits 0 and prints the hash of the list, of each kind and of each version. It
exits 1 at the first problem and 2 on a usage error. A refusal names the row and
the part, and never the key's path, hash or content. The check does not look up
whether a judge configuration is in the store or a case is in the cases file.

### Row key, append-only rows, and pooling

Run rows (`eon-bench-run/1` in `results.jsonl`, implemented today in
`lab/agent-bench/src/rows.rs`) are keyed by
**`(config hash, task hash, repeat)`**, with `repeat` counting from `1`. The
store rejects a run whose configuration role does not match the task's role (or
uses a `judge` configuration). Grade rows (`eon-bench-grade/1` in
`grades.jsonl`) are keyed by `(run key, judge config hash)` and tied to the
live run's `run_id`; grade rows require a `judge` configuration and stay for
blind judges, while reviewer `eval score` outcomes will sit directly on the
reviewer run row (planned in a follow-up bead under `eon-2r02l`, plan item
`R10` of `eon-2r02l.11`).

- **Append-only supersession:** reruns append a new row naming the replaced
  live row in `supersedes`. Superseded rows stay in the file and drop out of
  live readers; at most one row per key is live, and superseding a run retires
  grades attached to the old `run_id`.
- **Server model drift:** `Store::append_run` and `Store::append_grade` compute
  `config_drift` (`server_model_id != model.id`) rather than trusting callers,
  and loaders recompute it on read (a disagreeing flag fails loading). Drifted
  rows are kept but never pool.
- **Cross-hash pooling:** rows under two different hashes pool only through a
  pre-run `eon-bench-pooling/1` declaration (`agent-bench pool declare`,
  implemented today in `lab/agent-bench/src/pooling.rs`) written before
  the new hash has any run rows. Only fields the agent does not see may change:
  `bench.commit`, `tools.heavy_sh_sha256`, `tools.jail_profile_sha256`,
  `tools.rota_commit`, and `tools.rota_backend_sha256` on configurations, or
  `scorer.commit` on tasks. Judge configurations never pool. A row under a
  declared new hash whose `started_at` predates `declared_at` is returned in
  `excluded` rather than pooled, and two pooled rows for the same repeat are an
  error. `audit_flagged` and `infra_failure` rows remain in the store
  (`results.jsonl` / `live_runs`) as audit records and are excluded from pooled
  results (`agent-bench pool show`), matching drifted rows.
- **Bench v2 run-row fields and trial check:** `eon-bench-run/1` keeps one live
  row per `(config, task, repeat)` key, so a multi-stage attempt (such as a
  plan-reviewed `builder` or `planner`) writes one row for the whole attempt:
  `stage` (`plan`, `review`, or `build`) records the final stage the attempt
  reached, while earlier stages' costs and events live in `tokens` (per
  `(stage, round)`, with `review` rounds bounded by `plan_review.max_rounds`)
  and `events` (`early_stop`, `handoff`, `stall`). Rows also record
  `containment`, `residual_risks`, `audit` (`pass`, `flagged`, or `skipped`
  with findings), `pool_readings` (before/after pool snapshots with
  `other_live_runs`), and a role-checked `outcome` (`builder` — with
  `f2p_total`/`p2p_total` checked against the referenced task's `key.f2p` and
  `key.p2p` counts on append and read — `reviewer`, `planner`, `audit_flagged`,
  or `infra_failure`, coupling `audit.status == "flagged"` to `outcome.kind ==
  "audit_flagged"`). `agent-bench trial check <trial> --lanes <lanes> [--store
  DIR]` validates both files (requiring `--store DIR` whenever any arm config,
  task/case, or enabled `plan_review.reviewer_config` is resolved from the
  store, even when the builder config is inline), computes
  `effective_wall_cap_s` from `wall_cap_s` and `limits.wall_cap_multiplier`,
  and expands initial repeats into `eon-bench-trial-plan/1` JSON (fixed safety
  caps of `100_000` initial planned runs and `64 MiB` estimated expanded size
  before allocation) with each run's full config hash, task hash, and repeat
  index, refusing when any required field is missing or invalid.

## Task tags, tiers and hold-outs

### Tags

Every builder task carries one **area** tag and one **size** tag:

- **Area tags:** `venus`, `runtime`, `cli`, `contracts`, `scripts` (repository
  tooling, Nix, and CI glue), `rune`.
- **Size tags** (counted by the landed change's code and test lines, excluding
  docs and beads):
  - `size-s`: up to 150 lines
  - `size-m`: 151 to 400 lines
  - `size-l`: over 400 lines

### Nested tiers

Builder tiers nest strictly: **`mini (3) ⊂ medium (6) ⊂ large (12)`**. Every
higher tier reuses every valid row from lower tiers under matching hashes (or a
valid pre-run pooling declaration).

- **`mini` (3 tasks):** says whether there is a large gap on those tasks.
- **`medium` (6 tasks):** holds two `size-l` tasks (needed to test whether an
  arm is "small beads only").
- **`large` (12 tasks):** the full 12-task builder set.

### Dated additions and hold-outs

New beads join the task set as dated additions only after landing with a hidden
fail-to-pass key that passes the task screen. Every task records
`key_author_family` so reports track and split results by who wrote the key.

**Hold-out tasks** are never shown to a prompt-tuning session: neither their
task text nor their answer keys may enter any context used to tune prompts,
wrappers, or rules.

## Containment levels

Bench v2 defines two containment levels, **`clone`** and **`jail`**. Because
`containment` belongs to `eon-bench-config/2`, `clone` and `jail`
configurations hash differently and never pool.

### Shared run controls

The pipeline below describes the **planned** Bench v2 runner's behavior — not
present `agent-bench` behavior. It is owned by follow-up beads under
`eon-2r02l` (plan items `R2`, `R4`, `R6`–`R8b`, and `SC` of `eon-2r02l.11`),
alongside `eon-2r02l.4` (jail scorer), `eon-2r02l.7` (`jail` runner level),
`eon-2r02l.8` (blind judges), and `eon-j8iyd` (`agy` in `agent-jail`). Both
containment levels share these steps (scheduled by the planned trial loop,
plan item `R8`), building on the workspace, fingerprint, warm-target,
run-gate (`R5`), and stream-parser (`R3`) primitives that exist today in
`lab/agent-bench`:

1. **Gates (plan item `R5`, implemented in `lab/agent-bench/src/gate.rs`):**
   checks machine load and free memory; allows at most 2 builder runs at once
   across the host (via shared `flock` slots) and never takes a live builder
   slot; runs reviewer jobs up to the lane cap (booked with the coordinator
   when more than 2 run for over an hour); enforces the lane's run cap and pool
   floors from the lanes file, requiring pool-attributable counts for usage
   snapshots while keeping account aggregates for admission, refreshing usage
   through a held-slot probe or `in_slot_command` without reacquiring the lane
   lock, and starting the wall-cap clock only once the lane owner confirms slot
   acquisition; coordinates 60 s per-account stagger and rate-limit cooldown,
   single-retry, and lead-hold state across independent processes and restarts
   via shared gate state under `state_dir`, rechecking them at confirmation and
   writing an atomic `eon-bench-notice/1` notice if a post-cooldown retry fails
   again. Held runs keep their lane and FIFO queue position and never spill to
   another pool.
2. **Workspace, home, environment, and caps (plan item `R2`):** creates a
   single-commit synthetic workspace at `base_commit` with `.beads/` dropped
   and no remote, reflog, or hooks (`agent-bench workspace create` and
   `workspace check`, implemented today); creates a throwaway harness home with
   only the settings files named by the lane; passes an allowlisted
   environment (`PATH` without `br` and `bv`, `LANG`, `TERM`, `HOME`,
   `XDG_RUNTIME_DIR` for the user manager and heavy queue, Cargo variables, and
   lane extras; `DBUS_SESSION_BUS_ADDRESS` passes only for a lane that needs
   the desktop keyring and is recorded on the run row as a residual risk);
   applies the wall cap from `wall_cap_s` and `limits.wall_cap_multiplier`; and
   runs inside a Linux transient user scope (`MemoryMax=8G`, `CPUQuota=800%`,
   dropping to `600%` at load 24).
3. **Warm target (plan item `R6`):** reuses the warm cache produced by
   `agent-bench task-env warm` (implemented today; writes `target_sha256` in
   `warm.json`), with warm reuse matched against the task record's
   `env.warm_target_sha256`. `jail` mounts the warm target via overlay; `clone`
   creates a private copy per run after a free-disk check and removes it after
   scoring.
4. **Launch and watch (plan item `R3` implemented in `lab/agent-bench/src/stream.rs`; runner in `R4`, `R8b`):** launches with the role
   wrapper plus `task_text.md` (`assembled_prompt_sha256` recorded on the row).
   Builders keep `PROGRESS.md` and finish with `READY.md`. When `plan_review`
   is set (plan item `R8b`), the run executes plan, review by the pinned
   reviewer arm, and revise up to the round cap before build, recording each
   stage's cost on the row. One event model (`agent_bench::stream`) parses each
   harness's stream (session ID, per-step context tokens where reported,
   compaction steps where reported, denied actions, final text, and
   authoritative vs. partial token totals across resumes). Early stop (no
   `READY.md`, empty final text, denied actions, or max turns) resumes once by
   session ID (`agy --conversation`, Claude Code `--resume`,
   `codex exec resume`). At the first compaction, or past the lane's handoff
   threshold (400K for `agy`) at a turn boundary, the runner ends the session
   and starts a fresh one that reads `PROGRESS.md`. **Codex capability gap:**
   `codex exec --json` emits accumulated thread totals on `turn.completed`
   rather than single-request context occupancy and exposes no compaction event
   in its exec item schema; Codex lanes therefore set
   `context_handoff_tokens: null` and rely on Codex's own compaction, wall cap,
   stall timeout, and early-stop resume without stream-driven context or
   compaction handoffs. Fifteen minutes without an event counts as a stall and
   stops the scope.
5. **Post-run leak audit (plan item `R7` — the automatic part of `eon-2r02l.8`'s
   leak audit; `eon-2r02l.8` keeps the blind judges):** runs a depth-3 mtime
   walk over the lane's named directories for files changed outside the
   workspace, throwaway home, and target directory, and checks every tool path
   and command in the parsed transcript against the workspace. Any access into
   another checkout, worktree, the bench store, or `cases.toml` flags the row;
   a flagged row never counts and is re-run once.
6. **Separate-copy scoring (plan item `SC` — `eon-2r02l.4`'s scorer without the
   jail, where `eon-2r02l.4` keeps the jail mode on top and `eon-2r02l.10` owns
   the in-run heavy client):** overlays the hidden key into a separate copy,
   reverts and flags any edits to `protected_paths`, and runs exact F2P and
   P2P tests through the heavy queue as `eon-test` (the scorer appends
   `--no-fail-fast --ignore-default-filter -E <exact filter> --config-file` to
   the task's `test.command`), writing scorer-owned JUnit under the task work
   directory. A `--doc` after `-p` reaches nextest, which rejects it, and
   admission catches it because `base + key` fails by assertion while
   `landed + key` passes. `--no-run` omits
   JUnit, so the scorer's missing-JUnit rule marks expected tests missing and
   unresolved.

### `clone` vs `jail`

| Boundary | `clone` | `jail` (`eon-2r02l.7`, `eon-j8iyd`) |
| --- | --- | --- |
| Workspace, throwaway home, env allowlist, resource scope, wall cap | Fenced | Fenced |
| Warm target | Private copy per run, removed after scoring | Overlay lower layer with empty private upper/work layers |
| Host filesystem reads and writes | **Neither read-fenced nor write-fenced by the kernel**; deterred only by the brief and `dcg` hooks, and caught after the fact by the R7 mtime walk and transcript path check | Fenced by `agent-jail` mount namespace |
| Network and web tools | **Not kernel-fenced**; relies on harness settings and hooks | Fenced by `agent-jail` unshared network namespace and host allowlist proxy; web tools off |
| Jail, proxy, and rota digests (`tools.jail_profile_sha256`, `permissions.proxy_allowlist_sha256`, `tools.rota_commit`, `tools.rota_backend_sha256`) | Must be `null` in `eon-bench-config/2` | Required non-null in `eon-bench-config/2` |
| Desktop keyring bus (`DBUS_SESSION_BUS_ADDRESS`) | Passed only for keyring-dependent lanes and recorded on the row as a residual risk | Handled by the `eon-j8iyd` keyring relay for `agy` |
| Post-run R7 leak audit, separate-copy scoring, `config_drift` | Required (audit decides whether a row counts) | Still required (jail does not replace audit, scoring, or drift checks) |

- **`clone` rules:** a lane runs at `clone` only when approved for `clone` in
  the local lanes file. At `clone`, the host filesystem is neither read-fenced
  nor write-fenced by the kernel: only the brief and the `agy` `dcg` hook (and
  for Claude Code and Codex, the fleet's normal permissions and `dcg` hooks)
  deter outside access, and the post-run leak audit (a depth-3 mtime walk plus
  a transcript path check) catches it after the fact. Lucca's approval of `agy`
  without permission prompts (`--dangerously-skip-permissions`) outside the jail
  for Gemini builds covers bench runs at `clone` (recorded in a comment on
  `eon-2r02l.11`, 2026-11-21), with the fleet's `agy` `dcg` hook required and
  the automatic post-run leak audit deciding whether a row counts.
- **`jail` rules:** runs the same pipeline inside `agent-jail`
  (`lab/agent-jail`, implemented today as a Linux-only no-network jail
  for Claude Code and Codex CLI; `eon-2r02l.7` integrates it as the runner's
  `jail` level and `eon-j8iyd` adds `agy` support). `agent-jail` unshares the
  mount and network namespaces, routes only the harness through a loopback
  bridge to a host allowlist proxy, and runs every command the harness starts
  in an inner layer without network or credentials. `agent-bench fingerprints`
  (implemented today) produces answer-key needles for scanning mounted host
  paths. Headless reviewer runs at `jail` await a dedicated review sandbox.

### Reviewer containment

`review-tier eval prepare [--export-diff] <case-id> <dir>` creates a git
snapshot at the case commit (which predates its entry in
`lab/review-tier/evals/cases.toml`) holding [REVIEW.md](../REVIEW.md);
`--export-diff` adds the case diff as `change.diff` and a brief that needs no
shell as `brief.md`. `review-tier eval score <case-id> <report-file>` scores a
reviewer report as `caught`, `disputed` (a located finding names some
mechanism groups, not all), `located` or `missed`, unless
`evals/rulings.toml` holds a ruling (`caught`, `missed` or `split`) for that
case and report SHA-256. Its line ends with the cases-file and scorer hashes;
a `retired` case keeps its ID and is never scored.

Cases in `cases.toml` may carry `tags` from the allowlist
(`hard-gemini-high`, `no-solo-cost-probe`). A `hard-gemini-high` case is one
that Gemini high reviewers never caught across `0/6` runs, and a
`no-solo-cost-probe` case (such as `R14`, `0/6` for Gemini high) must never
be used alone for cost probes.

Planned follow-up beads under `eon-2r02l` (plan items `E1a`, `E1b` and `R10`
of `eon-2r02l.11`) add the reviewer-role containment:

- The reviewer arm runs read-only in a snapshot at the case commit, never in a
  checkout holding `cases.toml` (plan item `R10`).
- Every reviewer transcript passes through plan item `R7`'s leak audit.
- Cases are audited, extended with new regressions, and frozen by hash
  (plan items `E1a`, `E1b`) before any arm runs, with a model family other than
  the editor reviewing the freeze. The `eval score` result is stored directly
  on the reviewer run row.

## Settled-result rule

*Carried word for word from the Bench v2 plan (`eon-2r02l.11`, section 4). Its
"section 6" refers to [The cost table](#the-cost-table) and
[Validation](#validation) below; its "section 7" refers to the plan's follow-up
beads and cost breakdown on `eon-2r02l.11`.*

Primary outcome per builder run: **resolved** (every F2P passes, no P2P
fails). The F2P fraction is reported, never settles anything. Reviewer runs:
**caught** by the frozen scorer, disputes ruled blind by two families; when
the two disagree the case counts as not caught and is listed as split.

- **Block**: one (task, repeat) run by both arms of a comparison, same task
  hash and scorer, inside the pairing window (72 h for builders).
- **Discordant block**: exactly one arm resolved.
- **Repeats**: K = 2 on every task. A task with a discordant block or a split
  arm is **deciding** and gets 2 more (its stopping point is 4); other tasks
  stop at 2. Infra failures and audit-flagged runs are re-run, not counted.
- **Settled difference**, both of:
  1. exact two-sided sign test over discordant blocks at p ≤ 0.10: the leader
     needs w wins of n, the smallest w with 2·Σ_{i≤n−w} C(n,i)/2ⁿ ≤ 0.10:

     | n | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 24 |
     | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
     | w | 5 | 6 | 7 | 7 | 8 | 9 | 9 | 10 | 10 | 11 | 12 | 12 | 13 | 13 | 14 | 15 | 15 | 16 | 16 | 17 |

     Four or fewer discordant blocks never settle.
  2. **spread**: the leader's wins come from at least 2 distinct tasks at mini
     and 3 at medium or large, and the trailing arm leads (higher resolved
     rate) on no task by 0.5 or more. This stops one deterministic task,
     repeated, from carrying a verdict.
- **Not detectable**: every task at its stopping point, at least 12 blocks,
  and 2 or fewer discordant. This is weak: at 2 of 12 the one-sided 95% upper
  bound on the discordance rate is about 0.44. It licenses a cost decision
  (the cheaper arm in the binding pool), not a quality claim. Mini (at most 12
  blocks) never reaches it: with 2 or fewer discordant blocks at most two
  tasks are deciding, so mini tops out at 10 blocks. Equal-looking mini
  results end unsettled and go to medium.
- **Stop**: settled; or futility, when neither arm can reach the threshold
  even if every remaining planned block went to it; or the budget cap.
  Futility and budget stops say "unsettled at `<tier>`", and the next tier
  reuses every row. Unsettled is never reported as a win.
- **Power**: at mini a settled result needs about a 40-point gap on at least
  two tasks; medium (24 blocks, 3-task spread) sees about 30. Verdicts name
  their tier and its tasks; they do not generalize past those sizes.
- **Caveats**: repeating only deciding tasks is sequential and inflates false
  positives a little; p ≤ 0.10 is loose on purpose for a fleet decision aid,
  and the validation step (section 6) checks it.

Reviewer comparisons use the same rule with (case, repeat) as the block: K =
1, a second run on discordant cases, and a spread of at least 4 distinct
cases. Codex reviewer arms are stored reports older than 72 h; for reviewers
the window is waived when model id, config hash and case-set hash match
(models are versioned; re-running Codex costs credits), and the row says so.
Pairs use shared cases only (Codex has no reports for R33, R34, R35 or new
cases). A later Codex builder arm is paired with fresh runs of the other arm
inside 72 h; that cost is in section 7.

## The cost table

`agent-bench report` (planned in a follow-up bead under `eon-2r02l`, plan item
`R9` of `eon-2r02l.11`) will output one table per paired comparison with these
nine columns:

| Arm (config 12-hex) | Tier | Blocks | Resolved | Verdict vs pair | Wall p50 | Tokens (exact) | Pool deltas (upper bound) | Cost per resolved task, binding pool |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |

Accounting and presentation rules:

- **Tokens (exact):** parsed from each harness's event stream
  (`lab/agent-bench/src/stream.rs`), broken down per stage (`plan`,
  `review`, `build`), with whole-tree totals (cumulative session snapshots from
  `modelUsage` across resumed sessions for Claude Code, snapshot deltas across
  resumed threads for Codex, and checkpoint-inclusive totals for `agy`) and
  explicit partial flags when a stream ends without an authoritative total.
- **Pool deltas (upper bound):** measured from usage readings taken before and
  after each run across the relevant quota pools — Gemini weekly and five-hour
  points per account kind, the shared Claude/GPT `agy` pool, Codex credits, and
  Claude weekly and five-hour pools. **Pool deltas are upper bounds whenever
  another session shares the pool.** Each run row records the concurrent live
  runs on that pool, and `agent-bench report` reports the smallest quiet delta.
- **Cost per resolved task, binding pool:** divides binding-pool cost by
  resolved tasks so quality and capacity cost sit side by side.
- **Key-author split:** builder comparisons split results by
  `key_author_family` so keys written by one model family are visible beside
  those written by another.
- **Reviewer counts:** reviewer comparisons also count blockers and false
  positives per arm where each case's known defects allow (and an optional
  Claude-based reviewer seat run on discordant cases checks parity with an
  `agy`-hosted Claude arm under plan item `E4`).
- **Reporting hygiene:** results go to the lead and are shared with the sibling
  project's lead. Account names and local paths are never tracked, and beads
  hold no account names or quota numbers.

## Times and replies in the program output

A slow provider is not a slow model, so waiting time has to be known apart from
working time. The programs tell different parts of it. A time that is unknown
here stays `null` in a row. It is never guessed.

| Program (version checked) | Time on a line | Request sent | First piece of the reply | Retries and limit pauses |
| --- | --- | --- | --- | --- |
| Claude Code (2.1.354) | Assistant lines can carry `timestamp`, when that block was finished. Its documentation says not to order by it, so the parser does not use it | Unknown per request. The final `result` can give it for the first request of the turn | Only with partial messages on: arrival of `message_start`. Otherwise unknown | `system/api_retry` with the delay, and `rate_limit_event`. The parser counts both as unknown events |
| Codex CLI (0.179.0) | None | Unknown | Unknown, because items arrive whole. The first item is an upper limit | An `error` line without a time |
| `agy` (1.6.1) | None. A finished step and the result have a duration | Unknown | Arrival of the first `text_delta`. Thinking before it is not shown | No event is documented |
| OpenCode (2.5.0) | `timestamp` on every line | In the export | In the export | A `retry` line with its time and the time of the next try. The export keeps only the times of the last try |

`StreamParser::feed_line_at` takes the arrival time of a line and returns the
time of its events with a mark: `reported` when the program printed it on the
line (today only OpenCode), else `arrival`.

**No reply at all.** `StreamParser::replied` says no only when the program itself
reported a failure and its output shows no part of a reply. A stream that was cut
off, was stopped or went silent says yes, because Codex CLI, `agy` and Claude Code
print nothing while the model thinks. Such a run is never VOID by itself. For the
same reason a "no" can hide a thought: when one of these three reports a failure
in the middle of a thought that it never printed, nothing shows the reply.

**OpenCode.** The parser reads `opencode run --format json --thinking`. Without
`--thinking`, a request that fails while the model thinks looks like no reply.
The final text is the text of the last step. The printed lines name no model and
leave out the tokens of title, compaction and subagent requests, so their total
is always partial. A cut-off run also has no final event.
`opencode session export ID`, run in the same home afterwards, gives the rest
(`parse_opencode_export`): the total with title and compaction requests, the
model, and for each request when it was sent, when the first piece came and when
the reply ended. Record its total or the one of the stream, not both. The export
total is partial too when the session did not succeed, a request has no token
numbers, or a subagent ran, because a subagent has a session of its own. Two
gaps stay invisible in it: a title request without token numbers, and tokens
that a failed try used before a retry. The model is the one OpenCode chose. A
provider that answers with another model name leaves no trace in either output.

The OpenCode fixtures were recorded against an invented server, no model. They are
no trial and no score.

## Validation

Repeating only deciding tasks is sequential and mildly inflates false
positives, and `p ≤ 0.10` is intentionally loose for a fleet decision aid.
Bench verdicts are therefore checked against live fleet outcomes:

- **Builder validation:** compare each arm's bench verdict beside the live
  outcomes of real beads built by that configuration, drawn from the fleet's
  model ledgers. A bench that does not predict real beads gets fixed.
- **Reviewer validation:** beside the reviewer eval table, report blocker
  overlap per seat on live reviews from the fleet's live review ledgers where
  two seats reviewed the same change.

## Task table

Rows 1 to 3 form `mini`, rows 1 to 6 form `medium` and rows 1 to 12 form
`large`. Tier names the tier that introduces a task (`tier_introduced`) or marks
a reserve. A reserve replaces a task only when the swap preserves every
coverage invariant: all six areas stay covered, `medium` keeps two `size-l`
tasks, hold-out counts stay at one in `medium` and three in `large`, and the
`mini` area and key-family rules hold. Landing is the
commit that landed the bead in this repository and base is its first parent.
Size counts added plus deleted lines in `git diff --numstat base landing`,
excluding `.beads/`, any `docs/` directory, Markdown files and changelogs. F2P
tests live in test-only files (a `tests/` directory or a `tests.rs` module) and
fail on the base.

| # | Bead | Base | Landing | Area | Size (lines) | Tier | Hold-out | Key family | F2P tests |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `eon-7aw48` | `8bc2485c` | `5cd3ca5b` | `venus` | `size-s` (148) | mini | no | codex | `quota_shortfall_projects_linear_pace_with_a_basis_only`, `quota_pace_colors_fresh_windows_and_says_so_in_words`, `quota_tooltip_lists_what_the_chip_does_not_show` |
| 2 | `eon-agent-parity-a9g0.1.4` | `6e63eb7f` | `8ebdd69b` | `runtime` | `size-l` (673) | mini | no | codex | `recovery_refuses_saved_popup_pane_tab_and_session_ids` |
| 3 | `eon-0nn1p.27` | `2f6857b2` | `c9de7044` | `contracts` | `size-m` (189) | mini | no | claude | `rota_status_dry_run_and_decision_record_are_unchanged`, `eon_agent_names_itself_where_rota_did` |
| 4 | `eon-cglv2.1` | `0dcc98c7` | `12ee64fc` | `cli` | `size-m` (199) | medium | no | claude | `tab_directory_retargets_future_sessions_without_crossing_tabs`, `closing_a_pending_pair_dismisses_it_and_starts_the_first_pane` |
| 5 | `eon-wfh4z` | `9bcb284d` | `f04335ea` | `runtime` | `size-l` (444) | medium | no | gemini | `incompatible_generations_never_report_zero_terminals_in_window_or_eonbase_listings` |
| 6 | `eon-y2vhr` | `c9333c8b` | `e03470e2` | `venus` | `size-s` (125) | medium | yes | deepseek | `notice_covering_a_link_keeps_hover_and_open_working` |
| 7 | `eon-1jeai` | `787feb88` | `0aa82f26` | `cli` | `size-m` (159) | large | no | claude | `commands_from_a_terminal_target_its_column_and_stale_callers_change_nothing`, `a_pick_commits_a_pending_tab_with_one_pane_and_keeps_its_pair`, `cli_closes_background_ids_and_preserves_the_presented_workspace` |
| 8 | `eon-yp6vg.7.4` | `75440d28` | `70561545` | `rune` | `size-l` (690) | large | yes | claude | `rune_preview_windows_launch_and_reattach_the_preview_client_and_session_json_names_it` |
| 9 | `eon-stress-responsive-ap1j6.1.4` | `d56c85e2` | `865c87b7` | `scripts` | `size-l` (612) | large | no | claude | `workers_stop_on_sigterm_and_report_their_work` |
| 10 | `eon-15jvy` | `83afb4d4` | `2755fece` | `runtime` | `size-m` (217) | large | no | codex | `recovery_preserves_live_runs_when_venus_cannot_spawn` |
| 11 | `eon-zbsip` | `50c5103a` | `4891478a` | `runtime` | `size-m` (204) | large | yes | gemini | `config_check_reports_validation_and_read_failures_as_data` |
| 12 | `eon-9kowd` | `b315c34f` | `51baf753` | `cli` | `size-l` (555) | large | no | gemini | `catalog_models_aliases_and_launch_options`, `run_clause_10_catalog_aliases_and_template_checks` |
| R1 | `eon-2cm5` | `34b260d2` | `aa1e4624` | `runtime` | `size-l` (402) | reserve | no | deepseek | `relative_directories_resolve_against_the_logical_working_directory` |
| R2 | `eon-sb4zq` | `851e5bb3` | `5fa80e05` | `rune` | `size-s` (49) | reserve | no | claude | `rune_heading_accessibility_reads_columns_left_to_right` |
| R3 | `eon-nnu42` | `76cbe2d5` | `027fe01e` | `contracts` | `size-s` (144) | reserve | no | claude | `config_check_validates_offline_without_changing_state`, `config_schema_is_complete_offline_and_uses_config_cli_conventions` |

Coverage of the 12 tasks: tiers `mini` 3, `medium` 6 and `large` 12 (nested).
Sizes `size-s` 2, `size-m` 5 and `size-l` 5, with 2 `size-l` in `medium`.
Areas `runtime` 4, `cli` 3, `venus` 2, `contracts` 1, `scripts` 1 and `rune` 1.
`mini` spans `venus`, `runtime` and `contracts`, with 2 of its 3 tasks at
`size-s` or `size-m`. Hold-outs 3 (`mini` 0, `medium` 1, `large` 3). Key
families claude 5, codex 3, gemini 3 and deepseek 1. Reserves 3 (`size-l` 1,
`size-s` 2, areas `runtime`, `rune` and `contracts`, families claude 2 and
deepseek 1).

Key family comes from the builder line of the bead's close record or, without
one, from the fleet launch record of the implementing session, never from
commit trailers. `codex` means OpenAI GPT models run through Codex CLI. `mini`
keys prefer claude or codex, with at most one gemini key and no deepseek key,
and a `mini` swap keeps that rule.

Packaging notes:

- `eon-agent-parity-a9g0.1.4`: relax its F2P key to the recovery invariant in
  the 2026-11-21 ruling on `eon-2r02l.6` before freezing.
- `eon-cglv2.1` and `eon-9kowd`: the approved contract text or byte layout sits
  outside the base bead text, so each task needs a bench addendum.
- `eon-wfh4z`: the base text asks for an approved exact output and JSON shape,
  so add the landed EON-C11/EON-C23 listing text (`terminals=?`, `-`, JSON
  `null` for `terminals` and `terminal_inventory`, and the Stop confirmation
  wording) as a bench addendum.
- `eon-0nn1p.27`: the key includes the two status golden fixtures and a
  test-only adaptation of the `allow_missing` refusal assertion from
  `c9de7044:eon/crates/eon-agent/src/config.rs:884`, because both goldens use
  ordinary configs and would let a solution that still accepts `allow_missing`
  pass.
- `eon-yp6vg.7.4`: add the exact `eon session --json` per-window `client`
  values (`shipping` or `rune-preview`) and the `EON_VENUS_RUNE_PREVIEW` client
  locator as a bench addendum.
- Every key gets the packaging check that base plus key compiles and each F2P
  test fails by assertion.
