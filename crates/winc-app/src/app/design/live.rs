//! The design session for the live frames of the canvas window (sprint 006a).
//!
//! A live frame is an `<iframe>` of the dev server that Design view runs. The canvas window
//! asks the code window of its project for the session (`live-start`, `live-retry`,
//! `live-switch`), and Meru gives the page the state of the session ([`LiveState`]) with
//! `window.__meru.setLive(…)`. The session is the same one that Design view uses: one daemon and
//! one dev server for each code window, also in Code mode.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use super::{AppMode, Breakpoint, DesignStatus, is_svelte_project_dir};
use crate::app::App;
use crate::app::canvas::{LiveComponent, LivePage, LiveState, LiveStatus, LiveTarget};
use meru_design::ElementRef;

/// `scheme://host[:port]` of `url`.
pub(crate) fn url_origin(url: &str) -> String {
    let Some(scheme_end) = url.find("://") else {
        return url.to_owned();
    };
    let rest = &url[scheme_end + 3..];
    let end = rest
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| scheme_end + 3 + i);
    url[..end].to_owned()
}

/// The minutes left before the idle timeout stops the session, rounded up: `minutes` minus the
/// whole minutes that have passed since `since`. `0` when the timeout is off.
fn idle_minutes_left(since: Instant, now: Instant, minutes: u64) -> u64 {
    if minutes == 0 {
        return 0;
    }
    let total = minutes.saturating_mul(60);
    let elapsed = now.saturating_duration_since(since).as_secs();
    total.saturating_sub(elapsed).div_ceil(60)
}

/// The Design view breakpoint for a live frame's width (sprint 006b, B5): the fixed widths, else
/// Fit (Natural and custom widths).
fn canvas_breakpoint(width: Option<u32>) -> Breakpoint {
    match width {
        Some(1280) => Breakpoint::Desktop,
        Some(768) => Breakpoint::Tablet,
        Some(390) => Breakpoint::Mobile,
        _ => Breakpoint::Fit,
    }
}

/// The footer light of a code window's design session (sprint 006a, B23a/B23b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasServerState {
    /// The dev server runs; the light is green.
    Running,
    /// The dev server does not run; the light is grey.
    Stopped,
    /// The dev server runs but no canvas window is open for this project; it stops in `minutes`
    /// minutes.
    Idle { minutes: u64 },
}

/// `project`, a Svelte project as the page names it (relative to the open folder `root`, `.` for
/// the folder itself), as a folder; `None` when it is not a Svelte project inside `root`.
fn project_dir(root: &Path, project: &str) -> Option<PathBuf> {
    if project == "." {
        return is_svelte_project_dir(root).then(|| root.to_path_buf());
    }
    let rel = Path::new(project);
    let plain = rel.components().all(|c| matches!(c, Component::Normal(_)));
    if !plain || rel.as_os_str().is_empty() {
        return None;
    }
    let dir = root.join(rel);
    is_svelte_project_dir(&dir).then_some(dir)
}

/// The name of the Svelte project at `project_root` for the page: relative to the open folder
/// `root` with `/`, `.` for the folder itself.
fn project_name(root: &Path, project_root: &Path) -> Option<String> {
    let rel = match project_root.strip_prefix(root) {
        Ok(rel) => rel.to_path_buf(),
        // The engine names the project by its real path; the open folder may be a link.
        Err(_) => {
            let real = |p: &Path| winc_config::files::canonicalize(p).ok();
            real(project_root)?
                .strip_prefix(real(root)?)
                .ok()?
                .to_path_buf()
        }
    };
    let parts: Vec<_> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    Some(if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    })
}

impl App {
    /// The Svelte project of the session, as the page names it; `None` before it is known.
    fn live_project(&self) -> Option<String> {
        let project = self.design.project.as_ref()?;
        project_name(self.editor.root()?, Path::new(&project.root))
    }

