use super::*;
use crate::application::tests::{native::frame, terminal_test_key};
use crate::rune_candidate::offscreen_frame;

fn install(rt: &mut rune::Runtime<Host>, format: wgpu::TextureFormat) -> FrameTarget {
    let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
    let mut ui = rune::render::Renderer::new(&device, format);
    ui.set_srgb_blend(false);
    let target = rune::render::Offscreen::with_format(&device, 320, 240, format);
    drop(crate::rune_candidate::offscreen_frame(
        (&device, &queue),
        &mut ui,
        rt,
        ((320, 240), &target),
        (0.0, false),
        |frame| {
            Host::renderer_ready(frame).unwrap();
            assert_eq!(frame.rt.state.identity, Some((frame.device_key(), format)));
        },
    ));
    rt.state.identity.unwrap()
}

fn attach(host: &mut Host) {
    let model = &mut host.app.terminal.model;
    model.apply(ServerMessage::Attached).unwrap();
    let TransportEvent::Server(frame) = frame(1, orbit_protocol::Screen::Primary) else {
        unreachable!();
    };
    model.apply(frame).unwrap();
}

fn receipt(host: &Host) -> Receipt {
    let terminal = host.app.terminal.model.is_attached();
    let layout = host.rune_window().unwrap().layout.borrow();
    Receipt {
        identity: host.app.presentation.candidate(terminal.then_some(1)),
        target: host.identity,
        attachments: host.attachments(&layout),
        drawn: u8::from(terminal) << SELECTED,
        headings: 0,
    }
}

#[derive(Clone, Copy, Debug)]
enum Event {
    Loss,
    OldDraw,
    ReplacementDraw,
    FirstAttachFrame,
    CurrentDraw,
    Input,
    Eof,
}

use Event::*;

fn check_word(
    host: &mut Host,
    targets: [FrameTarget; 2],
    images: bool,
    word: &[Event],
) -> mpsc::Receiver<ClientMessage> {
    host.control.exiting.store(false, Ordering::Release);
    host.frames.discard();
    host.identity = Some(targets[0]);
    host.app.presentation = PresentationState::default();
    host.app.input = InputState::default();
    host.app.render_notice = None;
    host.app.terminal.model = SessionModel::new();
    host.rune_window()
        .unwrap()
        .recovery
        .set(RuneRecovery::Ready);
    let restore = |host: &Host| {
        let state = host.app.window.as_ref().unwrap();
        state.renderer.restore_hosted_device_for_test();
    };
    restore(host);
    let mut sent = Transport::capture_next();
    host.app.start_orbit("unused-orbit.sock".into());
    attach(host);
    if images {
        let image = session::ResourceAnnounce::new(1, 1, session::PixelFormat::Rgb, 1, 1).unwrap();
        let model = &mut host.app.terminal.model;
        model.apply(ServerMessage::ResourceAnnounce(image)).unwrap();
    }
    assert_eq!(host.app.terminal.model.holds_images(), images);
    let old = receipt(host);
    let (mut chrome, mut attached, mut admitted, mut eof) = (false, !images, true, false);
    for &event in word {
        let draw = match (event, eof) {
            (OldDraw, _) if chrome && images => Some(Receipt {
                target: host.identity,
                identity: host.app.presentation.candidate(Some(1)),
                ..old
            }),
            (OldDraw, _) => Some(old),
            (Loss, false) => {
                host.window_event(WindowEvent::Focused(true));
                host.window_event(WindowEvent::Ime(Ime::Preedit("x".into(), None)));
                assert_eq!(host.app.input.preedit(), "x");
                host.withdraw_device();
                assert_eq!(host.app.status(), "Recovering GPU renderer");
                assert!(
                    host.app.input.preedit().is_empty(),
                    "GPU loss clears active IME composition"
                );
                admitted = false;
                None
            }
            (ReplacementDraw, false) if !admitted => {
                assert_eq!(host.app.status(), "Recovering GPU renderer");
                host.identity = Some(targets[1]);
                restore(host);
                chrome = true;
                admitted = attached;
                if images {
                    sent = Transport::capture_next();
                }
                Some(receipt(host))
            }
            (FirstAttachFrame, false) if chrome && images => {
                attach(host);
                assert_ne!(
                    host.app.terminal.model.image_attachment(),
                    Some(old.attachments[SELECTED as usize])
                );
                attached = true;
                None
            }
            (CurrentDraw, false) if chrome => {
                admitted = attached;
                Some(receipt(host))
            }
            (Eof, false) => {
                host.control.exit();
                eof = true;
                None
            }
            _ => None,
        };
        if let Some(draw) = draw {
            host.frames.staged.set(Some(draw));
            host.frames.report(FrameOutcome::Drawn, None);
        }
        let live = host.begin();
        if matches!(event, ReplacementDraw) && draw.is_some() {
            assert!(host.app.render_notice.is_none());
        }
        if live && images && chrome && matches!(event, ReplacementDraw | OldDraw) {
            let window = host.rune_window().unwrap();
            assert_eq!(window.drawn.get() & (1 << SELECTED), 0);
            if matches!(event, ReplacementDraw) {
                assert_eq!(window.recovery.get(), RuneRecovery::WaitingForTerminal);
            }
        }
        let expect_input = admitted && !eof;
        assert_eq!(
            live && host.app.terminal_text_allowed(),
            expect_input,
            "{word:?}"
        );
        if live && matches!(event, Input) {
            host.app.send(terminal_test_key(
                session::PhysicalKey::X,
                session::KeyAction::Press,
                Some("x"),
            ));
            host.native_event(
                &WindowEvent::Ime(Ime::Commit("界".into())),
                || Ok(()),
                &mut Tx::default(),
            );
        }
        let forwarded = sent
            .try_iter()
            .filter(|msg| matches!(msg, ClientMessage::Key(_) | ClientMessage::Paste(_)))
            .count();
        assert_eq!(
            forwarded,
            2 * usize::from(expect_input && matches!(event, Input)),
            "{word:?}"
        );
    }
    sent
}

