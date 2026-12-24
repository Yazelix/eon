# Changelog

Changes to rota (`rota-cli`) that a user of its commands or configuration can
see.

## Unreleased

- `launch` and `run` refuse an empty or blank prompt file with exit 2 instead of
  starting an agent without a task (`eon-eon-agent-lr8sx.50`,
  `eon-eon-agent-lr8sx.51`). `run` also refuses one over 1 MiB with exit 2
  (`eon-eon-agent-lr8sx.52`).
- `eon agent launch --pane` (experimental, Eon host only; `eon agent --help` now
  lists it, `rota --help` is unchanged) takes `--tab TAB`, and `--project` is
  optional: with neither, the pane opens in the caller's tab. Relative `trusted_settings`,
  `required_files` and `excluded_roots` paths now resolve against the caller's
  folder, as `state_file` and `log_file` do, instead of the tab's folder. Exit 2,
  `caller-required` and `choose-directory-first` are passed on as refusals that
  created nothing, a lost answer (exit 4) warns that a pane may exist, and every
  failure after the pane ID is known names the pane
  (`eon-eon-agent-lr8sx.39.8`).
- `launch --popup` starts Claude Code in a new session when its backend has no
  `popup_command`, instead of `claude --resume`. To keep the session picker, set
  `popup_command = ["claude", "--resume"]` (`eon-agent-popup-resume-p681`).
- `launch --popup` no longer skips an `agy` backend without `popup_command`. If
  `popup_backend` is not set, it starts an available `agy` where that backend
  stands before the one it started, or where that one was the fallback. This `agy`
  has no `--sandbox` unless `popup_command` sets it, as the example now does
  (`eon-eon-agent-lr8sx.32`).
- The default configuration path ignores an empty or relative `HOME` instead of
  using `.config/rota/config.toml` under the current directory (eon-bhnoj).
- A backend `cap` scan takes `NotFound` and `ESRCH` as the end of a matching
  process and skips it. After any other read error it skips the process only if
  its state is dead and it has no other threads, or if it has changed owner.
  Otherwise the process still holds the backend, and `launch`, `run` and
  `status` report, for example, `cannot inspect matching process environment`
  (`eon-jz815`).
- `launch`, `run`, `ps`, `slot` and `status` print the usage and exit 0 for
  `--help` and `-h`. The example configuration adds `code-review`, a review-only
  Codex backend whose interactive commands use `-s read-only -a on-request`
  (eon-fl52k).
