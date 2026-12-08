use super::codec::{
    CLIENT_HELLO, CLIENT_PASTE, SERVER_BUSY, SERVER_CLIPBOARD_WRITE, SERVER_COPIED_TEXT,
    SERVER_FAILURE, SERVER_FRAME, SERVER_RESOURCE_ANNOUNCE, SERVER_RESOURCE_CHUNK,
    SERVER_SCROLL_VIEWPORT, mouse_action_tag,
};
use super::*;
use crate::{
    Capabilities, Cell, CellStyle, CellWidth, Colors, Cursor, CursorShape, Dimensions,
    FRAME_BUDGET_BYTES, Frame, Graphics, ImageLayer, MAX_FRAME_BYTES, MAX_PLACEMENTS,
    MIN_FRAME_BYTES, PALETTE_LEN, Placement, PlacementState, Rgb, Row, Screen, SourceRect,
    StyleColor, Underline,
};

fn frame() -> Frame {
    Frame {
        revision: 7,
        dimensions: Dimensions { cols: 1, rows: 1 },
        screen: Screen::Primary,
        scroll_position: crate::ScrollPosition {
            rows_from_live: 3,
            history_rows: 9,
        },
        title: "session".into(),
        working_directory: "/tmp".into(),
        capabilities: Capabilities { hyperlinks: true },
        colors: Colors {
            background: Rgb::BLACK,
            foreground: Rgb {
                r: 240,
                g: 240,
                b: 240,
            },
            cursor: None,
            palette: [Rgb::BLACK; PALETTE_LEN],
        },
        cursor: Cursor {
            visible: true,
            blinking: false,
            password_input: false,
            shape: CursorShape::Block,
            viewport: None,
        },
        rows: vec![Row {
            wrapped: false,
            wrap_continuation: false,
            cells: vec![Cell {
                width: CellWidth::Narrow,
                style: CellStyle {
                    foreground: StyleColor::None,
                    background: StyleColor::None,
                    underline_color: StyleColor::None,
                    bold: false,
                    italic: false,
                    faint: false,
                    blink: false,
                    inverse: false,
                    invisible: false,
                    strikethrough: false,
                    overline: false,
                    selected: false,
                    protected: false,
                    underline: Underline::None,
                },
                text: "界".into(),
                hyperlink: "https://example.test".into(),
            }],
        }],
        graphics: None,
    }
}

fn announce(format: PixelFormat, width: u32, height: u32) -> ResourceAnnounce {
    ResourceAnnounce::new(5, 2, format, width, height).unwrap()
}

fn header(kind: u8, payload: usize) -> [u8; HEADER_BYTES] {
    let mut header = [0; HEADER_BYTES];
    header[..4].copy_from_slice(MAGIC);
    header[4..6].copy_from_slice(&VERSION.to_le_bytes());
    header[6] = kind;
    header[8..12].copy_from_slice(&(payload as u32).to_le_bytes());
    header
}

#[test]
fn every_client_message_round_trips() {
    let messages = [
        ClientMessage::Hello,
        ClientMessage::ObserveMetadata,
        ClientMessage::ReturnToLive,
        ClientMessage::Key(KeyEvent {
            action: KeyAction::Repeat,
            key: PhysicalKey::A,
            modifiers: Modifiers::CTRL
                .union(Modifiers::SHIFT)
                .union(Modifiers::SHIFT_SIDE),
            consumed_modifiers: Modifiers::SHIFT,
            composing: true,
            text: Some("e\u{301}".into()),
            unshifted_codepoint: Some('e'),
        }),
        ClientMessage::Mouse(MouseEvent {
            action: MouseAction::Motion,
            button: Some(MouseButton::Eleven),
            modifiers: Modifiers::ALT,
            x: 12.5,
            y: 4.25,
        }),
        ClientMessage::Focus(FocusEvent::Gained),
        ClientMessage::Paste(b"first\nsecond\0\xff".to_vec()),
        ClientMessage::Resize(SurfaceSize {
            cols: 100,
            rows: 40,
            screen_width: 920,
            screen_height: 740,
            cell_width: 9,
            cell_height: 18,
            padding_top: 10,
            padding_bottom: 10,
            padding_left: 10,
            padding_right: 10,
        }),
        ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: 42,
            position: SelectionPosition { x: 31.5, y: 72.25 },
            time_ns: 1_000_000_000,
            modifiers: Modifiers::SHIFT,
        }),
        ClientMessage::Selection(SelectionAction::Update {
            position: SelectionPosition { x: 49.5, y: 108.25 },
            modifiers: Modifiers::CTRL,
        }),
        ClientMessage::Selection(SelectionAction::Finish {
            position: SelectionPosition { x: 67.5, y: 144.25 },
            modifiers: Modifiers::ALT,
        }),
        ClientMessage::Selection(SelectionAction::Autoscroll {
            direction: VerticalDirection::Up,
            position: SelectionPosition { x: 12.5, y: 0.25 },
        }),
        ClientMessage::Selection(SelectionAction::Autoscroll {
            direction: VerticalDirection::Down,
            position: SelectionPosition { x: 12.5, y: 82.25 },
        }),
        ClientMessage::Selection(SelectionAction::Cancel),
        ClientMessage::Selection(SelectionAction::Copy),
    ];

    for message in messages {
        let encoded = encode_client_message(&message).unwrap();
        let canonical: &[u8] = match &message {
            ClientMessage::Key(key) => {
                let mut without_text = key.clone();
                without_text.text = None;
                let absent = ClientMessage::Key(without_text);
                let golden = include_bytes!("../../testdata/orbs-v16-key-none.bin");
                assert_eq!(encode_client_message(&absent).unwrap(), golden);
                assert_eq!(decode_client_message(golden).unwrap(), absent);
                include_bytes!("../../testdata/orbs-v16-key-text.bin")
            }
            ClientMessage::Resize(_) => include_bytes!("../../testdata/orbs-v16-resize.bin"),
            _ => &encoded,
        };
        assert_eq!(encoded, canonical);
        assert_eq!(
            client_message_len(canonical).unwrap(),
            Some(canonical.len())
        );
        assert_eq!(decode_client_message(canonical).unwrap(), message);
    }
}

