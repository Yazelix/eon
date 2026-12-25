//! The laws of EONW v53 (EON-C10, C11, C28, C39), fuzzed with proptest.
//! Requests, which any same-UID process may send a supervisor, have a
//! structural strategy; responses and subscription messages grow from seed
//! values by byte sweeps. Each law is stated once, for every codec it binds.

use super::super::subscription::tests::samples;
use super::*;
use crate::stop;
use proptest::{
    prelude::*,
    sample::{Index, select},
    test_runner::{Config, RngSeed},
};
use std::fmt::Debug;

type Law = std::result::Result<(), TestCaseError>;

fn config() -> Config {
    Config {
        cases: 256,
        rng_seed: RngSeed::Fixed(0x0e0a_c010),
        failure_persistence: None,
        ..Config::default()
    }
}

/// One codec's functions, with the frame length its reader uses.
struct Codec<T> {
    encode: fn(&T) -> Result<Vec<u8>>,
    decode: fn(&[u8]) -> Result<T>,
    len: fn(&[u8]) -> Result<usize>,
}

const REQUESTS: Codec<Request> = Codec {
    encode: encode_request,
    decode: decode_request,
    len: declared_message_len,
};
const RESPONSES: Codec<Response> = Codec {
    encode: encode_response,
    decode: decode_response,
    len: declared_response_len,
};
const LIFECYCLE: Codec<LifecycleResponse> = Codec {
    encode: encode_lifecycle_response,
    decode: decode_lifecycle_response,
    len: declared_message_len,
};
const EVENTS: Codec<SubscriptionMessage> = Codec {
    encode: encode_subscription_message,
    decode: decode_subscription_message,
    len: declared_message_len,
};

impl<T: Clone + Debug + PartialEq> Codec<T> {
    fn bytes(&self, value: &T) -> Vec<u8> {
        (self.encode)(value).expect("a seed encodes")
    }

    /// `bytes`, the encoding of `value`, decode to it; its frame length is
    /// its whole encoding, which keeps the `EONW` and version 53 prefix and
    /// is never a Reserved Stop.
    fn round_trips(&self, value: &T, bytes: &[u8]) -> Law {
        prop_assert_eq!((self.decode)(bytes), Ok(value.clone()));
        prop_assert_eq!((self.len)(bytes), Ok(bytes.len()));
        prop_assert_eq!(&bytes[..6], b"EONW\x35\x00");
        prop_assert_eq!(stop::version(bytes), Some(VERSION));
        prop_assert!(!stop::is_reserved(bytes));
        Ok(())
    }

    /// The round trip of every seed, each of which must encode.
    fn seeds_round_trip(&self, seeds: &[T]) -> Law {
        seeds
            .iter()
            .try_for_each(|seed| self.round_trips(seed, &self.bytes(seed)))
    }

    /// Bytes that decode are the canonical encoding of their value; no input
    /// panics, and no frame length passes the History bound.
    fn accepts_only_canonical(&self, bytes: &[u8]) -> Law {
        if let Ok(value) = (self.decode)(bytes) {
            prop_assert_eq!((self.encode)(&value), Ok(bytes.to_vec()), "{:?}", value);
        }
        if let Ok(len) = (self.len)(bytes) {
            prop_assert!(len <= MAX_HISTORY_MESSAGE_BYTES, "{len}");
        }
        Ok(())
    }

    /// The canonical law over every overwrite of one byte of `seed` with
    /// `value`, and every insertion (appending included) or removal of one
    /// payload byte with the payload length fixed up, but inside a run of
    /// equal bytes (the maximal fixtures' bulk), whose ends stand for it.
    fn sweep(&self, seed: &[u8], value: u8) -> Law {
        let around = |at: usize| seed.get(at.wrapping_sub(1)..=at + 1);
        for at in (0..=seed.len()).filter(|&at| !around(at).is_some_and(|w| w == [w[0]; 3])) {
            for (cut, put) in [(1, Some(value)), (0, Some(value)), (1, None)] {
                let overwrite = cut == 1 && put.is_some();
                if at + cut > seed.len() || (!overwrite && at < HEADER_BYTES) {
                    continue;
                }
                let mut bytes = [&seed[..at], put.as_slice(), &seed[at + cut..]].concat();
                if !overwrite {
                    let payload = u32::try_from(bytes.len() - HEADER_BYTES).expect("small");
                    bytes[8..12].copy_from_slice(&payload.to_le_bytes());
                }
                self.accepts_only_canonical(&bytes)?;
            }
        }
        Ok(())
    }

