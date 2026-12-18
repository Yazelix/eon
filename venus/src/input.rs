use orbit_protocol::session::{
    ClientMessage, FocusEvent, KeyAction, KeyEvent, Modifiers, MouseAction, MouseButton,
    MouseEvent, PhysicalKey, SelectionAction, SelectionPosition, SurfaceSize, VerticalDirection,
};
use winit::{
    event::{
        ElementState, Ime, KeyEvent as WinitKeyEvent, MouseButton as WinitMouseButton,
        MouseScrollDelta,
    },
    keyboard::{
        Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey as WinitPhysicalKey,
    },
    platform::modifier_supplement::KeyEventExtModifierSupplement,
};

const IME_REJECTED: &str = "native input method commit is not accepted semantic key text";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShortcutOwner {
    InputLock,
    Other,
}

/// Stateful translation from native events to Orbit-owned semantic values.
#[derive(Clone, Debug, Default)]
pub struct InputState {
    modifiers: Modifiers,
    focus_event: Option<FocusEvent>,
    pressed_keys: Vec<WinitPhysicalKey>,
    retired_keys: Vec<WinitPhysicalKey>,
    composing: bool,
    preedit: String,
    cursor: (f32, f32),
    pressed_buttons: Vec<WinitMouseButton>,
    scroll: (f64, f64),
    selection_position: Option<SelectionPosition>,
    captured_shortcuts: Vec<(WinitPhysicalKey, ShortcutOwner)>,
    /// Native physical key, its resolved key pinned at press (VEN-C2), and
    /// whether its sequence is still live rather than retired.
    resolved_keys: Vec<(WinitPhysicalKey, WinitPhysicalKey, bool)>,
}

impl InputState {
    pub fn set_modifiers(&mut self, modifiers: ModifiersState) {
        let mut result = Modifiers::empty();
        for (active, value) in [
            (modifiers.shift_key(), Modifiers::SHIFT),
            (modifiers.control_key(), Modifiers::CTRL),
            (modifiers.alt_key(), Modifiers::ALT),
            (modifiers.super_key(), Modifiers::SUPER),
        ] {
            if active {
                result = result.union(value);
            }
        }
        self.modifiers = result;
    }

    #[must_use]
    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    #[must_use]
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    pub fn native_focus(&mut self, native_focused: bool, terminal_focused: bool) -> ClientMessage {
        let event = if terminal_focused {
            FocusEvent::Gained
        } else {
            FocusEvent::Lost
        };
        if !native_focused {
            self.retire_orbit_generation();
            self.modifiers = Modifiers::empty();
            self.retired_keys.clear();
            self.resolved_keys.clear();
        }
        self.focus_event = Some(event);
        ClientMessage::Focus(event)
    }

    pub fn terminal_focus(&mut self, focused: bool) -> ClientMessage {
        let event = if focused {
            FocusEvent::Gained
        } else {
            self.retire_orbit_generation();
            FocusEvent::Lost
        };
        self.focus_event = Some(event);
        ClientMessage::Focus(event)
    }

    /// Retire state that can only be paired within one Orbit attachment.
    /// The returned loss retires an attached endpoint without changing the focus replay state.
    pub fn retire_orbit_generation(&mut self) -> Option<ClientMessage> {
        let mut retired = std::mem::take(&mut self.pressed_keys);
        retired.extend(self.captured_shortcuts.drain(..).map(|(key, _)| key));
        for (_, key, live) in &mut self.resolved_keys {
            *live &= !retired.contains(key);
        }
        self.retired_keys.extend(retired);
        self.pressed_buttons.clear();
        self.reset_scroll();
        self.cancel_selection();
        self.clear_composition();
        (self.focus_event == Some(FocusEvent::Gained))
            .then_some(ClientMessage::Focus(FocusEvent::Lost))
    }

    /// Consume the remainder of a key sequence retired with an old attachment.
    pub fn suppresses_retired_key(
        &mut self,
        key: WinitPhysicalKey,
        state: ElementState,
        repeat: bool,
    ) -> bool {
        let Some(index) = self
            .retired_keys
            .iter()
            .position(|candidate| *candidate == key)
        else {
            return false;
        };
        match state {
            ElementState::Released => {
                self.retired_keys.swap_remove(index);
                true
            }
            ElementState::Pressed if repeat => true,
            ElementState::Pressed => {
                self.retired_keys.swap_remove(index);
                false
            }
        }
    }

    #[must_use]
    pub fn latest_focus(&self) -> Option<ClientMessage> {
        self.focus_event.map(ClientMessage::Focus)
    }

    #[must_use]
    pub fn key(&self, event: &WinitKeyEvent) -> Option<ClientMessage> {
        self.key_event(
            event.physical_key,
            &event.logical_key,
            event.state,
            event.repeat,
            event.text.as_deref(),
            event.key_without_modifiers(),
        )
    }

    fn key_event(
        &self,
        key: WinitPhysicalKey,
        logical_key: &Key,
        state: ElementState,
        repeat: bool,
        text: Option<&str>,
        unmodified: Key,
    ) -> Option<ClientMessage> {
        if !self.key_is_current(key, state, repeat) {
            return None;
        }
        // A compose start has no text, but its unshifted key could leak through kitty.
        if state == ElementState::Pressed
            && !repeat
            && matches!(logical_key, Key::Dead(_))
            && (self.modifiers == Modifiers::empty() || self.modifiers == Modifiers::SHIFT)
        {
            return None;
        }
        let code = match key {
            WinitPhysicalKey::Code(code) => Some(code),
            WinitPhysicalKey::Unidentified(_) => None,
        };
        let text = text.and_then(key_text);
        let (unshifted_codepoint, consumed_modifiers) =
            layout_metadata(self.modifiers, text.as_deref(), unmodified);
        Some(ClientMessage::Key(KeyEvent {
            action: match (state, repeat) {
                (ElementState::Released, _) => KeyAction::Release,
                (ElementState::Pressed, true) => KeyAction::Repeat,
                (ElementState::Pressed, false) => KeyAction::Press,
            },
            key: code.map_or(PhysicalKey::UNIDENTIFIED, physical_key),
            modifiers: self.modifiers,
            consumed_modifiers,
            composing: self.composing,
            text,
            unshifted_codepoint,
        }))
    }

    /// Replace a native key event's physical key with the one key Venus acts
    /// on (VEN-C2), so terminal input and Venus's own key handling agree.
    /// Returns `None` for an event to consume unseen.
    #[must_use]
    pub fn resolve_key(&mut self, mut event: WinitKeyEvent) -> Option<WinitKeyEvent> {
        let key = self.pin_key(
            event.physical_key,
            resolved_key(event.physical_key, &event.logical_key, event.location),
            event.state,
            event.repeat,
        )?;
        event.physical_key = key;
        Some(event)
    }

    /// The keymap's key can change while a key is held (a level change), so a
    /// press pins its resolution and its repeats and release reuse it. Every
    /// press goes through, but while another live key holds the same key,
    /// such as CapsLock and Backspace under `caps:backspace`, a release is
    /// consumed so that key is released once, after the last. A press that
    /// meets a shortcut capture the other key holds ends that capture and
    /// retires the other key, so the press acts on its own; a capture that
    /// meets a terminal press instead hands that one release to the terminal
    /// (`consumes_shortcut`). A retired key
    /// keeps its pin so its release pairs, but its repeats never reach a new
    /// attachment and it never holds back another key's release.
    fn pin_key(
        &mut self,
        native: WinitPhysicalKey,
        resolved: WinitPhysicalKey,
        state: ElementState,
        repeat: bool,
    ) -> Option<WinitPhysicalKey> {
        let pinned = self
            .resolved_keys
            .iter()
            .position(|(key, _, _)| *key == native)
            .map(|index| self.resolved_keys.swap_remove(index));
        let (key, live) = match (state, repeat, pinned) {
            (ElementState::Pressed, false, _) | (_, _, None) => (resolved, true),
            (_, _, Some((_, key, live))) => (key, live),
        };
        let shared = self
            .resolved_keys
            .iter()
            .any(|(_, held, held_live)| *held == key && *held_live);
        if state == ElementState::Pressed {
            self.resolved_keys.push((native, key, live));
        }
        match (state, repeat) {
            (ElementState::Pressed, false) => {
                if shared
                    && let Some(index) = self
                        .captured_shortcuts
                        .iter()
                        .position(|(captured, _)| *captured == key)
                {
                    self.captured_shortcuts.swap_remove(index);
                    for (other, held, held_live) in &mut self.resolved_keys {
                        *held_live &= *other == native || *held != key;
                    }
                }
                Some(key)
            }
            (ElementState::Pressed, true) => live.then_some(key),
            (ElementState::Released, _) => (!shared).then_some(key),
        }
    }

    fn key_is_current(&self, key: WinitPhysicalKey, state: ElementState, repeat: bool) -> bool {
        self.pressed_keys.contains(&key) || (state == ElementState::Pressed && !repeat)
    }

    /// Record an admitted pressed state or forget an observed release.
    pub fn commit_key(&mut self, key: WinitPhysicalKey, state: ElementState) {
        self.pressed_keys.retain(|pressed| *pressed != key);
        if state == ElementState::Pressed {
            self.pressed_keys.push(key);
        }
    }

    pub fn held_keys(&self) -> usize {
        self.pressed_keys.len()
    }