#[test]
fn every_server_message_round_trips() {
    let messages = [
        ServerMessage::Attached,
        ServerMessage::ObservingMetadata,
        ServerMessage::Metadata(Metadata {
            revision: 0x0102_0304_0506_0708,
            title: "Codex ◐".into(),
            working_directory: "file:///tmp/eon session".into(),
        }),
        ServerMessage::Busy,
        ServerMessage::Frame(Box::new(frame())),
        ServerMessage::Accepted,
        ServerMessage::SelectionFinished { frame_revision: 9 },
        ServerMessage::Failure(Failure {
            code: FailureCode::InvalidInput,
            detail: "bad key".into(),
        }),
        ServerMessage::Failure(Failure {
            code: FailureCode::PreviewSuperseded,
            detail: "scroll preview superseded".into(),
        }),
        ServerMessage::CopiedText {
            location: ClipboardLocation::Selection,
            text: "first\n界e\u{301}".into(),
        },
        ServerMessage::CopiedText {
            location: ClipboardLocation::Standard,
            text: String::new(),
        },
        ServerMessage::ClipboardWrite {
            location: ClipboardLocation::Primary,
            text: "copied by zellij".into(),
        },
        ServerMessage::Exited { code: 17 },
        ServerMessage::ResourceAnnounce(announce(PixelFormat::Rgb, 600, 900)),
        ServerMessage::ResourceAnnounce(announce(PixelFormat::Rgba, 1, 1)),
        ServerMessage::ResourceChunk(ResourceChunk {
            resource: u64::MAX,
            index: 8,
            bytes: vec![7; RESOURCE_CHUNK_BYTES as usize],
        }),
        ServerMessage::ResourceChunk(ResourceChunk {
            resource: 0,
            index: 0,
            bytes: vec![1],
        }),
        ServerMessage::ResourceRetire { resource: 5 },
    ];

    for message in messages {
        let encoded = encode_server_message(&message).unwrap();
        let canonical: &[u8] = match message {
            ServerMessage::Metadata(_) => include_bytes!("../../testdata/orbs-v16-metadata.bin"),
            _ => &encoded,
        };
        assert_eq!(encoded, canonical);
        assert_eq!(
            server_message_len(canonical).unwrap(),
            Some(canonical.len())
        );
        assert_eq!(decode_server_message(canonical).unwrap(), message);
    }
}

#[test]
fn every_mouse_button_round_trips() {
    for button in [
        MouseButton::Unknown,
        MouseButton::Left,
        MouseButton::Middle,
        MouseButton::Right,
        MouseButton::Four,
        MouseButton::Five,
        MouseButton::Six,
        MouseButton::Seven,
        MouseButton::Eight,
        MouseButton::Nine,
        MouseButton::Ten,
        MouseButton::Eleven,
    ] {
        let message = ClientMessage::Mouse(MouseEvent {
            action: MouseAction::Press,
            button: Some(button),
            modifiers: Modifiers::empty(),
            x: 1.0,
            y: 2.0,
        });
        assert_eq!(
            decode_client_message(&encode_client_message(&message).unwrap()).unwrap(),
            message
        );
    }

    let invalid = ClientMessage::Mouse(MouseEvent {
        action: MouseAction::Motion,
        button: None,
        modifiers: Modifiers::SHIFT_SIDE,
        x: 1.0,
        y: 2.0,
    });
    assert_eq!(
        encode_client_message(&invalid),
        Err(Error::InvalidValue { field: "modifiers" })
    );
}

#[test]
fn mouse_action_button_combinations_are_canonical() {
    let mouse = |action, button| {
        ClientMessage::Mouse(MouseEvent {
            action,
            button,
            modifiers: Modifiers::empty(),
            x: 1.0,
            y: 2.0,
        })
    };

    for action in [MouseAction::Press, MouseAction::Release] {
        assert_eq!(
            encode_client_message(&mouse(action, None)),
            Err(Error::InvalidValue {
                field: "mouse button"
            })
        );
    }

    let mut invalid = encode_client_message(&mouse(MouseAction::Motion, None)).unwrap();
    invalid[HEADER_BYTES] = mouse_action_tag(MouseAction::Press);
    assert_eq!(
        decode_client_message(&invalid),
        Err(Error::InvalidValue {
            field: "mouse button"
        })
    );

    for action in [MouseAction::Release, MouseAction::Motion] {
        assert_eq!(
            encode_client_message(&mouse(action, Some(MouseButton::Four))),
            Err(Error::InvalidValue {
                field: "mouse action"
            })
        );

        let mut invalid =
            encode_client_message(&mouse(MouseAction::Press, Some(MouseButton::Four))).unwrap();
        invalid[HEADER_BYTES] = mouse_action_tag(action);
        assert_eq!(
            decode_client_message(&invalid),
            Err(Error::InvalidValue {
                field: "mouse action"
            })
        );
    }
}

