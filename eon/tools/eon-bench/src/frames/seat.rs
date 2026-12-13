//! A virtual pointer, keyboard and input method on the private display;
//! generated bindings own the Wayland wire.
use super::*;
use rustix::event::PollFlags;
use std::io::{ErrorKind::WouldBlock, Read};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use wayland_client::backend::WaylandError;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child,
    protocol::{wl_callback, wl_pointer, wl_registry, wl_seat::WlSeat},
};
use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
        zwp_input_method_v2::{self, ZwpInputMethodV2},
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    },
};
use wayland_protocols_wlr::{
    data_control::v1::client::{
        zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
        zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
        zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
        zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
    },
    virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    },
};

/// The compositor resolves the includes; evdev key codes follow.
const KEYMAP: &str = "xkb_keymap {\n xkb_keycodes { include \"evdev+aliases(qwerty)\" };\n xkb_types { include \"complete\" };\n xkb_compat { include \"complete\" };\n xkb_symbols { include \"pc+us+inet(evdev)\"\n\
    replace key <FK13> { [ XF86Paste ] };\n };\n};\n\0";
/// The one MIME type the seat tools offer and read.
pub(crate) const TEXT: &str = "text/plain;charset=utf-8";
/// A selection read gives up past this size.
const READ_CAP: usize = 2 << 20;

#[derive(Default)]
struct Registry {
    pointers: Option<ZwlrVirtualPointerManagerV1>,
    keyboards: Option<ZwpVirtualKeyboardManagerV1>,
    methods: Option<ZwpInputMethodManagerV2>,
    clipboard: Option<ZwlrDataControlManagerV1>,
    seat: Option<WlSeat>,
    synced: bool,
    pending: bool,
    active: bool,
    done: u32,
    unavailable: bool,
    sends: u64,
    short: u64,
    offers: [Option<ZwlrDataControlOfferV1>; 2],
    changes: [u64; 2],
}
impl Registry {
    /// Keeps the newest selection (0) or primary (1) offer and counts the change.
    fn offer(&mut self, which: usize, id: Option<ZwlrDataControlOfferV1>) {
        if let Some(old) = std::mem::replace(&mut self.offers[which], id) {
            old.destroy();
        }
        self.changes[which] += 1;
    }
}
impl Dispatch<wl_registry::WlRegistry, ()> for Registry {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "zwlr_virtual_pointer_manager_v1" => {
                    state.pointers = Some(registry.bind(name, version.min(2), qh, ()));
                }
                "zwp_virtual_keyboard_manager_v1" => {
                    state.keyboards = Some(registry.bind(name, 1, qh, ()));
                }
                "zwp_input_method_manager_v2" => {
                    state.methods = Some(registry.bind(name, 1, qh, ()));
                }
                "zwlr_data_control_manager_v1" => {
                    state.clipboard = Some(registry.bind(name, version.min(2), qh, ()));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind(name, 1, qh, ()));
                }
                _ => {}
            }
        }
    }
}
impl Dispatch<wl_callback::WlCallback, ()> for Registry {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.synced = true;
    }
}
impl Dispatch<ZwpInputMethodV2, ()> for Registry {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v2::Event::Activate => state.pending = true,
            zwp_input_method_v2::Event::Deactivate => state.pending = false,
            zwp_input_method_v2::Event::Done => {
                state.active = state.pending;
                state.done = state.done.wrapping_add(1);
            }
            zwp_input_method_v2::Event::Unavailable => state.unavailable = true,
            _ => {}
        }
    }
}
impl Dispatch<ZwlrDataControlDeviceV1, ()> for Registry {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::Selection { id } => state.offer(0, id),
            zwlr_data_control_device_v1::Event::PrimarySelection { id } => state.offer(1, id),
            _ => {}
        }
    }
    event_created_child!(Registry, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}
