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

use meru_canvas::{DoopServer, Options, SECRET_DIR, check_doop_dir, find_node, resolve_doop_dir};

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

/// One raw request to `127.0.0.1:port` with `Connection: close`: the status code and the body.
fn call(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> std::io::Result<(u16, Vec<u8>)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(120)))?;
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
         Content-Length: {}\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(raw.len());
    let status_line = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    Ok((status, raw[(split + 4).min(raw.len())..].to_vec()))
}

/// The processes of group `pgid` that still run (zombies that wait to be reaped do not count):
/// `(pid, command name)`.
fn group_members(pgid: u32) -> Vec<(u32, String)> {
    let listed = std::process::Command::new("pgrep")
        .args(["-g", &pgid.to_string()])
        .output()
        .expect("pgrep runs");
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .filter_map(|pid| {
            let ps = std::process::Command::new("ps")
                .args(["-o", "stat=,comm=", "-p", &pid.to_string()])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
            let (stat, name) = text.split_once(char::is_whitespace)?;
            (!stat.starts_with('Z')).then(|| (pid, name.trim().to_owned()))
        })
        .collect()
}

/// Whether a command name is a Chrome (the browser that renders frame screenshots).
fn is_chrome(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("chrom") || name.contains("chrome")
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

/// B4: dropping the server stops its whole process group, also the Chrome that the server starts
/// for a frame screenshot (B27, B28). The test takes a real screenshot first, so that Chrome runs
/// in the server's group when the server is dropped.
#[test]
fn drop_stops_the_whole_process_group() {
    let options = options("drop");
    let server = DoopServer::start(&options, |_| {}).expect("the canvas server starts");
    let pid = server.pid();
    assert!(alive(pid) && group_alive(pid));

    // A canvas, a frame in it, and the frame's screenshot, all with Meru's secret.
    let canvas = server
        .client()
        .create_canvas("drop")
        .expect("a canvas is made");
    let bearer = format!("Bearer {}", server.secret());
    let (status, body) = call(
        server.port(),
        "POST",
        &format!(
            "/api/v1/canvases/{}/frames?name=Card&width=320&height=200",
            canvas.id
        ),
        &[("Authorization", &bearer), ("Content-Type", "text/html")],
        r#"<div style="padding:24px;font:16px system-ui;background:#fde"><h1>Card</h1></div>"#,
    )
    .expect("the frame API answers");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert_eq!(status, 201, "{body}");
    let frame: serde_json::Value = serde_json::from_str(&body).expect("a frame as JSON");
    let frame_id = frame["frame"]["id"]
        .as_str()
        .expect("the frame's id")
        .to_owned();
    let shot_started = Instant::now();
    let (status, png) = call(
        server.port(),
        "GET",
        &format!("/api/frames/{frame_id}/screenshot.png"),
        &[("Authorization", &bearer)],
        "",
    )
    .expect("the screenshot route answers");
    eprintln!(
        "screenshot: HTTP {status}, {} bytes, in {:?}",
        png.len(),
        shot_started.elapsed()
    );
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&png));
    assert!(png.starts_with(b"\x89PNG"), "a PNG");

    let members = group_members(pid);
    eprintln!("the server's group before the drop: {members:?}");
    let chromes: Vec<u32> = (members.iter())
        .filter(|(_, name)| is_chrome(name))
        .map(|(pid, _)| *pid)
        .collect();
    assert!(
        !chromes.is_empty(),
        "the server's Chrome runs in its group: {members:?}"
    );

    let stopped = Instant::now();
    drop(server);
    eprintln!("stopped in {:?}", stopped.elapsed());
    assert!(!alive(pid), "the server process is still there");
    let left = group_members(pid);
    assert!(
        left.is_empty(),
        "processes of the server's group are still there: {left:?}"
    );
    let chromes_left: Vec<u32> = chromes.into_iter().filter(|&pid| alive(pid)).collect();
    // A Chrome that is gone may still wait as a zombie for its new parent: only a running one
    // counts.
    let running: Vec<u32> = (chromes_left.iter().copied())
        .filter(|pid| {
            std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .is_ok_and(|o| {
                    let stat = String::from_utf8_lossy(&o.stdout);
                    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
                })
        })
        .collect();
    assert!(running.is_empty(), "Chrome processes left: {running:?}");
    let _ = std::fs::remove_dir_all(&options.data_dir);
}

/// B20 (fix round 1): Meru hands the secret over in a private file that the server deletes at
/// boot. It is not in the server's environment or arguments, and it still signs Meru in.
#[test]
fn the_secret_goes_over_in_a_file_and_nowhere_else() {
    let options = options("secret");
    let server = DoopServer::start(&options, |_| {}).expect("the canvas server starts");
    let secret = server.secret().to_owned();

    // The environment and the arguments of the server, as `ps` shows them to any process of
    // this user: the file's name, never the secret.
    let ps = std::process::Command::new("ps")
        .args(["eww", "-o", "command=", "-p", &server.pid().to_string()])
        .output()
        .expect("ps runs");
    let shown = String::from_utf8_lossy(&ps.stdout);
    assert!(
        shown.contains("MERU_DOOP_SECRET_FILE="),
        "ps shows the environment: {shown}"
    );
    assert!(!shown.contains(&secret), "the secret is in `ps eww`");
    assert!(!shown.contains("MERU_DOOP_SECRET="), "{shown}");
    assert!(
        !server.log_tail().iter().any(|l| l.contains(&secret)),
        "the secret is in the log"
    );

    // The file is gone, and its folder is private.
    let folder = options.data_dir.join(SECRET_DIR);
    let left: Vec<_> = std::fs::read_dir(&folder)
        .expect("the start folder exists")
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .collect();
    assert!(
        left.is_empty(),
        "files left in {}: {left:?}",
        folder.display()
    );
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{mode:o}");
    }
    // The server deleted it itself: Meru did not have to.
    assert!(
        !server
            .log_tail()
            .iter()
            .any(|l| l.contains("left its secret file")),
        "{:?}",
        server.log_tail()
    );

    // The secret still works: Meru makes and finds a canvas with it.
    let client = server.client();
    let made = client
        .create_canvas("secret")
        .expect("a canvas with the secret");
    let found = client.canvas(&made.id).expect("the server answers");
    assert_eq!(found.map(|c| c.id), Some(made.id));
    // ... and another value does not.
    let (status, _) = call(
        server.port(),
        "POST",
        "/meru/canvases",
        &[
            ("Authorization", &format!("Bearer {}", "0".repeat(64))),
            ("Content-Type", "application/json"),
        ],
        r#"{"name":"intruder"}"#,
    )
    .unwrap();
    assert_ne!(status, 200, "a wrong secret made a canvas");

    drop(server);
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