#[test]
fn framing_is_incremental_strict_and_bounded() {
    let encoded = encode_client_message(&ClientMessage::Hello).unwrap();
    for end in 0..HEADER_BYTES {
        assert_eq!(client_message_len(&encoded[..end]).unwrap(), None);
    }
    for end in 0..encoded.len() {
        assert_eq!(
            decode_client_message(&encoded[..end]),
            Err(Error::Truncated)
        );
    }

    let mut corrupt = encoded.clone();
    corrupt[4..6].copy_from_slice(&12_u16.to_le_bytes());
    assert_eq!(
        client_message_len(&corrupt),
        Err(Error::UnsupportedVersion { version: 12 })
    );
    corrupt = encoded.clone();
    corrupt[0] ^= 1;
    assert_eq!(client_message_len(&corrupt), Err(Error::InvalidMagic));
    corrupt = encoded.clone();
    corrupt[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
    assert_eq!(
        client_message_len(&corrupt),
        Err(Error::UnsupportedVersion {
            version: VERSION + 1,
        })
    );
    corrupt = encoded.clone();
    corrupt[7] = 1;
    assert_eq!(
        client_message_len(&corrupt),
        Err(Error::InvalidFlags { value: 1 })
    );
    let mut trailing = encoded;
    trailing.extend([0, 0]);
    assert_eq!(
        decode_client_message(&trailing),
        Err(Error::TrailingBytes { count: 2 })
    );

    let mut selection =
        encode_client_message(&ClientMessage::Selection(SelectionAction::Copy)).unwrap();
    selection[8..12].copy_from_slice(&3_u32.to_le_bytes());
    selection.extend([0, 0]);
    assert_eq!(
        decode_client_message(&selection),
        Err(Error::TrailingBytes { count: 2 })
    );
}

#[test]
fn declared_payloads_are_validated_from_the_header() {
    assert_eq!(
        client_message_len(&header(u8::MAX, 0)),
        Err(Error::InvalidTag {
            field: "client message",
            value: u8::MAX,
        })
    );
    assert_eq!(
        client_message_len(&header(CLIENT_PASTE, MAX_PASTE_BYTES + 1)),
        Err(Error::PayloadTooLarge {
            size: MAX_PASTE_BYTES + 1,
            maximum: MAX_PASTE_BYTES,
        })
    );
    assert_eq!(
        client_message_len(&header(CLIENT_HELLO, 1)),
        Err(Error::PayloadTooLarge {
            size: 1,
            maximum: 0,
        })
    );
    assert_eq!(
        client_message_len(&header(SERVER_BUSY, 0)),
        Err(Error::InvalidTag {
            field: "client message",
            value: SERVER_BUSY,
        })
    );
    assert_eq!(
        server_message_len(&header(CLIENT_HELLO, 0)),
        Err(Error::InvalidTag {
            field: "server message",
            value: CLIENT_HELLO,
        })
    );
    assert_eq!(
        server_message_len(&header(SERVER_FAILURE, MAX_FAILURE_BYTES + 6)),
        Err(Error::PayloadTooLarge {
            size: MAX_FAILURE_BYTES + 6,
            maximum: MAX_FAILURE_BYTES + 5,
        })
    );
    let mut minimum_frame = frame();
    minimum_frame.title.clear();
    minimum_frame.working_directory.clear();
    minimum_frame.rows[0].cells[0].text.clear();
    minimum_frame.rows[0].cells[0].hyperlink.clear();
    let message = ServerMessage::Frame(Box::new(minimum_frame));
    let encoded = encode_server_message(&message).unwrap();
    assert_eq!(encoded.len(), HEADER_BYTES + MIN_FRAME_BYTES);
    assert_eq!(decode_server_message(&encoded), Ok(message));

    assert_eq!(
        server_message_len(&header(SERVER_FRAME, MIN_FRAME_BYTES - 1)),
        Err(Error::InvalidValue {
            field: "message payload length",
        })
    );
    assert_eq!(
        server_message_len(&header(SERVER_FRAME, MAX_FRAME_BYTES + 1)),
        Err(Error::PayloadTooLarge {
            size: MAX_FRAME_BYTES + 1,
            maximum: MAX_FRAME_BYTES,
        })
    );
    assert_eq!(
        server_message_len(&header(SERVER_SCROLL_VIEWPORT, MAX_PAYLOAD_BYTES + 1)),
        Err(Error::PayloadTooLarge {
            size: MAX_PAYLOAD_BYTES + 1,
            maximum: MAX_PAYLOAD_BYTES,
        })
    );
    assert_eq!(
        server_message_len(&header(
            SERVER_RESOURCE_CHUNK,
            12 + RESOURCE_CHUNK_BYTES as usize + 1
        )),
        Err(Error::PayloadTooLarge {
            size: 12 + RESOURCE_CHUNK_BYTES as usize + 1,
            maximum: 12 + RESOURCE_CHUNK_BYTES as usize,
        })
    );
    assert_eq!(
        server_message_len(&header(SERVER_RESOURCE_CHUNK, 12)),
        Err(Error::InvalidValue {
            field: "message payload length",
        })
    );
}

#[test]
fn resource_announcements_follow_from_format_and_size() {
    // Yazi's default largest preview is 9 chunks; the last carries the rest.
    let yazi = announce(PixelFormat::Rgba, 600, 900);
    assert_eq!(yazi.byte_length, 2_160_000);
    assert_eq!(yazi.chunk_count, 9);
    let exact = announce(PixelFormat::Rgba, 256, 256);
    assert_eq!(exact.byte_length, RESOURCE_CHUNK_BYTES);
    assert_eq!(exact.chunk_count, 1);
    assert_eq!(announce(PixelFormat::Rgb, 1, 1).chunk_count, 1);
    let widest = announce(PixelFormat::Rgba, MAX_RESOURCE_SIDE, 610);
    assert_eq!(widest.byte_length, 9_994_240);

    for (format, width, height) in [
        (PixelFormat::Rgb, 0, 1),
        (PixelFormat::Rgb, 1, 0),
        (PixelFormat::Rgb, MAX_RESOURCE_SIDE + 1, 1),
        (PixelFormat::Rgb, 1, MAX_RESOURCE_SIDE + 1),
        (PixelFormat::Rgba, MAX_RESOURCE_SIDE, 611),
        (PixelFormat::Rgb, MAX_RESOURCE_SIDE, MAX_RESOURCE_SIDE),
    ] {
        assert_eq!(ResourceAnnounce::new(1, 1, format, width, height), None);
    }

    let error = Error::InvalidValue {
        field: "resource announcement",
    };
    let unchecked = |announce: ResourceAnnounce| {
        let mut payload = Vec::new();
        payload.extend_from_slice(&announce.resource.to_le_bytes());
        payload.extend_from_slice(&announce.generation.to_le_bytes());
        payload.push(u8::from(announce.format == PixelFormat::Rgba));
        for value in [
            announce.width,
            announce.height,
            announce.byte_length,
            announce.chunk_count,
        ] {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        let mut message = header(SERVER_RESOURCE_ANNOUNCE, payload.len()).to_vec();
        message.extend_from_slice(&payload);
        message
    };
    assert_eq!(
        decode_server_message(&unchecked(yazi)),
        Ok(ServerMessage::ResourceAnnounce(yazi))
    );
    for invalid in [
        ResourceAnnounce {
            byte_length: yazi.byte_length - 1,
            ..yazi
        },
        ResourceAnnounce {
            chunk_count: 10,
            ..yazi
        },
        ResourceAnnounce {
            format: PixelFormat::Rgb,
            ..yazi
        },
        ResourceAnnounce {
            width: 0,
            byte_length: 0,
            chunk_count: 0,
            ..yazi
        },
        ResourceAnnounce {
            width: MAX_RESOURCE_SIDE + 1,
            height: 1,
            byte_length: (MAX_RESOURCE_SIDE + 1) * 4,
            chunk_count: 1,
            ..yazi
        },
        ResourceAnnounce {
            width: MAX_RESOURCE_SIDE,
            height: 611,
            byte_length: MAX_RESOURCE_SIDE * 611 * 4,
            chunk_count: 39,
            ..yazi
        },
    ] {
        assert_eq!(
            encode_server_message(&ServerMessage::ResourceAnnounce(invalid)).unwrap_err(),
            error
        );
        assert_eq!(
            decode_server_message(&unchecked(invalid)).unwrap_err(),
            error
        );
    }
    let mut format = unchecked(yazi);
    format[HEADER_BYTES + 16] = 2;
    assert_eq!(
        decode_server_message(&format),
        Err(Error::InvalidTag {
            field: "pixel format",
            value: 2,
        })
    );

    let empty = ServerMessage::ResourceChunk(ResourceChunk {
        resource: 1,
        index: 0,
        bytes: Vec::new(),
    });
    assert_eq!(
        encode_server_message(&empty),
        Err(Error::InvalidValue {
            field: "resource chunk length",
        })
    );
    let oversized = ServerMessage::ResourceChunk(ResourceChunk {
        resource: 1,
        index: 0,
        bytes: vec![0; RESOURCE_CHUNK_BYTES as usize + 1],
    });
    assert!(matches!(
        encode_server_message(&oversized),
        Err(Error::PayloadTooLarge { .. })
    ));

    let retire = encode_server_message(&ServerMessage::ResourceRetire { resource: 1 }).unwrap();
    for length in 0..retire.len() {
        assert!(decode_server_message(&retire[..length]).is_err());
    }
    let mut trailing = retire.clone();
    trailing.push(0);
    assert!(decode_server_message(&trailing).is_err());
}

#[test]
fn the_largest_scroll_outcome_fills_the_payload_bound() {
    let mut cell_frame = frame();
    cell_frame.rows[0].cells[0].text.clear();
    cell_frame.rows[0].cells[0].hyperlink.clear();
    let fixed = cell_frame.encode().unwrap().len();
    cell_frame.rows[0].cells[0].text = "x".repeat(FRAME_BUDGET_BYTES - fixed);
    let entry = Placement {
        resource: 1,
        layer: ImageLayer::BelowText,
        z: -1,
        col: 0,
        row: 0,
        grid_cols: 1,
        grid_rows: 1,
        offset_x: 0,
        offset_y: 0,
        width: 8,
        height: 16,
        source: SourceRect {
            x: 0,
            y: 0,
            width: 8,
            height: 16,
        },
        state: PlacementState::Pending,
    };
    let largest = Frame {
        graphics: Some(Graphics {
            cell_width: 8,
            cell_height: 16,
            placements_omitted: true,
            placements: vec![entry; MAX_PLACEMENTS],
        }),
        ..cell_frame
    };
    assert_eq!(largest.encode().unwrap().len(), MAX_FRAME_BYTES);

    let mut row = frame().rows.remove(0);
    row.cells[0].text.clear();
    row.cells[0].hyperlink.clear();
    let row_fixed = crate::encode_canonical_row(&row, 1).unwrap().len();
    row.cells[0].text = "x".repeat(FRAME_BUDGET_BYTES - row_fixed);
    let message = ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
        requested_rows: -1,
        applied_rows: -1,
        frame: Box::new(largest),
        next: PreviewOutcome::Viewport {
            cols: 1,
            edge_reached: false,
            rows: vec![row],
        },
    });
    let encoded = encode_server_message(&message).unwrap();
    assert_eq!(encoded.len(), HEADER_BYTES + MAX_PAYLOAD_BYTES);
    assert_eq!(decode_server_message(&encoded).unwrap(), message);
}