impl Dispatch<ZwlrDataControlSourceV1, Vec<u8>> for Registry {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        payload: &Vec<u8>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_source_v1::Event::Send { fd, .. } = event {
            match write_bounded(&fd, payload, Instant::now() + Duration::from_secs(5)) {
                Ok(()) => state.sends += 1,
                Err(_) => state.short += 1,
            }
        }
    }
}
delegate_noop!(Registry: ignore WlSeat);
delegate_noop!(Registry: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(Registry: ignore ZwlrVirtualPointerV1);
delegate_noop!(Registry: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(Registry: ignore ZwpVirtualKeyboardV1);
delegate_noop!(Registry: ignore ZwpInputMethodManagerV2);
delegate_noop!(Registry: ignore ZwlrDataControlManagerV1);
delegate_noop!(Registry: ignore ZwlrDataControlOfferV1);

/// One client connection to the private compositor, shared by every device.
struct Display {
    connection: Connection,
    queue: EventQueue<Registry>,
    state: Registry,
}
impl Display {
    fn connect(socket: &Path) -> Result<Self> {
        let socket = std::os::unix::net::UnixStream::connect(socket).map_err(error)?;
        let connection = Connection::from_socket(socket).map_err(error)?;
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut display = Self {
            connection,
            queue,
            state: Registry::default(),
        };
        display.roundtrip()?;
        Ok(display)
    }
    /// Flushes, waiting up to five seconds while the compositor drains a full socket.
    fn flush(&self) -> Result {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            suite::interrupt::check()?;
            match self.connection.flush() {
                Err(WaylandError::Io(e)) if e.kind() == WouldBlock && Instant::now() < deadline => {
                    poll(
                        self.connection.as_fd(),
                        PollFlags::OUT,
                        Duration::from_millis(100),
                    )?
                }
                other => return other.map_err(error),
            };
        }
    }
    /// Dispatches whatever arrives within `wait`.
    fn dispatch(&mut self, wait: Duration) -> Result {
        self.flush()?;
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(error)?;
        match self.queue.prepare_read() {
            Some(guard) if poll(self.connection.as_fd(), PollFlags::IN, wait)? => {
                guard.read().map_err(error)?
            }
            _ => return Ok(()),
        };
        self.queue
            .dispatch_pending(&mut self.state)
            .map(drop)
            .map_err(error)
    }
    /// Dispatches until `done` holds; false once `deadline` passes.
    fn until(&mut self, deadline: Instant, done: impl Fn(&Registry) -> bool) -> Result<bool> {
        loop {
            suite::interrupt::check()?;
            if done(&self.state) {
                return Ok(true);
            }
            let Some(wait) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(false);
            };
            self.dispatch(wait.min(Duration::from_millis(100)))?;
        }
    }
    fn roundtrip(&mut self) -> Result {
        self.state.synced = false;
        self.connection.display().sync(&self.queue.handle(), ());
        if self.until(Instant::now() + Duration::from_secs(5), |s| s.synced)? {
            return Ok(());
        }
        Err("private Wayland roundtrip exceeded five seconds".into())
    }
    fn seat(&self) -> Result<&WlSeat> {
        self.state
            .seat
            .as_ref()
            .ok_or("private compositor lacks a seat".into())
    }
}

/// The private compositor's Wayland socket.
pub(crate) fn socket(launch: &Headless) -> PathBuf {
    Path::new(&launch.env["XDG_RUNTIME_DIR"]).join(&launch.env["WAYLAND_DISPLAY"])
}

/// Waits up to `wait` for `flags` on `fd`; false on timeout or EINTR.
fn poll(fd: BorrowedFd, flags: PollFlags, wait: Duration) -> Result<bool> {
    let mut fd = [rustix::event::PollFd::from_borrowed_fd(fd, flags)];
    let timeout = rustix::event::Timespec::try_from(wait).map_err(error)?;
    match rustix::event::poll(&mut fd, Some(&timeout)) {
        Ok(n) => Ok(n > 0),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(e) => Err(error(std::io::Error::from(e))),
    }
}

