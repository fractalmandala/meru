//! The canvas window in the application layer (sprint 005): open it for the project of the code
//! window in front, pass its events on, run its keys and menu commands in the code windows, keep
//! its look, its place and its project canvases, and stop its server with Meru.
//!
//! The window itself is `crate::app::canvas`. It is not a [`Slot`](super::Slot): code that walks
//! the code windows never meets it.

use std::path::PathBuf;

#[cfg(target_os = "macos")]
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;

use super::{Winc, WindowKey};
use crate::app::canvas::{CanvasEvent, Followup, LiveRequest, LiveState, Route, Setup};

impl Winc {
    /// What the canvas needs from the code windows: the `canvas.doopPath` setting, the data
    /// folder next to the state file (B18), the remembered project canvases and window place.
    fn canvas_setup(&self) -> Setup {
        let key = self.active_editor_key();
        let slot = self.windows.iter().find(|slot| Some(slot.key) == key);
        let state_path = (self.template.as_ref()).and_then(|t| t.state_path.clone());
        let data_dir = state_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(|dir| dir.join("doop"));
        let Some(slot) = slot else {
            return Setup {
                data_dir,
                ..Setup::default()
            };
        };
        let doop_path = (slot.app.config.canvas_doop_path.as_deref())
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(|path| match path.strip_prefix("~/") {
                Some(rest) => std::env::var_os("HOME").map_or_else(
                    || PathBuf::from(path),
                    |home| PathBuf::from(home).join(rest),
                ),
                None => PathBuf::from(path),
            });
        Setup {
            doop_path,
            data_dir,
            by_project: slot.app.state.canvas_by_project.clone(),
            // The native Meru Canvas (sprint 007): the project->design link and
            // the database under Meru's data folder.
            design_by_project: slot.app.state.canvas_design_by_project.clone(),
            db_path: winc_config::meru_canvas_db_path(),
            frame: slot.app.state.canvas_window,
        }
    }

    /// Opens the canvas window for `project`, or brings it to the front (B7, B12, B13).
    pub(super) fn open_canvas(&mut self, event_loop: &ActiveEventLoop, project: Option<PathBuf>) {
        let look = self
            .active_editor_key()
            .and_then(|key| self.windows.iter().find(|slot| slot.key == key))
            .map(|slot| slot.app.canvas_look());
        let Some(look) = look else {
            return;
        };
        let setup = self.canvas_setup();
        #[cfg(target_os = "macos")]
        self.canvas.open(event_loop, project, look, setup);
        #[cfg(not(target_os = "macos"))]
        let _ = (event_loop, project, look, setup);
        // A native Canvas load that created a design links it in state (B3).
        if let Some((project, id)) = self.canvas.take_pending_link()
            && let Some(key) = self.active_editor_key()
            && let Some(app) = self.by_key(key)
        {
            app.update_state(move |state| {
                state.canvas_design_by_project.insert(project, id);
            });
        }
        if self.canvas.is_open() {
            self.remember_canvas_window(true);
        }
    }

    /// Writes whether the canvas window is open, and where it is, into the state file (B9).
    fn remember_canvas_window(&mut self, open: bool) {
        let frame = self.canvas.frame();
        let Some(key) = self.active_editor_key() else {
            return;
        };
        if let Some(app) = self.by_key(key) {
            app.update_state(move |state| {
                state.canvas_open = open;
                if frame.is_some() {
                    state.canvas_window = frame;
                }
            });
        }
    }

    /// An event of the canvas window's page or of its server.
    pub(super) fn canvas_event(&mut self, event: CanvasEvent) {
        match self.canvas.event(event) {
            Some(Followup::Remember(project, id)) => {
                let Some(key) = self.active_editor_key() else {
                    return;
                };
                if let Some(app) = self.by_key(key) {
                    app.update_state(move |state| {
                        state.canvas_by_project.insert(project, id);
                    });
                }
            }
            Some(Followup::Route(route)) => self.canvas_route(route),
            Some(Followup::Live(request)) => self.canvas_live(request),
            None => {}
        }
    }

    /// The code window that runs the live frames of the canvas: only the one that has the
    /// canvas's project folder open (B17), not the window used last.
    pub(crate) fn canvas_live_window(&self) -> Option<WindowKey> {
        let project = self.canvas.project()?;
        self.shared.window_with(project, None)
    }

