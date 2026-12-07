//! Venus's native plain-text clipboard: one lazily spawned worker runs every OS clipboard call
//! in submission order, off the UI thread. Linux uses Wayland data-control (wl-clipboard-rs),
//! with no X11 fallback; macOS uses arboard's general pasteboard, with no primary selection.

use std::sync::{OnceLock, mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Selection {
    Regular,
    Primary,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Text(String),
    Empty,
    NonText,
    TooLarge,
    #[cfg_attr(
        target_os = "macos",
        allow(dead_code, reason = "AppKit provides decoded strings")
    )]
    InvalidUtf8,
    /// The host refused, failed, timed out, or has no such selection.
    Unavailable,
    Written,
}

trait Backend: Send + 'static {
    fn read(&mut self, selection: Selection, cap: usize) -> Outcome;
    fn write(&mut self, selection: Selection, text: String) -> Outcome;
}

/// Runs on the worker, or at once when the worker cannot take its request.
pub(super) trait Complete: FnOnce(Outcome) + Send + 'static {}
impl<F: FnOnce(Outcome) + Send + 'static> Complete for F {}

/// A completion that runs exactly once: dropped unfinished (closed worker, backend panic), it
/// reports `Unavailable`, so a caller's pending count and paste state always settle.
struct Done(Option<Box<dyn FnOnce(Outcome) + Send>>);

impl Done {
    fn finish(&mut self, outcome: Outcome) {
        if let Some(complete) = self.0.take() {
            complete(outcome);
        }
    }
}

impl Drop for Done {
    fn drop(&mut self) {
        self.finish(Outcome::Unavailable);
    }
}

enum Request {
    Read(Selection, usize, Done),
    Write(Selection, String, Done),
}

fn serve(mut backend: impl Backend, requests: mpsc::Receiver<Request>) {
    for request in requests {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match request {
            Request::Read(which, cap, mut done) => done.finish(backend.read(which, cap)),
            Request::Write(which, text, mut done) => done.finish(backend.write(which, text)),
        }));
    }
}

fn spawn(backend: impl Backend) -> mpsc::Sender<Request> {
    let (send, receive) = mpsc::channel();
    // A failed spawn drops `receive`, so every request then completes as `Unavailable`.
    let thread = std::thread::Builder::new().name("venus-clipboard".into());
    let _ = thread.spawn(move || serve(backend, receive));
    send
}

fn submit(request: impl FnOnce(Done) -> Request, complete: impl Complete) {
    static WORKER: OnceLock<mpsc::Sender<Request>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| spawn(native::Native));
    drop(worker.send(request(Done(Some(Box::new(complete))))));
}

/// Reads at most `cap` bytes of text from `selection`.
pub(super) fn read_text(selection: Selection, cap: usize, complete: impl Complete) {
    submit(|done| Request::Read(selection, cap, done), complete);
}

/// Offers `text` on `selection`; `Written` reports the host's acceptance.
pub(super) fn write_text(selection: Selection, text: String, complete: impl Complete) {
    submit(|done| Request::Write(selection, text, done), complete);
}

#[cfg(target_os = "linux")]
mod native {
    use super::*;
    use std::{io, io::Read, os::fd::AsFd, time::Duration, time::Instant};
    use wl_clipboard_rs::{copy, paste};

    /// One read's whole budget for the provider's pipe.
    const READ_TIMEOUT: Duration = Duration::from_secs(5);
    /// Plain-text types in preference order; a rich-only offer reads as non-text.
    const TEXT: [&str; 5] = [
        "text/plain;charset=utf-8",
        "UTF8_STRING",
        "text/plain",
        "TEXT",
        "STRING",
    ];

    /// Reads `pipe` to its end, consuming at most `cap + 1` bytes.
    pub(super) fn read_capped(pipe: impl Read, cap: usize) -> Outcome {
        let mut bytes = Vec::new();
        let limit = cap.saturating_add(1) as u64;
        match pipe.take(limit).read_to_end(&mut bytes) {
            Err(_) => Outcome::Unavailable,
            Ok(read) if read > cap => Outcome::TooLarge,
            Ok(0) => Outcome::Empty,
            Ok(_) => String::from_utf8(bytes).map_or(Outcome::InvalidUtf8, Outcome::Text),
        }
    }