/// Writes in PIPE_BUF (4096-byte) chunks, each only after POLLOUT, so no
/// write blocks; gives up once the reader is still stalled at `deadline`.
fn write_bounded(fd: &OwnedFd, mut bytes: &[u8], deadline: Instant) -> Result {
    while !bytes.is_empty() {
        suite::interrupt::check()?;
        let wait = deadline.saturating_duration_since(Instant::now());
        if !poll(fd.as_fd(), PollFlags::OUT, wait)? {
            if wait.is_zero() {
                return Err("clipboard reader stalled".into());
            }
            continue;
        }
        let n = rustix::io::write(fd, &bytes[..bytes.len().min(4096)]).map_err(error)?;
        bytes = &bytes[n..];
    }
    Ok(())
}

pub(crate) struct Pointer {
    display: Display,
    pointer: ZwlrVirtualPointerV1,
}
impl Pointer {
    /// A pointer that has not moved, so the cursor stays where it was.
    pub fn new(socket: &Path) -> Result<Self> {
        let mut display = Display::connect(socket)?;
        let pointer = display
            .state
            .pointers
            .as_ref()
            .ok_or("private Sway lacks virtual pointer protocol")?
            .create_virtual_pointer(None, &display.queue.handle(), ());
        display.roundtrip()?;
        Ok(Self { display, pointer })
    }
    /// A pointer resting over the middle of the last of `columns` columns.
    pub fn centered(socket: &Path, columns: u64, width: u64, height: u64) -> Result<Self> {
        let mut pointer = Self::new(socket)?;
        let (x, y) = (width - width / columns / 2, height / 2);
        pointer.move_to(x as u32, y as u32, (width as u32, height as u32))?;
        pointer.roundtrip()?;
        Ok(pointer)
    }
    /// Moves to `(x, y)` on an output of `extent` logical pixels.
    pub fn move_to(&self, x: u32, y: u32, extent: (u32, u32)) -> Result {
        self.pointer
            .motion_absolute(milliseconds(), x, y, extent.0, extent.1);
        self.pointer.frame();
        self.display.flush()
    }
    pub fn button(&self, code: u32, pressed: bool) -> Result {
        let state = if pressed {
            wl_pointer::ButtonState::Pressed
        } else {
            wl_pointer::ButtonState::Released
        };
        self.pointer.button(milliseconds(), code, state);
        self.pointer.frame();
        self.display.flush()
    }
    pub fn roundtrip(&mut self) -> Result {
        self.display.roundtrip()
    }
    pub fn scroll(&self, pixels: bool) -> Result {
        self.pointer.axis_source(if pixels {
            wl_pointer::AxisSource::Finger
        } else {
            wl_pointer::AxisSource::Wheel
        });
        if pixels {
            self.pointer
                .axis(milliseconds(), wl_pointer::Axis::VerticalScroll, -4.0);
        } else {
            self.pointer
                .axis_discrete(milliseconds(), wl_pointer::Axis::VerticalScroll, -15.0, -1);
        }
        self.pointer.frame();
        self.display.flush()
    }
    pub fn stop(&self) -> Result {
        self.pointer.axis_source(wl_pointer::AxisSource::Finger);
        self.pointer
            .axis_stop(milliseconds(), wl_pointer::Axis::VerticalScroll);
        self.pointer.frame();
        self.display.flush()
    }
}
impl Drop for Pointer {
    fn drop(&mut self) {
        self.pointer.destroy();
        let _ = self.display.flush();
    }
}