    /// What the canvas page asks of the design session (sprint 006a): it goes to the code window
    /// of the canvas. Without one the page learns `no-window`, and a start waits for one (B17).
    fn canvas_live(&mut self, request: LiveRequest) {
        let Some(key) = self.canvas_live_window() else {
            if matches!(request, LiveRequest::Start(_)) {
                self.canvas.set_live_waiting(true);
            }
            let state = LiveState::no_window(self.canvas.live_wanted());
            self.canvas.set_live(state);
            return;
        };
        let raise = matches!(&request, LiveRequest::Open(..) | LiveRequest::Design(_));
        if raise {
            self.raise_code_window(key);
        }
        if let Some(app) = self.by_key(key) {
            match request {
                LiveRequest::Start(project) => app.canvas_live_start(project.as_deref()),
                LiveRequest::Retry => app.canvas_live_retry(),
                LiveRequest::Switch(project) => app.canvas_switch(&project),
                LiveRequest::Select(live, r#ref) => app.canvas_select(&live, &r#ref),
                LiveRequest::Open(live, r#ref) => app.canvas_open(&live, &r#ref),
                LiveRequest::Design(live) => app.canvas_design(&live),
                LiveRequest::OpenFile(live) => app.canvas_open_file(&live),
            }
        }
        self.sync_canvas_live();
    }

    /// Gives the canvas page the state of the design session of its code window, once the page
    /// is ready and when the state changed.
    fn sync_canvas_live(&mut self) {
        if !self.canvas.ready() {
            return;
        }
        let wanted = self.canvas.live_wanted().map(str::to_owned);
        let state = match self.canvas_live_window() {
            Some(key) => {
                let waited = self.canvas.take_live_waiting();
                let Some(app) = self.by_key(key) else {
                    return;
                };
                if waited {
                    app.canvas_live_start(wanted.as_deref());
                }
                app.canvas_live_state(wanted.as_deref())
            }
            None => LiveState::no_window(wanted.as_deref()),
        };
        self.canvas.set_live(state);
    }

    /// A window event of the canvas window.
    pub(super) fn canvas_window_event(&mut self, event: &WindowEvent) {
        if self.canvas.window_event(event) {
            self.canvas_closed();
        }
        self.canvas_export();
    }

    /// Runs a waiting Export Svelte press from the Canvas window (B15, B16):
    /// the selected frame becomes `<project>/src/<Frame>.svelte` through the
    /// Canvas service in the project's code window, and the written file opens
    /// there as a tab (which comes to the front). Without a selected frame the
    /// whole design exports to `CanvasExport.svelte`. Nothing happens when no
    /// press waits, or when no code window has a project open.
    pub(crate) fn canvas_export(&mut self) {
        let Some(press) = self.canvas.take_pending_export() else {
            return;
        };
        let Some(key) = self.canvas_code_window() else {
            eprintln!("meru: the Canvas export needs a code window with the project open");
            return;
        };
        let Some(app) = self.by_key(key) else {
            return;
        };
        let Some(project) = app.editor.root().map(std::path::Path::to_path_buf) else {
            eprintln!("meru: the Canvas export needs a code window with a project folder");
            return;
        };
        let name = crate::app::canvas_agent::export_file_name(&press.frame_name);
        let out = project.join("src").join(format!("{name}.svelte"));
        match app.canvas_export_open(press.root, out) {
            Ok(written) => {
                eprintln!("meru: exported {}", written.display());
                self.raise_code_window(key);
            }
            Err(err) => eprintln!("meru: the Canvas export failed: {err}"),
        }
    }

    /// The canvas window has closed: remember that (B9). When it was the last window on screen
    /// and `editor.quitOnLastWindowClose` is on, Meru quits, as it does when the last code window
    /// closes. The design session of the project keeps running (sprint 006a, B23): it belongs to
    /// the project, not to the canvas, and its idle timeout (B23b) runs in the code window's tick.
    fn canvas_closed(&mut self) {
        self.remember_canvas_window(false);
        self.refresh_shared();
        let shown = (self.windows.iter())
            .any(|slot| !slot.app.is_settings_window() && !slot.app.window.hidden);
        if shown || self.quitting.is_some() {
            return;
        }
        let key = self.active_editor_key();
        if let Some(app) = key.and_then(|key| self.by_key(key))
            && app.last_window_quits()
        {
            app.request_quit();
        }
    }

    /// Whether the menu command `tag` came while the canvas window was in front; then it runs as
    /// the canvas runs its keys (B10, B11) and the code window does not get it as it is.
    #[cfg(target_os = "macos")]
    pub(super) fn canvas_menu_command(&mut self, event_loop: &ActiveEventLoop, tag: isize) -> bool {
        if !self.canvas.focused() {
            return false;
        }
        let route = match crate::app::command_menu_action(tag) {
            Some(action) => crate::app::canvas::route_actions(vec![action]),
            // The Mode menu: Code or Design mode belongs to the code window.
            None => Route::InCode(Vec::new()),
        };
        match route {
            Route::InCode(actions) if actions.is_empty() => {
                if let Some(key) = self.canvas_code_window() {
                    self.raise_code_window(key);
                    if let Some(app) = self.by_key(key) {
                        app.user_event(event_loop, crate::app::UserEvent::CommandMenu(tag));
                    }
                }
            }
            route => self.canvas_route(route),
        }
        true
    }

    /// The code window for the canvas's commands: the one that has the canvas's project open,
    /// else the code window used last (B11).
    pub(crate) fn canvas_code_window(&self) -> Option<WindowKey> {
        let project = self.canvas.project();
        project
            .and_then(|project| self.shared.window_with(project, None))
            .or_else(|| self.recent_editor_key(true))
            .or_else(|| self.active_editor_key())
    }

    /// Brings code window `key` to the front and makes it the current window.
    fn raise_code_window(&mut self, key: WindowKey) {
        if let Some(app) = self.by_key(key) {
            app.raise();
        }
        self.activate(key);
    }

    /// Does what a ⌘ key or menu command of the canvas window means (B8, B10, B11).
    pub(crate) fn canvas_route(&mut self, route: Route) {
        match route {
            Route::Front | Route::Nothing => {}
            Route::Edit(action) => {
                #[cfg(target_os = "macos")]
                crate::macos::send_standard_action(action);
                #[cfg(not(target_os = "macos"))]
                let _ = action;
            }
            Route::Menu(stroke) => {
                #[cfg(target_os = "macos")]
                crate::macos::perform_menu_key(stroke);
                #[cfg(not(target_os = "macos"))]
                let _ = stroke;
            }
            Route::Close => {
                self.canvas.close();
                self.canvas_closed();
            }
            Route::NextWindow => {
                if let Some(key) = self.canvas_code_window() {
                    self.raise_code_window(key);
                }
            }
            Route::InApp(actions) => {
                let key = self.active_editor_key();
                if let Some(app) = key.and_then(|key| self.by_key(key)) {
                    app.run_canvas_actions(&actions);
                }
            }
            Route::InCode(actions) => {
                let Some(key) = self.canvas_code_window() else {
                    return;
                };
                self.raise_code_window(key);
                if let Some(app) = self.by_key(key) {
                    app.run_canvas_actions(&actions);
                }
            }
        }
    }

    /// After each event: the canvas follows Meru's look (B16), and its server stops when neither
    /// the canvas window nor a code window is on screen (B4).
    pub(super) fn sync_canvas(&mut self) {
        if !self.canvas.is_open() {
            let shown = (self.windows.iter())
                .any(|slot| !slot.app.is_settings_window() && !slot.app.window.hidden);
            if self.canvas.server_up() && !shown && self.quitting.is_none() {
                self.canvas.stop_server(false);
            }
            return;
        }
        let look = self
            .active_editor_key()
            .and_then(|key| self.windows.iter().find(|slot| slot.key == key))
            .map(|slot| slot.app.canvas_look());
        if let Some(look) = look {
            self.canvas.set_look(look);
        }
        self.sync_canvas_live();
    }

    /// At the start: opens the canvas window again when it was open at the last quit (B9).
    pub(super) fn restore_canvas(&mut self) {
        if self.canvas_restored {
            return;
        }
        self.canvas_restored = true;
        let key = self.active_editor_key();
        let Some(slot) = self.windows.iter().find(|slot| Some(slot.key) == key) else {
            return;
        };
        if slot.app.state.canvas_open && self.template.is_some() {
            let project = slot.app.canvas_project();
            self.shared.request(super::Request::OpenCanvas(project));
        }
    }

    /// Meru quits: write whether the canvas window was open and where (B9), then stop the server
    /// and wait for it (B4).
    pub(super) fn record_canvas_exit(&mut self) {
        let open = self.canvas.is_open();
        let frame = self.canvas.frame();
        if let Some(path) = self.template.as_ref().and_then(|t| t.state_path.clone()) {
            let (_, result) =
                winc_config::State::update(&path, &winc_config::State::default(), |state| {
                    state.canvas_open = open;
                    if frame.is_some() {
                        state.canvas_window = frame;
                    }
                });
            if let Err(e) = result {
                eprintln!("meru: the canvas window's state could not be written: {e}");
            }
        }
        self.canvas.hide();
        self.canvas.stop_server(true);
    }
}

#[cfg(test)]
impl Winc {
    /// Test only: the canvas shows the canvas of `project`.
    pub(crate) fn set_canvas_project_for_test(&mut self, project: Option<PathBuf>) {
        self.canvas.set_project_for_test(project);
    }

    /// Test only: the Canvas window pressed Export Svelte for `root`
    /// (`None`: the whole design) named `frame_name`.
    pub(crate) fn canvas_export_pressed_for_test(
        &mut self,
        root: Option<String>,
        frame_name: &str,
    ) {
        self.canvas.export_pressed_for_test(root, frame_name);
    }

    /// Test only: the canvas window counts as open (tests have no window to show it in).
    pub(crate) fn set_canvas_open_for_test(&mut self, open: bool) {
        self.canvas.set_open_for_test(open);
    }

    /// Test only: the canvas window closes as with ⌘W in it.
    pub(crate) fn close_canvas_for_test(&mut self) {
        self.canvas_route(Route::Close);
    }

    /// Test only: an event of the canvas window's page, then the step after each event.
    pub(crate) fn canvas_event_for_test(&mut self, event: CanvasEvent) {
        self.canvas_event(event);
        self.sync_canvas();
    }

    /// Test only: the running canvas server's address, as if it had started.
    pub(crate) fn set_canvas_origin_for_test(&mut self, origin: &str) {
        self.canvas.set_server_origin_for_test(origin);
    }

    /// Test only: the live state last given to the canvas page.
    pub(crate) fn canvas_live_sent_for_test(&self) -> Option<&LiveState> {
        self.canvas.live_sent_for_test()
    }
}