#[test]
fn device_loss_during_first_window_setup_fails_without_panicking() {
    let mut host =
        super::tests::host_before_window(&["unused-orbit.sock"], "stdin-focus-v2", || {});
    let fonts = FontSetup::with_directories(&host.app.fonts, None).unwrap();
    let metrics = fonts.metrics(1.0);
    host.fonts = Some(fonts);
    host.app.dialog = Some(Rc::new(DialogScene::new(
        DialogKind::Shortcuts { locked: false },
        Vec::new(),
        PhysicalSize::new(320, 240),
        metrics,
        0.0,
        &CellText(metrics),
    )));
    host.app.next_dialog_age = Some(Instant::now());
    host.app.close_prompt = Some(ClosePrompt::new(PromptTarget::QuitWindow));
    let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
    let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
    let mut ui = rune::render::Renderer::new(&device, format);
    ui.set_srgb_blend(false);
    let size = (320, 240);
    let target = rune::render::Offscreen::with_format(&device, size.0, size.1, format);
    let mut rt = rune::Runtime::new(
        host,
        view,
        (size.0 as f32, size.1 as f32),
        rune::Env::new(true, 1.0),
    );
    rt.set_srgb_blend(false);
    let mut compositor = HostCompositor::new(&rt.state.frames);
    SYNTHETIC_DEVICE_LOSS.with(|pending| pending.set(true));
    offscreen_frame(
        (&device, &queue),
        &mut ui,
        &mut rt,
        (size, &target),
        (0.0, false),
        |frame| compositor.render(frame),
    );
    let failed = {
        let host = &rt.state;
        assert!(host.failed);
        assert!(
            host.failure
                .get()
                .is_some_and(|message| message.contains("GPU device was lost")),
            "{:?}",
            host.failure.get()
        );
        assert!(host.fonts.is_none() && host.app.window.is_none());
        assert!(
            host.app.dialog.is_none()
                && host.app.next_dialog_age.is_none()
                && host.app.close_prompt.is_none(),
            "a failed setup clears pending dialog state"
        );
        host.failure.get()
    };
    offscreen_frame(
        (&device, &queue),
        &mut ui,
        &mut rt,
        (size, &target),
        (0.0, false),
        |frame| compositor.render(frame),
    );
    let host = &rt.state;
    assert!(host.failed && host.fonts.is_none() && host.app.window.is_none());
    assert_eq!(host.failure.get(), failed);
}

