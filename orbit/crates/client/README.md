# eon-orbit-client

A small blocking client that launches and attaches to persistent `eon-orbit`
terminals. The shell runs in the `eon-orbit` server, so it survives your app,
and your app draws the frames the server sends. The crate uses only `std` and
[`eon-orbit-protocol`](https://github.com/eonterm/eon/blob/edge/orbit/crates/protocol/README.md),
with no `unsafe`, no build script and no async runtime. It builds with a plain
Rust toolchain, 1.100 or newer, on Linux and macOS.

The API is experimental, and each `0.N` release can break it.

## Get a server

The client needs the `eon-orbit` program. Nix builds it for `x86_64-linux` and
`aarch64-darwin`:

```sh
nix shell github:eonterm/eon/edge#orbit
```

`Launch` finds `eon-orbit` on `PATH`, or takes a path through
`Launch::program`. The
[embed guide](https://github.com/eonterm/eon/blob/edge/orbit/docs/EMBEDDING.md)
starts from an empty directory, pins the server and this crate to one revision,
and walks through the `attach` example below.

| Crates | ORBS | ORBF | ORBM (internal) | Launch command | Eon server |
| --- | --- | --- | --- | --- | --- |
| `0.2` | v16 | v3 | v11 | `eon-orbit serve SOCKET [-- COMMAND]` | v0.2.1, the first release that packages the server alone |

Client and server must speak the same ORBS and ORBF versions. There is no
compatibility window.

## Use it

```rust,no_run
use orbit_client::protocol::session::{Modifiers, PhysicalKey, ServerMessage};
use orbit_client::{Attachment, Launch, socket_directory};

let socket = socket_directory("my-app")?.join("main.sock");
Launch::new(&socket).command(["bash"]).spawn()?; // it outlives this process
let (mut receiver, mut sender) = Attachment::connect(&socket)?.split();
sender.text("echo hi")?;
sender.key(PhysicalKey::ENTER, Modifiers::empty())?;
while let Some(message) = receiver.recv()? {
    if let ServerMessage::Frame(frame) = message {
        println!("{} rows", frame.rows.len());
    }
}
# Ok::<(), orbit_client::Error>(())
```

Two complete programs attach to a shell and launch it on first use. Quit one,
run it again, and you are back in the same shell. From a checkout of the
repository, with `eon-orbit` on `PATH`:

```sh
cargo run -p eon-orbit-client --example attach
cargo run --release --locked --manifest-path examples/orbit-ratatui/Cargo.toml --bin ratatui
```

[`attach`](https://github.com/eonterm/eon/blob/edge/orbit/crates/client/examples/attach.rs)
uses only `std` and sends whole lines.
[`ratatui`](https://github.com/eonterm/eon/blob/edge/examples/orbit-ratatui/examples/ratatui.rs)
is a live terminal. Ctrl-Q detaches it. Run it with `--release`: see
[Keep receiving](#keep-receiving).

## Sockets

- Put sockets in the directory from `socket_directory`, which is private to
  your user (mode `0700`). Do not use Eon's own `$XDG_RUNTIME_DIR/eon-orbit`.
- A socket name must not start with `~`, which Orbit reserves.
- macOS limits a socket path to 103 bytes, and Linux to 107. `Launch` passes a
  path that starts with `-` or has no directory part, such as `main.sock`, as
  `./PATH`, so that one gets two bytes fewer.
- Nothing else may launch or publish at a socket while `Launch::spawn` runs.

## Sessions

- A session holds one terminal and accepts one interactive client at a time.
  Another client gets `Error::Busy`. So can a client that attaches just after
  the last one left, so retry for a moment.
- Dropping the `Attachment`, or both halves of its split, detaches. If a thread
  is waiting in `Receiver::recv`, it still holds its half, so call
  `Sender::detach`. That detaches at once and ends the wait.
- The session also survives your process exiting and its terminal closing. Only
  Linux has been tested for this so far. The session ends when its command
  exits, and it does not survive a restart of the machine.
- While your process lives, a thread reaps the server when it exits. Do not
  wait for that child yourself or change how the process handles `SIGCHLD`.
- `Error::Refused` means the server closed the connection before attaching.
  It does that to a client of another ORBS version, and while it stops. It
  sends no version, so the error cannot name one.

## Keep receiving

Read messages promptly, on their own thread, and draw elsewhere. The server
never waits for a slow client: once a client's unread output passes 13 MB, the
server disconnects it. The session keeps running and you can attach again.

The server answers each input in order, so it cannot merge the frames between
two answers. A burst of typing can therefore queue one frame per key. On a
200 by 50 terminal a frame is about 240 kB, so some 55 unread frames are enough.
Every frame is a complete screen, so keep only the newest and skip the rest, as
the Ratatui example does.

A debug build decodes too slowly for this. The Ratatui example's debug build was
disconnected by a burst of 300 characters on such a terminal, so run it, and
your app, with `--release`.

## Draw and type

- Send `ClientMessage::Resize` once after attaching and again on each resize.
  Cell sizes must not be zero. Without pixel sizes, send a nominal 8 by 16 cell.
- A cell with empty text is a blank, except `CellWidth::SpacerTail`, which the
  wide glyph before it already covers.
- A cell whose `style.invisible` is set still carries its text. Draw it as
  blanks of the same width.
- `Sender::text` types text, and `Sender::key` presses a key with modifiers. For
  Ctrl or Alt with a letter, digit or punctuation, use `key`, which follows the
  US-QWERTY layout. For another layout, build the `session::KeyEvent` yourself.
- On macOS, Orbit leaves Option unmapped. Alt with X types `x` there, where
  Linux sends `ESC x`.
- Frame revisions only increase. To check that, pass each frame to
  `protocol::FrameReducer::push`.
- `Frame::graphics` places Kitty images. A text-only client can ignore it.

[Session protocol](https://github.com/eonterm/eon/blob/edge/orbit/docs/PROTOCOL.md)
describes the messages, and
[ORB-C19](https://github.com/eonterm/eon/blob/edge/orbit/docs/CONTRACTS.md#orb-c19--standalone-embedder-distribution)
is the full contract.

## License

[Apache-2.0](https://github.com/eonterm/eon/blob/edge/orbit/crates/client/LICENSE)