/// A `us` keyboard. Its keys do not move the seat's modifier state, so
/// modifiers are sent as their own depressed mask.
pub(crate) struct Keyboard {
    display: Display,
    keyboard: ZwpVirtualKeyboardV1,
}
impl Keyboard {
    pub fn new(socket: &Path) -> Result<Self> {
        let mut display = Display::connect(socket)?;
        let keyboard = display
            .state
            .keyboards
            .as_ref()
            .ok_or("private compositor lacks virtual keyboard protocol")?
            .create_virtual_keyboard(display.seat()?, &display.queue.handle(), ());
        let keymap = rustix::fs::memfd_create("eon-bench-keymap", rustix::fs::MemfdFlags::CLOEXEC)
            .map_err(error)?;
        rustix::io::write(&keymap, KEYMAP.as_bytes()).map_err(error)?;
        keyboard.keymap(1, keymap.as_fd(), KEYMAP.len() as u32);
        display.roundtrip()?;
        Ok(Self { display, keyboard })
    }
    pub fn key(&self, key: u32, pressed: bool) -> Result {
        self.keyboard.key(milliseconds(), key, u32::from(pressed));
        self.display.flush()
    }
    pub fn tap(&mut self, key: u32) -> Result {
        let at = milliseconds();
        self.keyboard.key(at, key, 1);
        self.keyboard.key(at, key, 0);
        self.display.roundtrip()
    }
    pub fn modifiers(&self, depressed: u32) -> Result {
        self.keyboard.modifiers(depressed, 0, 0, 0);
        self.display.flush()
    }
    pub fn roundtrip(&mut self) -> Result {
        self.display.roundtrip()
    }
}
impl Drop for Keyboard {
    fn drop(&mut self) {
        self.keyboard.destroy();
        let _ = self.display.flush();
    }
}

/// A bounded input method that answers with empty commits, as P0's busy
/// agent pane's echo did.
pub(crate) struct Echo {
    display: Display,
    method: ZwpInputMethodV2,
}
impl Echo {
    pub fn new(socket: &Path) -> Result<Self> {
        let mut display = Display::connect(socket)?;
        let method = display
            .state
            .methods
            .as_ref()
            .ok_or("private compositor lacks input method protocol")?
            .get_input_method(display.seat()?, &display.queue.handle(), ());
        display.roundtrip()?;
        Ok(Self { display, method })
    }
    /// Waits until the compositor activates this input method; false at `deadline`.
    pub fn wait_active(&mut self, deadline: Instant) -> Result<bool> {
        let settled = self
            .display
            .until(deadline, |s| s.active || s.unavailable)?;
        Ok(settled && self.active()?)
    }
    pub fn active(&mut self) -> Result<bool> {
        self.display.dispatch(Duration::ZERO)?;
        if self.display.state.unavailable {
            return Err("another input method holds the private seat".into());
        }
        Ok(self.display.state.active)
    }
    /// Sends `count` empty commits, each on the next `done` or after
    /// `interval`, whichever comes first.
    pub fn burst(&mut self, count: u32, interval: Duration) -> Result {
        for _ in 0..count {
            let seen = self.display.state.done;
            self.display
                .until(Instant::now() + interval, |s| s.done != seen)?;
            self.method.commit(self.display.state.done);
        }
        self.display.roundtrip()
    }
    /// Shows `text` as preedit until the next commit.
    pub fn preedit(&mut self, text: &str) -> Result {
        self.method
            .set_preedit_string(text.into(), 0, text.len() as i32);
        self.method.commit(self.display.state.done);
        self.display.roundtrip()
    }
    /// Sends a preedit, then a commit; returns once the compositor has both.
    pub fn text(&mut self, preedit: &str, commit: &str) -> Result {
        self.display.dispatch(Duration::ZERO)?;
        self.method
            .set_preedit_string(preedit.into(), 0, preedit.len() as i32);
        self.method.commit(self.display.state.done);
        self.method.commit_string(commit.into());
        self.method.commit(self.display.state.done);
        self.display.roundtrip()
    }
}
impl Drop for Echo {
    fn drop(&mut self) {
        self.method.destroy();
        let _ = self.display.flush();
    }
}

