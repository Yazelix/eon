# Changelog

This file records user-visible runtime, command, configuration, packaging,
installation, and proven contract changes.

Start entries that require user action with `Action needed:` and give the exact
edit or command. Start deprecation entries with `Deprecated:` and name the
replacement and when the deprecated item may first be removed. A removal entry
names the old key and its replacement.

## Unreleased

## v0.2.1 (2026-12-26)

### Upgrading from v0.2.0

With Nix, run `nix profile upgrade --refresh eon`. A pinned tag install follows
the upgrade steps in `docs/USAGE.md`. With the Linux installer, first set the two
`[updates]` keys shown under Update in `docs/USAGE.md`, then run
`eon update --install`. Windows that are already open keep running v0.2.0 until
you quit them, and quitting one ends its terminals, so save your work first.

Two entries below start with `Action needed:`. One is about a replaced Nix
profile link. If it applies to you, repair the link before you upgrade. The other
is about the optional `SessionStart` hook for agents. The migration floor stays
at v0.2.0: Eon still loads every configuration that v0.2.0 loaded.

These things act differently, each explained below:

- The Agent popup starts Claude Code in a new session, not in its
  `claude --resume` picker, unless you set the command yourself.
- With an agent.toml, `eon agent launch --pane` reads relative `trusted_settings`,
  `required_files` and `excluded_roots` paths from the folder you launch from, not
  from the tab's folder.
- With an agent.toml on Linux, the Agent popup may start `agy` where it started
  another agent before.

### Changes

- A window whose last terminal closes just as a new tab, a new session or a new
  session name is asked for now ends cleanly. Before, it could stay open and answer
  every command with an error. Such a request fails with `generation-ending`
  (`eon-2p55v`).
- A click on an agent in the Agents sidebar or the attention inbox now also reaches
  it when a popup that ends on closing covers it. The jump closes that popup, which
  ends what runs in it. Alt+G still leaves such a popup open (`eon-ejb2e`, EON-C31).
- Keeping the Attention Inbox open no longer causes Venus to spin a CPU core
  when an entry's age timer fires, when the window is occluded, or during GPU
  recovery (`eon-xa62h`).
- Output that switches a terminal's width with DECCOLM no longer ends a tall
  terminal by crossing the 100,000-cell limit (`eon-6sz3w`, ORB-C6).
- A pane where Claude Code asks whether to trust an `--add-dir` folder now shows
  as needing input with the newer wording of Claude Code 2.1.348 and 2.1.354, and
  when the pane is too short to show the top of the question but still shows both
  choices (`eon-bjl3a`, EON-C31).
