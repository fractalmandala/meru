//! The canvas server of Meru: the personal Doop (`apps/doop`), started by Meru and shown in the
//! canvas window.
//!
//! - [`resolve_doop_dir`] finds the Doop folder, [`find_node`] a Node that is new enough.
//! - [`DoopServer::start`] starts `node server/index.ts` in its own process group on a free port of
//!   `127.0.0.1`, with a fresh secret in a private file, the data folder and Meru's process id (the
//!   server stops by itself when that process is gone). It waits until the server answers, keeps the last
//!   [`LOG_LINES`] lines of its output, and stops the whole process group when it is dropped.
//! - [`DoopClient`] makes and checks canvases through the server's `/meru/canvases` routes and
//!   builds the sign-in address that the canvas window loads.
//!
//! The start contract is Doop's (`server/meruEnv.ts`, `server/meru.ts`): `MERU_DOOP_PORT`,
//! `MERU_DOOP_DATA`, `MERU_DOOP_SECRET_FILE`, `MERU_PARENT_PID`, with `NODE_ENV=production`. The
//! secret is never in the server's environment or arguments: the server reads the file and
//! deletes it at boot ([`write_secret_file`]).

mod http;

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How many lines of the server's output are kept for the error page.
pub const LOG_LINES: usize = 200;

/// The oldest Node that Doop runs on (`apps/doop/package.json`, `engines.node`).
pub const MIN_NODE: (u32, u32, u32) = (26, 15, 1);

/// The personal Doop in the source checkout; the last place [`resolve_doop_dir`] looks.
pub const DEV_DOOP_DIR: &str = "/Users/amrit/fractaldesign/apps/doop";

/// How long [`DoopServer::start`] waits for the server to answer by default.
pub const READY_TIMEOUT: Duration = Duration::from_secs(60);

/// The folder in the data folder that holds the secret file between the start and the moment the
/// server reads it (see [`write_secret_file`]).
pub const SECRET_DIR: &str = "meru-start";

/// How long a stopped server gets to close its database before the group is killed.
const STOP_GRACE: Duration = Duration::from_secs(4);

/// Why the canvas server could not start: a message for the user and the last lines of the
/// server's output (empty when it never ran).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartError {
    /// What went wrong, in one or two sentences.
    pub message: String,
    /// The last lines that the server wrote before it failed.
    pub log: Vec<String>,
}

impl StartError {
    fn new(message: impl Into<String>) -> StartError {
        StartError {
            message: message.into(),
            log: Vec::new(),
        }
    }
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StartError {}

/// Finds the Doop folder: `configured` (the `canvas.doopPath` setting), then the `MERU_DOOP_DIR`
/// environment variable, then `Contents/Resources/doop` of the app bundle, then [`DEV_DOOP_DIR`].
///
/// A folder that the setting or the environment names is used as it is, so a wrong setting shows
/// an error instead of a silent fallback.
///
/// # Errors
///
/// Returns an error when no folder is found, or the chosen folder is not a built Doop (see
/// [`check_doop_dir`]).
pub fn resolve_doop_dir(configured: Option<&Path>) -> Result<PathBuf, StartError> {
    let named = configured
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os("MERU_DOOP_DIR")
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
        });
    if let Some(dir) = named {
        check_doop_dir(&dir)?;
        return Ok(dir);
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(contents) = exe.parent().and_then(Path::parent)
    {
        candidates.push(contents.join("Resources").join("doop"));
    }
    candidates.push(PathBuf::from(DEV_DOOP_DIR));
    let found = candidates
        .iter()
        .find(|dir| dir.join("server").join("index.ts").is_file());
    let Some(dir) = found else {
        let looked: Vec<String> = candidates.iter().map(|d| d.display().to_string()).collect();
        return Err(StartError::new(format!(
            "The canvas (the personal Doop) was not found. Meru looked in {}. Set \
             \"canvas.doopPath\" in Meru's settings file to the Doop folder.",
            looked.join(", ")
        )));
    };
    check_doop_dir(dir)?;
    Ok(dir.clone())
}

