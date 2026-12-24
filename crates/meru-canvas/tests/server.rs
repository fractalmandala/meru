//! The canvas server for real: these tests start the personal Doop from `apps/doop` (built with
//! `bun run build`) with Node, on a free port and a temporary data folder. No part is faked.

#![allow(clippy::disallowed_methods)]
// Signals to the real server process: `kill` and `killpg` from libc.
#![allow(unsafe_code)]

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use meru_canvas::{DoopServer, Options, check_doop_dir, find_node, resolve_doop_dir};

/// A fresh data folder under the system's temporary folder.
fn data_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("meru-canvas-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn options(name: &str) -> Options {
    Options {
        doop_dir: resolve_doop_dir(None).expect("the personal Doop in apps/doop"),
        node: find_node().expect("a Node 26.15.1 or newer"),
        data_dir: data_dir(name),
        parent_pid: std::process::id(),
        ready_timeout: Duration::from_secs(90),
    }
}

/// Whether a process with id `pid` exists.
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(libc::pid_t::try_from(pid).unwrap(), 0) == 0 }
}

/// Whether a process group `pgid` has any process left.
fn group_alive(pgid: u32) -> bool {
    // SAFETY: signal 0 only checks that the group exists.
    unsafe { libc::killpg(libc::pid_t::try_from(pgid).unwrap(), 0) == 0 }
}

/// One raw GET to `host:port`, returning the head of the answer.
fn get_head(host: IpAddr, port: u16, path: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect_timeout(&(host, port).into(), Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw);
    Ok(text.split("\r\n\r\n").next().unwrap_or("").to_owned())
}

/// This Mac's address on the local network, when it has one.
fn lan_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // A UDP "connect" sends nothing; it only picks the outgoing interface.
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[test]
fn starts_answers_on_loopback_only_and_keeps_project_canvases() {
    let options = options("ready");
    let started = Instant::now();
    let server = DoopServer::start(&options, |_| {}).expect("the canvas server starts");
    eprintln!(
        "canvas server ready on port {} after {:?}",
        server.port(),
        started.elapsed()
    );
    assert!(server.is_running());

    // B3: it answers on 127.0.0.1 ...
    let head = get_head(
        "127.0.0.1".parse().unwrap(),
        server.port(),
        "/api/locale-config",
    )
    .expect("loopback answers");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    // ... and not on the network address of this Mac.
    match lan_address() {
        Some(lan) => {
            let outside = get_head(lan, server.port(), "/api/locale-config");
            assert!(
                outside.is_err(),
                "the server answered on {lan}: {outside:?}"
            );
        }
        None => eprintln!("no network address on this Mac: the outside check was skipped"),
    }

    // B20 through Meru: the secret signs the owner in and goes on to `next`.
    let client = server.client();
    let sign_in = client.sign_in_url("/c/abc");
    let path = sign_in.trim_start_matches(&client.base_url());
    let head = get_head("127.0.0.1".parse().unwrap(), server.port(), path).unwrap();
    assert!(head.starts_with("HTTP/1.1 302"), "{head}");
    assert!(head.contains("Location: /c/abc"), "{head}");
    assert!(
        head.contains("Set-Cookie: better-auth.session_token="),
        "{head}"
    );

    // B12, B14: a project canvas is made once, then found again by its id.
    let made = client.ensure_canvas(None, "fracta").expect("a new canvas");
    assert_eq!(made.name.as_deref(), Some("fracta"));
    let again = client
        .ensure_canvas(Some(&made.id), "fracta")
        .expect("the same canvas");
    assert_eq!(again.id, made.id);
    assert_eq!(again.name.as_deref(), Some("fracta"));
    // A remembered id that the server no longer has gives a new canvas.
    assert_eq!(client.canvas("no-such-canvas").unwrap(), None);
    let fresh = client
        .ensure_canvas(Some("no-such-canvas"), "fracta")
        .expect("a replacement canvas");
    assert_ne!(fresh.id, made.id);

    // B18: the data lives in the data folder that Meru gave.
    let files: Vec<_> = std::fs::read_dir(&options.data_dir)
        .expect("the data folder exists")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    eprintln!("data folder: {files:?}");
    assert!(files.iter().any(|f| f == "owner-password"), "{files:?}");

    let pid = server.pid();
    drop(server);
    assert!(!alive(pid));
    let _ = std::fs::remove_dir_all(&options.data_dir);
}

#[test]
fn drop_stops_the_whole_process_group() {
    let options = options("drop");
    let server = DoopServer::start(&options, |_| {}).expect("the canvas server starts");
    let pid = server.pid();
    assert!(alive(pid) && group_alive(pid));
    let stopped = Instant::now();
    drop(server);
    eprintln!("stopped in {:?}", stopped.elapsed());
    assert!(!alive(pid), "the server process is still there");
    assert!(
        !group_alive(pid),
        "a process of the server's group is still there"
    );
    let _ = std::fs::remove_dir_all(&options.data_dir);
}

