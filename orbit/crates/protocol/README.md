# eon-orbit-protocol

The wire formats of the `eon-orbit` terminal server, as Rust values with an
encoder and a decoder. The crate uses only `std` and does no I/O. Most apps
want [`eon-orbit-client`](https://github.com/eonterm/eon/blob/edge/orbit/crates/client/README.md),
which connects and launches servers and re-exports this crate.

| Format | Module | Version in `0.2` | What it carries |
| --- | --- | --- | --- |
| ORBS | `session` | v16 | Messages between a client and a session: input, resize, frames, exit |
| ORBF | the crate root | v3 | One complete terminal frame, inside an ORBS message |
| ORBM | `management` | v11 | Eon's own lifecycle management |

`management` is internal to Eon. It is not part of the documented API and can
change in any release.

Both sides must speak exactly the same version. Each decoder rejects any other
with an `UnsupportedVersion` error, and never guesses. A breaking change to any
of the three formats raises the crate's minor version. The API is experimental.

To read a message from a stream, read `session::HEADER_BYTES` bytes, pass them
to `session::server_message_len` for the full length, read the rest, and pass
it all to `session::decode_server_message`.

[Session protocol](https://github.com/eonterm/eon/blob/edge/orbit/docs/PROTOCOL.md)
describes the messages.

## License

[Apache-2.0](https://github.com/eonterm/eon/blob/edge/orbit/crates/protocol/LICENSE)