/// Checks that `dir` is a Doop folder with a built web app.
///
/// # Errors
///
/// Returns an error when `server/index.ts` or the built web app (`dist/index.html`) is missing.
pub fn check_doop_dir(dir: &Path) -> Result<(), StartError> {
    if !dir.join("server").join("index.ts").is_file() {
        return Err(StartError::new(format!(
            "The canvas (the personal Doop) was not found at {}: server/index.ts is missing.",
            dir.display()
        )));
    }
    if !dir.join("dist").join("index.html").is_file() {
        return Err(StartError::new(format!(
            "The canvas web app is not built in {}. Run `bun run build` in that folder, then \
             try again.",
            dir.display()
        )));
    }
    Ok(())
}

/// Parses the output of `node --version` (`v26.15.1`).
#[must_use]
pub fn parse_node_version(text: &str) -> Option<(u32, u32, u32)> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut parts = text.split('.');
    let mut next = || parts.next()?.trim().parse::<u32>().ok();
    Some((next()?, next()?, next()?))
}

/// The version of the Node at `node`, from `node --version`; `None` when it does not run.
fn node_version(node: &Path) -> Option<(u32, u32, u32)> {
    let output = Command::new(node)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_node_version(&String::from_utf8_lossy(&output.stdout))
}

/// Finds a Node that is at least [`MIN_NODE`]: the one that `meru-design` finds (`MERU_NODE`,
/// `PATH`, the login shell), then the Homebrew and `/usr/local` ones.
///
/// # Errors
///
/// Returns an error that names what was found when no Node is new enough, or none is found.
pub fn find_node() -> Result<PathBuf, StartError> {
    let mut candidates: Vec<PathBuf> = meru_design::resolve_node().into_iter().collect();
    for fallback in ["/opt/homebrew/bin/node", "/usr/local/bin/node"] {
        let path = PathBuf::from(fallback);
        if path.is_file() && !candidates.contains(&path) {
            candidates.push(path);
        }
    }
    let mut seen = Vec::new();
    for node in candidates {
        match node_version(&node) {
            Some(version) if version >= MIN_NODE => return Ok(node),
            Some((a, b, c)) => seen.push(format!("{a}.{b}.{c} at {}", node.display())),
            None => seen.push(format!("a Node that does not run at {}", node.display())),
        }
    }
    let (a, b, c) = MIN_NODE;
    Err(StartError::new(if seen.is_empty() {
        format!(
            "Node was not found. The canvas needs Node {a}.{b}.{c} or newer (for example \
             `brew install node`)."
        )
    } else {
        format!(
            "The canvas needs Node {a}.{b}.{c} or newer; Meru found {}.",
            seen.join(", ")
        )
    }))
}

/// A random secret of 64 hex digits for the server (see [`write_secret_file`]).
fn new_secret() -> String {
    random_hex(32)
}

/// `len` random bytes from the system's random source, as `2 * len` hex digits: the server's
/// secret, and the nonce of Meru's own pages in the canvas window.
#[must_use]
pub fn random_hex(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    let random = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    if random.is_err() {
        // No `/dev/urandom` (not a Unix system): the standard library's hasher keys come from the
        // system's random source.
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u128(Instant::now().elapsed().as_nanos());
            let n = chunk.len();
            chunk.copy_from_slice(&hasher.finish().to_le_bytes()[..n]);
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes `secret` into a new file in `<data_dir>/meru-start` ([`SECRET_DIR`]) for
/// `MERU_DOOP_SECRET_FILE`, and returns its path.
///
/// The folder is made (or set) to mode `0700`, and the file is made with mode `0600` in the same
/// call that creates it (`O_CREAT | O_EXCL`), so no moment exists when another user could read
/// it, and an existing file is never written through. The server deletes the file when it reads
/// it; [`DoopServer`] deletes it too if the server never did.
///
/// # Errors
///
/// Returns an error when the folder or the file cannot be made or written.
pub fn write_secret_file(data_dir: &Path, secret: &str) -> Result<PathBuf, StartError> {
    use std::io::Write;
    let dir = data_dir.join(SECRET_DIR);
    let failed = |e: std::io::Error| {
        StartError::new(format!(
            "The canvas server's start file could not be made in {}: {e}",
            dir.display()
        ))
    };
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        folder.mode(0o700);
        folder.create(&dir).map_err(failed)?;
        // A folder that was there already keeps its mode: make it private too.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(failed)?;
    }
    #[cfg(not(unix))]
    folder.create(&dir).map_err(failed)?;
    let path = dir.join(format!("secret-{}", random_hex(8)));
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.mode(0o600);
    }
    let mut file = file.open(&path).map_err(failed)?;
    if let Err(e) = file
        .write_all(secret.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(failed(e));
    }
    Ok(path)
}

