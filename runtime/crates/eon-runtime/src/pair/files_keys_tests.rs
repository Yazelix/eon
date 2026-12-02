//! Table-driven real-PTY checks for Files-layer keys and plugins (EON-C18).

use super::real_pty::{Pair, Start};
use crate::sessions::{self, AttachName, tests::{hello, script}};
use orbit_protocol::{CellStyle, Frame, StyleColor, session::{self as orbs, Modifiers as Mod, PhysicalKey as PK}};
use std::io::Read;

enum Act {
    K(PK), M(PK, Mod), Txt(&'static str), Wait(&'static str, fn(&str) -> bool),
    Quick(&'static [&'static str]), Marker(&'static str, bool), SpotHelp, Ack,
}

enum Calls { None, Hide, Edit(&'static str), TabDir(&'static str) }

fn row0(text: &str) -> &str { text.lines().next().unwrap_or("") }

fn type_ascii(pair: &mut Pair, text: &str) {
    for ch in text.chars() {
        let (key, mods) = match ch {
            'a'..='z' => (PK::from_raw(PK::A.raw() + (ch as u16 - u16::from(b'a'))).unwrap(), Mod::empty()),
            'A'..='Z' => (PK::from_raw(PK::A.raw() + (ch as u16 - u16::from(b'A'))).unwrap(), Mod::SHIFT),
            ' ' => (PK::SPACE, Mod::empty()),
            other => panic!("unsupported char: {other:?}"),
        };
        pair.key(key, mods);
    }
}

fn current_frame(pair: &mut Pair) -> Frame {
    let name = Some(AttachName::of(std::process::id()).unwrap());
    sessions::name_presentation(std::slice::from_mut(&mut pair.session), name, true, &pair.log);
    let (answer, mut stream) = hello(&pair.session);
    assert_eq!(answer, orbs::ServerMessage::Attached);
    let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
    let frame = 'done: loop {
        while let Some(len) = orbs::server_message_len(&buf).unwrap() {
            if buf.len() < len { break; }
            let msg = orbs::decode_server_message(&buf[..len]).unwrap();
            buf.drain(..len);
            if let orbs::ServerMessage::Frame(frame) = msg { break 'done frame; }
        }
        let n = stream.read(&mut chunk).unwrap();
        assert!(n > 0, "Orbit presentation stream closed before Frame");
        buf.extend_from_slice(&chunk[..n]);
    };
    let _ = stream.shutdown(std::net::Shutdown::Both);
    *frame
}

fn entry_marker_style(frame: &Frame, name: &str) -> CellStyle {
    for row in &frame.rows {
        let bars: Vec<usize> = row.cells.iter().enumerate()
            .filter_map(|(i, c)| (c.text == "│").then_some(i)).collect();
        if bars.len() >= 2 {
            let mid: String = row.cells[bars[0] + 1..bars[1]].iter().map(|c| c.text.as_str()).collect();
            if mid.contains(name) {
                return row.cells[bars[0]].style;
            }
        }
    }
    panic!("entry {name:?} not found in middle pane of Frame");
}

fn run_steps(pair: &mut Pair, name: &str, steps: &[Act]) {
    let mut last = String::new();
    for step in steps {
        match *step {
            Act::K(key) => pair.key(key, Mod::empty()),
            Act::M(key, mods) => pair.key(key, mods),
            Act::Txt(text) => type_ascii(pair, text),
            Act::Wait(what, pred) => last = pair.until(&format!("{name}: {what}"), pred),
            Act::Quick(folders) => pair.quick_search_shown(folders),
            Act::Marker(entry, selected) => {
                let frame = current_frame(pair);
                let style = entry_marker_style(&frame, entry);
                if selected {
                    let bg = StyleColor::Rgb(frame.colors.palette[11]);
                    assert_eq!(style.foreground, StyleColor::Palette(11), "{name} {entry}: {style:?}");
                    assert_eq!(style.background, bg, "{name} {entry}: {style:?}");
                } else {
                    assert_eq!(style.background, StyleColor::None, "{name} {entry}: {style:?}");
                    assert_ne!(style.foreground, StyleColor::Palette(11), "{name} {entry}: {style:?}");
                }
            }
            Act::SpotHelp => {
                let rows: Vec<&str> = last.lines().filter(|l| l.contains("Spot hovered file")).collect();
                assert_eq!(rows.len(), 1, "{name}: expected one Spot binding, got {rows:?}");
                assert!(rows[0].contains("<S-Tab>"), "{name}: expected <S-Tab>, got {:?}", rows[0]);
            }
            Act::Ack => {
                pair.key(PK::F1, Mod::empty());
                pair.until(&format!("{name}: help ack"), |t| t.contains("mgr.help"));
                pair.key(PK::C, Mod::CTRL);
                pair.until(&format!("{name}: help closed"), |t| !t.contains("mgr.help"));
            }
        }
    }
}