/// A private Wayland selection owner serving plain text via data-control.
pub(crate) struct Clipboard {
    display: Display,
    device: ZwlrDataControlDeviceV1,
    source: Option<ZwlrDataControlSourceV1>,
}
impl Clipboard {
    pub fn new(socket: &Path) -> Result<Self> {
        let mut display = Display::connect(socket)?;
        let device = display
            .state
            .clipboard
            .as_ref()
            .ok_or("private compositor lacks data-control protocol")?
            .get_data_device(display.seat()?, &display.queue.handle(), ());
        display.roundtrip()?;
        Ok(Self {
            display,
            device,
            source: None,
        })
    }
    pub fn set(&mut self, mime: &str, bytes: &[u8]) -> Result {
        let source = self
            .display
            .state
            .clipboard
            .as_ref()
            .ok_or("private compositor lacks data-control protocol")?
            .create_data_source(&self.display.queue.handle(), bytes.to_vec());
        source.offer(mime.into());
        self.device.set_selection(Some(&source));
        if let Some(old) = self.source.replace(source) {
            old.destroy();
        }
        self.display.roundtrip()
    }
    pub fn pump(&mut self, wait: Duration) -> Result {
        self.display.dispatch(wait)
    }
    pub fn sends(&self) -> u64 {
        self.display.state.sends
    }
    /// Requests whose reader closed early or stalled.
    pub fn short(&self) -> u64 {
        self.display.state.short
    }
    /// Answers requests until `n` have ended; false at `deadline`.
    pub fn answered(&mut self, n: u64, deadline: Instant) -> Result<bool> {
        self.display.until(deadline, |s| s.sends + s.short >= n)
    }
    /// Reads the current selection (primary when `primary`), then each later
    /// one, as text until one passes `want`; `None` at `deadline`.
    pub fn read(
        &mut self,
        primary: bool,
        deadline: Instant,
        want: impl Fn(&[u8]) -> bool,
    ) -> Result<Option<Vec<u8>>> {
        let which = usize::from(primary);
        if primary && self.device.version() < 2 {
            return Err("private compositor lacks data-control v2 (primary selection)".into());
        }
        let mut seen = 0;
        loop {
            if !self.display.until(deadline, |s| s.changes[which] > seen)? {
                return Ok(None);
            }
            seen = self.display.state.changes[which];
            let Some(offer) = &self.display.state.offers[which] else {
                continue;
            };
            let (mut reader, writer) = std::io::pipe().map_err(error)?;
            offer.receive(TEXT.into(), writer.as_fd());
            self.display.flush()?;
            drop(writer);
            let mut text = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                suite::interrupt::check()?;
                let wait = deadline.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    return Ok(None);
                }
                if !poll(reader.as_fd(), PollFlags::IN, wait)? {
                    continue;
                }
                match reader.read(&mut chunk).map_err(error)? {
                    0 => break,
                    n if text.len() + n > READ_CAP => return Err("selection exceeds 2 MiB".into()),
                    n => text.extend_from_slice(&chunk[..n]),
                }
            }
            if want(&text) {
                return Ok(Some(text));
            }
        }
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        if let Some(source) = self.source.take() {
            source.destroy();
        }
        self.device.destroy();
        let _ = self.display.flush();
    }
}

fn milliseconds() -> u32 {
    (environment::monotonic_ns() / 1_000_000) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_or_closed_reader_ends_a_send_as_short() {
        let (reader, writer) = std::io::pipe().unwrap();
        let writer = OwnedFd::from(writer);
        // A reader that never reads fills the pipe; the passed deadline ends the write.
        let stalled = write_bounded(&writer, &[0; 1 << 20], Instant::now());
        assert!(stalled.unwrap_err().contains("stalled"));
        drop(reader);
        let closed = write_bounded(&writer, b"x", Instant::now());
        assert!(!closed.unwrap_err().contains("stalled"));
    }
}