#[test]
fn semantic_values_reject_invalid_states() {
    assert!(PhysicalKey::from_raw(PhysicalKey::MAX_RAW).is_some());
    assert!(PhysicalKey::from_raw(PhysicalKey::MAX_RAW + 1).is_none());
    assert!(Modifiers::from_bits(Modifiers::MASK).is_some());
    assert!(Modifiers::from_bits(Modifiers::MASK + 1).is_none());
    assert!(Modifiers::from_bits(Modifiers::SHIFT_SIDE.bits()).is_none());

    let oversized = ClientMessage::Paste(vec![0; MAX_PASTE_BYTES + 1]);
    assert_eq!(
        encode_client_message(&oversized),
        Err(Error::PayloadTooLarge {
            size: MAX_PASTE_BYTES + 1,
            maximum: MAX_PASTE_BYTES,
        })
    );

    let oversized = ServerMessage::CopiedText {
        location: ClipboardLocation::Standard,
        text: "x".repeat(MAX_COPY_BYTES + 1),
    };
    assert_eq!(
        encode_server_message(&oversized),
        Err(Error::PayloadTooLarge {
            size: MAX_COPY_BYTES + 1,
            maximum: MAX_COPY_BYTES,
        })
    );

    let oversized = ServerMessage::Metadata(Metadata {
        revision: 1,
        title: "x".repeat(MAX_METADATA_BYTES),
        working_directory: String::new(),
    });
    assert!(matches!(
        encode_server_message(&oversized),
        Err(Error::PayloadTooLarge {
            maximum: MAX_METADATA_BYTES,
            ..
        })
    ));

    for invalid in [
        ServerMessage::ClipboardWrite {
            location: ClipboardLocation::Standard,
            text: String::new(),
        },
        ServerMessage::ClipboardWrite {
            location: ClipboardLocation::Selection,
            text: "contains\0nul".into(),
        },
    ] {
        assert_eq!(
            encode_server_message(&invalid),
            Err(Error::InvalidValue {
                field: "clipboard text",
            })
        );
    }

    let oversized = ServerMessage::ClipboardWrite {
        location: ClipboardLocation::Primary,
        text: "x".repeat(MAX_COPY_BYTES + 1),
    };
    assert_eq!(
        encode_server_message(&oversized),
        Err(Error::PayloadTooLarge {
            size: MAX_COPY_BYTES + 1,
            maximum: MAX_COPY_BYTES,
        })
    );

    let invalid = ClientMessage::Key(KeyEvent {
        action: KeyAction::Press,
        key: PhysicalKey::A,
        modifiers: Modifiers::empty(),
        consumed_modifiers: Modifiers::CTRL,
        composing: false,
        text: Some("a".into()),
        unshifted_codepoint: Some('a'),
    });
    assert_eq!(
        encode_client_message(&invalid),
        Err(Error::ConsumedModifiersNotActive)
    );

    let invalid = ClientMessage::Key(KeyEvent {
        action: KeyAction::Press,
        key: PhysicalKey::A,
        modifiers: Modifiers::SHIFT_SIDE,
        consumed_modifiers: Modifiers::empty(),
        composing: false,
        text: Some("A".into()),
        unshifted_codepoint: Some('a'),
    });
    assert_eq!(
        encode_client_message(&invalid),
        Err(Error::InvalidValue { field: "modifiers" })
    );

    for text in ["\u{1b}", "\u{7f}", "\u{f700}"] {
        let invalid = ClientMessage::Key(KeyEvent {
            action: KeyAction::Press,
            key: PhysicalKey::UNIDENTIFIED,
            modifiers: Modifiers::empty(),
            consumed_modifiers: Modifiers::empty(),
            composing: false,
            text: Some(text.into()),
            unshifted_codepoint: None,
        });
        assert_eq!(
            encode_client_message(&invalid),
            Err(Error::InvalidValue { field: "key text" })
        );
    }

    let invalid = ClientMessage::Mouse(MouseEvent {
        action: MouseAction::Motion,
        button: None,
        modifiers: Modifiers::empty(),
        x: f32::NAN,
        y: 0.0,
    });
    assert_eq!(
        encode_client_message(&invalid),
        Err(Error::InvalidCoordinates)
    );

    let mut mouse = MouseEvent {
        action: MouseAction::Motion,
        button: None,
        modifiers: Modifiers::empty(),
        x: f32::from(u16::MAX),
        y: f32::from(u16::MAX),
    };
    assert!(encode_client_message(&ClientMessage::Mouse(mouse)).is_ok());
    mouse.x += 1.0;
    assert_eq!(
        encode_client_message(&ClientMessage::Mouse(mouse)),
        Err(Error::InvalidCoordinates)
    );
}