    /// A strict prefix is Truncated, and so is its frame length below a
    /// header.
    fn refuses_prefix(&self, bytes: &[u8], cut: Index) -> Law {
        let cut = cut.index(bytes.len());
        prop_assert_eq!((self.decode)(&bytes[..cut]), Err(Error::Truncated));
        if cut < HEADER_BYTES {
            prop_assert_eq!((self.len)(&bytes[..cut]), Err(Error::Truncated));
        }
        Ok(())
    }
}

/// Every response and lifecycle response kind, with edge values.
fn responses() -> (Vec<Response>, Vec<LifecycleResponse>) {
    let pane = || terminal_target(TargetId::Pane("p2".into()), "terminal-2");
    let failure = Failure {
        checkpoint: None,
        code: "busy".into(),
        detail: "no".into(),
    };
    let responses = vec![
        Response::Snapshot(snapshot()),
        Response::Snapshot(attention_queue_snapshot()),
        Response::Failure(failure.clone()),
        Response::Ended(Ended {
            generation: "g1-00000000000000000000000000000001".into(),
        }),
        Response::Confirm(close_scope()),
        Response::Text(maximal_text("a\n\u{4e00}".into())),
        Response::History(maximal_history(String::new())),
        Response::Sent(Sent {
            target: pane(),
            caller: Some(pane()),
            bracketed: true,
            enter_delay_ms: MAX_ENTER_DELAY_MS,
        }),
        Response::Editing(Editing {
            target: pane(),
            caller: None,
            popup: terminal_target(TargetId::Popup("u1".into()), "terminal-3"),
        }),
    ];
    let lifecycle = vec![
        LifecycleResponse::Runtime(runtime_fixture()),
        LifecycleResponse::Failure(failure),
    ];
    (responses, lifecycle)
}

/// An ID-like field: valid, at and past the 128-byte bound, or with
/// characters no ID takes.
fn id() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-z0-9]{1,6}",
        1 => "[a-zA-Z0-9_./ -]{0,3}",
        1 => "\\PC{1,3}",
        1 => Just("i".repeat(MAX_ID_BYTES)),
        1 => Just("i".repeat(MAX_ID_BYTES + 1)),
    ]
}

fn typed_id(
    valid: impl Strategy<Value = String>,
    wrong_kind: impl Strategy<Value = String>,
) -> impl Strategy<Value = String> {
    prop_oneof![8 => valid, 1 => wrong_kind, 1 => id().prop_map(|id| format!(".{id}"))]
}

fn local(kinds: &'static [u8], wrong_kind: &'static [u8]) -> impl Strategy<Value = String> {
    let numbered = |kinds: &'static [u8]| {
        (any::<Index>(), 1..=u64::MAX)
            .prop_map(move |(at, n)| format!("{}{n}", char::from(*at.get(kinds))))
    };
    typed_id(numbered(kinds), numbered(wrong_kind))
}

fn target() -> impl Strategy<Value = WorkspaceTarget> {
    prop_oneof![
        id().prop_map(WorkspaceTarget::Name),
        typed_id("ps-[a-f0-9]{48}", "g1-[a-f0-9]{32}").prop_map(WorkspaceTarget::PersistentId),
        local(b"s", b"t").prop_map(WorkspaceTarget::LocalId),
    ]
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=12)
}

