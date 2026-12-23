//! Process-group-managed JSON-RPC client for the Node design daemon.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::protocol::{
    DesignEvent, DevServerInfo, DevStartMode, EditResult, InspectResult, OutlineNode, ProjectInfo,
    PropInfo,
};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

type PendingSender = mpsc::Sender<Result<serde_json::Value, String>>;
type PendingMap = Arc<Mutex<HashMap<u64, PendingSender>>>;
type EventCallback = Arc<dyn Fn(DesignEvent) + Send + Sync>;

/// Client managing the lifecycle and JSON-RPC communication with the Node design daemon.
pub struct DesignClient {
    stdin: Mutex<Option<BufWriter<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    next_id: AtomicU64,
    pending: PendingMap,
    on_event: EventCallback,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
}

impl DesignClient {
    /// Spawns `node <engine_dir>/dist/daemon.js` in its own process group.
    ///
    /// Events that are not matched to an active synchronous [`Self::request`] call
    /// (notifications, stderr lines, exit status, and unawaited responses) are
    /// forwarded to `on_event`.
    ///
    /// # Errors
    ///
    /// Returns an error if `<engine_dir>/dist/daemon.js` does not exist or the
    /// child process fails to spawn.
    pub fn spawn(
        node_bin: &Path,
        engine_dir: &Path,
        on_event: EventCallback,
    ) -> Result<Self, String> {
        let daemon_js = engine_dir.join("dist").join("daemon.js");
        if !daemon_js.is_file() {
            return Err(format!(
                "design daemon entry point not found: {}",
                daemon_js.display()
            ));
        }

        let mut command = Command::new(node_bin);
        command.arg(&daemon_js).current_dir(engine_dir);
        Self::spawn_command(command, on_event)
    }

