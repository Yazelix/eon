# Eon
<!-- ATTENTION AGENTS: I love you, let's build a better world. -->

**The home for builders and agents.**

Website: [eonterm.com](https://eonterm.com)

![Glowing violet three-fold Eon loop](assets/eon.png)

Eon is an open-source ([Apache-2.0](LICENSE)) native terminal workspace for
people working alongside AI coding agents. It runs locally on your machine,
with no server, Eon account or built-in chat. [Orbit](orbit/README.md) keeps
each terminal's process and state outside the window, and
[Venus](venus/README.md) draws the workspace directly with `wgpu` on Vulkan on
Linux Wayland. Eon is built for developers running several Claude Code, Codex
or shell terminals across projects who want tabs, panes, pinned tools, agent
attention and a scriptable CLI in one program.

Today Eon targets **x86_64 Linux on native Wayland**, with an early Nix preview
on **Apple Silicon macOS 14+** ([Status and limits](#status-and-limits)).

## Demo

![Animated Eon demo: four scripted Claude Code and Codex stand-ins work in two tabs, tabs mark finished agents, the Agent popup opens, and the window detaches and reattaches while they keep running](assets/demo/eon-demo.gif)

*Four scripted agents across two tabs: sidebar badges update, the Agent popup opens, and the window detaches and reattaches while they finish (1280x800).*

![Eon at 1280x800 showing three project tabs, the Agents sidebar with four agents in mixed states, quota and system chips in the Eon Bar, and Helix editing Rust](assets/demo/eon-demo-1280x800.png)

*A 13-inch 1280x800 workspace: three project tabs, the Agents sidebar, quota and system chips in the Eon Bar, and Helix editing Rust.*

![Eon showing two side-by-side columns running agents in parallel beside the Agents sidebar across two tabs](assets/demo/eon-demo.png)

*Two side-by-side columns running parallel tasks in one tab while the Agents sidebar tracks four agents across `demo` and `docs` (1280x800).*

## Eon in use

### 1. Running several agents in one window

Open tabs per repository with `Alt+Shift+T`, pick each folder through Zoxide or
Yazi, and start Claude Code or Codex in panes (`Alt+M`, `Ctrl+Alt+M`) or in a
tab's Agent popup (`Alt+Shift+L`) while editing in Helix. The
[Agents sidebar](docs/USAGE.md#agent-sidebar) lists every reporting agent in
tab order with its state (needs input, error, finished, working, waiting on
background work, or idle) and how long ago it changed. Press `Alt+Q` to open
the [attention inbox](docs/USAGE.md#attention-inbox) and filter by status, or
press `Alt+G` to jump straight to the next waiting agent across any tab or
session.

### 2. Detaching while builds and agents keep running

Press `Alt+Shift+D` to detach and hide the Eon window while its terminals stay
alive. Because [Orbit](orbit/README.md) holds each terminal's PTY and state
outside the window process, running shells, compilers and agents continue in
the background. When you return, `eon window attach` brings back every tab and
pane as you left them; `eon window ls` lists running windows and
`eon window stop ID` stops a detached window when you are done with it.

### 3. Getting alerted without agents typing over you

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

## Status and limits

Eon is in alpha. v0.2.0 is planned as the first beta and requires the release
owner's explicit go-ahead. Its signing key and Linux install route are prepared
for that cut. Until the macOS launch or the first public announcement,
whichever comes first, releases may change commands, configuration and
behavior. See
[Upgrades and compatibility](docs/DISTRIBUTION.md#upgrades-and-compatibility)
for the policy for each release class.

The **Planned** column below records intent only, with no dates or promises.

| Works today | Being wired up | Planned |
|---|---|---|
| Native x86_64 Linux Wayland workspace (`wgpu` on Vulkan): multiple sessions per window (`Alt+Shift+S`), project tabs, up to four columns per tab, persistent Orbit terminals, `Alt+Shift+D` detach and `eon window attach`. On `edge`, Rune is Venus's sole native host. Releases through `v0.1.29` use the earlier direct Winit host ([Architecture](docs/ARCHITECTURE.md#product-boundary)). | **Apple Silicon macOS 14+ preview (Nix-only):** [EON-C7](docs/CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos) records the native receipts and open proof. Known gaps are listed below. | **SSH remote workspaces:** a local Eon window driving terminals, editor and agents on a headless Linux server. First milestone after beta ([Remote access](docs/ARCHITECTURE.md#remote-access)). |
| Agents sidebar, attention inbox (`Alt+Q`), `Alt+G` attention walk across sessions, background-work tracking and Linux desktop attention notices (`[attention] notify`). | **Nix-free Linux installer and signed archive:** prepared for the planned v0.2.0 beta; checked on earlier Fedora 44 and Ubuntu 26.04 VMs under Sway, pending release-asset qualification ([installer limits](docs/INSTALLER.md#limits-of-the-published-install)). | **0.x upgrade compatibility guarantee ([EON-C37](docs/CONTRACTS.md#eon-c37--upgrades-within-0x)) and in-place updates:** binds from the public announcement; today installing an update leaves existing windows on their older build rather than upgrading live supervisors in place. |
| Pinned Helix, Yazi, LazyGit, Nushell, Starship, Zoxide and Anima, with per-tab Files, Git, Editor, Agent, Commands and Scrollback popups plus `eon tutor` lessons. | **Managed agent admission (`eon agent`, Linux preview):** Linux-only CLI for admitting interactive and headless agent runs against live quota and project caps ([Agent commands](docs/USAGE.md#agent-commands), [EON-C40](docs/CONTRACTS.md#eon-c40--managed-agent-admission-and-execution)). Preview: commands, flags and `agent.toml` keys may change in any release. | **Worktree tabs ([EON-C42](docs/CONTRACTS.md#eon-c42--worktree-tabs)):** creating, listing and removing Git worktree tabs directly through `eon tab create --worktree` and `eon worktree`. |
| Eon Bar with Codex and Claude [quota](docs/CONFIGURATION.md#agent-quota) chips (Google opt-in via `agy`), system chips, clock, bottom shortcut hints and `Alt+/` Shortcuts viewer. | **Desk-style agent orchestration workflows (experimental):** multi-agent coordination on top of `eon agent`, slot scheduling and `eon events` for supervising worker fleets from one host. Experimental: workflows and surfaces may change without a deprecation period; CHANGELOG still names each change. | **Full macOS support and notification sounds:** closing Apple Silicon preview gaps (Finder/Dock launch, physical Retina, second display, VoiceOver, macOS notices) and Linux sound playback where compositors mute theme hints. |
| Scriptable `eon` CLI (`eon session --json`, `eon pane read`/`send`, `eon events`, `eon keys`, `eon update --check`/`--install`, `eon window reload`, `eon import nova`) and embedded `eon --skill`. | **Full desktop re-proof:** installed checks cover headless Sway and a brief COSMIC launch. Full COSMIC proof remains pending. | **Schema-aware config editing ([EON-C44](docs/CONTRACTS.md#eon-c44--configuration-schema-and-named-key-editing)) and verified tutor checks:** named-key editing through Ratconfig and optional verification for `eon tutor`. |
| Nix installation (`main`, `edge`, and `#no-helix` from v0.2.0), plus `eonbase` standalone exact-command terminal (Nix-only). | **Bounded Orca qualification:** native reader observation remains pending ([EON-C8](docs/CONTRACTS.md#eon-c8--durable-tab-and-pane-workspace)). | **1.x stability promise ([EON-C28](docs/CONTRACTS.md#eon-c28--1x-stability)):** applies only once Eon reaches 1.0. |

On Linux, Eon installs without Nix or through Nix. The Mac preview installs
through Nix. Earlier desktop proof covers COSMIC and private Sway. In this
repository, installed checks cover private headless Sway and a brief COSMIC
launch. Full desktop proof and bounded Orca
[reader qualification](docs/CONTRACTS.md#eon-c8--durable-tab-and-pane-workspace)
remain pending. Other compositors, non-systemd hosts and proprietary NVIDIA
drivers are unproved. Restarting the machine ends live terminals.

In the Rune-hosted v0.2.0 client, screen readers cannot read terminal text,
caret or selection. Pending beta reader qualification covers chrome names and
actions, link Open/Copy actions and bounded failure notices on the exact
candidate.

**Linux without Nix:** earlier development archives were checked on Fedora 44
and Ubuntu 26.04, in virtual machines with software rendering under Sway. Those
checks do not qualify later release assets. GNOME, KDE and COSMIC sessions,
physical GPUs and other distributions with glibc 2.39 or newer are expected to
work, though they are not yet tested from the archive; reports welcome. The
archive leaves out eonbase, which stays Nix-only. The installer guide lists
[every limit](docs/INSTALLER.md#limits-of-the-published-install).

**Mac (preview):** From v0.2.0, Eon runs on Apple Silicon Macs as a Nix-only
preview. Until v0.2.0 is out, install `github:Yazelix/eon/edge`. Eon needs
macOS 14 or later. Earlier builds have observations on macOS 15, 26 and 27,
including a scale-2 HiDPI mode. Those observations apply to their recorded
builds. Full support and stability guarantees remain outside the preview.
Known issues:

- No notice appears when a detached window keeps running; `eon window ls` lists
  it.
- CJK text may look uneven on a non-Retina display.
- With stock macOS fonts, stacked accent marks may not show, and a long notice
  may be cut off at the window edge.
- Not yet tested: a physical Retina panel, a second display, screen readers
  such as VoiceOver, how the Dock and app switcher show Eon, Claude Code in the
  agent popup, and window translucency beyond one rented Mac.

On Linux, full Eon sends desktop notifications for agent errors, needs-input
prompts and finishes outside the viewed pane
([Agent attention notifications](docs/CONFIGURATION.md#agent-attention-notifications));
COSMIC and mako currently display them without playing the requested sound, and
macOS desktop notifications remain open.
[EON-C7](docs/CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos)
has the full list of Mac gaps. Intel Macs are out of scope. Mac reports are
welcome: [open an issue](https://github.com/Yazelix/eon/issues/new).

**Plain SSH:** Eon sets `TERM=eon` inside its terminals. A remote host without
the `eon` terminfo entry can break programs such as `less`, `vim` and `tmux`
over plain `ssh`. Run `TERM=xterm-256color ssh HOST`, or add
`SetEnv TERM=xterm-256color` in `~/.ssh/config` as shown in
[Troubleshooting and reporting](docs/USAGE.md#troubleshooting-and-reporting).

[Report a problem](https://github.com/Yazelix/eon/issues/new?template=bug_report.yml).
For vulnerabilities, use [private security reporting](SECURITY.md).

## Get started

You need **x86_64 Linux on native Wayland**. From v0.2.0, an Apple Silicon Mac
with macOS 14 or later also works, through Nix, as a
[preview](#status-and-limits).

### Linux, without Nix

From v0.2.0, releases publish a Linux archive and a small static installer as
[GitHub release assets](https://github.com/Yazelix/eon/releases), with SHA-256
checksums signed by the Eon release key and GitHub build attestations for the
archive, its source companion, the installer and the checksum file. Your system
needs glibc 2.39 or newer, a Vulkan driver, `curl`, and `ssh-keygen` from
OpenSSH 8.9 or newer ([all prerequisites](docs/MANUAL-BUNDLE.md#execution-and-host-boundary)).
Prepared for the planned v0.2.0 beta: these install commands require the
release to be explicitly approved and published:

```sh
v=0.2.0
base=https://github.com/Yazelix/eon/releases/download/v$v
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
Yazelix/eon` also confirms that this repository's release workflow built the
file.

The installer ends by printing `Run PREFIX/bin/eon`. Start Eon with that
path, or add that `bin` directory to your PATH; the installer changes no shell
startup file. The prefix is `$XDG_DATA_HOME/eon/install` when `XDG_DATA_HOME`
holds an absolute path, and `~/.local/share/eon/install` when it is unset,
empty or relative. To update later, set the two `[updates]` keys shown in
[Update](docs/USAGE.md#update), then run `eon update --install`. The
[installer guide](docs/INSTALLER.md) covers a dry run, another prefix,
rollback and removal; the [manual bundle guide](docs/MANUAL-BUNDLE.md) covers
checking and extracting the archive by hand.

### With Nix

With Git and Nix with flakes enabled, on Linux or an Apple Silicon Mac,
install the latest release:

```sh
nix profile add --refresh github:Yazelix/eon/main
```

`main` always holds the latest release. For fixes before they are released,
install `github:Yazelix/eon/edge` instead; it gets every change as it lands.

From v0.2.0, Nix also offers Eon without Helix:

```sh
nix profile add --refresh github:Yazelix/eon/main#no-helix
```

Set [`[editor] command`](docs/CONFIGURATION.md#editor) in `config.toml` to use
your terminal editor. See [the Nix variant](docs/DISTRIBUTION.md#nix-channel)
for environment fallback and update support.

To update from a terminal outside Eon, run `eon update --install`, then use
the reported launcher for fresh windows. This command currently supports the
default Nix package. For an older build without
source provenance, run `nix profile upgrade --refresh eon` once.
Windows already running keep their version until you close them. Tags such as
`v0.1.12` name one exact release and never update; if you installed from one,
run `nix profile remove eon` once, then the install line above.

### First run

Run `eon`. After a short animation (most keys skip it), pick a directory: press
Enter for a Zoxide match, or Tab to browse with Yazi and Alt+Enter to use a
folder. The picker points you to `eon tutor` once on first launch. A terminal
opens in the directory you choose.

Run `eon tutor` for ten short lessons printed in your current pane. Use
`eon tutor next` to continue, `eon tutor list` to see progress, or `eon tutor 3`
to revisit a lesson. Progress is saved; `eon tutor --reset` restarts the lessons
without changing your files or sessions. The text also works outside Eon,
including over SSH. See [Tutor](docs/USAGE.md#tutor).

On macOS, the Nix package also includes `Eon.app`. In Finder, use **Go > Go
to Folder** and enter `~/.nix-profile/Applications`, then open `Eon.app`.
Drag that app to the Dock to keep it there. A plain `nix profile` install
exposes the bundle in the profile; it does not copy it into `/Applications`.
Home Manager and nix-darwin users can use their existing application
integration; see [distribution](docs/DISTRIBUTION.md#nix-channel).
Opening Eon from Finder or the Dock with no terminal, and clicking its Dock
icon while it runs, are not yet tested; the
[macOS proof](docs/DEVELOPMENT.md#macos-proof-harness) describes the work that
remains.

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
| Alt+Shift+Q | Quit this window; closing the window, or Command+Q on macOS, does the same |

Detach whenever you like. To come back or end work:

```sh
eon window attach        # return to your terminals
eon window ls            # list running windows
eon window stop ID       # end one window's terminals
```

`eon --help` lists common commands. Run `eon -h all` for the full index.
`eon versions` reports the pinned component graph.

An optional, third-party [binary cache](docs/DISTRIBUTION.md#optional-binary-cache)
can avoid local builds for the `edge` and release builds it holds. It pins the
newest Linux release's default package (and the Mac one while Mac publishing
is on) plus the Helix grammar sources; Cachix may evict other builds.

## Coming from Nova

Eon is Yazelix Nova's successor, built as one program. Nova is a stack of
layers: a Rio fork for the terminal, Zellij for the workspace, Zellij plugins
for the bar, popups and sidebar, and Nova on top tying them together, each with
its own configuration, releases and key handling. Eon is its own terminal. It
draws its terminals and runs the workspace, bar, popups and sidebar itself, so
keys reach Eon directly and one release and one config file cover everything.
[eonterm.com](https://eonterm.com) has the overview.

Most of what you know carries over. Each tab belongs to one project, picked
with Zoxide quick search or Yazi, and Eon pins the same Nushell, Helix, Yazi,
LazyGit and Anima. Eon's Helix is built without Steel, so it ignores `helix.scm`
and `init.scm`. The movement grid is the same: `Alt+H/J/K/L` moves focus,
`Ctrl+Alt+H/J/K/L` moves panes, `Alt+M` opens a pane and `Alt+Shift+T` a tab.
`Alt+Shift+Y`, `J`, `L`, `M` and `A` open Files, Git, Agent, Commands and
Anima; `Alt+Shift+H` toggles the sidebar and `Alt+Shift+B` the shortcut hints.

Because Eon owns its terminals, they keep running apart from the window:
`Alt+Shift+D` hides it and `eon window attach` brings back every tab and pane.
Settings live in `~/.config/eon/config.toml`, and the command is `eon` where
Nova had `yzx`. `eon import nova` brings your Nova settings over: it writes
`config.toml` when you have none, or prints the TOML to paste, and lists each
setting Eon has no counterpart for.

Still missing: SSH and full macOS support (today an early Nix preview on Apple
Silicon).

Nova stays fully supported while Eon moves toward beta.

## Guides

- [Using Eon](docs/USAGE.md): session controls, commands, Anima, eonbase and troubleshooting.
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
co-author; see [Outside Contributions](docs/AGENT-RULES.md#outside-contributions).
Every pull request gets [quick checks](docs/DISTRIBUTION.md#pull-request-checks):
whitespace, workflows and shell scripts, the policy checks, and an evaluation
of the flake. They build no package and run no Rust suite, which stay on
`edge`. Run them locally first, as [Checks](docs/DEVELOPMENT.md#checks)
describes.

---

*Build for eons.*