/// A port on `127.0.0.1` that nothing listens on right now.
fn free_port() -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

/// The last [`LOG_LINES`] lines of the server's output, shared with the reader threads.
type Log = Arc<Mutex<VecDeque<String>>>;

fn push_line(log: &Log, line: String) {
    let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
    if log.len() == LOG_LINES {
        log.pop_front();
    }
    log.push_back(line);
}

fn snapshot(log: &Log) -> Vec<String> {
    let log = log.lock().unwrap_or_else(PoisonError::into_inner);
    log.iter().cloned().collect()
}

/// How to start the canvas server.
#[derive(Debug, Clone)]
pub struct Options {
    /// The Doop folder (see [`resolve_doop_dir`]).
    pub doop_dir: PathBuf,
    /// The Node to run it with (see [`find_node`]).
    pub node: PathBuf,
    /// The folder for the database and the uploads (`MERU_DOOP_DATA`).
    pub data_dir: PathBuf,
    /// The process whose end stops the server (`MERU_PARENT_PID`); Meru's own id.
    pub parent_pid: u32,
    /// How long to wait for the server to answer.
    pub ready_timeout: Duration,
}

impl Options {
    /// Options for Meru: the Doop folder from `configured` (see [`resolve_doop_dir`]), a Node from
    /// [`find_node`], the data folder `data_dir`, and this process as the parent.
    ///
    /// # Errors
    ///
    /// Returns the error of [`resolve_doop_dir`] or [`find_node`].
    pub fn for_meru(configured: Option<&Path>, data_dir: PathBuf) -> Result<Options, StartError> {
        Ok(Options {
            doop_dir: resolve_doop_dir(configured)?,
            node: find_node()?,
            data_dir,
            parent_pid: std::process::id(),
            ready_timeout: READY_TIMEOUT,
        })
    }
}