    /// Spawns a configured [`Command`] (with stdio pipes attached by this client)
    /// inside an isolated Unix process group.
    ///
    /// # Errors
    ///
    /// Returns an error if the child process cannot be spawned or pipes are missing.
    pub fn spawn_command(mut command: Command, on_event: EventCallback) -> Result<Self, String> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }

        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn design daemon: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "daemon stdin pipe missing".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "daemon stdout pipe missing".to_owned())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "daemon stderr pipe missing".to_owned())?;

        let child_arc = Arc::new(Mutex::new(Some(child)));
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));

        let stdout_thread = {
            let pending = Arc::clone(&pending);
            let on_event = Arc::clone(&on_event);
            let child_arc = Arc::clone(&child_arc);
            std::thread::Builder::new()
                .name("meru-design-stdout".to_owned())
                .spawn(move || read_stdout(stdout, &pending, &on_event, &child_arc))
                .map_err(|e| format!("failed to spawn stdout reader thread: {e}"))?
        };

        let stderr_thread = {
            let on_event = Arc::clone(&on_event);
            std::thread::Builder::new()
                .name("meru-design-stderr".to_owned())
                .spawn(move || read_stderr(stderr, &on_event))
                .map_err(|e| format!("failed to spawn stderr reader thread: {e}"))?
        };

        Ok(Self {
            stdin: Mutex::new(Some(BufWriter::new(stdin))),
            child: child_arc,
            next_id: AtomicU64::new(1),
            pending,
            on_event,
            stdout_thread: Some(stdout_thread),
            stderr_thread: Some(stderr_thread),
        })
    }

    /// Sends a JSON-RPC request and returns its ID along with a receiver for the single response.
    fn request_async_with_id(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<(u64, mpsc::Receiver<Result<serde_json::Value, String>>), String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut guard = self
                .pending
                .lock()
                .map_err(|_| "pending map poisoned".to_owned())?;
            guard.insert(id, tx);
        }
        if let Err(err) = self.write_line(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        })) {
            let _ = take_pending(&self.pending, id);
            return Err(err);
        }
        Ok((id, rx))
    }

    /// Sends a JSON-RPC request and returns a receiver for the single response.
    ///
    /// # Errors
    ///
    /// Returns an error if serializing or writing the request to stdin fails.
    pub fn request_async(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<mpsc::Receiver<Result<serde_json::Value, String>>, String> {
        self.request_async_with_id(method, params)
            .map(|(_, rx)| rx)
    }

    /// Sends a JSON-RPC request without registering a waiter; the response is
    /// delivered as [`DesignEvent::Response`] or [`DesignEvent::Error`] via `on_event`.
    ///
    /// # Errors
    ///
    /// Returns an error if writing to stdin fails.
    pub fn send(&self, method: &str, params: serde_json::Value) -> Result<u64, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.write_line(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))?;
        Ok(id)
    }

    /// Sends a JSON-RPC request and blocks up to 30 seconds for its response.
    ///
    /// # Errors
    ///
    /// Returns an error if writing fails, the daemon exits before replying,
    /// the daemon returns a JSON-RPC error, or the timeout expires.
    pub fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.request_with_timeout(method, params, DEFAULT_TIMEOUT)
    }

    /// Sends a JSON-RPC request and blocks up to `timeout` for its response.
    ///
    /// # Errors
    ///
    /// Returns an error if writing fails, the daemon exits before replying,
    /// the daemon returns a JSON-RPC error, or `timeout` elapses.
    pub fn request_with_timeout(
        &self,
        method: &str,
        params: serde_json::Value,
        timeout: Duration,
    ) -> Result<serde_json::Value, String> {
        let (id, rx) = self.request_async_with_id(method, params)?;
        match rx.recv_timeout(timeout) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = take_pending(&self.pending, id);
                Err(format!("design daemon timed out on `{method}`"))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = take_pending(&self.pending, id);
                Err(format!("design daemon closed while waiting on `{method}`"))
            }
        }
    }

    /// Sends a JSON-RPC notification (no `id`, no response expected).
    ///
    /// # Errors
    ///
    /// Returns an error if serializing or writing to stdin fails.
    pub fn notify(&self, method: &str, params: serde_json::Value) -> Result<(), String> {
        self.write_line(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
    }

    /// Opens a project at `root` (`project.open`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails or the payload cannot be deserialized.
    pub fn project_open(&self, root: &Path) -> Result<ProjectInfo, String> {
        let val = self.request(
            "project.open",
            serde_json::json!({ "root": root.to_string_lossy() }),
        )?;
        serde_json::from_value(val).map_err(|e| format!("invalid project.open response: {e}"))
    }

    /// Starts the marked Vite dev server (`dev.start`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails or the payload cannot be deserialized.
    pub fn dev_start(
        &self,
        mode: DevStartMode,
        route: Option<&str>,
        component_file: Option<&Path>,
    ) -> Result<DevServerInfo, String> {
        let mut params = serde_json::Map::new();
        params.insert(
            "mode".to_owned(),
            serde_json::to_value(mode).map_err(|e| e.to_string())?,
        );
        if let Some(route) = route {
            params.insert(
                "route".to_owned(),
                serde_json::Value::String(route.to_owned()),
            );
        }
        if let Some(component_file) = component_file {
            params.insert(
                "componentFile".to_owned(),
                serde_json::Value::String(component_file.to_string_lossy().into_owned()),
            );
        }
        let val = self.request("dev.start", serde_json::Value::Object(params))?;
        serde_json::from_value(val).map_err(|e| format!("invalid dev.start response: {e}"))
    }

    /// Stops the active Vite dev server (`dev.stop`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails.
    pub fn dev_stop(&self) -> Result<(), String> {
        self.request("dev.stop", serde_json::json!({})).map(|_| ())
    }

    /// Syncs an unsaved buffer draft to the daemon (`draft.sync`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails.
    pub fn draft_sync(&self, file: &str, content: &str) -> Result<(), String> {
        self.request(
            "draft.sync",
            serde_json::json!({ "file": file, "content": content }),
        )
        .map(|_| ())
    }

    /// Clears an in-memory buffer draft in the daemon (`draft.clear`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails.
    pub fn draft_clear(&self, file: &str) -> Result<(), String> {
        self.request("draft.clear", serde_json::json!({ "file": file }))
            .map(|_| ())
    }

    /// Inspects the element at `(file, line, col)` (`inspect.at`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails or the payload cannot be deserialized.
    pub fn inspect_at(&self, file: &str, line: u32, col: u32) -> Result<InspectResult, String> {
        let val = self.request(
            "inspect.at",
            serde_json::json!({ "file": file, "line": line, "col": col }),
        )?;
        serde_json::from_value(val).map_err(|e| format!("invalid inspect.at response: {e}"))
    }

    /// Returns top-level rendered element locations for `file` (`inspect.outline`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails or the payload cannot be deserialized.
    pub fn inspect_outline(&self, file: &str) -> Result<Vec<OutlineNode>, String> {
        let val = self.request("inspect.outline", serde_json::json!({ "file": file }))?;
        serde_json::from_value(val).map_err(|e| format!("invalid inspect.outline response: {e}"))
    }

    /// Returns declared props for component `file` (`inspect.props`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails or the payload cannot be deserialized.
    pub fn inspect_props(&self, file: &str) -> Result<Vec<PropInfo>, String> {
        let val = self.request("inspect.props", serde_json::json!({ "file": file }))?;
        serde_json::from_value(val).map_err(|e| format!("invalid inspect.props response: {e}"))
    }

    /// Applies an edit operation at `(file, line, col)` (`edit.apply`).
    ///
    /// # Errors
    ///
    /// Returns an error if the RPC fails or the payload cannot be deserialized.
    pub fn edit_apply(
        &self,
        file: &str,
        line: u32,
        col: u32,
        edit: serde_json::Value,
    ) -> Result<EditResult, String> {
        let val = self.request(
            "edit.apply",
            serde_json::json!({ "file": file, "line": line, "col": col, "edit": edit }),
        )?;
        serde_json::from_value(val).map_err(|e| format!("invalid edit.apply response: {e}"))
    }

    fn write_line(&self, value: &serde_json::Value) -> Result<(), String> {
        let encoded =
            serde_json::to_string(value).map_err(|e| format!("JSON encode error: {e}"))?;
        let mut guard = self
            .stdin
            .lock()
            .map_err(|_| "daemon stdin lock poisoned".to_owned())?;
        let writer = guard
            .as_mut()
            .ok_or_else(|| "daemon stdin already closed".to_owned())?;
        writer
            .write_all(encoded.as_bytes())
            .and_then(|()| writer.write_all(b"\n"))
            .and_then(|()| writer.flush())
            .map_err(|e| format!("failed to write to design daemon: {e}"))
    }
}