    /// Track native IME state and return a semantic commit or explicit rejection.
    pub fn ime(&mut self, event: Ime) -> Result<Option<ClientMessage>, &'static str> {
        match event {
            Ime::Enabled => Ok(None),
            Ime::Disabled => {
                self.clear_composition();
                Ok(None)
            }
            Ime::Preedit(text, _) => {
                self.composing = !text.is_empty();
                self.preedit = text;
                Ok(None)
            }
            Ime::Commit(text) => {
                self.clear_composition();
                if text.is_empty() {
                    return Ok(None);
                }
                let text = key_text(&text).ok_or(IME_REJECTED)?;
                Ok(Some(ClientMessage::Key(KeyEvent {
                    action: KeyAction::Press,
                    key: PhysicalKey::UNIDENTIFIED,
                    // The input method has already resolved the commit's text.
                    modifiers: Modifiers::empty(),
                    consumed_modifiers: Modifiers::empty(),
                    composing: false,
                    text: Some(text),
                    unshifted_codepoint: None,
                })))
            }
        }
    }

    fn clear_composition(&mut self) {
        self.composing = false;
        self.preedit.clear();
    }

    pub fn move_pointer(&mut self, x: f64, y: f64) -> Option<ClientMessage> {
        let (x, y) = coordinates(x, y)?;
        self.cursor = (x, y);
        Some(ClientMessage::Mouse(MouseEvent {
            action: MouseAction::Motion,
            button: self.pressed_buttons.last().copied().map(mouse_button),
            modifiers: self.modifiers,
            x,
            y,
        }))
    }

    /// Build a button transition without committing state before it is queued.
    pub fn mouse_button(
        &self,
        state: ElementState,
        button: WinitMouseButton,
        accept_press: bool,
    ) -> Option<ClientMessage> {
        if self.is_selecting() {
            return None;
        }
        match state {
            ElementState::Pressed if !accept_press || self.pressed_buttons.contains(&button) => {
                return None;
            }
            ElementState::Released if !self.pressed_buttons.contains(&button) => return None,
            _ => {}
        }
        let action = match state {
            ElementState::Pressed => MouseAction::Press,
            ElementState::Released => MouseAction::Release,
        };
        let button = mouse_button(button);
        Some(ClientMessage::Mouse(MouseEvent {
            action,
            button: Some(button),
            modifiers: self.modifiers,
            x: self.cursor.0,
            y: self.cursor.1,
        }))
    }

    /// Record an admitted pressed state or forget an observed release.
    pub fn commit_mouse_button(&mut self, state: ElementState, button: WinitMouseButton) {
        self.pressed_buttons.retain(|pressed| *pressed != button);
        if state == ElementState::Pressed {
            self.pressed_buttons.push(button);
        }
    }

    /// Normalize one native wheel event into a bounded number of whole Orbit steps.
    pub fn wheel(
        &mut self,
        delta: MouseScrollDelta,
        cell_width: f32,
        cell_height: f32,
    ) -> Vec<ClientMessage> {
        if self.is_selecting() {
            return Vec::new();
        }
        const MAX_STEPS: usize = 32;
        let (horizontal, vertical) = match delta {
            MouseScrollDelta::LineDelta(horizontal, vertical) => {
                (f64::from(horizontal), f64::from(vertical))
            }
            MouseScrollDelta::PixelDelta(position)
                if cell_width.is_finite()
                    && cell_height.is_finite()
                    && cell_width > 0.0
                    && cell_height > 0.0 =>
            {
                (
                    position.x / f64::from(cell_width),
                    position.y / f64::from(cell_height),
                )
            }
            MouseScrollDelta::PixelDelta(_) => return Vec::new(),
        };
        if !horizontal.is_finite() || !vertical.is_finite() {
            return Vec::new();
        }

        self.scroll.0 += horizontal;
        self.scroll.1 += vertical;
        let horizontal = self.scroll.0.trunc();
        let vertical = self.scroll.1.trunc();
        self.scroll.0 %= 1.0;
        self.scroll.1 %= 1.0;

        let mut messages = Vec::with_capacity(MAX_STEPS);
        for (steps, positive, negative) in [
            (vertical, MouseButton::Four, MouseButton::Five),
            (horizontal, MouseButton::Six, MouseButton::Seven),
        ] {
            let button = if steps > 0.0 { positive } else { negative };
            let count = (steps.abs().min(MAX_STEPS as f64) as usize)
                .min(MAX_STEPS.saturating_sub(messages.len()));
            messages.extend((0..count).map(|_| {
                ClientMessage::Mouse(MouseEvent {
                    action: MouseAction::Press,
                    button: Some(button),
                    modifiers: self.modifiers,
                    x: self.cursor.0,
                    y: self.cursor.1,
                })
            }));
        }
        messages
    }

    pub fn reset_scroll(&mut self) {
        self.scroll = (0.0, 0.0);
    }

    #[must_use]
    pub fn selection_button(
        &self,
        state: ElementState,
        button: WinitMouseButton,
        size: SurfaceSize,
        frame_revision: Option<u64>,
        time_ns: u64,
    ) -> Option<ClientMessage> {
        if button != WinitMouseButton::Left {
            return None;
        }
        match state {
            ElementState::Pressed
                if self.selection_position.is_none() && self.pressed_buttons.is_empty() =>
            {
                Some(ClientMessage::Selection(SelectionAction::Begin {
                    frame_revision: frame_revision?,
                    position: selection_position(self.cursor, size, false)?,
                    time_ns,
                    modifiers: self.modifiers,
                }))
            }
            ElementState::Released if self.selection_position.is_some() => {
                Some(ClientMessage::Selection(SelectionAction::Finish {
                    position: selection_position(self.cursor, size, true)?,
                    modifiers: self.modifiers,
                }))
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn selection_motion(&self, size: SurfaceSize) -> Option<ClientMessage> {
        let previous = self.selection_position?;
        let position = selection_position(self.cursor, size, true)?;
        (position != previous).then_some(ClientMessage::Selection(SelectionAction::Update {
            position,
            modifiers: self.modifiers,
        }))
    }

    pub fn commit_selection(&mut self, message: &ClientMessage) {
        self.selection_position = match message {
            ClientMessage::Selection(SelectionAction::Begin { position, .. })
            | ClientMessage::Selection(SelectionAction::Update { position, .. }) => Some(*position),
            ClientMessage::Selection(SelectionAction::Finish { .. } | SelectionAction::Cancel) => {
                None
            }
            _ => self.selection_position,
        };
    }

    pub fn cancel_selection(&mut self) {
        self.selection_position = None;
    }

    #[must_use]
    pub fn is_selecting(&self) -> bool {
        self.selection_position.is_some()
    }

    #[must_use]
    pub fn selection_edge(
        &self,
        size: SurfaceSize,
        above_live: bool,
    ) -> Option<(VerticalDirection, SelectionPosition)> {
        if !self.is_selecting() {
            return None;
        }
        let position = selection_position(self.cursor, size, true)?;
        let top = size.padding_top as f32;
        let height = size.cell_height as f32;
        let y = self.cursor.1;
        // Up keeps precedence when the visible edges share a row.
        let direction = if y < top + height {
            VerticalDirection::Up
        } else if above_live && y >= top + height * f32::from(size.rows - 1) {
            VerticalDirection::Down
        } else {
            return None;
        };
        Some((direction, position))
    }

    #[must_use]
    pub fn pointer_busy(&self) -> bool {
        self.is_selecting() || !self.pressed_buttons.is_empty()
    }

    #[must_use]
    pub fn consumes_shortcut(
        &mut self,
        key: WinitPhysicalKey,
        state: ElementState,
        repeat: bool,
        recognized: bool,
    ) -> bool {
        self.consumes_owned_shortcut(key, state, repeat, recognized, ShortcutOwner::Other)
    }

    pub(crate) fn consumes_input_lock(
        &mut self,
        key: WinitPhysicalKey,
        state: ElementState,
        repeat: bool,
        recognized: bool,
    ) -> bool {
        self.consumes_owned_shortcut(key, state, repeat, recognized, ShortcutOwner::InputLock)
    }

    fn consumes_owned_shortcut(
        &mut self,
        key: WinitPhysicalKey,
        state: ElementState,
        repeat: bool,
        recognized: bool,
        owner: ShortcutOwner,
    ) -> bool {
        if let Some(index) = self
            .captured_shortcuts
            .iter()
            .position(|(candidate, _)| *candidate == key)
        {
            if self.captured_shortcuts[index].1 != owner {
                return false;
            }
            if state == ElementState::Released {
                self.captured_shortcuts.swap_remove(index);
                // Another native key on the same resolved key (VEN-C2) still
                // holds it in the terminal, and this is that key's one release.
                return !self.pressed_keys.contains(&key);
            }
            return true;
        }
        if state == ElementState::Pressed && !repeat && recognized {
            self.captured_shortcuts.push((key, owner));
            return true;
        }
        false
    }
}

fn selection_position(
    cursor: (f32, f32),
    size: SurfaceSize,
    clamp: bool,
) -> Option<SelectionPosition> {
    let axis = |coordinate: f32, padding: u32, cell: u32, count: u16| {
        if cell == 0 || count == 0 {
            return None;
        }
        let start = padding as f32;
        let end = start + cell as f32 * f32::from(count);
        if !clamp && !(start..end).contains(&coordinate) {
            return None;
        }
        Some(coordinate.clamp(start, end - 0.5))
    };
    Some(SelectionPosition {
        x: axis(cursor.0, size.padding_left, size.cell_width, size.cols)?,
        y: axis(cursor.1, size.padding_top, size.cell_height, size.rows)?,
    })
}

/// A named key the active keymap produces wins over the physical key, so
/// remaps such as `caps:escape` and virtual-keyboard keymaps keep Escape,
/// Return and Tab. Other keys stay physical, which keeps letter shortcuts
/// layout-independent, and numpad keys stay physical so `NumpadEnter` and
/// the NumLock-off keypad keep their identity.
fn resolved_key(
    physical: WinitPhysicalKey,
    logical: &Key,
    location: KeyLocation,
) -> WinitPhysicalKey {
    match logical {
        Key::Named(named) if location != KeyLocation::Numpad => {
            named_key_code(*named, location).map_or(physical, WinitPhysicalKey::Code)
        }
        _ => physical,
    }
}

/// The key code of a named key, for named keys Orbit has a key for.
fn named_key_code(named: NamedKey, location: KeyLocation) -> Option<KeyCode> {
    use KeyCode as W;
    use NamedKey as N;
    let side = |left, right| {
        if location == KeyLocation::Right {
            right
        } else {
            left
        }
    };
    Some(match named {
        N::Alt => side(W::AltLeft, W::AltRight),
        N::Control => side(W::ControlLeft, W::ControlRight),
        N::Shift => side(W::ShiftLeft, W::ShiftRight),
        N::Super => side(W::SuperLeft, W::SuperRight),
        N::Backspace => W::Backspace,
        N::CapsLock => W::CapsLock,
        N::ContextMenu => W::ContextMenu,
        N::Enter => W::Enter,
        N::Space => W::Space,
        N::Tab => W::Tab,
        N::Convert => W::Convert,
        N::KanaMode => W::KanaMode,
        N::NonConvert => W::NonConvert,
        N::Delete => W::Delete,
        N::End => W::End,
        N::Help => W::Help,
        N::Home => W::Home,
        N::Insert => W::Insert,
        N::PageDown => W::PageDown,
        N::PageUp => W::PageUp,
        N::ArrowDown => W::ArrowDown,
        N::ArrowLeft => W::ArrowLeft,
        N::ArrowRight => W::ArrowRight,
        N::ArrowUp => W::ArrowUp,
        N::NumLock => W::NumLock,
        N::Escape => W::Escape,
        N::Fn => W::Fn,
        N::FnLock => W::FnLock,
        N::PrintScreen => W::PrintScreen,
        N::ScrollLock => W::ScrollLock,
        N::Pause => W::Pause,
        N::BrowserBack => W::BrowserBack,
        N::BrowserFavorites => W::BrowserFavorites,
        N::BrowserForward => W::BrowserForward,
        N::BrowserHome => W::BrowserHome,
        N::BrowserRefresh => W::BrowserRefresh,
        N::BrowserSearch => W::BrowserSearch,
        N::BrowserStop => W::BrowserStop,
        N::Eject => W::Eject,
        N::LaunchApplication1 => W::LaunchApp1,
        N::LaunchApplication2 => W::LaunchApp2,
        N::LaunchMail => W::LaunchMail,
        N::LaunchMediaPlayer => W::MediaSelect,
        N::MediaPlayPause => W::MediaPlayPause,
        N::MediaStop => W::MediaStop,
        N::MediaTrackNext => W::MediaTrackNext,
        N::MediaTrackPrevious => W::MediaTrackPrevious,
        N::Power => W::Power,
        N::Standby => W::Sleep,
        N::WakeUp => W::WakeUp,
        N::AudioVolumeDown => W::AudioVolumeDown,
        N::AudioVolumeMute => W::AudioVolumeMute,
        N::AudioVolumeUp => W::AudioVolumeUp,
        N::Copy => W::Copy,
        N::Cut => W::Cut,
        N::Paste => W::Paste,
        N::F1 => W::F1,
        N::F2 => W::F2,
        N::F3 => W::F3,
        N::F4 => W::F4,
        N::F5 => W::F5,
        N::F6 => W::F6,
        N::F7 => W::F7,
        N::F8 => W::F8,
        N::F9 => W::F9,
        N::F10 => W::F10,
        N::F11 => W::F11,
        N::F12 => W::F12,
        N::F13 => W::F13,
        N::F14 => W::F14,
        N::F15 => W::F15,
        N::F16 => W::F16,
        N::F17 => W::F17,
        N::F18 => W::F18,
        N::F19 => W::F19,
        N::F20 => W::F20,
        N::F21 => W::F21,
        N::F22 => W::F22,
        N::F23 => W::F23,
        N::F24 => W::F24,
        N::F25 => W::F25,
        _ => return None,
    })
}

/// Map winit's physical identity directly into Orbit's accepted semantic type.
#[must_use]
fn physical_key(code: KeyCode) -> PhysicalKey {
    use KeyCode as W;
    match code {
        W::Backquote => PhysicalKey::BACKQUOTE,
        W::Backslash => PhysicalKey::BACKSLASH,
        W::BracketLeft => PhysicalKey::BRACKET_LEFT,
        W::BracketRight => PhysicalKey::BRACKET_RIGHT,
        W::Comma => PhysicalKey::COMMA,
        W::Digit0 => PhysicalKey::DIGIT_0,
        W::Digit1 => PhysicalKey::DIGIT_1,
        W::Digit2 => PhysicalKey::DIGIT_2,
        W::Digit3 => PhysicalKey::DIGIT_3,
        W::Digit4 => PhysicalKey::DIGIT_4,
        W::Digit5 => PhysicalKey::DIGIT_5,
        W::Digit6 => PhysicalKey::DIGIT_6,
        W::Digit7 => PhysicalKey::DIGIT_7,
        W::Digit8 => PhysicalKey::DIGIT_8,
        W::Digit9 => PhysicalKey::DIGIT_9,
        W::Equal => PhysicalKey::EQUAL,
        W::IntlBackslash => PhysicalKey::INTL_BACKSLASH,
        W::IntlRo => PhysicalKey::INTL_RO,
        W::IntlYen => PhysicalKey::INTL_YEN,
        W::KeyA => PhysicalKey::A,
        W::KeyB => PhysicalKey::B,
        W::KeyC => PhysicalKey::C,
        W::KeyD => PhysicalKey::D,
        W::KeyE => PhysicalKey::E,
        W::KeyF => PhysicalKey::F,
        W::KeyG => PhysicalKey::G,
        W::KeyH => PhysicalKey::H,
        W::KeyI => PhysicalKey::I,
        W::KeyJ => PhysicalKey::J,
        W::KeyK => PhysicalKey::K,
        W::KeyL => PhysicalKey::L,
        W::KeyM => PhysicalKey::M,
        W::KeyN => PhysicalKey::N,
        W::KeyO => PhysicalKey::O,
        W::KeyP => PhysicalKey::P,
        W::KeyQ => PhysicalKey::Q,
        W::KeyR => PhysicalKey::R,
        W::KeyS => PhysicalKey::S,
        W::KeyT => PhysicalKey::T,
        W::KeyU => PhysicalKey::U,
        W::KeyV => PhysicalKey::V,
        W::KeyW => PhysicalKey::W,
        W::KeyX => PhysicalKey::X,
        W::KeyY => PhysicalKey::Y,
        W::KeyZ => PhysicalKey::Z,
        W::Minus => PhysicalKey::MINUS,
        W::Period => PhysicalKey::PERIOD,
        W::Quote => PhysicalKey::QUOTE,
        W::Semicolon => PhysicalKey::SEMICOLON,
        W::Slash => PhysicalKey::SLASH,
        W::AltLeft => PhysicalKey::ALT_LEFT,
        W::AltRight => PhysicalKey::ALT_RIGHT,
        W::Backspace => PhysicalKey::BACKSPACE,
        W::CapsLock => PhysicalKey::CAPS_LOCK,
        W::ContextMenu => PhysicalKey::CONTEXT_MENU,
        W::ControlLeft => PhysicalKey::CONTROL_LEFT,
        W::ControlRight => PhysicalKey::CONTROL_RIGHT,
        W::Enter => PhysicalKey::ENTER,
        W::SuperLeft => PhysicalKey::META_LEFT,
        W::SuperRight => PhysicalKey::META_RIGHT,
        W::ShiftLeft => PhysicalKey::SHIFT_LEFT,
        W::ShiftRight => PhysicalKey::SHIFT_RIGHT,
        W::Space => PhysicalKey::SPACE,
        W::Tab => PhysicalKey::TAB,
        W::Convert => PhysicalKey::CONVERT,
        W::KanaMode => PhysicalKey::KANA_MODE,
        W::NonConvert => PhysicalKey::NON_CONVERT,
        W::Delete => PhysicalKey::DELETE,
        W::End => PhysicalKey::END,
        W::Help => PhysicalKey::HELP,
        W::Home => PhysicalKey::HOME,
        W::Insert => PhysicalKey::INSERT,
        W::PageDown => PhysicalKey::PAGE_DOWN,
        W::PageUp => PhysicalKey::PAGE_UP,
        W::ArrowDown => PhysicalKey::ARROW_DOWN,
        W::ArrowLeft => PhysicalKey::ARROW_LEFT,
        W::ArrowRight => PhysicalKey::ARROW_RIGHT,
        W::ArrowUp => PhysicalKey::ARROW_UP,
        W::NumLock => PhysicalKey::NUM_LOCK,
        W::Numpad0 => PhysicalKey::NUMPAD_0,
        W::Numpad1 => PhysicalKey::NUMPAD_1,
        W::Numpad2 => PhysicalKey::NUMPAD_2,
        W::Numpad3 => PhysicalKey::NUMPAD_3,
        W::Numpad4 => PhysicalKey::NUMPAD_4,
        W::Numpad5 => PhysicalKey::NUMPAD_5,
        W::Numpad6 => PhysicalKey::NUMPAD_6,
        W::Numpad7 => PhysicalKey::NUMPAD_7,
        W::Numpad8 => PhysicalKey::NUMPAD_8,
        W::Numpad9 => PhysicalKey::NUMPAD_9,
        W::NumpadAdd => PhysicalKey::NUMPAD_ADD,
        W::NumpadBackspace => PhysicalKey::NUMPAD_BACKSPACE,
        W::NumpadClear => PhysicalKey::NUMPAD_CLEAR,
        W::NumpadClearEntry => PhysicalKey::NUMPAD_CLEAR_ENTRY,
        W::NumpadComma => PhysicalKey::NUMPAD_COMMA,
        W::NumpadDecimal => PhysicalKey::NUMPAD_DECIMAL,
        W::NumpadDivide => PhysicalKey::NUMPAD_DIVIDE,
        W::NumpadEnter => PhysicalKey::NUMPAD_ENTER,
        W::NumpadEqual => PhysicalKey::NUMPAD_EQUAL,
        W::NumpadMemoryAdd => PhysicalKey::NUMPAD_MEMORY_ADD,
        W::NumpadMemoryClear => PhysicalKey::NUMPAD_MEMORY_CLEAR,
        W::NumpadMemoryRecall => PhysicalKey::NUMPAD_MEMORY_RECALL,
        W::NumpadMemoryStore => PhysicalKey::NUMPAD_MEMORY_STORE,
        W::NumpadMemorySubtract => PhysicalKey::NUMPAD_MEMORY_SUBTRACT,
        W::NumpadMultiply | W::NumpadStar => PhysicalKey::NUMPAD_MULTIPLY,
        W::NumpadParenLeft => PhysicalKey::NUMPAD_PAREN_LEFT,
        W::NumpadParenRight => PhysicalKey::NUMPAD_PAREN_RIGHT,
        W::NumpadSubtract => PhysicalKey::NUMPAD_SUBTRACT,
        W::Escape => PhysicalKey::ESCAPE,
        W::Fn => PhysicalKey::FN,
        W::FnLock => PhysicalKey::FN_LOCK,
        W::PrintScreen => PhysicalKey::PRINT_SCREEN,
        W::ScrollLock => PhysicalKey::SCROLL_LOCK,
        W::Pause => PhysicalKey::PAUSE,
        W::BrowserBack => PhysicalKey::BROWSER_BACK,
        W::BrowserFavorites => PhysicalKey::BROWSER_FAVORITES,
        W::BrowserForward => PhysicalKey::BROWSER_FORWARD,
        W::BrowserHome => PhysicalKey::BROWSER_HOME,
        W::BrowserRefresh => PhysicalKey::BROWSER_REFRESH,
        W::BrowserSearch => PhysicalKey::BROWSER_SEARCH,
        W::BrowserStop => PhysicalKey::BROWSER_STOP,
        W::Eject => PhysicalKey::EJECT,
        W::LaunchApp1 => PhysicalKey::LAUNCH_APP_1,
        W::LaunchApp2 => PhysicalKey::LAUNCH_APP_2,
        W::LaunchMail => PhysicalKey::LAUNCH_MAIL,
        W::MediaPlayPause => PhysicalKey::MEDIA_PLAY_PAUSE,
        W::MediaSelect => PhysicalKey::MEDIA_SELECT,
        W::MediaStop => PhysicalKey::MEDIA_STOP,
        W::MediaTrackNext => PhysicalKey::MEDIA_TRACK_NEXT,
        W::MediaTrackPrevious => PhysicalKey::MEDIA_TRACK_PREVIOUS,
        W::Power => PhysicalKey::POWER,
        W::Sleep => PhysicalKey::SLEEP,
        W::AudioVolumeDown => PhysicalKey::AUDIO_VOLUME_DOWN,
        W::AudioVolumeMute => PhysicalKey::AUDIO_VOLUME_MUTE,
        W::AudioVolumeUp => PhysicalKey::AUDIO_VOLUME_UP,
        W::WakeUp => PhysicalKey::WAKE_UP,
        W::Copy => PhysicalKey::COPY,
        W::Cut => PhysicalKey::CUT,
        W::Paste => PhysicalKey::PASTE,
        W::F1 => PhysicalKey::F1,
        W::F2 => PhysicalKey::F2,
        W::F3 => PhysicalKey::F3,
        W::F4 => PhysicalKey::F4,
        W::F5 => PhysicalKey::F5,
        W::F6 => PhysicalKey::F6,
        W::F7 => PhysicalKey::F7,
        W::F8 => PhysicalKey::F8,
        W::F9 => PhysicalKey::F9,
        W::F10 => PhysicalKey::F10,
        W::F11 => PhysicalKey::F11,
        W::F12 => PhysicalKey::F12,
        W::F13 => PhysicalKey::F13,
        W::F14 => PhysicalKey::F14,
        W::F15 => PhysicalKey::F15,
        W::F16 => PhysicalKey::F16,
        W::F17 => PhysicalKey::F17,
        W::F18 => PhysicalKey::F18,
        W::F19 => PhysicalKey::F19,
        W::F20 => PhysicalKey::F20,
        W::F21 => PhysicalKey::F21,
        W::F22 => PhysicalKey::F22,
        W::F23 => PhysicalKey::F23,
        W::F24 => PhysicalKey::F24,
        W::F25 => PhysicalKey::F25,
        _ => PhysicalKey::UNIDENTIFIED,
    }
}

fn layout_metadata(
    modifiers: Modifiers,
    text: Option<&str>,
    key: Key,
) -> (Option<char>, Modifiers) {
    // Space carries text that a dead key composes, so it has unshifted text too.
    let unshifted_text = match key {
        Key::Character(text) => text,
        Key::Named(NamedKey::Space) => " ".into(),
        _ => return (None, Modifiers::empty()),
    };
    // Other modifiers can also produce layout text, so infer only Shift by itself.
    let consumed = if modifiers == Modifiers::SHIFT
        && text.is_some_and(|text| text != unshifted_text.as_str())
    {
        Modifiers::SHIFT
    } else {
        Modifiers::empty()
    };
    let mut characters = unshifted_text.chars();
    (
        characters.next().filter(|_| characters.next().is_none()),
        consumed,
    )
}

fn coordinates(x: f64, y: f64) -> Option<(f32, f32)> {
    let maximum = f64::from(u16::MAX);
    (x.is_finite() && y.is_finite())
        .then(|| (x.clamp(0.0, maximum) as f32, y.clamp(0.0, maximum) as f32))
}

fn key_text(text: &str) -> Option<String> {
    (!text.is_empty()
        && text.len() <= orbit_protocol::session::MAX_KEY_TEXT_BYTES
        && !text.chars().any(|character| {
            matches!(
                character,
                '\0'..='\u{1f}' | '\u{7f}' | '\u{f700}'..='\u{f8ff}'
            )
        }))
    .then(|| text.to_owned())
}

fn mouse_button(button: winit::event::MouseButton) -> MouseButton {
    match button {
        winit::event::MouseButton::Left => MouseButton::Left,
        winit::event::MouseButton::Middle => MouseButton::Middle,
        winit::event::MouseButton::Right => MouseButton::Right,
        winit::event::MouseButton::Back => MouseButton::Eight,
        winit::event::MouseButton::Forward => MouseButton::Nine,
        winit::event::MouseButton::Other(10) => MouseButton::Ten,
        winit::event::MouseButton::Other(11) => MouseButton::Eleven,
        winit::event::MouseButton::Other(_) => MouseButton::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_layout_independent_physical_keys() {
        assert_eq!(physical_key(KeyCode::KeyA), PhysicalKey::A);
        assert_eq!(physical_key(KeyCode::IntlRo), PhysicalKey::INTL_RO);
        assert_eq!(
            physical_key(KeyCode::NumpadEnter),
            PhysicalKey::NUMPAD_ENTER
        );
        assert_eq!(physical_key(KeyCode::F25), PhysicalKey::F25);
        assert_eq!(physical_key(KeyCode::Lang1), PhysicalKey::UNIDENTIFIED);
    }

    #[test]
    fn named_keys_follow_the_keymap_and_writing_keys_stay_physical() {
        use KeyCode as K;
        use KeyLocation::{Left, Numpad, Right, Standard};
        use NamedKey as N;
        let resolved = |physical, logical: Key, location| {
            resolved_key(WinitPhysicalKey::Code(physical), &logical, location)
        };
        for (physical, logical, location, expected) in [
            // caps:escape and caps:swapescape.
            (K::CapsLock, Key::Named(N::Escape), Standard, K::Escape),
            // A virtual keyboard keymap with Return on an unrelated keycode.
            (K::Digit1, Key::Named(N::Enter), Standard, K::Enter),
            (K::CapsLock, Key::Named(N::Control), Left, K::ControlLeft),
            (K::AltRight, Key::Named(N::Super), Right, K::SuperRight),
            // AZERTY: letters keep their physical key.
            (K::KeyA, Key::Character("q".into()), Standard, K::KeyA),
            // AltGr has no Orbit key of its own.
            (K::AltRight, Key::Named(N::AltGraph), Right, K::AltRight),
            (K::NumpadEnter, Key::Named(N::Enter), Numpad, K::NumpadEnter),
            (K::Numpad7, Key::Named(N::Home), Numpad, K::Numpad7),
            (K::Enter, Key::Named(N::Standby), Standard, K::Sleep),
            // XF86Paste on a letter key pastes through the dedicated Paste key.
            (K::KeyV, Key::Named(N::Paste), Standard, K::Paste),
        ] {
            assert_eq!(
                resolved(physical, logical, location),
                WinitPhysicalKey::Code(expected)
            );
        }
        let unidentified = WinitPhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Xkb(0));
        assert_eq!(
            resolved_key(unidentified, &Key::Named(N::Escape), Standard),
            WinitPhysicalKey::Code(K::Escape)
        );
        assert_eq!(
            resolved_key(unidentified, &Key::Character("a".into()), Standard),
            unidentified
        );
    }

    #[test]
    fn a_press_pins_its_resolution_until_release() {
        use ElementState::{Pressed, Released};
        use KeyCode as K;
        let code = WinitPhysicalKey::Code;
        let mut input = InputState::default();
        let mut pin = |native, resolved, state, repeat| {
            input
                .pin_key(code(native), code(resolved), state, repeat)
                .map(|key| match key {
                    WinitPhysicalKey::Code(key) => key,
                    WinitPhysicalKey::Unidentified(_) => unreachable!(),
                })
        };
        // caps:escape_shifted_capslock: Shift held at release changes the level.
        assert_eq!(pin(K::CapsLock, K::Escape, Pressed, false), Some(K::Escape));
        assert_eq!(
            pin(K::CapsLock, K::CapsLock, Released, false),
            Some(K::Escape)
        );
        // altwin:swap_alt_win: the held key keeps its press-time key.
        assert_eq!(
            pin(K::SuperLeft, K::AltLeft, Pressed, false),
            Some(K::AltLeft)
        );
        assert_eq!(
            pin(K::SuperLeft, K::SuperLeft, Pressed, true),
            Some(K::AltLeft)
        );
        assert_eq!(
            pin(K::SuperLeft, K::SuperLeft, Released, false),
            Some(K::AltLeft)
        );
        // caps:backspace: both presses delete, and Backspace is released once.
        assert_eq!(
            pin(K::CapsLock, K::Backspace, Pressed, false),
            Some(K::Backspace)
        );
        assert_eq!(
            pin(K::Backspace, K::Backspace, Pressed, false),
            Some(K::Backspace)
        );
        assert_eq!(
            pin(K::Backspace, K::Backspace, Pressed, true),
            Some(K::Backspace)
        );
        assert_eq!(pin(K::CapsLock, K::Backspace, Released, false), None);
        assert_eq!(
            pin(K::Backspace, K::Backspace, Released, false),
            Some(K::Backspace)
        );
        // Retiring an attachment keeps the pin, so the retired release still
        // pairs, a fresh press of another key on the same key goes through, and
        // the retired key's repeats stay out of the new attachment.
        assert_eq!(pin(K::CapsLock, K::Escape, Pressed, false), Some(K::Escape));
        // A key the terminal never received, such as an arrow traversing tabs,
        // keeps repeating across the attachment change it causes.
        assert_eq!(
            pin(K::ArrowRight, K::ArrowRight, Pressed, false),
            Some(K::ArrowRight)
        );
        input.commit_key(code(K::Escape), Pressed);
        input.retire_orbit_generation();
        let mut pin = |native, resolved, state, repeat| {
            input.pin_key(code(native), code(resolved), state, repeat)
        };
        assert_eq!(
            pin(K::Escape, K::Escape, Pressed, false),
            Some(code(K::Escape))
        );
        assert_eq!(pin(K::CapsLock, K::CapsLock, Pressed, true), None);
        assert_eq!(
            pin(K::ArrowRight, K::ArrowRight, Pressed, true),
            Some(code(K::ArrowRight))
        );
        assert_eq!(pin(K::CapsLock, K::CapsLock, Released, false), None);
        assert_eq!(
            pin(K::Escape, K::Escape, Released, false),
            Some(code(K::Escape))
        );
        assert_eq!(
            pin(K::CapsLock, K::Escape, Pressed, false),
            Some(code(K::Escape))
        );
        input.retire_orbit_generation();
        assert_eq!(
            input.pin_key(code(K::CapsLock), code(K::CapsLock), Released, false),
            Some(code(K::Escape))
        );
        // Native focus loss forgets pins whose release will not arrive.
        assert_eq!(
            input.pin_key(code(K::CapsLock), code(K::Escape), Pressed, false),
            Some(code(K::Escape))
        );
        input.native_focus(false, false);
        assert_eq!(
            input.pin_key(code(K::Escape), code(K::Escape), Pressed, false),
            Some(code(K::Escape))
        );
        assert_eq!(
            input.pin_key(code(K::Escape), code(K::Escape), Released, false),
            Some(code(K::Escape))
        );
        // caps:escape: CapsLock closes the shortcut viewer, and Escape pressed
        // before CapsLock is released reaches the terminal instead of joining
        // that capture.
        let escape = code(K::Escape);
        for escape_first in [true, false] {
            assert_eq!(
                input.pin_key(code(K::CapsLock), escape, Pressed, false),
                Some(escape)
            );
            assert!(input.consumes_shortcut(escape, Pressed, false, true));
            assert_eq!(input.pin_key(escape, escape, Pressed, false), Some(escape));
            assert!(!input.consumes_shortcut(escape, Pressed, false, false));
            assert_eq!(
                input.pin_key(code(K::CapsLock), escape, Pressed, true),
                None
            );
            let releases = if escape_first {
                [(escape, Some(escape)), (code(K::CapsLock), Some(escape))]
            } else {
                [(code(K::CapsLock), None), (escape, Some(escape))]
            };
            for (native, expected) in releases {
                assert_eq!(input.pin_key(native, escape, Released, false), expected);
            }
        }
    }

    #[test]
    fn a_capture_on_a_terminal_held_key_releases_it_to_the_terminal() {
        use ElementState::{Pressed, Released};
        use KeyCode as K;
        let backspace = WinitPhysicalKey::Code(K::Backspace);
        let caps = WinitPhysicalKey::Code(K::CapsLock);
        // caps:backspace with an Alt+Backspace popup whose request fails, so
        // the attachment stays: Backspace reaches the terminal, then CapsLock
        // starts a capture on the same key. Returns the action Orbit sees.
        let dispatch = |input: &mut InputState, native, state, recognized| {
            let key = input.pin_key(native, backspace, state, false)?;
            if input.consumes_shortcut(key, state, false, recognized)
                || !input.key_is_current(key, state, false)
            {
                return None;
            }
            input.commit_key(key, state);
            Some(state)
        };
        for backspace_first in [true, false] {
            let mut input = InputState::default();
            assert_eq!(
                dispatch(&mut input, backspace, Pressed, false),
                Some(Pressed)
            );
            assert_eq!(dispatch(&mut input, caps, Pressed, true), None);
            let releases = if backspace_first {
                [backspace, caps]
            } else {
                [caps, backspace]
            };
            assert_eq!(dispatch(&mut input, releases[0], Released, false), None);
            assert_eq!(
                dispatch(&mut input, releases[1], Released, false),
                Some(Released)
            );
            assert!(input.pressed_keys.is_empty());
            assert!(input.captured_shortcuts.is_empty());
        }
    }

    #[test]
    fn derives_layout_metadata_without_a_keyboard_map() {
        let mut input = InputState::default();
        input.set_modifiers(
            ModifiersState::SHIFT
                | ModifiersState::CONTROL
                | ModifiersState::ALT
                | ModifiersState::SUPER,
        );
        assert_eq!(
            input.modifiers(),
            Modifiers::SHIFT
                .union(Modifiers::CTRL)
                .union(Modifiers::ALT)
                .union(Modifiers::SUPER)
        );

        let character = |modifiers, text, unshifted: &str| {
            layout_metadata(modifiers, text, Key::Character(unshifted.into()))
        };
        for (text, unshifted, expected) in [
            ("?", "/", (Some('/'), Modifiers::SHIFT)),
            ("Ч", "ч", (Some('ч'), Modifiers::SHIFT)),
            ("SS", "ss", (None, Modifiers::SHIFT)),
            (" ", " ", (Some(' '), Modifiers::empty())),
        ] {
            assert_eq!(character(Modifiers::SHIFT, Some(text), unshifted), expected);
        }
        for modifier in [Modifiers::CTRL, Modifiers::ALT, Modifiers::SUPER] {
            assert_eq!(
                character(Modifiers::SHIFT.union(modifier), Some("?"), "/"),
                (Some('/'), Modifiers::empty())
            );
        }
        assert_eq!(
            layout_metadata(
                Modifiers::SHIFT,
                Some("?"),
                Key::Named(winit::keyboard::NamedKey::Enter),
            ),
            (None, Modifiers::empty())
        );
        // us+intl: Shift held from a dead key through Space composes text.
        for (text, expected) in [("\"", Modifiers::SHIFT), (" ", Modifiers::empty())] {
            assert_eq!(
                layout_metadata(
                    Modifiers::SHIFT,
                    Some(text),
                    Key::Named(winit::keyboard::NamedKey::Space),
                ),
                (Some(' '), expected)
            );
        }
    }

    /// A fresh dead press with no modifier or Shift alone emits nothing; native composition then
    /// supplies exactly one completion and its release, while chords, repeats, releases and IME
    /// commits keep their semantics (eon-5si0a).
    #[test]
    fn dead_key_traces_emit_only_native_completions() {
        use ElementState::{Pressed, Released};
        use KeyCode as K;
        use winit::keyboard::NativeKey;
        type Event<'a> = (
            KeyCode,
            &'a Key,
            ElementState,
            bool,
            Option<&'a str>,
            &'a Key,
        );
        let unidentified = Key::Unidentified(NativeKey::Xkb(0xfe52));
        let ch = |text: &str| Key::Character(text.into());
        let shift = [ModifiersState::empty(), ModifiersState::SHIFT];
        // One native event as the host feeds it: an emitted key event is committed.
        let feed = |(input, emitted): &mut (InputState, Vec<KeyEvent>), event: Event<'_>| {
            let (code, logical, state, repeat, text, unmodified) = event;
            let key = WinitPhysicalKey::Code(code);
            let message = input.key_event(key, logical, state, repeat, text, unmodified.clone());
            if let Some(ClientMessage::Key(event)) = message {
                input.commit_key(key, state);
                emitted.push(event);
            }
        };
        let mut cases = 0;
        for (dead, accent, shifted, base, letter, composed, bare) in [
            (K::Digit6, '^', true, Some('6'), K::KeyE, "ê", "^"),
            (K::Backquote, '~', true, None, K::KeyA, "ã", "~"),
            (K::Quote, '´', false, None, K::KeyE, "é", "'"),
            (K::Backquote, '`', false, None, K::KeyE, "è", "`"),
            (K::Quote, '¨', true, None, K::KeyA, "ä", "\""),
        ] {
            let accent_key = Key::Dead(Some(accent));
            let dead_base = base.map_or_else(|| unidentified.clone(), |base| ch(&base.to_string()));
            let letter_text = if letter == K::KeyE { "e" } else { "a" };
            let xkb_q = Key::Unidentified(NativeKey::Xkb(u32::from('q')));
            let [space, backspace, escape] =
                [NamedKey::Space, NamedKey::Backspace, NamedKey::Escape].map(Key::Named);
            // (key, logical, text, unmodified, Shift held, Shift consumed): XKB composes the letter,
            // gives the bare accent for Space or the dead key again, and cancels on q or a named key.
            for (code, logical, text, unmodified, held, consumed) in [
                (
                    letter,
                    ch(composed),
                    Some(composed),
                    ch(letter_text),
                    false,
                    false,
                ),
                (K::Space, space.clone(), Some(bare), space, shifted, shifted),
                (K::KeyQ, xkb_q, None, ch("q"), false, false),
                (
                    dead,
                    ch(bare),
                    Some(bare),
                    dead_base.clone(),
                    shifted,
                    shifted && base.is_some(),
                ),
                (
                    K::Backspace,
                    backspace.clone(),
                    None,
                    backspace,
                    false,
                    false,
                ),
                (K::Escape, escape.clone(), None, escape, false, false),
            ] {
                for (repeat, release_first) in
                    [(false, false), (false, true), (true, false), (true, true)]
                {
                    let mut trace = (InputState::default(), Vec::new());
                    let release_dead = (dead, &unidentified, Released, false, None, &dead_base);
                    trace.0.set_modifiers(shift[usize::from(shifted)]);
                    feed(
                        &mut trace,
                        (dead, &accent_key, Pressed, false, None, &dead_base),
                    );
                    // winit feeds compose only on a fresh press, not repeats or releases.
                    if repeat {
                        feed(
                            &mut trace,
                            (dead, &unidentified, Pressed, true, None, &dead_base),
                        );
                    }
                    if release_first {
                        feed(&mut trace, release_dead);
                    }
                    trace.0.set_modifiers(shift[usize::from(held)]);
                    feed(
                        &mut trace,
                        (code, &logical, Pressed, false, text, &unmodified),
                    );
                    if !release_first {
                        feed(&mut trace, release_dead);
                    }
                    feed(
                        &mut trace,
                        (code, &unmodified, Released, false, None, &unmodified),
                    );
                    let seen = trace
                        .1
                        .iter()
                        .map(|e| (e.action, e.key, e.text.as_deref(), e.composing));
                    let key = physical_key(code);
                    let expected = [(KeyAction::Press, text), (KeyAction::Release, None)]
                        .map(|(action, text)| (action, key, text, false));
                    let label =
                        format!("{accent} {code:?} repeat {repeat} release first {release_first}");
                    assert_eq!(seen.collect::<Vec<_>>(), expected, "{label}");
                    let consumed = [Modifiers::empty(), Modifiers::SHIFT][usize::from(consumed)];
                    assert_eq!(trace.1[0].consumed_modifiers, consumed, "{label}");
                    cases += 1;
                }
            }
            // A Ctrl, Alt or Super chord is a key press, and its repeat and release follow.
            for chord in [
                ModifiersState::CONTROL,
                ModifiersState::ALT,
                ModifiersState::SUPER,
            ] {
                let mut trace = (InputState::default(), Vec::new());
                trace.0.set_modifiers(chord | shift[usize::from(shifted)]);
                let modifiers = trace.0.modifiers();
                feed(
                    &mut trace,
                    (dead, &accent_key, Pressed, false, None, &dead_base),
                );
                trace.0.set_modifiers(ModifiersState::empty());
                feed(
                    &mut trace,
                    (dead, &accent_key, Pressed, true, None, &dead_base),
                );
                feed(
                    &mut trace,
                    (dead, &accent_key, Released, false, None, &dead_base),
                );
                let seen = trace
                    .1
                    .iter()
                    .map(|e| (e.action, e.modifiers, e.key, e.unshifted_codepoint));
                let (key, none) = (physical_key(dead), Modifiers::empty());
                let expected = [(KeyAction::Press, modifiers), (KeyAction::Repeat, none)]
                    .into_iter()
                    .chain([(KeyAction::Release, none)])
                    .map(|(action, modifiers)| (action, modifiers, key, base));
                assert!(seen.eq(expected), "{chord:?} {accent}: {:?}", trace.1);
                assert!(trace.1.iter().all(|e| !e.composing));
                cases += 1;
            }
            // An IME owns its preedit: the dead press stays silent and the commit is one payload.
            let mut trace = (InputState::default(), Vec::new());
            assert_eq!(trace.0.ime(Ime::Enabled), Ok(None));
            assert_eq!(
                trace.0.ime(Ime::Preedit(accent.into(), Some((1, 1)))),
                Ok(None)
            );
            trace.0.set_modifiers(shift[usize::from(shifted)]);
            feed(
                &mut trace,
                (dead, &accent_key, Pressed, false, None, &dead_base),
            );
            let Ok(Some(ClientMessage::Key(commit))) = trace.0.ime(Ime::Commit(composed.into()))
            else {
                panic!("expected one IME commit");
            };
            let committed = (commit.key, commit.text.as_deref(), commit.composing);
            assert_eq!(
                committed,
                (PhysicalKey::UNIDENTIFIED, Some(composed), false)
            );
            assert!(trace.0.preedit().is_empty());
            trace.0.set_modifiers(ModifiersState::empty());
            let plain = ch(letter_text);
            feed(
                &mut trace,
                (letter, &plain, Pressed, false, Some(letter_text), &plain),
            );
            let texts: Vec<_> = trace.1.iter().map(|e| e.text.as_deref()).collect();
            assert_eq!(texts, [Some(letter_text)], "{accent} under IME");
            cases += 1;
        }
        // Without a dead key, the us 6 key keeps its text and unshifted codepoint.
        for (modifiers, text) in [(ModifiersState::empty(), "6"), (ModifiersState::SHIFT, "^")] {
            let mut trace = (InputState::default(), Vec::new());
            trace.0.set_modifiers(modifiers);
            feed(
                &mut trace,
                (K::Digit6, &ch(text), Pressed, false, Some(text), &ch("6")),
            );
            let seen: Vec<_> = trace
                .1
                .iter()
                .map(|e| (e.text.as_deref(), e.unshifted_codepoint))
                .collect();
            assert_eq!(seen, [(Some(text), Some('6'))]);
            cases += 1;
        }
        assert_eq!(cases, 5 * (6 * 4 + 3 + 1) + 2, "frontier");
    }

    #[test]
    fn ime_distinguishes_committed_rejected_and_state_only_text() {
        use orbit_protocol::session::{decode_client_message, encode_client_message};

        let mut input = InputState::default();
        assert_eq!(input.ime(Ime::Enabled), Ok(None));
        input.set_modifiers(ModifiersState::ALT);
        assert_eq!(input.ime(Ime::Preedit("a".into(), Some((1, 1)))), Ok(None));
        assert_eq!(input.preedit(), "a");
        let message = input.ime(Ime::Commit("é".into())).unwrap().unwrap();
        let wire = encode_client_message(&message).unwrap();
        // The standalone Venus package has no Orbit executable in its check closure.
        if std::env::var("EON_TEST_SANDBOX").as_deref() == Ok("1") {
            assert_ime_pty_bytes(&wire);
        }
        let ClientMessage::Key(event) = decode_client_message(&wire).unwrap() else {
            panic!("expected a semantic key commit");
        };
        assert_eq!(event.key, PhysicalKey::UNIDENTIFIED);
        assert_eq!(event.action, KeyAction::Press);
        assert_eq!(event.text.as_deref(), Some("é"));
        assert_eq!(event.modifiers, Modifiers::empty());
        assert_eq!(event.consumed_modifiers, Modifiers::empty());
        assert_eq!(event.unshifted_codepoint, None);
        assert!(!event.composing);
        assert_eq!(input.modifiers(), Modifiers::ALT);
        assert!(input.preedit().is_empty());
        input.set_modifiers(ModifiersState::empty());
        assert_eq!(input.ime(Ime::Preedit("stale".into(), None)), Ok(None));
        assert_eq!(input.ime(Ime::Disabled), Ok(None));
        assert!(input.preedit().is_empty());

        assert_eq!(input.ime(Ime::Commit(String::new())), Ok(None));
        let exact_bound = "x".repeat(orbit_protocol::session::MAX_KEY_TEXT_BYTES);
        let Ok(Some(ClientMessage::Key(event))) = input.ime(Ime::Commit(exact_bound.clone()))
        else {
            panic!("expected an exact-bound semantic key commit");
        };
        assert_eq!(event.text, Some(exact_bound));

        for rejected in [
            "x".repeat(orbit_protocol::session::MAX_KEY_TEXT_BYTES + 1),
            "\r".into(),
            "\u{f700}".into(),
        ] {
            assert_eq!(input.ime(Ime::Preedit("discarded".into(), None)), Ok(None));
            assert_eq!(input.ime(Ime::Commit(rejected)), Err(IME_REJECTED));
            assert!(input.preedit().is_empty());
        }
    }

    fn assert_ime_pty_bytes(wire: &[u8]) {
        use orbit_protocol::session::encode_client_message;
        use std::{
            env, fs,
            io::{
                ErrorKind::{ConnectionRefused, Interrupted, NotFound, TimedOut, WouldBlock},
                Write,
            },
            os::unix::fs::DirBuilderExt,
            path::PathBuf,
            process::{Command, Stdio},
            thread,
            time::{Duration, Instant},
        };

        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let name = format!("ime-{}", std::process::id());
        let root = env::var_os("XDG_RUNTIME_DIR")
            .map(|parent| PathBuf::from(parent).join(&name))
            .filter(|root| {
                root.is_absolute() && eon_process::socket::socket_path_fits(&root.join("o"))
            })
            .unwrap_or_else(|| PathBuf::from("/tmp").join(name));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let fixture = Fixture(root);
        let root = &fixture.0;
        let (endpoint, ready, capture) = (root.join("o"), root.join("ready"), root.join("bytes"));
        let mut command = Command::new(env::var_os("ORBIT_BIN").expect("eon-test provides Orbit"));
        command
            .arg("serve")
            .arg(&endpoint)
            .args([
                "--",
                "sh",
                "-c",
                r#"stty raw -echo min 0 time 200 &&
printf ready > "$1.tmp" && mv "$1.tmp" "$1" &&
exec dd bs=1 count=3 > "$2" 2>/dev/null"#,
                "ime",
            ])
            .args([&ready, &capture])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        thread::scope(|scope| {
            let host = scope.spawn(|| {
                eon_process::run(
                    &mut command,
                    &eon_process::Limits::new(Duration::from_secs(45), 65536),
                )
            });
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut peer = loop {
                assert!(
                    Instant::now() < deadline && !host.is_finished(),
                    "IME fixture did not become ready"
                );
                if ready.exists() {
                    match eon_process::socket::connect_unix_stream(&endpoint) {
                        Ok(peer) => break peer,
                        Err(error) => match error.kind() {
                            NotFound | ConnectionRefused | Interrupted | WouldBlock | TimedOut => {}
                            _ => panic!("IME fixture connection failed: {error}"),
                        },
                    }
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                thread::sleep(remaining.min(Duration::from_millis(10)));
            };
            peer.set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let requests = [
                encode_client_message(&ClientMessage::Hello).unwrap(),
                wire.to_vec(),
                encode_client_message(&ClientMessage::Paste(vec![b'!'])).unwrap(),
            ];
            peer.write_all(&requests.concat()).unwrap();
            let output = host.join().unwrap().unwrap();
            assert!(output.status.success(), "{output:?}");
        });
        let bytes = fs::read(capture).unwrap();
        assert_eq!(bytes, "é!".as_bytes());
    }

    #[test]
    fn focus_loss_clears_transient_native_input_state() {
        let mut input = InputState::default();
        assert_eq!(input.latest_focus(), None);
        let gained = ClientMessage::Focus(FocusEvent::Gained);
        assert_eq!(input.native_focus(true, true), gained);
        assert_eq!(input.latest_focus(), Some(gained));
        input.set_modifiers(ModifiersState::CONTROL);
        assert_eq!(input.ime(Ime::Preedit("compose".into(), None)), Ok(None));
        let key = WinitPhysicalKey::Code(KeyCode::KeyA);
        input.commit_key(key, ElementState::Pressed);
        input.commit_mouse_button(ElementState::Pressed, WinitMouseButton::Left);

        let lost = ClientMessage::Focus(FocusEvent::Lost);
        assert_eq!(input.native_focus(false, false), lost);
        assert_eq!(input.latest_focus(), Some(lost));
        assert!(input.preedit().is_empty());
        assert!(!input.composing);
        let Some(ClientMessage::Mouse(event)) = input.move_pointer(10.0, 20.0) else {
            panic!("expected semantic pointer motion");
        };
        assert_eq!(event.button, None);
        assert_eq!(event.modifiers, Modifiers::empty());
        assert!(!input.suppresses_retired_key(key, ElementState::Released, false));
    }

    #[test]
    fn terminal_focus_preserves_native_modifiers_but_retires_terminal_state() {
        use ElementState::{Pressed, Released};

        let mut input = InputState::default();
        let control = WinitPhysicalKey::Code(KeyCode::ControlLeft);
        let paste = WinitPhysicalKey::Code(KeyCode::Paste);
        input.native_focus(true, true);
        input.set_modifiers(ModifiersState::CONTROL);
        input.commit_key(control, Pressed);
        input.commit_mouse_button(Pressed, WinitMouseButton::Left);
        assert_eq!(input.ime(Ime::Preedit("compose".into(), None)), Ok(None));
        input.commit_selection(&ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: 1,
            position: SelectionPosition { x: 0.0, y: 0.0 },
            time_ns: 0,
            modifiers: Modifiers::empty(),
        }));
        assert!(input.consumes_shortcut(paste, Pressed, false, true));
        assert!(input.consumes_shortcut(
            WinitPhysicalKey::Code(KeyCode::KeyH),
            Pressed,
            false,
            true
        ));

        assert_eq!(
            input.terminal_focus(false),
            ClientMessage::Focus(FocusEvent::Lost)
        );
        assert_eq!(input.modifiers(), Modifiers::CTRL);
        assert!(input.preedit().is_empty());
        assert!(!input.is_selecting());
        assert!(
            input
                .mouse_button(Released, WinitMouseButton::Left, true)
                .is_none()
        );
        assert!(input.suppresses_retired_key(control, Pressed, true));
        assert!(input.suppresses_retired_key(control, Released, false));
        assert!(input.suppresses_retired_key(paste, Released, false));
        assert!(input.suppresses_retired_key(
            WinitPhysicalKey::Code(KeyCode::KeyH),
            Released,
            false
        ));

        assert_eq!(
            input.terminal_focus(true),
            ClientMessage::Focus(FocusEvent::Gained)
        );
        assert_eq!(input.modifiers(), Modifiers::CTRL);
    }

    #[test]
    fn retiring_an_attachment_keeps_only_current_native_truth() {
        use ElementState::{Pressed, Released};

        let mut input = InputState::default();
        let key = WinitPhysicalKey::Code(KeyCode::KeyA);
        input.native_focus(true, true);
        input.set_modifiers(ModifiersState::ALT);
        assert!(!input.key_is_current(key, Released, false));
        assert!(!input.key_is_current(key, Pressed, true));
        assert!(input.key_is_current(key, Pressed, false));
        input.commit_key(key, Pressed);
        assert!(input.key_is_current(key, Pressed, true));
        assert!(input.key_is_current(key, Released, false));
        input.commit_mouse_button(Pressed, WinitMouseButton::Right);
        assert_eq!(input.ime(Ime::Preedit("stale".into(), None)), Ok(None));

        assert_eq!(
            input.retire_orbit_generation(),
            Some(ClientMessage::Focus(FocusEvent::Lost))
        );
        assert_eq!(
            input.latest_focus(),
            Some(ClientMessage::Focus(FocusEvent::Gained))
        );
        assert_eq!(input.modifiers(), Modifiers::ALT);
        assert!(input.preedit().is_empty());
        assert!(
            input
                .mouse_button(Released, WinitMouseButton::Right, true)
                .is_none()
        );
        assert!(input.suppresses_retired_key(key, Released, false));
        assert!(!input.suppresses_retired_key(key, Released, false));
    }

    #[test]
    fn ordinary_alt_input_pairs_its_release_after_alt_goes_up() {
        let mut input = InputState::default();
        let key = WinitPhysicalKey::Code(KeyCode::KeyM);
        input.set_modifiers(ModifiersState::ALT);
        for (state, repeat, action) in [
            (ElementState::Pressed, false, KeyAction::Press),
            (ElementState::Pressed, true, KeyAction::Repeat),
            (ElementState::Released, false, KeyAction::Release),
        ] {
            if state == ElementState::Released {
                input.set_modifiers(ModifiersState::empty());
            }
            assert!(!input.consumes_shortcut(key, state, repeat, false));
            let Some(ClientMessage::Key(event)) = input.key_event(
                key,
                &Key::Character("m".into()),
                state,
                repeat,
                (state == ElementState::Pressed).then_some("m"),
                Key::Character("m".into()),
            ) else {
                panic!("ordinary terminal input lost {action:?}");
            };
            assert_eq!(event.action, action);
            assert_eq!(event.key, physical_key(KeyCode::KeyM));
            input.commit_key(key, state);
        }
        assert!(!input.key_is_current(key, ElementState::Released, false));
    }

    #[test]
    fn pointer_motion_keeps_the_remaining_pressed_button() {
        for (released, expected) in [
            (WinitMouseButton::Left, MouseButton::Right),
            (WinitMouseButton::Right, MouseButton::Left),
        ] {
            let mut input = InputState::default();
            input.commit_mouse_button(ElementState::Pressed, WinitMouseButton::Left);
            input.commit_mouse_button(ElementState::Pressed, WinitMouseButton::Right);
            input.commit_mouse_button(ElementState::Released, released);
            let Some(ClientMessage::Mouse(event)) = input.move_pointer(10.0, 20.0) else {
                panic!("expected semantic pointer motion");
            };
            assert_eq!(event.button, Some(expected));
        }
    }

    #[test]
    fn button_pairing_survives_presentation_and_queue_gates() {
        let mut input = InputState::default();
        assert!(
            input
                .mouse_button(ElementState::Pressed, WinitMouseButton::Left, false)
                .is_none()
        );
        assert!(
            input
                .mouse_button(ElementState::Released, WinitMouseButton::Left, true)
                .is_none()
        );
        assert!(
            input
                .mouse_button(ElementState::Pressed, WinitMouseButton::Right, true)
                .is_some()
        );
        let Some(ClientMessage::Mouse(motion)) = input.move_pointer(10.0, 20.0) else {
            panic!("expected semantic pointer motion");
        };
        assert_eq!(motion.button, None);

        input.commit_mouse_button(ElementState::Pressed, WinitMouseButton::Right);
        assert!(
            input
                .mouse_button(ElementState::Pressed, WinitMouseButton::Right, true)
                .is_none()
        );
        assert!(matches!(
            input.mouse_button(ElementState::Released, WinitMouseButton::Right, false),
            Some(ClientMessage::Mouse(MouseEvent {
                action: MouseAction::Release,
                button: Some(MouseButton::Right),
                ..
            }))
        ));
        let Some(ClientMessage::Mouse(motion)) = input.move_pointer(10.0, 20.0) else {
            panic!("expected semantic pointer motion");
        };
        assert_eq!(motion.button, Some(MouseButton::Right));

        input.commit_mouse_button(ElementState::Released, WinitMouseButton::Right);
        let Some(ClientMessage::Mouse(motion)) = input.move_pointer(10.0, 20.0) else {
            panic!("expected semantic pointer motion");
        };
        assert_eq!(motion.button, None);
    }

    #[test]
    fn pointer_coordinates_stay_inside_orbit_domain() {
        assert_eq!(coordinates(-1.0, -1.0), Some((0.0, 0.0)));
        let maximum = f64::from(u16::MAX);
        assert_eq!(
            coordinates(maximum + 1.0, maximum + 1.0),
            Some((f32::from(u16::MAX), f32::from(u16::MAX)))
        );
        assert_eq!(coordinates(f64::INFINITY, 0.0), None);
    }

    #[test]
    fn wheel_accumulates_fractional_deltas_caps_bursts_and_resets() {
        let mut input = InputState::default();
        let lines = |x, y| winit::event::MouseScrollDelta::LineDelta(x, y);
        let pixels = |x, y| {
            winit::event::MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(x, y))
        };
        let buttons = |messages: Vec<ClientMessage>| {
            messages
                .into_iter()
                .map(|message| match message {
                    ClientMessage::Mouse(event) => event.button.unwrap(),
                    _ => panic!("expected semantic wheel input"),
                })
                .collect::<Vec<_>>()
        };

        assert!(input.wheel(lines(0.0, 0.4), 10.0, 20.0).is_empty());
        assert_eq!(
            buttons(input.wheel(lines(0.0, 0.6), 10.0, 20.0)),
            [MouseButton::Four]
        );
        assert!(input.wheel(pixels(4.0, 8.0), 10.0, 20.0).is_empty());
        assert_eq!(
            buttons(input.wheel(pixels(6.0, 12.0), 10.0, 20.0)),
            [MouseButton::Four, MouseButton::Six]
        );

        let burst = input.wheel(lines(0.0, -1_000.0), 10.0, 20.0);
        assert_eq!(burst.len(), 32);
        assert!(
            buttons(burst)
                .into_iter()
                .all(|button| button == MouseButton::Five)
        );
        assert!(input.wheel(lines(0.0, f32::NAN), 10.0, 20.0).is_empty());

        assert!(input.wheel(lines(0.0, 0.75), 10.0, 20.0).is_empty());
        input.reset_scroll();
        assert!(input.wheel(lines(0.0, 0.25), 10.0, 20.0).is_empty());
    }

    #[test]
    fn selection_above_the_top_row_clamps_to_the_top_row() {
        let mut input = InputState::default();
        let size = SurfaceSize {
            cols: 4,
            rows: 3,
            screen_width: 50,
            screen_height: 70,
            cell_width: 10,
            cell_height: 20,
            padding_top: 5,
            padding_bottom: 5,
            padding_left: 5,
            padding_right: 5,
        };
        input.move_pointer(16.0, 46.0).unwrap();
        assert!(
            input
                .selection_edge(size, false)
                .map(|(_, position)| position)
                .is_none()
        );
        let begin = input
            .selection_button(
                ElementState::Pressed,
                WinitMouseButton::Left,
                size,
                Some(1),
                0,
            )
            .unwrap();
        input.commit_selection(&begin);

        use VerticalDirection::{Down, Up};
        for (edge, x, y, clamped_x, clamped_y) in [
            (Up, 16.0, 6.0, 16.0, 6.0),
            (Up, 16.0, 2.0, 16.0, 5.0),
            (Up, 16.0, -15.0, 16.0, 5.0),
            (Up, 16.0, -100.0, 16.0, 5.0),
            (Up, -30.0, 10.0, 5.0, 10.0),
            (Up, 900.0, -5000.0, 44.5, 5.0),
            (Down, -30.0, 45.0, 5.0, 45.0),
            (Down, 900.0, 5000.0, 44.5, 64.5),
        ] {
            input.move_pointer(x, y).unwrap();
            assert_eq!(
                input.selection_edge(size, true),
                Some((
                    edge,
                    SelectionPosition {
                        x: clamped_x,
                        y: clamped_y
                    }
                )),
                "pointer at ({x}, {y})"
            );
            if edge == Down {
                assert!(input.selection_edge(size, false).is_none());
            }
        }
        for y in [25.0, 44.5] {
            input.move_pointer(16.0, y).unwrap();
            assert!(input.selection_edge(size, true).is_none());
        }
        let one_row = SurfaceSize {
            rows: 1,
            screen_height: 30,
            ..size
        };
        input.move_pointer(16.0, 24.5).unwrap();
        assert_eq!(input.selection_edge(one_row, true).unwrap().0, Up);
        input.move_pointer(16.0, 25.0).unwrap();
        assert_eq!(input.selection_edge(one_row, true).unwrap().0, Down);
    }

    #[test]
    fn left_drag_and_copy_are_explicit_revision_bound_actions() {
        let mut input = InputState::default();
        let size = SurfaceSize {
            cols: 4,
            rows: 3,
            screen_width: 50,
            screen_height: 70,
            cell_width: 10,
            cell_height: 20,
            padding_top: 5,
            padding_bottom: 5,
            padding_left: 5,
            padding_right: 5,
        };
        let expected_update = |x, y| {
            ClientMessage::Selection(SelectionAction::Update {
                position: SelectionPosition { x, y },
                modifiers: Modifiers::empty(),
            })
        };
        input.move_pointer(16.0, 26.0).unwrap();
        input.commit_mouse_button(ElementState::Pressed, WinitMouseButton::Right);
        assert!(
            input
                .selection_button(
                    ElementState::Pressed,
                    WinitMouseButton::Left,
                    size,
                    Some(9),
                    123,
                )
                .is_none()
        );
        input.commit_mouse_button(ElementState::Released, WinitMouseButton::Right);
        let begin = input
            .selection_button(
                ElementState::Pressed,
                WinitMouseButton::Left,
                size,
                Some(9),
                123,
            )
            .unwrap();
        assert_eq!(
            begin,
            ClientMessage::Selection(SelectionAction::Begin {
                frame_revision: 9,
                position: SelectionPosition { x: 16.0, y: 26.0 },
                time_ns: 123,
                modifiers: Modifiers::empty(),
            })
        );
        input.commit_selection(&begin);
        assert!(input.is_selecting());
        assert!(
            input
                .mouse_button(ElementState::Pressed, WinitMouseButton::Right, true)
                .is_none()
        );
        assert!(
            input
                .wheel(MouseScrollDelta::LineDelta(0.0, 1.0), 10.0, 20.0)
                .is_empty()
        );

        input.move_pointer(-1.0, -1.0).unwrap();
        let update = input.selection_motion(size).unwrap();
        assert_eq!(update, expected_update(5.0, 5.0));

        input.move_pointer(36.0, 46.0).unwrap();
        let update = input.selection_motion(size).unwrap();
        assert_eq!(update, expected_update(36.0, 46.0));
        input.commit_selection(&update);
        assert!(input.selection_motion(size).is_none());
        let finish = input
            .selection_button(
                ElementState::Released,
                WinitMouseButton::Left,
                size,
                None,
                999,
            )
            .unwrap();
        assert_eq!(
            finish,
            ClientMessage::Selection(SelectionAction::Finish {
                position: SelectionPosition { x: 36.0, y: 46.0 },
                modifiers: Modifiers::empty(),
            })
        );
        assert!(input.is_selecting());
        input.commit_selection(&finish);
        assert!(!input.is_selecting());

        input.set_modifiers(ModifiersState::SHIFT);
        assert!(matches!(
            input.selection_button(
                ElementState::Pressed,
                WinitMouseButton::Left,
                size,
                Some(10),
                456,
            ),
            Some(ClientMessage::Selection(SelectionAction::Begin {
                modifiers: Modifiers::SHIFT,
                ..
            }))
        ));

        input.set_modifiers(ModifiersState::CONTROL | ModifiersState::SHIFT);
        assert!(input.consumes_shortcut(
            WinitPhysicalKey::Code(KeyCode::KeyC),
            ElementState::Pressed,
            false,
            true,
        ));
        input.set_modifiers(ModifiersState::empty());
        assert!(input.consumes_shortcut(
            WinitPhysicalKey::Code(KeyCode::KeyC),
            ElementState::Released,
            false,
            false,
        ));
        assert!(!input.consumes_shortcut(
            WinitPhysicalKey::Code(KeyCode::KeyX),
            ElementState::Pressed,
            false,
            false,
        ));
    }

    #[test]
    fn native_control_text_does_not_replace_physical_key_meaning() {
        assert_eq!(key_text("a"), Some("a".into()));
        assert_eq!(key_text("界"), Some("界".into()));
        assert_eq!(key_text("\r"), None);
        assert_eq!(key_text("\u{f700}"), None);
    }

    #[test]
    fn recognized_shortcuts_are_one_shot() {
        use winit::event::ElementState::{Pressed, Released};

        let mut input = InputState::default();
        let v_physical = WinitPhysicalKey::Code(KeyCode::KeyV);
        assert!(!input.consumes_shortcut(v_physical, Pressed, false, false));
        assert!(input.consumes_shortcut(v_physical, Pressed, false, true));
        assert!(input.consumes_shortcut(v_physical, Pressed, true, false));
        assert!(input.consumes_shortcut(v_physical, Released, false, false));
        assert!(!input.consumes_shortcut(v_physical, Released, false, false));

        let paste_physical = WinitPhysicalKey::Code(KeyCode::Paste);
        assert!(input.consumes_shortcut(paste_physical, Pressed, false, true));
        input.native_focus(false, false);
        assert!(!input.consumes_shortcut(paste_physical, Released, false, false));

        assert!(input.consumes_shortcut(v_physical, Pressed, false, true));
        assert!(input.consumes_shortcut(paste_physical, Pressed, false, true));
        assert!(input.consumes_shortcut(v_physical, Released, false, false));
        assert!(input.consumes_shortcut(paste_physical, Released, false, false));

        assert!(input.consumes_shortcut(v_physical, Pressed, false, true));
        assert!(input.consumes_shortcut(v_physical, Released, false, false));
    }

    #[test]
    fn workspace_shortcut_capture_starts_once_and_retains_release() {
        use ElementState::{Pressed, Released};
        use KeyCode::{Escape, KeyH, KeyJ};

        let mut input = InputState::default();
        let mut shortcut = |key, state, repeat, recognized| {
            input.consumes_shortcut(WinitPhysicalKey::Code(key), state, repeat, recognized)
        };
        assert!(!shortcut(KeyH, Pressed, true, true));
        assert!(shortcut(KeyH, Pressed, false, true));
        assert!(shortcut(KeyH, Pressed, true, true));
        assert!(shortcut(KeyH, Released, false, false));
        assert!(shortcut(Escape, Pressed, false, true));
        assert!(shortcut(Escape, Released, false, false));
        assert!(!shortcut(KeyJ, Released, false, false));
    }
}
