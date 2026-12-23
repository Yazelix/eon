# Embed Orbit in a Rust app

This guide takes you from an empty directory to your own program attached to a
shell that survives it. You need to know Rust, and nothing about Eon.

Your app links `eon-orbit-client`, a small library. The library starts and talks
to a second program, `eon-orbit`, which owns the shell. When your app exits, the
shell keeps running in `eon-orbit`, and the next start of your app finds it.

## What you need

| Part | Built with | Made for |
| --- | --- | --- |
| `eon-orbit-client` and `eon-orbit-protocol` | Rust 1.100 or newer | Linux and macOS |
| The examples `attach` and `ratatui` | The same | Linux and macOS |
| The `eon-orbit` server | Nix | x86_64 Linux and Apple Silicon macOS |

The server is the only part that needs Nix. There is no `cargo install` for it
and no download without Nix yet, so without Nix you can compile against the
libraries but have nothing to attach to.

Everything in this guide has been run on x86_64 Linux. On Apple Silicon, an
earlier revision of the server has passed its macOS tests
([ORB-C14](CONTRACTS.md#orb-c14--apple-silicon-macos-platform)). The server's
standalone Nix package, the client and both examples have not been run there yet,
as the [open proof](CONTRACTS.md#orb-c19--standalone-embedder-distribution) says.
Windows is not supported.

The crates are not on crates.io yet. Take them from Git, at the same revision as
the server: the two must speak
[exactly the same protocol versions](../crates/client/README.md#get-a-server).

## Get the server

[Install Nix](https://nixos.org/download/) if you do not have it. Then check
whether Nix can download the server or has to compile it:

```sh
export REV=96331612769963667f98b11cc3ef870b3ef5b73a
nix --extra-experimental-features 'nix-command flakes' \
  build --dry-run "github:eonterm/eon/$REV#orbit"
```

Nix asks whether to allow the binary cache that the repository names, and then
its signing key. Answer `y` to both. After each it asks whether to remember the
answer, which is up to you. If you say no, the next command asks again.

If `eon-orbit` is under "will be fetched", the cache has it. Under "will be
built", Nix would compile the server and its native libraries. On a multi-user
Nix installation this also happens when the Nix daemon does not trust your user,
whatever you answered. An administrator then has to allow the cache, as
[Using the cache](../../docs/DISTRIBUTION.md#using-the-cache) explains.

Now open a shell that has `eon-orbit` on its `PATH`:

```sh
nix --extra-experimental-features 'nix-command flakes' \
  shell "github:eonterm/eon/$REV#orbit"
```

On 2026-12-23 the cache had this revision for x86_64 Linux. In our trial, with an
empty Nix store of our own and no daemon, getting the server took about a minute
and built nothing. It downloaded 239 MiB and used 1.5 GB of disk, most of it
sources that Nix reads to find the package. The server and its libraries are
52 MiB. Cachix can evict a revision later. Nothing is promised for Apple Silicon,
where Nix may have to build it.

`nix shell` adds nothing to your Nix profile. Leave the shell and `eon-orbit` is
off your `PATH` again.

## Attach from a new project

In that shell, make a project whose `main.rs` is the `attach` example. The
variable before `cargo add` makes Cargo download with your `git` program. Without
it, Cargo indexes the whole Eon repository itself, about 110 MB, and looks stuck.
In our trial that took 8 minutes, and 31 seconds with `git`. Cargo keeps the
result, so later builds do not wait for it.

```sh
cargo new orbit-try
cd orbit-try
CARGO_NET_GIT_FETCH_WITH_CLI=true \
  cargo add eon-orbit-client --git https://github.com/eonterm/eon --rev "$REV"
curl -fsSLo src/main.rs \
  "https://raw.githubusercontent.com/eonterm/eon/$REV/orbit/crates/client/examples/attach.rs"
SOCKET="$(mktemp -d)/try.sock"
cargo run -- "$SOCKET"
```

Use a window of at least 80 columns and 25 rows. `attach` prints 24 rows and a
line break, so a lower window loses the first row, which is often the prompt.

You see a Bash prompt. Type `echo $$` and Enter, and note the number. Press
Ctrl-C to quit the program, then run `cargo run -- "$SOCKET"` again. `echo $$`
prints the same number, because it is the same Bash.

Type `exit` to end the session. The server stops with it.

Your app gains two crates and no other dependency.

## How `attach` works

[`attach.rs`](../crates/client/examples/attach.rs) is the smallest useful client.
In the order it runs:

1. It picks a socket path, from the first argument or from `socket_directory`.
   One socket is one session, so an app with several terminals uses several
   sockets.
2. It calls `Attachment::connect`. If that fails with `NotFound` or
   `ConnectionRefused`, no server is listening, so it starts one with `Launch`
   and connects again. Any other error ends the program. `Error::Busy`, for
   example, means that another client is attached to this session.
3. `split` turns the attachment into a `Receiver` and a `Sender`, so that one
   thread can wait for frames while another sends input.
4. It sends one `ClientMessage::Resize`. The shell gets its size from this
   message. `attach` always says 80 by 24, and a real app sends the size of the
   area it draws in, again on each change.
5. A thread reads lines from stdin. It sends each with `Sender::text` and then
   presses Enter with `Sender::key`.
6. The main thread loops on `Receiver::recv`. Each `ServerMessage::Frame` is the
   complete screen, so the program clears the terminal and prints every row.
   There are no escape sequences to parse, because the server did that.
7. `ServerMessage::Exited` carries the shell's exit code and ends the loop.

Nothing in the program saves or restores the session. When it quits, its
connection closes, and that detaches it.

`attach` sends whole lines, so you cannot use `vim` in it. For that you need the
keys one by one, as in the next example.

## Draw it with Ratatui

[`ratatui.rs`](../../examples/orbit-ratatui/examples/ratatui.rs) is a live
terminal with colors, a cursor, resizing, and Ctrl and Alt keys. It runs from a
checkout. Stay in the same shell, which has `eon-orbit` and `$SOCKET`:

```sh
cd ..
git clone https://github.com/eonterm/eon
cd eon
git checkout "$REV"
cargo run --release --locked --manifest-path examples/orbit-ratatui/Cargo.toml \
  --bin ratatui -- "$SOCKET"
```

If you left the session of `attach` running, you are back in it. Otherwise this
starts a new one. Ctrl-Q detaches. In the source, `run` keeps only the newest
frame, `press` maps Crossterm keys, and `draw` copies cells into Ratatui's buffer.

To use a frame as a widget, wrap it in a type of your own. Rust does not let your
crate implement Ratatui's `Widget` for Orbit's `Frame` directly. This sketch
draws text only:

```rust
struct Screen<'a>(&'a orbit_client::protocol::Frame);

impl ratatui::widgets::Widget for Screen<'_> {
    fn render(self, area: ratatui::layout::Rect, buffer: &mut ratatui::buffer::Buffer) {
        for (y, row) in (area.top()..area.bottom()).zip(&self.0.rows) {
            for (x, cell) in (area.left()..area.right()).zip(&row.cells) {
                let text = if cell.text.is_empty() { " " } else { &cell.text };
                buffer[(x, y)].set_symbol(text); // styles, wide and hidden cells: see `draw`
            }
        }
    }
}
```

## Before you build on it

The [client README](../crates/client/README.md) has the rules that a real app
needs: [where sockets may live](../crates/client/README.md#sockets),
[what ends a session](../crates/client/README.md#sessions),
[why to read messages on their own thread](../crates/client/README.md#keep-receiving)
and [how to draw cells and send keys](../crates/client/README.md#draw-and-type).
[Session protocol](PROTOCOL.md) has the wire format and rules for messages, and
`ClientMessage` and `ServerMessage` in
[`orbit_client::protocol::session`](../crates/protocol/src/session/mod.rs) list
them all.

The API is experimental and can break in each `0.N` release.