#[test]
fn resize_checks_each_axis_and_accepts_exact_fits() {
    let size = SurfaceSize {
        cols: 1,
        rows: 1,
        screen_width: 4,
        screen_height: 4,
        cell_width: 2,
        cell_height: 2,
        padding_top: 1,
        padding_bottom: 1,
        padding_left: 1,
        padding_right: 1,
    };
    let max = u32::from(u16::MAX);
    let largest = SurfaceSize {
        cols: 1000,
        rows: 100,
        screen_width: max,
        screen_height: max,
        ..size
    };
    for valid in [size, largest] {
        let message = ClientMessage::Resize(valid);
        let bytes = encode_client_message(&message).unwrap();
        assert_eq!(decode_client_message(&bytes), Ok(message));
    }

    let mutators: [fn(&mut SurfaceSize); 8] = [
        |row| row.cols = 0,
        |row| row.rows = 0,
        |row| row.screen_width = 65_536,
        |row| row.screen_height = 65_536,
        |row| row.cell_width = 0,
        |row| row.cell_height = 0,
        |row| row.screen_width -= 1,
        |row| row.screen_height -= 1,
    ];
    for mutate in mutators {
        let mut row = size;
        mutate(&mut row);
        assert_eq!(
            encode_client_message(&ClientMessage::Resize(row)),
            Err(Error::InvalidSurfaceSize),
            "{row:?}"
        );
    }
    let too_many_cells = SurfaceSize {
        cols: 11,
        rows: 9091,
        ..largest
    };
    assert_eq!(
        encode_client_message(&ClientMessage::Resize(too_many_cells)),
        Err(Error::InvalidSurfaceSize)
    );

    let mut bytes = encode_client_message(&ClientMessage::Resize(size)).unwrap();
    bytes[HEADER_BYTES..HEADER_BYTES + 2].fill(0);
    assert_eq!(
        decode_client_message(&bytes),
        Err(Error::InvalidSurfaceSize)
    );
}

