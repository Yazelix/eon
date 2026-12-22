//! Attaches to a persistent shell, launching it on first use. Each line you type is sent with
//! Enter. Quit with Ctrl-C and run it again to come back to the same shell.

use orbit_client::protocol::CellWidth;
use orbit_client::protocol::session::{ClientMessage, PhysicalKey, ServerMessage, SurfaceSize};
use orbit_client::{Attachment, Error, Launch, socket_directory};
use std::{io, io::BufRead, thread};

fn main() -> Result<(), Error> {
    let socket = match std::env::args_os().nth(1) {
        Some(path) => path.into(),
        None => socket_directory("ratspace-demo")?.join("term-1.sock"),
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
        rows: 24,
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
                Err(error) => eprintln!("[line not sent: {error}]"),
            }
        }
    });
    while let Some(message) = receiver.recv()? {
        match message {
            ServerMessage::Frame(frame) => {
                print!("\x1b[H\x1b[2J");
                for row in &frame.rows {
                    let cells = row.cells.iter().map(|cell| match cell.width {
                        CellWidth::SpacerTail => "", // the wide cell drew it
                        CellWidth::Wide if cell.style.invisible => "  ",
                        _ if cell.style.invisible => " ",
                        _ if cell.text.is_empty() => " ", // unwritten, or a wrapped row's end
                        _ => &cell.text,
                    });
                    println!("{}", cells.collect::<String>().trim_end());
                }
            }
            ServerMessage::Exited { code } => {
                println!("[exited {code}]");
                break;
            }
            _ => {}
        }
    }
    Ok(())
}
