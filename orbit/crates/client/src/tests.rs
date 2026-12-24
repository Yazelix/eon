use crate::protocol::session::{VERSION, encode_client_message, encode_server_message};
use crate::*;
use ErrorKind::{InvalidInput, NotFound, OutOfMemory, PermissionDenied, WouldBlock};
use std::os::unix::{fs::PermissionsExt, net::UnixListener, process::ExitStatusExt};

#[test]
fn handshake_sends_only_hello_and_types_every_answer() {
    let bytes = |message| encode_server_message(message).unwrap();
    let attached = bytes(&ServerMessage::Attached);
    let mut newer = attached.clone();
    newer[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
    let version = VERSION + 1;
    let version = format!("Err(Protocol(UnsupportedVersion {{ version: {version} }}))");
    let exited = bytes(&ServerMessage::Exited { code: 3 });
    for (answer, expected) in [
        (&attached[..], "Ok(None)"),
        (&bytes(&ServerMessage::Busy), "Err(Busy)"),
        (&exited, "Err(Unexpected(Exited { code: 3 }))"),
        (&[], "Err(Refused)"),
        (&attached[..5], "Err(Refused)"),
        (&newer, &version),
    ] {
        let run = |server_left: bool| {
            let (client, mut server) = UnixStream::pair().unwrap();
            server.write_all(answer).unwrap();
            server.shutdown(std::net::Shutdown::Write).unwrap();
            let server = (!server_left).then_some(server);
            let result = Attachment::handshake(client).and_then(|mut attached| attached.recv());
            assert_eq!(format!("{result:?}"), expected);
            server
        };
        run(true);
        let mut sent = Vec::new();
        run(false).unwrap().read_to_end(&mut sent).unwrap();
        assert_eq!(sent, encode_client_message(&ClientMessage::Hello).unwrap());
    }
}

#[test]
fn a_closed_connection_ends_the_messages_wherever_it_closes() {
    let exited = encode_server_message(&ServerMessage::Exited { code: 3 }).unwrap();
    let pair = || {
        let (client, server) = UnixStream::pair().unwrap();
        (Receiver(client), server)
    };
    for sent in 0..exited.len() {
        let (mut receiver, mut server) = pair();
        server.write_all(&exited[..sent]).unwrap();
        drop(server);
        assert!(matches!(receiver.recv(), Ok(None)), "after {sent} bytes");
    }
    // The server leaves input unread, which Linux reports as a reset connection.
    let (mut receiver, mut server) = pair();
    receiver.0.write_all(b"unread").unwrap();
    server.write_all(&exited).unwrap();
    drop(server);
    let last = receiver.recv().unwrap();
    assert!(matches!(last, Some(ServerMessage::Exited { code: 3 })));
    assert!(matches!(receiver.recv(), Ok(None)));
    // An open connection without a message is not a closed one.
    let (mut receiver, _server) = pair();
    receiver.0.set_nonblocking(true).unwrap();
    let error = receiver.recv().unwrap_err();
    assert!(matches!(error, Error::Io(error) if error.kind() == WouldBlock));
}

#[test]
fn socket_directories_are_private_and_names_are_checked() {
    #[track_caller]
    fn fails<T: fmt::Debug>(result: Result<T, Error>, kind: ErrorKind) {
        assert!(matches!(result.unwrap_err(), Error::Io(error) if error.kind() == kind));
    }
    let root = env::temp_dir().join(format!("orbit-client-{}", std::process::id()));
    assert!(create_private(&root).unwrap());
    let private = |app: &str| private_directory(app, Some(root.clone().into()), Path::new("/"));
    let named = root.join("app");
    for _ in ["created", "reused"] {
        assert_eq!(private("app").unwrap(), named);
    }
    let fallback = root.join(format!("app-{}", effective_uid(&root).unwrap()));
    for runtime in [None, Some("relative".into())] {
        assert_eq!(private_directory("app", runtime, &root).unwrap(), fallback);
    }
    for app in ["", "a/b", "~a", ".a"] {
        fails(private(app), InvalidInput);
    }
    fs::create_dir(root.join("open")).unwrap();
    fs::set_permissions(root.join("open"), PermissionsExt::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(&named, root.join("link")).unwrap();
    fails(private("open"), PermissionDenied);
    fails(private("link"), PermissionDenied);
    // A live listener and a missing program show that a bad name is refused before either is used.
    let reserved = named.join("~x");
    let listener = UnixListener::bind(&reserved).unwrap();
    listener.set_nonblocking(true).unwrap();
    for socket in [&reserved, Path::new("/")] {
        fails(Attachment::connect(socket), InvalidInput);
        fails(
            Launch::new(socket).program("/missing").spawn(),
            InvalidInput,
        );
    }
    assert_eq!(listener.accept().unwrap_err().kind(), WouldBlock);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_launch_passes_a_socket_path_that_serve_accepts() {
    let longest = "d/".to_owned() + &"s".repeat(if cfg!(target_os = "macos") { 101 } else { 105 });
    for (socket, passed) in [
        ("--resume-stops", "./--resume-stops"),
        ("--", "./--"),
        ("main.sock", "./main.sock"),
        (&longest, &longest),
        ("/run/main.sock", "/run/main.sock"),
    ] {
        let server = Launch::new(socket).command(["sh", "-l"]).server();
        let arguments: Vec<_> = server.get_args().collect();
        assert_eq!(arguments, ["serve", passed, "--", "sh", "-l"]);
    }
}

/// A child with supplied results. `log` holds its operations in order.
struct Fake {
    poll: Result<Option<ExitStatus>, ErrorKind>,
    waits: Vec<ErrorKind>,
    log: mpsc::Sender<char>,
}

const FAKE: Operations<Fake> = Operations {
    poll: |child| {
        child.log.send('p').unwrap();
        Ok(child.poll?)
    },
    kill: |child| {
        child.log.send('k').unwrap();
        Err(InvalidInput.into())
    },
    wait: |child| {
        child.log.send('w').unwrap();
        let failure = child.waits.pop().map(io::Error::from);
        failure.map_or(Ok(ExitStatus::from_raw(9)), Err)
    },
};

#[test]
fn a_launch_hands_over_a_ready_child_and_collects_a_failed_one() {
    const LOST: &str = "Err(LaunchCleanup { primary: Timeout, cleanup: Kind(NotFound) })";
    const STOPPED: &str = "Err(Io(Custom { kind: Other, error: \"the reaper stopped\" }))";
    let status = ExitStatus::from_raw(512);
    let exited = format!("Err(Exited({status:?}))");
    let (yes, no, ran) = (Ok(true), Ok(false), Some(Ok(())));
    // Readiness checks until time runs out, the exit check, failed waits, how the reaper starts
    // (`None` drops the child's channel), then the result and the child's operations.
    for (checks, poll, waits, start, expected, operations) in [
        (vec![no, yes], Ok(None), vec![], ran, "Ok(())", "pp"),
        (vec![no, no], Ok(None), vec![], ran, "Err(Timeout)", "ppkw"),
        (vec![yes], Ok(Some(status)), vec![], ran, &exited, "p"),
        (
            vec![Err(PermissionDenied)],
            Ok(None),
            vec![],
            ran,
            "Err(Io(Kind(PermissionDenied)))",
            "kw",
        ),
        (
            vec![yes],
            Err(NotFound),
            vec![],
            ran,
            "Err(Io(Kind(NotFound)))",
            "pkw",
        ),
        (
            vec![yes],
            Ok(None),
            vec![],
            Some(Err(OutOfMemory)),
            "Err(Io(Kind(OutOfMemory)))",
            "pkw",
        ),
        (vec![yes], Ok(None), vec![], None, STOPPED, "pkw"),
        (
            vec![no],
            Ok(None),
            vec![ErrorKind::Interrupted],
            ran,
            "Err(Timeout)",
            "pkww",
        ),
        (vec![no], Ok(None), vec![NotFound], ran, LOST, "pkw"),
    ] {
        let (log, logged) = mpsc::channel();
        let (left, mut handed) = (std::cell::Cell::new(checks.len()), None);
        let mut checks = checks.into_iter();
        let ready = || {
            left.set(left.get() - 1);
            Ok(checks.next().unwrap()?)
        };
        let reaper = |server| {
            handed = start.is_some().then_some(server);
            Ok(start.unwrap_or(Ok(()))?)
        };
        let child = Fake { poll, waits, log };
        let result = supervise(child, FAKE, ready, || left.get() > 0, reaper);
        assert_eq!(format!("{result:?}"), expected);
        let handed = handed.is_some_and(|server: mpsc::Receiver<Fake>| server.recv().is_ok());
        assert_eq!(handed, result.is_ok(), "{expected}");
        assert_eq!(logged.iter().collect::<String>(), operations, "{expected}");
    }
}
