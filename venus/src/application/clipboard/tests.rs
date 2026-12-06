use super::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
#[cfg(target_os = "linux")]
use {
    native::{Within, read_capped},
    std::io::{self, Read, Write},
    std::time::Instant,
};

/// Records every call; a write of "fail" is refused and a read with no budget panics.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Vec<String>>>);

impl Backend for Fake {
    fn read(&mut self, selection: Selection, cap: usize) -> Outcome {
        self.0.lock().unwrap().push(format!("read {selection:?}"));
        assert!(cap > 0, "injected backend panic");
        Outcome::Text(format!("{selection:?}"))
    }

    fn write(&mut self, selection: Selection, text: String) -> Outcome {
        self.0
            .lock()
            .unwrap()
            .push(format!("write {selection:?} {text}"));
        if text == "fail" {
            return Outcome::Unavailable;
        }
        Outcome::Written
    }
}

fn done(index: usize, replies: &mpsc::Sender<(usize, Outcome)>) -> Done {
    let replies = replies.clone();
    Done(Some(Box::new(move |outcome| {
        replies.send((index, outcome)).unwrap()
    })))
}

#[test]
fn the_worker_completes_regular_and_primary_requests_in_order_and_survives_failures() {
    let fake = Fake::default();
    let worker = spawn(fake.clone());
    let (send, replies) = mpsc::channel();
    let requests = [
        Request::Write(Selection::Regular, "A".into(), done(0, &send)),
        Request::Write(Selection::Primary, "A".into(), done(1, &send)),
        Request::Write(Selection::Regular, "fail".into(), done(2, &send)),
        Request::Read(Selection::Primary, 0, done(3, &send)),
        Request::Read(Selection::Regular, 8, done(4, &send)),
    ];
    for request in requests {
        assert!(worker.send(request).is_ok());
    }
    let replies: Vec<_> = (0..5)
        .map(|_| {
            replies
                .recv_timeout(Duration::from_secs(5))
                .expect("worker completes")
        })
        .collect();
    assert_eq!(
        replies,
        [
            (0, Outcome::Written),
            (1, Outcome::Written),
            (2, Outcome::Unavailable),
            (3, Outcome::Unavailable),
            (4, Outcome::Text("Regular".into())),
        ]
    );
    assert_eq!(
        *fake.0.lock().unwrap(),
        [
            "write Regular A",
            "write Primary A",
            "write Regular fail",
            "read Primary",
            "read Regular"
        ]
    );
}

#[test]
fn a_request_the_worker_cannot_take_completes_once_as_unavailable() {
    let (worker, gone) = mpsc::channel();
    drop(gone);
    let (send, replies) = mpsc::channel();
    drop(worker.send(Request::Write(
        Selection::Regular,
        "text".into(),
        done(0, &send),
    )));
    drop(send);
    assert_eq!(
        replies.iter().collect::<Vec<_>>(),
        [(0, Outcome::Unavailable)]
    );
}

/// Hands out its bytes at most `.1` at a time; `.0` keeps what was never read.
#[cfg(target_os = "linux")]
struct Trickle<'a>(&'a [u8], usize);

#[cfg(target_os = "linux")]
impl Read for Trickle<'_> {
    fn read(&mut self, chunk: &mut [u8]) -> io::Result<usize> {
        let step = chunk.len().min(self.1);
        self.0.read(&mut chunk[..step])
    }
}

/// The outcome of a capped read of `bytes` in reads of at most `step`, and the bytes it took.
#[cfg(target_os = "linux")]
fn capped(bytes: &[u8], step: usize, cap: usize) -> (Outcome, usize) {
    let mut source = Trickle(bytes, step);
    let outcome = read_capped(&mut source, cap);
    (outcome, bytes.len() - source.0.len())
}

#[cfg(target_os = "linux")]
#[test]
fn a_capped_read_joins_split_characters_and_takes_at_most_one_byte_past_the_cap() {
    assert_eq!(capped(b"", 3, 4), (Outcome::Empty, 0));
    assert_eq!(capped(b"abcd", 3, 4), (Outcome::Text("abcd".into()), 4));
    assert_eq!(capped(b"ok\xff", 2, 4), (Outcome::InvalidUtf8, 3));
    // Reads of two bytes split "é" between the second and third reads.
    let text = "abcé";
    assert_eq!(
        capped(text.as_bytes(), 2, 5),
        (Outcome::Text(text.into()), 5)
    );
    assert_eq!(capped(text.as_bytes(), 2, 4), (Outcome::TooLarge, 5));
    // 8193 bytes split "é" at an 8192-byte read: an exact cap holds, one byte less overflows.
    let mut text: String = ('a'..='z').cycle().take(8191).collect();
    text.push('é');
    let whole = (Outcome::Text(text.clone()), 8193);
    assert_eq!(capped(text.as_bytes(), 8192, 8193), whole);
    assert_eq!(
        capped(text.as_bytes(), 8192, 8192),
        (Outcome::TooLarge, 8193)
    );
    assert_eq!(capped(&[b'x'; 20_000], 8192, 100), (Outcome::TooLarge, 101));
}

#[cfg(target_os = "linux")]
#[test]
fn a_deadline_pipe_read_reads_in_time_and_takes_nothing_once_expired_or_stalled() {
    let (reader, mut writer) = io::pipe().unwrap();
    writer.write_all(b"abcd").unwrap();
    drop(writer);
    // Bytes and the end are ready, but the deadline has passed: nothing is read.
    assert_eq!(
        read_capped(Within(&reader, Instant::now()), 4),
        Outcome::Unavailable
    );
    let in_time = Instant::now() + Duration::from_secs(5);
    let outcome = read_capped(Within(&reader, in_time), 4);
    assert_eq!(outcome, Outcome::Text("abcd".into()));

    // The writer stays open after a prefix, so only the deadline ends the read.
    let (reader, mut writer) = io::pipe().unwrap();
    writer.write_all(b"partial").unwrap();
    let start = Instant::now();
    let outcome = read_capped(Within(reader, start + Duration::from_millis(50)), 64);
    let waited = start.elapsed();
    assert_eq!(outcome, Outcome::Unavailable);
    assert!(waited >= Duration::from_millis(50), "{waited:?}");
    drop(writer);
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_read_errors_classify_as_unavailable_empty_or_non_text() {
    use wl_clipboard_rs::paste::Error;
    assert_eq!(native::classify(Error::NoSeats), Outcome::Unavailable);
    assert_eq!(native::classify(Error::ClipboardEmpty), Outcome::Empty);
    assert_eq!(native::classify(Error::NoMimeType), Outcome::NonText);
}
