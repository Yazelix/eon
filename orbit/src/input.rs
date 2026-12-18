//! Client input encoded with libghostty's encoders.

use crate::errno;
use libghostty_vt::{
    Terminal, focus,
    key::{
        Action as GhosttyKeyAction, Encoder as KeyEncoder, Event as GhosttyKeyEvent, Key,
        Mods as GhosttyModifiers,
    },
    mode::Mode,
    mouse::{
        Action as GhosttyMouseAction, Button as GhosttyMouseButton, Encoder as MouseEncoder,
        EncoderSize as MouseEncoderSize, Event as GhosttyMouseEvent, Position as MousePosition,
    },
    paste,
};
use orbit_protocol::session::{self, ClientMessage, VerticalDirection};
use std::io;

#[cfg(test)]
thread_local! {
    static FAIL_KEY_ENCODING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn encode_input(
    terminal: &Terminal<'static, '_>,
    surface: session::SurfaceSize,
    request: ClientMessage,
) -> io::Result<Vec<u8>> {
    match request {
        ClientMessage::Key(input) => {
            let key = Key::try_from(i32::from(input.key.raw())).map_err(|_| errno(libc::EINVAL))?;
            let unshifted = input
                .unshifted_codepoint
                .or((input.key == session::PhysicalKey::SPACE).then_some(' '));
            let text = input
                .text
                .filter(|_| input.action != session::KeyAction::Release || unshifted.is_some());
            let mut event = GhosttyKeyEvent::new().map_err(|_| errno(libc::EIO))?;
            event
                .set_action(match input.action {
                    session::KeyAction::Press => GhosttyKeyAction::Press,
                    session::KeyAction::Release => GhosttyKeyAction::Release,
                    session::KeyAction::Repeat => GhosttyKeyAction::Repeat,
                })
                .set_key(key)
                .set_mods(ghostty_modifiers(input.modifiers)?)
                .set_consumed_mods(ghostty_modifiers(input.consumed_modifiers)?)
                .set_composing(input.composing)
                .set_utf8(text);
            if let Some(codepoint) = unshifted {
                event.set_unshifted_codepoint(codepoint);
            }
            let mut encoder = KeyEncoder::new().map_err(|_| errno(libc::EIO))?;
            encoder.set_options_from_terminal(terminal);
            let mut output = Vec::new();
            #[cfg(test)]
            if FAIL_KEY_ENCODING.replace(false) {
                return Err(errno(libc::EIO));
            }
            encoder
                .encode_to_vec(&event, &mut output)
                .map_err(|_| errno(libc::EIO))?;
            Ok(output)
        }
        // Mouse input reaches the child only while it tracks the mouse; the
        // encoder writes nothing otherwise.
        ClientMessage::Mouse(input) => {
            let wheel = matches!(
                input.button,
                Some(
                    session::MouseButton::Four
                        | session::MouseButton::Five
                        | session::MouseButton::Six
                        | session::MouseButton::Seven
                )
            );
            let mut event = GhosttyMouseEvent::new().map_err(|_| errno(libc::EIO))?;
            event
                .set_action(match input.action {
                    session::MouseAction::Press => GhosttyMouseAction::Press,
                    session::MouseAction::Release => GhosttyMouseAction::Release,
                    session::MouseAction::Motion => GhosttyMouseAction::Motion,
                })
                .set_button(input.button.map(ghostty_mouse_button))
                .set_mods(ghostty_modifiers(input.modifiers)?)
                .set_position(MousePosition {
                    x: input.x,
                    y: input.y,
                });
            let mut encoder = MouseEncoder::new().map_err(|_| errno(libc::EIO))?;
            encoder
                .set_options_from_terminal(terminal)
                .set_size(MouseEncoderSize {
                    screen_width: surface.screen_width,
                    screen_height: surface.screen_height,
                    cell_width: surface.cell_width,
                    cell_height: surface.cell_height,
                    padding_top: surface.padding_top,
                    padding_bottom: surface.padding_bottom,
                    padding_right: surface.padding_right,
                    padding_left: surface.padding_left,
                })
                .map_err(|_| errno(libc::EIO))?
                .set_any_button_pressed(
                    input.button.is_some()
                        && input.action != session::MouseAction::Release
                        && !wheel,
                );
            let mut output = Vec::new();
            encoder
                .encode_to_vec(&event, &mut output)
                .map_err(|_| errno(libc::EIO))?;
            Ok(output)
        }
        ClientMessage::Focus(event) => {
            if !terminal
                .mode(Mode::FOCUS_EVENT)
                .map_err(|_| errno(libc::EIO))?
            {
                return Ok(Vec::new());
            }
            let event = match event {
                session::FocusEvent::Gained => focus::Event::Gained,
                session::FocusEvent::Lost => focus::Event::Lost,
            };
            let mut output = vec![0; 8];
            let written = event.encode(&mut output).map_err(|_| errno(libc::EIO))?;
            output.truncate(written);
            Ok(output)
        }
        ClientMessage::Paste(mut data) => {
            let bracketed = terminal
                .mode(Mode::BRACKETED_PASTE)
                .map_err(|_| errno(libc::EIO))?;
            let mut output = vec![0; data.len() + 16];
            let written =
                paste::encode(&mut data, bracketed, &mut output).map_err(|_| errno(libc::EIO))?;
            output.truncate(written);
            Ok(output)
        }
        _ => Err(errno(libc::EOPNOTSUPP)),
    }
}

fn ghostty_modifiers(modifiers: session::Modifiers) -> io::Result<GhosttyModifiers> {
    GhosttyModifiers::from_bits(modifiers.bits()).ok_or_else(|| errno(libc::EINVAL))
}

fn ghostty_mouse_button(button: session::MouseButton) -> GhosttyMouseButton {
    match button {
        session::MouseButton::Unknown => GhosttyMouseButton::Unknown,
        session::MouseButton::Left => GhosttyMouseButton::Left,
        session::MouseButton::Middle => GhosttyMouseButton::Middle,
        session::MouseButton::Right => GhosttyMouseButton::Right,
        session::MouseButton::Four => GhosttyMouseButton::Four,
        session::MouseButton::Five => GhosttyMouseButton::Five,
        session::MouseButton::Six => GhosttyMouseButton::Six,
        session::MouseButton::Seven => GhosttyMouseButton::Seven,
        session::MouseButton::Eight => GhosttyMouseButton::Eight,
        session::MouseButton::Nine => GhosttyMouseButton::Nine,
        session::MouseButton::Ten => GhosttyMouseButton::Ten,
        session::MouseButton::Eleven => GhosttyMouseButton::Eleven,
    }
}

/// The direction of a physical vertical wheel, which Bend decides apart from
/// other mouse input.
pub(crate) fn wheel_direction(button: Option<session::MouseButton>) -> Option<VerticalDirection> {
    match button {
        Some(session::MouseButton::Four) => Some(VerticalDirection::Up),
        Some(session::MouseButton::Five) => Some(VerticalDirection::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(
        key: session::PhysicalKey,
        text: Option<String>,
        unshifted_codepoint: Option<char>,
    ) -> ClientMessage {
        ClientMessage::Key(session::KeyEvent {
            action: session::KeyAction::Press,
            key,
            modifiers: session::Modifiers::empty(),
            consumed_modifiers: session::Modifiers::empty(),
            composing: false,
            text,
            unshifted_codepoint,
        })
    }

    #[test]
    fn canonical_input_uses_libghostty_encoding() {
        let mut terminal = Terminal::new(8, 2).unwrap();
        let surface = session::SurfaceSize {
            cols: 8,
            rows: 2,
            screen_width: 80,
            screen_height: 36,
            cell_width: 10,
            cell_height: 18,
            padding_top: 0,
            padding_bottom: 0,
            padding_left: 0,
            padding_right: 0,
        };
        let mouse = |action, button| {
            ClientMessage::Mouse(session::MouseEvent {
                action,
                button,
                modifiers: session::Modifiers::empty(),
                x: 25.0,
                y: 20.0,
            })
        };
        let encode = |terminal: &Terminal<'static, '_>, request| {
            encode_input(terminal, surface, request).unwrap()
        };
        assert_eq!(
            encode(
                &terminal,
                key(session::PhysicalKey::X, Some("x".into()), Some('x'))
            ),
            b"x"
        );
        assert_eq!(
            encode(&terminal, key(session::PhysicalKey::ENTER, None, None)),
            b"\r"
        );
        assert!(encode(&terminal, ClientMessage::Paste(Vec::new())).is_empty());

        for mode in [
            "\x1b[?1036h",
            "\x1b[?1036l",
            "\x1b[>4;2m",
            "\x1b[>1u",
            "\x1b[>31u",
        ] {
            let mut terminal = Terminal::new(8, 2).unwrap();
            terminal.vt_write(mode.as_bytes());
            for text in ["é", "日本"] {
                let commit = key(session::PhysicalKey::UNIDENTIFIED, Some(text.into()), None);
                assert_eq!(encode(&terminal, commit), text.as_bytes(), "mode {mode:?}");
            }
        }

        // Without mouse tracking the child hears nothing; with SGR tracking a
        // press, release and wheel name the cell under the pointer.
        let left = Some(session::MouseButton::Left);
        assert!(encode(&terminal, mouse(session::MouseAction::Press, left)).is_empty());
        terminal.vt_write(b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(
            encode(&terminal, mouse(session::MouseAction::Press, left)),
            b"\x1b[<0;3;2M"
        );
        assert_eq!(
            encode(&terminal, mouse(session::MouseAction::Release, left)),
            b"\x1b[<0;3;2m"
        );
        assert_eq!(
            encode(
                &terminal,
                mouse(
                    session::MouseAction::Press,
                    Some(session::MouseButton::Four)
                )
            ),
            b"\x1b[<64;3;2M"
        );
    }

    #[test]
    fn encoder_error_contains_the_pty_child() {
        use crate::test_support::{FORK_AND_SOCKET_TEST, TestDir, code};
        use eon_test_support::{poll_until, wait_unix_connect};
        use rustix::process::{
            Pid, Signal, WaitId, WaitIdOptions, WaitOptions, kill_process, waitid, waitpid,
        };
        use std::{fs, io::Write, path::Path, thread, time::Duration};

        struct Disarm;
        impl Drop for Disarm {
            fn drop(&mut self) {
                FAIL_KEY_ENCODING.set(false);
            }
        }

        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        eon_test_support::require_test_sandbox();
        let dir = TestDir::new();
        let (endpoint, ready) = (dir.join("o"), dir.join("ready"));
        let completed = dir.join("completed");
        let args = [
            "serve".into(),
            endpoint.clone().into_os_string(),
            "--".into(),
            "bash".into(),
            "-c".into(),
            r#"trap '' HUP
printf '%s\n' "$$" > "$1.tmp" && mv "$1.tmp" "$1" || exit 1
IFS= read -r -t 30 _ || :
printf done > "$2""#
                .into(),
            "fixture".into(),
            ready.clone().into_os_string(),
            completed.clone().into_os_string(),
        ];
        let _disarm = Disarm;
        FAIL_KEY_ENCODING.set(true);
        let timeout = Duration::from_secs(15);
        let (result, (pid, _peer)) = thread::scope(|scope| {
            let client = scope.spawn(|| {
                let pid =
                    poll_until("PTY child ready", timeout, |_| fs::read_to_string(&ready)).unwrap();
                let pid = Pid::from_raw(pid.trim().parse().unwrap()).unwrap();
                let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
                assert!(waitid(WaitId::Pid(pid), flags).unwrap().is_none());
                let mut peer = wait_unix_connect(&endpoint, timeout).unwrap();
                peer.set_write_timeout(Some(timeout)).unwrap();
                let requests = [
                    ClientMessage::Hello,
                    key(session::PhysicalKey::A, Some("a".into()), Some('a')),
                ];
                let wire = requests
                    .map(|message| session::encode_client_message(&message).unwrap())
                    .concat();
                peer.write_all(&wire).unwrap();
                (pid, peer)
            });
            let result = crate::host::run(Path::new(env!("ORBIT_BUILT_WORKER")), &args);
            (result, client.join().unwrap())
        });
        let waited = waitpid(Some(pid), WaitOptions::NOHANG);
        if matches!(waited, Ok(None)) {
            let signal = kill_process(pid, Signal::KILL);
            waitpid(Some(pid), WaitOptions::empty()).unwrap();
            assert!(matches!(signal, Ok(()) | Err(rustix::io::Errno::SRCH)));
        }
        assert!(
            matches!(waited, Err(rustix::io::Errno::CHILD)),
            "PTY child still owned: {waited:?}"
        );
        assert!(!completed.exists(), "PTY child completed naturally");
        assert!(!FAIL_KEY_ENCODING.get(), "key encoder was not reached");
        assert_eq!(code(result), Some(libc::EIO));
        assert!(!endpoint.exists());
    }

    #[test]
    fn dead_key_composition_and_completion_follow_the_keyboard_mode() {
        let surface = session::SurfaceSize {
            cols: 8,
            rows: 2,
            screen_width: 80,
            screen_height: 36,
            cell_width: 10,
            cell_height: 18,
            padding_top: 0,
            padding_bottom: 0,
            padding_left: 0,
            padding_right: 0,
        };
        for mode in [0, 1, 3, 5, 31] {
            let mut terminal = Terminal::new(8, 2).unwrap();
            if mode != 0 {
                terminal.vt_write(format!("\x1b[>{mode}u").as_bytes());
            }
            // Venus drops dead starts; this separately checks the encoder's composing flag.
            let mut dead = session::KeyEvent {
                action: session::KeyAction::Press,
                key: session::PhysicalKey::DIGIT_6,
                modifiers: session::Modifiers::SHIFT,
                consumed_modifiers: session::Modifiers::empty(),
                composing: true,
                text: None,
                unshifted_codepoint: Some('6'),
            };
            for action in [
                session::KeyAction::Press,
                session::KeyAction::Repeat,
                session::KeyAction::Release,
            ] {
                dead.action = action;
                assert!(
                    encode_input(&terminal, surface, ClientMessage::Key(dead.clone()))
                        .unwrap()
                        .is_empty()
                );
            }
            for (key, text, base, shifted, kitty) in [
                (session::PhysicalKey::E, "ê", 'e', false, "\x1b[101;;234u"),
                (session::PhysicalKey::A, "ã", 'a', false, "\x1b[97;;227u"),
                (session::PhysicalKey::E, "é", 'e', false, "\x1b[101;;233u"),
                (session::PhysicalKey::E, "è", 'e', false, "\x1b[101;;232u"),
                (session::PhysicalKey::A, "ä", 'a', false, "\x1b[97;;228u"),
                (
                    session::PhysicalKey::SPACE,
                    "^",
                    ' ',
                    true,
                    "\x1b[32:94;2;94u",
                ),
                (
                    session::PhysicalKey::SPACE,
                    "~",
                    ' ',
                    true,
                    "\x1b[32:126;2;126u",
                ),
                (session::PhysicalKey::SPACE, "'", ' ', false, "\x1b[32;;39u"),
                (session::PhysicalKey::SPACE, "`", ' ', false, "\x1b[32;;96u"),
                (
                    session::PhysicalKey::SPACE,
                    "\"",
                    ' ',
                    true,
                    "\x1b[32:34;2;34u",
                ),
            ] {
                let modifiers = if shifted {
                    session::Modifiers::SHIFT
                } else {
                    session::Modifiers::empty()
                };
                let event = session::KeyEvent {
                    action: session::KeyAction::Press,
                    key,
                    modifiers,
                    consumed_modifiers: modifiers,
                    composing: false,
                    text: Some(text.into()),
                    unshifted_codepoint: Some(base),
                };
                assert_eq!(
                    encode_input(&terminal, surface, ClientMessage::Key(event)).unwrap(),
                    if mode == 31 {
                        kitty.as_bytes()
                    } else {
                        text.as_bytes()
                    },
                    "mode {mode}, text {text}"
                );
            }
            if mode != 0 {
                dead.action = session::KeyAction::Press;
                dead.composing = false;
                dead.modifiers = session::Modifiers::CTRL.union(session::Modifiers::SHIFT);
                assert_eq!(
                    encode_input(&terminal, surface, ClientMessage::Key(dead)).unwrap(),
                    b"\x1b[54;6u"
                );
            }
        }
    }

    /// A Kitty-mode release reports a key the encoder can name, and never
    /// falls back to its text for one it cannot (ORB-C5).
    #[test]
    fn kitty_release_never_falls_back_to_text() {
        let mut terminal = Terminal::new(8, 2).unwrap();
        terminal.vt_write(b"\x1b[>3u");
        let surface = session::SurfaceSize {
            cols: 8,
            rows: 2,
            screen_width: 80,
            screen_height: 36,
            cell_width: 10,
            cell_height: 18,
            padding_top: 0,
            padding_bottom: 0,
            padding_left: 0,
            padding_right: 0,
        };
        let release = |key, text: &str| {
            let request = ClientMessage::Key(session::KeyEvent {
                action: session::KeyAction::Release,
                key,
                modifiers: session::Modifiers::empty(),
                consumed_modifiers: session::Modifiers::empty(),
                composing: false,
                text: Some(text.into()),
                unshifted_codepoint: None,
            });
            encode_input(&terminal, surface, request).unwrap()
        };
        assert_eq!(release(session::PhysicalKey::SPACE, " "), b"\x1b[32;1:3u");
        assert!(release(session::PhysicalKey::UNIDENTIFIED, "!").is_empty());
    }
}