#[test]
fn device_loss_during_replacement_setup_fails_without_panicking() {
    let mut host =
        super::tests::host_before_window(&["unused-orbit.sock"], "stdin-focus-v2", || {});
    let fonts = FontSetup::with_directories(&host.app.fonts, None).unwrap();
    let metrics = fonts.metrics(1.0);
    host.fonts = Some(fonts);
    let mut rt = rune::Runtime::new(host, view, (320.0, 240.0), rune::Env::new(true, 1.0));
    rt.set_srgb_blend(false);
    install(&mut rt, rune::render::OFFSCREEN_FORMAT_LINEAR);
    assert!(rt.state.fonts.is_none() && rt.state.app.window.is_some());
    rt.state.app.dialog = Some(Rc::new(DialogScene::new(
        DialogKind::Shortcuts { locked: false },
        Vec::new(),
        PhysicalSize::new(320, 240),
        metrics,
        0.0,
        &CellText(metrics),
    )));
    rt.state.app.next_dialog_age = Some(Instant::now());
    rt.state.app.close_prompt = Some(ClosePrompt::new(PromptTarget::QuitWindow));
    let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
    let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
    let mut ui = rune::render::Renderer::new(&device, format);
    ui.set_srgb_blend(false);
    let size = (320, 240);
    let target = rune::render::Offscreen::with_format(&device, size.0, size.1, format);
    let mut compositor = HostCompositor::new(&rt.state.frames);
    SYNTHETIC_DEVICE_LOSS.with(|pending| pending.set(true));
    offscreen_frame(
        (&device, &queue),
        &mut ui,
        &mut rt,
        (size, &target),
        (0.0, false),
        |frame| compositor.render(frame),
    );
    let failed = {
        let host = &rt.state;
        assert!(host.failed);
        assert!(
            host.failure
                .get()
                .is_some_and(|message| message.contains("GPU device was lost")),
            "{:?}",
            host.failure.get()
        );
        assert!(host.fonts.is_none() && host.app.window.is_none());
        assert!(
            host.app.dialog.is_none()
                && host.app.next_dialog_age.is_none()
                && host.app.close_prompt.is_none(),
            "a failed replacement setup clears pending dialog state"
        );
        host.failure.get()
    };
    offscreen_frame(
        (&device, &queue),
        &mut ui,
        &mut rt,
        (size, &target),
        (0.0, false),
        |frame| compositor.render(frame),
    );
    let host = &rt.state;
    assert!(host.failed && host.fonts.is_none() && host.app.window.is_none());
    assert_eq!(host.failure.get(), failed);
}

/// A window whose first renderer, on a `software` adapter or not, was rebuilt on a software one
/// (wgpu's noop adapter).
fn replaced(software: bool) -> (rune::Runtime<Host>, [FrameTarget; 2]) {
    let mut host =
        super::tests::host_before_window(&["unused-orbit.sock"], "stdin-focus-v2", || {});
    host.app.initial_scale_pending = true;
    host.fonts = Some(FontSetup::with_directories(&host.app.fonts, None).unwrap());
    let mut rt = rune::Runtime::new(host, view, (320.0, 240.0), rune::Env::new(true, 1.0));
    rt.set_srgb_blend(false);
    let first = install(&mut rt, wgpu::TextureFormat::Bgra8Unorm);
    rt.state.frames.timings.borrow_mut().started = true;
    let native = std::ptr::from_ref(rt.state.rune_window().unwrap());
    let applied = winit::dpi::PhysicalSize::new(359, 267);
    let scale = 1.250_000_01;
    let state = rt.state.app.window.as_mut().unwrap();
    state.renderer.resize(applied, scale);
    state.scale_factor = scale;
    state.renderer.software = software;
    let replacement = install(&mut rt, wgpu::TextureFormat::Rgba8UnormSrgb);
    assert_ne!(first.0, replacement.0);
    // The replacement adapter gets its own `start` record in the frame timing log.
    assert!(!rt.state.frames.timings.borrow().started);
    let state = rt.state.app.window.as_ref().unwrap();
    assert_eq!(state.renderer.size(), applied);
    assert_eq!(state.scale_factor, scale);
    assert_eq!(native, std::ptr::from_ref(rt.state.rune_window().unwrap()));
    rt.state.geometry = Some(Geometry {
        size: (320, 240),
        scale: 1.0,
        has_output: true,
    });
    let native = rt.state.rune_window().unwrap();
    native.bind(Layout::project(&state.renderer, 1.0, None, true, None));
    native.output.set(true);
    rt.state.app.window_focused = true;
    (rt, [first, replacement])
}

#[test]
fn each_drawn_renderer_records_its_adapter_and_a_discarded_one_does_not() {
    let records = || crate::application::tests::REPORTED.take().into_iter();
    let is_gpu = |line: &String| line.starts_with("venus: gpu adapter {");
    // The first renderer and its device-loss replacement record one line each.
    let (mut rt, _) = replaced(false);
    let renderer = &rt.state.app.window.as_ref().unwrap().renderer;
    let line = gpu_adapter_line(&renderer.adapter_info());
    let line = format!("venus: gpu adapter {line}\n");
    let recorded: Vec<_> = records().filter(is_gpu).collect();
    assert_eq!(recorded, [line.clone(), line]);
    // A renderer that setup discards, as when the device is lost just after it assembles, records none.
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
    let mut ui = rune::render::Renderer::new(&device, format);
    let target = rune::render::Offscreen::with_format(&device, 320, 240, format);
    let (gpu, surface) = ((&device, &queue), ((320, 240), &target));
    offscreen_frame(gpu, &mut ui, &mut rt, surface, (0.0, false), |frame| {
        let lost = Host::renderer_ready_with(frame, |f, size_scale, fonts, look| {
            drop(hosted_renderer(f, size_scale, fonts, look)?);
            Err("the Venus GPU device was lost during renderer setup".into())
        });
        assert!(lost.is_err());
    });
    assert!(rt.state.failed && records().filter(is_gpu).count() == 0);
}