fn workspace_action() -> impl Strategy<Value = WorkspaceAction> {
    use {Direction::*, WorkspaceAction::*};
    let direction = || select(vec![Left, Right, Up, Down]);
    prop_oneof![
        select(vec![
            Inspect,
            InspectRuntime,
            InspectPresentation,
            CreateTab
        ]),
        any::<bool>().prop_map(|workspace| Present { workspace }),
        (id(), any::<[u16; 3]>()).prop_map(|(venus, [eonw, orbs, orbf])| ReloadPresentation {
            venus,
            eonw,
            orbs,
            orbf,
        }),
        (prop::option::of(id()), any::<bool>())
            .prop_map(|(name, focus)| NewWorkspace { name, focus }),
        target().prop_map(|workspace| InspectWorkspace { workspace }),
        target().prop_map(|workspace| SwitchWorkspace { workspace }),
        target().prop_map(|workspace| CloseWorkspace { workspace }),
        (prop::option::of(target()), id())
            .prop_map(|(workspace, name)| RenameWorkspace { workspace, name }),
        local(b"tpu", b"s").prop_map(FocusId),
        direction().prop_map(Focus),
        direction().prop_map(Move),
        local(b"t", b"p").prop_map(|tab| CloseTab { tab }),
        (local(b"t", b"p"), bytes())
            .prop_map(|(tab, directory)| SetTabDirectory { tab, directory }),
    ]
}

/// Every action kind.
fn action() -> impl Strategy<Value = Action> {
    use Action::*;
    let (tab, pane, popup, terminal) = (
        || local(b"t", b"p"),
        || local(b"p", b"u"),
        || local(b"u", b"p"),
        || local(b"pu", b"t"),
    );
    // Mostly absolute paths, which `Edit` and `RevealFiles` require.
    let path = || prop_oneof![4 => "/[a-z./]{0,10}", 1 => id()];
    let (some, argv) = (
        || prop::option::of(id()),
        || prop::collection::vec(bytes(), 0..=3),
    );
    let input = prop_oneof![
        "\\PC{0,24}|[\\x00-\\x1f]{1,3}".prop_map(TerminalInput::Paste),
        Just(TerminalInput::Enter),
        (
            prop_oneof![4 => 0u8..=15, 1 => any::<u8>()],
            select(vec!["KeyA", "Digit0", "F12", "F13", "ArrowUp", "a", ""])
        )
            .prop_map(|(modifiers, key)| TerminalInput::Key(TerminalKey {
                modifiers,
                key: key.into(),
            })),
    ];
    let send_target = prop_oneof![
        terminal().prop_map(SendTarget::Id),
        some().prop_map(|expected_terminal| SendTarget::Focused { expected_terminal }),
    ];
    let consent = (
        typed_id("g1-[a-f0-9]{32}", "ps-[a-f0-9]{48}"),
        prop::collection::vec(id(), 1..=3),
        select(vec![CloseEnd::Column, CloseEnd::Session, CloseEnd::Window]),
    )
        .prop_map(|(generation, runs, end)| CloseConsent {
            generation,
            runs,
            end,
        });
    let kind = select(vec![EventKind::Workspace, EventKind::Pane, EventKind::Busy]);
    let intent = select(vec![
        InvokeIntent::Toggle,
        InvokeIntent::Focus,
        InvokeIntent::Show,
    ]);
    let kinds = prop::collection::vec(kind, 0..=3);
    let states = prop::collection::vec(
        select(vec![AttentionState::NeedsInput, AttentionState::Idle]),
        0..=2,
    );
    let filter = (
        prop::collection::vec(target(), 0..=2),
        prop::collection::vec(tab(), 0..=2),
        prop::collection::vec(terminal(), 0..=2),
        kinds,
        states,
    )
        .prop_map(|(workspaces, tabs, targets, kinds, states)| Filter {
            workspaces,
            tabs,
            targets,
            kinds,
            states,
        });
    let resume =
        prop::option::of((id(), any::<u64>()).prop_map(|(stream, seq)| Resume { stream, seq }));
    prop_oneof![
        16 => workspace_action().prop_map(Workspace),
        9 => select(vec![
            CreateColumn,
            ToggleSidebar,
            NextAttention,
            PreviousAttention,
            InputLock(super::InputLock::Toggle),
            InputLock(super::InputLock::Lock),
            InputLock(super::InputLock::Unlock),
            MovePaneSideways(Side::Left),
            MovePaneSideways(Side::Right),
        ]),
        1 => (tab(), id(), prop::option::of(popup()), intent).prop_map(|(tab, entry, expected_instance, intent)| {
            InvokePopup {
                tab,
                entry,
                expected_instance,
                intent,
            }
        }),
        1 => (tab(), popup()).prop_map(|(tab, instance)| DismissPopup(PopupTarget { tab, instance })),
        1 => pane().prop_map(|pane| ClosePane { pane }),
        4 => (pane(), prop::option::of(consent))
            .prop_map(|(pane, consent)| CloseColumn { pane, consent }),
        1 => (pane(), some(), some()).prop_map(|(pane, name, tag)| RenamePane { pane, name, tag }),
        1 => path().prop_map(|file| Edit { file: file.into_bytes() }),
        1 => (prop::option::of(tab()), path()).prop_map(|(tab, path)| RevealFiles { tab, path }),
        1 => (prop::option::of(tab()), argv(), any::<bool>()).prop_map(|(tab, argv, focus)| CreatePane {
            tab,
            argv,
            focus
        }),
        1 => (bytes(), argv(), any::<bool>()).prop_map(|(directory, argv, focus)| LaunchTab {
            directory,
            argv,
            focus,
        }),
        1 => any::<bool>().prop_map(|open| SetSidebar { open }),
        1 => (tab(), terminal()).prop_map(|(tab, target)| FocusAttention { tab, target }),
        1 => terminal().prop_map(|target| ReadTerminal { target }),
        1 => terminal().prop_map(|target| ReadTerminalHistory { target }),
        1 => terminal().prop_map(|target| EditTerminalHistory { target }),
        1 => (send_target, input, any::<bool>()).prop_map(|(target, input, force)| SendTerminal {
            target,
            input,
            force,
        }),
        4 => (filter, resume).prop_map(|(filter, after)| Subscribe { filter, after }),
    ]
}

