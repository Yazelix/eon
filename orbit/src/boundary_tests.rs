//! The laws of the host's half of the boundary (docs/HOST.md), fuzzed with
//! proptest. The boundary has no contract ID: docs/HOST.md owns it. Each Rust
//! half goes one way and the worker's halves come from the same schema, so no
//! round-trip law is stated here; a test-side encoder would be a second schema.

use crate::boundary::{
    Decision, Direction, Effect, Fact, FirstMessage, Flags, Foreground, ManagementEvent,
    Selected as Outcome, SelectionKind, TickState, WheelInput,
};
use proptest::{
    prelude::*,
    sample::select,
    test_runner::{Config, RngSeed},
};

fn config() -> Config {
    Config {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x0b17_b0d4),
        failure_persistence: None,
        ..Config::default()
    }
}

/// `0`, or digits without a leading zero or sign.
fn canonical(word: &str) -> bool {
    word == "0"
        || (!word.starts_with('0')
            && !word.is_empty()
            && word.bytes().all(|byte| byte.is_ascii_digit()))
}

fn flags() -> impl Strategy<Value = Flags> {
    any::<u32>().prop_map(|bits| {
        let bit = |n: u32| bits >> n & 1 == 1;
        Flags {
            held: bit(0),
            routed: bit(1),
            room: bit(2),
            alternate: bit(3),
            frame_room: bit(4),
            above_live: bit(5),
            clipboard: bit(6),
            clipboard_overflow: bit(7),
            tracking: bit(8),
            shift: bit(9),
            unanchored: bit(10),
            result_frame_room: bit(11),
            outside: bit(12),
            host_room: bit(13),
            terminal_room: bit(14),
            pty_full: bit(15),
            metadata_changed: bit(16),
            metadata_fresh: bit(17),
        }
    })
}

/// Every fact kind, with numbers biased to their widest decimal spellings. A
/// small enum field is written as its discriminant, so its largest value
/// stands for the rest.
fn fact() -> impl Strategy<Value = Fact> {
    use Fact::*;
    let n = || prop_oneof![Just(0), Just(u32::MAX), any::<u32>()];
    let r = || prop_oneof![Just(0), Just(u64::MAX), any::<u64>()];
    let (b, down) = (any::<bool>, Direction::Down);
    prop_oneof![
        select(vec![
            PtyClosed,
            Pressured,
            NotReaped,
            Finished,
            RoleRepeated,
            ObserverGone,
            Expired,
            Crowded,
            ObserverMessage,
            ReturnToLive,
            Peer(FirstMessage::Stranger),
            Applied(Effect::Closed),
            Wheel(WheelInput::PtyFull),
            Management(ManagementEvent::Invalid),
            ProgramStatus(Foreground::Other),
        ]),
        n().prop_map(|pid| Started { pid }),
        n().prop_map(|pid| Fault { pid }),
        n().prop_map(|status| Reaped { status }),
        n().prop_map(|status| ExitedBeforeStop { status }),
        b().prop_map(|full| Closed { full }),
        b().prop_map(|version| Refused { version }),
        b().prop_map(|drained| ChildExited { drained }),
        b().prop_map(|marks| Output {
            foreground: Foreground::Other,
            marks
        }),
        b().prop_map(|presented| Selected {
            outcome: Outcome::Ticked,
            presented
        }),
        r().prop_map(move |revision| PreviewSuperseded {
            revision,
            direction: down
        }),
        r().prop_map(move |revision| PreviewVertical {
            revision,
            direction: down
        }),
        r().prop_map(|revision| Selection {
            kind: SelectionKind::Copy,
            revision
        }),
        (r(), n()).prop_map(|(revision, rows)| ScrollVertical { revision, rows }),
        (n(), n()).prop_map(move |(x, y)| Tick {
            state: TickState::AnchorLost,
            direction: down,
            x,
            y
        }),
        any::<[bool; 4]>().prop_map(|[delivered, idle, capped, due]| Resources {
            delivered,
            idle,
            capped,
            due
        }),
    ]
}

/// No wildcard: a new fact fails the build here until `fact()` generates it.
fn generated(fact: &Fact) {
    use Fact::*;
    match fact {
        Started { .. } | Output { .. } | PtyClosed | Peer(_) | Applied(_) | Closed { .. } => {}
        Pressured | Reaped { .. } | NotReaped | Finished | RoleRepeated | Refused { .. } => {}
        ObserverGone | Expired | PreviewVertical { .. } | Fault { .. } | Wheel(_) | Crowded => {}
        Selection { .. } | Selected { .. } | Tick { .. } | Management(_) | ChildExited { .. } => {}
        ObserverMessage | ScrollVertical { .. } | ReturnToLive | ProgramStatus(_) => {}
        ExitedBeforeStop { .. } | Resources { .. } | PreviewSuperseded { .. } => {}
    }
}

proptest! {
    #![proptest_config(config())]

    /// docs/HOST.md: every fact, with any flags, is one line of canonical
    /// decimal words separated by single spaces (its code, the flags word and
    /// its fields) ending in its only newline, and fits one write under
    /// PIPE_BUF: at most 512 bytes, POSIX's minimum and macOS's value.
    #[test]
    fn fact_is_one_canonical_line_under_pipe_buf(fact in fact(), flags in flags()) {
        generated(&fact);
        let line = fact.line(flags);
        let body = line.strip_suffix('\n');
        prop_assert!(line.len() <= 512, "{} bytes: {line:?}", line.len());
        prop_assert!(
            body.is_some_and(|body| body.split(' ').count() >= 2 && body.split(' ').all(canonical)),
            "{line:?}"
        );
    }

    /// docs/HOST.md: decoding any line never panics, and a line decodes only
    /// when every word is canonical decimal. The test below makes each word
    /// non-canonical in turn.
    #[test]
    fn decision_decode_accepts_only_canonical_lines(line in any::<String>()) {
        if Decision::decode(&line).is_some() {
            prop_assert!(line.split(' ').all(canonical), "{line:?}");
        }
    }
}

/// The counterexamples `decision_decode_accepts_only_canonical_lines` found
/// before the decoder refused signed and zero-padded words.
#[test]
fn decision_decode_refuses_signed_and_zero_padded_words() {
    for line in ["+1", "01"] {
        assert_eq!(Decision::decode(line), None, "{line:?}");
    }
    assert_eq!(Decision::decode("1"), Some(Decision::Attach));
}

/// docs/HOST.md: with argument words 0 and 1, valid for every argument kind,
/// each of the 48 codes decodes at exactly one word count, its own, and that
/// line stops decoding when a word gets a sign or leading zero, overflows or
/// is empty. Seven argument words pass the largest count, five.
#[test]
fn decision_decode_takes_exactly_its_codes_words() {
    for bits in 0..1u8 << 7 {
        let args = (0..7).map(|n| (bits >> n & 1).to_string());
        for code in 0..=50 {
            let mut words = vec![code.to_string()];
            words.extend(args.clone());
            let decodes = |words: &[String]| Decision::decode(&words.join(" ")).is_some();
            let counts: Vec<usize> = (1..=8).filter(|&n| decodes(&words[..n])).collect();
            assert_eq!(counts.len(), usize::from(code < 48), "{words:?}");
            for n in counts {
                for (at, wrong) in
                    (0..n).flat_map(|at| ["+1", "01", "00", "4294967296", ""].map(|w| (at, w)))
                {
                    let mut line = words[..n].to_vec();
                    line[at] = wrong.into();
                    assert!(!decodes(&line), "{line:?}");
                }
            }
        }
    }
}