#[test]
fn a_first_window_that_fails_initial_grid_admission_records_no_adapter() {
    let mut host =
        super::tests::host_before_window(&["unused-orbit.sock"], "stdin-focus-v2", || {});
    (host.app.initial_scale_pending, host.app.columns) = (true, Some(900));
    host.fonts = Some(FontSetup::with_directories(&host.app.fonts, None).unwrap());
    // Geometry that arrives before the window applies as the window installs, past the grid limit.
    host.apply_geometry(Geometry {
        size: (320, 240),
        scale: 2.0,
        has_output: true,
    });
    let mut rt = rune::Runtime::new(host, view, (320.0, 240.0), rune::Env::new(true, 1.0));
    rt.set_srgb_blend(false);
    install(&mut rt, wgpu::TextureFormat::Bgra8Unorm);
    assert!(rt.state.failed && rt.state.app.window.is_none());
    let failure = rt.state.failure.get().unwrap_or_default();
    assert!(
        failure.starts_with("initial terminal dimensions exceed"),
        "{failure}"
    );
    let reported = crate::application::tests::REPORTED.take();
    assert!(
        !reported
            .iter()
            .any(|line| line.starts_with("venus: gpu adapter"))
    );
}

#[test]
fn every_short_recovery_order_preserves_input_admission() {
    fn permute(word: &mut [Event], index: usize, check: &mut impl FnMut(&[Event])) {
        if index == word.len() {
            check(word);
        }
        for i in index..word.len() {
            word.swap(i, index);
            permute(word, index + 1, check);
            word.swap(i, index);
        }
    }
    let (mut rt, targets) = replaced(true);
    for images in [false, true] {
        let mut word = [
            Loss,
            OldDraw,
            ReplacementDraw,
            FirstAttachFrame,
            CurrentDraw,
            Input,
            Eof,
        ];
        permute(&mut word, 0, &mut |word| {
            check_word(&mut rt.state, targets, images, word);
        });
    }
}

#[test]
fn a_gpu_to_software_replacement_notice_is_window_level_until_deliberate_input() {
    use session::MouseAction::{Motion, Release};
    let mouse = |action| {
        let modifiers = session::Modifiers::empty();
        let (button, x, y) = (None, 0.0, 0.0);
        ClientMessage::Mouse(session::MouseEvent {
            action,
            button,
            modifiers,
            x,
            y,
        })
    };
    let resync = [Loss, ReplacementDraw, FirstAttachFrame, CurrentDraw];
    // Software startup (lavapipe) stays quiet. Replacing a hardware adapter says so at once,
    // before any terminal draws, and an image resync's reattach keeps it.
    for (software, images) in [(true, false), (false, false), (false, true)] {
        let (mut rt, targets) = replaced(software);
        let host = &mut rt.state;
        assert_eq!(host.app.software_notice, !software);
        host.app.initial_scale_pending = false;
        // check_word asserts that recovery re-admits input: Venus keeps running.
        let word = &resync[..2 + 2 * usize::from(images)];
        let _sent = check_word(host, targets, images, word);
        let expected = if software { "" } else { SOFTWARE_FALLBACK };
        assert_eq!(host.app.status(), expected, "{software} {images}");
        // A reconnect, as on a pane switch or after Orbit loss, keeps it.
        host.app.terminal.model.prepare_reconnect();
        attach(host);
        // Focus, pointer motion or release and a selection cancel are not deliberate input.
        let focus = ClientMessage::Focus(session::FocusEvent::Gained);
        let cancel = ClientMessage::Selection(SelectionAction::Cancel);
        for message in [focus, mouse(Motion), mouse(Release), cancel] {
            host.app.send(message);
            assert_eq!(host.app.status(), expected);
        }
        let key = terminal_test_key(session::PhysicalKey::X, session::KeyAction::Press, None);
        assert!(host.app.send(key) && !host.failed);
        assert_eq!(host.app.status(), "");
    }
    // Recovering onto hardware clears it; hardware-to-hardware stays quiet.
    let (mut rt, _) = replaced(false);
    rt.state.app.adapter_replaced(false, false);
    assert!(!rt.state.app.software_notice);
    rt.state.app.adapter_replaced(true, false);
    assert!(!rt.state.app.software_notice);
}
