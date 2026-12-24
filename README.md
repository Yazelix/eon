# Eon
<!-- ATTENTION AGENTS: I love you, let's build a better world. -->

Eon is an open-source ([Apache-2.0](LICENSE)) terminal and multiplexer for
working with several AI coding agents at once, on Linux and, as a preview, on
macOS. It replaces the usual stack of terminal, multiplexer and plugins with one
vertically integrated app that's still yours to configure. Run any command-line
agent, such as Claude Code, Codex, OpenCode or Antigravity, next to your shells
and editor. The sidebar shows which agents need you, as long as they report
their status.

[eonterm.com](https://eonterm.com)

## Why Eon

- **It's the multiplexer too.** Tabs, stacked panes and up to four columns side
  by side are built in. Detach the window and your terminals keep running.
- **Popups for your favorite programs.** Files, Git, your editor and an agent
  are one shortcut away in every tab. You can bind your own programs to keys
  too.
- **AI quota and machine widgets.** The bar shows your Claude and Codex quota,
  CPU, memory and disk. Google quota is optional.
- **No modes.** You reach almost every action with a single key combination.
  It's very keyboard driven.
- **Almost everything a human can do, an agent can too.** The CLI is very
  powerful, so agents can open panes, read them and work next to you.
- **It looks amazing.** You get images in the terminal through the Kitty
  graphics protocol (static images for now), and free terminal animations like
  Anima's aquarium and Game of Life.

It's early enough that you can help shape Eon.
[Tell us what feels off](https://github.com/eonterm/eon/issues), especially the
bad parts.

## Get started

### Linux, without Nix

For x86_64 Linux on native Wayland. v0.2.0 is published with a signed installer.

<details>
<summary>Signed installer commands</summary>

The Linux archive and static installer are available as
[GitHub release assets](https://github.com/eonterm/eon/releases), with SHA-256
checksums signed by the Eon release key and GitHub build attestations for the
archive, its source companion, the installer and the checksum file. Your system
needs glibc 2.39 or newer, a Vulkan driver, `curl`, and `ssh-keygen` from
OpenSSH 8.9 or newer ([all prerequisites](docs/MANUAL-BUNDLE.md#execution-and-host-boundary)).

```sh
v=0.2.0
base=https://github.com/eonterm/eon/releases/download/v$v
mkdir -p ~/.config/eon && cd "$(mktemp -d)"
echo 'eon-release namespaces="eon-bundle" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIBOa/SOSVHjSVJiUD3cMiMH+BMeB/87JzMgi+Da8QChX' > ~/.config/eon/allowed_signers
curl -fL --remote-name-all "$base/eon-install-x86_64-linux" "$base/SHA256SUMS" "$base/SHA256SUMS.sig" &&
  ssh-keygen -Y verify -f ~/.config/eon/allowed_signers -I eon-release -n eon-bundle -s SHA256SUMS.sig < SHA256SUMS &&
  sha256sum -c --ignore-missing SHA256SUMS &&
  chmod +x eon-install-x86_64-linux &&
  ./eon-install-x86_64-linux install "$base/eon-$v-x86_64-linux.tar.zst" --signers ~/.config/eon/allowed_signers
```

The `echo` line saves the Eon release public key. The next lines check that
the installer you downloaded matches the checksums that key signed, and the
installer then checks the archive the same way before it installs anything.
With the GitHub CLI, `gh attestation verify eon-install-x86_64-linux -R
eonterm/eon` also confirms that this repository's release workflow built the
file.

The installer prints `Run PREFIX/bin/eon`. Run that path or add its `bin`
directory to your PATH. The installer leaves your shell startup files alone.
The prefix is `$XDG_DATA_HOME/eon/install` when `XDG_DATA_HOME` holds an
absolute path, and `~/.local/share/eon/install` when it is unset, empty or
relative. To update later, set the two `[updates]` keys shown in
[Update](docs/USAGE.md#update), then run `eon update --install`. The
[installer guide](docs/INSTALLER.md) covers a dry run, another prefix,
rollback and removal. The [manual bundle guide](docs/MANUAL-BUNDLE.md) covers
checking and extracting the archive by hand.

</details>

### With Nix

Use Git and Nix with flakes enabled.

**Linux (x86_64, native Wayland)** — latest release from `main`

```sh
nix profile add --refresh github:eonterm/eon/main
```

**Apple Silicon (macOS 14+)** — [preview](#status-and-limits), latest release from `main`

```sh
nix profile add --refresh github:eonterm/eon/main
```

## Demo

![Animated Eon demo: four scripted Claude Code and Codex stand-ins work in two tabs, tabs mark finished agents, the Agent popup opens, and the window detaches and reattaches while they keep running](assets/demo/eon-demo.gif)

*Four scripted agents across two tabs: sidebar badges update, the Agent popup opens, and the window detaches and reattaches while they finish (1280x800).*

## Eon in use

Eon runs locally without a server, an Eon account or built-in chat.

### Finding the agent that needs you

The [Agents sidebar](docs/USAGE.md#agent-sidebar) lists every reporting agent in
tab order with its state (needs input, error, finished, working, waiting on
background work, or idle) and how long ago it changed. Press `Alt+Q` to open
the [attention inbox](docs/USAGE.md#attention-inbox) and filter by status, or
press `Alt+G` to jump straight to the next waiting agent across any tab or
session.

### Getting alerted without agents typing over you

On Linux, full Eon sends a
[desktop notification](docs/CONFIGURATION.md#agent-attention-notifications)
when an agent fails, needs input or finishes outside the pane or popup you are
viewing. Unseen errors and finishes keep their badge in the sidebar and `Alt+G`
queue until your window has focus on that terminal, while a `needs input`
badge stays until answered. Meanwhile, agents inspecting or driving sibling
panes through [`eon pane read`](docs/USAGE.md#reading-a-terminal) and
[`eon pane send`](docs/USAGE.md#sending-to-a-terminal) leave your active tab
and keyboard focus alone. By default, Orbit refuses unforced CLI paste or Enter
while you are typing (within `[agents] send_typing_quiet_ms`, default 2000 ms).

### Screenshots

![Eon at 1280x800 showing three project tabs, the Agents sidebar with four agents in mixed states, quota and system chips in the Eon Bar, and Helix editing Rust](assets/demo/eon-demo-1280x800.png)

*A 13-inch 1280x800 workspace: three project tabs, the Agents sidebar, quota and system chips in the Eon Bar, and Helix editing Rust.*

![Eon showing two side-by-side columns running agents in parallel beside the Agents sidebar across two tabs](assets/demo/eon-demo.png)

*Two side-by-side columns running parallel tasks in one tab while the Agents sidebar tracks four agents across `demo` and `docs` (1280x800).*

## First run

Run `eon`. After a short animation (most keys skip it), pick a directory: press
Enter for a Zoxide match, or Tab to browse with Yazi and Alt+Enter to use a
folder. The picker points you to `eon tutor` once on first launch. A terminal
opens in the directory you choose.

Run `eon tutor` for ten short lessons printed in your current pane. Use
`eon tutor next` to continue, `eon tutor list` to see progress, or `eon tutor 3`
to revisit a lesson. Eon saves progress. `eon tutor --reset` restarts the lessons
without changing your files or sessions. The text also works outside Eon,
including over SSH. See [Tutor](docs/USAGE.md#tutor).

On macOS, the Nix package also includes `Eon.app`. In Finder, use **Go > Go
to Folder** and enter `~/.nix-profile/Applications`, then open `Eon.app`.
Drag the app to the Dock to keep it there. A plain `nix profile` install keeps
the app in your profile. See [distribution](docs/DISTRIBUTION.md#nix-channel)
for Home Manager and nix-darwin integration. No-terminal LaunchServices launch
and running-app reopen on an isolated app copy are covered by the hosted macOS
proof harness, while physical Finder and Dock clicks remain unverified on
physical hardware. [Status and limits](#status-and-limits) lists what remains
unverified, and the [macOS proof](docs/DEVELOPMENT.md#macos-proof-harness)
describes the harness.

| Shortcut | Action |
|---|---|
| Alt+/ | Show every shortcut |
| Alt+Shift+T | New tab |
| Alt+M | New pane in this column |
| Ctrl+Alt+M | New column side by side |
| Alt+H / Alt+L | Column or tab to the left or right |
| Alt+K / Alt+J | Previous or next pane |
| Alt+Q | Attention inbox |
| Alt+G | Next agent needing attention |
| Alt+Shift+L | Agent popup |
| Alt+Shift+J | Git popup |
| Alt+Shift+O | Editor popup |
| Alt+Shift+Y | Files popup (Yazi) |
| Alt+Shift+M | Commands popup: search and run Eon commands |
| Alt+Shift+S | Sessions: switch, create or close a session in this window |
| Alt+Shift+D | Detach: hide the window, keep terminals running |
| Alt+Shift+Q | Quit this window. Closing it or pressing Command+Q on macOS does the same |

Detach whenever you like. To come back or end work:

```sh
eon window attach        # return to your terminals
eon window ls            # list running windows
eon window stop ID       # end one window's terminals
```

`eon --help` lists common commands. Run `eon -h all` for the full index.
`eon versions` lists the components shipped with this build and their revisions.

## Status and limits

v0.2.0 is Eon's first beta, published on 2026-12-22 with a signed Linux
installer.
On x86_64 Linux, a breaking change to a stable command or setting takes a
deprecation release, at least 60 days and a later minor release. Preview and
experimental features may change in any release. See
[Upgrades and compatibility](docs/DISTRIBUTION.md#upgrades-and-compatibility)
for the policy for each release class.

The **Planned** column below records intent only, with no dates or promises.

| Works today | Being wired up | Planned |
|---|---|---|
| Native x86_64 Linux Wayland workspace (`wgpu` on Vulkan): multiple sessions per window (`Alt+Shift+S`), project tabs, up to four columns per tab, persistent Orbit terminals, `Alt+Shift+D` detach and `eon window attach`. [Venus](venus/README.md) uses Rune as its sole native host ([Architecture](docs/ARCHITECTURE.md#product-boundary)). | **Apple Silicon macOS 14+ preview (Nix-only):** [EON-C7](docs/CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos) records the native receipts and open proof. Known gaps are listed below. | **SSH remote workspaces:** a local Eon window driving terminals, editor and agents on a headless Linux server. First milestone after beta ([Remote access](docs/ARCHITECTURE.md#remote-access)). |
| Agents sidebar, attention inbox (`Alt+Q`), `Alt+G` attention walk across sessions, background-work tracking and Linux desktop attention notices (`[attention] notify`). | **Nix-free Linux installer and signed archive:** published with v0.2.0, Eon's first beta. Earlier development archives were checked on Fedora 44 and Ubuntu 26.04 VMs under Sway. The published v0.2.0 archive passed an install and launch check in a Fedora 44 VM. Full release-asset qualification is pending ([installer limits](docs/INSTALLER.md#limits-of-the-published-install)). | **In-place updates and full proof of the 0.x upgrade guarantee ([EON-C37](docs/CONTRACTS.md#eon-c37--upgrades-within-0x)):** the guarantee applies from v0.2.0. Its migration and rollback proof is open. Existing windows stay on their older build after an update. |
| Pinned Helix, Yazi, LazyGit, Nushell, Starship, Zoxide and Anima, with per-tab Files, Git, Editor, Agent, Commands and Scrollback popups plus `eon tutor` lessons. | **Managed agent admission (`eon agent`, Linux preview):** Linux-only CLI for admitting interactive and headless agent runs against live quota and project caps ([Agent commands](docs/USAGE.md#agent-commands), [EON-C40](docs/CONTRACTS.md#eon-c40--managed-agent-admission-and-execution)). Preview: commands, flags and `agent.toml` keys may change in any release. | **Worktree tabs ([EON-C42](docs/CONTRACTS.md#eon-c42--worktree-tabs)):** creating, listing and removing Git worktree tabs directly through `eon tab create --worktree` and `eon worktree`. |
| Eon Bar with Codex and Claude [quota](docs/CONFIGURATION.md#agent-quota) chips (Google opt-in via `agy`), system chips, clock, bottom shortcut hints and `Alt+/` Shortcuts viewer. | **Desk-style agent orchestration workflows (experimental):** multi-agent coordination on top of `eon agent`, slot scheduling and `eon events` for supervising worker fleets from one host. Experimental: workflows and surfaces may change without a deprecation period. CHANGELOG still names each change. | **Full macOS support and notification sounds:** closing Apple Silicon preview gaps (physical Retina, physical Finder and Dock clicks, second display, VoiceOver, macOS notices) and Linux sound playback where compositors mute theme hints. |
| Scriptable `eon` CLI (`eon session --json`, `eon pane read`/`send`, `eon events`, `eon keys`, `eon update --check`/`--install`, `eon window reload`, `eon import nova`) and embedded `eon --skill`. | **Full desktop re-proof:** installed checks cover headless Sway and a brief COSMIC launch. Full COSMIC proof remains pending. | **Schema-aware config editing ([EON-C44](docs/CONTRACTS.md#eon-c44--configuration-schema-and-named-key-editing)) and verified tutor checks:** named-key editing through Ratconfig and optional verification for `eon tutor`. |
| Nix installation (`main` and `edge`, each with a `#no-helix` variant), plus `eonbase` standalone exact-command terminal (Nix-only). | **Bounded Orca qualification:** native reader observation remains pending ([EON-C8](docs/CONTRACTS.md#eon-c8--durable-tab-and-pane-workspace)). | **1.x stability promise ([EON-C28](docs/CONTRACTS.md#eon-c28--1x-stability)):** applies only once Eon reaches 1.0. |

Earlier desktop proof covers COSMIC and private Sway. In this
repository, installed checks cover private headless Sway and a brief COSMIC
launch. Full desktop proof and bounded Orca
[reader qualification](docs/CONTRACTS.md#eon-c8--durable-tab-and-pane-workspace)
remain pending. Other compositors, non-systemd hosts and proprietary NVIDIA
drivers are unproved. Restarting the machine ends live terminals.

Screen readers cannot read terminal text, caret or selection. Reader
qualification of v0.2.0 is pending for chrome names and actions, link Open/Copy
actions and bounded failure notices.

**Linux without Nix:** earlier development archives were checked on Fedora 44
and Ubuntu 26.04, in virtual machines with software rendering under Sway. The
published v0.2.0 archive passed an install and launch check in the same kind of
Fedora 44 virtual machine. GNOME, KDE and COSMIC sessions, physical GPUs and
other distributions with glibc 2.39 or newer are expected to work but are not
yet tested from the archive. Reports are welcome. The archive leaves out
eonbase, which stays Nix-only. The installer guide lists
[every limit](docs/INSTALLER.md#limits-of-the-published-install).

**Mac (preview):** The release channel includes the Nix-only Apple Silicon
preview. Earlier builds have observations on macOS 15, 26 and 27,
including a scale-2 HiDPI mode. Hosted Apple Silicon CI builds the native
package and runs the workspace tests. The macOS proof harness records scale-2
HiDPI mode and virtual-display captures when Screen Recording is available,
LaunchServices and Dock lifecycle, keyed input when Accessibility is granted,
and AppKit IME, caret and GPU device-loss recovery harness checks. All
observations apply to their recorded builds. Full support and stability
guarantees remain outside the preview.
Known issues:

- A detached window keeps running without a notice. Find it with `eon window ls`.
- CJK text may look uneven on a non-Retina display.
- With stock macOS fonts, stacked accent marks may not show, and a long notice
  may be cut off at the window edge.
- Unverified on physical Apple Silicon hardware for v0.2.0: Retina panel visual
  sharpness, physical Finder and Dock clicks, live VoiceOver reading,
  multi-display dragging and physical trackpad momentum feel.
- Also unproved: how the app switcher shows Eon, Claude Code in the agent popup,
  and window translucency beyond one rented Mac.

On Linux, full Eon sends desktop notifications for agent errors, needs-input
prompts and finishes outside the viewed pane
([Agent attention notifications](docs/CONFIGURATION.md#agent-attention-notifications)).
COSMIC and mako currently display them without playing the requested sound, and
macOS desktop notifications remain open.
[EON-C7](docs/CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos)
has the full list of Mac gaps. Intel Macs are out of scope. Mac reports are
welcome: [open the macOS preview feedback form](https://github.com/eonterm/eon/issues/new?template=macos_preview_feedback.yml).

**Plain SSH:** Eon sets `TERM=eon` inside its terminals. A remote host without
the `eon` terminfo entry can break programs such as `less`, `vim` and `tmux`
over plain `ssh`. Run `TERM=xterm-256color ssh HOST`, or add
`SetEnv TERM=xterm-256color` in `~/.ssh/config` as shown in
[Troubleshooting and reporting](docs/USAGE.md#troubleshooting-and-reporting).

[Report a problem](https://github.com/eonterm/eon/issues/new?template=bug_report.yml).
For vulnerabilities, use [private security reporting](SECURITY.md).

## Nix variants and updates

For unreleased Linux fixes, use `github:eonterm/eon/edge`. On x86_64 Linux,
use `github:eonterm/eon/main#no-helix` to install the release without Helix.
The variant evaluates on Apple Silicon macOS and awaits build and runtime
checks.

Set [`[editor] command`](docs/CONFIGURATION.md#editor) in `config.toml` to use
your terminal editor. See [the Nix variant](docs/DISTRIBUTION.md#nix-channel)
for environment fallback and update support.

To update a Nix profile install, run this in a terminal outside Eon, then open a
fresh window:

```sh
nix profile upgrade --refresh eon
```

`eon` is the entry name that `nix profile list` shows. A `no-helix` install is
usually named `no-helix`. Updating Nix profile entries with `eon update` still
works, but it is [deprecated](docs/USAGE.md#update). For an entry that names
`Yazelix/eon`, follow the [migration steps](docs/USAGE.md#move-a-pre-transfer-nix-entry).
Windows already running keep their version until you close them. Tags such as
`v0.1.12` name one exact release and never update. To switch from a tagged
build, run `nix profile remove eon` once, then use the Nix command under
[Get started](#get-started).

An optional, third-party [binary cache](docs/DISTRIBUTION.md#optional-binary-cache)
can avoid local builds for the `edge` and release builds it holds. It pins the
newest Linux release's default package (and the Mac one while Mac publishing
is on) plus the Helix grammar sources. Cachix may evict other builds.

## Coming from Nova

Eon is Yazelix Nova's successor, built as one program. Nova is a stack of
layers: a Rio fork for the terminal, Zellij for the workspace, Zellij plugins
for the bar, popups and sidebar, and Nova on top tying them together, each with
its own configuration, releases and key handling. Eon is its own terminal. It
draws its terminals and runs the workspace, bar, popups and sidebar itself, so
keys reach Eon directly and one release and one config file cover everything.

Most of what you know carries over. Each tab belongs to one project, picked
with Zoxide quick search or Yazi, and Eon pins the same Nushell, Helix, Yazi,
LazyGit and Anima. Eon's Helix is built without Steel, so it ignores `helix.scm`
and `init.scm`. The movement grid is the same: `Alt+H/J/K/L` moves focus,
`Ctrl+Alt+H/J/K/L` moves panes, `Alt+M` opens a pane and `Alt+Shift+T` a tab.
`Alt+Shift+Y`, `J`, `L`, `M` and `A` open Files, Git, Agent, Commands and
Anima. `Alt+Shift+H` toggles the sidebar and `Alt+Shift+B` the shortcut hints.

Because Eon owns its terminals, they keep running apart from the window:
`Alt+Shift+D` hides it and `eon window attach` brings back every tab and pane.
Settings live in `~/.config/eon/config.toml`, and the command is `eon` where
Nova had `yzx`. `eon import nova` brings your Nova settings over: it writes
`config.toml` when you have none, or prints the TOML to paste, and lists each
setting Eon has no counterpart for.

Still missing: SSH and full macOS support (today an early Nix preview on Apple
Silicon).

Nova is still fully supported.

## Guides

- [Using Eon](docs/USAGE.md): session controls, commands, Anima, eonbase and troubleshooting.
- [Agent support](docs/AGENT-SUPPORT.md): add OSC 7501 status reporting and the eon CLI to your agent.
- [Configuration](docs/CONFIGURATION.md): terminal, shell, popups, agent quota and managed tools.
- [Distribution](docs/DISTRIBUTION.md): Nix composition, the binary cache and release policy.
- [Linux installer](docs/INSTALLER.md) and [manual Linux bundle](docs/MANUAL-BUNDLE.md): the Nix-free install, its trust checks, rollback and removal.
- [Changelog](CHANGELOG.md): accepted user-visible changes.

## Contributing

Contributors and coding agents start with [AGENTS.md](AGENTS.md) and
[Development](docs/DEVELOPMENT.md). [Architecture](docs/ARCHITECTURE.md) and
[contracts](docs/CONTRACTS.md) record component ownership, exact product
boundaries and proof. Pull requests from outside the Yazelix organization are
read as reference and reimplemented here, with the author credited as
co-author. See [Outside Contributions](docs/AGENT-RULES.md#outside-contributions).
Every pull request gets [quick checks](docs/DISTRIBUTION.md#pull-request-checks):
whitespace, workflows and shell scripts, the policy checks, and an evaluation
of the flake. They build no package and run no Rust suite, which stay on
`edge`. Run them locally first, as [Checks](docs/DEVELOPMENT.md#checks)
describes.

## Acknowledgments

Eon builds on other people's open-source work, and we want to thank them here.

[Ghostty](https://ghostty.org) and
[libghostty](https://github.com/ghostty-org/ghostty) give Orbit its terminal
parsing, terminal state and scrollback. The `libghostty-vt` Rust bindings in
[libghostty-rs](https://github.com/Uzaaft/libghostty-rs) let Orbit use
libghostty directly. Thank you to Mitchell Hashimoto and the Ghostty
contributors, and to Uzair Aftab and Leah Amelia Chen for the bindings.

Venus hosts its native GPU-rendered window through Eon's fork of
[Rune](https://github.com/anomalyco/rune), and renders every frame with
[wgpu](https://github.com/gfx-rs/wgpu). The window comes from
[winit](https://github.com/rust-windowing/winit), text is laid out and drawn
with [glyphon](https://github.com/grovesNL/glyphon), and the accessibility
tree is built with [accesskit](https://github.com/AccessKit/accesskit). Thank
you to Anomaly and the Rune contributors, to the gfx-rs maintainers and
contributors, and to the people behind those crates.

Eon also ships these programs, and thanks everyone who makes them:

- [Helix](https://helix-editor.com) edits your files.
- [Yazi](https://yazi-rs.github.io) browses them.
- [LazyGit](https://github.com/jesseduffield/lazygit) runs the Git popup.
- [Nushell](https://www.nushell.sh) is the default shell, with the
  [Starship](https://starship.rs) prompt, [Atuin](https://atuin.sh) history and
  [Carapace](https://carapace.sh) completions.
  [Bash](https://www.gnu.org/software/bash/) is there too.
- [Zoxide](https://github.com/ajeetdsouza/zoxide) and
  [fzf](https://github.com/junegunn/fzf) find your directories.
- [CodexBar](https://github.com/steipete/CodexBar) reads the Codex and Claude
  quota for the bar.

Agents report their status to Eon through Mitchell Hashimoto's Program Status
Protocol ([how Eon uses it](docs/AGENT-SUPPORT.md)).

---

![Glowing violet three-fold Eon loop](assets/eon.png)

*Build for eons.*