impl Drop for DesignClient {
    fn drop(&mut self) {
        // Close stdin first so well-behaved daemons can exit on EOF.
        if let Ok(mut guard) = self.stdin.lock() {
            drop(guard.take());
        }

        // Fail any outstanding waiters immediately so no caller remains blocked.
        fail_pending(&self.pending, "design client dropped");

        let child = self.child.lock().ok().and_then(|mut guard| guard.take());
        if let Some(mut child) = child {
            let deadline = Instant::now() + Duration::from_millis(75);
            let mut exited = false;
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Ok(None) | Err(_) => break,
                }
            }

            if !exited {
                kill_process_group(&mut child);
                let _ = child.wait();
            }
        }

        if let Some(handle) = self.stdout_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.stderr_thread.take() {
            let _ = handle.join();
        }
        let _ = &self.on_event;
    }
}

fn kill_process_group(child: &mut Child) {
    let reaped = matches!(child.try_wait(), Ok(Some(_)));
    #[cfg(unix)]
    if let Ok(pid) = libc::pid_t::try_from(child.id())
        && may_signal_group(pid, reaped)
    {
        // SAFETY: Negative `pid` targets the child's process group created via
        // `CommandExt::process_group(0)`. `kill` only delivers a signal and does
        // not dereference memory.
        #[allow(unsafe_code, reason = "kill child process group on drop")]
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
    if !reaped {
        let _ = child.kill();
    }
}

#[cfg(unix)]
fn may_signal_group(group: libc::pid_t, reaped: bool) -> bool {
    if !reaped {
        return true;
    }
    // SAFETY: `getpgid` only queries process-group membership and does not access memory.
    #[allow(unsafe_code, reason = "check whether process group id is still unrecycled")]
    let pgid = unsafe { libc::getpgid(group) };
    pgid == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

fn read_stdout(
    stdout: ChildStdout,
    pending: &PendingMap,
    on_event: &EventCallback,
    child_arc: &Arc<Mutex<Option<Child>>>,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                handle_stdout_line(trimmed, pending, on_event);
            }
        }
    }

    fail_pending(pending, "design daemon stdout closed");
    let code = child_arc
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
        .and_then(|mut child| child.wait().ok())
        .and_then(|status| status.code());
    on_event(DesignEvent::Exited(code));
}

