//! Shows a persistent shell in Ratatui, launching it on first use. Ctrl-Q detaches. Run it again to
//! come back to the same shell. It draws text only and leaves out graphics. Ctrl and Alt work with
//! letters, digits, Space and the named keys in `press`, but not with punctuation such as Alt-.

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::terminal::window_size;
use orbit_client::protocol::session::{ClientMessage, PhysicalKey, ServerMessage, SurfaceSize};
use orbit_client::protocol::{CellWidth, Frame, Rgb, StyleColor, Underline, session::Modifiers};
use orbit_client::{Attachment, Error, Launch, Sender, socket_directory};
use ratatui::style::{Color, Modifier, Style};
use std::sync::{Arc, Mutex};
use std::{io, thread, time::Duration};

fn main() -> Result<(), Error> {
    let socket = match std::env::args_os().nth(1) {
        Some(path) => path.into(),
        None => socket_directory("ratspace-demo")?.join("term-1.sock"),
    };
    use io::ErrorKind::{ConnectionRefused, NotFound};
    let attachment = match Attachment::connect(&socket) {
        Err(Error::Io(error)) if matches!(error.kind(), NotFound | ConnectionRefused) => {
            Launch::new(&socket).command(["bash"]).spawn()?; // survives this process
            Attachment::connect(&socket)?
        }
        other => other?,
    };
    let ended = run(attachment);
    ratatui::restore(); // after an error too, and Ratatui's own hook does it after a panic
    println!("[{}]", ended?);
    Ok(())
}

fn run(attachment: Attachment) -> Result<String, Error> {
    let mut terminal = ratatui::try_init()?;
    let (mut receiver, mut sender) = attachment.split();
    let newest = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&newest);
    let reader = thread::spawn(move || {
        loop {
            match receiver.recv()? {
                Some(ServerMessage::Frame(frame)) => {
                    *slot.lock().unwrap() = Some(frame);
                }
                Some(ServerMessage::Exited { code }) => return Ok(format!("exited {code}")),
                Some(_) => {}
                None => return Ok("the server closed the connection".into()),
            }
        }
    });
    sender.send(&surface()?)?;
    while !reader.is_finished() {
        let frame = newest.lock().unwrap().take();
        if let Some(frame) = frame {
            terminal.draw(|view| draw(&frame, view))?;
        }
        if !event::poll(Duration::from_millis(10))? {
            continue;
        }
        match event::read()? {
            Event::Key(key) if key == KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL) => {
                return Ok("detached".into()); // the reader still waits, and ends with the process
            }
            Event::Key(key) => press(&mut sender, key)?,
            Event::Resize(..) => sender.send(&surface()?)?,
            _ => {}
        }
    }
    reader.join().expect("the reader does not panic")
}

/// The outer terminal's size, or a nominal one for what it does not report.
fn surface() -> io::Result<ClientMessage> {
    let outer = window_size()?;
    let or = |size, nominal| if size == 0 { nominal } else { size };
    let (cols, rows) = (or(outer.columns, 80), or(outer.rows, 24));
    let cell_width = or(outer.width / cols, 8).into();
    let cell_height = or(outer.height / rows, 16).into();
    Ok(ClientMessage::Resize(SurfaceSize {
        cols,
        rows,
        screen_width: u32::from(cols) * cell_width,
        screen_height: u32::from(rows) * cell_height,
        cell_width,
        cell_height,
        padding_top: 0,
        padding_bottom: 0,
        padding_left: 0,
        padding_right: 0,
    }))
}

fn press(sender: &mut Sender, event: KeyEvent) -> Result<(), Error> {
    let chord = KeyModifiers::CONTROL | KeyModifiers::ALT;
    let key = match event.code {
        KeyCode::Char(typed) if !event.modifiers.intersects(chord) => {
            return sender.text(typed.encode_utf8(&mut [0; 4]));
        }
        KeyCode::Char(letter) if letter.is_ascii_alphabetic() => {
            let index = letter.to_ascii_lowercase() as u8 - b'a';
            PhysicalKey::from_raw(PhysicalKey::A.raw() + u16::from(index))
        }
        KeyCode::Char(digit @ '0'..='9') => {
            PhysicalKey::from_raw(PhysicalKey::DIGIT_0.raw() + u16::from(digit as u8 - b'0'))
        }
        KeyCode::Char(' ') => Some(PhysicalKey::SPACE),
        KeyCode::Enter => Some(PhysicalKey::ENTER),
        KeyCode::Esc => Some(PhysicalKey::ESCAPE),
        KeyCode::Tab | KeyCode::BackTab => Some(PhysicalKey::TAB),
        KeyCode::Backspace => Some(PhysicalKey::BACKSPACE),
        KeyCode::Delete => Some(PhysicalKey::DELETE),
        KeyCode::Up => Some(PhysicalKey::ARROW_UP),
        KeyCode::Down => Some(PhysicalKey::ARROW_DOWN),
        KeyCode::Left => Some(PhysicalKey::ARROW_LEFT),
        KeyCode::Right => Some(PhysicalKey::ARROW_RIGHT),
        KeyCode::Home => Some(PhysicalKey::HOME),
        KeyCode::End => Some(PhysicalKey::END),
        KeyCode::PageUp => Some(PhysicalKey::PAGE_UP),
        KeyCode::PageDown => Some(PhysicalKey::PAGE_DOWN),
        _ => None,
    };
    let mut held = Modifiers::empty();
    for (outer, modifier) in [
        (KeyModifiers::SHIFT, Modifiers::SHIFT),
        (KeyModifiers::CONTROL, Modifiers::CTRL),
        (KeyModifiers::ALT, Modifiers::ALT),
    ] {
        if event.modifiers.contains(outer) {
            held = held.union(modifier);
        }
    }
    key.map_or(Ok(()), |key| sender.key(key, held))
}

fn draw(frame: &Frame, view: &mut ratatui::Frame) {
    let color = |color, default: Rgb| {
        let Rgb { r, g, b } = match color {
            StyleColor::None => default,
            StyleColor::Palette(index) => frame.colors.palette[usize::from(index)],
            StyleColor::Rgb(rgb) => rgb,
        };
        Color::Rgb(r, g, b)
    };
    let area = view.area();
    for (y, row) in (0..area.height).zip(&frame.rows) {
        for (x, cell) in (0..area.width).zip(&row.cells) {
            let style = &cell.style;
            let mut modifiers = Modifier::empty();
            modifiers.set(Modifier::BOLD, style.bold);
            modifiers.set(Modifier::REVERSED, style.inverse);
            modifiers.set(Modifier::UNDERLINED, style.underline != Underline::None);
            let clipped = cell.width == CellWidth::Wide && x + 1 == area.width;
            let blank = clipped || style.invisible || cell.text.is_empty(); // or a wide tail
            view.buffer_mut()[(x, y)]
                .set_symbol(if blank { " " } else { &cell.text })
                .set_style(
                    Style::new()
                        .fg(color(style.foreground, frame.colors.foreground))
                        .bg(color(style.background, frame.colors.background))
                        .add_modifier(modifiers),
                );
        }
    }
    let cursor = frame
        .cursor
        .viewport
        .filter(|at| frame.cursor.visible && at.x < area.width);
    if let Some(at) = cursor.filter(|at| at.y < area.height) {
        view.set_cursor_position((at.x, at.y));
    }
}
