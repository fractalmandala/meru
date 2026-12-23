//! A running `pi --mode rpc` child process, driven with plain threads.
//!
//! Records are split on LF only: U+2028/U+2029 are valid inside JSON strings, so a
//! generic line reader that also splits on those would corrupt records (see pi's `docs/rpc.md`).

use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{Error, Result, protocol::PiRecord};

const STDERR_TAIL_BYTES: usize = 4096;

/// What to run. Build one with [`crate::launch::launch_for`].
#[derive(Debug, Clone)]
pub struct Launch {
    pub binary: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

type Pending = Arc<Mutex<HashMap<String, Sender<Result<Value>>>>>;
pub type RecordObserver = Arc<dyn Fn(&PiRecord) + Send + Sync>;
type ObserverSlot = Arc<Mutex<Option<RecordObserver>>>;

pub struct PiProcess {
    pub binary: PathBuf,
    pub pid: u32,
    pub started: Instant,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Pending,
    next_id: AtomicU64,
    stderr_tail: Arc<Mutex<String>>,
    child: Mutex<Child>,
    /// Shared with the stdout reader thread so `set_observer` can be called after spawn.
    observer: ObserverSlot,
}

/// Answer to an `extension_ui_request` dialog (select, confirm, input, editor).
#[derive(Debug, Clone)]
pub enum UiResponse {
    Value(String),
    Confirmed(bool),
    Cancelled,
}

impl PiProcess {
    /// Starts pi and returns the process plus the stream of every record that is not a
    /// reply to [`PiProcess::request`]. The stream ends when pi exits.
    pub fn spawn(launch: &Launch) -> Result<(Arc<Self>, Receiver<PiRecord>)> {
        let mut command = Command::new(&launch.binary);
        command
            .arg("--mode")
            .arg("rpc")
            .args(&launch.args)
            .current_dir(&launch.cwd)
            .envs(launch.env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            Error::new(format!(
                "failed to start {}: {error}",
                launch.binary.display()
            ))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::new("pi stdin unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::new("pi stdout unavailable"))?;
        let mut stderr = child
            .stderr
            .take()
            .ok_or_else(|| Error::new("pi stderr unavailable"))?;

        let pending: Pending = Default::default();
        let stderr_tail: Arc<Mutex<String>> = Default::default();
        let observer: ObserverSlot = Default::default();
        let (records_tx, records_rx) = mpsc::channel();

        thread::Builder::new()
            .name("pi-chat-stdout".into())
            .spawn({
                let pending = pending.clone();
                let observer = observer.clone();
                move || read_records(stdout, pending, records_tx, observer)
            })
            .map_err(|error| Error::new(error.to_string()))?;
        thread::Builder::new()
            .name("pi-chat-stderr".into())
            .spawn({
                let stderr_tail = stderr_tail.clone();
                move || {
                    let mut buffer = [0u8; 1024];
                    while let Ok(read) = stderr.read(&mut buffer) {
                        if read == 0 {
                            break;
                        }
                        let mut tail = stderr_tail.lock().unwrap();
                        tail.push_str(&String::from_utf8_lossy(&buffer[..read]));
                        if tail.len() > STDERR_TAIL_BYTES {
                            let mut cut = tail.len() - STDERR_TAIL_BYTES;
                            while !tail.is_char_boundary(cut) {
                                cut += 1;
                            }
                            tail.drain(..cut);
                        }
                    }
                }
            })
            .map_err(|error| Error::new(error.to_string()))?;

        let process = Arc::new(Self {
            binary: launch.binary.clone(),
            pid: child.id(),
            started: Instant::now(),
            stdin: Mutex::new(Some(stdin)),
            pending,
            next_id: AtomicU64::new(0),
            stderr_tail,
            child: Mutex::new(child),
            observer,
        });
        Ok((process, records_rx))
    }

    /// Register a callback invoked for every record read from pi's stdout, before it reaches
    /// the session reducer. Hosts that need the raw tool `args` (e.g. to stream `execute`
    /// input to a preview) capture it here. The callback runs on the stdout reader thread —
    /// keep it short and avoid blocking. Pass `None` to clear.
    pub fn set_observer(&self, observer: Option<RecordObserver>) {
        *self.observer.lock().unwrap_or_else(|e| e.into_inner()) = observer;
    }

    /// Sends a command and returns a receiver for its response `data`.
    pub fn request(&self, mut command: Value) -> Receiver<Result<Value>> {
        let id = format!("pi-chat-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        command["id"] = Value::String(id.clone());
        let (reply_tx, reply_rx) = mpsc::channel();
        self.pending
            .lock()
            .unwrap()
            .insert(id.clone(), reply_tx.clone());
        if let Err(error) = self.send(&command) {
            self.pending.lock().unwrap().remove(&id);
            reply_tx.send(Err(error)).ok();
        }
        reply_rx
    }

    /// Sends a command and blocks until pi replies or `timeout` passes.
    pub fn request_blocking(&self, command: Value, timeout: Duration) -> Result<Value> {
        self.request(command)
            .recv_timeout(timeout)
            .map_err(|_| Error::new("pi did not reply in time"))?
    }

    /// Sends a command without waiting for its response.
    pub fn notify(&self, command: &Value) -> Result<()> {
        self.send(command)
    }

    pub fn respond_to_ui(&self, id: &str, response: UiResponse) -> Result<()> {
        let mut record = json!({ "type": "extension_ui_response", "id": id });
        match response {
            UiResponse::Value(value) => record["value"] = Value::String(value),
            UiResponse::Confirmed(confirmed) => record["confirmed"] = Value::Bool(confirmed),
            UiResponse::Cancelled => record["cancelled"] = Value::Bool(true),
        }
        self.send(&record)
    }

    pub fn stderr_tail(&self) -> String {
        self.stderr_tail.lock().unwrap().trim().to_string()
    }

    /// Closes stdin (pi's orderly shutdown), then kills pi if it is still running.
    pub fn shutdown(&self) {
        self.stdin.lock().unwrap().take();
        let mut child = self.child.lock().unwrap();
        for _ in 0..20 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        child.kill().ok();
        child.wait().ok();
    }

    fn send(&self, record: &Value) -> Result<()> {
        let mut line =
            serde_json::to_string(record).map_err(|error| Error::new(error.to_string()))?;
        line.push('\n');
        let mut stdin = self.stdin.lock().unwrap();
        let stdin = stdin
            .as_mut()
            .ok_or_else(|| Error::new("pi is not running"))?;
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|error| Error::new(format!("pi is not running: {error}")))
    }
}

impl Drop for PiProcess {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn read_records(
    stdout: impl Read,
    pending: Pending,
    records: Sender<PiRecord>,
    observer: ObserverSlot,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let record = match serde_json::from_slice::<PiRecord>(&line) {
            Ok(record) => record,
            Err(_) => continue,
        };
        if let Some(observe) = observer.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            observe(&record);
        }
        if let PiRecord::Response {
            id: Some(id),
            success,
            data,
            error,
            command,
        } = &record
            && let Some(reply) = pending.lock().unwrap().remove(id)
        {
            let result = if *success {
                Ok(data.clone())
            } else {
                Err(Error::new(format!(
                    "{command}: {}",
                    error.as_deref().unwrap_or("failed")
                )))
            };
            reply.send(result).ok();
            continue;
        }
        if records.send(record).is_err() {
            break;
        }
    }
    for (_, reply) in pending.lock().unwrap().drain() {
        reply
            .send(Err(Error::new("pi exited before replying")))
            .ok();
    }
}

/// Runs a one-shot `pi` subcommand (e.g. `pi mcp list --json`) and returns stdout.
/// Some subcommands exit non-zero while still printing a useful report, so the status is ignored.
pub fn run_pi(launch: &Launch, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new(&launch.binary)
        .args(args)
        .current_dir(&launch.cwd)
        .envs(launch.env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null())
        .output()
        .map_err(|error: io::Error| {
            Error::new(format!(
                "failed to run {}: {error}",
                launch.binary.display()
            ))
        })?;
    Ok(output.stdout)
}