#[test]
fn malformed_typed_payloads_are_rejected() {
    let key = ClientMessage::Key(KeyEvent {
        action: KeyAction::Press,
        key: PhysicalKey::A,
        modifiers: Modifiers::SHIFT,
        consumed_modifiers: Modifiers::empty(),
        composing: false,
        text: Some("a".into()),
        unshifted_codepoint: Some('a'),
    });
    let encoded = encode_client_message(&key).unwrap();

    let mut corrupt = encoded.clone();
    corrupt[6] = u8::MAX;
    assert!(matches!(
        decode_client_message(&corrupt),
        Err(Error::InvalidTag {
            field: "client message",
            ..
        })
    ));

    let mut corrupt = encoded.clone();
    corrupt[15..17].copy_from_slice(&(Modifiers::MASK + 1).to_le_bytes());
    assert_eq!(
        decode_client_message(&corrupt),
        Err(Error::InvalidValue { field: "modifiers" })
    );

    let mut corrupt = encoded.clone();
    corrupt[24] = b'\x1b';
    assert_eq!(
        decode_client_message(&corrupt),
        Err(Error::InvalidValue { field: "key text" })
    );

    let mut corrupt = encoded.clone();
    corrupt[24] = 0xff;
    assert_eq!(
        decode_client_message(&corrupt),
        Err(Error::InvalidUtf8 { field: "key text" })
    );

    let mut corrupt = encoded;
    corrupt[25..29].copy_from_slice(&0xd800_u32.to_le_bytes());
    assert_eq!(
        decode_client_message(&corrupt),
        Err(Error::InvalidValue {
            field: "unshifted codepoint"
        })
    );

    let server = encode_server_message(&ServerMessage::Busy).unwrap();
    assert!(matches!(
        decode_client_message(&server),
        Err(Error::InvalidTag {
            field: "client message",
            ..
        })
    ));

    let mut selection = encode_client_message(&ClientMessage::Selection(SelectionAction::Begin {
        frame_revision: 1,
        position: SelectionPosition { x: 0.0, y: 0.0 },
        time_ns: 0,
        modifiers: Modifiers::empty(),
    }))
    .unwrap();
    selection[HEADER_BYTES] = u8::MAX;
    assert_eq!(
        decode_client_message(&selection),
        Err(Error::InvalidTag {
            field: "selection action",
            value: u8::MAX,
        })
    );

    let invalid_selection = ClientMessage::Selection(SelectionAction::Update {
        position: SelectionPosition {
            x: f32::NAN,
            y: 0.0,
        },
        modifiers: Modifiers::empty(),
    });
    assert_eq!(
        encode_client_message(&invalid_selection),
        Err(Error::InvalidCoordinates)
    );

    let mut tick = encode_client_message(&ClientMessage::Selection(SelectionAction::Autoscroll {
        direction: VerticalDirection::Down,
        position: SelectionPosition { x: 10.0, y: 40.0 },
    }))
    .unwrap();
    assert_eq!(tick.len(), HEADER_BYTES + 10);
    assert_eq!(&tick[HEADER_BYTES..HEADER_BYTES + 2], &[5, 1]);
    tick[HEADER_BYTES + 1] = 2;
    assert_eq!(
        decode_client_message(&tick),
        Err(Error::InvalidTag {
            field: "vertical direction",
            value: 2,
        })
    );

    assert_eq!(
        encode_client_message(&ClientMessage::Selection(SelectionAction::Autoscroll {
            direction: VerticalDirection::Up,
            position: SelectionPosition {
                x: f32::NAN,
                y: 0.0,
            },
        })),
        Err(Error::InvalidCoordinates)
    );

    let mut invalid_selection =
        encode_client_message(&ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: 1,
            position: SelectionPosition { x: 0.0, y: 0.0 },
            time_ns: 0,
            modifiers: Modifiers::empty(),
        }))
        .unwrap();
    invalid_selection[HEADER_BYTES + 19..HEADER_BYTES + 23]
        .copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
    assert_eq!(
        decode_client_message(&invalid_selection),
        Err(Error::InvalidCoordinates)
    );

    let mut invalid_modifiers =
        encode_client_message(&ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: 1,
            position: SelectionPosition { x: 0.0, y: 0.0 },
            time_ns: 0,
            modifiers: Modifiers::empty(),
        }))
        .unwrap();
    invalid_modifiers[HEADER_BYTES + 17..HEADER_BYTES + 19]
        .copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(
        decode_client_message(&invalid_modifiers),
        Err(Error::InvalidValue { field: "modifiers" })
    );

    let mut copied = encode_server_message(&ServerMessage::CopiedText {
        location: ClipboardLocation::Selection,
        text: "text".into(),
    })
    .unwrap();
    let mut invalid_copied_location = copied.clone();
    invalid_copied_location[HEADER_BYTES] = u8::MAX;
    assert_eq!(
        decode_server_message(&invalid_copied_location),
        Err(Error::InvalidTag {
            field: "clipboard location",
            value: u8::MAX,
        })
    );
    copied[HEADER_BYTES + 1] = 0xff;
    assert_eq!(
        decode_server_message(&copied),
        Err(Error::InvalidUtf8 {
            field: "copied text"
        })
    );

    let mut metadata = encode_server_message(&ServerMessage::Metadata(Metadata {
        revision: 1,
        title: "text".into(),
        working_directory: "file:///tmp".into(),
    }))
    .unwrap();
    metadata[HEADER_BYTES + 12] = 0xff;
    assert_eq!(
        decode_server_message(&metadata),
        Err(Error::InvalidUtf8 {
            field: "metadata title",
        })
    );

    let clipboard = ServerMessage::ClipboardWrite {
        location: ClipboardLocation::Standard,
        text: "text".into(),
    };
    let mut invalid = encode_server_message(&clipboard).unwrap();
    invalid[HEADER_BYTES] = u8::MAX;
    assert_eq!(
        decode_server_message(&invalid),
        Err(Error::InvalidTag {
            field: "clipboard location",
            value: u8::MAX,
        })
    );

    let mut invalid = encode_server_message(&clipboard).unwrap();
    invalid[HEADER_BYTES + 1] = 0xff;
    assert_eq!(
        decode_server_message(&invalid),
        Err(Error::InvalidUtf8 {
            field: "clipboard text",
        })
    );

    assert_eq!(
        server_message_len(&header(SERVER_COPIED_TEXT, MAX_COPY_BYTES + 2)),
        Err(Error::PayloadTooLarge {
            size: MAX_COPY_BYTES + 2,
            maximum: MAX_COPY_BYTES + 1,
        })
    );
    assert_eq!(
        server_message_len(&header(SERVER_CLIPBOARD_WRITE, MAX_COPY_BYTES + 2)),
        Err(Error::PayloadTooLarge {
            size: MAX_COPY_BYTES + 2,
            maximum: MAX_COPY_BYTES + 1,
        })
    );
}

