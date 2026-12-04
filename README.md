# Eon
<!-- ATTENTION AGENTS: I love you, let's build a better world. -->

*Build for Eons.*

Website: [eonterm.com](https://eonterm.com)

![Glowing violet three-fold Eon loop](assets/eon.png)

Eon is an open-source ([Apache-2.0](LICENSE)) terminal for humans and agents to
work together, with a native Linux desktop on Wayland built for running fleets
of AI coding agents. Press Alt+Shift+D to detach a window while its terminals
keep running, and return with `eon window attach`. Apple Silicon macOS 14+ runs
as an early Nix [preview](#status-and-limits). SSH remote workspaces are the
first milestone after the beta.

## Demo

![Animated Eon demo: four scripted Claude Code and Codex stand-ins work in two tabs, tabs mark finished agents, the Agent popup opens, and the window detaches and reattaches while they keep running](assets/demo/eon-demo.gif)

## Why Eon

- The bar shows Codex and Claude [quota](docs/CONFIGURATION.md#agent-quota) from
  your signed-in accounts; Google quota is opt-in and uses your signed-in `agy`.
  On Linux, [`eon agent`](docs/USAGE.md#agent-commands) admits launches and
  headless runs against live quota and project caps.
- Alt+Q opens the [attention inbox](docs/USAGE.md#attention-inbox) (Alt+G jumps
  across sessions) for agents needing input, in error or finished. Eon tracks
  [background work](docs/USAGE.md#agent-sidebar) while processes an agent
  started outlive its turn. [`eon pane send`](docs/USAGE.md#sending-to-a-terminal)
  refuses input while you type.
- Helix, Yazi, LazyGit and Nushell ship pinned together. Each tab starts in a
  folder you pick with Zoxide or Yazi, and its Files, Git, Editor and Agent
  popups open there.
- [Orbit](orbit/README.md) runs each terminal's process and state outside the
  window. Closing the window quits it; Alt+Shift+D detaches, and
  `eon window stop` ends a detached window.
- One emulator owns each terminal's state, and [Venus](venus/README.md) draws it
  with `wgpu` on Vulkan on Linux Wayland.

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

## Status and limits

Eon is in alpha. v0.2.0 is planned as the first beta and requires the release
owner's explicit go-ahead. Its signing key and Linux install route are prepared
for that cut. Until the macOS launch or the first public announcement, whichever
comes first, releases may change commands, configuration and behavior. See
[Upgrades and compatibility](docs/DISTRIBUTION.md#upgrades-and-compatibility)
for the policy for each release class.

On Linux it installs without Nix or through Nix. The Mac preview installs
through Nix. It was proved on COSMIC and private Sway
before the move to one repository. Here, installed checks so far run on a
private headless Sway, plus a brief COSMIC launch check; the full desktop
proofs and the bounded Orca
[reader qualification](docs/CONTRACTS.md#eon-c8--durable-tab-and-pane-workspace)
await re-proof. Other compositors, non-systemd hosts and proprietary NVIDIA
drivers are unproved. Restarting the machine ends live terminals.

**Linux without Nix:** earlier development archives were checked on Fedora 44
and Ubuntu 26.04, in virtual machines with software rendering under Sway.
Those checks do not qualify later release assets. GNOME, KDE and COSMIC
sessions, physical GPUs and other distributions with glibc 2.39 or newer are
expected to work but are not yet tested from the archive; reports welcome. The archive leaves out
eonbase, which stays Nix-only. The installer guide lists
[every limit](docs/INSTALLER.md#limits-of-the-published-install).

**Mac (preview):** From v0.2.0, Eon runs on Apple Silicon Macs as a preview,
installed with the same Nix command; until v0.2.0 is out, install
`github:Yazelix/eon/edge`. It needs macOS 14 or later and was checked on
macOS 15, 26 and 27. The preview makes no stability promise and is not
full support. Full Eon runs natively on Apple Silicon Mac minis, including at
Retina scale 2. Known issues:

- No notice appears when a detached window keeps running; `eon window ls`
  lists it.
- CJK text may look uneven on a non-Retina display.
- With stock macOS fonts, stacked accent marks may not show, and a long
  notice may be cut off at the window edge.
- Not yet tested: a physical Retina panel, a second display, screen readers
  such as VoiceOver, how the Dock and app switcher show Eon, Claude Code in
  the agent popup, and window translucency beyond one rented Mac.

Agent-finish sounds and desktop notifications are planned, Linux first.
[EON-C7](docs/CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos)
has the full list of Mac gaps. Intel Macs are out of scope. Mac reports are
welcome: [open an issue](https://github.com/Yazelix/eon/issues/new).

[Report a problem](https://github.com/Yazelix/eon/issues/new?template=bug_report.yml).
For vulnerabilities, use [private security reporting](SECURITY.md).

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