    /// The state of this window's design session for the live frames of the canvas, which asked
    /// last for the Svelte project `wanted` (B14 to B18).
    pub(crate) fn canvas_live_state(&self, wanted: Option<&str>) -> LiveState {
        let d = &self.design;
        let (mut state, origin, error) = match &d.status {
            DesignStatus::Live { url, .. } => (LiveStatus::Live, Some(url_origin(url)), None),
            // Design view starts another page or component on the running server: the live
            // frames stay on it (a restart clears `dev_origin`, B16).
            DesignStatus::Starting
                if d.pending_project_open.is_none() && d.dev_origin.is_some() =>
            {
                (LiveStatus::Live, d.dev_origin.clone(), None)
            }
            DesignStatus::Starting => (LiveStatus::Starting, None, None),
            DesignStatus::Idle if d.client.is_some() => (LiveStatus::Starting, None, None),
            DesignStatus::Idle => (LiveStatus::Idle, None, None),
            DesignStatus::Error(message) => (LiveStatus::Error, None, Some(message.clone())),
        };
        let project = self.live_project();
        if matches!(state, LiveStatus::Starting | LiveStatus::Live)
            && let (Some(project), Some(wanted)) = (&project, wanted)
            && project != wanted
        {
            state = LiveStatus::OtherProject;
        }
        let info = d.project.as_ref();
        let pages = info.map_or_else(Vec::new, |info| {
            (info.pages.iter())
                .map(|p| LivePage {
                    route: p.route.clone(),
                    dynamic: p.dynamic,
                    file: p.file.clone(),
                })
                .collect()
        });
        let components = info.map_or_else(Vec::new, |info| {
            (info.components.iter())
                .map(|c| LiveComponent {
                    name: c.name.clone(),
                    file: c.file.clone(),
                    folder: c.category.clone(),
                })
                .collect()
        });
        LiveState {
            state,
            project,
            wanted_project: wanted.map(str::to_owned),
            origin,
            pages,
            components,
            error,
        }
    }

    /// `live-start`: runs the design session of this window, also in Code mode. A new session
    /// opens the Svelte project `project` when the page names one, and is the canvas's (B23);
    /// the dev server starts when the project info arrives (`handle_design_daemon_event`).
    pub(crate) fn canvas_live_start(&mut self, project: Option<&str>) {
        let was_running = self.design.client.is_some();
        let active = match (self.editor.root(), project) {
            (Some(root), Some(project)) if !was_running => {
                project_dir(root, project).map(|dir| dir.join("package.json"))
            }
            _ => None,
        };
        let active = active.or_else(|| self.editor.active().and_then(|d| d.path.clone()));
        self.ensure_design_session_with(active);
        if !was_running && self.design.client.is_some() && self.design.mode != AppMode::Design {
            self.design.started_for_canvas = true;
        }
        self.request_redraw();
    }

    /// `live-retry`: starts the session again, as Retry in Design view does (B15). A session that
    /// nobody runs now becomes the canvas's.
    pub(crate) fn canvas_live_retry(&mut self) {
        let for_canvas = self.design.started_for_canvas
            || (self.design.client.is_none() && self.design.mode != AppMode::Design);
        self.retry_design();
        if for_canvas && self.design.client.is_some() {
            self.design.started_for_canvas = true;
        }
    }

