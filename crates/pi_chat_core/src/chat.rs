//! [`PiChat`]: one pi process plus its [`ChatSession`], driven by background threads.
//!
//! The host passes a callback that is invoked (from a background thread) whenever the
//! session changes. UI frameworks forward it to their main thread — e.g. a channel the
//! GPUI view polls, `app.emit(...)` in Tauri, or a request-repaint in egui — and then read
//! state with [`PiChat::read`].

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::Receiver},
    thread,
    time::Instant,
};

use crate::{
    client::{Launch, PiProcess, UiResponse},
    launch::launch_for,
    modes::{self, WorkflowMode},
    protocol::{PiModel, PiRecord},
    session::{
        ChatSession, Effects, ImageAttachment, NoticeKind, Request, SendBehavior, SessionEvent,
    },
    settings::PiChatSettings,
};

/// What the host is told. `Changed` comes after every state change; the others carry data.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatUpdate {
    Changed,
    SetComposerText(String),
    SessionChanged,
}

pub type Notify = Arc<dyn Fn(ChatUpdate) + Send + Sync>;

pub struct StartOptions {
    pub settings: PiChatSettings,
    /// Working directory: the project folder pi works in.
    pub cwd: PathBuf,
    /// Resume this session file instead of starting a new session.
    pub session: Option<PathBuf>,
    /// Environment for pi; use [`crate::launch::login_shell_env`] in GUI apps.
    pub env: Vec<(String, String)>,
    /// Where the mode files and bundled extensions live, e.g. `<app data>/pi`.
    pub state_dir: PathBuf,
}

/// Process details for a Runtime settings page.
#[derive(Debug, Clone)]
pub struct RuntimeInfo {
    pub pid: u32,
    pub binary: PathBuf,
    pub started: Instant,
    pub stderr: String,
}

pub struct PiChat {
    session: Mutex<ChatSession>,
    process: Mutex<Option<Arc<PiProcess>>>,
    launch: Mutex<Option<Launch>>,
    settings: Mutex<PiChatSettings>,
    cwd: PathBuf,
    state_dir: PathBuf,
    notify: Notify,
}

impl PiChat {
    /// Starts pi in the background and returns immediately; the session reports
    /// `Status::Starting` until pi answers, or `Status::Stopped` if it cannot start.
    pub fn start(options: StartOptions, notify: Notify) -> Arc<Self> {
        let chat = Arc::new(Self {
            session: Mutex::new(ChatSession::new()),
            process: Mutex::new(None),
            launch: Mutex::new(None),
            settings: Mutex::new(options.settings.clone()),
            cwd: options.cwd.clone(),
            state_dir: options.state_dir.clone(),
            notify,
        });
        let this = chat.clone();
        thread::Builder::new()
            .name("pi-chat-start".into())
            .spawn(move || this.run(options))
            .expect("spawn pi-chat thread");
        chat
    }

    fn run(self: Arc<Self>, options: StartOptions) {
        let (launch, warnings) = match launch_for(
            &options.settings,
            &options.cwd,
            options.session.as_deref(),
            options.env,
            &options.state_dir,
        ) {
            Ok(prepared) => prepared,
            Err(error) => return self.stop_with(error.to_string()),
        };
        for warning in warnings {
            self.session
                .lock()
                .unwrap()
                .push_notice(NoticeKind::Warning, warning);
        }
        let (process, records) = match PiProcess::spawn(&launch) {
            Ok(spawned) => spawned,
            Err(error) => return self.stop_with(error.to_string()),
        };
        *self.launch.lock().unwrap() = Some(launch);
        *self.process.lock().unwrap() = Some(process.clone());
        let mut requests = ChatSession::initial_requests(options.session.is_some());
        requests.extend(ChatSession::live_settings(&options.settings.live()));
        self.dispatch(requests);
        self.pump(records, process);
    }