- Fleet/experimental interactive pane launch (`eon agent launch --pane`,
  EON-C40 clauses 5 and 9, `eon-4q2ww`, Eon host only, hidden from user
  `--help`): pre-checks admission (quota floors, refresh, stale-reading rules,
  caps, and decision-log recording on holds and early refusals) before
  targeting the project's first non-pending tab via unfocused `eon pane create
  --tab TAB --no-focus --` or creating a single-pane unfocused tab via
  `eon tab create --dir REPO --no-focus --`, forwards canonical config and
  caller-base paths so relative `state_file`/`log_file` resolve identically
  across tab directories, pins `--name` (`<= 24` chars) and optional `--bead`
  tag, closes and confirms gone any pane whose inner admission holds or
  refuses before exiting 75/69 (or exits 1 `pane-close-failed` when cleanup
  cannot be confirmed), polls `eon session --json` within optional
  `[pane].check_seconds` (2 to 3600, default 90; optional `[pane].wrapper`
  prefix expanding `{name}`, `{bead}`, `{model}`, `{effort}`), and registers
  `--bead` launches with `inbox::register_watch` (warning only on failure).
  Leads are now admitted by `launch --pane` as well as in-terminal `launch`.
  Older builds reject `[pane]`: stage with `EON_CONFIG_HOME` or upgrade every
  reader of a shared config before adding it.

- Fleet/experimental catalog models and role aliases (EON-C40 clause 10,
  `eon-9kowd`): optional top-level `catalog` (default unset; absolute TOML path
  with `[[model]]` `id`/`cli`/`effort_levels`) is read only when `launch
  --model ID --effort LEVEL` is given (missing or bad `catalog` exits 2 only
  with `--model`; unknown id/effort exits 69 before any quota read; candidates
  must match `entry.cli` and template `{model}` and `{effort}`). `launch` also
  accepts fleet/experimental `--brief FILE` and `--cwd DIR` (all four new flags
  are hidden from user `--help`). `run` skips commands naming `{model}` without
  `--model` and refuses `run --effort` on commands lacking `{effort}` while
  keeping existing `{effort}` commands working. `builder` and `reviewer` alias
  `implement` and `review` in CLI flags and configuration (duplicate canonical
  and alias keys in role-keyed tables exit 2). Removed unused
  `launch::display_command`. Older builds reject `catalog`: upgrade every
  reader of a shared config before setting it.

- Lockfiles, including the queue lock `slot ls` reads, that are links, FIFOs
  or another user's are refused instead of used. Slot records keep their
  checks and are now also checked on the descriptor they are read from. The
  library's `slots::private` adds `owner_only`, `Access` and `lockfile`
  (`eon-57t2p.11`).

- Probes, guards and the run probe end when their command exits, even when a
  background process it started still holds the output, which no longer turns
  a probe into "check timed out". Their whole process group is then killed,
  including after a clean exit, so a guard's background process no longer
  survives it. Guard stderr past 1 MiB fails the guard. The library no longer
  exports `readings::REAP` or `readings::reap_within` (`eon-57t2p.4`).

- `run` writes started and finished JSON receipts to stdout. The finished
  receipt carries the run's outcome and exit code. `run --json` and ordinary
  `launch --json` include JSON admission errors for holds and refusals.

- `launch` and `run` take `--wait DURATION` (`300`, `30m`, `2h`; at most 24h).
  A held admission retries until it admits or the deadline passes. Each attempt
  re-reads the configuration, takes the admission lock only while it works and
  reads fresh quota. Between attempts it sleeps up to `wait_retry_seconds`, a
  new optional top-level key (1 to 3600, default 60). Only the first attempt
  may run a backend's `refresh`. Waiters are not ordered. The popup takes no
  `--wait`.
  - Builds before this one reject a config holding `wait_retry_seconds`, so
    upgrade every binary that reads a shared config before setting it.
- Admission exit codes change. A hold exits 75 where it exited 3: quota, a spent
  observation, a cap, a guard, account check or required file, a project cap,
  a busy admission lock, or the `--wait` deadline (`REASON; still held after
  waiting DURATION`). A refusal waiting cannot change exits 69 where it exited 2
  or 3: an unknown `--project` or `--only` backend, no backend with the role
  (`no backend serves role ROLE`), or every candidate disabled, excluded for
  the folder or unable to take the options. These are decided before any
  reading, so they write no decision record.
- `slot`: `[slots.boat]` and `slots.local_runner` need `eon agent`. When one
  would act (a permitted Boat shape, a nonempty runner), `rota slot` warns
  that it needs `eon agent` and runs every command on a local slot. `slot ls
  --json` has no `boat_lease_held`, `boat_lease_pid`, `boat` or `boat_error`.
  rota keeps `[slots.boat]` as an opaque table for `eon agent`: it no longer
  checks the table's values or warns about its removed `snapshot` key.
- The local runner handoff variables are `ROTA_SLOT_QUEUED_NS`,
  `ROTA_SLOT_CLASS`, `ROTA_SLOT_RUN_KEY` and `ROTA_SLOT_DELEGATE`; the names
  Eon used before have no alias.

- Project profiles: `[projects.NAME]` caps live agents in total (`max`), per
  role (`roles.ROLE.max`) and per backend (`backends.BACKEND.max`). It runs a
  role's `guard` in the working directory, and it inserts a role's `overlay`
  (keyed by command executable) at a command's `{overlay}`.
  - `launch` and `run` select a project with `--project NAME` or by the working
    directory's repository (including linked worktrees). The popup never
    selects one.
  - Admissions record their process (PID and start time) under `agents/`
    beside `state_file`, and caps count records whose process still runs.
  - Holds name the live PIDs or the guard's first stderr line, and decision
    records gain `project` and `hold`.
  - Leads are never capped.
- `launch --name NAME` fills `{name}`. `launch --add-dir DIR` repeats the
  backend's new `add_dir` template at `{add_dirs}`. `run` fills `{name}` with
  its `--name`.
  - A backend whose command needs an option that was not given is skipped with
    its reason, and the command is refused when none remains (exit 69 since
    `--wait`).
  - Launch commands fill `{cwd}` inside any argument, not only as a whole
    argument.
  - Configuration refuses `{prompt}` inside another argument, `{dir}` outside
    an `add_dir` template, and any placeholder in the program.
  - `--popup` refuses `--project`, `--name` and `--add-dir`.
- Upgrade every binary that reads a shared configuration before adding these
  keys: older builds refuse them.

- `parser = "codexbar"` reads Codex and Claude five-hour and weekly limits
  and Claude's named model weeklies through CodexBar CLI. `status --json`
  includes the provider identity when available. Upgrade every binary using
  a shared config before enabling it. When switching from native quota,
  replace duration-based keys in limits and `absent_windows` with the
  CodexBar keys documented in [Configuration](README.md#configuration).

- Native quota sources: a host reading may report where each provider's facts
  came from (`quota_source`) and why none has a provider (`quota_unreadable`).
  The source shows as `reading.source.via` in `status --json` and as
  `via SOURCE` at the end of the launch candidate line on stderr, also when
  the source's facts cannot be used; a reading without one keeps the previous
  shape. A native provider failure without usable facts names its reason.
- Ordered admission: `launch` and `run` take the first available backend in
  configured order and read candidates one at a time, stopping at the first
  that admits; unread ones show `not checked`. Nothing rotates and nothing is
  written at `state_file`.
- One admission per quota observation: a backend that sets limits needs a
  reading with `observed_at` (`claude_text` `observed_at=MS`, top-level
  `"observed_at"` in `claude_json` and `remaining_json`, the native snapshot's
  time) that is not in the future, no older than `[backends.quota]
  max_age_seconds` (default 600; 0 is a configuration error), and not yet
  spent on its account.
  Admissions record it in `admissions.json` beside `state_file`; a repeat or a
  reading too old runs `refresh` once and reads again, then holds. A native provider failure beside
  retained facts holds. A failed ledger write refuses the launch (exit 1).
- Windows: `[backends.quota] absent_windows` declares missing windows; a
  limit naming another missing window holds. `DURATIONm` keys match every
  native `DURATIONm/INDEX` window.
- Configuration errors: `allow_unknown_quota` with limits, limits without
  `account`, `limits.lead`, `run.commands.lead`, invalid `absent_windows`.
- Leads: `launch --role lead` for backends listing the `lead` role reads no
  quota, consumes nothing and checks no limits; `run --role lead` exits 2.
- Refusals: every quota hold names the account; a limit hold names each
  window under its limit, its value, the rule and its threshold
  (`quota limit on account A: five_hour used 55% (max_used < 50%)`).
- Output: readings carry `quota_problem` and `source` (account and
  `observed_at`); `status` adds a `lead` column.