    /// `live-switch`: opens the Svelte project `project` of the open folder in the session (B18).
    pub(crate) fn canvas_switch(&mut self, project: &str) {
        let Some(root) = self.canvas_project() else {
            return;
        };
        let Some(dir) = project_dir(&root, project) else {
            eprintln!(
                "meru: the canvas asked for a project that is not in {}",
                root.display()
            );
            return;
        };
        if self.design.client.is_none() {
            self.canvas_live_start(Some(project));
            return;
        }
        if self.design.pending_project_open.is_none()
            && self.live_project().as_deref() == Some(project)
        {
            return;
        }
        self.design.clear_project_state();
        self.design.status = DesignStatus::Starting;
        // Design view does not follow the active tab straight back to its own project.
        self.design.follow_attempt = self.editor.active().and_then(|d| d.path.clone());
        let params = serde_json::json!({
            "root": root.to_string_lossy(),
            "activeFile": dir.join("package.json").to_string_lossy(),
        });
        let sent = (self.design.client.as_ref()).map(|c| c.send("project.open", params));
        match sent {
            Some(Ok(id)) => {
                self.design.pending_project_open = Some(id);
                self.seed_design_doc_revisions();
            }
            Some(Err(err)) => self.design.status = DesignStatus::Error(err),
            None => {}
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// `live-select` (sprint 006b, B5): selects the element in Design view. The code window
    /// switches to Design mode, shows the frame's target at the frame's width, and its inspector
    /// shows the element. The code window does not come to the front.
    pub(crate) fn canvas_select(&mut self, live: &LiveTarget, r#ref: &ElementRef) {
        if !self.canvas_ref_in_project(&r#ref.file) {
            eprintln!(
                "meru: the canvas selected a file outside the Svelte project: {}",
                r#ref.file
            );
            return;
        }
        self.set_app_mode(AppMode::Design);
        self.set_design_breakpoint(canvas_breakpoint(live.width));
        if live.page {
            self.navigate_design_route(live.target.clone());
        } else {
            self.select_design_component(live.target.clone());
        }
        // Mirror BridgeMessage::Select: the target switch cleared the selection, so set it after.
        self.design.selected_ref = Some(r#ref.clone());
        self.design.harness_error = None;
        self.design.last_edit_error = None;
        self.sync_layer_selection();
        self.request_design_inspect(&r#ref.file, r#ref.line, r#ref.col);
        self.design.pending_canvas_select = Some(r#ref.clone());
        self.relayout();
        self.sync_design_webview();
        self.flush_pending_canvas_select();
        self.request_redraw();
    }

    /// `live-open` (sprint 006b, B8): opens the element's source at its line and brings the code
    /// window to the front (as a double-click in Design view does).
    pub(crate) fn canvas_open(&mut self, live: &LiveTarget, r#ref: &ElementRef) {
        if !self.canvas_ref_in_project(&r#ref.file) {
            return;
        }
        let _ = live;
        self.design.selected_ref = Some(r#ref.clone());
        self.jump_to_design_ref(r#ref);
    }

    /// `live-design` (sprint 006b, B12): opens the target in Design view without an element, and
    /// brings the code window to the front.
    pub(crate) fn canvas_design(&mut self, live: &LiveTarget) {
        self.set_app_mode(AppMode::Design);
        self.set_design_breakpoint(canvas_breakpoint(live.width));
        if live.page {
            self.navigate_design_route(live.target.clone());
        } else {
            self.select_design_component(live.target.clone());
        }
        self.relayout();
        self.sync_design_webview();
        self.request_redraw();
    }

    /// `live-open-file` (sprint 006b, B17): opens the target file in a code-window tab without
    /// raising the window or taking the focus from the canvas.
    pub(crate) fn canvas_open_file(&mut self, live: &LiveTarget) {
        let file = if live.page {
            (self.design.project.as_ref()).and_then(|project| {
                (project.pages.iter())
                    .find(|page| page.route == live.target)
                    .and_then(|page| page.file.clone())
            })
        } else {
            Some(live.target.clone())
        };
        let Some(file) = file else {
            return;
        };
        let path = self.resolve_design_file_path(&file);
        self.open_path(&path);
    }

    /// Sends the pending `canvas_select` once the Design view is ready for its target (B5).
    pub(crate) fn flush_pending_canvas_select(&mut self) {
        let Some(r) = self.design.pending_canvas_select.clone() else {
            return;
        };
        let ready = matches!(self.design.status, DesignStatus::Live { .. })
            && !self.design.bridge_frame.is_empty();
        if !ready {
            return;
        }
        self.design.pending_canvas_select = None;
        self.push_design_select_and_reveal(&r);
    }

    /// Whether `file` is inside the Svelte project of the session (B9).
    fn canvas_ref_in_project(&self, file: &str) -> bool {
        let Some(root) = (self.design.project.as_ref()).map(|p| Path::new(&p.root)) else {
            return false;
        };
        let abs = self.resolve_design_file_path(file);
        match (
            winc_config::files::canonicalize(root).ok(),
            winc_config::files::canonicalize(&abs).ok(),
        ) {
            (Some(root), Some(abs)) => abs.starts_with(&root),
            _ => abs.starts_with(root),
        }
    }

    /// `canvas.idleStopMinutes` with its default of 15 minutes; 0 means never.
    pub(crate) fn canvas_idle_minutes(&self) -> u64 {
        u64::from(self.config.canvas_idle_stop_minutes.unwrap_or(15))
    }

    /// Whether the canvas window is open and shows this window's project.
    pub(crate) fn canvas_open_for_me(&self) -> bool {
        let shared = &self.link.shared;
        if !shared.canvas_open() {
            return false;
        }
        let Some(project) = self.canvas_project() else {
            return false;
        };
        let real = |p: &Path| winc_config::files::canonicalize(p).ok();
        shared.canvas_project().is_some_and(|shown| {
            shown == project
                || match (real(&shown), real(&project)) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                }
        })
    }

    /// Whether this window's design session runs a dev server now.
    pub(crate) fn canvas_server_running(&self) -> bool {
        matches!(self.design.status, DesignStatus::Live { .. }) || self.design.dev_origin.is_some()
    }

    /// The footer light of this window's design session; `None` when there is nothing to show.
    pub(crate) fn canvas_server_state(&self) -> Option<CanvasServerState> {
        if self.design.dev_server_stopped {
            return Some(CanvasServerState::Stopped);
        }
        if self.design.client.is_none() || !self.canvas_server_running() {
            return None;
        }
        if let Some(since) = self.design.canvas_idle_since {
            let minutes = self.canvas_idle_minutes();
            let left = idle_minutes_left(since, Instant::now(), minutes);
            if left > 0 {
                return Some(CanvasServerState::Idle { minutes: left });
            }
        }
        Some(CanvasServerState::Running)
    }

    /// The idle timeout check (sprint 006a, B23b): when the dev server runs and no canvas window
    /// is open for this project, the session stops after `canvas.idleStopMinutes`. Returns the
    /// next deadline so the event loop wakes in time, if there is one.
    pub(crate) fn canvas_idle_tick(&mut self, now: Instant) -> Option<Instant> {
        if self.design.client.is_none() || !self.canvas_server_running() {
            self.design.canvas_idle_since = None;
            return None;
        }
        if self.canvas_open_for_me() {
            self.design.canvas_idle_since = None;
            return None;
        }
        let minutes = self.canvas_idle_minutes();
        if minutes == 0 {
            self.design.canvas_idle_since = None;
            return None;
        }
        let since = *self.design.canvas_idle_since.get_or_insert(now);
        let deadline = since + Duration::from_secs(minutes * 60);
        if now >= deadline {
            self.stop_canvas_server();
            return None;
        }
        Some(deadline)
    }

    /// Stops this window's design session (the dev server and its daemon), as the footer light's
    /// click does (B23a); the light stays grey until a new session starts.
    pub(crate) fn stop_canvas_server(&mut self) {
        self.design.reset_session();
        self.design.dev_server_stopped = true;
        self.sync_design_webview();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use meru_design::DesignEvent;
    use winc_config::Config;
    use winc_editor::Editor;

    use super::*;
    use crate::app::canvas::{CanvasEvent, MessageFrom};
    use crate::app::design::DesignUserEvent;
    use crate::winc::Winc;

    /// The real component library that the engine's own e2e tests use.
    const RTA_UI: &str = "/Users/amrit/fractaldesign/packages/rta-ui";
    /// The canvas server's origin in these tests.
    const SERVER: &str = "http://127.0.0.1:52011";

    /// The real dev server of `rta-ui` runs once at a time: two `vite dev` of one folder share
    /// its `.svelte-kit` folder.
    static REAL_DAEMON: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The fixed widths map to the three breakpoint presets, and anything else (Natural, a
    /// custom width) is Fit (sprint 006b, B5).
    #[test]
    fn canvas_breakpoint_maps_the_fixed_widths() {
        assert_eq!(canvas_breakpoint(Some(1280)), Breakpoint::Desktop);
        assert_eq!(canvas_breakpoint(Some(768)), Breakpoint::Tablet);
        assert_eq!(canvas_breakpoint(Some(390)), Breakpoint::Mobile);
        assert_eq!(canvas_breakpoint(Some(500)), Breakpoint::Fit);
        assert_eq!(canvas_breakpoint(None), Breakpoint::Fit);
    }

    fn rta_ui() -> PathBuf {
        let root = PathBuf::from(RTA_UI);
        assert!(
            root.join("node_modules").is_dir(),
            "{RTA_UI} with its node_modules is needed"
        );
        root
    }

    /// A code window with `root` open, whose daemon events come to the returned receiver.
    fn window_on(root: &Path) -> (App, Receiver<DesignEvent>) {
        let mut editor = Editor::default();
        editor.open_folder(root).unwrap();
        let mut app = App::for_test(editor, Config::default());
        let (send, events) = channel();
        app.design.test_events = Some(send);
        (app, events)
    }

    /// Hands the daemon's events to `app`, as the event loop does, until `done`.
    fn pump(
        app: &mut App,
        events: &Receiver<DesignEvent>,
        what: &str,
        done: impl Fn(&App) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(180);
        while !done(app) {
            let left = deadline.saturating_duration_since(Instant::now());
            match events.recv_timeout(left) {
                Ok(event) => app.handle_design_event(DesignUserEvent::Daemon(event)),
                Err(e) => panic!("{what}: {e}; the session is {:?}", app.design.status),
            }
        }
    }

    fn state(app: &App) -> LiveState {
        app.canvas_live_state(None)
    }

    /// `GET /` on the dev server at `origin`: its HTTP status line.
    fn get(origin: &str) -> String {
        use std::io::{Read, Write};
        let host = origin.trim_start_matches("http://");
        let address = host.replace("localhost", "127.0.0.1");
        let mut stream = std::net::TcpStream::connect(&address)
            .or_else(|_| std::net::TcpStream::connect(host))
            .unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        write!(
            stream,
            "GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut head = [0; 64];
        let n = stream.read(&mut head).unwrap();
        String::from_utf8_lossy(&head[..n])
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn origins_and_project_names() {
        assert_eq!(
            url_origin("http://localhost:5199/__taksha/harness?file=a"),
            "http://localhost:5199"
        );
        assert_eq!(url_origin("http://localhost:5199"), "http://localhost:5199");
        assert_eq!(
            url_origin("http://localhost:5199?x#y"),
            "http://localhost:5199"
        );
        let root = Path::new("/Users/me/apps/fracta");
        assert_eq!(project_name(root, root).as_deref(), Some("."));
        assert_eq!(
            project_name(root, &root.join("apps/site/ui")).as_deref(),
            Some("apps/site/ui")
        );
        assert_eq!(project_name(root, Path::new("/elsewhere")), None);
        // The page names a project inside the open folder, and only a Svelte project.
        let rta = rta_ui();
        assert_eq!(project_dir(&rta, "."), Some(rta.clone()));
        for name in ["..", "../rta-ui", "/tmp", "src", "src/../..", ""] {
            assert_eq!(project_dir(&rta, name), None, "{name}");
        }
    }

    /// B22, B11, B14, B15, B16: no session before `live-start`; `live-start` runs the real dev
    /// server of `rta-ui` in Code mode; Try Again (`live-retry`) runs `retry_design`, and the
    /// live frames move to the new server.
    #[test]
    fn live_start_runs_the_session_in_code_mode_and_retry_restarts_it() {
        let _one = REAL_DAEMON
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let rta = rta_ui();
        let (mut app, events) = window_on(&rta);

        // B22: nothing runs before the canvas asks.
        assert!(app.design.client.is_none());
        assert_eq!(state(&app).state, LiveStatus::Idle);
        assert_eq!(app.design.mode, AppMode::Code);

        app.canvas_live_start(None);
        assert!(app.design.client.is_some(), "{:?}", app.design.status);
        assert!(app.design.started_for_canvas);
        assert_eq!(app.design.mode, AppMode::Code);
        assert_eq!(state(&app).state, LiveStatus::Starting);
        assert_eq!(state(&app).origin, None);

        pump(&mut app, &events, "the first dev server", |app| {
            state(app).state == LiveStatus::Live
        });
        let live = state(&app);
        let first = live.origin.clone().unwrap();
        assert!(first.starts_with("http://"), "{first}");
        assert_eq!(live.project.as_deref(), Some("."));
        assert_eq!(live.error, None);
        assert!(
            live.pages.iter().any(|p| p.route == "/"),
            "{:?}",
            live.pages
        );
        assert!(live.components.len() > 10, "{:?}", live.components);
        assert!(live.components.iter().all(|c| c.file.ends_with(".svelte")));
        assert!(
            live.components.iter().any(|c| c.folder.is_some()),
            "{:?}",
            live.components
        );
        // The pages and components are Design view's.
        let info = app.design.project.as_ref().unwrap();
        assert_eq!(live.pages.len(), info.pages.len());
        assert_eq!(live.components.len(), info.components.len());
        assert_eq!(get(&first), "HTTP/1.1 200 OK");

        // B15: Try Again runs `retry_design`: a new session, still the canvas's.
        app.canvas_live_retry();
        assert_eq!(state(&app).state, LiveStatus::Starting);
        assert_eq!(state(&app).origin, None);
        assert!(app.design.started_for_canvas);
        // B16: the frames load again from the new server.
        pump(&mut app, &events, "the dev server after Try Again", |app| {
            state(app).state == LiveStatus::Live
        });
        let second = state(&app).origin.unwrap();
        assert_ne!(second, first);
        assert_eq!(get(&second), "HTTP/1.1 200 OK");
        assert!(app.design.client.is_some() && app.design.started_for_canvas);

        // A late event of the first daemon does not end the second session.
        let quiet = Instant::now() + Duration::from_millis(500);
        while let Ok(event) = events.recv_timeout(quiet.saturating_duration_since(Instant::now())) {
            app.handle_design_event(DesignUserEvent::Daemon(event));
        }
        assert_eq!(state(&app).origin.as_deref(), Some(second.as_str()));
        assert!(app.design.client.is_some());

        // B15: an error shows with its text.
        app.design.status = DesignStatus::Error("vite failed".to_owned());
        let failed = state(&app);
        assert_eq!(failed.state, LiveStatus::Error);
        assert_eq!(failed.error.as_deref(), Some("vite failed"));
        assert_eq!(failed.origin, None);
    }

    #[allow(clippy::disallowed_methods, reason = "a local test folder")]
    fn two_projects(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("meru_live_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for name in ["site", "docs"] {
            let dir = root.join(name);
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::write(
                dir.join("package.json"),
                r#"{"devDependencies":{"vite":"^6.0.0","svelte":"^5.0.0"}}"#,
            )
            .unwrap();
            std::fs::write(dir.join("src/App.svelte"), format!("<h1>{name}</h1>")).unwrap();
        }
        std::fs::canonicalize(root).unwrap()
    }

    /// B18: the session runs another Svelte project than the one that the canvas asked for: the
    /// page learns `other-project`, and Switch sends `project.open` for the asked one. The real
    /// daemon answers both.
    #[test]
    fn switch_opens_the_project_of_the_live_frame() {
        let root = two_projects("switch");
        let (mut app, events) = window_on(&root);
        let opened =
            |app: &App| app.design.project.is_some() && app.design.pending_project_open.is_none();

        // A new session opens the project that the page names.
        app.canvas_live_start(Some("docs"));
        pump(&mut app, &events, "project.open of docs", opened);
        assert_eq!(app.live_project().as_deref(), Some("docs"));
        // The dev server starts now (it fails later here: the folder has no `vite`).
        assert_eq!(app.design.status, DesignStatus::Starting);
        let other = app.canvas_live_state(Some("site"));
        assert_eq!(other.state, LiveStatus::OtherProject);
        assert_eq!(other.project.as_deref(), Some("docs"));
        assert_eq!(other.wanted_project.as_deref(), Some("site"));
        assert_eq!(
            app.canvas_live_state(Some("docs")).state,
            LiveStatus::Starting
        );

        // Switch: `project.open` of `site` in the same session.
        let before = app.design.pending_project_open;
        app.canvas_switch("site");
        assert!(app.design.pending_project_open.is_some());
        assert_ne!(app.design.pending_project_open, before);
        assert_eq!(app.design.project, None);
        assert_eq!(
            app.canvas_live_state(Some("site")).state,
            LiveStatus::Starting
        );
        pump(&mut app, &events, "project.open of site", opened);
        assert_eq!(app.live_project().as_deref(), Some("site"));
        assert_ne!(
            app.canvas_live_state(Some("site")).state,
            LiveStatus::OtherProject
        );

        // The same project again, or a folder that is not a Svelte project: nothing is sent.
        app.canvas_switch("site");
        assert!(app.design.pending_project_open.is_none());
        app.canvas_switch("../elsewhere");
        app.canvas_switch("site/src");
        assert!(app.design.pending_project_open.is_none());
        assert_eq!(app.live_project().as_deref(), Some("site"));

        drop(app);
        #[allow(clippy::disallowed_methods, reason = "a local test folder")]
        let _ = std::fs::remove_dir_all(&root);
    }

    fn message(text: &str, main_frame: bool, origin: &str) -> CanvasEvent {
        CanvasEvent::Message(
            text.to_owned(),
            MessageFrom {
                main_frame,
                origin: origin.to_owned(),
            },
        )
    }

    fn sent(winc: &Winc) -> LiveState {
        winc.canvas_live_sent_for_test().cloned().unwrap()
    }

    /// B17, B22, B23, B33 through the application layer: without a code window of the canvas's
    /// folder the page learns `no-window`; the start waits for such a window; a live frame
    /// cannot start anything; closing the canvas stops only a session that it started, and not
    /// while Design mode uses it.
    #[test]
    fn the_canvas_runs_and_stops_the_session_of_its_code_window() {
        let _one = REAL_DAEMON
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let rta = rta_ui();
        let mut winc = Winc::new(None, None);
        let open_canvas = |winc: &mut Winc| {
            winc.set_canvas_project_for_test(Some(rta.clone()));
            winc.set_canvas_open_for_test(true);
            winc.set_canvas_origin_for_test(SERVER);
            winc.canvas_event_for_test(message(r#"{"type":"ready"}"#, true, SERVER));
        };
        open_canvas(&mut winc);
        // B17: no code window has the folder open.
        assert_eq!(sent(&winc).state, LiveStatus::NoWindow);
        winc.canvas_event_for_test(message(r#"{"type":"live-start"}"#, true, SERVER));
        assert_eq!(sent(&winc), LiveState::no_window(None));

        // The window of another folder is not the canvas's.
        let elsewhere = two_projects("elsewhere");
        let (other, _other_events) = window_on(&elsewhere);
        let other = winc.add_detached(other);
        winc.settle_for_test();
        winc.canvas_event_for_test(message(r#"{"type":"title","title":"x"}"#, true, SERVER));
        assert_eq!(sent(&winc).state, LiveStatus::NoWindow);
        assert!(winc.app(other).design.client.is_none());

        // The folder opens: the start that waited runs now, in Code mode.
        let (app, _events) = window_on(&rta);
        let key = winc.add_detached(app);
        winc.settle_for_test();
        assert_eq!(winc.canvas_live_window(), Some(key));
        assert!(winc.app(key).design.client.is_none());
        winc.canvas_event_for_test(message(r#"{"type":"title","title":"x"}"#, true, SERVER));
        assert!(winc.app(key).design.client.is_some());
        assert!(winc.app(key).design.started_for_canvas);
        assert_eq!(sent(&winc).state, LiveStatus::Starting);
        assert!(winc.app(other).design.client.is_none());

        // B23: the canvas closes; the session that it started keeps running — it belongs to the
        // project, not to the canvas, so the live frames come back at once.
        winc.close_canvas_for_test();
        assert!(winc.app(key).design.client.is_some());
        assert!(winc.app(key).design.started_for_canvas);

        // The canvas opens again: the session is still there.
        open_canvas(&mut winc);
        assert_ne!(sent(&winc).state, LiveStatus::Idle);
        assert!(winc.app(key).design.client.is_some());

        // B23a: the footer light stops the session; the light turns grey.
        winc.app(key).stop_canvas_server();
        assert!(winc.app(key).design.client.is_none());
        assert!(winc.app(key).design.dev_server_stopped);
        assert_eq!(
            winc.app(key).canvas_server_state(),
            Some(CanvasServerState::Stopped)
        );

        // B33: a live frame (an inner frame of the dev server) cannot start the session again.
        for (main_frame, origin) in [
            (false, "http://localhost:5173"),
            (true, "http://localhost:5173"),
            (false, SERVER),
        ] {
            winc.canvas_event_for_test(message(r#"{"type":"live-start"}"#, main_frame, origin));
            winc.canvas_event_for_test(message(r#"{"type":"live-retry"}"#, main_frame, origin));
            assert!(
                winc.app(key).design.client.is_none(),
                "{main_frame} {origin}"
            );
        }
        assert_eq!(
            winc.app(key).canvas_server_state(),
            Some(CanvasServerState::Stopped)
        );

        drop(winc);
        #[allow(clippy::disallowed_methods, reason = "a local test folder")]
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    /// `idle_minutes_left` rounds up and honors a timeout of 0 (never).
    #[test]
    fn idle_minutes_left_rounds_up_and_honors_zero() {
        let base = Instant::now();
        assert_eq!(idle_minutes_left(base, base, 15), 15);
        assert_eq!(
            idle_minutes_left(base, base + Duration::from_secs(1), 15),
            15
        );
        assert_eq!(
            idle_minutes_left(base, base + Duration::from_secs(60), 15),
            14
        );
        assert_eq!(
            idle_minutes_left(base, base + Duration::from_secs(61), 15),
            14
        );
        assert_eq!(
            idle_minutes_left(base, base + Duration::from_secs(15 * 60), 15),
            0
        );
        assert_eq!(
            idle_minutes_left(base, base + Duration::from_secs(10), 0),
            0
        );
    }

    /// `canvas.idleStopMinutes` defaults to 15 and 0 means never.
    #[test]
    fn canvas_idle_minutes_uses_the_default_and_zero_means_never() {
        let rta = rta_ui();
        let (mut app, _events) = window_on(&rta);
        assert_eq!(app.canvas_idle_minutes(), 15);
        app.config.canvas_idle_stop_minutes = Some(0);
        assert_eq!(app.canvas_idle_minutes(), 0);
        app.config.canvas_idle_stop_minutes = Some(3);
        assert_eq!(app.canvas_idle_minutes(), 3);
    }

    /// B23b: the idle timeout stops the session after a small configured value with no canvas
    /// window open for this project, and the footer light shows the countdown while it waits.
    #[test]
    fn idle_timeout_stops_the_session_after_the_configured_minutes() {
        let _one = REAL_DAEMON
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let rta = rta_ui();
        let (mut app, events) = window_on(&rta);
        app.config.canvas_idle_stop_minutes = Some(1);

        app.canvas_live_start(None);
        pump(&mut app, &events, "the dev server", |app| {
            state(app).state == LiveStatus::Live
        });
        assert!(app.design.client.is_some());
        assert!(app.canvas_server_running());

        // No canvas window is open for this project (the shared state is empty in a test): the
        // first tick starts the countdown and the light shows it.
        let now = Instant::now();
        assert!(app.canvas_idle_tick(now).is_some());
        assert!(app.design.canvas_idle_since.is_some());
        assert!(matches!(
            app.canvas_server_state(),
            Some(CanvasServerState::Idle { .. })
        ));

        // Before the minute is up the session keeps running.
        assert!(
            app.canvas_idle_tick(now + Duration::from_secs(59))
                .is_some()
        );
        assert!(app.design.client.is_some());

        // After the minute it stops, and the light turns grey.
        assert!(
            app.canvas_idle_tick(now + Duration::from_secs(60))
                .is_none()
        );
        assert!(app.design.client.is_none());
        assert!(app.design.dev_server_stopped);
        assert_eq!(app.canvas_server_state(), Some(CanvasServerState::Stopped));

        drop(app);
    }
}