#[test]
fn server_stops_when_its_parent_is_gone() {
    // A real process plays Meru: the server watches it through `MERU_PARENT_PID`.
    let mut parent = std::process::Command::new("/bin/sleep")
        .arg("600")
        .spawn()
        .expect("sleep starts");
    let mut options = options("parent");
    options.parent_pid = parent.id();
    let (exited, exit) = mpsc::channel();
    let server = DoopServer::start(&options, move |log| {
        let _ = exited.send(log);
    })
    .expect("the canvas server starts");
    let pid = server.pid();
    parent.kill().unwrap();
    parent.wait().unwrap();
    let gone = Instant::now();
    let log = exit
        .recv_timeout(Duration::from_secs(10))
        .expect("the server stops within a few seconds of its parent");
    eprintln!("server gone {:?} after its parent", gone.elapsed());
    assert!(gone.elapsed() < Duration::from_secs(8));
    assert!(!server.is_running());
    assert!(
        log.iter()
            .any(|l| l.contains("parent") && l.contains("gone")),
        "{log:?}"
    );
    drop(server);
    assert!(!alive(pid));
    let _ = std::fs::remove_dir_all(&options.data_dir);
}

#[test]
fn a_killed_server_is_reported_with_its_log() {
    let options = options("killed");
    let (exited, exit) = mpsc::channel();
    let server = DoopServer::start(&options, move |log| {
        let _ = exited.send(log);
    })
    .expect("the canvas server starts");
    // SAFETY: the test kills the server it started.
    unsafe {
        libc::kill(libc::pid_t::try_from(server.pid()).unwrap(), libc::SIGKILL);
    }
    let log = exit
        .recv_timeout(Duration::from_secs(5))
        .expect("the exit is reported");
    assert!(
        log.iter().any(|l| l.contains("doop server")),
        "the start lines are kept: {log:?}"
    );
    assert!(
        log.last()
            .is_some_and(|l| l.contains("the canvas server exited")),
        "{log:?}"
    );
    assert!(!server.is_running());
    drop(server);
    let _ = std::fs::remove_dir_all(&options.data_dir);
}

#[test]
fn wrong_doop_folders_give_clear_errors() {
    let missing = Path::new("/tmp/meru-canvas-no-such-doop");
    let error = resolve_doop_dir(Some(missing)).unwrap_err();
    assert!(
        error.message.contains("/tmp/meru-canvas-no-such-doop"),
        "{error}"
    );
    assert!(error.message.contains("server/index.ts"), "{error}");

    // A Doop folder without the built web app.
    let unbuilt = data_dir("unbuilt");
    std::fs::create_dir_all(unbuilt.join("server")).unwrap();
    std::fs::write(unbuilt.join("server").join("index.ts"), "").unwrap();
    let error = check_doop_dir(&unbuilt).unwrap_err();
    assert!(error.message.contains("bun run build"), "{error}");

    let mut options = options("wrong");
    options.doop_dir = unbuilt.clone();
    let error = DoopServer::start(&options, |_| {}).unwrap_err();
    assert!(error.message.contains("bun run build"), "{error}");
    let _ = std::fs::remove_dir_all(&unbuilt);

    // The real folder passes.
    check_doop_dir(&resolve_doop_dir(None).unwrap()).unwrap();
}

#[test]
fn a_server_that_exits_while_starting_gives_its_log() {
    // The real server on a data folder whose database folder (`pg`) is a file: it cannot open
    // its database and exits before it answers.
    let options = options("blocked");
    std::fs::create_dir_all(&options.data_dir).unwrap();
    std::fs::write(options.data_dir.join("pg"), "not a database").unwrap();
    let error = DoopServer::start(&options, |_| {}).unwrap_err();
    eprintln!("{error}\n{}", error.log.join("\n"));
    assert!(
        error.message.contains("stopped while it started"),
        "{error}"
    );
    assert!(!error.log.is_empty(), "the server's own lines are kept");
    let _ = std::fs::remove_dir_all(&options.data_dir);
}

#[test]
fn a_data_folder_that_cannot_be_made_is_an_error() {
    let mut options = options("nofolder");
    std::fs::write(&options.data_dir, "not a folder").unwrap();
    options.data_dir = options.data_dir.join("inside");
    let error = DoopServer::start(&options, |_| {}).unwrap_err();
    assert!(error.message.contains("could not be made"), "{error}");
    let _ = std::fs::remove_file(options.data_dir.parent().unwrap());
}