fn handle_stdout_line(line: &str, pending: &PendingMap, on_event: &EventCallback) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
        on_event(DesignEvent::Stderr(format!(
            "invalid JSON from daemon: {line}"
        )));
        return;
    };

    let Some(obj) = val.as_object() else {
        return;
    };

    if let Some(id) = obj.get("id").and_then(serde_json::Value::as_u64) {
        if let Some(err) = obj.get("error") {
            let code = match err.get("code") {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Number(n)) => n.to_string(),
                _ => "-1".to_owned(),
            };
            let message = err
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown error")
                .to_owned();
            if let Some(tx) = take_pending(pending, id) {
                let _ = tx.send(Err(format!("[{code}] {message}")));
            } else {
                on_event(DesignEvent::Error { id, code, message });
            }
            return;
        }

        let result = obj
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        if let Some(tx) = take_pending(pending, id) {
            let _ = tx.send(Ok(result));
        } else {
            on_event(DesignEvent::Response { id, result });
        }
        return;
    }

    if let Some(method) = obj.get("method").and_then(serde_json::Value::as_str) {
        let params = obj
            .get("params")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        on_event(DesignEvent::Notification {
            method: method.to_owned(),
            params,
        });
    }
}

fn read_stderr(stderr: std::process::ChildStderr, on_event: &EventCallback) {
    let mut reader = BufReader::new(stderr);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = line.trim_end_matches(['\r', '\n']).to_owned();
                on_event(DesignEvent::Stderr(text));
            }
        }
    }
}

fn take_pending(pending: &PendingMap, id: u64) -> Option<PendingSender> {
    pending.lock().ok().and_then(|mut guard| guard.remove(&id))
}