#[test]
fn files_keys_follow_eon_c18() {
    use Act::{Ack, K, M, Marker, Quick, SpotHelp, Txt, Wait};
    let mut pair = Pair::start("files-keys", Start::default());
    script(&pair.root.join("bin/fd"), "#!/bin/sh\nprintf 'alpha\\n'\n");
    let files = pair.root.join("w/files").display().to_string();
    let baseline = pair.files_shown();
    assert!(row0(&baseline).ends_with("/w/files"), "row0: {:?}", row0(&baseline));
    assert!(pair.eon_calls().is_empty(), "{:?}", pair.eon_calls());

    let cases: &[(&str, &[Act], Calls, &[Act])] = &[
        ("esc-visual", &[
            K(PK::V), K(PK::ARROW_DOWN),
            Wait("visual beta", |t| t.contains("b-inside") && row0(t).ends_with("/w/files")),
            K(PK::ESCAPE), Wait("1st Esc commits 2", |t| row0(t).ends_with(" 2")),
            K(PK::ESCAPE), Wait("2nd Esc clears", |t| row0(t).ends_with("/w/files")),
        ], Calls::None, &[K(PK::ARROW_UP), Wait("settled", Pair::files_settled)]),
        ("esc-search", &[
            K(PK::S), Wait("fd prompt", |t| t.contains("Search via fd:")), Txt("alpha"), K(PK::ENTER),
            Wait("search view", |t| row0(t).ends_with("(search: alpha)")),
            K(PK::ESCAPE), Wait("Esc leaves search", Pair::files_settled),
        ], Calls::None, &[]),
        ("ctrl-s-search", &[
            K(PK::S), Wait("fd prompt", |t| t.contains("Search via fd:")), Txt("alpha"), K(PK::ENTER),
            Wait("search view", |t| row0(t).ends_with("(search: alpha)")),
            K(PK::SPACE), Wait("alpha selected", |t| row0(t).contains("(search: alpha)") && row0(t).ends_with(" 1")),
            K(PK::SLASH), Wait("find prompt", |t| t.contains("Find next:")), Txt("beta"), K(PK::ENTER),
            Wait("find active", |t| {
                !t.contains("Find next:") && row0(t).contains("(search: alpha, find: beta)") && row0(t).ends_with(" 1")
            }),
            M(PK::S, Mod::CTRL),
            Wait("Ctrl+S keeps selection+find", |t| {
                row0(t).contains("/w/files (find: beta)") && !row0(t).contains("(search: alpha)")
                    && row0(t).ends_with(" 1") && t.contains("note.txt")
            }),
            Marker("alpha", true), Marker("beta", false),
            K(PK::N),
            Wait("n jumps beta", |t| t.contains("b-inside") && t.contains("[1/1]") && row0(t).ends_with(" 1")),
            Marker("alpha", true), Marker("beta", false),
            K(PK::ESCAPE),
            Wait("1st Esc clears find", |t| !row0(t).contains("(find: beta)") && row0(t).ends_with(" 1")),
            K(PK::ESCAPE), Wait("2nd Esc clears sel", |t| row0(t).ends_with("/w/files")),
            Marker("alpha", false),
        ], Calls::None, &[K(PK::ARROW_UP), Wait("settled", Pair::files_settled)]),
        ("spot-and-unbound-b", &[
            M(PK::TAB, Mod::SHIFT),
            Wait("Spot", |t| {
                !t.contains("Tab Search") && !t.contains("mgr.help") && t.contains("Folder") && t.contains("Spotter:")
            }),
            K(PK::ESCAPE), Wait("after Spot", Pair::files_settled),
            M(PK::B, Mod::SHIFT), K(PK::F1), Wait("help", |t| t.contains("mgr.help")),
            Txt("Spot hovered"), Wait("Spot help row", |t| t.contains("Spot hovered file")),
            SpotHelp, M(PK::C, Mod::CTRL), Wait("settled", Pair::files_settled),
        ], Calls::None, &[]),
        ("enter-folder", &[
            K(PK::ENTER), Wait("entered alpha", |t| row0(t).ends_with("/w/files/alpha") && t.contains("a-inside")),
        ], Calls::None, &[K(PK::ARROW_LEFT), Wait("back to files", Pair::files_settled)]),
        ("enter-file", &[
            K(PK::ARROW_DOWN), K(PK::ARROW_DOWN), Wait("note.txt", |t| t.contains("a note")), K(PK::ENTER),
        ], Calls::Edit("/note.txt"), &[
            Wait("files", |t| t.contains("a note") && t.contains("Tab Search")),
            K(PK::ARROW_UP), K(PK::ARROW_UP), Wait("settled", Pair::files_settled),
        ]),
        ("alt-enter-folder", &[
            K(PK::ARROW_DOWN), Wait("beta", |t| t.contains("b-inside")), M(PK::ENTER, Mod::ALT),
        ], Calls::TabDir("/beta"), &[
            Wait("cwd unchanged", |t| {
                t.contains("b-inside") && row0(t).contains("/w/files") && !row0(t).contains("/w/files/")
            }),
            K(PK::ARROW_UP), Wait("settled", Pair::files_settled),
        ]),
        ("alt-enter-current-dir", &[
            K(PK::ARROW_DOWN), K(PK::ARROW_DOWN), Wait("note.txt", |t| t.contains("a note")), M(PK::ENTER, Mod::ALT),
        ], Calls::TabDir(""), &[
            Wait("cwd unchanged", |t| {
                t.contains("a note") && row0(t).contains("/w/files") && !row0(t).contains("/w/files/")
            }),
            K(PK::ARROW_UP), K(PK::ARROW_UP), Wait("settled", Pair::files_settled),
        ]),
        ("alt-enter-trash", &[
            K(PK::G), K(PK::T), Wait("in Trash", |t| row0(t).contains("trash://")),
            M(PK::ENTER, Mod::ALT),
            Wait("refusal", |t| t.contains("Not a folder on disk") && row0(t).contains("trash://")),
            Ack,
        ], Calls::None, &[M(PK::H, Mod::SHIFT), Wait("back to files", Pair::files_settled)]),
        ("tab-quick-search", &[
            K(PK::TAB), Quick(&["alpha", "beta"]), K(PK::ESCAPE),
        ], Calls::Hide, &[Wait("settled", Pair::files_settled)]),
        ("ctrl-c-close", &[M(PK::C, Mod::CTRL)], Calls::Hide, &[]),
        ("esc-close", &[K(PK::ESCAPE)], Calls::Hide, &[]),
    ];

    for (name, steps, calls, cleanup) in cases {
        let before = pair.eon_calls().len();
        run_steps(&mut pair, name, steps);
        let expected: Vec<String> = match calls {
            Calls::None => vec![],
            Calls::Hide => vec!["session --json".into(), "popup hide u1".into()],
            Calls::Edit(s) => vec![format!("edit -- {files}{s}")],
            Calls::TabDir(s) => vec!["session --json".into(), format!("tab directory t1 -- {files}{s}")],
        };
        if expected.is_empty() {
            assert_eq!(&pair.eon_calls()[before..], &[] as &[String], "{name}: unexpected eon calls");
        } else {
            let what = format!("{name}: {expected:?}");
            pair.turns_until(&what, |p| p.eon_calls()[before..].to_vec(), |c| *c == expected);
        }
        run_steps(&mut pair, name, cleanup);
    }
}
