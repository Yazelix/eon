use super::*;

#[derive(Default)]
pub(super) struct Probe {
    pub(super) mode: String,
    pub(super) last: Option<(FrameTarget, u64, usize)>,
    pub(super) device: Option<wgpu::Device>,
    /// The fault's gates as last printed: revision drawn, window focused, IME, image resident.
    pub(super) gates: Option<[bool; 4]>,
    #[cfg(target_os = "macos")]
    pub(super) activated: bool,
}

pub(super) fn presented(host: &mut Host, target: FrameTarget, identity: PresentationIdentity) {
    let Some(probe) = &mut host.proof else { return };
    #[cfg(target_os = "macos")]
    if !probe.activated
        && let Some(lane) = host.control.lane().as_ref()
    {
        lane.focus();
        probe.activated = true;
    }
    let gates = [
        identity.revision.is_some(),
        host.app.window_focused,
        host.app.terminal_ime_allowed(),
        host.app.window.as_ref().unwrap().renderer.image_resident() > 0,
    ];
    if probe.gates.replace(gates) != Some(gates) {
        eprintln!("rune-recovery-native: [revision, focused, ime, image] {gates:?}");
    }
    if gates != [true; 4] {
        return;
    }
    let attachment = host.app.terminal.model.image_attachment().unwrap();
    let NativeWindow::Rune(window) = &host.app.window.as_ref().unwrap().native else {
        unreachable!();
    };
    let window = std::ptr::from_ref(window.as_ref()) as usize;
    let previous = probe.last;
    if previous.is_some_and(|(initial, _, _)| initial == target) {
        return;
    }
    probe.last = Some((target, attachment, window));
    let recover = probe.mode == "recover";
    if previous.is_none() || probe.mode == "exhaust" {
        let eof = probe.mode == "eof";
        let device = probe.device.take().expect("native frame device");
        // Run the fault on a separate UI update after presentation.
        host.handle.update(move |host, tx| {
            assert_eq!(host.identity, Some(target));
            device.destroy();
            // wgpu loses a destroyed device once its queue drains; a GPU may still be drawing.
            let _poll = device.poll(wgpu::PollType::wait_indefinitely());
            assert!(host.loss.as_ref().unwrap().is_lost());
            let stale = WindowEvent::Ime(Ime::Commit("x".into()));
            host.native_event(&stale, || Ok(()), tx);
            if eof {
                let root = std::env::var_os("EON_VENUS_RECOVERY_PROOF_DIR").unwrap();
                std::fs::write(PathBuf::from(root).join("lost"), b"lost").unwrap();
            }
        });
    }
    if let Some((initial, old, old_window)) = previous {
        assert_ne!(old, attachment, "image attachment must be replaced");
        assert_eq!(old_window, window, "native window must survive");
        eprintln!(
            "rune-recovery-native: {initial:?} -> {target:?}, attachment {old} -> {attachment}, current draw"
        );
        if recover {
            let current = WindowEvent::Ime(Ime::Commit("R".into()));
            host.native_event(&current, || Ok(()), &mut Tx::default());
        }
    }
}