fn fail_pending(pending: &PendingMap, reason: &str) {
    if let Ok(mut guard) = pending.lock() {
        for (_, tx) in guard.drain() {
            let _ = tx.send(Err(reason.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{resolve_engine_dir, resolve_node};
    use crate::protocol::{BridgeMessage, ComponentInfo, ProjectKind};

    fn mock_daemon_script() -> &'static str {
        r#"
const readline = require('node:readline');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  if (!line.trim()) return;
  const msg = JSON.parse(line);
  if (msg.method === 'echo') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: msg.params }) + '\n');
    process.stdout.write(JSON.stringify({
      jsonrpc: '2.0',
      method: 'bridge.message',
      params: { __surface: true, t: 'hover', ref: { file: 'src/App.svelte', line: 3, col: 1, tag: 'div', text: 'hi' } }
    }) + '\n');
  } else if (msg.method === 'draft.sync') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: { synced: msg.params.file } }) + '\n');
  } else if (msg.method === 'fail') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, error: { code: -32000, message: 'boom' } }) + '\n');
  } else if (msg.method === 'fail-str') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, error: { code: 'not-found', message: 'missing file' } }) + '\n');
  } else if (msg.method === 'fail-missing-code') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, error: { message: 'no code' } }) + '\n');
  } else if (msg.method === 'pid') {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result: { pid: process.pid } }) + '\n');
  }
});
// Keep event loop alive even if stdin stays open; exit only when killed or stdin ends.
const timer = setInterval(() => {}, 10000);
rl.on('close', () => { clearInterval(timer); });
"#
    }

    fn spawn_mock(events: Arc<Mutex<Vec<DesignEvent>>>) -> DesignClient {
        let node = resolve_node().expect("node binary must be available for meru-design tests");
        let mut cmd = Command::new(node);
        cmd.args(["-e", mock_daemon_script()]);
        DesignClient::spawn_command(
            cmd,
            Arc::new(move |ev| {
                events.lock().unwrap().push(ev);
            }),
        )
        .expect("mock daemon should spawn")
    }

    #[test]
    fn jsonrpc_roundtrip_notifications_and_draft_sync() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let client = spawn_mock(Arc::clone(&events));

        let res = client
            .request("echo", serde_json::json!({ "hello": "meru" }))
            .unwrap();
        assert_eq!(res, serde_json::json!({ "hello": "meru" }));

        client
            .draft_sync("src/routes/+page.svelte", "<h1>Draft</h1>")
            .unwrap();

        let err = client.request("fail", serde_json::json!({})).unwrap_err();
        assert!(err.contains("boom"), "unexpected error: {err}");

        // Wait briefly for the notification emitted right after the echo response.
        let deadline = Instant::now() + Duration::from_secs(2);
        let notif = loop {
            let found = {
                let guard = events.lock().unwrap();
                guard.iter().find_map(|ev| match ev {
                    DesignEvent::Notification { method, params } => {
                        Some((method.clone(), params.clone()))
                    }
                    _ => None,
                })
            };
            if let Some(pair) = found {
                break pair;
            }
            assert!(Instant::now() < deadline, "timed out waiting for notification");
            std::thread::sleep(Duration::from_millis(10));
        };

        assert_eq!(notif.0, "bridge.message");
        let bridge: BridgeMessage = serde_json::from_value(notif.1).unwrap();
        match bridge {
            BridgeMessage::Hover { r#ref: Some(r) } => {
                assert_eq!(r.file, "src/App.svelte");
                assert_eq!(r.line, 3);
                assert_eq!(r.tag, "div");
            }
            other => panic!("unexpected bridge message: {other:?}"),
        }
    }

    #[test]
    fn drop_terminates_daemon_cleanly() {
        let events = Arc::new(Mutex::new(Vec::new()));
        // Keep stdin open on the child side via a timer that ignores stdin close so Drop must kill it.
        let node = resolve_node().expect("node binary must be available for meru-design tests");
        let mut cmd = Command::new(node);
        cmd.args([
            "-e",
            "const rl = require('node:readline').createInterface({ input: process.stdin });\
             rl.on('line', (l) => { const m = JSON.parse(l); process.stdout.write(JSON.stringify({ id: m.id, result: { pid: process.pid } }) + '\\n'); });\
             setInterval(() => {}, 60000);",
        ]);
        let events_cb = Arc::clone(&events);
        let client = DesignClient::spawn_command(
            cmd,
            Arc::new(move |ev| {
                events_cb.lock().unwrap().push(ev);
            }),
        )
        .unwrap();

        let res = client.request("pid", serde_json::json!({})).unwrap();
        let pid = res["pid"].as_u64().unwrap() as i32;

        drop(client);

        // Give the OS a moment to reap, then confirm the PID is no longer alive.
        #[cfg(unix)]
        {
            // SAFETY: `kill(pid, 0)` only probes process existence without sending a signal.
            #[allow(unsafe_code, reason = "verify child process terminated after Drop")]
            let alive = unsafe { libc::kill(pid, 0) } == 0;
            assert!(!alive, "mock daemon pid {pid} should be terminated on drop");
        }

        let guard = events.lock().unwrap();
        assert!(
            guard.iter().any(|ev| matches!(ev, DesignEvent::Exited(_))),
            "expected Exited event after drop"
        );
    }

    #[test]
    fn preserves_string_and_numeric_error_codes() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let client = spawn_mock(Arc::clone(&events));

        let num_err = client.request("fail", serde_json::json!({})).unwrap_err();
        assert_eq!(num_err, "[-32000] boom");

        let str_err = client
            .request("fail-str", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(str_err, "[not-found] missing file");

        let id_str = client.send("fail-str", serde_json::json!({})).unwrap();
        let id_num = client.send("fail", serde_json::json!({})).unwrap();
        let id_missing = client
            .send("fail-missing-code", serde_json::json!({}))
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        let collected = loop {
            let found: Vec<(u64, String, String)> = {
                let guard = events.lock().unwrap();
                guard
                    .iter()
                    .filter_map(|ev| match ev {
                        DesignEvent::Error { id, code, message } => {
                            Some((*id, code.clone(), message.clone()))
                        }
                        _ => None,
                    })
                    .collect()
            };
            if found.len() >= 3 {
                break found;
            }
            assert!(Instant::now() < deadline, "timed out waiting for error events");
            std::thread::sleep(Duration::from_millis(10));
        };

        assert!(collected.contains(&(id_str, "not-found".to_owned(), "missing file".to_owned())));
        assert!(collected.contains(&(id_num, "-32000".to_owned(), "boom".to_owned())));
        assert!(collected.contains(&(id_missing, "-1".to_owned(), "no code".to_owned())));
    }

    #[test]
    fn request_with_timeout_cleans_pending_on_timeout() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let client = spawn_mock(events);

        let err = client
            .request_with_timeout("hang", serde_json::json!({}), Duration::from_millis(30))
            .unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
        assert!(
            client.pending.lock().unwrap().is_empty(),
            "pending map should be cleaned after timeout"
        );
    }

    #[test]
    fn daemon_project_open_smoke_parses_component_info() {
        struct TempDir(std::path::PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let node = resolve_node().expect("node binary must be available");
        let engine_dir = resolve_engine_dir(None).expect("engine dir must resolve");
        let root = std::env::temp_dir().join(format!("meru_design_smoke_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src/lib/ui")).unwrap();
        std::fs::create_dir_all(root.join("src/components")).unwrap();
        std::fs::write(
            root.join("package.json"),
            r#"{"name":"smoke","devDependencies":{"svelte":"^5.0.0","vite":"^6.0.0"}}"#,
        )
        .unwrap();
        std::fs::write(root.join("src/App.svelte"), "<h1>App</h1>").unwrap();
        std::fs::write(root.join("src/lib/Button.svelte"), "<button>Ok</button>").unwrap();
        std::fs::write(root.join("src/lib/ui/Card.svelte"), "<div>Card</div>").unwrap();
        std::fs::write(root.join("src/components/Badge.svelte"), "<span>New</span>").unwrap();
        let _cleanup = TempDir(root.clone());

        let events = Arc::new(Mutex::new(Vec::new()));
        let client = DesignClient::spawn(&node, &engine_dir, Arc::new(move |ev| {
            events.lock().unwrap().push(ev);
        }))
        .expect("real daemon should spawn");

        let info = client
            .project_open(&root)
            .expect("project.open should deserialize ComponentInfo objects");
        assert_eq!(info.kind, ProjectKind::ViteSvelte);
        assert_eq!(
            info.components,
            vec![
                ComponentInfo {
                    name: "App".to_owned(),
                    file: "src/App.svelte".to_owned(),
                    category: None,
                },
                ComponentInfo {
                    name: "Badge".to_owned(),
                    file: "src/components/Badge.svelte".to_owned(),
                    category: Some("components".to_owned()),
                },
                ComponentInfo {
                    name: "Button".to_owned(),
                    file: "src/lib/Button.svelte".to_owned(),
                    category: None,
                },
                ComponentInfo {
                    name: "Card".to_owned(),
                    file: "src/lib/ui/Card.svelte".to_owned(),
                    category: Some("ui".to_owned()),
                },
            ]
        );
    }
}
