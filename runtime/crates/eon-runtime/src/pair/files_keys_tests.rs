//! Table-driven real-PTY checks for Files-layer keys and plugins (EON-C18).

use super::real_pty::{Pair, Start};
use crate::sessions::tests::{hello, script};
use crate::sessions::{self, AttachName};
use Act::{Case, Expect, K, KWait, Keys, M, MWait, Markers, Quick, Search, SpotHelp, Txt, Wait};
use Cond::{Ends, Has, Lacks, Row, RowLacks, Settled};
use eon_test_support::poll_until;
use orbit_protocol::session::{self as orbs, Modifiers as Mod, PhysicalKey as PK};
use orbit_protocol::{CellStyle, Frame, StyleColor};
use std::{io::Read, time::Duration};

#[derive(Clone, Copy)]
enum Cond {
    Settled,
    Has(&'static str),
    Lacks(&'static str),
    Row(&'static str),
    RowLacks(&'static str),
    Ends(&'static str),
}

enum Act {
    K(PK),
    KWait(PK, &'static str, &'static [Cond]),
    Keys(&'static [PK]),
    M(PK, Mod),
    MWait(PK, Mod, &'static str, &'static [Cond]),
    Txt(&'static str),
    Wait(&'static str, &'static [Cond]),
    Search,
    Quick(&'static [&'static str]),
    Markers(&'static [(&'static str, bool)]),
    SpotHelp,
    Case(&'static str),
    Expect(Calls),
}

#[derive(Clone, Copy)]
enum Calls {
    None,
    Hide,
    Edit(&'static str),
    TabDir(&'static str),
}

const CLOSED: &str = "Orbit presentation stream closed before Frame";
const HEADER: usize = orbs::HEADER_BYTES;
const SPOT_ROW: &str = "Spot hovered file";
const SETTLED_NORMAL: &[Cond] = &[Settled, RowLacks("(search:"), Has("beta")];
const SEARCH_VIEW: &[Cond] = &[
    Row("(search: alpha)"),
    Has("alpha"),
    Has("note.txt"),
    Lacks("beta"),
];
const CTRL_S: &[Cond] = &[
    Row("/w/files (find: beta)"),
    RowLacks("(search: alpha)"),
    Ends(" 1"),
    Has("beta"),
];
const ESC_FIND: &[Cond] = &[RowLacks("(find: beta)"), Ends(" 1")];
const FIND_ACTIVE: &[Cond] = &[
    Lacks("Find next:"),
    Row("(search: alpha, find: beta)"),
    Ends(" 1"),
];
const SPOT: &[Cond] = &[
    Lacks("Tab Search"),
    Lacks("mgr.help"),
    Has("Folder"),
    Has("Spotter:"),
];
const CWD_BETA: &[Cond] = &[Has("b-inside"), Row("/w/files"), RowLacks("/w/files/")];
const CWD_NOTE: &[Cond] = &[Has("a note"), Row("/w/files"), RowLacks("/w/files/")];
const STILL_SEARCH: &[Cond] = &[Row("(search: alpha)"), Has("a-inside")];

fn holds(t: &str, conds: &[Cond]) -> bool {
    let row = t.lines().next().unwrap_or("");
    conds.iter().all(|c| match *c {
        Cond::Settled => Pair::files_settled(t),
        Cond::Has(s) => t.contains(s),
        Cond::Lacks(s) => !t.contains(s),
        Cond::Row(s) => row.contains(s),
        Cond::RowLacks(s) => !row.contains(s),
        Cond::Ends(s) => row.ends_with(s),
    })
}

fn type_ascii(pair: &mut Pair, text: &str) {
    for ch in text.chars() {
        let upper = ch.is_ascii_uppercase();
        let key = match ch.to_ascii_lowercase() {
            c @ 'a'..='z' => PK::from_raw(PK::A.raw() + (c as u16 - u16::from(b'a'))).unwrap(),
            ' ' => PK::SPACE,
            _ => panic!("unsupported char: {ch:?}"),
        };
        pair.key(key, if upper { Mod::SHIFT } else { Mod::empty() });
    }
}

fn current_frame(pair: &mut Pair) -> Frame {
    let name = Some(AttachName::of(std::process::id()).unwrap());
    let session = std::slice::from_mut(&mut pair.session);
    sessions::name_presentation(session, name, true, &pair.log);
    let attach = |_| match hello(&pair.session) {
        (orbs::ServerMessage::Attached, stream) => Ok(stream),
        (orbs::ServerMessage::Busy, _) => Err("presentation busy"),
        (other, _) => panic!("unexpected attach answer: {other:?}"),
    };
    let mut stream = poll_until("presentation attach", Duration::from_secs(5), attach).unwrap();
    loop {
        let mut bytes = vec![0; HEADER];
        stream.read_exact(&mut bytes).expect(CLOSED);
        bytes.resize(orbs::server_message_len(&bytes).unwrap().unwrap(), 0);
        stream.read_exact(&mut bytes[HEADER..]).expect(CLOSED);
        if let orbs::ServerMessage::Frame(frame) = orbs::decode_server_message(&bytes).unwrap() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return *frame;
        }
    }
}

fn entry_marker_style(frame: &Frame, name: &str) -> CellStyle {
    for row in &frame.rows {
        let mut bars = (0..row.cells.len()).filter(|&i| row.cells[i].text == "│");
        let (Some(a), Some(b)) = (bars.next(), bars.next()) else {
            continue;
        };
        let cells = &row.cells[a + 1..b];
        let mid: String = cells.iter().map(|c| c.text.as_str()).collect();
        if mid.contains(name) {
            return row.cells[a].style;
        }
    }
    panic!("entry {name:?} not found in middle pane of Frame");
}

#[derive(Default)]
struct Run {
    last: String,
    expected: Vec<String>,
    case: Option<&'static str>,
}

impl Run {
    fn cleanup(&self, pair: &Pair) {
        let Some(name) = self.case else { return };
        let calls = pair.eon_calls();
        assert_eq!(calls, self.expected, "{name}: eon calls after cleanup");
    }
    fn wait(&mut self, pair: &mut Pair, label: &str, conds: &[Cond]) -> String {
        let what = format!("{}: {label}", self.case.unwrap());
        pair.until(&what, |t| holds(t, conds))
    }
    fn key_wait(&mut self, pair: &mut Pair, key: PK, mods: Mod, label: &str, conds: &[Cond]) {
        pair.key(key, mods);
        self.last = self.wait(pair, label, conds);
    }
    fn run(&mut self, pair: &mut Pair, files: &str, steps: &[Act]) {
        for step in steps {
            match *step {
                Act::K(key) => pair.key(key, Mod::empty()),
                Act::KWait(k, l, c) => self.key_wait(pair, k, Mod::empty(), l, c),
                Act::Keys(keys) => keys.iter().for_each(|&k| pair.key(k, Mod::empty())),
                Act::M(key, mods) => pair.key(key, mods),
                Act::MWait(k, m, l, c) => self.key_wait(pair, k, m, l, c),
                Act::Txt(text) => type_ascii(pair, text),
                Act::Wait(label, conds) => self.last = self.wait(pair, label, conds),
                Act::Search => {
                    pair.key(PK::S, Mod::empty());
                    self.wait(pair, "fd prompt", &[Has("Search via fd:")]);
                    type_ascii(pair, "alpha");
                    self.key_wait(pair, PK::ENTER, Mod::empty(), "search view", SEARCH_VIEW);
                }
                Act::Quick(folders) => pair.quick_search_shown(folders),
                Act::Markers(checks) => {
                    let frame = current_frame(pair);
                    for &(entry, selected) in checks {
                        let style = entry_marker_style(&frame, entry);
                        let msg = format!("{} {entry}: {style:?}", self.case.unwrap());
                        let (fg, bg) = (style.foreground, style.background);
                        if selected {
                            let want = StyleColor::Rgb(frame.colors.palette[11]);
                            assert_eq!((fg, bg), (StyleColor::Palette(11), want), "{msg}");
                        } else {
                            assert_eq!(bg, StyleColor::None, "{msg}");
                            assert_ne!(fg, StyleColor::Palette(11), "{msg}");
                        }
                    }
                }
                Act::SpotHelp => {
                    let msg = format!("{}: expected", self.case.unwrap());
                    let rows: Vec<_> = self.last.lines().filter(|l| l.contains(SPOT_ROW)).collect();
                    assert_eq!(rows.len(), 1, "{msg} one Spot binding, got {rows:?}");
                    let row = rows[0];
                    assert!(row.contains("<S-Tab>"), "{msg} <S-Tab>, got {row:?}");
                }
                Act::Case(name) => {
                    self.cleanup(pair);
                    self.case = Some(name);
                    self.last.clear();
                }
                Act::Expect(kind) => {
                    let name = self.case.unwrap();
                    let tab = format!("tab directory t1 -- {files}");
                    let added = match kind {
                        Calls::None => vec![],
                        Calls::Hide => vec!["session --json".into(), "popup hide u1".into()],
                        Calls::Edit(s) => vec![format!("edit -- {files}{s}")],
                        Calls::TabDir(s) => vec!["session --json".into(), format!("{tab}{s}")],
                    };
                    self.expected.extend(added.iter().cloned());
                    if added.is_empty() {
                        let calls = pair.eon_calls();
                        assert_eq!(calls, self.expected, "{name}: unexpected eon calls");
                    } else {
                        let what = format!("{name}: {added:?}");
                        pair.turns_until(&what, |p| p.eon_calls(), |c| *c == self.expected);
                    }
                    self.last.clear();
                }
            }
        }
        self.cleanup(pair);
    }
}

const STEPS: &[Act] = &[
    Case("esc-visual"),
    Keys(&[PK::V, PK::ARROW_DOWN]),
    Wait("visual beta", &[Has("b-inside"), Ends("/w/files")]),
    KWait(PK::ESCAPE, "1st Esc commits 2", &[Ends(" 2")]),
    KWait(PK::ESCAPE, "2nd Esc clears", &[Ends("/w/files")]),
    Expect(Calls::None),
    KWait(PK::ARROW_UP, "settled", &[Settled]),
    Case("esc-search"),
    Search,
    KWait(PK::ESCAPE, "Esc leaves search", SETTLED_NORMAL),
    Expect(Calls::None),
    Case("ctrl-s-search"),
    Search,
    K(PK::SPACE),
    Wait("alpha selected", &[Row("(search: alpha)"), Ends(" 1")]),
    KWait(PK::SLASH, "find prompt", &[Has("Find next:")]),
    Txt("beta"),
    KWait(PK::ENTER, "find active", FIND_ACTIVE),
    MWait(PK::S, Mod::CTRL, "Ctrl+S keeps selection+find", CTRL_S),
    Markers(&[("alpha", true), ("beta", false)]),
    K(PK::N),
    Wait("n jumps beta", &[Has("b-inside"), Has("[1/1]"), Ends(" 1")]),
    Markers(&[("alpha", true), ("beta", false)]),
    KWait(PK::ESCAPE, "1st Esc clears find", ESC_FIND),
    KWait(PK::ESCAPE, "2nd Esc clears sel", &[Ends("/w/files")]),
    Markers(&[("alpha", false)]),
    Expect(Calls::None),
    KWait(PK::ARROW_UP, "settled", &[Settled]),
    Case("spot-and-unbound-b"),
    MWait(PK::TAB, Mod::SHIFT, "Spot", SPOT),
    KWait(PK::ESCAPE, "after Spot", &[Settled]),
    M(PK::B, Mod::SHIFT),
    KWait(PK::F1, "help", &[Has("mgr.help")]),
    Txt("Spot hovered"),
    Wait("Spot help row", &[Has(SPOT_ROW)]),
    SpotHelp,
    MWait(PK::C, Mod::CTRL, "settled", &[Settled]),
    Expect(Calls::None),
    Case("enter-folder"),
    K(PK::ENTER),
    Wait("entered alpha", &[Ends("/w/files/alpha"), Has("a-inside")]),
    Expect(Calls::None),
    KWait(PK::ARROW_LEFT, "back to files", &[Settled]),
    Case("enter-file-and-current-dir"),
    Keys(&[PK::ARROW_DOWN, PK::ARROW_DOWN]),
    Wait("note.txt", &[Has("a note")]),
    M(PK::ENTER, Mod::ALT),
    Expect(Calls::TabDir("")),
    Wait("cwd unchanged", CWD_NOTE),
    Expect(Calls::None),
    K(PK::ENTER),
    Expect(Calls::Edit("/note.txt")),
    Wait("files", &[Has("a note"), Has("Tab Search")]),
    Keys(&[PK::ARROW_UP, PK::ARROW_UP]),
    Wait("settled", &[Settled]),
    Case("alt-enter-folder"),
    KWait(PK::ARROW_DOWN, "beta", &[Has("b-inside")]),
    M(PK::ENTER, Mod::ALT),
    Expect(Calls::TabDir("/beta")),
    Wait("cwd unchanged", CWD_BETA),
    KWait(PK::ARROW_UP, "settled", &[Settled]),
    Case("alt-enter-search-folder-and-file"),
    Search,
    KWait(PK::ARROW_UP, "alpha in search", &[Has("a-inside")]),
    M(PK::ENTER, Mod::ALT),
    Expect(Calls::TabDir("/alpha")),
    Wait("still in search", STILL_SEARCH),
    Expect(Calls::None),
    KWait(PK::ARROW_DOWN, "note.txt in search", &[Has("a note")]),
    M(PK::ENTER, Mod::ALT),
    Expect(Calls::TabDir("")),
    Wait("still in search", &[Row("(search: alpha)"), Has("a note")]),
    KWait(PK::ESCAPE, "settled", SETTLED_NORMAL),
    Case("alt-enter-trash"),
    Keys(&[PK::G, PK::T]),
    Wait("in Trash", &[Row("trash://")]),
    M(PK::ENTER, Mod::ALT),
    Wait("refusal", &[Has("Not a folder on disk"), Row("trash://")]),
    KWait(PK::F1, "help ack", &[Has("mgr.help")]),
    MWait(PK::C, Mod::CTRL, "help closed", &[Lacks("mgr.help")]),
    Expect(Calls::None),
    MWait(PK::H, Mod::SHIFT, "back to files", &[Settled]),
    Case("tab-quick-search"),
    K(PK::TAB),
    Quick(&["alpha", "beta"]),
    K(PK::ESCAPE),
    Expect(Calls::Hide),
    Wait("settled", &[Settled]),
    Case("ctrl-c-close"),
    M(PK::C, Mod::CTRL),
    Expect(Calls::Hide),
    Case("ctrl-lbracket-close"),
    M(PK::BRACKET_LEFT, Mod::CTRL),
    Expect(Calls::Hide),
    Case("esc-close"),
    K(PK::ESCAPE),
    Expect(Calls::Hide),
];

#[test]
fn files_keys_follow_eon_c18() {
    let mut pair = Pair::start("files-keys", Start::default());
    let fd = pair.root.join("bin/fd");
    script(&fd, "#!/bin/sh\nprintf 'alpha\\nnote.txt\\n'\n");
    let files = pair.root.join("w/files").display().to_string();
    let first = pair.files_shown().lines().next().unwrap_or("").to_string();
    assert!(first.ends_with("/w/files"), "row0: {:?}", first);
    assert!(pair.eon_calls().is_empty(), "{:?}", pair.eon_calls());
    Run::default().run(&mut pair, &files, STEPS);
}
