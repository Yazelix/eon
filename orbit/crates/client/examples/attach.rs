//! Attaches to a persistent shell, launching it on first use. Each line you type is sent with
//! Enter. Quit with Ctrl-C and run it again to come back to the same shell.

use orbit_client::protocol::CellWidth;
use orbit_client::protocol::session::{ClientMessage, PhysicalKey, ServerMessage, SurfaceSize};
use orbit_client::{Attachment, Error, Launch, socket_directory};
use std::{io, io::BufRead, io::Write, thread};

const ROWS: u16 = 24;

pub fn main() -> Result<(), Error> {
    let socket = match std::env::args_os().nth(1) {
        Some(path) => path.into(),
        None => socket_directory("orbit-example")?.join("term-1.sock"),
    };
    let attachment = match Attachment::connect(&socket) {
        Err(Error::Io(error))
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            Launch::new(&socket).command(["bash"]).spawn()?; // survives this process
            Attachment::connect(&socket)?
        }
        other => other?,
    };
    let (mut receiver, mut sender) = attachment.split();
    sender.send(&ClientMessage::Resize(SurfaceSize {
        cols: 80,
        rows: ROWS,
        screen_width: 640,
        screen_height: 384,
        cell_width: 8,
        cell_height: 16,
        padding_top: 0,
        padding_bottom: 0,
        padding_left: 0,
        padding_right: 0,
    }))?;
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let sent = line.map_err(Error::from).and_then(|line| {
                sender.text(&line)?;
                sender.key(PhysicalKey::ENTER, Default::default())
            });
            match sent {
                Ok(()) => {}
                Err(Error::Io(error)) if error.kind() != io::ErrorKind::InvalidData => break,
                // The line is not UTF-8, holds a control character such as a tab, or is too long.
                // The escape sequence clears the row that the message lands on.
                Err(error) => eprintln!("\x1b[K[line not sent: {error}]"),
            }
        }
    });
    let below = format!("\x1b[{ROWS};1H\n"); // leaves the shell's rows as they are
    let end = loop {
        match receiver.recv().inspect_err(|_| print!("{below}"))? {
            Some(ServerMessage::Frame(frame)) => {
                print!("\x1b[2J");
                for (row, line) in frame.rows.iter().zip(1..) {
                    let cells = row.cells.iter().map(|cell| match cell.width {
                        CellWidth::SpacerTail => "", // the wide cell drew it
                        CellWidth::Wide if cell.style.invisible => "  ",
                        _ if cell.style.invisible => " ",
                        _ if cell.text.is_empty() => " ", // unwritten, or a wrapped row's end
                        _ => &cell.text,
                    });
                    // A newline after the last row would scroll row 1 out of a window that high.
                    print!("\x1b[{line};1H{}", cells.collect::<String>().trim_end());
                }
                // At the shell's cursor, the terminal shows the line you type behind the prompt.
                if let Some(at) = frame.cursor.viewport {
                    print!("\x1b[{};{}H", at.y + 1, at.x + 1);
                }
                io::stdout().flush()?;
            }
            Some(ServerMessage::Exited { code }) => break format!("exited {code}"),
            Some(_) => {}
            None => break "the server closed the connection".into(),
        }
    };
    println!("{below}[{end}]");
    Ok(())
}