#[test]
fn vertical_preview_and_wheel_outcomes_are_canonical() {
    let request = ClientMessage::PreviewVertical {
        frame_revision: 7,
        direction: VerticalDirection::Up,
    };
    assert_eq!(
        decode_client_message(&encode_client_message(&request).unwrap()).unwrap(),
        request
    );
    let mut invalid_direction = encode_client_message(&request).unwrap();
    invalid_direction[HEADER_BYTES + 8] = u8::MAX;
    assert_eq!(
        decode_client_message(&invalid_direction),
        Err(Error::InvalidTag {
            field: "vertical direction",
            value: u8::MAX,
        })
    );

    let row = frame().rows.remove(0);
    let mut older = row.clone();
    older.cells[0].text = "older".into();
    for message in [
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Up,
            outcome: PreviewOutcome::TerminalRouted,
        }),
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Down,
            outcome: PreviewOutcome::Viewport {
                cols: 1,
                edge_reached: false,
                rows: vec![row.clone(), older.clone()],
            },
        }),
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Down,
            outcome: PreviewOutcome::Viewport {
                cols: 1,
                edge_reached: true,
                rows: Vec::new(),
            },
        }),
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Up,
            outcome: PreviewOutcome::Viewport {
                cols: 1,
                edge_reached: true,
                rows: vec![older.clone()],
            },
        }),
        ServerMessage::WheelOutcome(WheelOutcome::TerminalRouted),
        ServerMessage::WheelOutcome(WheelOutcome::Viewport {
            applied_rows: -1,
            frame: Box::new(frame()),
        }),
        ServerMessage::WheelOutcome(WheelOutcome::Viewport {
            applied_rows: 0,
            frame: Box::new(frame()),
        }),
        ServerMessage::WheelOutcome(WheelOutcome::Viewport {
            applied_rows: 1,
            frame: Box::new(frame()),
        }),
    ] {
        let encoded = encode_server_message(&message).unwrap();
        assert_eq!(server_message_len(&encoded).unwrap(), Some(encoded.len()));
        assert_eq!(decode_server_message(&encoded).unwrap(), message);
    }

    for invalid in [
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Up,
            outcome: PreviewOutcome::Viewport {
                cols: 1,
                edge_reached: false,
                rows: Vec::new(),
            },
        }),
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Up,
            outcome: PreviewOutcome::Viewport {
                cols: 0,
                edge_reached: true,
                rows: Vec::new(),
            },
        }),
        ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Up,
            outcome: PreviewOutcome::Viewport {
                cols: 2,
                edge_reached: false,
                rows: vec![row],
            },
        }),
        ServerMessage::WheelOutcome(WheelOutcome::Viewport {
            applied_rows: 2,
            frame: Box::new(frame()),
        }),
    ] {
        assert!(encode_server_message(&invalid).is_err());
    }

    let mut oversized = frame().rows.remove(0);
    oversized.cells[0].text = "x".repeat(FRAME_BUDGET_BYTES);
    assert!(matches!(
        encode_server_message(&ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 7,
            direction: VerticalDirection::Up,
            outcome: PreviewOutcome::Viewport {
                cols: 1,
                edge_reached: false,
                rows: vec![oversized],
            },
        })),
        Err(Error::Frame(crate::Error::FrameTooLarge { .. }))
    ));
    let mut maximum_row = frame().rows.remove(0);
    let remaining =
        FRAME_BUDGET_BYTES - crate::encode_canonical_row(&maximum_row, 1).unwrap().len();
    maximum_row.cells[0].text.push_str(&"x".repeat(remaining));
    let maximum = encode_server_message(&ServerMessage::VerticalPreview(VerticalPreview {
        frame_revision: 7,
        direction: VerticalDirection::Up,
        outcome: PreviewOutcome::Viewport {
            cols: 1,
            edge_reached: false,
            rows: vec![maximum_row],
        },
    }))
    .unwrap();
    assert_eq!(maximum.len(), HEADER_BYTES + FRAME_BUDGET_BYTES + 15);

    let preview = ServerMessage::VerticalPreview(VerticalPreview {
        frame_revision: 7,
        direction: VerticalDirection::Down,
        outcome: PreviewOutcome::Viewport {
            cols: 1,
            edge_reached: false,
            rows: vec![frame().rows.remove(0)],
        },
    });
    let encoded = encode_server_message(&preview).unwrap();
    let mut inconsistent = encoded.clone();
    inconsistent[HEADER_BYTES + 10..HEADER_BYTES + 12].copy_from_slice(&2_u16.to_le_bytes());
    assert!(matches!(
        decode_server_message(&inconsistent),
        Err(Error::Frame(crate::Error::Truncated))
    ));
    let mut invalid_edge = encoded.clone();
    invalid_edge[HEADER_BYTES + 12] = 2;
    assert_eq!(
        decode_server_message(&invalid_edge),
        Err(Error::InvalidTag {
            field: "preview edge",
            value: 2,
        })
    );
    let mut invalid_count = encoded.clone();
    invalid_count[HEADER_BYTES + 13..HEADER_BYTES + 15].copy_from_slice(&2_u16.to_le_bytes());
    assert!(matches!(
        decode_server_message(&invalid_count),
        Err(Error::Frame(crate::Error::Truncated))
    ));
    let mut invalid_cells = encoded.clone();
    invalid_cells[HEADER_BYTES + 10..HEADER_BYTES + 12].copy_from_slice(&u16::MAX.to_le_bytes());
    invalid_cells[HEADER_BYTES + 13..HEADER_BYTES + 15].copy_from_slice(&2_u16.to_le_bytes());
    assert_eq!(
        decode_server_message(&invalid_cells),
        Err(Error::InvalidValue {
            field: "preview cell count",
        })
    );
    let mut trailing = encoded.clone();
    trailing.push(0);
    assert_eq!(
        decode_server_message(&trailing),
        Err(Error::TrailingBytes { count: 1 })
    );
    assert_eq!(
        decode_server_message(&encoded[..encoded.len() - 1]),
        Err(Error::Truncated)
    );
}