    fn pump(self: &Arc<Self>, records: Receiver<PiRecord>, process: Arc<PiProcess>) {
        for record in records {
            let effects = self.session.lock().unwrap().apply(record);
            self.handle(effects);
        }
        // Only report the exit if this process is still the current one (not stopped or replaced).
        let current = self
            .process
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &process));
        if current {
            let stderr = process.stderr_tail();
            self.stop_with(if stderr.is_empty() {
                "pi exited".into()
            } else {
                format!("pi exited:\n{stderr}")
            });
        }
    }

    fn handle(self: &Arc<Self>, effects: Effects) {
        for event in effects.events {
            (self.notify)(match event {
                SessionEvent::SetComposerText(text) => ChatUpdate::SetComposerText(text),
                SessionEvent::SessionChanged => ChatUpdate::SessionChanged,
            });
        }
        self.dispatch(effects.requests);
        (self.notify)(ChatUpdate::Changed);
    }

    fn dispatch(self: &Arc<Self>, requests: Vec<Request>) {
        let Some(process) = self.process.lock().unwrap().clone() else {
            return;
        };
        for request in requests {
            let reply = process.request(request.command);
            let this = self.clone();
            thread::spawn(move || {
                let result = reply
                    .recv()
                    .unwrap_or_else(|_| Err(crate::Error::new("pi exited before replying")));
                let effects = this
                    .session
                    .lock()
                    .unwrap()
                    .handle_reply(request.reply, result);
                this.handle(effects);
            });
        }
    }

    fn stop_with(&self, reason: String) {
        self.process.lock().unwrap().take();
        self.session.lock().unwrap().stopped(reason);
        (self.notify)(ChatUpdate::Changed);
    }

    // Reads ---------------------------------------------------------------------------------

    /// Reads the session under its lock. Keep the closure short; it blocks the pump thread.
    pub fn read<R>(&self, read: impl FnOnce(&ChatSession) -> R) -> R {
        read(&self.session.lock().unwrap())
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn settings(&self) -> PiChatSettings {
        self.settings.lock().unwrap().clone()
    }

    pub fn runtime_info(&self) -> Option<RuntimeInfo> {
        let process = self.process.lock().unwrap().clone()?;
        Some(RuntimeInfo {
            pid: process.pid,
            binary: process.binary.clone(),
            started: process.started,
            stderr: process.stderr_tail(),
        })
    }

    /// The launch used for this process (binary, cwd, env), e.g. for `pi mcp list --json`.
    pub fn launch(&self) -> Option<Launch> {
        self.launch.lock().unwrap().clone()
    }

    /// Forward an observer to the running pi process. See [`crate::client::PiProcess::set_observer`].
    /// Hosts use this to capture the raw tool `args` of a `ToolExecutionStart` before the
    /// session reducer drops it.
    pub fn set_record_observer(&self, observer: Option<crate::client::RecordObserver>) {
        if let Some(process) = self.process.lock().unwrap().clone() {
            process.set_observer(observer);
        }
    }

    pub fn workflow(&self) -> WorkflowMode {
        self.read(|session| session.session_id().map(str::to_string))
            .map(|id| modes::workflow_for(&self.state_dir, &id))
            .unwrap_or_default()
    }

    // Commands -------------------------------------------------------------------------------

    pub fn send(
        self: &Arc<Self>,
        text: String,
        images: Vec<ImageAttachment>,
        behavior: SendBehavior,
    ) {
        let enter = self.settings.lock().unwrap().enter_while_running;
        let request = {
            let session = self.session.lock().unwrap();
            if !session.can_send() {
                return;
            }
            session.prompt(text, images, behavior, enter)
        };
        self.dispatch(vec![request]);
    }

    pub fn abort(self: &Arc<Self>) {
        self.dispatch(vec![ChatSession::abort()]);
    }

    pub fn new_session(self: &Arc<Self>) {
        self.dispatch(vec![ChatSession::new_session()]);
    }

    /// Loads another session from the same working directory. For a session in another
    /// folder, start a new [`PiChat`] with that `cwd` and `session` instead.
    pub fn switch_session(self: &Arc<Self>, path: &Path) {
        self.dispatch(vec![ChatSession::switch_session(path)]);
    }

    pub fn set_model(self: &Arc<Self>, model: PiModel) {
        self.dispatch(vec![ChatSession::set_model(model)]);
    }

    pub fn set_thinking_level(self: &Arc<Self>, level: String) {
        self.dispatch(vec![ChatSession::set_thinking_level(level)]);
    }

    pub fn refresh_models(self: &Arc<Self>) {
        self.dispatch(vec![ChatSession::refresh_models()]);
    }

    pub fn set_workflow(&self, mode: WorkflowMode) {
        if let Some(id) = self.read(|session| session.session_id().map(str::to_string)) {
            modes::set_workflow_for(&self.state_dir, &id, mode);
            (self.notify)(ChatUpdate::Changed);
        }
    }

    /// Adds a notice line to the transcript, e.g. for a failed attachment.
    pub fn notice(&self, kind: NoticeKind, text: String) {
        self.session.lock().unwrap().push_notice(kind, text);
        (self.notify)(ChatUpdate::Changed);
    }

    /// Answers the open dialog (guard prompt, select, confirm or text input).
    pub fn respond(&self, response: UiResponse) {
        let reply = self.session.lock().unwrap().respond(response);
        if let (Some((id, response)), Some(process)) = (reply, self.process.lock().unwrap().clone())
            && let Err(error) = process.respond_to_ui(&id, response)
        {
            self.session
                .lock()
                .unwrap()
                .push_notice(NoticeKind::Error, error.to_string());
        }
        (self.notify)(ChatUpdate::Changed);
    }

    /// Applies changed settings: mode files immediately, live settings to the running pi.
    /// Launch settings (binary, args, default model, providers) apply on the next start.
    pub fn apply_settings(self: &Arc<Self>, settings: PiChatSettings) {
        modes::write_agent_state(&self.state_dir, &settings);
        let live_changed = self.settings.lock().unwrap().live() != settings.live();
        *self.settings.lock().unwrap() = settings.clone();
        if live_changed {
            self.dispatch(ChatSession::live_settings(&settings.live()));
        }
        (self.notify)(ChatUpdate::Changed);
    }

    /// Stops pi. The session shows `Status::Stopped`; start a new `PiChat` to restart.
    pub fn stop(&self) {
        if let Some(process) = self.process.lock().unwrap().take() {
            process.shutdown();
        }
        self.session
            .lock()
            .unwrap()
            .stopped("pi was stopped".into());
        (self.notify)(ChatUpdate::Changed);
    }
}

impl Drop for PiChat {
    fn drop(&mut self) {
        if let Some(process) = self.process.lock().unwrap().take() {
            process.shutdown();
        }
    }
}