    /// A pipe read until a deadline, checked after every wait: a stalled provider costs one read.
    pub(super) struct Within<R>(pub(super) R, pub(super) Instant);

    impl<R: Read + AsFd> Read for Within<R> {
        fn read(&mut self, chunk: &mut [u8]) -> io::Result<usize> {
            use rustix::event::{PollFd, PollFlags, Timespec, poll};
            loop {
                let left = self.1.saturating_duration_since(Instant::now());
                let left = Timespec::try_from(left).ok();
                match poll(&mut [PollFd::new(&self.0, PollFlags::IN)], left.as_ref()) {
                    _ if Instant::now() >= self.1 => return Err(io::ErrorKind::TimedOut.into()),
                    Ok(0) | Err(rustix::io::Errno::INTR) => {}
                    polled => return polled.map_err(Into::into).and_then(|_| self.0.read(chunk)),
                }
            }
        }
    }

    /// What a failed Wayland read reports.
    pub(super) fn classify(error: paste::Error) -> Outcome {
        match error {
            paste::Error::ClipboardEmpty => Outcome::Empty,
            paste::Error::NoMimeType => Outcome::NonText,
            _ => Outcome::Unavailable,
        }
    }

    pub(super) struct Native;

    impl Backend for Native {
        fn read(&mut self, selection: Selection, cap: usize) -> Outcome {
            use paste::{ClipboardType, MimeType, Seat};

            let deadline = Instant::now() + READ_TIMEOUT;
            let clipboard = match selection {
                Selection::Regular => ClipboardType::Regular,
                Selection::Primary => ClipboardType::Primary,
            };
            let offered = match paste::get_mime_types_ordered(clipboard, Seat::Unspecified) {
                Ok(offered) => offered,
                Err(error) => return classify(error),
            };
            let Some(mime) = TEXT.into_iter().find(|t| offered.iter().any(|m| m == t)) else {
                return Outcome::NonText;
            };
            // Once discovery has spent the budget, no transfer opens.
            if Instant::now() >= deadline {
                return Outcome::Unavailable;
            }
            match paste::get_contents(clipboard, Seat::Unspecified, MimeType::Specific(mime)) {
                Ok((pipe, _)) => read_capped(Within(pipe, deadline), cap),
                Err(error) => classify(error),
            }
        }

        fn write(&mut self, selection: Selection, text: String) -> Outcome {
            let mut options = copy::Options::new();
            options.clipboard(match selection {
                Selection::Regular => copy::ClipboardType::Regular,
                Selection::Primary => copy::ClipboardType::Primary,
            });
            // wl-clipboard-rs serves pastes from its own thread until the offer is replaced.
            let source = copy::Source::Bytes(text.into_bytes().into());
            let written = options.copy(source, copy::MimeType::Text);
            written.map_or(Outcome::Unavailable, |()| Outcome::Written)
        }
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;

    pub(super) struct Native;

    impl Backend for Native {
        fn read(&mut self, selection: Selection, cap: usize) -> Outcome {
            if selection == Selection::Primary {
                return Outcome::Unavailable;
            }
            // arboard materializes the whole string before the cap applies (CRATES.md).
            match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                Ok(text) if text.is_empty() => Outcome::Empty,
                Ok(text) if text.len() > cap => Outcome::TooLarge,
                Ok(text) => Outcome::Text(text),
                Err(arboard::Error::ContentNotAvailable) => Outcome::NonText,
                Err(_) => Outcome::Unavailable,
            }
        }

        fn write(&mut self, selection: Selection, text: String) -> Outcome {
            if selection == Selection::Primary {
                return Outcome::Unavailable;
            }
            let written = arboard::Clipboard::new().and_then(|mut board| board.set_text(text));
            written.map_or(Outcome::Unavailable, |()| Outcome::Written)
        }
    }
}

#[cfg(test)]
mod tests;