#[test]
fn vertical_scroll_batches_are_bounded_and_canonical() {
    for rows in [-MAX_SCROLL_ROWS, -1, 1, MAX_SCROLL_ROWS] {
        let request = ClientMessage::ScrollVertical {
            frame_revision: 7,
            rows,
        };
        let encoded = encode_client_message(&request).unwrap();
        let canonical: &[u8] = if rows == -MAX_SCROLL_ROWS {
            include_bytes!("../../testdata/orbs-v16-scroll.bin")
        } else {
            &encoded
        };
        assert_eq!(encoded, canonical);
        assert_eq!(decode_client_message(canonical).unwrap(), request);
    }
    for rows in [0, -MAX_SCROLL_ROWS - 1, MAX_SCROLL_ROWS + 1] {
        assert!(
            encode_client_message(&ClientMessage::ScrollVertical {
                frame_revision: 7,
                rows,
            })
            .is_err()
        );
    }

    let terminal_owned = ServerMessage::ScrollOutcome(ScrollOutcome::TerminalOwned {
        requested_rows: -MAX_SCROLL_ROWS,
    });
    let viewport = ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
        requested_rows: -MAX_SCROLL_ROWS,
        applied_rows: -3,
        frame: Box::new(frame()),
        next: PreviewOutcome::Viewport {
            cols: 1,
            edge_reached: false,
            rows: vec![frame().rows.remove(0)],
        },
    });
    for message in [terminal_owned, viewport.clone()] {
        let encoded = encode_server_message(&message).unwrap();
        assert_eq!(server_message_len(&encoded).unwrap(), Some(encoded.len()));
        assert_eq!(decode_server_message(&encoded).unwrap(), message);
    }
    let mut invalid = encode_server_message(&viewport).unwrap();
    invalid[HEADER_BYTES + 2..HEADER_BYTES + 4].copy_from_slice(&1_i16.to_le_bytes());
    assert_eq!(
        decode_server_message(&invalid),
        Err(Error::InvalidValue {
            field: "applied scroll rows",
        })
    );

    for (requested_rows, applied_rows) in [(0, 0), (2, 3), (2, -1), (-2, 1)] {
        assert!(
            encode_server_message(&ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
                requested_rows,
                applied_rows,
                frame: Box::new(frame()),
                next: PreviewOutcome::Viewport {
                    cols: 1,
                    edge_reached: true,
                    rows: Vec::new(),
                },
            }))
            .is_err()
        );
    }
    assert!(
        encode_server_message(&ServerMessage::ScrollOutcome(
            ScrollOutcome::TerminalOwned { requested_rows: 0 }
        ))
        .is_err()
    );
    assert!(
        encode_server_message(&ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
            requested_rows: 1,
            applied_rows: 1,
            frame: Box::new(frame()),
            next: PreviewOutcome::TerminalRouted,
        }))
        .is_err()
    );

    let request = ClientMessage::ScrollVertical {
        frame_revision: 7,
        rows: 1,
    };
    let mut invalid_request = encode_client_message(&request).unwrap();
    invalid_request[HEADER_BYTES + 8..HEADER_BYTES + 10]
        .copy_from_slice(&(MAX_SCROLL_ROWS + 1).to_le_bytes());
    assert_eq!(
        decode_client_message(&invalid_request),
        Err(Error::InvalidValue {
            field: "vertical scroll rows",
        })
    );
}

#[test]
fn return_to_live_has_zero_payload() {
    assert_eq!(
        encode_client_message(&ClientMessage::ReturnToLive)
            .unwrap()
            .len(),
        HEADER_BYTES
    );
}

#[test]
fn default_socket_directory_ignores_empty_and_relative_runtime_dir() {
    for (runtime_dir, expected) in [
        (None, "/tmp/eon-orbit-1000"),
        (Some(""), "/tmp/eon-orbit-1000"),
        (Some("relative"), "/tmp/eon-orbit-1000"),
        (Some("/run/user/1000"), "/run/user/1000/eon-orbit"),
    ] {
        let directory = default_socket_directory(runtime_dir.map(Into::into), || {
            assert!(
                !expected.starts_with("/run"),
                "an absolute value needs no UID"
            );
            Ok::<_, ()>(1000)
        });
        assert_eq!(directory, Ok(expected.into()), "{runtime_dir:?}");
    }
}