fn request() -> impl Strategy<Value = Request> {
    (id(), prop::option::of(id()), action()).prop_map(|(id, caller, action)| Request {
        id,
        caller,
        action,
    })
}

/// No wildcard: a new action fails the build here until `action()` has it.
fn generated(action: &Action) {
    use {Action::*, WorkspaceAction::*};
    match action {
        Workspace(Inspect | InspectWorkspace { .. } | InspectRuntime | InspectPresentation) => {}
        Workspace(Present { .. } | ReloadPresentation { .. } | CreateTab | NewWorkspace { .. }) => {
        }
        Workspace(SwitchWorkspace { .. } | RenameWorkspace { .. } | CloseWorkspace { .. }) => {}
        Workspace(FocusId(_) | Focus(_) | Move(_) | CloseTab { .. } | SetTabDirectory { .. }) => {}
        InputLock(_) | InvokePopup { .. } | DismissPopup(_) | CreateColumn | ClosePane { .. } => {}
        CloseColumn { .. } | RenamePane { .. } | MovePaneSideways(_) | Edit { .. } => {}
        RevealFiles { .. } | CreatePane { .. } | LaunchTab { .. } | ToggleSidebar => {}
        SetSidebar { .. } | FocusAttention { .. } | NextAttention | PreviousAttention => {}
        ReadTerminal { .. } | ReadTerminalHistory { .. } | EditTerminalHistory { .. } => {}
        SendTerminal { .. } | Subscribe { .. } => {}
    }
}