- Action needed: if you ran `nix profile upgrade`, `add` or `remove` with
  `--profile ~/.nix-profile` (with XDG directories `~/.local/state/nix/profile`), as
  `eon update --check` and the v0.2.0 migration steps suggested,
  [repair the link](docs/USAGE.md#repair-a-replaced-nix-profile-link). Nix replaced it
  with a separate profile, so your shell no longer uses your real profile or its
  rollback history. Eon now names the profile's own path in the `nix profile`
  commands it suggests (`eon-c7ak5`).
- Deprecated: updating a Nix profile entry through `eon update`. Use
  `nix profile upgrade --refresh ENTRY`, with the entry name that
  `nix profile list` shows. Everything below still works in this release and may
  first be removed in the first minor release on or after 1 March 2027.
  Direct Linux installs keep `eon update --check` and `eon update --install`
  (`eon-r0ydh`, EON-C37, EON-C41).
  - Flags: `eon update --profile` and `eon update --entry`. Check and Install on
    a Nix profile entry now print one stderr line with the full Nix command.
  - Settings: `updates.nix_profile` and `updates.nix_entry`. Both now warn as
    `deprecated-key`. Remove them once you update with Nix.
  - `eon update --json` values: `install_kind` `nix-profile`, the
    `{profile, entry}` form of `target`, `source.policy` `main`, `edge`, `tag`,
    `commit`, `local` and `unknown`, `availability.state` `different`, the
    `availability.reason` codes that only Nix checks report, `error.code`
    `pinned-install` and `source-changed`, and `capability.reason`
    `pinned-install`. Nix installs will report `install_kind`
    `externally-managed`. `source.original_ref`, `source.locked_ref`,
    `source.attribute` and `availability.candidate.revision` stay but will
    always be null.
  - The Nix command has no check-only form. It changes nothing when the entry is
    already current or pinned to a tag or commit.
- `eon pane send --if-agent` sends only while Eon sees an agent in the pane or
  popup. Otherwise it exits 1 with `no-agent` and sends nothing, so a message for
  an agent that has ended does not run in its shell. Without the option nothing
  changes ([limits](docs/USAGE.md#sending-to-a-terminal), EON-C36, `eon-t8uh9`).
- `eon --skill` and the user guide now say how an agent hands its work to a
  successor in a new pane ([steps](docs/USAGE.md#handing-work-to-a-new-agent),
  `eon-eon-agent-lr8sx.41`).
- `eon agent launch --pane` (experimental, Linux only) opens an agent in any
  tab: name one with `--tab TAB`, or give neither `--tab` nor `--project` to use
  your own tab. `eon agent --help` now lists it (EON-C40,
  `eon-eon-agent-lr8sx.39.8`).
  - Its errors say whether a pane may exist, and name the pane once its ID is
    known (`error.pane` with `--json`). After a lost answer, check `eon session`
    before you launch again, because a retry can start a second agent.
  - Relative `trusted_settings`, `required_files` and `excluded_roots` paths in
    agent.toml now mean the folder you launch from. Before, they followed the
    tab's folder, so a folder-trust entry could go into another file and an
    excluded account could be used.
- `eon agent launch` and `eon agent run` refuse an empty or blank prompt file with
  exit 2 instead of starting an agent without a task (EON-C40,
  `eon-eon-agent-lr8sx.50`, `eon-eon-agent-lr8sx.51`). `run` also refuses one over
  1 MiB with exit 2 (`eon-eon-agent-lr8sx.52`).
- The Agent popup starts Claude Code in a new session instead of its
  `claude --resume` picker, which was empty in a folder with no history and
  closed the popup on Esc. Type `/resume` in Claude to open an earlier session.
  To keep the picker, set `[popups.agent] command = ["claude", "--resume"]`, or
  `popup_command` in agent.toml. Open windows keep the old command
  (`eon-agent-popup-resume-p681`).
- On Linux with an agent.toml, an `agy` backend without `popup_command` becomes
  eligible in the Agent popup. If `popup_backend` is not set, the popup now
  starts an available `agy` where it stands before the backend that your popup
  started, or where that one was the fallback. To keep the other one, set
  `popup_backend = "NAME"`; while that one is unavailable, the popup starts none.
  This `agy` runs without `--sandbox` unless its backend sets
  `popup_command = ["agy", "--sandbox"]` (EON-C40, `eon-eon-agent-lr8sx.32`).
- Corrected advice about logging out: detaching with Alt+Shift+D, or logging
  out of GNOME or COSMIC, does not guarantee that your terminals outlive the
  logout. Eon does not stop them, but your system may. Save your work first.
  Behavior is unchanged (`eon-7cf0y.20`).
- When the system denies `eon` the Eon socket, the error now says `this process
  may not open the Eon socket at PATH. A sandbox probably blocks it. The window
  may still be running. This request was not sent.` Before, it said `cannot
  connect to supervisor` and advised using another `eon`. The code
  `supervisor-unavailable` and exit status 4 stay (`eon-eon-agent-lr8sx.49`).
- EON-C32 becomes Partially proved on x86_64 Linux: installed proof of changed
  CPU temperature thresholds, of the critical temperature level, of the opt-in
  NVIDIA GPU chip, and of the level dots and red critical outline on a recorded
  package is still open. Behavior is unchanged (`eon-so8o.4`).
- On Linux, old input-method text no longer blocks Enter just after you move to
  another pane or tab. Text from the input method is refused until the new pane
  is drawn and the input method starts there (`eon-u86b7`). Old text that
  arrives after that start can still be accepted and can take the next Enter
  (`eon-5dbow`). If the input method takes the Alt of a very fast second
  shortcut, its letter is typed into the selected pane and the next Enter goes
  there too (`eon-qg5co`).
- Hovering an Eon Bar quota chip now says how much of the window will go unused
  at the current pace, such as `About 45% will go unused at this pace`. For
  windows of a day or longer the dot turns blue from 25% unused. A window without
  enough history shows a hollow ring and `Too early to judge pace` in place of an
  empty slot (`eon-727sl`, `eon-kpz7y`, VEN-C21).
- Files in each Eon window now has its own Yazi DDS socket, so
  `eon files reveal PATH`, Files directory moves and `Alt+Z` keep working while
  another Eon version or another Yazi is running. Windows started before this
  update keep the old shared socket until you close them (`eon-yody0`).
- Experimental: `nix build github:eonterm/eon#orbit` builds Orbit's `eon-orbit`
  terminal server on its own, and `nix develop github:eonterm/eon#orbit` opens a
  shell with it, Rust and Orbit's native build inputs. Apple Silicon macOS is
  not yet proved.
- Alternate-screen history reads now return only the live area. After a screen
  erase, they no longer include erased rows, repeat a character or lose the
  last line.
- Fixed extra spaces in history and copied text when a blank row ends a
  wrapped line. Selection highlights now omit those spaces too.
- Fixed terminal frames that still marked a row as continuing the one above
  after characters on the preceding row were deleted or erased.
- A key held down since before a dialog opened no longer moves the focus behind
  the dialog (`eon-n4mfb`).
- Eon terminals run your own Atuin when your PATH has one, for history, search
  and plain `atuin` commands. With it on PATH, Eon's bundled version no longer
  opens a history database that a newer Atuin has migrated. Eon chooses once,
  when a shell starts, and history keeps that path even if mise puts another
  Atuin on PATH later. Eon supports Atuin 18.2.0 or later. If yours cannot start
  its shell integration, the shell says so and runs without it. Eon windows that
  are already open keep the old behavior. After the update, open a new window
  from your desktop's app menu or from a terminal outside Eon (`eon-0w5w1`).
- The Nix packages `default` and `no-helix` accept
  `.override { atuinPackage = ...; }` to replace the bundled Atuin.
  `eon versions` reports such a build as `local-override` (`eon-0w5w1`).
- A link under the pointer stays highlighted and clickable while a program in any
  pane changes its title. Before, the pointer flipped between hand and arrow, and
  Ctrl+click (Command+click on macOS) often did nothing (`eon-73u77`).
- `eon run [--dir DIR] -- COMMAND` no longer drops COMMAND silently when it
  recovers live terminals: Eon keeps the recovered terminals, opens the DIR tab
  when given, reports on stderr and in the diagnostic log that COMMAND was not
  run, and names `eon tab create --dir DIR -- COMMAND` to run it in the
  recovered window (`eon-bhm5r`).
- When `eon edit` closes a session's last popup and the editor then cannot
  start, the empty session no longer stays in the window. When a tab without
  panes cannot stop a hidden popup from its earlier directory, it now shows a
  surviving popup instead of nothing (`eon-jn94s`, EON-C8).
- A second `eon window stop` right after the first no longer fails with
  `stop-unavailable` (`eon-tq501`).
- Quick search no longer loses or garbles text typed right after you leave and
  reopen it, when Eon's own key for leaving it arrives late. Eon now ships fzf
  0.74.5. Windows that are already open keep the old fzf until you close them
  (`eon-2u82u`). Alt+Left and Alt+Right now move by word in Eon's pickers and in
  Zoxide's. The first letter can still be lost if you type while the screens
  change (`eon-theld`).
- `eon report` can show the reason a desktop launch failed before the
  supervisor opened its log (`eon-w65o2.1`). It still shows the GPU adapter
  recorded by the latest supervisor generation, when available (`eon-rljx0`).
- `eon report` now also hides a short user name that directly follows an escaped
  character such as `\n`, `\t` or `\x1b` (`eon-or4nt`).
- When user names, home paths or secrets overlap each other in the text,
  `eon report` now hides all of them completely (`eon-2nc4t`).
- Escape now also closes the popup above a keycap in the hints bar when your
  keyboard layout gives the key no name (`eon-iu360`).
- For non-UTF-8 paths, `eon config path` and `eon config dir` now print the
  raw native bytes. `eon config check --json` returns those bytes losslessly
  as an array in the `path` field (`eon-bcve3`).
- `eon versions` and `eon report` omit Ratconfig because Eon does not ship it
  (`eon-rel2h`).
- Boat guest preflight refusals (exit 96) name the failed check in
  `output.log` without printing configuration values or paths (`eon-5yxqj`).
- `eon events --after` now replays missed events even if every subscriber
  disconnected. A cursor outside the 1024-event or 8 MiB replay limits still
  gets a full snapshot (`eon-ox2r3`, EON-C39).
- When an agent counted by a backend `cap` exits during the check, `eon agent`
  skips it if the system reports it as missing. After any other read error,
  `eon agent` skips it only if it is dead with no other threads or has changed
  owner. Otherwise the check still fails, for example with `cannot inspect
  matching process environment` (`eon-jz815`).
- `eon update` and `eon doctor` explain that prerelease installations require
  a manual update or a reinstall from a stable release (`eon-fwozj`, `eon-zp14c`).
- Reinstalling a stable release with the same payload now rewrites its
  `.eon-source` record, so `eon update` no longer takes it for a prerelease
  (`eon-q0ejl`).
- If the supervisor stalls and disconnects partway through a reply before
  the deadline while the client keeps reading, Eon reports a read error instead
  of `reply timed out`. Time that Eon spends waiting inside a read no longer
  counts as a slow client (`eon-wdqsj`).
- Action needed: if you copied the optional `SessionStart` hook into
  `~/.claude/settings.json`, `~/.codex/hooks.json` or `~/.codex/config.toml`,
  replace it with the one in [Agents in Eon](docs/USAGE.md#agents-in-eon). The
  old hook put pane labels and attention names, which programs can set, into
  the agent's startup context. The new one prints fixed guidance and only the
  `window`, `session`, `persistent_id` and `caller` IDs. If the session query
  succeeds but `jq` does not produce the IDs, it prints the `EON_TERMINAL` value
  instead, provided the value has only letters, digits, `.`, `_` and `-`.
  `eon --skill` now tells agents to treat all text that Eon passes on, such as
  titles, names, directories, diagnostics and terminal output, as untrusted data
  (`eon-260mh.13`).
- When `eon agent` falls back to rota's configuration, it now ignores an empty
  or relative `HOME` instead of looking for `.config/rota/config.toml` under the
  current directory (`eon-bhnoj`).
- On Linux, a change of the system clock no longer disturbs the opt-in NVIDIA
  GPU chip. Before, a clock set back could leave the old percentage on the chip
  until the clock caught up, and a clock set forward could start the next
  reading too early (`eon-0nn1p.18`).
- Closing a non-keep-alive popup on purpose no longer flashes an Orbit
  connection lost toast while returning to the underlying terminal, while
  unexpected disconnects and protocol errors still report (`eon-qm9f8`).
- At fractional display scales, the gap above the expanded pane's header band
  now stays within one physical pixel of the spacing of the pane titles above
  it. Before, it could be two pixels off. In a short window the gap still
  shrinks (`eon-1rpqm`).
- When `eon session registry` or its `set-aside` cannot read or move the
  registry, the human error is now always one line, with line feeds shown as
  `\n`. If `set-aside` fails after the move, the `session registry result is
  uncertain` error shows its paths without quotes, a backslash as `\\` and a
  byte that is not UTF-8 as `\xNN`. `--json` output does not change
  (`eon-do2ir`).
- Experimental Boat routing in `eon agent` now waits for Boat to confirm that a
  run's VM is deleted. If Boat does not confirm it in time, the run exits 125 and
  the next runs stay local until it does. `eon agent slot ls --json` shows the
  open deletion under `deletion` in the run's record (`eon-f676x`, EON-C43).
- Paths in `eon session registry` and `set-aside` human output now show
  literal backslashes as `\\` and non-UTF-8 bytes as `\xNN`. Registry errors
  and the `reason:` line of `set-aside` are no longer cut at 1,024 bytes there.
  JSON is unchanged (`eon-zd6co`, `eon-8l5vi`).
- When another process has taken a crashed Orbit's endpoint, Venus still refuses
  it, and the notice now names the way back. In Eon that is the detach shortcut
  and `eon window attach ID`, after the unlock shortcut while input is locked.
  When a popup uses the detach shortcut, it is `eon window reload ID` in another
  pane. In eonbase it is `eonbase attach GENERATION`, and standalone it is
  reopening Venus. The notice for a window that could not start its link to Eon
  names the window's ID in the default namespace too (`eon-fwwc6`).

## v0.2.0 (2026-12-21)

This version was cut on 2026-12-21 and published on 2026-12-22.

### Upgrading from v0.1.29

- Action needed: Eon's repository moved from `Yazelix/eon` to `eonterm/eon`,
  and updates and releases use only the new name. In builds from before the
  move, `eon update --check` and `eon update --install` may fail with HTTP 301
  (`remote-unavailable`), and `nix profile upgrade` keeps the old source. For the
  default package on `main`, run `nix build --no-link --refresh github:eonterm/eon/main`,
  then `nix profile remove eon` and `nix profile add --refresh github:eonterm/eon/main`.
  The [migration steps](docs/USAGE.md#move-a-pre-transfer-nix-entry) cover other
  profiles, `edge`, `no-helix`, pins, declarative systems and rollback. Entries
  already on `eonterm/eon` use `nix profile upgrade --refresh eon`.

This release advances EONW to v52, ORBS to v16, and Orbit management (ORBM and ORBR) to v11,
so windows started before the upgrade keep running their old v0.1.29 build until
quit from inside each old window (`Alt+Shift+Q` or `eon quit`). For a detached
old window, run `eon window ls --json`, copy its full `id` and `generation`,
and run `eon window stop ID --generation GEN`. Opening a fresh window from the
upgraded launcher or an outside shell brings in v0.2.0. Quitting or stopping
an old window ends its terminals, so save your work first.

### Known issues

- With the fcitx5 input method running on COSMIC, `Alt+J` and `Alt+K` type a
  plain `j` or `k` in place of moving pane focus. Stopping fcitx5 restores
  them (`eon-qg5co`).
- macOS Retina (2x HiDPI) presentation is unverified in v0.2.0.
- Graphical paste has no confirmation dialog in v0.2.0 (`eon-pcca5`).

### Changes

- The finished check and error cross on tabs and in the Agents sidebar and
  attention inbox now draw as smooth joined strokes, without the split at the
  bottom of the check (`eon-pbpxs`).
- Claude quota chips in the Eon Bar show Anthropic's official unaltered Claude
  Spark in Clay from the press kit at exact chip sizes in place of the
  third-party CodexBar alpha mask (`eon-px6nc`).
- Linux `eon.desktop` sets `StartupWMClass=eon` to match the native Wayland
  `app_id` (`eon-a6d19`).
- The macOS application menu uses Eon as its name when launched from the CLI
  as well as from Eon.app (`eon-lm3oo`).
- The Linux Nix channel stages compatible proprietary NVIDIA Vulkan drivers
  beside its pinned Mesa drivers, keeping Nix glibc and runtime libraries
  pinned. `eon doctor` reports driver staging and fallback reasons
  (`eon-yp6vg.97`, EON-C6).
- Eon Bar quota dots follow a continuous green-to-red scale based on projected
  pace until reset (`eon-mp94i`, VEN-C21).
- Stale Agents sidebar row details on a dark translucent card stay readable at
  4.5:1 contrast over a light window or white desktop (`eon-stdso`, VEN-C30).
- eon doctor and eon report now name the GPU adapter Venus draws on (adapter
  name, device type, backend, driver and driver info) from the supervisor log.
  A software (CPU) adapter is a WARN with a fix line in eon doctor, and a window
  with no adapter record reads unknown (eon-1irbw).
- Eon Bar CPU, RAM, disk and GPU percentage chips reserve room for `100%`, so
  full utilization no longer widens a chip or shifts the bar (`eon-oi3qk`,
  VEN-C21).
- A long session label containing two spaces is shortened from the middle
  across the whole name with its position suffix kept whole, instead of
  protecting the text up to its first two spaces as a tab prefix (`eon-1a3ar`).
- IME commits reach the terminal as completed text even while Alt or other
  modifiers are held (`eon-0gw3n`).
- Terminal links covered by a notice stay hoverable, highlighted, openable and
  copyable, and the notice moves clear once the link is hovered (`eon-y2vhr`,
  VEN-C8).
- Google quota chips in the Eon Bar show Google's official unaltered Gemini
  symbol in place of a recoloured third-party Gemini spark (`eon-tcl3r`,
  `eon-u3cks`). Antigravity rows keep the untinted Antigravity icon, and Gemini
  CLI rows keep their neutral `G` monogram tile and plain text label.
- The macOS `Eon.app` bundle packages `Eon.icns` from `assets/eon-macos.png`,
  using a rounded squircle tile on the macOS icon grid while keeping
  `assets/eon.png` for Linux desktop icons and the Eon Bar icon (`eon-gtz9b`).
- Reopening a running Eon window now replaces an exiting desktop if it loses the presentation control connection during launch or attach (eon-2w94q).
- Tabs and `eon session --json` report the authoritative launch-directory bytes
  in the launching shell's logical `$PWD` spelling when that absolute path has
  no `.` or `..` segments, stays within the path length bound, and names the
  same directory by device and inode, including symlinked directories, and
  otherwise the physical path. Relative `--dir` resolves against that
  validated logical working directory and absolute `--dir` preserves symlink
  spelling while removing `.` components. Newly started terminal children whose
  starting tab directory has no `.` or `..` segments receive an initial `PWD`
  matching that directory (`eon-2cm5`).
- The Shortcuts viewer and selection help now say that holding Shift while
  clicking or dragging selects text even while a program captures the mouse
  (`eon-f9jc`).
- Codex rows in the Agents sidebar and attention inbox use OpenAI's official
  full-colour Codex app icon in place of the unofficial third-party vector,
  keeping the OpenAI Blossom on the Eon Bar quota chip only (`eon-0acni`,
  VEN-C30, `EON-D3`).
- Hiding a pair, picking a folder for a pending tab, or dismissing a pending tab
  ends its open quick search, so the next Alt+Z lists folder history added
  since it opened (eon-quick-search-parity-23y9.7).
- A startup tab split into columns opens with narrower columns when
  `terminal.columns` would make the window wider than the 8192-pixel surface
  limit and the requested grid fits in one pane, where Venus used to refuse to
  start (`eon-gleqd`).
- `eon tutor` explains when it cannot resolve an editor, includes the reason in
  `--json`, and still lets you continue to the next lesson (`eon-2e0dh`).
- `eon agent` reads Codex and Claude quota facts from the quota store all Eon
  windows share when run without a calling Eon terminal, even while the
  `default` window runs (`eon-4cv70`, EON-C40).
- Human-mode `eon` errors for `pane send --key`, `files reveal` and routed
  commands print quotes and backslashes literally, while `session registry
  set-aside` human output escapes control characters in its paths and reason
  (`eon-l2aqv`).
- `eon session registry set-aside` names the state directory, registry directory
  or `registry.lock` that changed when it refuses as busy (`eon-9do9n`).
- `eon session` running rows and `eon keys` human output name each window by its
  typed ID (`w-g1-HEX` or `w-HEX`), and the ambiguous-window error names
  `w-default`, so copied values work with `--window` and window commands
  (`eon-pioqq`).
- The attach reason in runtime inspection and `eon window ls --json` names the
  active workspace protocol (`EONW v52`, `eon-0nn1p.5`).
- `eon report` uses the bug-report template's `Doctor results` and
  `Logs or screenshot` section headings and derives its redaction threshold text
  from `SHORTEST_SECRET` (`eon-0nn1p.21`).
- On Linux without agent configuration and on macOS, the Agent popup starts
  the first available command in the order `claude --resume`,
  `codex resume --no-daemon`, `agy --continue`, `opencode --continue`, `grok`,
  `pi` (`eon-8zcoe`).
- Screen readers hear a visible unfocused terminal's updated title when only
  its title changes on an otherwise unchanged frame (`eon-erm5a`).
- `eon-orbit serve` names the expected `libexec/eon-orbit/eon-orbit-worker`
  path when a relocated host cannot find either worker (`eon-dknre`).
- `eon-bench response --pressure` records each warm case's attainment from
  after warm-up to before its workers stop, and keeps a failed case record when
  a window is refused, a worker does not start or a guard trips during
  warm-up or at the `measure` or `stop` snapshot. The memory profile also
  refuses an unusable `memory.high`, requires swap room for what the cgroup
  holds above it, and reports `memory.high` events, reclaim and anonymous
  refaults. The disk writer rewrites its file in place instead of
  truncating it, and workers report their disk write and cancelled bytes
  (`eon-stress-responsive-ap1j6.1.4`).
- `eon window stop ID --generation GEN [--json]` stops only that exact lifetime
  and leaves newly started siblings in an independent window running. Venus's
  Window menu peer Quit and `eon quit`'s outside-Eon multi-window listing for
  independent windows now pass the full typed ID with `--generation`, refusing
  without substituting another generation when the confirmed lifetime is no
  longer running. A Venus reloaded onto an older supervisor predating this
  change fails closed on peer Quit until the window restarts (`eon-zb8qe`,
  EON-C11, EON-C23).
- Eon rejects decoded NUL bytes in `terminal.focus_color`,
  `terminal.cursor_trail_color`, and `updates.*`, and reports the setting key
  and escaped offending value on NUL for those settings as well as
  `bar.disk_path`, `shell.command`, `editor.command`, and enabled popup
  commands in `eon config check` (eon-zbsip).
- `eon agent launch|run|ps|slot|status --help` prints usage. `eon --skill`
  shows how to start a review agent beside you, and the example agent config
  adds a read-only Codex review backend (eon-fl52k).
- Split workspaces now request a startup window size that accounts for the
  selected pane's share of the configured terminal columns. The compositor can
  override the request (eon-dx6af).
- Action needed: The default on both Nix platforms drops from 293 to
  [50 Helix grammars](nix/helix-default-grammars.json) (243 removed), and the
  Linux archive drops from 286 to 50 (236 removed). After updating, languages
  outside the list, such as Haskell, Elixir, Scala, and Verilog, lose bundled
  Tree-sitter highlighting. To restore it, run
  `nix run github:eonterm/eon/edge#helix-full-grammars` or
  [link individual parsers into managed Helix](docs/CONFIGURATION.md#syntax-highlighting).
  The full package and overlay are verified on x86_64 Linux. On
  `aarch64-darwin`, both have Nix evaluation parity and await native Apple
  Silicon verification (`eon-pvtgp`).
- Independent windows open with large numeric user IDs on Apple Silicon macOS
  and with Linux UIDs of 10000 or higher under `/run/user/<uid>/eon`. Existing
  independent windows stay reachable after upgrading. Older builds cannot find
  independent windows created by this build (`eon-mac-launch-kz4p.73`, EON-C23).

- Action needed: EONW v52 uses typed IDs. Replace `session --id ID` with
  `session ps-ID`. For switch, rename, close and event filters use `sN`,
  a full `ps-` ID, or `name:NAME`. Window operands use `w-HEX`,
  `w-g1-HEX` or the exact selector `w-default`. Replace old bare-hex Stop hints with the
  typed ID from `eon window ls --json` to send the same Reserved Stop.
  Session commands, events, Quit with a caller, reload and attach exit 4
  for a live pre-v52 owner. Restart the window with the installed build
  when ready. If its supervisor is dead, an old recorded launcher rejects
  the delegated typed attach with exit 2 and `invalid Eon window ID "w-g1-..."`. Use
  `"$old_eon" window attach "$bare_id"` with its old bare-hex ID.
  A v52 or later owner can still take a single hop. Old bare selectors and
  `--id` also exit 2 when routed to this CLI (`eon-tlam2.2`).

- If Eon Desktop cannot start while recovering a window, its existing
  terminals and Scrollback snapshots survive. Reopening the window after
  fixing the launch failure recovers the same terminals (`eon-15jvy`).
- The directory picker keeps the running-windows count on its own line, so it
  stays visible in a 60-column pane (`eon-1mdij`).
- An unknown `[agents] terminal_access` string warns and takes effect as
  `"none"` at supervisor start instead of failing configuration load
  (non-string values still fail), any non-duplicate `[keys] release` string
  outside the four offered chords (including unparseable strings such as
  `"F6"`) is skipped with a warning instead of failing (offered choices and
  duplicates match on the parsed chord, and duplicates and applied-chord
  popup collisions still fail), `eon config check [--json]` reports every
  configuration warning (`unknown-key`, `unknown-list-value`,
  `unknown-trust-value`, and `reserved-focus-key`), and a NUL byte in
  `[bar] disk_path` fails at configuration load with an error naming
  `bar.disk_path` instead of at window launch (`eon-w958v`, EON-C9, EON-C20,
  EON-C28, EON-C32).
- Action needed: Eon uses Orbit management v11 (ORBM and ORBR). Recovery
  refuses v10 records and tombstones, leaving them and their endpoints
  in place. Live Update refuses v10 hosts before handoff. Move a window
  with v10 terminals to a new window by hand to use the new build
  (`eon-tlam2.1`, EON-C15).
- Releasing a terminal selection under output backpressure discards obsolete
  drag frames while delivering queued clipboard replies in order (`eon-ogsae`).
- Screen readers no longer move focus to the window for a frame when the
  Attention inbox opens, or when it closes with Escape or its close action
  (`eon-n2f1c`).
- Screen readers again hear how far a scrolled-back terminal sits above live
  output, and standalone windows again offer the Return to live output action
  on the scrollback pill (`eon-r6zu7`, VEN-C7).
- A terminal link that stays over the same cells with the same target keeps its
  accessibility node identity while output changes other cells. When terminal
  history scrolls, accessible elements that remain in the window, such as tabs,
  panes and the terminal, keep theirs (`eon-4op8i`, VEN-C5).
- Eon's Helix reloads buffers without unsaved changes when their files changed
  on disk and Helix regains focus, such as when you show the Editor popup again
  after an agent edits a file. Buffers with unsaved changes stay as they are and a
  warning names them; nothing reloads while Helix keeps focus. `eon edit` itself
  still never reloads a buffer. A plain `:w` is stricter: it now also refuses to
  overwrite a file replaced by an older version, and `:w!` forces the write. Set
  `editor.auto-reload.focus-gained = false` in `$(eon config dir)/helix/config.toml`
  to turn reloading off; builds before nova-helix `fd4b0ec8` reject that key
  (`eon-laoe4`).
- A terminal start whose cleanup Eon could not confirm no longer blocks
  later terminals: new panes and popups take the next free number, and once
  its Orbit exits Eon retries each turn to remove what that start left that
  is still its own. `eon run -- COMMAND` still runs in the first pane when
  terminal-1 is held. The start error no longer says to resolve the launch
  record by hand (`eon-4bban`, EON-C15).
- Configurable interface font with packaged Open Sans default
  (`[terminal] ui_font_family`): Eon packages Open Sans (`open-sans` 1.11,
  Apache-2.0) on Linux and macOS and binds interface chrome, headings, hints
  and dialogs to the packaged face by default so host fonts never win
  accidentally. Set `[terminal] ui_font_family` to use another installed
  interface font; unavailable or unusable families fall back to packaged Open
  Sans with a diagnostic in the window log. Machines without host Open Sans
  move from DejaVu Sans to Open Sans for interface text; terminal font
  resolution is unchanged (`eon-l41xa`, EON-C19, VEN-C19).
- Eon Bar quota and system chips use the same gap between their icon and value
  (`eon-t9ka2`).
- Experimental: `eon pane wait PANE|POPUP --until settled|needs-input|attention|ended
  [--timeout SECONDS] [--json]` waits on the window's event stream, with no
  polling and no focus change, until the target's attention state matches or
  it is gone; it exits 0, 1 on `wait-timeout` and 3 on `target-gone`, and has
  no default timeout. Under `settled`, a target whose pane or popup closes, or
  whose command exits, counts as settled. Any release may change or remove
  it without a deprecation period (`eon-ciwn.9`, EON-C39, EON-C37).
- In `eon events --json`, the `attention` event that a pane or popup close
  sends carries `"closed": true`, so a reader can tell it from an agent that
  stopped reporting; other `attention` events leave it out (`eon-ciwn.9`,
  EON-C39).
- Pressing Ctrl+Z in a shell-less agent pane, popup, or explicit-command
  terminal no longer freezes the TUI in an unrecoverable suspended screen:
  Eon launches explicit commands with Orbit's `--resume-stops` job-control
  parent, which resumes `SIGTSTP`/`SIGTTIN`/`SIGTTOU` stops with `SIGCONT`
  while leaving shell `set -m` job control unchanged (`eon-m7x9h`, ORB-C12).
- Google quota chips, `eon session --json` and the workspace quota fact show
  the remaining percent of the decimal agy reports: a remaining fraction of
  0.29 is 29% and 0.57 is 57%, where before they showed 28% and 56%
  (`eon-6anao`, EON-C27).
- Replacement full-Eon recovery refuses more than 256 valid live runs, not
  counting pending pairs, before acquiring any management lease, instead of
  leasing 257 runs and failing when encoding the workspace snapshot
  (`eon-7hvmq`, EON-C15).
- On Linux, Venus fails fast into `VEN-C3` retry backoff or unreachable errors
  instead of hanging indefinitely when connecting to a workspace or Orbit socket
  whose accept queue is full, and Orbit and Eon supervisor startup tolerate a
  stale socket vanishing right before unlink (`eon-57t2p.8`, `eon-ds2u2`,
  VEN-C3).
- Venus keeps the `"Eon is slow to answer."` notice steady under sustained slow
  replies until Eon has answered promptly for five seconds (or a newer
  workspace notice replaces it), preventing visible status-line flapping and
  repeated assertive screen-reader alerts while announcing a later slow episode
  once again (`eon-ih692`, VEN-C8).
- On Wayland, Venus's input method keeps working after the last pointer or
  touch device is removed; before, preedit and commit stopped until such a
  device came back and the window was focused again (`eon-yp6vg.85`,
  VEN-C19).
- `eon --dir DIR` and `eon run --dir DIR`, when recovering live terminals, keep
  the recovered terminals unchanged and open a new focused tab in DIR; if
  creating that tab fails, the recovered terminals stay alive and the launch
  reports the failure on stderr (`eon-a5am3`, EON-C18).
- A fresh Eon launch, an Update handoff, and subsequent Files-pair or
  `eon tab directory` visits record each configuration warning (an unknown key,
  an unknown `[bar] widgets` name, or a popup key reserved for focus) once in
  the supervisor diagnostic log and print it once on stderr instead of
  repeating on launch, on every visit, or before the replacement diagnostic log
  opens (`eon-zqtpk`, `eon-m1ate`, `eon-oq5h8`, EON-C9).
- `eon pane read` of a screen whose bottom rows alone pass 1 MiB prints the
  end of the newest row that does not fit instead of nothing, and counts it
  in `omitted_rows`; scrolling over history whose links or combining marks
  pass Orbit's 4 MiB frame budget shows every row instead of fewer
  (`eon-57t2p.13`, ORB-C17, ORB-C6).

- On macOS, `eon events` writing to a pseudo-terminal (not `/dev/tty`) exits 0
  as soon as that terminal closes, without waiting for its next event
  (`eon-k9ocb`, EON-C39).
- On `x86_64-linux`, Venus now ships a Vulkan-only Mesa driver slice (`intel`,
  `intel_hasvk`, `radeon`, `nouveau`, `virtio`, `lvp`, implicit layers, and
  `drirc.d`) plus a standalone `libLLVM.so` instead of all of Mesa, reducing
  the Nix closure of `.#default` by ~659 MiB and `.#eonbase` by ~665 MiB to
  ~481 MiB (`eon-r59ap`).
- `eon pane send --json` replies carry `delivery_uncertain`: `true` when the
  paste, Enter or key that failed may have arrived all the same, so read the
  pane before retrying; `false` otherwise (`eon-jp8kd`, EON-C36).
- Action needed: in scripts that read `eon events --json`, rename these keys.
  Every frame gains `schema_version: 1`. In events, the ID strings `session`,
  `tab`, `pane` and `popup` become `session_id`, `tab_id`, `pane_id` and
  `popup_id` (`session`, `tab`, `pane` and `popup` now always hold objects),
  the tab order `tabs` becomes `tab_ids`, and the busy flag `busy` becomes
  `is_busy`. In snapshots and gaps, `tabs[].session` becomes
  `tabs[].session_id`; there and in `queue` events, queue items
  `{session, tab, ...}` become `{session_id, tab_id, ...}`. A refused stream's
  line gains `"type":"refusal"` beside `error`: test `type`. Handle an `end`
  as the first line, and exit 4 after a snapshot as a lost connection.
- Action needed: in scripts that read window IDs from `--json`, `window` is
  never `null` for the default window: session, keys, reload and event
  replies carry its 32-digit ID. In `eon window ls --json` the default row's
  `id` is that ID, not `"default"`: select it with `.default == true`, and
  match rows to replies by `(id, generation)`. Stop keeps `"default"`.
- `eon events` exits 1, not 4, for `ambiguous-window`, as every other command
  does (`eon-z5sny`, EON-C23).
- When a window starts or ends during a scan, other windows update their
  running-windows summaries (`running` in `eon session --json`) even if
  nothing else changes (`eon-4d3nd`, `eon-do16g`, EON-C23).
- `eon config check` warns about each setting key Eon ignores, such as a typo:
  a line on stderr, or `warnings` (`code` `unknown-key`, `key`, `detail`) with
  `--json`, at an unchanged exit status. `eon config schema --json` carries
  `"schema_version": 1` beside `keys` (`eon-nnu42`, EON-C9, EON-C44).
- A terminal whose Orbit marks its launch record and exits before publishing
  it no longer leaves that one-byte record behind, when Orbit has exited by
  the time the failed start is rolled back and Eon acquires the record's
  lock. Such a record made `eon window stop`, closing the window's last
  terminal and supervisor recovery fail until it was deleted by hand. A start
  whose Orbit exits later, or whose lock Eon cannot acquire, can still leave
  it (`eon-8303b`, EON-C15).
- When repeated GPU loss leaves Eon's window drawing with software rendering,
  the window says so in its status line (also read as an accessibility alert)
  whenever nothing more urgent shows, until you next type or click in a
  terminal, and keeps running (`eon-yp6vg.96`, VEN-C4).
- Action needed: custom popup IDs start with `user-`; rename `[popups.monitor]`
  to `[popups.user-monitor]` and `eon popup show monitor` to `user-monitor`.
  Any other table that names no built-in fails, even when disabled. Up to 16
  custom popups can be enabled, and built-ins keep 16 entries of their own, so
  a later built-in never takes a custom popup's ID or slot; `eon import nova`
  adds the prefix (owner: Lucca, 2026-12-06 breaking-change audit; Rust +40
  prod / +72 test lines, docs +35; `eon-zj0fh`, EON-C10, EON-C37).
- From v0.2.0, each documented interface has a stability tier; stable ones
  change only by addition and go only after a `Deprecated:` release and 60
  days, and `eon -h all` and `eon --skill` say so (`eon-tmw1a`, EON-C37,
  [Stability tiers](docs/DISTRIBUTION.md#stability-tiers)).
- Action needed: every stable `--json` reply is one object with
  `"schema_version": 1`. `eon window stop ... --json` and `eon quit --all
  --json` print `{"schema_version":1,"windows":[...]}` instead of a bare array,
  and `eon session registry --json` prints `{"schema_version":1,
  "registrations":[...]}`; read `.windows` and `.registrations`. Once a command
  recognizes `--json`, invalid arguments and other failures print
  `{"schema_version":1,"error":{"code","detail"}}` on stdout instead of stderr
  text, with the same exit status (`invalid-arguments` exits 2). `eon config
  defaults --json`, `eon config schema --json` and `eon events --json` frames
  keep their shapes, as do `eon update` and `eon tutor` errors (`message`, not
  `detail`) and the per-window `error` results of a bulk Stop (`eon-bilf4`,
  EON-C10).
- Action needed: `eon session`, its `--json` form, every action's `--json`
  reply and `eon events --json` no longer print each pane's and popup's
  `endpoint` Orbit socket path. Address terminals by `pN`, `uN` and
  `terminal-N` with `eon` commands, and other windows with `--window ID`; socket
  paths, wire frames, component argv, `EON_WINDOW_RUNTIME_DIR` and storage
  paths are INTERNAL (`eon-yuyo5`, EON-C10).
- Startup folder-trust and `--add-dir` prompts from Claude Code, Codex, and
  Antigravity now surface as `needs-input` (`permission`) across the sidebar,
  `Alt+Q` inbox, `Alt+G` attention walk, and Linux desktop notices while the
  terminal holds no OSC 7501 record, yielding immediately to any OSC 7501
  status or on the next visible check once dismissed while editors and pagers
  showing the same text stay unaffected (`eon-3872z`, EON-C31).
- `eon agent --help` ends with a status line: `eon agent` and `agent.toml` are
  a Linux preview whose commands, flags, output and keys may change in any
  release, and Boat slot routing is experimental (`eon-nutr6`, EON-C40).
- On Apple Silicon, Eon.app hands off launch to the selected Eon package and
  runs its Venus presenter from inside the app bundle. Launch errors are
  recorded in Eon's state logs under `app-launch.log` (`eon-mac-launch-kz4p.65`).
- Eon's window uses Rune at `156ec07c`, based on the rebase onto upstream
  `d7e116763c93`. The upstream fixes cover glyph atlas uploads and Wayland
  windows losing the GPU while presenting. The maintained fork drops three
  fork-only test harnesses (`eon-yk31b.4.3`, `eon-yp6vg.94`, `eon-yk31b.4.2`).
- Eon's window builds Rune's patched wgpu-hal instead of the crates.io
  release. On Linux, when direct driver loading succeeds, it loads only the
  compositor GPU's Vulkan driver, so a hybrid laptop's discrete GPU is not
  woken for a window drawn on the integrated one. Otherwise it uses normal
  Vulkan discovery, which honors `WGPU_*` and `VK_*` driver overrides. It
  also no longer panics when the GPU is lost while a frame is held. On macOS
  a failed Metal command buffer in a tracked GPU submission counts as GPU
  loss (`eon-yp6vg.95`).
- On Linux Wayland, Venus's clipboard worker gives a stalled data-control
  paste up to 5 s. If data-control is unavailable or the paste times out,
  Venus reports that native clipboard text is unavailable. The worker has
  no window data-device fallback (`eon-yk31b.4.1`).
- On Linux Wayland, the Meta keys report as Meta, and Hyper or Meta on Mod3,
  or on Mod4 where that bit has no Super mapping, no longer count as Super.
  Layouts that keep Alt on Mod1 and Super on Mod4 are unchanged (`eon-yp6vg.94`).
- Action needed: Eon no longer reads pre-beta configuration keys
  (`eon-57jc3.1`, EON-C10, EON-C32, EON-C37). Replace `[bar] show_version`,
  now an unknown setting, with `[bar] widgets`. Move `[workspace]` keys to
  `[session]` and `[popups.workspaces]` keys to `[popups.sessions]`: the old
  `[workspace]` is an unknown setting, and `[popups.workspaces]` fails as an
  unknown popup. Remove `command`, `enabled = false` and `keep_alive = false`
  from `[popups.files]`, and `command` and `keep_alive = false` from
  `[popups.editor]`, which Eon now rejects instead of ignoring; run a custom
  Yazi as its own popup, such as `[popups.user-yazi] command = ["eon-yazi"]`,
  and choose Editor's program with `[editor] command`.
- Migration floor: v0.2.0, the oldest release whose configuration Eon keeps
  reading (EON-C37).
- Removed pre-v0.2.0 command-line shims (`eon-57jc3.2`, EON-C10):
  `eon workspace` and `eon workspaces` fail as ordinary invalid commands
  (exit 2) without naming `eon session`; `eon-venus` rejects
  `--cursor-effect-v1` and `--cursor-trail-color-v1` (use
  `--cursor-trail-color` and `--cursor-trail-duration-v1`, where `0` keeps the
  cursor static); and `eon-orbit serve` requires `--` before its command.
- Removed support for windows of Eon 0.1.20 or older, which predate the
  Reserved Stop. Their Stop is now `stop-failed`; quit them from inside the
  window. Full-Eon lifetimes without a committed `identity` record (Eon 0.1.27
  or older) are no longer selected, attached, routed through their `eon` link,
  recovered or listed as `current`. One of another EONW stops only through
  `eon window stop ID`: `eon window stop default`, `previous` and `all`,
  `eon quit` and `eon quit --all` report it `stop-unavailable` and name that
  command (EON-C11, EON-C23, `eon-57jc3.3`).
- `eon tutor` marks a presented lesson read only after its output is delivered,
  so a closed pipe or failed write adds no read mark for the lesson being
  presented (EON-C10, `eon-t3kkz`).
- Eon now omits five-hour (and other non-weekly) Claude readings returned under
  a model-scoped weekly ID (`eon-lc2m3`, EON-C27).
- Files directory previews no longer get stuck on `Loading...` when a startup
  refresh interrupts the preview (`eon-r8rn8`).
- `eon agent launch --pane` (fleet/experimental, Eon host only, hidden from
  user `--help`; EON-C40 clauses 5 and 9, `eon-4q2ww`) launches interactive
  builder, reviewer, and lead agents directly into an unfocused pane in the
  project's non-pending tab (or a single-pane unfocused project tab with zero
  stray shell pane), pre-checking admission and quota guards before creating a
  pane, pinning `--name` (`<= 24` chars) and optional `--bead` tag, closing
  and confirming gone any pane whose inner admission holds or refuses,
  polling for `working` attention within `[pane].check_seconds` (2–3600,
  default 90; optional `[pane].wrapper`), and registering `--bead` launches
  with the request inbox. Older `eon agent`/`rota` builds reject `[pane]`, so
  stage with `EON_CONFIG_HOME` or upgrade shared readers before adding it.
- Idle Rune windows stop drawing frames for unchanged workspace refreshes
  (`eon-l213x`).
- On macOS, a Dock or application-menu Quit follows the Eon window's close
  policy, including confirmation while a command runs. A Dock click or
  LaunchServices reopen raises the existing window according to its state
  (VEN-C8, `eon-mac-launch-kz4p.59`).
- On macOS, Venus now identifies an Orbit that turns it away while another
  client negotiates and handles its `Busy` as on Linux (a workspace pane
  retries) instead of ending the terminal as an unverifiable peer: Orbit holds
  that connection after `Busy` until the client hangs up, within its finish
  bound (`eon-led23`).
- Non-live generations (`incompatible`, `unreachable`, `corrupt`, and `dead`)
  no longer report zero terminals: `eonbase generations` prints `terminals=?`,
  `eon window ls` prints `-`, JSON outputs (`eonbase generations --json`,
  `eon window ls --json`, and `eon report`) emit `null` for `terminals`,
  `terminal_inventory`, and `busy` instead of empty or previously held values,
  and human-mode Stop for a stoppable generation with unknown terminals always
  prompts instead of claiming `0 live terminals` (EON-C11, EON-C23,
  `eon-wfh4z`, `eon-lfegt`).
- Selection copy and history reads no longer carry unwritten cells as phantom
  leading spaces across a hard line break or scroll-region shift onto a
  wrap-continuation row, matching selection highlight (ORB-C9, `eon-fnee5`).
- `eon edit` reuse now runs its editor RPC off the supervisor loop thread (serialized per editor), so a Neovim modal prompt no longer stalls unrelated window actions while still reporting its own timeout (`eon-gmk3d`).
- Activating an Attention Inbox row waits for Runtime's jump result before
  moving terminal focus, blocking early keys and IME input, clearing focus
  outlines and accessibility focus during the wait, and keeping prior keyboard
  focus on rejection (`eon-gymjh`).
- A sidebar or Inbox jump whose reply Venus loses to a workspace event-queue
  overflow ends as a rejection, so terminal keys and IME no longer stay blocked
  until a manual focus change (`eon-xhbw5`).
- Slow readers of large control replies drain asynchronously on the supervisor
  loop without stalling other clients. While a client has 16 unsent replies or
  16 MiB queued, or the supervisor holds 64 unsent replies or 64 MiB across all
  clients, new requests from that client are refused before dispatch with
  `supervisor-unavailable` (exit 4) with no effect; the Reserved Stop is always
  served under overload, and a request is never refused after a mutating action
  is applied. A client that reads too slowly past the reply deadline gets
  `supervisor-unavailable` (exit 4) with the detail `reply timed out`
  (`eon-pl20e`, EON-C11).
- Orbit keeps scroll preview answers through ordinary output and protects a
  retried answer after queue pressure. Venus keeps scrolling when an older
  preview request is superseded (`eon-preview-answer-survives-frames-u979`).
- Transient control-socket accept errors (`ECONNABORTED`, `EMFILE`, `ENFILE`,
  `ENOBUFS`, `ENOMEM`) no longer end supervision or close the Eon window:
  disconnected clients are ignored, and resource exhaustion is logged once and
  retried after one idle wait (`eon-vuxfn`).
- `eon agent` gains fleet/experimental model-catalog selection (`catalog`,
  default unset, read only with `--model`), hidden `launch` flags
  (`--model`/`--effort`/`--brief`/`--cwd`), `{model}`/`{effort}` template
  enforcement in `launch` and `run`, and `builder`/`reviewer` role aliases
  (EON-C40 clause 10, `eon-9kowd`). Older `eon agent`/`rota` builds reject
  `catalog`, so upgrade shared readers before setting it.
- A Zoxide visit that hangs is stopped after 10 seconds and logged, so in-place
  `eon update` no longer keeps refusing (`eon-t9tgw`).
- Orbit shutdown containment and management Stop report wait and non-benign
  signal errors as bounded non-success without writing a false explicit-stop
  tombstone, while treating unsignalable (`EPERM`) distinct foreground groups
  like surviving foreground jobs (ORB-C12, `eon-wdknp`).
- A slow Orbit exit no longer stalls window actions and `eon` CLI requests for
  up to 5 s while the supervisor reaps it; pending terminal teardown resumes
  non-blockingly across supervisor turns and still completes cleanup or logs a
  reconciliation failure once the 5 s timeout elapses (`eon-n99iz`).
- Venus pins the connected Orbit peer's process identity (PID and start time) on
  the first accepted handshake and refuses a replacement listener or unreadable
  peer identity at the same socket pathname during Retry without sending
  `Hello`, cancelling retry and keeping the last coherent scene (`eon-8k2gm`).
- Fresh launches without terminal presentation overrides (such as empty
  `[terminal] font_fallbacks`, and Anima off in full Eon) now wait for Eon
  Desktop to admit initial geometry before starting the first terminal, command,
  or Files pair, and start nothing if admission fails (`eon-wta9f`, EON-C19).
- Detaching a window at pane-ID capacity while it has a pending Files tab keeps
  the supervisor, live terminals, and refused pending tab alive so the window
  remains attachable; workspace errors while reaping a terminal exit are logged
  instead of ending the supervisor (`eon-u7ycv`).
- Update the packaged Yazi pin to upstream `main` commit `80a63dd5` (after
  `v26.9.1`, Cargo version `26.9.1`) with no local Yazi patches, fixing Files
  restoration after Quick search under load, refusing `Alt+Enter` in virtual
  directories such as Trash (`Not a folder on disk`), and keeping Files
  `Ctrl+S` (`escape --view`), `<S-Tab>` spot, and `<Esc>` exit working.
  Standalone `eon-yazi` runs upstream unpatched, so user configs meet
  upstream's breaking changes (see
  [Yazi's changelog](https://github.com/sxyazi/yazi/blob/80a63dd5dda6cf69170129dc92aff8f5b2b6401a/CHANGELOG.md))
  (`eon-wprfa`).
- **Restart required for open Files popups after updating:** an older 26.5.6
  Yazi process left running holds the shared Yazi DDS socket, so `eon reveal`,
  Files directory moves, and `Alt+Z` Quick search fail across mixed
  26.5.6/26.9.1 windows until pre-upgrade windows exit; quit running
  pre-upgrade windows (including detached ones with
  `eon window stop previous`) and start fresh windows from the updated install
  (`eon-wprfa`; per-supervisor DDS isolation is tracked in `eon-yody0`).
- The Agents sidebar updates its row highlight as the pointer enters, moves
  between rows, or leaves them (`eon-uydra`).
- If macOS destroys a Rune window without a close request, Venus exits and its
  terminals stay available to reattach (`eon-di43z`).
- `eon -h` lists common commands. `eon -h all` shows the full
  index and shared targeting and exit guidance. Append `-h` to a command
  for its options and rules (`eon-11iaw`).
- Callerless `eon quit` leaves eonbase terminals running on a shared runtime
  root. If it cannot establish a peer's product, it refuses and shows the
  command that stops that window or explains why it cannot stop it
  (`eon-1yjwc`, EON-C11).
- On Wayland, Venus stays responsive while native paste waits for clipboard
  text. It shows a refusal during reattach and drops pending text when the
  target changes (`eon-k6p3g`).
- Eon ships Orbit and Venus as `eon-orbit` and `eon-venus`. Standalone
  Orbit and Venus use `$XDG_RUNTIME_DIR/eon-orbit/orbit.sock` with an absolute
  runtime directory, or `/tmp/eon-orbit-UID/orbit.sock` otherwise
  (`eon-e3zjn`).
- The Linux installer rejects `eon versions` output that ends or reaches 1,024
  bytes without a newline, keeping the prior selection (`eon-update-button-f10d1.8`).
- Document when `eon report` shows XDG base directories as `~` paths and
  when it redacts them. The CLI contract covers the missing `created` field
  for Editor-popup `edit`, the confirmed session-close recheck, and the 8 MiB
  text limit for `History` replies (EON-C1, EON-C10, `eon-grp8v`).
- Document NVIDIA cooldowns per `XDG_RUNTIME_DIR` and exit-4 `missing-supervisor`
  when an outside caller's supervisor is absent (EON-C32, EON-C35, `eon-28737`).
- The Agents sidebar heading and row text use the light palette on light
  terminal cards and adapt to the painted background (`eon-l4zfc`).
- On macOS, `eon update`'s `[y/N]` question waits for the answer instead of
  keeping a CPU core busy (`eon-n7gc3`).
- Eon's private state files and locks are opened without following links or
  waiting on a FIFO and must be the user's own regular files in mode 0600: a
  stored quota reading that is a link, another user's or in any other mode is
  ignored until the next reading replaces it, while such a shared schedule is
  left in place and the window keeps its in-memory schedule; a supervisor
  lifecycle lock in any other mode is refused instead of re-moded. `eon agent`
  refuses a lockfile, including `slot ls`'s queue lock, that is a link, a FIFO
  or another user's. `eon update`'s prefix and profile locks share one code
  path (`eon-57t2p.11`).
- An empty or relative `XDG_RUNTIME_DIR` no longer puts Orbit's default socket
  in the current directory: `yazelix-orbit serve` and standalone Venus both use
  `/tmp/yazelix-orbit-UID`, as when it is unset. Likewise `eon agent` ignores
  an empty or relative `XDG_CONFIG_HOME` and uses `~/.config/rota/config.toml`
  (`eon-57t2p.14`).
- Short helper commands end when the command exits, even when a background
  process it started still holds its output, and that process is stopped:
  `eon update`'s nix and curl calls, `eon doctor`'s checks, the quota readers,
  Venus's GPU reading, Boat's control calls and `eon agent`'s checks and
  guards. Output past a fixed limit is an error instead of growing without
  bound or being cut off silently (`eon update`: 17 MiB; Boat: 1 MiB)
  (`eon-57t2p.4`).
- On macOS, Rune's earlier preview launch fix addressed windows that appear
  before becoming active. That preview's first frame could arrive about 0.1 s
  later when the process lacked LaunchServices' initial app role (`eon-octk1`).
  The current Rune pin uses upstream AppKit launch ordering.
- Rune renders the Window menu and close and quit confirmations. Quitting
  another window requires a fresh Enter after the prompt appears.
- Copied selections keep a combining mark, such as a decomposed accent, that
  sits on a trailing space, and no longer end in a stray line feed after a row
  of spaces (`eon-0nn1p.14`).
- The popup card title and the empty Agents sidebar hint adapt to light and
  dark terminal backgrounds, and a column whose terminal colour is not yet
  known under a popup uses the same dark fallback as everywhere else
  (`eon-zcvbh`, `eon-57t2p.10`).
- `eon agent slot ls` unions eight `/proc/locks` reads to avoid dropping live
  slot holders and waiters when concurrent lock churn shifts `/proc/locks`
  across page boundaries (`eon-3vomn`).
- Eon workspace commands, `eon window attach`, `eon window stop`,
  `eon window reload` and in-terminal `eon quit` use a short inspection
  deadline for each window during selection, so a frozen unrelated window
  cannot hold up selection or Quit for the full control timeout (`eon-7mu23`,
  `eon-dkee0`, `eon-q3xvw`).
- `eon run -- COMMAND` stays bound to the window's first tab even when a later
  tab picks its directory first. Closing the first tab before it starts
  cancels the command and the window exits 0. If a startup attempt may have
  run the command, a later start in that tab opens the normal shell
  (`eon-quick-search-parity-23y9.8`).
- When Rune supplies a replacement GPU device, Venus rebuilds the renderer
  and resynchronizes terminal images in the same window while Orbit keeps
  running (`eon-yp6vg.74`). The earlier Wayland receipt also observes
  recovery from a loss during presentation (`eon-yp6vg.83`).
- The Rune-hosted client has a screen-reader gap. Terminal text, caret and
  selection are unavailable. Chrome names and actions, link Open/Copy actions
  and bounded failure notices remain in the beta reader scope. Native reader
  qualification is pending on the exact candidate. Terminal reading is
  planned in our Rune fork after v0.2.0.
- Snapshot-based workspace shortcuts work during redraw. `Ctrl+Alt+M`,
  `Ctrl+Alt+H/L` and a fresh Sessions invocation need presented geometry.
  Final-close and Quit require a fresh Enter after their first frame (`eon-mpnuk`).
- After Esc closes a popup, the next popup shortcut works on the first press
  (`eon-tsrto`).
- `eon session registry set-aside` moves an invalid session registry aside,
  unchanged, so new sessions and windows start again with a fresh registry;
  registry failures now name the damaged file and this command, and a file
  from a later Eon build says so (`eon-bq146`, EON-C38, EON-C10).
- `eon window stop` no longer fails when a terminal ends on its own during the
  Stop (`eon-wx1uc`).
- The Agents sidebar heading adapts to light and dark terminal backgrounds
  (`eon-h69sg`).
- Orbit publishes its presentation socket once it is listening. Standalone
  presentation socket names beginning with `~` are reserved (`eon-fsxwy`).
- A fast second Alt+Z no longer hides a quick search that is still starting,
  or dismisses a pending tab, and shortcuts no longer wait up to 25 ms for
  the window's idle turn (`eon-quick-search-parity-23y9.11`).
- Hiding a Files pair whose quick search is still starting keeps the starting
  request until its fzf listens, fails or exits. A quick Alt+Z reuses it, and
  a quick Alt+Shift+Y shows Files after the delayed quick search leaves,
  without a duplicate search (`eon-quick-search-parity-23y9.10`).
- A multi-line selection highlights only the text it copies, with one cell
  after each line break it crosses, instead of lighting up the empty rest of
  short rows (`eon-jur9p`).
- Pressing the Sessions shortcut twice confirms the picker even when the
  second key arrives before the opening reply or its first redraw
  (`eon-qx62f`).
- Orbit rejects incomplete launch options before starting a terminal, even
  when another launch flag follows the missing value (`eon-k77x4`).
- When a fresh window's first tab cannot start its Files popup, so it opens a
  pane at the launch directory instead of quick search, the supervisor log
  now says why (`eon-w6gsx`).
- `eon update`, `eon report` and `eon tutor` no longer wait past a helper
  command's time limit when the helper exits but a process it started still
  holds its output. At the limit, Eon stops the processes left in the
  helper's process group and reports the time limit; a process that left
  that group is not signalled (`eon-ifnv0`).
- Editor popup reuse makes a final connect attempt after waiting and, on Linux,
  retries a transiently full listener accept queue within its 100 ms connect
  window (matching macOS) (`eon-5wu6m`).
- When the last pane ends, Eon closes the tab if its popups are idle or shows
  the most recently shown busy popup. A validated caller can close a named
  last pane under a keep-alive popup. Quit, close prompts, and session JSON
  omit idle Agent popups from their busy lists (`eon-puvjb`).
- Claude quota keeps updating when CodexBar reports a Sonnet or Opus weekly
  lane, and a model-only weekly lane is no longer shown as the all-models
  Claude week (`eon-kgmlz`, EON-C27).
- On macOS, Orbit keeps a live terminal's socket when its connection queue is
  full, so a second start beside it fails with "server already listening"
  instead of removing the socket. On Linux that start no longer waits for the
  live Orbit to accept (`eon-260mh.18`).
- A busy or starting Eon supervisor is reported unreachable, not dead or
  corrupt, and a launch retries it for a bounded time (`eon-260mh.19`).
- Venus pane labels adapt to light and dark terminal backgrounds set with
  OSC 11 (`eon-4vtmu`).
- The Agents sidebar keeps the tab's terminal background when its leftmost
  pane closes behind a popup (`eon-r9vnp`).
- The Agents sidebar uses the default terminal background on pending tabs,
  behind a popup on a tab Venus has not yet drawn, and before a newly opened
  leftmost pane's first frame (`eon-wbp1r`).
- Venus stops sending typing, input-method commits and keyboard paste to
  Orbit after GPU device loss. To keep an Eon workspace's terminals running,
  turn off input lock if active, then detach with Alt+Shift+D
  (Option+Shift+D on macOS) before reopening. For standalone Venus,
  close and reopen the window (`eon-jahn6`, VEN-C4).
- When Eon retries an Orbit attachment, the notice explains that an earlier
  client may still hold the terminal or the window may be waiting for admission
  (`eon-dlvwy`).
- The Eon Bar session label is read-only and shows the Sessions shortcut on
  hover. Click the shown tab to return to its panes from a popup. Transient
  popups close, keep-alive popups keep running hidden, and a pending tab
  keeps its chooser (`eon-u788h`, EON-C10, EON-C33).
- `eon import nova` brings Nova settings into Eon: the shell, Atuin, the
  editor, the welcome animation, the agent command, popup keys, bar widgets and
  custom popups. With no Eon `config.toml` it writes one that loads without
  errors or warnings; otherwise, or with `--dry-run`, it prints the TOML to
  paste and changes nothing. It lists each setting it leaves out with a reason,
  names Nova's native files without touching them, and never changes Nova's
  files. `--json` returns the same as data (`eon-rxdur`, EON-C9).
- Pasting into a pane scrolled back into its history returns it to live
  output, as typing does, so the pasted text lands in view (`eon-41sxd`,
  ORB-C8).
- `eon pane close` gives ordinary pane closes more time to confirm termination
  under load, reducing false `pane-close-failed` errors (`eon-7nor8`).
- Google quota chips keep working when agy updates. Eon reads Google quota
  from any agy version whose `/usage` report passes its checks, and keeps the
  last good reading when a report does not. `eon doctor` names the agy
  version it finds instead of warning that a version is unsupported
  (`eon-n588l`, EON-C1, EON-C27).
- Alt+Shift+Y opens Files at the tab's current directory each time it shows
  a hidden Files. The same Yazi moves in place, so its tabs and history stay
  and H goes back to where you were. Alt+Shift+Y from quick search keeps
  Files where it is (`eon-dm8m6`, EON-C10).
- Rune is Venus's sole native host. `eon window new --rune-preview` and the
  "Eon (Rune preview)" desktop entry retire without aliases.
  `eon session --json` reports `"client": "shipping"` for the default presenter
  (`eon-yp6vg.54`, `eon-yp6vg.7.4`, `eon-yp6vg.71`, `eon-yp6vg.55`).
- Touchpad scrolling interpolates between Orbit's whole-row updates
  (`eon-yp6vg.69`).
- The Rune host displays split workspace columns and popups, including the
  Window menu and confirmation dialogs. Pane titles, Zoom and Close buttons,
  Stack controls, popup and Agents Hide buttons, and the scrollback pill
  admit pointer, keyboard and accessibility input after they draw
  (`eon-yp6vg.9`, `eon-yp6vg.12`).
- Rune uses upstream window-close handling (`eon-yp6vg.67`). On macOS,
  `eon window attach` requests informational attention for an open unfocused
  window without taking focus (`eon-yp6vg.78`).
- Earlier Rune preview builds used the rebase onto upstream `59471bc8e`
  (`eon-yp6vg.73`).
- On Linux, a starting Eon window no longer takes a display the compositor
  removed as its own when it admits its first scale, and entering or leaving
  a display wakes it without waiting for another event (`eon-yp6vg.73`).
- The Rune host draws the configured Venus cursor tail and lets the window
  rest once the tail settles (`eon-qofz0`).
- The Agents sidebar shows a pane's tag (`eon pane rename PANE NAME --tag TAG`)
  at the end of its row's second line, such as `1h · p25 · eon-igae.25`. On a
  narrow sidebar only the tag shortens, with `…`, and screen readers hear the
  whole tag (`eon-wih11`).
- `eon pane send TARGET --key KEY` presses named keys such as `shift+left`,
  `escape`, `ctrl+c`, `down` and `enter`, up to 64 in order, so an agent can
  answer TUI menus and questions that pasted text cannot. Orbit encodes each
  key for the program's keyboard mode, with the same typing refusal,
  `--force`, `focused` and `terminal_access` rules as text; JSON adds
  `keys`. A send whose reply was lost after the request went out says its
  delivery is uncertain (`eon-pane-send-key-vlgu0`, EON-C36). This bumps
  EONW v50 to v51 and Orbit management v9 to v10: after updating Eon,
  restart each running Eon window to activate EONW v51; until then that
  window's own build refuses `--key` with a usage error. Live update
  refuses a window whose terminals still run management v9 and asks you to
  move it to a new window by hand once.
- `slots.boat.allow_shapes` accepts `eon-darwin-clippy`, so
  `nix develop -c eon-darwin-clippy` (bare or with `-p NAME`) can run on Boat.
  Older Eon builds reject the value; update them before listing it
  (`eon-03uy8`).
- Stopping a window no longer fails when one of its terminals exits at the
  same moment (`eon-bt1g8`).
- Eligible Eon gates can run on Boat through bounded `timeout` and
  allowlisted `env` prefixes. Single-package `eon-test -p` runs stay local
  (`eon-o2k52`).
- Boat retries an unsubmitted VM create once after a local launch failure.
  It rechecks inventory for a delayed VM and retains the original create
  failure in its diagnostics. If Boat finds the VM and cannot confirm
  deletion, the run exits 125 (`eon-zd5ji`).
- Boat builds on the standard paid plan count verified prepaid pack time
  toward the compute budget. The reserve and start limits still apply, and
  pay-as-you-go and invoice overage remain refused (`eon-r8hjf`, EON-C43).
- Clicking tabs, pane titles and workspace buttons keeps keyboard focus on the
  terminal. F6 and assistive-technology focus requests can focus workspace
  controls (`eon-6xybm`).
- Terminals run on the Ghostty vt-1.0.2 core: prompts and scrollback stay
  correct across width changes, inserted and deleted lines keep soft wraps,
  a chunked Kitty image keeps the image it replaces until it finishes, and
  skin-tone emoji take their correct width (`eon-zw2qz`).

## v0.1.29 (2026-11-24)

### Upgrading from v0.1.28

For channel-tracking Nix profiles, run `nix profile upgrade --refresh eon`
(pinned tag installs follow the upgrade steps in `docs/USAGE.md`). Then:

- Quit running v0.1.28 windows from inside them (`Alt+Shift+Q` or `eon quit`)
  and open a fresh window from the upgraded launcher or an outside shell.
  Windows started before the upgrade keep running their old v0.1.28 Venus,
  supervisor and Orbit processes until quit, and reloading an old window keeps
  its old build across the EONW mismatch. This release ships EONW v50 and
  ORBS v15, so all v0.1.29 fixes and features (including the `eon-04qsk`
  Wayland input-method freeze fix, popup colours, drag selection toward live
  output, launch-supplied Orbit default colours, `eon lock`, `[keys] release`
  and `eon files reveal`) require a fresh window. Quitting stops that window's
  terminals, so save your work first.
- If an enabled popup binds `Alt+Shift+I` (`Option+Shift+I` on macOS),
  configuration validation fails until you change or unbind that popup's
  shortcut or remap `[keys] input_lock`. The default toggle also claims
  `Alt+Shift+I` from terminal applications (`eon-ici95.2`).
- An `eon.sock` client now has 250 ms from accept to send its complete request
  before receiving `malformed-action` (`eon-t3fyd.9.2`).
- Update any `slots.local_runner` script from `EON_SLOT_*` to
  `ROTA_SLOT_QUEUED_NS`, `ROTA_SLOT_CLASS`, `ROTA_SLOT_RUN_KEY` and
  `ROTA_SLOT_DELEGATE`. The old `EON_SLOT_*` environment variables are gone
  (`eon-eon-agent-lr8sx.40.4`).
- Remove `limits.ROLE.allow_missing` from `agent.toml` and use
  `[backends.quota] absent_windows` in its place; configurations with
  `allow_missing` fail to load. Update scripts that read `eon agent status
  --json`, because the per-backend `warnings` array is removed (`eon-0nn1p.27`).
- Remove `slots.boat.snapshot` from `agent.toml` (leftover settings warn and
  do nothing). Remote Boat runs now require the pinned image
  `eon-builds-nix-2-34-7-large-klt8h-v1`, `eon-builds` environment version 2
  and `slots.boat.large_max_memory_gib` of at least 8; other environments fall
  back to local execution (`eon-klt8h.1`). Multi-lease Boat callers should
  update `slot ls --json` readers for per-lease fields (`eon-bbqpk`), and
  standalone `rota` `slot ls --json` drops `boat_lease_held`,
  `boat_lease_pid`, `boat` and `boat_error` (`eon-eon-agent-lr8sx.40.5`).
- Upgrade every binary reading a shared `agent.toml` before adding
  `wait_retry_seconds`, `slots.boat.max_parallel_leases`, backend-level
  `add_dir`, or the new `[projects.NAME]` profile fields (`max`,
  `roles.ROLE.max`, `backends.BACKEND.max`, `guard`, `overlay`), because older
  builds reject those keys. Two project entries pointing to the same
  repository now make implicit `launch` or `run` exit 2 and require
  `--project`. Stricter command-template validation also refuses `{prompt}`
  inside another argument, `{dir}` outside `add_dir`, and any placeholder as
  the program, so configs that v0.1.28 accepted will fail to load
  (`eon-eon-agent-lr8sx.39.3`, `eon-eon-agent-lr8sx.39.4`, `eon-bbqpk`).
- Update scripts that wrap `eon agent`: `eon agent run` emits started and
  finished JSONL lines on stdout even without `--json` (replacing the `pick:`,
  `session:`, `pid:`, `log:` and `report:` text lines;
  `eon-eon-agent-lr8sx.39.5`), admission holds exit 75 (was 3), refusals
  waiting cannot change exit 69 (was 2 or 3; `eon-eon-agent-lr8sx.39.4`), and
  a failed final write with unknown cleanup preserves exit 125.
- Panes and popups no longer inherit `NVIM` or `NVIM_LISTEN_ADDRESS` when Eon
  starts inside a Neovim terminal. Tools such as `nvr` or lazygit's
  `nvim-remote` that targeted an outer Neovim server from an Eon pane no
  longer find it (`eon-260mh.2.3`).

### Known limits

- This release installs and updates through Nix. The Nix-free Linux archive
  and installer are prepared for v0.2.0, the planned first beta; no GitHub
  release carries them yet.
- While a new terminal waits to become ready, other clients' changes, such as
  a rename, focus or close from another pane or from the window, wait for it,
  up to about 15 s. A start that never becomes ready fails at about 15 s
  (v0.1.16: about 5 s) (`eon-6522z`).
- The Wayland input-method freeze fix (`eon-04qsk`) was reproduced and proved
  on local Wayland feedback fixtures and native replay (Tier 2 confirmed zero
  frame regressions on headless Sway), while causality on a live Hyprland
  setup remains unconfirmed.

### Changes

- Stops Venus from spinning one CPU core at 100% and freezing under an active
  Wayland input method such as `fcitx5` (worst while an agent streams output):
  Venus skips full view refreshes for unchanged input-method updates, keeps
  IME disabled while a dialog owns input, coalesces Wayland caret updates to
  at most one per presented frame, resends the caret after text input
  re-enters, and avoids unnecessary layout rebuilds (`eon-04qsk`;
  real-Hyprland causality remains unconfirmed).
- Opening Editor or another popup preserves the colour of the Agents sidebar
  and the workspace around the popup (`eon-cn6v3`).
- Use `Alt+Shift+I` (`Option+Shift+I` on macOS) or `eon lock` to pass Eon
  shortcuts through to the focused terminal. The Eon Bar shows **LOCKED**.
  Toggle again or run `eon unlock` to restore shortcuts. Remap the toggle with
  `[keys] input_lock`. Inspect the live state in `eon session --json` and the
  accepted toggle in `eon keys --json` (EONW v49, `eon-ici95.2`).
- Use `[keys] release` in `config.toml` to pass any of `Alt+M`, `Alt+W`,
  `Alt+Q` and `Alt+G` to the focused terminal. Shortcuts and `eon keys`
  reflect the release set of the running window. The setting takes effect at
  the next supervisor start (EONW v48, `eon-ici95.1`).
- Use `eon files reveal PATH` to enter a directory or reveal a file in the
  tab's Files popup. The Helix recipe binds `Alt+R` to reveal the current
  buffer (EONW v50, `eon-b3i7g`).
- Hold a drag selection at or below a pane's bottom row while scrolled back
  to keep selecting toward live output (ORBS v15, `eon-fojjj`).
- On Wayland, stopping one touchpad scroll axis no longer starts momentum
  while the other axis is still active, and motion followed by a stop in the
  same frame no longer triggers a spurious fling (`eon-yp6vg.65`).
- Agents sidebar and attention inbox rows reserve a shared square icon slot so
  row text aligns across all rows, including `status unavailable` and popup
  rows. Antigravity (`app=antigravity`) rows show Google Antigravity's
  official full-colour icon unaltered beside `Antigravity` (unless a pane pin
  or record title replaces it), without dimming on stale rows, while the
  Google Eon Bar quota chip keeps its Gemini spark. Unknown OSC 7501 `app`
  values render an uppercased alphanumeric monogram on a contrast-adapted
  neutral rounded tile, and punctuation-only or missing `app` values render
  the generic agent glyph (`eon-sidebar-app-icons-y99b7.2`,
  `eon-sidebar-app-icons-y99b7.13`).
- Quota pace chips in the Eon Bar (Codex, Claude and Google) wait for minimum
  window history (`min(duration / 10, 4h)` elapsed: 30m for 5h, 4h for 7d,
  and at least 5% used) before showing a pace verdict or warning colour, and
  drop prior usage to re-anchor when a provider shifts a window's reset time
  materially before expiry. Each running window tracks those anchors in memory
  across transient reading blips until the window expires; windows opened
  after a move do not see the prior reset (supervisor-side persistence is
  tracked in `eon-9mzm5`). Exhausted fresh windows remain judged (`eon-gz0vi`,
  `eon-h1vpr`).
- The first startup directory picker points to `eon tutor` once per Eon user
  state directory (`eon-orp67.4`), and `.#bench` adds `eon-bench journey
  --case tutor` to verify tutor layout fit (`eon-orp67.2`).
- Eon supplies its terminal default white foreground and black background to
  Orbit at launch, so OSC 10/11 query and change the current colours and
  OSC 110/111 restore the launch values (`eon-jjix`, ORB-C2).
- Fresh Eon supervisors isolate inherited file descriptors on Linux and macOS.
  On Linux, only the initial Venus process receives a caller's Wayland socket
  (`eon-8s1jj`, EON-C9, EON-C11).
- An `eon.sock` client has 250 ms from accept to send its full request; slower
  clients receive `malformed-action` and the action does not run
  (`eon-t3fyd.9.2`, EON-C11).
- On macOS, Eon keeps a live window's control socket (`eon-t3fyd.17`) and
  Editor popup listener socket and owner marker (`eon-260mh.17`) when their
  connection queues are full, and retries scratch directory name collisions in
  the macOS launcher (`eon-wimo0`). On macOS and Linux, `eon edit` and Files
  reuse retry a refusal during the Editor's startup between bind and listen
  within the 100 ms connect deadline.
- Eon's contract states, and tests verify, that the Editor popup listener, the
  workspace socket and every terminal socket stay inside the window's runtime
  root, independent windows included. The security guidance names that root
  for sandbox deny rules, including its resolved spelling for Seatbelt on
  macOS (such as `/private/tmp/eon-UID`) (`eon-260mh.2.3`).
- `eon agent launch` and `eon agent run` support `--wait DURATION` (up to
  24h), retrying held admissions every `wait_retry_seconds` (default 60) with
  fresh `agent.toml` and quota reads (`eon-eon-agent-lr8sx.39.4`). A hold
  exits 75 and a refusal waiting cannot change exits 69, including in the
  Agent popup.
- `eon agent run` emits started and finished JSON receipts on stdout for
  headless builders and reviewers, naming the run, private log and report
  paths, outcome and exit code. `run --json` and `launch --json` report final
  admission holds and refusals as JSON (`eon-eon-agent-lr8sx.39.5`).
- `eon agent launch` and `run` follow `[projects.NAME]` profiles with total
  (`max`), role (`roles.ROLE.max`) and backend (`backends.BACKEND.max`) live
  caps, role `guard` commands and per-executable `overlay` arguments inserted
  at `{overlay}` (`eon-eon-agent-lr8sx.39.3`). A reached total cap, role cap
  or failing guard holds (exit 75) before reading quota; a reached backend cap
  skips that backend so another candidate can still admit. Leads and the Agent
  popup stay uncapped. Launch commands gain `{name}`, `{add_dirs}` (via
  backend `add_dir`), `{overlay}` and `{cwd}` inside any argument, while
  refusing `{prompt}` inside another argument, `{dir}` outside `add_dir`, and
  any placeholder as the program.
- `eon agent slot` supports up to three concurrent Boat VM leases through
  `slots.boat.max_parallel_leases`, defaulting to 1 (`eon-bbqpk`, EON-C43).
- `eon agent slot run` starts each Boat run fresh from the pinned qualified
  large image `eon-builds-nix-2-34-7-large-klt8h-v1` (requiring `eon-builds`
  environment version 2 and `slots.boat.large_max_memory_gib >= 8`) and
  deletes the VM after each run (`eon-klt8h.1`).
- A Boat run under `eon agent slot run` survives a dropped `boat exec
  --attach` stream by re-attaching while status remains active, records events
  in a private `boat.log`, gives stop, final usage and delete separate
  budgets, preserves `duration_seconds` across reconciliation, and ends
  leftover-VM reconciliation immediately on a signal (`eon-lnfc7`).
- Standalone `rota` warns that `[slots.boat]` and `slots.local_runner` need
  `eon agent`, runs every slot command locally, and omits `boat_lease_held`,
  `boat_lease_pid`, `boat` and `boat_error` from `slot ls --json`
  (`eon-eon-agent-lr8sx.40.5`).
- `eon agent` and `rota` refuse `limits.ROLE.allow_missing` and drop the
  per-backend `warnings` array from `status --json` (`eon-0nn1p.27`).

## v0.1.28 (2026-11-20)

### Upgrading from v0.1.16

Before upgrading, if you detached the window that bare `eon` opens, reopen it
with `eon attach`, so that you can quit it from inside after the upgrade.
Then, after `nix profile upgrade --refresh eon`:

- Quit each v0.1.16 window from inside it, with Alt+Shift+Q or `eon quit` in
  one of its terminals, then run `eon` for a fresh window. Quitting stops that
  window's terminals and what runs in them, so save your work first. This
  `eon` cannot stop a v0.1.16 window from outside: `eon window ls` shows its
  Stop as unavailable, and `eon window stop` and `eon quit --all` fail on it
  with `stop-unavailable`. It also cannot reopen a detached v0.1.16 `default`
  window: `eon window attach` runs v0.1.16's `eon` in a form v0.1.16 rejects.
  To reopen one, run the `executable` that `eon window ls --json` lists for it
  as `EXECUTABLE attach`; if that file is gone, run `nix profile rollback`,
  reopen the window with `eon attach` and quit it, then upgrade again. Until you quit it, the old window keeps
  running as v0.1.16, and commands added since, such as `eon session`,
  `eon events`, `eon pane history` and `eon window reload`, do not work on
  it. Its terminals also keep their old Orbit hosts, so features such as
  OSC 10/11 colours need terminals from a fresh window.
- Rename two tables in `config.toml`: `[workspace]` is now `[session]`, and
  `[popups.workspaces]` is now `[popups.sessions]`. Eon ignores an old table,
  with one warning naming its replacement, so until you rename them their
  settings (`number_keys`, `warning_close_last_tab`, `animate_working_badge`,
  and the Sessions popup's `keybinding`, `label`, `command`, `enabled` and
  `keep_alive`) fall back to their defaults (`eon-30skm`).
- Change scripts and agents that call removed commands. `eon attach`,
  `eon stop`, `--generation`, `eon windows`, `eon generations`,
  `eon config-path` and `eon config-dir` fail as invalid commands (exit 2):
  use `eon window attach [ID]`, `eon window stop ID|previous|all`,
  `--window ID`, `eon window ls`, `eon config path` and `eon config dir`.
  `eon workspace` and `eon workspaces` fail the same way and name their
  replacements, `eon session` and `eon session ls`. `eon tab create
  --directory DIRECTORY` is now `eon tab create --dir DIR`
  (`eon-7cf0y.22`, `eon-30skm`, `eon-fv1j0`).
- Change anything that reads `--json` output or error codes. The `workspace`
  key is `session`, `eon session ls --json` lists `sessions`, and a pane or
  popup names its terminal in `terminal` instead of `session`. Busy
  terminals, attention queue entries and the target of `pane read` and
  `pane send` name their `session` instead of `workspace`, and a Stop result
  and `eonbase generations --json` list `terminals` instead of `sessions`.
  Session IDs are `s1`, `s2`, ... instead of `w1`, `w2`, ..., and terminal
  IDs are `terminal-1`, `terminal-2`, ... instead of `session-1`,
  `session-2`, .... Error codes follow: `unknown-session` means an
  unknown session, as `unknown-workspace` did; `ambiguous-session`,
  `session-limit`, `session-close-failed` and `session-unavailable` replace
  their `workspace` forms; and an unknown terminal reports `unknown-terminal`
  and one that cannot start `terminal-start`, where v0.1.16 reported
  `unknown-session` and `session-start`. `eon window stop --json` and
  `eon quit --all --json` print one JSON array,
  `[{"window": ID, "results": [...]}, ...]`, with an object per window
  (`eon-30skm`, `eon-7cf0y.22`).
- Add `--yes` where scripts close tabs or panes with `--json`. In v0.1.16,
  `eon tab close --json` and `eon pane close --json` never asked. In this
  release they exit 1 with `not-confirmed` when a terminal they would stop is
  busy, and on every close in an eonbase window, where busy state is unknown
  (`eon-agent-parity-a9g0.3`).
- With the packaged Helix, or Neovim, Files Enter and `eon edit` open files
  in the tab's Editor popup instead of a new pane, and `eon edit --json`
  then names the popup in the tab's `selected_popup` instead of a `created`
  pane. Set `[editor] open_in = "pane"` to keep opening new panes
  (`eon-xodrj.5`).
- Eon's Helix is built without Steel, so it ignores `helix.scm` and
  `init.scm` in `$(eon config dir)/helix/`, and what they set up no longer
  runs (`eon-xodrj.3`).
- Alt+Shift+E opens the new Scrollback popup and Alt+Shift+O the new Editor
  popup. A popup of yours already on either key, such as the Alt+Shift+O
  example in v0.1.16's configuration guide, keeps it, and the built-in popup
  stays without a key until you set its `keybinding` in `[popups.scrollback]`
  or `[popups.editor]`. Both count toward the limit of 32 enabled popups, so a
  v0.1.16 configuration with 31 or 32 enabled popups fails to load until you
  set `enabled = false` on enough popups, one or two, to stay at 32 or fewer
  (`eon-u5bvd.4`, `eon-xodrj.4`).
- With no action needed, a fresh window looks different: the clock and the
  version label, `EON α0.1.28`, sit in the bottom hints bar, panel headings
  default to `connected`, the expanded pane's header is one band, the CPU,
  RAM and disk chips lead with icons, and Eon Bar chips mark warning levels
  with a dot.

### Known limits

- This release installs and updates through Nix. The Nix-free Linux archive
  and installer are prepared for v0.2.0, the planned first beta; no GitHub
  release carries them yet.
- While a new terminal waits to become ready, other clients' changes, such as
  a rename, focus or close from another pane or from the window, wait for it,
  up to about 15 s. A start that never becomes ready fails at about 15 s
  (v0.1.16: about 5 s) (`eon-6522z`).

### Changes

- Eon keeps answering while a new terminal starts. `eon session` and other
  reads of the session or runtime do not wait for the new terminal to become
  ready, and other requests run in arrival order once the start ends
  (`eon-pimct`).
- Google quota chips work again with agy 1.5.6. Eon reads Google quota only
  from agy versions whose `/usage` command is verified: 1.4.1 and 1.5.6.
  When Google quota is selected, `eon doctor` has a `quota` check that names
  an agy version Eon does not support, and the supported ones, instead of
  leaving the chip missing with no reason (`eon-9iriq`).
- Accelerando (the Accelerando Terminal fonts and `eon anima accelerando`)
  ships under MIT, chosen by Eon's maintainer for gillverd's Accelerando-8192
  artwork. The Nix-free archive's notices and the Nix package's licenses carry
  the MIT text and a record pinning the exact font and glyph bytes. The archive,
  the Nix package and its macOS app fail to build without the Accelerando font
  or program, and the release has one route, `.#release` (`eon-igae.15.6.1`).
- When a window cannot start the thread that links it to Eon, it says so,
  that its terminals are safe, and how to reopen it, in place of "Cannot
  reach Eon."; closing it detaches and keeps the terminals. When its event
  subscription or slow-answer watch cannot start, Venus names that once in
  the diagnostic log instead of dropping it (`eon-0nn1p.16`).
- `eon doctor` checks the local Eon setup offline and gives a fix for each
  warning or failure. `--json` gives agents the same checks, and `eon report`
  includes their redacted results (`eon-6zoxr`).

- A pick or dismissal that cannot clear its pending Files pair's marker is
  refused and changes nothing, so a later supervisor recovery no longer stops
  a committed tab's Files. EON-C18 now says that a pending pair whose
  supervisor was lost while a pick or dismissal committed it, or whose mark
  could not be restored after its first pane failed to start, recovers as a
  pane instead of being stopped. Under Codex, a failed read of the desktop
  session's locale is named once in the diagnostic log, with the locale
  terminals get instead (`eon-0nn1p.4`).
- One failed Claude usage read no longer holds every `eon agent` launch. A
  reading under 30 minutes old still admits, marked stale with its age, within
  the configured limits and one launch per reading. After a single
  provider error, Eon reads Claude (and opt-in Google) usage again after about five minutes
  instead of 30 (`eon-ots4r`).

- On Linux, agents in unattended panes and popups can send one desktop
  notification when they fail, need input or finish. Error and needs-input
  notices request the desktop sound. Finished notices are silent. COSMIC
  and mako currently play no sound for these notices. Set `[attention]`
  `notify = false` to disable notices or `notify_names = false` to use
  session, tab and pane or popup IDs (`eon-2kvr.2`).

- `eon agent` and standalone `rota` can read Codex and Claude quota through
  `parser = "codexbar"`, including Claude's named weekly model windows.
  Upgrade every reader of a shared config before enabling it. When switching
  from native quota, update duration-based keys in limits and absent windows.
  See [configuration](docs/CONFIGURATION.md#agent-commands)
  (`eon-eon-agent-lr8sx.40.3`).

- Alt+Shift+Y returns to Files even when Quick search is still starting under
  load. Eon waits for fzf to take the terminal before sending the leave key
  (`eon-gs2jh`).
- Quick search runs fzf without `--listen`, so it no longer opens a local
  socket through which a process that reached it could run shell commands.
  Eon leaves Quick search by sending fzf the reserved key
  Ctrl+Alt+Shift+PageDown through Orbit (`eon-260mh.2.4`, EON-C10).

- `eon agent slot run` gives a job routed to Boat the same memory class and
  cap as a local heavy job. Capped Boat runs are not live yet: Boat's default
  build image has no local Nix store, so such a job runs locally until a
  qualified image exists (`eon-klt8h`). Boat stays opt-in
  (`eon-eon-agent-lr8sx.36`).

- OpenCode panes show their official mark in the Agents sidebar and attention
  inbox, with the label `OpenCode` and artwork suited to the row background
  (`eon-m595b`).

- `eon agent` keeps reading quota when its terminal's window runs another
  EONW, cannot be reached in time, or shows no chip for a provider: it reads
  the quota store all Eon windows share, without calling the provider. A
  recorded Claude failure still holds, an unreadable one refuses, and a stored
  Codex reading counts only while at most 120 s old. Each reading names its
  source (`reading.source.via` in `eon agent status --json`, `via window ID`
  or `via store` on the launch line), and a provider no source has names each
  source's reason (EON-C40 amendment, `eon-eon-agent-lr8sx.39.12`).

- Native slot admission and listing reject malformed or unreadable existing
  quiet policy, including for quiet-exempt runs (`eon-eon-agent-lr8sx.36`).

- `eon agent slot ls --json` reports Boat lease ownership before a VM receipt
  exists and refuses incomplete local lock/queue inspection. Slot events and
  local delegation share a run key for completion readers (`eon-eon-agent-lr8sx.36`).

- Google quota chips are as compact as the Claude and Codex chips: a blue
  Gemini spark and `<position>/<duration> <remaining>%`, without `Google` or
  the model group. A group other than `Gemini Models` leads with its initial,
  such as `C 2d15h/7d 0%`, numbered when selected groups share one (`G1`,
  `G2`). Hover and accessibility still name Google and the group
  (`eon-o9f3h.7`).

- Runtime admits every workspace request, subscription and Stop by who asks
  and every effect it may have, before any effect, and a refused request
  changes nothing (EON-C10 amendment, `eon-260mh.2.2`). Owner and native
  authority, and every failure they see, are unchanged.

- `eon agent launch` and `run` take the first available backend in configured
  order instead of rotating. A backend that sets limits admits one launch or
  run per quota observation of its account: its reader must report
  `observed_at`, a repeat runs the configured refresh and reads again, and an
  unchanged reading holds, naming the account. A reading older than
  `[backends.quota] max_age_seconds` (default 600) also holds. Every quota hold
  names the account, and a limit hold names the window, its value, the rule
  and its threshold. Limited backends must declare
  `account` and may not set `allow_unknown_quota`. `[backends.quota]
  absent_windows` declares windows an account lacks; a limit naming any other
  missing window holds, and `DURATIONm` keys cover every Eon window of that
  duration. `allow_missing` is ignored with a warning. `launch --role lead`
  skips the quota gate for backends that list the `lead` role; `status` gains
  `lead` and `warnings` fields (`eon-eon-agent-lr8sx.39.2`).

- `eon agent` names itself in its messages: decision, error and slot lines
  start with `eon agent:` instead of `rota:`, including the lines the Agent
  popup shows before the agent starts, and a run-only backend's status reads
  `available for eon agent run`. A backend may declare the subscription
  `account` it draws on (`eon-eon-agent-lr8sx.39.1`).

- `eon pane create --tab TAB [--no-focus] [--json] [-- COMMAND...]` adds the
  pane to tab TAB of the session instead of the caller's or the active tab,
  so an agent can start a session in its project's tab. The active tab, the
  shown session and desktop focus stay as they are; an unknown TAB exits 3
  (`unknown-tab`) and changes nothing (`eon-89ho`).

- The Editor popup starts on macOS when the runtime directory resolves through
  `/tmp` to `/private/tmp`. A runtime directory that is still too long reports
  its length and the limit and asks for a shorter `EON_RUNTIME_DIR`
  (`eon-mac-launch-kz4p.71`).

- `slots.boat.allow_shapes` accepts `cargo-clippy` for workspace Clippy runs,
  and a permitted command may run inside one bounded `timeout` that fits Boat's
  deadline, so the landing lint and package gate can use Boat. `--out-link`
  builds stay local (`eon-eon-agent-lr8sx.35`).

- Heavy-slot callers can select a dedicated Eon slot configuration and delegate
  queued local admission while retaining captured-source checks. Boat admission
  requires verified trial or standard-plan included credit; interrupted results
  retain kill provenance and never cause automatic local replay. Fleet activation
  remains separate (`eon-eon-agent-lr8sx.30`).

- Nix installations use stock nixpkgs Yazi so its binary can come from
  cache.nixos.org. The Nix-free archive retains the Lua source-order patch
  required for reproducible builds (`eon-6nm02.2`).

- Apple Silicon Nix cache builds run on release tags or manual dispatch.
  Uploads and permanent release pins remain off until a maintainer enables
  publishing after the cache owner's approval (`eon-mac-launch-kz4p.51`).

- When `[agents] terminal_access = "none"` refuses a content command, its
  diagnostic explains how a person can restore `"window"` access and the
  window-wide read/send authority it grants (`eon-260mh.9`).

- With `[agents] terminal_access = "none"`, direct Scrollback requests from
  other processes fail before reading history, creating snapshots or starting
  an editor, including requests with no calling terminal. The window's own
  Scrollback shortcut still works. This preference restricts direct commands;
  host execution, window reload and helper IPC retain their separate authority
  (`eon-260mh.6`, `eon-260mh.7`).

- Shipped agent examples no longer bypass backend approvals or sandboxing.
  agy requests `--sandbox`; Codex TUI commands use
  `--no-daemon -s workspace-write -a on-request`. Codex may request approval
  or refuse Eon socket commands and writes to external state directories;
  use `--add-dir` for the state directories that need to be writable
  (`eon-260mh.4`, `eon-260mh.5`).

- Full-Eon and no-Helix Nix wrappers preserve launch inputs for target
  preparation without accumulating old component values or terminfo prefixes.
  Private capture never reaches terminal programs or agent commands. In-place
  Update execution remains planned. Fresh launches from an existing terminal
  preserve its current environment, including user edits (`eon-t3fyd.4`).
- `eon tutor` prints ten short lessons in the caller's pane, with numbered
  selection, `list`, always-advancing `next`, saved progress and `--json` on
  each operation. `--reset` resets only lesson progress. Text/navigation work
  outside a graphical Eon session, including over SSH; optional checking and
  the first-launch hint remain planned (`eon-orp67.1`).

- Full-Eon windows have lifetime IDs independent of their creation and active
  builds. Bare launch selects by active build; default control keeps the sole
  older window reachable after a profile refresh. Exact attach can recover a
  retained lifetime and its hosts through its active launcher. Overfull runtime
  inventories safely sweep dead metadata and retain full-ID Stop recovery.
  In-place Update remains planned (`eon-t3fyd.3`).

- On Linux, Eon's terminfo advertises styled underlines (`Smulx`) and
  independent underline colours (`Setulc`) for editors' coloured undercurls.
  macOS retains its existing legacy terminfo entry; its extensions are
  tracked by `eon-nbjco` (`eon-khndw`, ORB-C10).
- `eon agent` reads native Codex and Claude quota through Runtime in process,
  with the same admission, freshness and configured read deadlines. Native
  readers ignore `command`, which remains readable by rota in shared config.
  Incompatible supervisor generations report unavailable quota without running
  another build. Quota remains readable through `eon session --json`
  (`eon-eon-agent-lr8sx.29`).

- On Linux with agent configuration, Agent `auto` shares admission and backend
  selection with `eon agent launch --popup`, preserving resume commands and its own
  directory/terminal context. Managed refusal never falls back to an unmanaged
  backend. macOS and config-less users retain the built-in popup path; custom
  backends can set `popup_command` (`eon-eon-agent-lr8sx.28`).
  Optional `popup_backend` pins managed popup starts to the configured backend
  owning the desired resume store; Claude uses that backend's
  `CLAUDE_CONFIG_DIR`, defaulting to `~/.claude`. A refused pin starts no other
  backend; omission keeps dynamic selection (`eon-6afbi`).
  Interactive popup-mode failures retain their diagnostic until Enter, using
  the existing dismissal interaction; dry-run and piped failures exit immediately.

- Neutral chrome outlines meet 3:1 contrast against bar-widget fills. Dark chrome
  retains its colors apart from that outline correction; built-in dark and light
  chrome colors come from contrast-enforced OKLCH ramps (`eon-eon-themes-or3q.2`).

- Eon Bar quota and system widgets use a small right-aligned level dot with a
  neutral capsule outline; only Critical turns the outline red. Normal readings
  keep a neutral dot, and unjudged quota has no dot. Chip text stays neutral
  (`eon-wuau8.9`).
- `eon agent slot run` supports opt-in headless Nix gates, Cargo builds and
  Eon test suites on a Boat VM with no caller credentials, with exact
  tracked-tree transfer, a separate remote lease, included
  budget checks, live output and private complete logs/receipts. Local fallback
  retains the shared slot queue and private noninteractive output evidence;
  desktop, GPU and timing work stays local.
  Configure the optional route under `[slots.boat]` in `agent.toml`
  (`eon-eon-agent-lr8sx.30`).

- Runtime can create a catalog popup in any addressed tab in the background
  and select an exact existing popup by ID without relaunching it or sending
  input. Both paths preserve covering transients; Scrollback obeys agent
  terminal-access policy.
- Full-Eon windows retain a private atomic build/launcher record through
  supervisor loss. Routing uses that record, and cleanup preserves it while
  terminal or other runtime residue remains (`eon-t3fyd.14`). In-place Update
  remains planned; EONW is unchanged.
- `eon popup show ENTRY [--tab TAB]` creates a catalog popup in any addressed
  tab in the background; an existing instance refuses and names its `uN`.
  `eon focus uN` selects that exact popup without relaunching, retargeting
  or sending input. Both paths preserve covering transients and desktop
  focus; Scrollback obeys agent terminal-access policy
  (`eon-agent-parity-a9g0.1.3`, `eon-agent-parity-a9g0.1.2`).
- Agents sidebar and attention inbox app marks are smaller (22/44px at default
  1x/2x), with secondary 16/32px status glyphs, still centred across each row.
  Idle is a small muted filled dot; Unavailable is a hollow ring. Clawd's
  column pitch is aligned to whole pixels (`eon-sidebar-app-icons-y99b7.11`).
- `eon-bench frames` measures Venus host frame work and idle/scroll process
  CPU on isolated Sway, with interleaved candidate builds, dense Unicode
  scrolling and complete diagnostic accounting (`eon-benchmarks-xl2bp.10`).

- `eon session --json` reports native window focus and the keyboard-focused
  pane or popup. `eon pane send focused` explicitly targets the person's
  focused terminal, refusing unknown/unfocused state; delayed Enter requires
  the same focused terminal (`eon-81emk`).

- Background attention badges use gently pulsing round dots; Idle and
  Unavailable glyphs have smooth anti-aliased edges. The attention animation-off
  switch keeps both Working and Background still (`eon-sidebar-app-icons-y99b7.10`).

- The Eon Bar offers an opt-in Linux NVIDIA `gpu` chip: busiest utilization, every
  device in hover/accessibility, and `0%` for sleeping GPUs without querying
  them. Queries are runtime-active gated and coordinated across devices and windows;
  `[bar] gpu_interval_seconds` controls their minimum interval (provisional default 30 s).
  Occluded windows stop scheduling GPU reads. GPU stays out of the default
  list pending live power validation (`eon-9wewk`).
  A suspend between the check and query can add one idle delay. GPU data parity
  is tracked by `eon-agent-parity-a9g0.12` (`eon-gpu-widget-eon-bar-ri16.1`).

- `default` keeps addressing the sole running default-namespace window after
  a profile refresh. Window listing, session control, attach, reload and Stop
  prefer this build's running window, otherwise the only running generation;
  several older generations require an explicit hex ID (`eon-pj2ed`).

- Codex rows in the Agents sidebar and attention inbox show the colour Codex
  symbol with a transparent terminal prompt and no app tile. Quota chips keep
  their provider marks (`eon-sidebar-app-icons-y99b7.8`).

- Claude Code rows in the Agents sidebar and attention inbox show Anthropic's
  official standalone Clawd symbol in its supplied colour. Quota chips retain
  their existing marks (`eon-sidebar-app-icons-y99b7.7`).
- `eon agent` serves rota's existing launch, run, ps, status, slot and retire
  commands on Linux. Configuration uses Eon's `agent.toml`, with rota's file
  as a transitional fallback; status names the file read. EON-C40 records
  this initial mechanical move, with its clean port deferred
  (`eon-eon-agent-lr8sx.27`).

- Selected Google quota windows show chips in the Eon Bar. Hover and
  accessibility include reset availability and local read time; hidden
  groups remain in JSON (`eon-o9f3h.5`).

- Opt-in Google quota selectors collect agy reports on a shared
  five-minute schedule and retain last-good groups in session JSON across
  failures and restarts (`eon-o9f3h.4`).

- `[bar] widgets` accepts exact `google_quota:<scope>:5h` / `:7d`
  selectors, preserving commas and colons in scopes. Google entries remain
  opt-in. Configuration
  schema exposes their accepted forms beside fixed names (`eon-o9f3h.3`).

- Session JSON includes independent `google_quota` and
  `google_quota_failure` fields for enabled Google collection (`eon-o9f3h.1`).

- In-window package updates use external PATH's installed `eon` when no
  update target is specified, so a window's pinned build no longer prevents
  discovery after its profile advances. Ownership and consent checks remain
  in force; no external launcher gives target setup guidance (`eon-jbshk`).
- Programs ended by a signal after Eon acquires their management lease propagate
  `128 + signal` (and log the status and signal number during supervisor
  reaping and pane/tab closes) instead of reporting status `1` (`eon run --
  COMMAND`, `eonbase -- COMMAND`, and plain window supervisors; signals during
  Orbit startup before management acquisition still fail startup with status
  `1`). Lost-Orbit exits stay status `1` as local failures while supervisor logs
  report Orbit's exit status or signal, or unknown status when Orbit's exit
  cannot be observed (`eon-terminal-end-status-mapping-cxys`).

- Inspection separates the runtime `generation` from `created_build` and
  `active_build`; window inventory reports each retained terminal's run,
  origin and protocol facts, with unknown recovered launch facts null. Event
  consumers recognize `updating` as exit 1. This is the data foundation for
  in-place Update; allocation still uses the build digest and Update is not
  exposed (`eon-t3fyd.2`).
- `eon keys [--json]` lists the effective keyboard and link shortcuts of the
  addressed Eon window without taking focus or changing state: `groups` matches
  `Alt+/`, `bindings` reports fixed action IDs, active chords and popup
  overrides, `popups` includes bound, overridden and unbound entries, and
  `reserved` lists protected keys; `[session] number_keys` is read from
  `config.toml` on disk (`number_keys_source` is `"config"`), so un-reloaded
  disk changes appear in `eon keys` immediately while `Alt+/` keeps the
  window's launch or last-reloaded value until reload (`EON-C10` Candidate,
  `eon-configurability-qkq8.4`).

- The Editor key starts Neovim with an Eon-owned listener, and Files and
  `eon edit` open files in that Neovim Editor popup, retaining
  its process and unsaved buffers. Reopening a buffer never reloads it;
  `FILE:LINE[:COL]` uses native Neovim byte columns, with literal filenames
  taking precedence. `kind = "auto"` recognizes `nvim`; foreground wrappers
  opt in with `"neovim"`. Popup prefixes cannot preselect another editing
  target; pane opt-out remains available. Refused or uncertain
  requests never start a second editor; timeout advice names the configured
  Editor key for possible hidden prompts. Unsupported listener metadata after
  recovery requires saving work and restarting only that Editor popup; Eon
  does not restart it automatically (`eon-xodrj.6.2.1`, `eon-xodrj.6.2.2`).

- Attention badges have no backing square on translucent rows; a thin glyph
  outline appears only where colour adaptation cannot reach 3:1. Tab/bar badges
  and popup markers
  keep their size (`eon-0ntg1`).
- `eon config schema --json` describes active configuration keys, defaults,
  types, bounds, choices and when changes take effect, including built-in and
  custom popup fields. It works with broken configuration (`eon-s0oj.1`).

- The Linux install instructions include the release public key (`eon-igae.18`).
- Window commands route through the window's recorded Eon build across EONW
  versions, including events, reload and caller-free independent-window
  selection. Missing builds name the generation and how to recover; explicit
  targets retain caller validation (`eon-jbr1w`).

- The Eon Bar prefixes alpha and beta versions with α or β (`EON α0.1.24`,
  `EON β0.2.0`); stable versions have no symbol. Hover and screen readers spell
  out the build stage. Older supervisors without stage metadata retain an
  unmarked version label when reloading Venus (`eon-eb6pf`).

- Linux dead-key sequences such as Shift+6 then e under `us+intl` type only
  the composed character in kitty-protocol programs (`eon-5si0a`).
- CPU, RAM and disk chips reserve `99%`, bringing common readings closer to
  their icons. Only 100% widens a chip and reflows it and the chips to its left;
  icons keep their left inset (`eon-lfz2u`).
- Focus reports queued before a terminal attachment closes reach the program
  even when a preceding request's reply fails during disconnect. This preserves
  focus-out delivery for programs that save on focus loss (`eon-lobng`).

- Venus keeps cursor-only blink out of grid rebuilding and glyph preparation,
  including static cursors in other columns. Cursor appearance and cadence stay
  the same, and SGR-blinking text retains its phase (`eon-venus-blink-no-rebuild-h222`).
- Packaged Helix uses carbonfox, soft wrapping, a bufferline for multiple
  buffers, cursorline, colored modes, an insert bar cursor and indent guides.
  These nova-helix defaults sit below user and trusted workspace settings;
  configure overrides in `$(eon config dir)/helix/config.toml`
  (`eon-nova-helix-defaults-8zqa`).
- Linux agent attention excludes the four measured persistent Codex helpers
  from background interpretation, so helper-only agents show finished or idle.
  Separate builds, servers and watchers keep the dots. Unrecognized helpers,
  custom MCP servers and Darwin retain raw-count behavior; work inside an
  exempt interpreter remains a documented limit (`eon-v0gvq`).
- CPU, RAM and disk chip percentages align to the right padding while their
  icons and chip widths stay fixed (`eon-wuau8.5`).
- Attention badges draw directly on opaque tab, bar and sidebar/inbox surfaces,
  with every glyph colour adapted for contrast; stale dimming is preserved
  (`eon-wuau8.7`).
- `eon pane rename PANE NAME --tag TAG` sets a separate plain-text pane tag;
  `--tag ''` clears it, and name-only renames preserve it. Pane JSON and
  subscription snapshots, gaps and events expose nullable `tag`; tag changes
  emit `pane-renamed` without changing selection or focus
  (`eon-xvz5c`, EON-C8/C10/C39).

- Files Enter and `eon edit` open files in the packaged Helix Editor popup,
  keeping its buffers and unsaved edits. `[editor] open_in = "pane"` selects
  the new-pane path, also used by other editors, directories, disabled Editor,
  an existing Editor without Eon's listener, and builds without Helix. Failed
  exchanges leave workspace topology and selection unchanged; uncertain opens
  are never retried (`eon-xodrj.5`).

- The Agents sidebar scrolls overflowing rows with the mouse wheel and
  touchpad. A slim neutral thumb shows overflow and position; keyboard
  navigation continues to reveal its focused row (`eon-r1scq`).
- Terminals started with this build render independent OSC 10/11 foreground
  and background changes, including light terminal and Agents sidebar fills.
  OSC 110/111 restore white/black, and OSC 10/11 queries answer those defaults
  so programs can detect the dark background. Existing terminals retain the
  old Orbit host's behaviour until they restart; supervisor recovery reuses
  that host (`eon-mocfv`).

- Shortcut tooltips, viewer dismissal text, hint overflow and accessible
  descriptions use the same defaults as key matching, including macOS's
  Option/Control/Command names (`eon-configurability-qkq8.2`).

- Panel headings default to `"connected"`; `[panels] heading = "notch"` remains
  a supported choice. Omitted settings use connected on window open, reopen or
  reload (`eon-j7ii2`, Lucca's 2026-11-11 decision).
- `eon window reload ID` replaces a running window's native client, Venus,
  without stopping its terminals. After an upgrade it moves the window onto
  the new build's Venus when that Venus's protocols match the window's. The
  supervisor, terminals, running commands, layout and selection survive, and
  if the new Venus fails to start, Eon restores the previous one. Reload does
  not upgrade the window's supervisor or EONW, and it refuses while the
  window lacks keyboard focus (`eon-u199d.1`, EON-C11).
- `eon window reload ID --json` reports `"accepted":true` with
  `"replaced":null` and `"config_reloaded":null`: EONW confirms request
  acceptance, but cannot confirm those effects. Text output states the same
  limit (`eon-u199d.5`, EON-C11).

- The current Agents row uses a one-pixel outline in the configured focus
  colour instead of a grey fill. Hover keeps its dark fill, and keyboard focus
  adds a mint outline one pixel inside the current outline; tabs keep their
  selected fill (`eon-wuau8.4`, Lucca's 2026-11-11 approval).
- `eon window reload ID` rereads configuration and replaces Venus even when
  its build is unchanged. Invalid configuration leaves the window untouched;
  failed startup restores the accepted Venus launch arguments. Terminals and
  layout survive. Windows whose supervisors predate this fix need one move
  to a fresh window; those supervisors still skip same-path reload
  (`eon-u199d.3`, EON-C11).
- Saved popup, pane, tab and session IDs cannot target different objects after
  supervisor recovery. Fresh launches retain short IDs; recovered supervisors
  use separate numeric ranges (`eon-agent-parity-a9g0.1.4`, EON-C15).

- `eon config check [--json]` checks configuration for settings Eon would reject
  at startup or during later use, without a running supervisor or state changes.
  JSON results include the checked path, validity and structured error details
  (`eon-configurability-qkq8.13`, EON-C9).

- `[panels] heading = "connected"` joins panel notches into a straight rounded
  top edge, without moving titles, actions or terminal rows. Changes apply on
  window open, reopen or reload (`eon-6ui6p`).

- Closing a column or stopping right after a failed close no longer fails
  with "already managed" (`eon-k0okt`).
- Selected tabs use a brighter fill; keyboard focus stays distinct and adapts
  for contrast. Resting tab and sidebar heading numbers are dimmer than their
  names, hint and dialog text use grey roles, and zoomed tabs share the pane
  Restore mark `▣`
  (`eon-wuau8.3`, Lucca's 2026-11-10 approval and delegated contrast decisions).
- Managed Bash reports command start and exit status with OSC 133 C/D marks.
  Its marks stay on the terminal when command output is redirected.
  Managed Nushell uses its native OSC 133 marks even when Eon is launched
  from a VS Code terminal (`eon-xjzr4.2`, EON-C9).

- Managed Bash and Nushell omit the extra blank row before every Starship
  prompt, including the first prompt in a fresh pane.
  Eon's Starship default sets only `add_newline = false`; your own Starship
  config always wins, including one created while the shell is running
  (`eon-ckaya`, EON-C9).
- Top-bar readings share the interface font and reserve a stable width. Widgets
  and the session label use quiet filled capsules; Shortcuts is a plain `?`.
  The shared critical/pace red is slightly brighter, (255,75,75), to keep
  4.5:1 contrast on the capsule fill (`eon-wuau8.2`, VEN-C21).

- Popup agents in Agents and the attention inbox carry two overlapping rounded
  squares to read as stacked windows. Their thin stroke follows `border_width`,
  reduced only when it would fill the smaller squares (`eon-wpbjz`, `eon-5bft1`).
- Pane header bands keep Eon's shared background and opacity when a terminal
  paints its top row a different colour. Terminal padding still follows
  `padding_color` (`eon-jg86j`).
- Terminal starts, including `eon pane create`, allow fifteen seconds for
  Orbit Ready and lease acquisition on a loaded machine. Failed starts get
  their own five-second rollback budget, report startup stages and command
  replay uncertainty, and retain unconfirmed children for reaping. CLI and
  window reply waits cover the same lifecycle budgets; Stop's wire bytes
  are unchanged (`eon-g3vdz`, `eon-l4e7s`).
- Venus reuses shaped text for unchanged terminal rows during updates and
  fractional scrolling (`eon-venus-row-text-cache-gxb4`, first slice).
- Nix-free release assets include a checked source companion for the archive's
  inventoried copyleft components, with exact sources, patches, build recipes and
  library replacement instructions. The binary notices locate it on the same release and
  `SHA256SUMS` covers it (`eon-igae.15.7`, EON-C5).

- The first expanded Stack pane's band and focus frame sit one title row
  below the Stack outline, matching the gap below collapsed titles. Existing
  multi-pane clearance is redistributed without losing terminal rows. A lone
  or zoomed pane reserves half a title row and loses about one terminal row
  (`eon-yjrru`, VEN-C8).

- Each Stack tab has a Close button (`×`) in a notch at its right. It always
  asks first, even for one idle pane and whatever `warning_close_last_tab`
  is: the prompt lists every terminal the close would stop and marks the
  ones still running. Esc keeps the Stack; Enter closes exactly the listed
  terminals, and is ignored for the first 400 ms after the list appears. If
  the Stack changed meanwhile, Enter stops nothing and the prompt shows
  again. Tab reaches the button after the pane's own, and screen readers
  list `Close Stack N`. The button hides while a pane is zoomed or the tab
  is too narrow. `eon column close PANE --json` prints the same list
  (`eon-t5boa`).

- When a terminal ends while Eon checks its sockets during discovery,
  Eon rereads its record to reconcile the ended run. This avoids a spurious
  `cannot inspect terminal endpoint` error in Stop, final close, Stack close,
  and replacement supervisor startup. Discovery can still fail when an
  Orbit host fails and drops a socket while its record and process appear
  live. An exit during the initial record read or between listing and
  leasing can also fail the operation (`eon-8ehhn`).

- Pane Zoom/Restore and Close buttons show only on the tab's selected pane,
  except for one-pane Stacks. Hidden buttons keep their space reserved, so
  titles stay put. Keyboard, CLI and accessibility actions stay available
  (`eon-vzf2k`).

- Install Eon without Helix using the Nix `#no-helix` package. Set
  `[editor] command` in `config.toml` to use your terminal editor for Files
  and `eon edit`. With the setting unset, Eon uses `VISUAL` or `EDITOR` from
  the window's startup environment. `eon update` keeps the installed Nix
  package, including `no-helix` (`eon-igae.17.3`, `eon-igae.17.4`, EON-C6,
  EON-C9, EON-C41).

- Alt+Shift+O opens the built-in Editor popup using `[editor] command`.
  Hiding it or changing the tab directory preserves the running editor and
  its buffers. The packaged Helix starts with a private listener socket
  (`eon-xodrj.4`). Configurations already at the 32-enabled-popup
  limit must disable Editor or another popup to load.
- The Nix-free archive carries generated third-party notices. Its Helix build
  omits the Blueprint, Drools, GNU assembler, Hare, Jinja2, nginx and Prolog
  grammars, so those languages lack syntax highlighting in the archive. The
  Nix package keeps those grammars (`eon-igae.15.6`).

- `eon column close PANE --yes [--json]` closes the pane's Stack. Without
  `--yes`, it lists every terminal it would stop and refuses, including idle
  and one-pane Stacks. Consent binds the generation,
  exact run IDs and the close's consequence; a changed scope stops nothing.
  Column close never sweeps in a run that appeared later.
  `eon sidebar show|hide` and Agents Hide set
  Runtime's value directly, so concurrent hides cannot reopen it
  (`eon-cq38r`).

- Popup and Agents sidebar headings have a Hide button in a second notch at
  the right of the heading. The popup's does what `eon popup hide POPUP` does;
  the sidebar's sets the sidebar closed. New `eon sidebar show|hide|toggle
  [--json]` shows or hides the agent sidebar from the CLI and prints the
  session with its `sidebar` state; `show` and `hide` set the state directly. With keyboard
  focus in the sidebar, Tab reaches Hide and Enter or Space activates it
  (`eon-5g0e5`).
- The Nix-free Linux install is the README's first install route. From v0.2.0
  each GitHub release carries the Linux archive, the `eon-install` installer,
  `SHA256SUMS` signed with the Eon release key, and GitHub build attestations
  for those three files. The README and the installer guide give the commands, the
  checks and the limits of the published install; Nix stays supported
  (`eon-igae.15.2`).
- Eon's Helix no longer runs Steel: it is built without it, so `helix.scm` and
  `init.scm` in `$(eon config dir)/helix/` are ignored, as a repository's
  `.helix` ones already were. Eon no longer refuses to start Helix when the
  configuration root's path is not valid UTF-8. The packaged Helix moves to
  nova-helix `6ee75ad3`, whose `hx --listen PATH` opens files in a running
  editor (`eon-xodrj.3`).

- Untimed benchmark traces on macOS retry a full receiver instead of losing
  records. A stalled collector times out once, then drops with loss accounting
  so it cannot keep stalling Orbit (`eon-it2ye`).

- The expanded pane's header forms one continuous band, with the fitted title
  at the left and Zoom/Restore and Close at the right. Collapsed panes in a
  Stack show their titles on thin lines. The expanded band below a collapsed
  title starts one row's height below its line when room permits. At the default
  font, this costs one terminal row for two- and three-pane Stacks at 1920 × 1080
  and seven-pane Stacks at 1280 × 800. Keyboard title focus colours its edge span,
  and hover and button focus use rounded pills. Each button targets its own pane,
  Close retains the final-pane confirmation, and Zoom is disabled in a one-pane
  tab. Tab and Shift+Tab traverse the controls; Enter or Space
  activates them (`eon-7xryp`, `eon-ipc6f`, `eon-2ibdd`, `eon-u5uv2`, `eon-xaq6c`).

- `eon report` prints a Markdown bug report for the window it runs in: versions,
  the window, install route, distribution, compositor, configuration warnings
  and the newest supervisor log's last 40 lines, with paths under your home as
  `~` and long environment values (8 bytes or more) removed. Commands offers it
  as **Show bug report**, and the bug form gains an Eon installer option
  (`eon-8uxif`).

- Codex and Claude quota chips show pace colour and hover/accessibility text
  from 1% used, with no elapsed-time gate. Windows with no quota used are
  neutral at any age and show no pace line (`eon-7aw48`).
- `eon-bench floor --layer pty` accepts Apple's duplicated ONLCR CRs only
  before LF, with the complete output checked. Linux keeps its exact byte
  count; `pty_bytes` reports all delivered bytes (`eon-18gk1`).

- Each column card's top line carries a Stack tab, labelled `Stack`, or
  `Stack 1`, `Stack 2`, ... left to right when a tab has several columns
  (Stack N is `column` N in `eon session --json`). Stack, popup and Agents
  tab tops sit one card gap below the bar's pills. The Stack band (24 px) and
  the wider bar gap (6 px) make the top pane about 30 px shorter
  (`eon-whjhd`).

- `eon tab switch TAB [--json]` makes a tab of the session active, as clicking
  it does, from any tab and without moving desktop focus; a tab that is not live
  exits 3 (`unknown-tab`). `eon focus` takes a pane, popup or direction; a tab
  ID there exits 2 and names `eon tab switch` (`eon-cglv2.1`).
- `eon-bench response --pressure cpu-half|cpu-all|disk|memory` runs each warm
  case under one bounded CPU, buffered-write plus fsync, or contained memory
  load, and every run writes 1 Hz PSI, swap, writeback and Eon-process
  telemetry with a per-case attainment record (`eon-stress-responsive-ap1j6.1.1`).
- `eon-bench terminals` measures tmux and Zellij inside foot against a
  same-cohort bare-foot baseline, plus fresh-window PSS/RSS/anonymous PSS for
  Eon, foot and Ghostty with separate Venus attribution, using its existing
  isolated display, font and verified-grid controls (`eon-benchmarks-xl2bp.17`).
- The Agent popup's `auto` command starts Codex as `codex resume --no-daemon`,
  so its `eon` commands act for the popup's own terminal rather than for the
  terminal that started Codex's shared daemon (`eon-7jzwd`).
- `eon --dir DIR` starts the window with its first tab's terminal in DIR,
  skipping quick search and the startup animation; `eon --no-anima` skips only
  the animation, for that launch. Both also work on `eon run` and
  `eon window new`. `eon tab create --directory DIRECTORY` is now
  `eon tab create --dir DIR`; `--directory` no longer works (`eon-fv1j0`).
- Plain-text `localhost:PORT`, `127.0.0.1:PORT` and `[::1]:PORT`, with an
  optional path, are links in Eon and eonbase: hover highlights them, and
  Ctrl+click opens and Ctrl+Shift+C copies `http://` followed by the text.
  `[terminal] detect_local_hosts = false` turns this off (`eon-onvk0`).
- The Shortcuts viewer (Alt+/), the Window menu and the quit and close prompts
  share one compact layout. Each is sized to its content and sits between the
  Eon Bar and the hints bar, with a measured label column and dense rows.
  Shortcuts flow into up to three columns, so every binding shows without
  scrolling in a normal window. Left and Right, and Up and Down, share one row
  each. The attention inbox keeps its rows and width and also sits between
  the bars, so it is shorter than before (`eon-8s8s7`).

- `eon-bench gate` checks local Orbit and rendered Eon completion timings
  against a machine baseline, confirming regressions in two complete runs.
  `eon-test` checks attached frame counts, revision delivery and final screens
  without timing thresholds (`eon-benchmarks-xl2bp.7`).

- Venus favors smaller GPU allocations on non-CPU adapters, reducing measured
  Intel Vulkan allocation and residency by about 180 MiB. CPU adapters such
  as lavapipe retain wgpu's default allocation policy (`eon-ypy0a.2`).

- `eon-bench memory --eon PATH` measures Venus as Eon's native client
  with 50 filled workspace tabs on the shared private Sway launcher. Process
  PSS, RSS and anonymous PSS retain the existing estimator, with separately
  labelled software/hardware adapters and codec attribution diagnostics.
- Popup, Agents and native dialog titles share a fitted notched tab with a
  smooth S return beside the label. Native dialog titles use the chrome title
  style. Terminal rows and interaction bounds remain unchanged (`eon-27deg`).

- Orbit compresses cold terminal history losslessly, including during periodic
  redraws, and recompresses it after reads and scrolling, retaining the same
  history budget and content (`eon-ypy0a.1`).
- `eon-bench terminals` compares Eon and pinned reference terminals on the
  private headless Sway launcher, with verified PTY grids, interleaved
  completion-throughput samples and recorded renderer/load evidence. It
  records the declared source tree and native window dimensions; incomplete
  cells retain observations without published rates. The shared namespace
  masks host homes and per-user profiles, Herdr cleanup covers errors, and
  response startup uses its pinned D-Bus session configuration. It
  replaces the former Orbit/Venus throughput script. Shared headless startup
  waits for Sway IPC replies before admitting clients (`eon-benchmarks-xl2bp.6`).
- Orbit uses upstream libghostty on the Ghostty vt-1.0.0 core, pinned by
  exact Git revision (`eon-9rtt.9`).
- `eon update --install [--yes] [--json] [--prefix ABS]` installs a discovered
  official Linux release through the running payload's own trusted installer.
  `updates.bundle_prefix` selects an existing prefix; `updates.allowed_signers`
  supplies the independently trusted signer. Commands and the Window menu use
  the same consent flow. Failed or interrupted installs report the actual
  selected digest and preserve running work and retained payloads
  (`eon-update-button-f10d1.7`).
- `eon update --check [--json] [--prefix ABS]` discovers official numbered
  Linux releases for a validated installer-managed prefix, reports the exact
  archive and keeps metadata separate from signature verification. Manual
  extractions remain unmanaged. Bundled HTTPS checks use packaged CA
  certificates (`eon-update-button-f10d1.6`).
- `eon-bench headless` checks an isolated Sway/Eon launch and stop, recording
  the output mode and Venus GPU for lavapipe or a selected hardware render
  node. The response diagnostic shares its launcher; the bench package
  supplies the display tools. `headless` checks its private D-Bus at startup
  without activating host desktop services; response keeps D-Bus's session
  policy. The old Orbit baseline script's lifecycle mode is removed
  (`eon-benchmarks-xl2bp.16`).

- Direct Linux payloads carry the static trusted installer and the versioned
  source receipt, with an exact installer path that follows payload relocation.
  A missing signer record refuses installation before any download or prefix
  creation; independent signer setup and host OpenSSH 8.9+ are required
  (`eon-update-button-f10d1.5`).
- `eon-bench memory` measures display-free server, empty/filled terminal and
  native reference-client PSS for Eon, Nix-pinned tmux and Zellij, with
  isolated processes, raw PSS/RSS/anonymous-PSS evidence and median/p05–p95
  tables. Eon codec-client attribution is a separate diagnostic
  (`eon-benchmarks-xl2bp.5`).

- Commands offers **Check for updates** and **Install update**, with the CLI's
  target/source confirmation and readable results until Enter. The Window
  menu's **Updates** entry opens Commands; search `update` to choose an action.
  Installing affects fresh launches and preserves running work (`eon-update-button-f10d1.4`).

- `eon update --install [--yes] [--json]` upgrades one validated official
  `main`/`edge` Nix profile entry on its own ref and attribute, with target
  confirmation, revalidation and actual selected-build reporting after failure
  or cancellation. `updates.nix_profile`/`updates.nix_entry` configure the target;
  JSON and nonterminal callers require `--yes` and an explicit/configured target.
  Both update modes clean up their helper processes on interruption.
  Running windows retain their builds, terminals and layout
  (`eon-update-button-f10d1.3`, EON-C41).

- Ctrl+click on an unchanged terminal link keeps working while agent status
  updates in the sidebar, in panes and popups. The pointer shows a hand over
  links only while Ctrl is held (Command on macOS; `eon-ctrl-click-links-n8uar`).
- Popup names sit in rounded tabs that join the frame's left and top edges
  smoothly, with the terminal background and opacity behind the whole name.
  Tight surfaces retain the original border-gap title (VEN-C18,
  `eon-popup-name-tab-89wv5`).

- CPU, RAM and disk chips share three configurable use levels: yellow from
  60%, orange from 75% and red from 90%. Each chip has notice, warning and
  critical percentage settings; omitted levels adjust around explicit ones.
  CPU temperature still uses the stronger level
  (`eon-chip-grade-60-21mnn`).

- Popup agent rows in the Agents sidebar and attention inbox use the same fill
  as pane rows, with a larger window mark at the padded right edge. Text stops
  before the mark; `+N` and `status stale` follow the source label directly.
  Resting agent-row text and marks adapt to light terminal backgrounds
  (`eon-x8d5x`).
- The leading Eon icon opens a Window menu with this window's terminal count,
  other running windows, Detach and Quit. Pointer, keyboard and accessibility
  activation work with hints and the sidebar off and while tabs overflow; the
  launch picker points to this menu and its CLI commands. Peer Quit rechecks
  its target generation in fresh CLI inventory before stopping (`eon-7cf0y.6`).
- `eon update --check [--json]` reports which installation an `eon` came
  from, its owner and source, the installed build, whether its `main` or
  `edge` branch has a newer revision, and whether Eon may install it, without
  changing anything. Tag pins, Home Manager, NixOS, nix-darwin and unmanaged
  installs get their reason and manual next step; offline or rate-limited
  checks fail without guessing a result. `--profile ABS --entry NAME` names
  one profile entry. The Nix package carries a source receipt tying the
  build to its revision; builds without one never report an update as
  available.
  (`eon-update-button-f10d1.2`, EON-C41).
- `eon-bench response` runs an isolated, on-demand idle input-response test,
  with native clicks/keys, visible-response checks and stage diagnostics
  (`eon-stress-responsive-ap1j6`).
- Agents sidebar rows use a pane's pinned name ahead of the agent's own name,
  keeping the app icon. The attention inbox does the same for panes in the shown
  session (`eon-sidebar-pinned-name-asubh`).
- The CPU chip's hover and accessible description include the CPU name,
  Linux CPU temperature, busiest logical CPU and 1-minute load average.
  Supported Linux CPU sensors also colour the chip orange from 85 °C and
  red from 95 °C, configurable with `[bar] cpu_temperature_warning_celsius`
  and `cpu_temperature_critical_celsius` (`eon-cpu-tooltip-detail-6mnd1`).
- The RAM chip's hover shows how much memory is in use next to the total, as
  `RAM` then `18.4 GiB used of 31.1 GiB`, and its accessible description says
  `RAM use 59%, 18.4 GiB of 31.1 GiB` (`eon-ram-tooltip-used-u532r`).
- `eon events [--json]` subscribes to session, tab, pane, popup, attention,
  queue and busy changes without polling (`eon-ciwn.8`, EON-C39). Repeatable
  filters, resume cursors and overflow snapshots support agent consumers;
  human output limits attention to state, app and name.
- On macOS, a client competing for a terminal's management lease reports
  that the run is already managed even when Orbit closes the refusal socket
  before the client checks its peer credentials (`eon-mac-launch-kz4p.53`).
- The Apple Silicon Nix package includes `Eon.app` for Finder and Dock
  launch, with the Eon icon and a bounded import of the user's login PATH.
  Native bundle-launch proof is pending (`eon-mac-launch-kz4p.54`, EON-C7).
- Managed Bash restores Eon's command directory after a system `/etc/bashrc`
  replaces PATH, before loading the user's `.bashrc`, and leaves an existing
  entry in place (`eon-mac-launch-kz4p.54`).
- On macOS, `eon pane history` of a long history no longer risks failing as
  unavailable after 2 s: the supervisor read Orbit's answer in time that grew
  with the square of its size over macOS's 8 KiB socket pieces, and now reads
  it in time that grows with its size (`eon-mac-launch-kz4p.56`).
- An `eon` session command or `eon quit` that reaches a window of another
  EONW version runs as that window's own `eon`, with the same arguments,
  input and output, instead of failing with a version error, while that
  build is still installed (`eon-rcxu5`, EON-C11 Routing). An `EON_TERMINAL`
  that names an ended terminal, as a resumed agent's restored shell can keep,
  fails with `unknown-caller` (exit 3) naming the terminal and the window
  it ran in, and says to run `eon` from a live Eon terminal's shell, instead
  of reporting another window's version.
- The keys popup that opens over a hints bar keycap is shorter
  (`eon-e3a1z.4`): its keys sit in two sections side by side, Actions and
  Popups, each with a short label such as "New tab", "Zoom pane" or "Detach"
  instead of a sentence, so Alt+Shift takes 8 lines instead of 14. Resting the
  pointer on an action shows its full description in a box above, the popup
  stays open while the pointer is over it, and a section too tall for the
  window continues in another column. Custom popups list after the built-in
  ones under Popups. Screen readers hear the section names before their keys.
- Sessions have durable host IDs and optional, non-unique names (EON-C38,
  `eon-remote-workspaces-52i4.5`). Window-local `sN` handles map to
  `persistent_id`; creation also reports `created_persistent_id`.
  `eon session registry [ID] [--json]` reads retained metadata without a
  window, and inspect/switch/rename/close accept `--id ID` within the selected
  window. Registration precedes fresh startup; rename persistence precedes memory
  and events. Close/exit retain registrations, and merged restart recovery
  stays usable by local handle with a null ID and a visible registration error
  until a new ID is confirmed (`session-registered`). Registry work runs outside
  the control loop; contention reports `registry-busy` without allocating an
  ID, and inspection and Stop keep working.
  Startup and recovery retry temporary contention on the worker for up to two
  seconds; registry reads share a lock. Registry setup failure leaves recovered
  work usable with its diagnostic. Registration does not prove
  liveness or recovery; an uncertain
  creation needs inspection before any retry.
- Every Stop is now the Reserved Stop, one message whose bytes no later Eon
  changes, so `eon window stop`, `eon quit`, `eon quit --all` and Venus's Quit
  stop a window of another Eon build without running that build's `eon`,
  whether or not it is still installed (`eon-7cf0y.17`, EON-C11). The
  delegated Stop and `EON_STOP_DELEGATED` are gone; `eon window attach ID`
  still runs another build's recorded `eon`, always as `window attach ID`,
  which the `eon` of Eon 0.1.18 or older rejects for its default window. A
  window of Eon 0.1.20 or older predates the Reserved Stop: `eon window ls`
  shows its Stop as unavailable, and its Stop fails with `stop-unavailable`
  and says to quit it from inside its window (Alt+Shift+Q, or `eon quit` in
  one of its terminals).
- Venus and the documentation say session too (`eon-30skm`, slice 3): the
  Eon Bar label's accessible name reads "Session NAME, 2 of 3" and adds
  ", another session needs input", attention inbox rows in another session
  add ", in session NAME", the tab list is "Eon session tabs", the Shortcuts
  dialog lists "Show session by position", and a refused action's notice reads
  "Eon CODE: DETAIL" instead of "Eon workspace CODE: DETAIL". Venus's
  connection notices read "Connecting to Eon window at PATH" and "Cannot
  connect to Eon window at PATH: ERROR". The desktop entry opens "an Eon
  window" and adds the search keyword `session` beside `workspace`, the
  package description reads "Native sessions with persistent terminals", and
  the docs and contracts call the product concept a session.
- The workspace commands are now session commands (`eon-30skm`, slice 2):
  `eon session` inspects, `eon session ls` lists, and
  `eon session new|switch|rename|close SESSION` replace `eon workspace` and
  `eon workspaces`, which fail as invalid commands (exit 2) naming their
  replacement. JSON follows:
  the projected `workspace` is `session`, `eon session ls --json` lists
  `sessions`, and each pane and popup names its terminal in `terminal`
  instead of `session`; busy terminals, attention queue entries and the
  target of `pane read`, `history` and `send` name their `session`, and a
  Stop result and `eonbase generations --json` list `terminals` instead of
  `sessions`. Human output, `eon --help`, the Commands
  popup entries, the Sessions picker's prompt and the `eon` skill say
  session.
- Workspaces become sessions, starting with the values Eon hands out
  (`eon-30skm`, slice 1). Session IDs are
  `s1`, `s2`, ... instead of `w1`, `w2`, ..., and terminal IDs are
  `terminal-1`, `terminal-2`, ... instead of `session-1`, `session-2`, ...,
  so "session" has one meaning. Error codes follow: `unknown-session`,
  `ambiguous-session`, `session-limit`, `session-close-failed` and
  `session-unavailable` replace their `workspace` forms, and an unknown or
  unstartable terminal reports `unknown-terminal` or `terminal-start`. The
  `[workspace]` table is now `[session]` and the Workspaces popup is
  `[popups.sessions]`, labelled Sessions and run as `eon-sessions`; an old
  `[workspace]` or `[popups.workspaces]` table is ignored with one warning
  naming its replacement, so move its keys by hand.
- On macOS, Command+Q in an Eon window quits the window as Option+Shift+Q
  does, asking first while a terminal runs something, instead of only closing
  Venus and leaving the terminals running; Shortcuts lists it beside
  Option+Shift+Q. Where the window cannot quit it detaches, as closing it does
  (`eon-7cf0y.15`, VEN-C8).
- The Eon Bar's CPU, RAM and disk chips lead with an icon instead of the words
  `CPU`, `RAM` and `DISK`: a processor, a memory stick and a drive from the
  bundled Symbols Nerd Font, which they use whatever the terminal font and
  `font_fallbacks`. Each chip is six cells wide instead of eight or nine, so
  the readings stay in narrower windows. Hover and screen readers still name
  each reading (`eon-igae.14.5`).
- Eon is labelled alpha again, and this release is an alpha; v0.2.0 is
  planned as the first beta. 1.0.0 has no scheduled date.
- Eon has one window family in the CLI. `eon attach`, `eon stop` and
  `--generation` are removed: use `eon window attach [ID]` and
  `eon window stop ID|previous|all`, which take a window ID as
  `eon window ls` shows it or any unique prefix of at least 4 characters, and
  `--window ID` now takes the same IDs and prefixes, `default` included, on
  every session command. `eon window attach` presents a window that another
  build started by running that build's `eon`, except the default window of
  Eon 0.1.18 or older, and Stop reaches a window of Eon 0.1.21 or later
  through the Reserved Stop (`eon-7cf0y.22`, EON-C10, EON-C11, EON-C23).
- `eon config path` and `eon config dir` replace `eon config-path` and
  `eon config-dir`, which are removed, and `eon -V` and `eon --version` print
  `eon VERSION`. Error messages name the window instead of its generation,
  as in `Eon window default: …`, and closing the final tab prints
  `Eon window ID closed`. After a quit that did not finish, the window says
  `Quit did not finish; press Alt+Shift+Q to retry.`, and `eon` commands that
  reach it say to retry `eon window stop ID`, or `eonbase stop GENERATION`
  for an eonbase window (`eon-7cf0y.22`, `eon-7cf0y.18`,
  EON-C1, EON-C9, EON-C11, EON-C28).
- Tab, workspace and quota chips in the Eon Bar, and the bare key hints in the
  bottom bar (such as Left/Right), no longer cut the tails of g, p, y, j and q:
  their text clips at the chip or bar instead of at the terminal's line
  height, which is shorter than the ascent and descent of some header fonts,
  such as Open Sans at the default `line_height = 1.125`. The text keeps its
  place, except that at a large `font_size`, where the font is taller than
  the chip, a label moves to centre its letters in the chip, keeping its
  descenders inside first (`eon-4x5tb`).
- The bottom hints bar's clock drops its outline and shows as plain text in the
  version label's softened cyan, as far from the left edge as the version is
  from the right, so the two match at the bar's ends. A keycap's
  hover popup no longer repeats the keycap's name above its keys
  (`eon-e3a1z.3`, VEN-C21).
- The clock moves from the Eon Bar to the left end of the bottom hints bar,
  keeping its format and hover, which opens above it. It hides
  with the bar (Alt+Shift+B), and in narrow windows after the version label,
  before any hint drops. The Eon Bar's quota chips and CPU, RAM and disk readings get
  its room; narrow windows hide the Eon logo, then disk, RAM and CPU, then
  quota chips. `[bar] widgets` still lists `clock`, but its place in the list
  no longer moves it (`eon-e3a1z.2`, EON-C32, VEN-C21).
- The JSON replies of `eon pane create` and `eon tab create`, in every form,
  and of `eon edit` name what they started in a top-level `created` object,
  `{"tab": "tN", "pane": "pN"}`, so an agent no longer has to compare
  pane lists before and after; `pane` is null for a bare `tab create`, whose
  tab waits on quick search. A pick (`eon tab directory` on a pending tab)
  and `eon popup hide` of its quick search start that tab's first pane
  without naming it. Human output and every other reply are unchanged
  (`eon-1jeai`, EON-C10). EONW is unchanged.
- `eon window stop previous [--json]` stops every running window that another
  Eon build started, in the default namespace and in independent windows, and
  `eon window stop all [--json]` now stops every running window, the default
  one included; `eon quit --all` covers the same windows. Each window is
  stopped by its own validated Stop, the caller's window last (inside Eon, a
  caller whose window cannot be identified is refused), and a damaged
  generation directory or a window that cannot be inspected is reported and
  skipped, and the other windows still stop. With `--json` each prints
  one JSON array, `[{"window": ID, "results": [...]}, ...]`, with an object
  per window, `window` being its full ID, so `eon quit --all --json` names the default window `default`
  instead of null. Stop and Quit questions, results and `eon quit`'s listing
  name windows by the ID `eon window ls` shows instead of a generation, as in
  `Stop window 0a1b and 2 live terminals [terminal-1, terminal-2]? [y/N]`. The
  detach notice and the log line after Eon Desktop exits name a
  default-namespace window by its generation's first 8 hex digits, as in
  `eon window stop 1a2b3c4d`, which `default` now also answers to, so the
  command still reaches that window after an upgrade; an ID that several
  windows start, even one window's whole ID, is refused as ambiguous.
  Commands has "Stop old-version windows" (`eon window stop previous`) in
  place of "Stop older generations" (`eon-7cf0y.22`, EON-C23, EON-C11,
  EON-C8, EON-C10). EONW is unchanged.
- Working and background attention badges, on tabs and in the agent sidebar,
  draw their dots in the window's focus colour (`[terminal] focus_color`, or
  Venus's built-in focus colour) instead of a fixed blue. Where that colour
  would read below 3:1 contrast on what lies under the dots, they blend it
  toward black or white just enough to reach 3:1. A stale agent's badge stays dimmed below 3:1 on purpose. Needs
  input, error and finished badges keep their own colours (`eon-i3th2`).
- The bottom hints bar shows one keycap per set of modifiers, named in full
  (`Alt`, `Ctrl+Alt`, `Alt+Shift`, `Ctrl+Alt+Shift`), centred in the window,
  with keys without modifiers such as `Escape terminal` written out after them.
  Pointing at a keycap opens a popup above it listing its keys and what each
  does, as Alt+/ words them; it never takes focus, and Escape or a click
  closes it until the pointer leaves the keycap. The Ctrl+Alt+Shift+H/L tab
  moves are back in the bar, under `Ctrl+Alt+Shift`. `EON <version>` moves
  from the header to the hints bar's right end, hides with it (Alt+Shift+B),
  and its hover opens above it; the header's `?` sits beside `×`. Narrow
  windows shift the keycaps clear of the version, then hide the version, then
  drop the written-out keys, and finally shorten the keycaps to `A`, `CA`,
  `AS` and `CAS`. Screen readers read each keycap as, for example, `Alt+Shift
  shortcuts` with its chords (`eon-e3a1z.1`, VEN-C21, EON-C32).
- Eon Bar hover tooltips show a short list, one fact per line, instead of
  one long sentence, and leave out what the chip already shows: a quota
  tooltip names its window, then when it resets in local time and the pace,
  such as `Codex 7d window`, `Resets Sun 21:00`, `Runs out about 1d18h before
  reset`; CPU lists its logical CPU count and average, RAM its size, and disk
  its mount point and free space, each with a load line only under load; the
  clock lists the date and UTC offset. Stale data and blocked or unknown
  permission get their own line. Screen readers still read the full sentence
  (`eon-y22fl`).
- `eon window ls [--json]` lists every running Eon window, the default
  window included, with its ID, name, version, start time, terminals and
  whether this `eon` controls it directly. It replaces `eon windows` and
  `eon generations`, which are removed (`eon-7cf0y.22`, EON-C23, EON-C11).
  `eon window attach` and `eon window stop` take `default` for the window
  bare `eon` opens, an older build's window by the ID `eon window ls` shows,
  and any unique prefix of at least 4 characters. An ambiguous prefix exits
  3 and lists the matches. `eon window attach` without an ID reopens
  `default`, and `eon window stop ID --json` prints
  `[{"window": ID, "results": [...]}]`. The other-windows hint in a new
  window's quick search reads "See them: eon window ls · Quit one: eon
  window stop ID", and Commands drops "List generations" while "List
  windows" runs `eon window ls`. EONW is unchanged.
- An agent's finish or error in the selected terminal stays unread, in the
  sidebar, the attention inbox and Alt+G's queue, while another app has
  focus; it becomes read once Eon's window has focus with that terminal
  selected (`eon-2kvr`, EON-C31). Windows started before this change keep the
  old behavior until restarted.
- `eon tab close TAB` and `eon pane close PANE` close targets in any tab of
  the addressed workspace without changing the person's active tab or popup.
  CLI closes ask before stopping busy work; JSON callers pass `--yes` to
  confirm a busy close. In an eonbase window every tab or pane close counts
  as "busy state unknown", so `--json` needs `--yes` there and a terminal
  asks. IDs in another workspace remain refused. A native final-close prompt
  no longer selects its tab before closing it if another tab became active
  (`eon-agent-parity-a9g0.3`, EON-C8, EON-C10).
- `eon pane history TARGET --edit` opens TARGET's scrollback in the configured
  editor from the CLI, in a Scrollback popup over its tab, as Alt+Shift+E does
  for what the tab shows (`eon-u5bvd.5`, EON-C35, EON-C10). It works only in
  the shown workspace's active tab, exits 1 with `not-active` elsewhere and
  with `unavailable` while that tab shows a transient popup, which it never
  closes, and `[agents] terminal_access` governs it. `docs/CONFIGURATION.md` explains a
  GUI editor's wait flag, saving edits under another name before the popup
  ends, and the editor state files Eon leaves.
- Alt+Shift+E opens the scrollback of what the tab shows, its shown popup or
  else its selected pane, in the configured `[editor] command`: the retained
  history and then the screen, as plain text, from a private snapshot file
  that Eon removes when the popup ends (`eon-u5bvd.4`, EON-C10). A first line
  says when the 8 MiB bound left lines out, or when a full-screen app shows
  only its screen. `[popups.scrollback]` sets its `keybinding`, `label` and
  `enabled`; a popup of yours already on Alt+Shift+E keeps the key.
- `eon pane history TARGET [--json]` prints a pane's or popup's retained
  history followed by its screen, oldest first, as plain text with wrapped
  lines joined (`eon-u5bvd.3`, EON-C35). Past 8 MiB it leaves out the earliest
  lines, or the start of the newest line when that line alone is longer, and
  says so on standard error; `--json` reports them as `omitted_lines` and
  `cut_bytes`. `[agents] terminal_access` governs it as it
  governs `eon pane read`.
- Orbit can export a terminal's retained history and its screen as plain text,
  oldest first, up to 8 MiB, with the oldest lines dropped and counted past
  that (ORB-C17, `eon-u5bvd.2`). Orbit's management protocol moves to generation 7; windows started
  before this change keep their own supervisor and Orbit runs, as with every
  management change, and EONW is unchanged.

## v0.1.16 (2026-11-05)

- Install from `github:Yazelix/eon/main`, which always holds the latest
  release, or from `github:Yazelix/eon/edge` for fixes before they are
  released (`eon-8lycf`). Both update in place with
  `nix profile upgrade --refresh eon`; open a new window afterwards, since
  windows already running keep their version until closed. Tags such as
  `v0.1.12` name one exact release and never update: move a tag install once
  with `nix profile remove eon`, then
  `nix profile add --refresh github:Yazelix/eon/main`.
- Fixed: Tab completion after `cd` in managed Nushell listed the startup directory's entries
  (issue #4, `eon-gkeae`).
- The Eon Bar's quota pace colours are less forgiving and end in a true red
  (`eon-w1h7c`). A window that would run out a twentieth of a window before
  its reset is yellow, a tenth orange, and a quarter or more full red, where
  full colour used to wait for half a window. The red is a saturated
  rgb(255, 59, 59) instead of a light coral, at 5.5:1 on the bar; RAM and disk
  chips at their red level use it too.
- A click outside the shortcut viewer (Alt+/) closes it, as Escape does
  (`eon-gl1xo`, VEN-C20). The click does nothing else: it does not focus,
  select, paste into or open a link in what lies under the viewer. A click
  inside the viewer keeps it open.
- `eon pane send` refuses with `person-typing` (exit 5, nothing sent) while
  a person is typing in the target. `[agents] send_typing_quiet_ms` defaults
  to 2000; 0 disables it and `--force` bypasses only this check. If the paste
  succeeded but Enter is refused, exit 1 with `enter: false`; do not repaste
  (`eon-buys1.2`, EON-C36). EONW v32 and Eon 0.1.16 require old windows to
  restart before this build's CLI can control them; live terminals keep running.
- Choose quota chips individually in `[bar] widgets` with `codex_quota_5h`,
  `codex_quota_7d`, `claude_quota_5h`, `claude_quota_7d` and
  `claude_quota_scoped`. All five are listed by default. Leave out
  `claude_quota_scoped` to hide chips such as Fable; workspace JSON keeps all
  readings. Unknown widget names warn and are ignored (`eon-8r9a4`).
- Alt+Shift+1 through Alt+Shift+9 show the first through ninth workspace, and
  Alt+Shift+0 the tenth, in `eon workspaces` order (`eon-hbpkq`, EON-C33, VEN-C8). A
  position with no workspace does nothing. `[workspace] number_keys = false`
  leaves those keys to the terminal, and a popup configured on one takes it.
- When Eon is slow to answer, the window says so instead of freezing
  silently (`eon-8wh7h`, VEN-C8). After two seconds without an answer the
  status line shows "Eon is slow to answer.", and the next answer clears it;
  nothing else in the window changes. When Eon cannot be reached the window
  shows "Cannot reach Eon.", and when it stops answering, "Eon is not
  answering.", instead of raw system text such as "Resource temporarily
  unavailable (os error 11)", which now goes to Eon's log.
- Alt+Shift+S twice switches to the previous workspace (`eon-vhhon`,
  EON-C33, EON-C10): in the Workspaces picker its own key works as Enter,
  showing the highlighted workspace, instead of closing the picker. Esc and
  Ctrl+C still close it.
- Closing Commands, Workspaces or Anima, by key or with `eon popup hide`,
  returns to the popup it covered (`eon-knowp`, EON-C33, EON-C10). Switching
  workspaces from the picker over the Agent popup and back, or Esc in the
  picker, showed the tab's pane instead of Agent.
- Closing a tab, pane or workspace stops its terminals together, under one
  shared five-second bound, instead of one at a time (`eon-8wh7h`, EON-C8).
  The window and `eon` commands waited while the stops ran; a tab of
  programs slow to exit could hold them past six seconds, and the window then
  showed "Cannot read Eon workspace response header". If a stop fails, Eon
  still stops the close's other terminals; only the terminals whose end it
  could not confirm stay in the tab.
- `eon edit` and Enter on a text file in Files open your configured editor
  (`eon-ecupy`): `[editor] command`, a direct argv such as `["nvim"]`, runs
  with the file's path appended. The default, `["hx"]`, is Eon's packaged
  Helix. Each edit reads the setting again; an editor missing from the
  terminal PATH fails the edit with `edit-command` instead of falling back to
  Helix.
- Picking a folder in quick search, or pressing Esc there, no longer shows a
  frame of Files' Yazi before the tab's terminal (`eon-61efs.1`). Eon
  Desktop now learns of workspace changes from Eon's event stream instead of
  waiting for its next 250 ms check, and Eon writes a change's events before
  answering the command that made it.
- Ctrl+X in the Workspaces picker (Alt+Shift+S, Commands > Switch workspace)
  closes the highlighted workspace after the same confirmation as
  `eon workspace close`, then lists the remaining workspaces again
  (`eon-p7omw`).
- The Project directory picker and the Files popup are one Yazi per tab
  (`eon-quick-search-parity-23y9.2`). A fresh window, a new tab (Alt+Shift+T,
  `eon tab create`, `eon workspace new`) and Alt+Z show the tab's Files on
  quick search; Alt+Shift+Y shows Files; each key hides it again when its own
  screen is already shown. Using a folder, with Enter in quick search or
  Alt+Enter in Files, starts a new tab's first terminal there, and closing
  the popup starts it at the tab's starting directory; either way the same
  Yazi stays as the tab's Files. `eon tab directory` on a new tab still
  waiting for its directory uses it the same way. The "other windows running"
  notice moves to quick search's header, and Alt+Z's default label is now
  "Quick search". The separate picker and its own Yazi keys are gone.
  Files is always Eon's packaged Yazi: `command`, `enabled = false` and
  `keep_alive = false` under `[popups.files]` are now ignored with a warning;
  move a custom Yazi to its own popup, such as `[popups.yazi] command =
  ["eon-yazi"]`.
- EONW moves to v31 and Eon to 0.1.15 (`eon-quick-search-parity-23y9.2`).
  v31 gives a new tab the tab's Files popup instead of a Project popup and
  drops the picker's own request. As with every EONW change, this `eon` lists
  a window started by an earlier Eon as incompatible and refuses its
  workspace commands with the usual other-version failure; older windows
  remain attachable and stoppable through the recorded `eon` that started
  them.
- Files has new keys (`eon-quick-search-parity-23y9.3`). In quick search (Tab),
  Enter uses the highlighted folder for the tab and Tab moves Yazi there; in
  Yazi, Alt+Enter uses a folder, Enter opens, and Esc closes Files after
  leaving any visual mode, selection, filter, find or search; Ctrl+C does the
  same instead of closing a Yazi tab. Z, q and Q no longer search or quit.
  Browsing and searching no longer write Zoxide history: a folder used for a
  tab, from Files or `eon tab directory`, adds exactly one visit as Zoxide
  records it (by default not for the home directory), unless
  `[shell] zoxide = false`. New `eon popup hide POPUP` hides a popup as its
  window's dismissal would: a keep-alive popup keeps running, a transient one
  stops.
- EONW moves to v30 and Eon to 0.1.14 (`eon-ciwn.6`). v30 carries the
  workspace event subscription that `eon events` will use (EON-C39); no
  command uses it yet, though supervisors serve it (`eon-ciwn.7`). As
  with every EONW change, this `eon` lists a window started by an earlier Eon
  as incompatible and refuses its workspace commands with the usual
  other-version failure; older windows remain attachable and stoppable
  through the recorded `eon` that started them.
- `eon --skill` prints the `eon` agent skill that this build ships, so an
  agent in an Eon terminal can learn the CLI with no setup, and `eon --help`
  lists it and ends with `Agent? Run eon --skill to learn how to work in Eon.`
  (`eon-ivge0`).
- Closing the Eon window, with the desktop's close-window key or the window's
  close button, quits it as Alt+Shift+Q does instead of detaching: an idle
  window quits at once, and while a terminal runs something the quit prompt
  asks first; closing again leaves the prompt open. Alt+Shift+D is the way to
  keep terminals running, and the Shortcuts viewer now lists it as "Detach:
  hide the window, keep terminals running". eonbase windows still detach on
  close, and so does a window whose supervisor does not answer or that failed
  to stop. A Venus crash, a lost connection or the compositor exiting still
  keeps every terminal, and so does logging out of a desktop that ends the
  session without closing windows first, such as GNOME or COSMIC. A desktop
  that closes each window at logout, such as KDE Plasma, quits an idle Eon
  window and shows the prompt on a busy one; there, press Alt+Shift+D before
  logging out to keep its terminals (`eon-7cf0y.16`).
- A newer `eon` stops and quits windows that an Eon build with another EONW
  started, through the `eon` that build recorded; `eon quit` lists only stop
  commands that work. Human-mode errors, `eon generations` and `eon windows`
  print quotes, backslashes and line breaks as written, so a command they name
  can be pasted (`eon-7cf0y.9`).
- Security: Helix that Eon starts no longer runs a repository's own Steel
  configuration. When a repository held both `.helix/helix.scm` and
  `.helix/init.scm`, opening Helix there from Eon (`hx`, `eon edit`, Files)
  ran them as you, so an untrusted clone could run any command. Eon's Helix
  now loads its Steel configuration only from `$(eon config-dir)/helix/`,
  where your own `helix.scm` and `init.scm` still load, and does not start
  when that root's path is not valid UTF-8 (`eon-2yj90`).
- `echo hi | eon pane send p1 --enter`, without `--stdin`, fails with
  `unread-stdin` (exit 2) and sends nothing, instead of pressing Enter alone
  and dropping the piped text. Text from a file or socket on standard input
  fails the same way. A terminal, `/dev/null`, an ended input, or a pipe or
  socket still empty after 100 ms is not read, so `--enter` alone still
  presses Enter. A loop that presses Enter in several panes, such as a
  Nushell `each` or a bash `while read`, can hand `eon` its own input; give
  that command empty input (`null | eon ...` in Nushell, `</dev/null` in
  bash), as the refusal says (`eon-zuidu`).
- `eon pane --help`, `eon pane send -h` and the same after every other command
  family print only that family's or command's lines of `eon --help`, instead
  of failing as an invalid command; `eon focus --help` looked for a target
  named `--help` before. An unknown family or command still fails with exit 2,
  and `eon anima --help` still shows Anima's own help. A name or text that is
  itself `--help` goes after `--`, as in `eon workspace rename -- --help`
  (`eon-xubt`).
- Alt+Shift+Q quits the window, asking first while a terminal runs something:
  the prompt names the busy terminals, Enter quits, Esc cancels and
  Alt+Shift+D detaches instead. The Shortcuts viewer lists it as "Quit: close
  the window, stop its terminals" and the hints bar shows `quit`
  (`eon-7cf0y.3`).
- The Eon Bar starts with the Eon logo, in its own colours and just shorter
  than the tab pills, before the tabs. The `?` button is a circle as tall as
  the pills, the `EON <version>` label sits between `?` and `×` whatever its
  place in `[bar] widgets`, and the logo and `×` sit as far from the window's
  sides as the bar's centre is from its top, with the same space between the
  logo and the first tab. The logo shows whatever `[bar] widgets` lists. On a
  narrow window it hides first, leaving room for a chip for each window each
  provider's latest read reported and for each reading, all at their widest,
  so changing values and window resets never show or hide it (a provider's
  quota first appearing or going away, or a read finding a window gained or
  lost, may, once), and it hides whenever the tabs would not all fit beside
  it, however wide the window.
  Nix derives the icon from `assets/eon.png` (EON-C1, EON-C3, EON-C32;
  `eon-369s`, `eon-nfrbn`).
- The bottom hints bar leaves more room on narrow windows: the `next agent`
  and `previous agent` hints are gone (Alt+G and Alt+Shift+G still work and
  stay in the Shortcuts viewer), the move hints read `mv tab` and `mv pane`,
  and the column hint reads `+col` (`eon-x0edg`).
- `eon config-path` prints the full path of the settings file, `config.toml`,
  whether or not the file exists yet, so `hx $(eon config-path)` opens it. The
  new `eon config-dir` prints the configuration root, which `config-path`
  printed before; scripts that read the root from `config-path` move to
  `config-dir`. Both create the root when it is missing, and `eon --help`
  names `config.toml` (`eon-wt5v8`, `eon-hb4zp`).
- A new window's first directory picker says when other Eon windows still run,
  naming them (`eon-7cf0y.7`).
- Holding a drag selection above a pane's top row, over the Eon Bar or a pane
  above, keeps extending the selection into history, as it already did with
  the pointer in the top row. On Wayland this also holds with the pointer
  outside the window; macOS is not yet checked (`eon-5uw0`).
- `eon quit` asks first only while a terminal of the window, other than the
  one running it, runs something other than its idle shell, and names those
  terminals in window language: `Quit this window? It stops 3 terminals; 1
  still running: p2  cargo build. [y/N]`, or `Quit window NAME?` outside Eon.
  While nothing runs it quits without asking. The Files and Git popups never
  count; the Agent popup does. Eon does not see a shell builtin or a background
  job of an idle shell. `eon workspace --json`, `eon generations --json` and
  the generation inventory in `eon windows --json` carry the busy terminals as
  `busy`, and human output prints one `busy` line per terminal.
  EONW moves to v29 and Eon to 0.1.13 (`eon-7cf0y.12`); older windows remain
  attachable and stoppable through the recorded `eon` that started them.
- Fixed: an Eon started from a Claude Code or Codex shell no longer gives its
  terminals that agent's command settings. A bare `git commit` there got
  Claude Code's `GIT_EDITOR=true` and an empty message, and Codex's
  `NO_COLOR`, `PAGER=cat` and the like turned off colour and paging. Eon
  removes each only with the agent's exact value and marker, so a different
  value you set yourself passes through; the same value set on purpose is
  removed too, so set it in your shell configuration or the command. Codex's
  forced `C.UTF-8` locale gives way to your desktop session's `LANG`,
  `LC_CTYPE` and `LC_ALL` from the systemd user manager, or, without one,
  keeps `LANG=C.UTF-8`. Eon also removes Claude Code's
  `CLAUDE_CODE_HOST_WORKTREE` pair, as it removes the other session names.
  EON-C9 lists them. Only supervisors started after the update remove them
  (`eon-yxo2y`).
- Fresh Nix installs no longer fail when an upstream Helix grammar repository
  disappears or goes offline. Pinned grammar downloads try hash-verified
  Yazelix-owned archives first, with upstream as a fallback (`eon-5y25o`).

## v0.1.12 (2026-11-02)

- Set `[terminal] cursor_trail_duration = 0` to turn the cursor trail off in
  new or reopened Eon and eonbase windows. Cursor colors and outlines stay the
  same; the default remains `1.5` (`eon-configurability-qkq8.6`).

## v0.1.11 (2026-11-02)

- Bundle Helix's pinned cylc grammar source so its deleted upstream repository
  cannot break fresh Nix installs (`eon-5y25o`).
- On Linux, every time an Eon window detaches, by closing it or with
  Alt+Shift+D, a desktop notification names the window, says how many
  terminals still run and offers Quit, which asks once more and then stops
  that window. Without notification buttons, it names the command that stops
  that window from a shell outside Eon. It replaces the once-per-user notice
  and never takes focus (`eon-7cf0y.2`).
- Fixed: when an agent's shell starts Eon, such as `eon` run by Claude Code,
  Eon removes a fixed list of agent session, nesting-marker and credential
  names from its terminals, popups, Venus and quota reader. Claude Code started
  in such a terminal read the inherited `CLAUDE_CODE_CHILD_SESSION` and saved
  no transcript, so `--continue` and `/resume` found nothing, and the launching
  session's messaging token reached every process. EON-C9 lists exactly which
  names Eon removes; agent settings such as `CLAUDE_CONFIG_DIR` and API keys
  pass through. Only supervisors started after the update remove them; closing
  and reopening a window, reattaching it, or recovering it keeps the old
  environment (`eon-geigu`).
- `eon quit` ends the window you are in without a window ID: run in any Eon
  terminal it stops that terminal's window, and outside Eon it stops the only
  running window, or lists them when several run. `eon quit --all` stops every
  window, the default one included. Commands > Quit this window runs `eon quit`
  (`eon-7cf0y.1`).
- Each window carries a running-windows summary, available as `running` in
  `eon workspace --json` and as `running` lines in human output. It names this
  window and the other running windows, their generations, supervisor start
  times and live terminal counts. `eon generations --json` and the generation
  inventory in `eon windows --json` include `name` and `started_at`.
  EONW moves to v28 and Eon to 0.1.11 (`eon-7cf0y.4`); older windows remain
  attachable and stoppable through the recorded `eon` that started them.

- Fixed: Eon windows and generations from this release on share one Claude
  quota read every five minutes when the shared schedule is usable; otherwise
  each keeps its own schedule. After Claude's usage endpoint refuses a read (as
  when Anthropic rate-limits it) Eon waits 30 minutes before trying again,
  then one hour after a second refusal and two hours after each later one,
  until a read succeeds; `claude_quota_failure` names such a refusal
  `provider_error` instead of `exit_status` (`eon-agsni`).
- Claude's model-scoped weekly window, such as CodexBar's `Fable only`, shows
  as its own Claude chip after the unscoped ones, labelled with its scope
  (`Fable 3d/7d 60%`); `[bar] widgets`' `claude_quota` covers it. `eon
  workspace --json` carries each quota window's `scope` (null when unscoped)
  and, as `codex_quota_failure` and `claude_quota_failure`, when and why the
  provider's last quota read failed, until a read succeeds. EONW moves to v27
  and Eon to 0.1.10, so after a profile refresh, windows started on v26 need a
  restart before the CLI controls them. An older Eon ignores a stored Claude
  reading that holds a scoped window until its own read succeeds.
- Alt+H, Alt+J, Alt+K and Alt+L are reserved for moving focus. A popup
  configured on one of them still loads but gets no key, and Eon logs a
  configuration warning naming the popup and the key, so an older
  `config.toml` keeps starting Eon (`eon-0gllz`).
- The bottom hints bar is shorter: one `focus` hint joins tab and pane focus
  and tab-by-position keys (`H/L · K/J · 1..9` under Alt), and create hints
  read `+pane`, `+column`, `+tab` and `+window`. Shortcuts and screen readers
  keep the full action names.
- Fixed: the Claude quota chip stopped updating and showed its last reading as
  `old` once Claude reported only a weekly limit, which CodexBar returns twice.
  Eon now reads an exact repeat as one weekly window and still rejects two
  differing windows of the same length (`eon-8jdmw`).

- The Eon Bar shows `DISK 80%`, the used share of the filesystem holding your
  home directory, after RAM by default, refreshed every 30 seconds. Hover and
  accessibility give its size, mount point and free space. It turns orange from
  85% use and red from 95%, saying `filling up` or `nearly full` in words.
  `[bar] widgets` accepts `disk`, and `[bar] disk_path`, `disk_warning_percent`
  and `disk_critical_percent` set the measured path and the levels (EON-C32
  amended).
- Deprecated: `[bar] show_version`, replaced by `[bar] widgets`. A leftover
  v0.1.1 `show_version` opens its window again instead of stopping the load:
  Eon reads it as `[bar] widgets` and logs one warning naming the replacement,
  without rewriting `config.toml`. `show_version = false` shows the built-in
  widgets without the version and `true` shows them all; when `widgets` is set
  too, it wins and `show_version` is ignored with a warning. Eon removes the
  alias only once the migration floor passes v0.1.2.

- Migration floor: v0.1.1, the oldest release whose configuration Eon keeps
  loading.

- The Eon Bar's CPU and RAM chips colour when the machine is under load: RAM
  turns orange from 80% use and red from 90%, and CPU turns orange while the
  2-second use it shows is 90% or more. Hover and accessibility say why in
  words, and for CPU also give the average over the last 30 seconds, such as
  `45% on average over the last 30 seconds`. `[bar] ram_warning_percent`,
  `ram_critical_percent`, `cpu_warning_percent` and `cpu_average_seconds` set
  the levels and the averaging window (EON-C32 amended).

- EON-C35 (`eon pane read`) and EON-C36 (`eon pane send`) become Proven on
  x86_64 Linux Wayland, and EON-C11's amendment (only the window's own Venus
  attaches to its terminals) is proven: on an isolated installed Eon, an agent
  script in one pane read and sent to panes in hidden tabs and workspaces and
  to a hidden popup without changing what the window showed or the desktop
  focus, submitted prompts to Claude Code and Codex, and another process could
  not attach to a hidden terminal. Behavior is unchanged
  (`eon-agent-parity-a9g0.19`). Both contracts and `docs/USAGE.md` no longer
  say that a terminal on an older Orbit answers `terminal-unavailable`: a
  supervisor that speaks another EONW version is answered with
  `supervisor-unavailable`, exit 4, as before.

- `eon pane send TARGET [--enter] [--stdin] [--json] [-- TEXT]` pastes up to
  64 KiB of text into a pane or popup in any workspace of the window, bracketed
  when the program asked for bracketed paste, and with `--enter` presses Enter
  after `[agents] send_enter_delay_ms`. It refuses control characters, and a
  line break when the program has not enabled bracketed paste, sending
  nothing. Selection, the shown workspace and popup, and focus stay as they
  are. `[agents] terminal_access = "none"` refuses it.

- `eon pane read TARGET [--json]` prints the visible text of a pane or popup in
  any workspace of the window, shown or hidden, and changes nothing the window
  shows. `--json` adds the target, the calling terminal, the screen, its size,
  title, directory and revision. `[agents] terminal_access = "none"` refuses
  it.

- New `[agents]` settings: `terminal_access = "window"` (or `"none"`) decides
  whether `eon pane read` and `eon pane send` may reach the window's terminals,
  and `send_enter_delay_ms = 300` is the wait before `eon pane send --enter`
  sends Enter. EONW moves to v26 and Eon to 0.1.9, so after a profile refresh
  a window started from an older build needs one restart before the new `eon`
  can control it.

- Ctrl+Tab and Ctrl+Shift+Tab select the next and previous tab, wrapping
  around. They no longer reach the terminal; a configured popup on either key
  takes it.

- Only the Venus that Eon starts for a window can attach to that window's
  terminals. Another program that connects to a terminal's socket is refused as
  busy and cannot see its screen or type into it.

- Codex quota shows one chip per window, like Claude.

- Two-cell emoji, including flags, joined families and VS16 hearts, prefer the
  platform colour emoji font even with configured terminal fonts or bold text.
  Eon includes Noto Color Emoji on Linux; macOS uses Apple Color Emoji.

- Alt+Q opens an attention inbox across every workspace, with All, Needs input,
  Error and Finished filters and keyboard, pointer and accessibility navigation.
  Selecting a row jumps to its agent and shows its workspace. `FocusAttention`
  accepts a tab of any workspace of the window; stale targets leave focus and
  the shown workspace unchanged.

- Emoji flags, skin tones and ZWJ sequences such as 👍🏽, 🇯🇵 and 👨‍👩‍👧 show
  as one emoji two cells wide, also after `reset`. Terminals already running
  when Eon is updated keep the old widths until those terminals are restarted.

- `eon workspace --json` and workspace action replies include the window's
  `attention_queue` in Alt+G order, with workspace, tab and target IDs and each
  terminal's full attention record. EONW moves to v25 and Eon to 0.1.8, so
  after a profile refresh a window started from an older build needs one
  restart before the new `eon` can control it.

- `eon workspace` names its calling terminal, tab and pane or popup in JSON
  `caller` and a human caller line. Eon packages an agent skill with documented
  manual install and optional session-start hooks for Claude Code and Codex.

- `eon workspace --json` and workspace action replies include each terminal's
  full agent attention record and the Codex and Claude quota readings. All
  JSON times are Unix milliseconds. Human output is unchanged.

- `eon tab create [--json] [--no-focus] --directory DIRECTORY [-- COMMAND [ARGS...]]`
  starts a tab at DIRECTORY without the picker, with the default pane or an
  exact command requested from an Eon terminal. `--no-focus` preserves the
  active tab, selected panes, shown popup and desktop focus. EONW moves to v24
  and Eon to 0.1.7, so after a profile refresh a window started from an older
  build needs one restart before the new `eon` can control it.

- CLI confirmations without a terminal now exit 1 with `not-confirmed` when
  no yes is read, including end of input. A piped yes still confirms; declining
  at a terminal still prints the cancel note and exits 0.

- Agent attention: an agent that reports done, or idle, while processes it
  started in its terminal still run shows as waiting on background work
  instead of finished or idle, until that work ends. Its tab badge and
  sidebar row show three still dots in the working blue, and screen readers
  name it "waiting on background work". `eon workspace [--json]` and
  `eon workspaces [--json]` report the state as `background`. EONW moves to
  v23 and Eon to 0.1.6, so after a profile refresh the new `eon` cannot
  control a window started from an older build until that window is
  restarted.

- The Eon Bar's quota windows are colored by how sustainable their pace is:
  green while usage is comfortably under pace, a light green right on pace,
  then yellow, orange and red the earlier the window would run out before it
  resets at the current rate. Hovering a chip says the same in words, such as
  "At this pace it runs out about 1d18h before reset". Stale readings, windows
  without a reset time and windows in their first tenth, unless already used
  up, keep the plain color.

- Agent attention: an agent that is working again shows as working in the
  sidebar, even when an older finish on the same terminal was never looked at.
  Before, that finish's green check covered the spinner until you focused the
  terminal. Work the program reports after a finish now counts that finish as
  seen, so its check does not come back when the work stops. A finish reported
  after the work still shows. Errors and needs input are unchanged.

- The working attention badge, on tabs and in the agent sidebar, is now
  braille dots stepping through ⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏ ten times a second, one cycle a
  second, instead of an open arc turning five times a second. Set
  `[workspace] animate_working_badge = false` to keep it still at ⠋; without
  GPU rendering it is always still. The window reads the setting when it
  starts.

- Terminal images: programs that show pictures through the Kitty graphics
  protocol, such as Yazi's image previews, now draw them in Eon's panes and
  popups, between the cell backgrounds and the text. Until an image arrives,
  or when Eon cannot show it, its area shows a faint outlined marker in the
  terminal's text colour instead of staying blank. Images in one window use at
  most 256 MiB of GPU memory; past that, Eon frees images no terminal shows
  and marks the rest. Images that a program sends from a file or shared
  memory and PNG data are not shown, and animations do not play. Yazi's
  previews are proven on the installed product, x86_64 Linux Wayland, in a
  pane and in the Files popup (ORB-C16, VEN-C31).

- Several workspaces in one window (EON-C33) are proven on the installed
  product, x86_64 Linux Wayland. One window held three workspaces.
  Alt+Shift+S switched between them and created one by name; Commands and
  the CLI, including from a terminal inside Eon, created, switched, renamed
  and closed them. Switching never took desktop focus from another window.
  Closing a middle workspace's last tab kept the window. Detach and attach
  came back on the last shown workspace. An agent needing input in a hidden
  workspace badged the workspace label, and Alt+G showed that workspace.

- Agent attention now spans every workspace of a window. Alt+G and Alt+Shift+G
  walk agents in hidden workspaces too, and jumping to one shows its
  workspace; a finish or error in a hidden workspace stays unseen until you
  show that workspace with that terminal focused. The Workspaces picker
  (Alt+Shift+S) lists workspaces most recently shown first, so Alt+Shift+S
  then Enter returns to the previous one, and marks one that needs input
  ` · needs input`. The Eon Bar's workspace label shows a needs-input badge
  while another workspace needs input. `eon workspaces [--json]` adds each
  workspace's `attention` and `recency`. EONW moves to v22 and Eon to 0.1.5,
  so after a profile refresh the new `eon` cannot control a window started
  from an older build until that window is restarted.

- A small touchpad scroll of less than one row at live output no longer leaves
  an old history row drawn at the terminal's top edge while a program keeps
  printing; the edge follows the output, refreshed about every 50 ms.

- A terminal scrolled into history with less than one row of scroll left over
  no longer keeps drawing a stale row at its edge when a long burst of output
  drops the oldest history and moves the view; the edge is refreshed about
  every 50 ms.

- A popup you configure on a built-in popup's default key now takes that key
  instead of failing to load; the built-in popup stays in Alt+/ under its
  default key as "overridden by" yours. `keybinding = ""` leaves any popup,
  Project included, without a key. `eon workspace --json` entries add
  `overridden_by` and `default_keybinding`, and an entry's `keybinding` can be
  `null`; the text form shows `key=none`. EONW moves to v21 and Eon to 0.1.4,
  so after a profile refresh the new `eon` cannot control a window started
  from an older build until that window is restarted.

- When a terminal's Orbit worker dies, its Orbit log names how the worker
  ended, such as `signal: 9 (SIGKILL)`, with the terminal's session and run,
  instead of nothing.

- A program in an Eon terminal reads the pane's text area, without its
  padding, from the terminal's pixel size, and gets answers to the size
  queries CSI 14t, 16t, 18t and 19t and a size report when it turns on mode
  2048, so programs that size images from cell pixels, such as Yazi, match
  the terminal's cells.

- With a screen reader running, Venus no longer exits when the active tab has
  no panes and shows nothing, such as a tab left with only a dismissed popup.

- Extended terminal backgrounds reach the pane's title line, filling the band
  below it under the existing title text, cutout and outline. Primary-screen
  exceptions still apply; background mode, popups, zoom and frameless mode keep
  their header backgrounds. The pane ID there stays as bright as the name
  whenever a dimmer ID would be hard to read on that band.

- One window can hold several workspaces, managed from the CLI:
  `eon workspaces [--json]` lists them, and `eon workspace new [--name NAME]
  [--no-focus]`, `eon workspace switch WS`, `eon workspace rename [WS] NAME`
  and `eon workspace close WS` add, show, name and close one, where WS is a
  workspace ID such as `w2` or its exact name. Closing a workspace's last tab
  while others remain closes only that workspace.

- While a window holds several workspaces, or its one workspace has a name,
  the Eon Bar starts with a label naming the shown workspace and its position,
  as `notes 2/3`; clicking it opens the Workspaces picker. Closing the last tab
  while other workspaces remain asks first too, in the window and from
  `eon tab close` or `eon pane close`, with "This closes workspace NAME and
  stops N terminals" instead of "This quits the window".

- Alt+Shift+S opens the Workspaces picker, which lists this window's
  workspaces in window order with their tab counts and the shown one last.
  Enter shows the highlighted workspace, Enter on a name that matches none
  creates it, and Esc changes nothing. `[popups.workspaces]` sets its key,
  label and enablement. Commands gains Switch workspace, New workspace, Rename
  workspace and Close this workspace.

- The CPU chip's tooltip names how many logical CPUs its percentage covers,
  as `CPU use 12% across 16 logical CPUs, over the last 2 seconds`.

- Venus chrome layers separate more clearly: pane, popup, sidebar and chip
  outlines, hover and highlight fills, tooltips, the Shortcuts viewer and
  scrollback pills are brighter, and dimmed sidebar details are easier to
  read. Finished agent badges are leaf green instead of the mint focus color,
  and hint modifiers (A, A-S) are steel blue instead of the error red.

- An unknown configuration key is reported once per supervisor start in its
  log, and no longer printed into each new terminal; `eon-nu` and `eon-bash`
  started other than as a terminal's default shell still print it.

- Tab pills stand out more from the Eon Bar: inactive, hovered and selected
  tabs have brighter fills that step up in that order, and inactive tab
  labels are brighter.

- Popup margins are fixed at 8 logical pixels at the sides and 4 above and
  below. A `[popup]` table in `config.toml` is ignored with the usual
  unknown-setting warning, and `eon config defaults` no longer lists it.

- A popup's outline ends on the same bottom edge as the pane cards and the
  agent sidebar, including while a resize is in flight and with pane frames off.

- Workspace CLI commands follow the calling terminal's own supervisor and
  workspace across compatible builds. `--generation` and `--window` select
  explicit targets, and workspace results identify their generation, window
  and projected workspace.

- Pane labels prefer a pinned name, then the sanitized terminal title, then
  the working directory, with differing-directory context. `eon pane rename`
  and Commands set or clear pins; workspace JSON includes `label` and
  `pinned_name`. Runtime supplies labels over unreleased EONW v20. Pane IDs
  dim when contrast permits; label updates preserve zoom and view state.

- EONW moves to v20 for workspace summaries and workspace requests. Windows
  started with older protocol versions need a restart before a newer CLI can
  control them; workspace UI and CLI subcommands follow in later slices.
  Eon's version moves to 0.1.3 with it, as every EONW change bumps it.

- `eon config defaults` prints the build's configuration defaults as commented
  TOML, or as a nested object with `--json`, even when user configuration is broken.

## v0.1.2

The first release since v0.1.1. EONW moves from version 9 to 19, so a
window started from 0.1.1 needs one restart before the 0.1.2 `eon` command
can control it; `eon --help`, `eon versions` and the window label report
0.1.2.

- Terminal padding extends the nearest edge cell backgrounds by default, so full-screen TUIs fill their panes. `[terminal] padding_color` selects `extend`, `extend-always`, or the previous `background` behavior.

- Zoomed tabs show a zoom-in magnifier after their name; the accessible name
  keeps `, zoomed`, and a missing symbol font falls back to ` · zoom`.

- Card titles have more space below the Eon Bar: the gap to their capital
  letters matches the space above the pills. Pills and controls stay in place;
  the added space yields first on short windows.

- Alt+Shift+Z shows the selected pane alone across the tab, including in a one-column stack. Changing the selected pane, tab or layout ends zoom; a one-pane tab refuses it.

- Unknown `config.toml` keys are ignored with a warning naming the key and file,
  so a newer setting keeps older running builds working. Known settings still
  reject wrong types and values.

- The expanded pane's bottom edge keeps the stack's row spacing to collapsed rows below, within the padding and grid bounds; resizing keeps visible rows clear of strokes.

- A collapsed last pane's label sits in the stack's rounded bottom edge, closing
  it with one line. Columns and the Agents card share that bottom line; a last
  expanded frame ends there inside terminal padding. Fractional-scale resize
  rounding keeps strokes clear of every visible grid. A short, scrolled viewport
  clips a bottom stroke that cannot fit below the grid. Terminal layout and grids
  stay unchanged, as do frameless and popup paint.

- Tab pills and quota, CPU, RAM and clock widgets share one centred height,
  with equal space above and below to the card titles' capital letters. Tabs keep
  their fills; widgets use neutral rounded outlines sized by `[terminal] border_width`.
  The version label and header controls share their centre line. On short windows,
  the top gap yields before the pills shrink.

- The selected pane's outline defaults to 1 logical pixel instead of 2.

- Each pane has its own rounded frame, with collapsed panes showing rounded
  title edges whose corners turn toward the expanded pane and whose sides join
  the next card. The expanded pane stays fully outlined. Popup and Agents titles sit
  in matching top borders. Each column shares one terminal background and opacity
  from its first rounded top edge down to its rounded bottom, including stacked
  title rows and the space between cards. Popup and sidebar fills follow their
  rounded outer edges too; the space above and outside stays opaque frame.
  Terminal grids and pane hit targets stay unchanged.

- `[terminal] border_width` and `focus_border_width` size neutral card outlines
  and title rules, and the selected pane's outline, respectively. Both accept
  1–3 logical pixels, defaulting to 1 and 1. Widths round to whole physical
  pixels with display scale (defaults at scale 1.3: 1 and 1; at scale 2: 2 and 2).

- The selected pane's whole outline uses `[terminal] focus_color`, defaulting to
  violet `custom:#b207fb`. Preset and
  custom colours are supported; F6 keyboard-focus pills stay mint. Frameless
  mode keeps labels without outlines.

- Pane titles sit in thin rules instead of filled header bars, sharing the agent
  sidebar title size. Compact rows leave more space for terminal content; hover
  and keyboard focus highlight the label. Turning pane frames off keeps labels
  and their interaction feedback. Column, popup and agent-sidebar cards share
  the same top edge, except that on a very short window a popup's top edge
  rises to keep one terminal row.

- Orbit host stderr now goes to a private per-terminal log, and Eon's terminal
  failure diagnostics name that file.

- Closing the window while a Project picker can't be stopped no longer ends
  Eon in the background. That picker stays in its tab, Eon logs why once and
  tries again at the next detach, the other pickers are still cleaned, and
  the other tabs keep running.

- The agent sidebar shows where you are: the row of the agent whose terminal
  has keyboard focus, in a pane or the shown popup, takes a thin slate outline.
  Tab headings no longer carry the popup mark; popup rows keep it.

- Closing a tab whose terminal's program is slow to die after it is killed,
  for example on a heavily loaded machine, now waits for the program instead
  of failing like a crash. A program gone within the close's 5-second limit
  closes with the tab as usual; a slower one still makes the close report a
  failure, and its terminal records the stop once the program is gone.

- A terminal whose end can't be accounted for, after it exits on its own or a
  close of it fails, no longer ends the whole window. It stays in its tab, Eon
  logs why once and keeps checking, and the window and other tabs keep running.

- The "Link handed to the desktop handler." and "Link copied." notices go
  away on their own after about 2 seconds, so returning from the browser no
  longer finds them waiting. A notice in the status line no longer stops you
  from hovering or Ctrl+clicking a link.

- Closing a tab no longer ends the whole window when one of its terminals
  fails to stop. A terminal whose Orbit failed and exited without a result is
  closed as an ended terminal. One that still can't be accounted for stays in
  its tab, the close reports the failure, and the window and other tabs keep
  running.

- The working badge on tabs and in the agent sidebar is now a smooth open
  arc that turns, in place of the small segmented ring that was hard to read.
  On a software graphics adapter it shows the same arc, still.

- `eon window attach ID` reopens a detached window after you install a newer
  Eon profile. It presents the window's running generation instead of only the
  new build's, and when the new `eon` cannot present it, it runs the `eon` of
  the build that started the window. `eon attach GENERATION` does the same.
  A window started before this change by a build this `eon` cannot present
  has no such record: the command exits 1 and says that the build that started
  the window can attach or stop it. `eon windows` lists a window whose
  supervisor has ended as ended instead of as a current generation that has
  not started, and workspace commands no longer leave an empty generation
  folder behind for a build that isn't running.

- Alt+G and Alt+Shift+G no longer do nothing when no agent needs attention:
  the window shows "No agent needs attention" and focus stays where it was.
  The notice goes away when you type or click in the terminal, select another
  terminal, or an agent's attention state changes.

- The agent sidebar marks popups: the row of an agent running in a popup
  comes first in its tab and carries a small window mark after the popup's
  name, shown or hidden, and a tab that shows a popup ends its heading with
  the same mark. From another tab you can see which tabs will open on a
  popup.

- A program that prints long links, or text heavy with combining marks such
  as zalgo text, across much of the screen no longer ends its terminal while a
  window shows it. When one screen is too large to send whole, every cell
  still shows its first character; full text comes first and links last, and
  past that limit cells show only their first character, without a link.

- `eon` commands run inside a window, including `pane create`, `edit` and
  agent scripts, keep working after you install a newer Eon profile. Each
  terminal's PATH now puts its own window's build first as `eon`. An `eon`
  from another build, run by path there, that finds no supervisor of its own
  no longer says to run `eon` first: it says to use the terminal's own `eon`,
  and `pane create`, `edit`, `pane close`, `pane move` and `tab move` exit 3.
  `eon`, `eon window new` and `eon versions` typed in a window use that
  window's build too; open the newer build from the launcher or a shell
  outside Eon. Windows started before this change still need a restart.

- Agent attention (EON-C31) is proven on the installed product, x86_64 Linux
  Wayland. In it, Eon follows real Claude Code and Codex sessions through
  working, needs input and finished, and the agent sidebar lists them. Stale
  status dims, Alt+G walks agents across tabs, and an Agent popup running an
  older Claude Code (2.1.293) reads unavailable. Status changes never take
  focus or stop a terminal. The agent sidebar (VEN-C30) is proven there too,
  except compositor blur behind it.

- A program that prints a link whose address is not valid UTF-8 no longer
  ends its terminal while a window shows it. The text shows without the link,
  and the terminal and its program keep running.

- A program that sets an invalid title or working directory no longer ends
  its terminal while a window shows it or Eon watches its title. A title that
  Orbit's terminal cuts at 1024 bytes inside a character, or an OSC 7
  directory that is not UTF-8, now reads as empty, and the terminal and its
  program keep running.

- When Venus renders in software, as in a VM without GPU acceleration, the
  working badge on tabs and in the agent sidebar is a still ring instead of a
  spinner, so an agent at work no longer costs Venus a quarter to a third of a
  CPU core.

- Claude Code rows in the agent sidebar lead with the session's name, so
  agents in one project are easy to tell apart. A session started with
  `claude --name eon-9a`, or renamed with `/rename`, shows `eon-9a`;
  otherwise it shows Claude's session title, or `Claude Code` before it has
  one. Other agents' rows show the title the agent reports, else its app,
  such as `Codex`; rows no longer repeat the tab's folder, which the tab's
  heading already shows. `eon workspace` adds `name=` and `--json` adds
  `"name"` to each terminal's attention: the title its terminal sets. This
  changes the workspace protocol to EONW 19. The updated `eon` cannot manage
  a window started before the update: it reports that the supervisor uses
  EONW 18 and that the Eon build that started it can attach or stop it.
  Restart such a window to use the updated `eon` there.

- Alt+G jumps to the next coding agent that needs attention, and Alt+Shift+G
  to the previous one, whether the agent sidebar is shown, hidden or turned
  off. Agents that need input come first, then errors, then finished agents,
  each oldest first. The shortcut viewer and hints list both keys, and a
  popup configured on either key takes it.

- While the agent sidebar is hidden, Eon Bar tabs show what their agents are
  doing. A corner badge marks a tab whose agent needs input (◆), hit an error
  (✕), finished (✓) or is working (a spinner), including the active tab. A
  badge is dimmed while its status is stale. When tabs overflow, each scroll
  edge shows the most urgent badge hidden past it. Screen readers hear the
  state after the tab's name, such as "needs input". Badges never change a
  tab's width or name, and clicking a badged tab selects it as before.

- `eon pane close PANE`, run from a popup such as Agent or from a pane of the
  same tab, now closes that pane while the popup stays shown. Alt+W under a
  popup, and closing the tab's last pane from there, are still refused.

- Full Eon windows show the agent sidebar on the left, below the Eon Bar, 28
  cells wide; the terminal columns move right to make room. Alt+Shift+H shows
  or hides it without taking focus from the terminal, and the shortcut viewer
  and hints list the key. The sidebar steps aside while the window leaves
  fewer than 80 cells for the terminals, and returns when it is wide enough.
  It lists, in tab order, each tab whose agents report their status, with one
  row per agent: its state, the Claude or Codex icon, its name, title or
  app, how long ago it changed, and the pane or popup it runs in, plus the
  question of an agent that needs input. Click a row, or reach it with F6 and
  the arrow keys and press Enter, to jump to that agent. With no reporting
  agent it explains what will show there. Its card has the pane cards' outline,
  background and background opacity, so desktop blur shows through it.
  `[sidebar] enabled = false` removes it and frees Alt+Shift+H.

- The first time an Eon window detaches, by closing it or with Alt+Shift+D,
  a desktop notification says Eon is still running in the background and how
  to return or stop it. It appears once per user and never takes focus.

- A terminal whose Orbit receives a termination signal now ends on its own; it
  no longer brings down the supervisor and window.

- `eon workspace` shows each terminal's agent attention, such as
  `attention=needs-input app=codex`, each tab's most urgent one, and whether
  the agent sidebar is open (`sidebar open`). With `--json` that is
  `"attention":{"state":"needs-input","app":"codex"}` on panes and popups,
  `"attention_rollup"` on tabs and `"sidebar"` on the workspace, or `null`
  without attention. The states are `needs-input`, `error`, `finished`,
  `working`, `idle` and `unavailable`. An agent's own status text never
  appears there. `[sidebar] enabled = false` turns the coming agent sidebar
  off. This changed the workspace protocol to EONW 18, since followed by
  EONW 19: the updated `eon` cannot manage windows started by an earlier
  build, so stop the ones you no longer need with the old `eon` first.

- Closing the last tab from the window now asks first: Alt+Shift+W, the bar's
  `×` and Alt+W on the last pane show "Close the last tab?" with the
  terminals that will stop. Enter quits, Escape cancels. The new Alt+Shift+D
  closes the window and keeps everything running, as closing the window does;
  `eon attach` brings it back. It works from any state, the prompt included,
  and appears in Shortcuts and the footer hints. `[workspace]
  warning_close_last_tab = false` skips the prompt.

- `eon workspace --json` prints tab directories and terminal endpoints as
  strings, such as `"directory":"/home/you/project"`, instead of arrays of
  byte values. A path that is not valid UTF-8 still prints as a byte array.
  Human `eon windows` prints each window's generations as `eon generations`
  does, instead of their JSON. A terminal whose command fails as it starts
  reports `terminal command exited with status N during startup`, and the
  window's notice wraps onto up to three lines instead of being cut off at the
  window's edge.

- A pane no longer shows `Orbit connection lost: Orbit event queue exceeded
  its bounded capacity` when a program prints a large burst while you scroll.
  Venus waits for its screen to catch up and then shows the latest output.

- A link under a still pointer stays highlighted, with its Open and Copy
  hint, while the terminal prints output, for example while an agent streams.
  `Ctrl+click` on it also opens it during such output, as long as the link
  stays in place.

- Closing the last tab now quits its window, like closing any other tab
  stops that tab's terminals: Alt+Shift+W, the bar's `×`, Alt+W on the last
  pane, `eon tab close` and `eon pane close` all work on it, where they used
  to refuse. Closing the window itself still keeps everything running. Run
  from a terminal, `eon tab close` and `eon pane close` ask first, listing the
  terminals that will stop, unless `[workspace] warning_close_last_tab = false`
  or `--json`. This changes the workspace protocol to EONW 17: the updated
  `eon` cannot manage windows started by an earlier build, so stop the ones
  you no longer need with the old `eon` first.

- `eon pane create --no-focus`, with or without `-- COMMAND`, adds the pane
  without taking focus: the tab's selected pane stays selected and a popup
  you run it from, such as Agent, stays open. An agent can start other agents
  in panes while you keep working with it. Without `--no-focus`, the new pane
  is selected as before. This changes the workspace protocol to EONW 16:
  the updated `eon` cannot manage windows started by an earlier build, so
  stop the ones you no longer need with the old `eon` first.

- Commands (Alt+Shift+M) has a Quit this window entry. It runs `eon stop` for
  the window you are in, lists that window's live terminals and asks first;
  answering yes ends them all and closes the window, and anything else changes
  nothing. In an independent window it stops only that window.

- A new Eon window that starts slowly on a busy machine now gets 30 seconds
  to become ready instead of 5, so Eon no longer closes it with
  `cannot admit Eon Desktop presentation: EAGAIN`. If it still is not ready,
  the error says so: `Venus was not ready within 30s`. While it starts,
  `eon` commands wait for it rather than timing out.

- `eon pane create -- COMMAND [ARGS...]`, run from an Eon terminal, opens a
  new pane in its column running COMMAND, for example
  `eon pane create -- claude "prime, then continue eon-123"`. The command runs
  exactly as given, with no shell. This changes the workspace protocol to
  EONW 15: the updated `eon` cannot manage windows started by an earlier
  build, so stop the ones you no longer need with the old `eon` first.

- A newly started Eon window shows the last Codex and Claude quota readings
  until its own read succeeds, instead of no quota chips. Eon keeps each
  provider's last good reading in `$XDG_STATE_HOME/eon/quota`, shared by all
  your Eon windows; it turns `old` and disappears on the usual schedule.

- Alt+Shift+M opens a Commands popup: search a list of Eon commands, such
  as new tab, move tab, list generations or stop older generations, and press
  Enter to run one for that tab. Each line shows the `eon` command it runs.
  A custom popup already on Alt+Shift+M now collides with it: move one of
  them with `keybinding`, or set `[popups.commands].enabled = false`.

- Alt+Shift+Z zooms the selected pane: its column fills the tab while the
  other columns' terminals keep running out of sight, and the tab's pill gains
  `· zoom`. Pressing it again restores the columns as they were; selecting
  another column or tab, or adding or removing a column, also ends the zoom.
  Shortcut help lists it, as do the bottom hints when there is room. Alt+Shift+Z no longer reaches
  terminal programs in a full Eon window; a popup configured on that key takes
  it in place of zoom.

- The Eon Bar shows Claude's quota as two chips, one for the five-hour window
  and one for the seven-day window, in place of one chip showing both. In a
  narrow window, quota chips now disappear starting with the one closest to
  the tabs.

- Each Eon or eonbase supervisor writes a diagnostic log to
  `$XDG_STATE_HOME/eon/logs` (`~/.local/state/eon/logs` by default): when the
  window starts and exits, its exit code or signal, its error output with a
  crash backtrace, terminals that exit on their own, tab-close timing, and the
  supervisor's own errors. A window launched from the desktop used to leave no
  record of why it closed. Eon keeps the newest 20 logs plus those of running
  supervisors, at most 1 MiB each.

- A quota chip left out of `[bar] widgets` also stops Eon reading that
  provider's quota through CodexBar, from the next window open or reopen.

- Under dead-key layouts such as `us+intl`, `"`, `~` or `^` composed on Space
  with Shift still held now reaches programs that use the kitty keyboard
  protocol without its report-all mode, such as Claude Code. It used to arrive
  as Shift+Space and type nothing.

- `[bar] widgets` chooses which Eon Bar widgets show and in what order, from
  `codex_quota`, `claude_quota`, `cpu`, `ram`, `clock` and `version`, when a
  window opens or reopens. Omitting it keeps today's bar. It replaces
  `[bar] show_version`, which now fails with an error that names
  `bar.widgets`: in place of `show_version = false`, list the widgets you
  want without `version`.

- Terminals run on Ghostty `8c425a7bd`: cursor positioning in origin mode
  and DECRQM reports follow upstream fixes, and terminals answer DECXCPR
  queries.

- `eon window stop all --json` stops every independent window without asking
  and prints one JSON array with each window's ID and its `eon stop all --json`
  results. It used to fail with `invalid Eon window ID "all"`.

- Enter on a text file in the Files popup opens it in a new Helix pane at the
  tab's directory and hides Files; Enter on a folder moves into it. `eon edit
  -- FILE` does the same from any Eon terminal.

- Alt+Enter in the Files popup sets the tab's directory to the hovered folder,
  or Yazi's current one, without moving Yazi; in its search it uses the
  selected result. Popup terminals carry their tab's identity in `EON_TAB`.

- Alt+Shift+Y opens a Files popup: Yazi at the tab's directory that keeps its
  place while hidden and when the tab's directory changes. Tab or Z searches
  recent folders and Enter moves Yazi there, Shift+Tab shows the hovered
  file's details, and file operations such as delete and rename work. A
  configured `[popups.files]` now customizes this popup, and a custom popup
  already on Alt+Shift+Y now conflicts with it, so move one of the two.

- Changing a tab's directory with Alt+Z or `eon tab directory` no longer
  restarts a running Agent on the next Alt+Shift+L. The agent moves out of its
  popup into a pane of the tab, with its conversation and old directory intact,
  and the next Alt+Shift+L starts a fresh agent in the new directory. The pane
  is selected if the Agent popup was showing or the tab had no panes.

- URLs printed as plain text, such as `http://localhost:5173/` from a dev
  server or a link in an agent's reply, highlight on hover and open with
  Ctrl+click, like links programs mark explicitly. Only `http://` and
  `https://` URLs are detected.
- Keyboard remaps such as CapsLock as Escape (`caps:escape`,
  `caps:swapescape`) work in Eon: Escape, Return, Tab, arrows and other named
  keys follow your keymap, where the remapped key used to send nothing or the
  wrong key. Letter shortcuts still follow key position, whatever the layout.
- Managed Nushell and Bash activate the host's mise when it is on PATH, so a
  project's mise-managed tools and environment work in Eon terminals as in
  your own shell. Set `[shell] mise = false` to turn it off.
- Run inside an Eon terminal, `eon pane create`, `pane close`, `pane move` and
  `tab move` act on that terminal's own tab instead of the active one, so an
  agent in a background tab no longer changes the tab you are looking at. Each
  terminal names itself in `EON_TERMINAL`; a command from a terminal that has
  ended or belongs to another generation changes nothing and exits 3. Use
  `env -u EON_TERMINAL eon ...` for the previous behavior.
- Ctrl+Alt+K/J and `eon pane move up|down` no longer close a popup that
  covers the tab to reorder the panes behind it. Like sideways moves, they
  refuse until you close the popup. Alt+K/J still closes it and selects the
  pane above or below.
- The Eon Bar shows whole-machine CPU and memory use, such as `CPU 12%` and
  `RAM 43%`, before the clock, updated every 2 seconds. Hover them for
  details. When the window is narrow, RAM hides right after the clock, then
  CPU. The readings and the clock use unfilled rounded outlines like the quota chips,
  and the `EON <version>` label moves to the edge, just before `?` and `×`.
- A popup keybinding may now use the key of a built-in Eon shortcut, such as
  Alt+Shift+N or Alt+W, instead of failing to load: the popup takes the key,
  and Alt+/ lists the built-in shortcut as overridden. Only Alt+/ and Alt+0
  through Alt+9 stay reserved.
- The component graph's product ID is `eon` instead of `eon-alpha`, so
  `eon versions` reports `eon x86_64-linux`. The canonical manifest is
  `components/eon-v4.json`. The new build still lists and stops a generation
  started before this change, but it reports that generation's component graph
  as different; reattach it with the build that started it.
- The Eon Bar shows the local time as a 24-hour `HH:MM` clock beside the
  Shortcuts and Close buttons. Hover it for the date and UTC offset. It hides
  first when the window is narrow, and it doesn't appear if Eon can't
  determine your time zone.
- `eon` and `eonbase` commands exit with a documented status per failure kind:
  1 refused or failed, 2 invalid command or arguments, 3 target not found
  (including an unknown `eon window` ID), 4 supervisor unreachable,
  130 interrupted. Structured failures exited 2 and
  every other failure 1; scripts that tested for those values need updating.
  `eon --help` and [Using Eon](docs/USAGE.md#exit-status) list the statuses.
- `eon` speaks only EONW 19. A generation started by an older build that uses
  an earlier EONW is listed as incompatible and can no longer be inspected or
  stopped by this `eon`; stop it with the build that started it.
- `eon claude-statusline` is gone; Claude quota has come from CodexBar since
  EON-C27, so the command only drained old status-line wrappers. The shared
  executable no longer refuses the retired `eonterm` name; any name other than
  `eonbase` runs Eon.
- `eon generations` no longer looks for work started before generations
  existed, and `legacy` is no longer a generation target. A supervisor that
  cannot answer a presentation request is now reported as incompatible
  instead of listed without attach.
- Ctrl+Alt+H/L now moves the selected pane into the column to its left or
  right, landing just below that column's open pane, so Ctrl+Alt+H/J/K/L moves
  a pane in every direction. A column left empty goes away, and at the tab's
  edge a pane from a stack opens a new column, up to four. Moving the active
  tab moves to Ctrl+Alt+Shift+H/L.
  `eon pane move left|right` does the same from the command line.
- Orbit, which keeps Eon's terminals alive, decides its session policy in a
  Bend worker whose laws are machine-checked, beside the Rust host that owns
  the terminal. Terminals, the protocol Venus uses, and how Eon starts Orbit
  are unchanged. Orbit's package adds the worker at
  `libexec/yazelix-orbit/yazelix-orbit-worker` and Bend's Apache-2.0 license
  under `share/licenses/orbit/bend`, and drops the `yazelix-orbit client`
  diagnostic subcommand.
- A terminal whose command exits right away, such as a failing
  `[shell].command`, no longer blocks later terminals in that workspace. New
  panes and tabs used to fail with "cannot create terminal Ready claim ...:
  File exists" until the generation was stopped; Eon now removes the ended
  terminal's leftover record when the start fails.
- The unpublished manual Linux bundle no longer uses Bubblewrap or a user
  namespace, so stock Ubuntu 26.04 can run it without an AppArmor change. It
  ships Eon's closure relinked for the host glibc and now needs glibc 2.39 or
  newer and a host Vulkan driver. Its terminals no longer inherit the
  namespace and no-new-privileges flag that blocked `sudo` and setuid
  programs. `eon-install` accepts only this layout.
- Zoxide's `zi` runs the `fzf` found on the terminal's PATH, which is Eon's
  managed fzf unless the shell puts another first, instead of a second fzf
  build compiled into Zoxide.
- Eon no longer ships Zsh or Fish. The `eon-zsh` and `eon-fish` commands and
  the managed `zsh` and `fish` names inside terminals are gone, and
  `eon versions` lists neither. Nushell and Bash remain the managed shells. A
  configuration with `command = ["eon-zsh"]` or `["eon-fish"]` now fails to
  start the terminal; use `["zsh"]` or `["fish"]` to run the host shell
  unmanaged, without Eon's Starship, Zoxide, Atuin, or Carapace integration.
- Alt+W closes the selected pane and stops its terminal, with no prompt, the
  same way Alt+Shift+W closes a tab. A column whose last pane closes goes away,
  and so does a tab left with no panes or popups. The final tab's last pane
  stays, and closing is refused while a popup or picker covers the tab.
  `eon pane close PANE` does the same from the command line, and
  `eon versions` reports EONW 11. Alt+W no longer reaches terminal programs in
  a full Eon workspace.
- EonTerm is now eonbase: the command is `eonbase`, with the same arguments,
  and the flake package and app are `.#eonbase`. There is no `eonterm` alias.
  To switch, remove the `eonterm` profile element and run
  `nix profile add github:Yazelix/eon/<tag>#eonbase`. eonbase keeps its
  generations under a new runtime directory, so terminals started by `eonterm`
  stay reachable only through that `eonterm` executable until stopped. Its
  default window application ID is `eonbase`.
- The window waits up to six seconds, instead of two, for Eon to answer a
  workspace action. Opening a popup or pane whose terminal starts slowly on a
  busy machine, within Eon's five-second start limit, no longer flashes Eon as
  unavailable. An action that waits behind other slow work, or that stops a
  terminal before starting one, can still exceed the six seconds.
- A tab can show up to four columns side by side, each a pane stack with its
  own live terminal. Ctrl+Alt+M opens a column right of the selected one with
  a new pane in the tab's directory; Alt+M adds a pane to the selected column;
  Alt+H/L move between columns and on into the previous or next tab; clicking
  another column's terminal selects it; closing a column's last pane removes
  the column. Eon refuses another column when one would be narrower than 40
  terminal columns. Ctrl+Alt+M no longer reaches terminal programs in a full
  Eon workspace.
- Pane frames draw each column as its own rounded card, with an even 8-pixel
  gap from the window's sides and between column card areas; popups and the
  Project picker draw as one card. The shortcut hints sit bare in the margin
  below the cards. Everything
  outside the cards takes the top bar's color, so the bar, the gaps and the
  hints read as one frame; with `background_opacity` below 1, only the cards
  stay see-through. The tabs keep the 8-pixel left gap, so the first tab lines
  up with the first column, and share the Eon Bar widgets' centred height.
  Terminals lose the few pixels the gaps take.
- `eon workspace` lists each pane's column and whether it is that column's
  open pane (`column=` and `expanded=`, or `"column"` and `"expanded"` with
  `--json`).
- The Claude quota chip shows how far into each window you are, like the Codex
  chip: for example `4h10m/5h 98% · 5d20h/7d 100%`.
- `eon attach` reopens with the same random cursor color the window had before
  it closed, instead of picking a new one each time. This applies when
  `cursor_trail_color` is omitted or `random`; a new workspace still picks
  again, and `preset:` and `custom:` colors are unchanged.
- Quota chips say `old` only when their last good reading is more than an hour
  old; a failed or rate-limited read no longer marks them old. Old readings
  stay visible for 24 hours instead of one.
- Eon reads Claude quota every five minutes instead of every minute, also
  after a failed read, to reduce rate-limit pressure. Codex quota is still read
  every minute.

## v0.1.1

The first numbered release. Eon behaves as in `linux-alpha-2026-10-14`;
`eon --help`, `eon versions` and the window label now report 0.1.1.

- Eon is now in beta, versioned by number. Every 0.x release is beta, and
  1.0.0 marks the end of beta. Releases bump Eon's version and carry `vX.Y.Z`
  tags instead of date tags; `linux-alpha-2026-10-14` was version 0.1.0.
  Installing without Nix is a later 0.x milestone.

## linux-alpha-2026-10-14

The first tag of this repository. It ships everything listed below and in the
summary that follows.

- Build Orbit, Venus and Eon Runtime from this repository. `eon versions`
  reports `workspace` as their revision; the generation ID on its first line
  identifies the build. Orbit's and Venus's licenses install under
  `share/licenses/orbit/` and `share/licenses/venus/`.

- Retire EON-C22 and EON-C26: the `codex app-server` collector and the Claude
  status-line collector no longer exist, and EON-C27 owns quota collection
  through CodexBar.

## Before this repository

Eon was developed across four repositories until 2026-10-14; their history is
kept in a private archive. In summary:

- The `linux-alpha-2026-09-24` tag shipped the Nix-only x86_64 Linux Wayland
  alpha: terminals that outlive the window, `eon attach`, generations and
  `eon stop`, tabs with launch directories and pane stacks, the Zoxide and Yazi
  directory picker, Git and Agent popups, EonTerm, pinned managed shells
  and tools, configurable typography, opacity and compositor blur, and the
  native Eon Bar, shortcut viewer and Codex quota chip.
- Later `edge` builds added the Anima welcome, `eon anima` and its popup,
  independent windows (Alt+Shift+N and `eon window`),
  bottom shortcut hints, the `EON <version>` label, later tabs starting in the
  home directory, Codex and Claude quota through pinned CodexBar CLI over EONW v9,
  grouped CLI help, the four-click selection ladder, Accelerando glyphs for
  `eon anima accelerando`, screen-reader caret and text geometry, the optional
  `eon-yazelix` binary cache, a pinned `nix develop` environment, and an
  unpublished manual Linux bundle and installer.