/// A running canvas server. Dropping it stops the server and everything it started.
pub struct DoopServer {
    child: Arc<Mutex<Child>>,
    pid: u32,
    port: u16,
    secret: String,
    /// The secret file of the start; the server deletes it at boot, [`Self::stop`] if it did not.
    secret_file: PathBuf,
    log: Log,
    /// Set once Meru stops the server itself: the watcher then does not report an exit.
    stopping: Arc<AtomicBool>,
    readers: Vec<JoinHandle<()>>,
    watcher: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for DoopServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DoopServer")
            .field("pid", &self.pid)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// What [`DoopServer::start`] tries again: the server exited before it answered because another
/// program took the port in the meantime.
const PORT_TRIES: usize = 3;

impl DoopServer {
    /// Starts the canvas server and waits until `GET /api/locale-config` answers.
    ///
    /// `on_exit` runs on a background thread, with the last lines of the output, if the server
    /// exits later while Meru did not stop it (it crashed or was killed).
    ///
    /// # Errors
    ///
    /// Returns an error with the last lines of the output when the server cannot be spawned, exits
    /// before it answers, or does not answer within [`Options::ready_timeout`].
    pub fn start(
        options: &Options,
        on_exit: impl FnOnce(Vec<String>) + Send + 'static,
    ) -> Result<DoopServer, StartError> {
        check_doop_dir(&options.doop_dir)?;
        std::fs::create_dir_all(&options.data_dir).map_err(|e| {
            StartError::new(format!(
                "The canvas data folder {} could not be made: {e}",
                options.data_dir.display()
            ))
        })?;
        let mut tries = 0;
        loop {
            tries += 1;
            let port = free_port().map_err(|e| {
                StartError::new(format!("No free port on 127.0.0.1 was found: {e}"))
            })?;
            match DoopServer::spawn(options, port)?.wait_ready(options.ready_timeout) {
                Ok(mut server) => {
                    server.watch(on_exit);
                    return Ok(server);
                }
                Err(error)
                    if tries < PORT_TRIES && error.log.iter().any(|l| l.contains("EADDRINUSE")) => {
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Spawns `node server/index.ts` in its own process group, with readers for its output.
    fn spawn(options: &Options, port: u16) -> Result<DoopServer, StartError> {
        let secret = new_secret();
        let secret_file = write_secret_file(&options.data_dir, &secret)?;
        let mut command = Command::new(&options.node);
        command
            .arg(Path::new("server").join("index.ts"))
            .current_dir(&options.doop_dir)
            .env("NODE_ENV", "production")
            .env("MERU_DOOP_PORT", port.to_string())
            .env("MERU_DOOP_DATA", &options.data_dir)
            .env("MERU_DOOP_SECRET_FILE", &secret_file)
            // A secret in Meru's own environment would be the server's too (`ps eww`).
            .env_remove("MERU_DOOP_SECRET")
            .env("MERU_PARENT_PID", options.parent_pid.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                let _ = std::fs::remove_file(&secret_file);
                return Err(StartError::new(format!(
                    "The canvas server could not be started with {}: {e}",
                    options.node.display()
                )));
            }
        };
        let log: Log = Arc::new(Mutex::new(VecDeque::new()));
        let mut readers = Vec::new();
        let streams: [Option<Box<dyn Read + Send>>; 2] = [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>),
        ];
        for stream in streams.into_iter().flatten() {
            let log = Arc::clone(&log);
            let reader = std::thread::Builder::new()
                .name("meru-canvas-log".to_owned())
                .spawn(move || {
                    for line in BufReader::new(stream).lines() {
                        let Ok(line) = line else {
                            break;
                        };
                        push_line(&log, line);
                    }
                });
            if let Ok(reader) = reader {
                readers.push(reader);
            }
        }
        Ok(DoopServer {
            pid: child.id(),
            child: Arc::new(Mutex::new(child)),
            port,
            secret,
            secret_file,
            log,
            stopping: Arc::new(AtomicBool::new(false)),
            readers,
            watcher: None,
        })
    }

    /// Waits until the server answers; stops it and returns the error when it exits first or does
    /// not answer within `timeout`.
    fn wait_ready(mut self, timeout: Duration) -> Result<DoopServer, StartError> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.exit_status() {
                self.settle_readers();
                return Err(StartError {
                    message: format!("The canvas server stopped while it started ({status})."),
                    log: self.log_tail(),
                });
            }
            let probe = http::request(
                self.port,
                "GET",
                "/api/locale-config",
                None,
                None,
                Duration::from_secs(2),
            );
            if probe.is_ok_and(|r| r.status == 200) {
                // The server read and deleted the file at boot; a server that did not gets no
                // second chance to leave the secret on disk.
                if self.secret_file.exists() {
                    let _ = std::fs::remove_file(&self.secret_file);
                    push_line(
                        &self.log,
                        "[meru] the canvas server left its secret file; Meru deleted it".to_owned(),
                    );
                }
                return Ok(self);
            }
            if Instant::now() >= deadline {
                self.stop();
                return Err(StartError {
                    message: format!(
                        "The canvas server did not answer within {} seconds.",
                        timeout.as_secs()
                    ),
                    log: self.log_tail(),
                });
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// Gives the reader threads a moment to take the last lines of a process that exited.
    fn settle_readers(&mut self) {
        let deadline = Instant::now() + Duration::from_millis(500);
        while self.readers.iter().any(|r| !r.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The exit status when the server process has exited (it is reaped then).
    fn exit_status(&self) -> Option<std::process::ExitStatus> {
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        child.try_wait().ok().flatten()
    }

    /// Starts the thread that reports an exit that Meru did not ask for.
    fn watch(&mut self, on_exit: impl FnOnce(Vec<String>) + Send + 'static) {
        let child = Arc::clone(&self.child);
        let stopping = Arc::clone(&self.stopping);
        let log = Arc::clone(&self.log);
        let watcher = std::thread::Builder::new()
            .name("meru-canvas-watch".to_owned())
            .spawn(move || {
                let status = loop {
                    std::thread::sleep(Duration::from_millis(250));
                    if stopping.load(Ordering::Acquire) {
                        return;
                    }
                    let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Ok(Some(status)) = child.try_wait() {
                        break status;
                    }
                };
                // The last lines arrive just after the exit.
                std::thread::sleep(Duration::from_millis(300));
                if stopping.load(Ordering::Acquire) {
                    return;
                }
                push_line(&log, format!("[meru] the canvas server exited ({status})"));
                on_exit(snapshot(&log));
            });
        self.watcher = watcher.ok();
    }

    /// The process id of the server (also its process group id).
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The port on `127.0.0.1` that the server listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The secret that signs the owner in and authorizes Meru's API calls.
    #[must_use]
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// The last lines of the server's output.
    #[must_use]
    pub fn log_tail(&self) -> Vec<String> {
        snapshot(&self.log)
    }

    /// Whether the server process is still running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.exit_status().is_none()
    }

    /// A client for the server's `/meru` routes.
    #[must_use]
    pub fn client(&self) -> DoopClient {
        DoopClient {
            port: self.port,
            secret: self.secret.clone(),
        }
    }

    /// Stops the server: `SIGTERM` to its process group (Doop closes its database), then
    /// `SIGKILL` to whatever is left after a few seconds. Does nothing the second time.
    pub fn stop(&mut self) {
        if self.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(unix)]
        {
            let group = libc::pid_t::try_from(self.pid).unwrap_or(0);
            if group > 0 {
                signal_group(group, libc::SIGTERM);
                let deadline = Instant::now() + STOP_GRACE;
                while child.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                }
                // Children of the server (a browser for screenshots) go too, even when the
                // server itself has exited.
                signal_group(group, libc::SIGKILL);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        drop(child);
        // A server that stopped before it read its secret file leaves it behind.
        let _ = std::fs::remove_file(&self.secret_file);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

/// Sends `signal` to the process group `group` that the server leads.
#[cfg(unix)]
fn signal_group(group: libc::pid_t, signal: libc::c_int) {
    // SAFETY: `killpg` only delivers a signal and reads no memory. The group is the one the server
    // leads (`process_group(0)`), so nothing outside it is touched.
    #[allow(unsafe_code, reason = "stop the canvas server's process group")]
    unsafe {
        libc::killpg(group, signal);
    }
}

impl Drop for DoopServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A canvas of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    /// The canvas id; the canvas page is `/c/<id>`.
    pub id: String,
    /// The canvas name, when the server gave it.
    pub name: Option<String>,
}

/// Talks to a running canvas server as its owner. Cheap to clone; every call blocks.
#[derive(Clone)]
pub struct DoopClient {
    port: u16,
    secret: String,
}

impl std::fmt::Debug for DoopClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DoopClient")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// How long one API call may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(15);

impl DoopClient {
    /// The server's address, `http://127.0.0.1:<port>`.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The address that signs the owner in and then shows `next` (a path such as `/c/<id>`).
    #[must_use]
    pub fn sign_in_url(&self, next: &str) -> String {
        format!(
            "{}/meru/sign-in?secret={}&next={}",
            self.base_url(),
            http::encode(&self.secret),
            http::encode(next)
        )
    }

    /// Makes a new canvas called `name`.
    ///
    /// # Errors
    ///
    /// Returns an error when the server cannot be reached or does not answer with a canvas.
    pub fn create_canvas(&self, name: &str) -> Result<Canvas, String> {
        let body = serde_json::json!({ "name": name }).to_string();
        let response = http::request(
            self.port,
            "POST",
            "/meru/canvases",
            Some(&self.secret),
            Some(&body),
            CALL_TIMEOUT,
        )
        .map_err(|e| format!("The canvas server could not be reached: {e}"))?;
        if response.status != 200 {
            return Err(format!(
                "The canvas server did not make the canvas (HTTP {}): {}",
                response.status,
                response.body.trim()
            ));
        }
        let mut canvas = parse_canvas(&response.body)?;
        canvas.name.get_or_insert_with(|| name.to_owned());
        Ok(canvas)
    }

    /// The canvas `id`; `None` when the server does not have it (any more).
    ///
    /// # Errors
    ///
    /// Returns an error when the server cannot be reached or answers with an error.
    pub fn canvas(&self, id: &str) -> Result<Option<Canvas>, String> {
        let path = format!("/meru/canvases/{}", http::encode(id));
        let response = http::request(
            self.port,
            "GET",
            &path,
            Some(&self.secret),
            None,
            CALL_TIMEOUT,
        )
        .map_err(|e| format!("The canvas server could not be reached: {e}"))?;
        match response.status {
            200 => parse_canvas(&response.body).map(Some),
            404 => Ok(None),
            status => Err(format!(
                "The canvas server could not look up the canvas (HTTP {status}): {}",
                response.body.trim()
            )),
        }
    }

    /// The project canvas: `remembered` when the server still has it, else a new canvas called
    /// `name`.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Self::canvas`] or [`Self::create_canvas`].
    pub fn ensure_canvas(&self, remembered: Option<&str>, name: &str) -> Result<Canvas, String> {
        if let Some(id) = remembered.filter(|id| !id.is_empty())
            && let Some(canvas) = self.canvas(id)?
        {
            return Ok(canvas);
        }
        self.create_canvas(name)
    }
}

/// Reads `{id, name?}` from a `/meru/canvases` answer.
fn parse_canvas(body: &str) -> Result<Canvas, String> {
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("The canvas server's answer could not be read: {e}"))?;
    let id = json
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "The canvas server's answer has no canvas id.".to_owned())?;
    let name = json
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Ok(Canvas {
        id: id.to_owned(),
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_versions_parse() {
        assert_eq!(parse_node_version("v26.15.1\n"), Some((26, 15, 1)));
        assert_eq!(parse_node_version("20.11.0"), Some((20, 11, 0)));
        assert_eq!(parse_node_version("v26"), None);
        assert_eq!(parse_node_version(""), None);
        assert!(parse_node_version("v26.15.1").unwrap() >= MIN_NODE);
        assert!(parse_node_version("v26.15.0").unwrap() < MIN_NODE);
        assert!(parse_node_version("v25.99.99").unwrap() < MIN_NODE);
    }

    #[test]
    fn secrets_are_long_and_differ() {
        let (a, b) = (new_secret(), new_secret());
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn random_values_have_their_length() {
        for len in [1, 8, 13, 16, 32] {
            let value = random_hex(len);
            assert_eq!(value.len(), 2 * len);
            assert!(value.chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert_ne!(random_hex(16), random_hex(16));
    }

    /// The secret file is made private in the call that creates it, next to other ones.
    #[cfg(unix)]
    #[test]
    fn secret_files_are_private_and_new() {
        use std::os::unix::fs::PermissionsExt;
        let data = std::env::temp_dir().join(format!("meru-canvas-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let first = write_secret_file(&data, "abc").unwrap();
        let second = write_secret_file(&data, "def").unwrap();
        assert_ne!(first, second);
        assert_eq!(first.parent(), Some(data.join(SECRET_DIR).as_path()));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "abc");
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&first), 0o600);
        assert_eq!(mode(&data.join(SECRET_DIR)), 0o700);
        // A folder that was open to others is made private again.
        std::fs::set_permissions(
            data.join(SECRET_DIR),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let third = write_secret_file(&data, "ghi").unwrap();
        assert_eq!(mode(&data.join(SECRET_DIR)), 0o700);
        assert_eq!(mode(&third), 0o600);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn canvas_answers_parse() {
        let canvas = parse_canvas(r#"{"id":"RZWhJ0R8Kp","url":"/c/RZWhJ0R8Kp"}"#).unwrap();
        assert_eq!(canvas.id, "RZWhJ0R8Kp");
        assert_eq!(canvas.name, None);
        let named = parse_canvas(r#"{"id":"a","name":"fracta"}"#).unwrap();
        assert_eq!(named.name.as_deref(), Some("fracta"));
        assert!(parse_canvas(r#"{"error":"forbidden"}"#).is_err());
        assert!(parse_canvas("not json").is_err());
    }

    #[test]
    fn sign_in_address_keeps_the_path_readable() {
        let client = DoopClient {
            port: 4000,
            secret: "ab12".to_owned(),
        };
        assert_eq!(
            client.sign_in_url("/c/RZWhJ0R8Kp"),
            "http://127.0.0.1:4000/meru/sign-in?secret=ab12&next=/c/RZWhJ0R8Kp"
        );
        assert_eq!(
            client.sign_in_url("/c/a b&c"),
            "http://127.0.0.1:4000/meru/sign-in?secret=ab12&next=/c/a%20b%26c"
        );
    }
}