proptest! {
    #![proptest_config(config())]

    /// EON-C10, C11, C28, C39: every generated request that encodes decodes
    /// to itself, keeps the fixed six-byte prefix and is no Reserved Stop.
    /// `eonw_seeds_round_trip` states the law for every response and
    /// subscription message seed.
    #[test]
    fn eonw_values_round_trip(request in request()) {
        generated(&request.action);
        if let Ok(bytes) = encode_request(&request) {
            REQUESTS.round_trips(&request, &bytes)?;
        }
    }

    /// EON-C10: bytes that decode are exactly the canonical encoding of what
    /// they decode to, so no value has a second spelling; no input panics,
    /// and no frame length passes the largest bound.
    #[test]
    fn eonw_decoders_accept_only_canonical_bytes(
        noise in prop::collection::vec(any::<u8>(), 0..=64),
        seed in request().prop_filter_map("encodes", |request| encode_request(&request).ok()),
        at in any::<Index>(),
        value in prop_oneof![0u8..=2, Just(0x80), Just(0xff), any::<u8>()],
    ) {
        REQUESTS.accepts_only_canonical(&noise)?;
        RESPONSES.accepts_only_canonical(&noise)?;
        LIFECYCLE.accepts_only_canonical(&noise)?;
        EVENTS.accepts_only_canonical(&noise)?;
        let (responses, lifecycle) = responses();
        REQUESTS.sweep(&seed, value)?;
        RESPONSES.sweep(&RESPONSES.bytes(at.get(&responses)), value)?;
        LIFECYCLE.sweep(&LIFECYCLE.bytes(at.get(&lifecycle)), value)?;
        EVENTS.sweep(&EVENTS.bytes(at.get(&samples())), value)?;
    }

    /// EON-C10 (malformed and incompatible input fails within the bound):
    /// every strict prefix of every message is refused as Truncated.
    #[test]
    fn eonw_decoders_refuse_truncation(
        request in request().prop_filter_map("encodes", |request| encode_request(&request).ok()),
        seed in any::<Index>(),
        cut in any::<Index>(),
    ) {
        let (responses, lifecycle) = responses();
        REQUESTS.refuses_prefix(&request, cut)?;
        RESPONSES.refuses_prefix(&RESPONSES.bytes(seed.get(&responses)), cut)?;
        LIFECYCLE.refuses_prefix(&LIFECYCLE.bytes(seed.get(&lifecycle)), cut)?;
        EVENTS.refuses_prefix(&EVENTS.bytes(seed.get(&samples())), cut)?;
    }

    /// EON-C39: a subscription's messages, written back to back and cut at
    /// any points, read back through the frame length alone as the same
    /// messages in the same order; no EOF framing is needed.
    #[test]
    fn subscription_stream_splits_anywhere(
        events in prop::collection::vec(select(samples()), 1..=4),
        cuts in prop::collection::vec(any::<Index>(), 0..=6),
    ) {
        let stream: Vec<u8> = events.iter().flat_map(|event| EVENTS.bytes(event)).collect();
        let mut cuts: Vec<usize> = cuts.iter().map(|cut| cut.index(stream.len() + 1)).collect();
        cuts.extend([0, stream.len()]);
        cuts.sort_unstable();
        let (mut unread, mut read) = (Vec::new(), Vec::new());
        for piece in cuts.windows(2) {
            unread.extend_from_slice(&stream[piece[0]..piece[1]]);
            while unread.len() >= HEADER_BYTES {
                let len = declared_message_len(&unread).expect("a valid header");
                if unread.len() < len {
                    break;
                }
                read.push(decode_subscription_message(&unread[..len]).expect("a whole frame"));
                unread.drain(..len);
            }
        }
        prop_assert!(unread.is_empty());
        prop_assert_eq!(read, events);
    }

}

/// EON-C10, C11, C28, C39: the round trip law over every seed, each of which
/// must encode. No wildcard: a new kind fails the build here until it has a
/// seed.
#[test]
fn eonw_seeds_round_trip() -> Law {
    use {LifecycleResponse as L, Response as R, SubscriptionMessage as S};
    let (responses, lifecycle) = responses();
    for response in &responses {
        match response {
            R::Snapshot(_) | R::Failure(_) | R::Ended(_) | R::Confirm(_) | R::Text(_) => {}
            R::Sent(_) | R::History(_) | R::Editing(_) => {}
        }
    }
    for response in &lifecycle {
        let (L::Runtime(_) | L::Failure(_)) = response;
    }
    for message in &samples() {
        match message {
            S::Subscribed { .. } | S::Tabs { .. } | S::Event { .. } | S::Gap { .. } => {}
            S::End { .. } | S::Failure { .. } => {}
        }
    }
    RESPONSES.seeds_round_trip(&responses)?;
    LIFECYCLE.seeds_round_trip(&lifecycle)?;
    EVENTS.seeds_round_trip(&samples())
}

/// The counterexample `eonw_decoders_accept_only_canonical_bytes` found: an
/// attention event that spells `closed: false` with an explicit 0 byte,
/// which no encoder writes, decoded as the event without it.
#[test]
fn attention_event_refuses_an_explicit_open_byte() {
    let open = samples().into_iter().find(|message| {
        matches!(
            message,
            SubscriptionMessage::Event(Event {
                change: Change::Attention { closed: false, .. },
                ..
            })
        )
    });
    let mut bytes = EVENTS.bytes(&open.expect("an open attention sample"));
    bytes.push(0);
    bytes[8] += 1; // the payload length's low byte
    let refused = Err(Error::InvalidValue { field: "closed" });
    assert_eq!(decode_subscription_message(&bytes), refused);
}
