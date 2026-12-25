//! The canvas window (sprint 005): a second kind of Meru window that shows the personal Doop.
//!
//! It is a `winit` window with one `WKWebView` that fills it (the host of the Design surface with
//! the script handler `meruCanvas`), and no CPUI drawing. It is not an [`App`]: [`Canvas`] lives
//! in the application layer (`crate::winc`) next to the code windows, so nothing that walks the
//! code windows sees it.
//!
//! - The server ([`meru_canvas::DoopServer`]) starts the first time the window opens and stops
//!   when Meru quits, or when the canvas window is closed and no code window is shown.
//! - The window shows a page of its own while the server starts, when it fails and when it
//!   stops ([`page_html`]), then the project canvas through the sign-in address.
//! - A ⌘ key that the canvas did not use comes back as a `key` message; Meru runs what its keymap
//!   gives for it ([`route_stroke`]): window keys here, everything else in the code window of the
//!   same project.

use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::sync::Arc;

use cpui_render::Color;
use winc_config::WindowFrame;
#[cfg(target_os = "macos")]
use winit::event_loop::ActiveEventLoop;
use winit::event_loop::EventLoopProxy;
#[cfg(target_os = "macos")]
use winit::window::Window;
use winit::window::WindowId;

use super::{App, UserEvent};
use crate::keymap::{self, Action, Context, KeyCode, Lookup, Mods, Stroke};
use crate::theme::Palette;
use crate::winc::{Envelope, Recipient, Request};
use meru_design::ElementRef;

/// The script message handler of the canvas page (`window.webkit.messageHandlers.meruCanvas`).
pub(crate) const HANDLER: &str = "meruCanvas";

/// The frame that posted a message to `meruCanvas` (`WKScriptMessage.frameInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageFrom {
    /// The page's main frame (not an `<iframe>`).
    pub main_frame: bool,
    /// The frame's security origin, `protocol://host[:port]`; empty when opaque.
    pub origin: String,
}

/// Events of the canvas window and its server, sent back to the event loop.
#[derive(Debug)]
pub enum CanvasEvent {
    /// A message of the page, as the JSON string that it posted, and the frame that posted it.
    Message(String, MessageFrom),
    /// The server of start `.0` is running, or could not start.
    Started(
        u64,
        Result<Box<meru_canvas::DoopServer>, meru_canvas::StartError>,
    ),
    /// The canvas of project `.1` (start `.0`): its id, or why there is none.
    Opened(u64, Option<PathBuf>, Result<String, String>),
    /// The server of start `.0` exited while it ran; the last lines of its output.
    Exited(u64, Vec<String>),
}

/// A message of the canvas page (see `apps/doop/src/lib/meruBridge.ts`) or of Meru's own pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PageMessage {
    /// The web app has mounted: it takes `window.__meru.setMode` now.
    Ready,
    /// The open canvas's name, or `Canvases` on the list.
    Title(String),
    /// A ⌘ key that the canvas did not use.
    Key(Stroke),
    /// Try Again (`retry`) or Restart (`restart`) on Meru's own error pages, with the page's
    /// nonce.
    Retry(Option<String>),
    /// The picker opened or a live frame shows (sprint 006a): run the design session, for the
    /// Svelte project `.0` once the canvas knows one.
    LiveStart(Option<String>),
    /// Try Again on a live frame (B15).
    LiveRetry,
    /// Switch on a live frame of another Svelte project (B18).
    LiveSwitch(String),
    /// An element was clicked inside a live frame (sprint 006b, B5): the frame and the element.
    LiveSelect(LiveTarget, Box<ElementRef>),
    /// An element was double-clicked inside a live frame (B8).
    LiveOpen(LiveTarget, Box<ElementRef>),
    /// Open in Design view from the frame menu (B12).
    LiveDesign(LiveTarget),
    /// Open the target file in a code-window tab without focus (B17).
    LiveOpenFile(LiveTarget),
}

/// A live frame as the page names it: what it shows and its width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LiveTarget {
    /// The Svelte project, relative to the Meru folder (`.` for the folder itself).
    pub project: String,
    /// The target: a route (`/about`) for a page, a `.svelte` file for a component.
    pub target: String,
    /// `page` or `component`.
    pub page: bool,
    /// The frame's width in pixels when it is one of the fixed widths; `None` for Natural or a
    /// custom width (B5: the breakpoint is Fit then).
    pub width: Option<u32>,
}

/// What the canvas page asks of the design session of its code window (sprint 006a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LiveRequest {
    /// `live-start`: run the session (B22: only on this request).
    Start(Option<String>),
    /// `live-retry`: start the session again, as Retry in Design view (B15).
    Retry,
    /// `live-switch`: open Svelte project `.0` in the session (B18).
    Switch(String),
    /// `live-select`: select the element in Design view (B5).
    Select(LiveTarget, Box<ElementRef>),
    /// `live-open`: open the element's source at its line (B8).
    Open(LiveTarget, Box<ElementRef>),
    /// `live-design`: open the target in Design view (B12).
    Design(LiveTarget),
    /// `live-open-file`: open the target file in a tab (B17).
    OpenFile(LiveTarget),
}

/// The state of the design session for the live frames, as the page gets it with
/// `window.__meru.setLive(…)` (see `apps/doop/src/lib/meruBridge.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LiveStatus {
    /// No session: the canvas has not asked for one (B22), or it stopped.
    #[default]
    Idle,
    /// The engine or the dev server starts (B14, B16).
    Starting,
    /// The dev server runs at `origin` (B11).
    Live,
    /// The session failed: `error`, with Try Again (B15).
    Error,
    /// No code window has the canvas's project folder open (B17).
    NoWindow,
    /// The session runs `project`, not the `wantedProject` of the canvas (B18).
    OtherProject,
}

impl LiveStatus {
    /// The name on the page.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Starting => "starting",
            Self::Live => "live",
            Self::Error => "error",
            Self::NoWindow => "no-window",
            Self::OtherProject => "other-project",
        }
    }
}

/// A page of the Svelte project, for the picker (B3, B5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LivePage {
    /// The route, for example `/about` or `/blog/[slug]`.
    pub route: String,
    /// The route has a `[param]` and cannot be picked (B5).
    pub dynamic: bool,
    /// The `+page.svelte`, relative to the Svelte project.
    pub file: Option<String>,
}

/// A component of the Svelte project, for the picker (B3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LiveComponent {
    /// The name that Design view shows.
    pub name: String,
    /// The `.svelte` file, relative to the Svelte project (the harness's `?file=`).
    pub file: String,
    /// The folder that Design view groups it under.
    pub folder: Option<String>,
}

/// What `window.__meru.setLive(…)` gives the canvas page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct LiveState {
    /// The state of the session.
    pub state: LiveStatus,
    /// The Svelte project that the session runs, relative to the open folder (`.` for the
    /// folder itself); `None` before the project is known.
    pub project: Option<String>,
    /// The Svelte project that the canvas asked for last (`live-start`, `live-switch`).
    pub wanted_project: Option<String>,
    /// `http://localhost:<port>` of the running dev server; only while it runs.
    pub origin: Option<String>,
    /// The pages of the project.
    pub pages: Vec<LivePage>,
    /// The components of the project.
    pub components: Vec<LiveComponent>,
    /// The error of the session (`error`).
    pub error: Option<String>,
}

impl LiveState {
    /// No code window has the canvas's project folder open (B17).
    pub(crate) fn no_window(wanted: Option<&str>) -> LiveState {
        LiveState {
            state: LiveStatus::NoWindow,
            wanted_project: wanted.map(str::to_owned),
            ..LiveState::default()
        }
    }

    /// The state as the page reads it.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        let pages: Vec<_> = (self.pages.iter())
            .map(|p| serde_json::json!({ "route": p.route, "dynamic": p.dynamic, "file": p.file }))
            .collect();
        let components: Vec<_> = (self.components.iter())
            .map(|c| serde_json::json!({ "name": c.name, "file": c.file, "folder": c.folder }))
            .collect();
        serde_json::json!({
            "state": self.state.as_str(),
            "project": self.project,
            "wantedProject": self.wanted_project,
            "origin": self.origin,
            "pages": pages,
            "components": components,
            "error": self.error,
        })
    }
}

/// A physical pointer position as logical points at `scale` (see `window_event`).
fn to_logical(x: f32, y: f32, scale: f32) -> (f32, f32) {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    (x / scale, y / scale)
}

/// Reads a message that the page posted; `None` for anything else.
pub(crate) fn parse_message(text: &str) -> Option<PageMessage> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let field = |name: &str| json.get(name).and_then(serde_json::Value::as_str);
    let flag = |name: &str| json.get(name).and_then(serde_json::Value::as_bool) == Some(true);
    match field("type")? {
        "ready" => Some(PageMessage::Ready),
        "retry" | "restart" => Some(PageMessage::Retry(field("nonce").map(str::to_owned))),
        "title" => Some(PageMessage::Title(field("title")?.to_owned())),
        "live-start" => Some(PageMessage::LiveStart(
            field("project")
                .filter(|project| !project.is_empty())
                .map(str::to_owned),
        )),
        "live-retry" => Some(PageMessage::LiveRetry),
        "live-switch" => Some(PageMessage::LiveSwitch(
            field("project")
                .filter(|project| !project.is_empty())?
                .to_owned(),
        )),
        "live-select" | "live-open" | "live-design" | "live-open-file" => {
            let live = json.get("live").and_then(parse_live_target)?;
            match field("type")? {
                "live-select" => Some(PageMessage::LiveSelect(
                    live,
                    Box::new(serde_json::from_value(json.get("ref")?.clone()).ok()?),
                )),
                "live-open" => Some(PageMessage::LiveOpen(
                    live,
                    Box::new(serde_json::from_value(json.get("ref")?.clone()).ok()?),
                )),
                "live-design" => Some(PageMessage::LiveDesign(live)),
                _ => Some(PageMessage::LiveOpenFile(live)),
            }
        }
        "key" if flag("meta") => {
            let stroke = stroke_of(
                field("key").unwrap_or(""),
                field("code").unwrap_or(""),
                (flag("shift"), flag("alt"), flag("ctrl")),
            )?;
            Some(PageMessage::Key(stroke))
        }
        _ => None,
    }
}

/// Reads the `live` object of a live-select/live-open/live-design/live-open-file message.
fn parse_live_target(json: &serde_json::Value) -> Option<LiveTarget> {
    let project = json.get("project")?.as_str()?.to_owned();
    let page = match json.get("kind")?.as_str()? {
        "page" => true,
        "component" => false,
        _ => return None,
    };
    let target = json.get("target")?.as_str()?.to_owned();
    let width = match json.get("width") {
        Some(serde_json::Value::Number(n)) => n.as_u64().map(|w| w as u32),
        Some(serde_json::Value::String(s)) => s.parse::<u32>().ok(),
        _ => None,
    };
    Some(LiveTarget {
        project,
        target,
        page,
        width,
    })
}

/// Whether the canvas window takes `message` from the frame `from` (fix round 1 of sprint 005).
///
/// The handler `meruCanvas` is there for every frame of the page, and the frames of a canvas are
/// HTML that anybody may have written. So only the main frame counts, and each kind of page may
/// send only its own messages:
///
/// - the canvas page, from exactly `server` (`http://127.0.0.1:<port>` of the running server):
///   `ready`, `title`, `key`, and `live-start`, `live-retry` and `live-switch` (B33: a live frame
///   is an `<iframe>` of the dev server, so it never counts);
/// - Meru's own pages (`page_nonce` is the nonce of the one shown now): `retry` and `restart`,
///   with that nonce. They are HTML strings without a base address, so their origin is opaque
///   (empty), as it is for a sandboxed frame: the nonce is what tells them apart.
pub(crate) fn accepts(
    message: &PageMessage,
    from: &MessageFrom,
    server: Option<&str>,
    page_nonce: Option<&str>,
) -> bool {
    if !from.main_frame {
        return false;
    }
    match message {
        PageMessage::Retry(nonce) => {
            from.origin.is_empty()
                && page_nonce.is_some_and(|page| !page.is_empty() && nonce.as_deref() == Some(page))
        }
        PageMessage::Ready
        | PageMessage::Title(_)
        | PageMessage::Key(_)
        | PageMessage::LiveStart(_)
        | PageMessage::LiveRetry
        | PageMessage::LiveSwitch(_)
        | PageMessage::LiveSelect(_, _)
        | PageMessage::LiveOpen(_, _)
        | PageMessage::LiveDesign(_)
        | PageMessage::LiveOpenFile(_) => server.is_some_and(|server| from.origin == server),
    }
}

/// The key of a DOM `KeyboardEvent.code` (the key's place, as on a US keyboard).
fn key_of_code(code: &str) -> Option<KeyCode> {
    if let Some(letter) = code.strip_prefix("Key")
        && let [c] = letter.as_bytes()
        && c.is_ascii_uppercase()
    {
        return Some(KeyCode::Char(char::from(c.to_ascii_lowercase())));
    }
    if let Some(digit) = code.strip_prefix("Digit")
        && let [c] = digit.as_bytes()
        && c.is_ascii_digit()
    {
        return Some(KeyCode::Char(char::from(*c)));
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Some(KeyCode::F(n));
    }
    Some(match code {
        "Minus" => KeyCode::Char('-'),
        "Equal" => KeyCode::Char('='),
        "BracketLeft" => KeyCode::Char('['),
        "BracketRight" => KeyCode::Char(']'),
        "Backslash" => KeyCode::Char('\\'),
        "Semicolon" => KeyCode::Char(';'),
        "Quote" => KeyCode::Char('\''),
        "Comma" => KeyCode::Char(','),
        "Period" => KeyCode::Char('.'),
        "Slash" => KeyCode::Char('/'),
        "Backquote" => KeyCode::Char('`'),
        _ => return key_of_name(code),
    })
}

/// The key of a named DOM key (`KeyboardEvent.key` or `code`): Enter, arrows and so on.
fn key_of_name(name: &str) -> Option<KeyCode> {
    Some(match name {
        "Enter" | "NumpadEnter" => KeyCode::Enter,
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Tab" => KeyCode::Tab,
        "Space" | " " => KeyCode::Space,
        "Escape" => KeyCode::Escape,
        "ArrowUp" => KeyCode::Up,
        "ArrowDown" => KeyCode::Down,
        "ArrowLeft" => KeyCode::Left,
        "ArrowRight" => KeyCode::Right,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "Insert" => KeyCode::Insert,
        _ => return None,
    })
}

/// The stroke of a forwarded ⌘ key: the key's place (`code`) first, as Meru's own keys use the
/// US key under ⌘ (`keymap::us_char`), then the typed `key`.
pub(crate) fn stroke_of(
    key: &str,
    code: &str,
    (shift, alt, ctrl): (bool, bool, bool),
) -> Option<Stroke> {
    let named = || {
        let mut chars = key.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_whitespace() => Some(KeyCode::Char(c.to_ascii_lowercase())),
            _ => key_of_name(key),
        }
    };
    let key = key_of_code(code).or_else(named)?;
    let mut mods = Mods::META;
    for (on, m) in [(shift, Mods::SHIFT), (alt, Mods::ALT), (ctrl, Mods::CTRL)] {
        if on {
            mods = mods | m;
        }
    }
    Some(Stroke { key, mods })
}

/// What a command means while the canvas window is in front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    /// The canvas window stays in front (`Canvas: Open`).
    Front,
    /// Close the canvas window (⌘W).
    Close,
    /// Go to the code window (⌘\`, the window cycle that the page took).
    NextWindow,
    /// Run in the code window without bringing it forward: Quit, Settings, New Window.
    InApp(Vec<Action>),
    /// Bring the code window of the canvas's project forward and run there (B11).
    InCode(Vec<Action>),
    /// Not in Meru's keymap: offer it to the menu bar (⌘M, ⌘H, ⌃⌘F, the Mode menu).
    Menu(Stroke),
    /// An Edit menu item (Undo, Copy, …) picked with the pointer: the web view's own standard
    /// action, named by its `AppKit` selector (`undo:`, `copy:`, …).
    Edit(&'static str),
    /// Nothing to do.
    Nothing,
}

/// Where the commands `actions` (the first that runs wins) go from the canvas window.
pub(crate) fn route_actions(actions: Vec<Action>) -> Route {
    match actions.first() {
        None => Route::Nothing,
        Some(Action::CanvasOpen) => Route::Front,
        Some(Action::CloseTab | Action::CloseWindow) => Route::Close,
        Some(Action::Undo) => Route::Edit("undo:"),
        Some(Action::Redo) => Route::Edit("redo:"),
        Some(Action::Cut) => Route::Edit("cut:"),
        Some(Action::Copy) => Route::Edit("copy:"),
        Some(Action::Paste) => Route::Edit("paste:"),
        Some(Action::SelectAll) => Route::Edit("selectAll:"),
        Some(Action::Quit | Action::Settings | Action::NewWindow | Action::Restart) => {
            Route::InApp(actions)
        }
        Some(_) => Route::InCode(actions),
    }
}

/// Where a ⌘ key from the canvas goes: Meru's keymap as anywhere outside the editor.
pub(crate) fn route_stroke(stroke: Stroke) -> Route {
    if stroke.key == KeyCode::Char('`') {
        return Route::NextWindow;
    }
    match keymap::lookup(&keymap::current(), stroke, None, Context::Other) {
        Lookup::Run(actions) => route_actions(actions),
        // A chord's second key has no ⌘ and stays in the page: chords do not reach Meru.
        Lookup::Chord => Route::Nothing,
        Lookup::None => Route::Menu(stroke),
    }
}

/// The window title: `Canvas — <project>`, or `Canvas` without a project (B17).
pub(crate) fn window_title(project: Option<&Path>) -> String {
    match project.and_then(project_name) {
        Some(name) => winc_i18n::t!("canvas-window-title", project = name.as_str()),
        None => winc_i18n::t!("canvas-window-title-plain").to_owned(),
    }
}

/// The name of a project: its folder's name (B12: the canvas is named after the folder).
pub(crate) fn project_name(project: &Path) -> Option<String> {
    let name = project.file_name()?.to_string_lossy().into_owned();
    (!name.is_empty()).then_some(name)
}

/// Meru's colors for the canvas window: its title bar and its own pages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
    /// Dark mode.
    pub dark: bool,
    /// The window's background (Meru's frame color).
    pub bg: Color,
    /// The text color.
    pub text: Color,
    /// Quieter text.
    pub muted: Color,
    /// The button color.
    pub accent: Color,
    /// Text on the button.
    pub on_accent: Color,
    /// Lines and the log's box.
    pub border: Color,
    /// Interface font size, the same `ViewFonts::ui` the editor uses.
    pub ui: f32,
    /// Secondary font size, the same `ViewFonts::ui_small` the editor uses.
    pub ui_small: f32,
    /// Design probe is on in the code window.
    pub probe: bool,
}

impl Look {
    /// The look of a code window's palette.
    pub(crate) fn of(palette: &Palette) -> Look {
        Look {
            dark: palette.dark,
            bg: palette.frame_bg,
            text: palette.text,
            muted: palette.text_muted,
            accent: palette.accent,
            on_accent: palette.text_on_accent,
            border: palette.border,
            ui: 13.0,
            ui_small: 11.0,
            probe: false,
        }
    }
}

/// The look before a code window gave one (not reached in practice: opening sets it).
const FALLBACK: Look = Look {
    dark: true,
    bg: Color::hex(0x1e1f22),
    text: Color::hex(0xdfe1e5),
    muted: Color::hex(0x9da0a8),
    accent: Color::hex(0x3574f0),
    on_accent: Color::hex(0xffffff),
    border: Color::hex(0x393b40),
    ui: 13.0,
    ui_small: 11.0,
    probe: false,
};

/// A CSS color.
fn css(color: Color) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "rgba({}, {}, {}, {:.3})",
        byte(color.r),
        byte(color.g),
        byte(color.b),
        color.a
    )
}

/// Text made safe for HTML.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// One of Meru's own pages in the canvas window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Page {
    /// "Starting the canvas…" (B5).
    Starting,
    /// The start failed: the error and the server's last lines, with Try Again (B5).
    Failed(String, Vec<String>),
    /// The server stopped while Meru ran: its last lines, with Restart (B6).
    Stopped(Vec<String>),
}

/// The HTML of `page` in Meru's colors `look`. The button posts `{type:'retry'}` (Try Again) or
/// `{type:'restart'}` (Restart) to Meru, with `nonce` (see [`accepts`]).
pub(crate) fn page_html(page: &Page, look: &Look, nonce: &str) -> String {
    let (heading, body, log, button) = match page {
        Page::Starting => (
            winc_i18n::t!("canvas-starting").to_owned(),
            String::new(),
            &[][..],
            None,
        ),
        Page::Failed(message, log) => (
            winc_i18n::t!("canvas-failed-title").to_owned(),
            message.clone(),
            &log[..],
            Some(winc_i18n::t!("canvas-try-again")),
        ),
        Page::Stopped(log) => (
            winc_i18n::t!("canvas-stopped-title").to_owned(),
            winc_i18n::t!("canvas-stopped-body").to_owned(),
            &log[..],
            Some(winc_i18n::t!("canvas-restart")),
        ),
    };
    let spinner = if *page == Page::Starting {
        r#"<div class="spin" aria-hidden="true"></div>"#
    } else {
        ""
    };
    let body = if body.is_empty() {
        String::new()
    } else {
        format!(r#"<p class="body">{}</p>"#, escape(&body))
    };
    // The last 40 lines are enough to see why; the page keeps all 200 out of sight.
    let tail = &log[log.len().saturating_sub(40)..];
    let log = if tail.is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="heading">{}</p><pre>{}</pre>"#,
            escape(winc_i18n::t!("canvas-log-heading")),
            escape(&tail.join("\n"))
        )
    };
    let kind = if matches!(page, Page::Stopped(_)) {
        "restart"
    } else {
        "retry"
    };
    // The nonce is hex digits: nothing in it needs escaping in the script or the attribute.
    let nonce: String = nonce.chars().filter(char::is_ascii_hexdigit).collect();
    let button = button.map_or(String::new(), |label| {
        format!(
            r#"<button onclick="window.webkit.messageHandlers.{HANDLER}.postMessage(JSON.stringify({{type:'{kind}',nonce:'{nonce}'}}))">{}</button>"#,
            escape(label)
        )
    });
    format!(
        r#"<!doctype html><html lang="en" data-meru-page="{kind}"><head><meta charset="utf-8"><style>
html,body{{margin:0;height:100%;background:{bg};color:{text};font:13px/1.5 -apple-system,BlinkMacSystemFont,"Helvetica Neue",sans-serif;-webkit-user-select:text;color-scheme:{scheme}}}
main{{box-sizing:border-box;height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:32px;gap:12px}}
h1{{font-size:15px;font-weight:600;margin:0}}
.body{{margin:0;max-width:560px;text-align:center;color:{muted}}}
.heading{{margin:8px 0 0;color:{muted};font-size:11px;text-transform:uppercase;letter-spacing:.04em}}
pre{{box-sizing:border-box;margin:0;width:min(760px,100%);max-height:40vh;overflow:auto;padding:10px 12px;border:1px solid {border};border-radius:8px;font:11px/1.45 ui-monospace,Menlo,monospace;color:{muted};white-space:pre-wrap}}
button{{margin-top:6px;padding:6px 16px;border:0;border-radius:6px;background:{accent};color:{on_accent};font:inherit;font-weight:600;cursor:default}}
.spin{{width:18px;height:18px;border-radius:50%;border:2px solid {border};border-top-color:{accent};animation:spin .8s linear infinite}}
@keyframes spin{{to{{transform:rotate(360deg)}}}}
</style></head><body><main>{spinner}<h1>{heading}</h1>{body}{log}{button}</main>
<script>for(const p of document.querySelectorAll('pre'))p.scrollTop=p.scrollHeight</script></body></html>"#,
        kind = match page {
            Page::Starting => "starting",
            Page::Failed(..) => "failed",
            Page::Stopped(..) => "stopped",
        },
        bg = css(look.bg),
        text = css(look.text),
        muted = css(look.muted),
        border = css(look.border),
        accent = css(look.accent),
        on_accent = css(look.on_accent),
        scheme = if look.dark { "dark" } else { "light" },
        heading = escape(&heading),
    )
}

/// The canvas server, as far as Meru knows.
enum Server {
    /// Not started in this session (B2).
    Idle,
    /// Starting on a background thread.
    Starting,
    /// Running.
    Running(Box<meru_canvas::DoopServer>),
    /// The last start failed (the window shows why).
    Failed,
    /// It exited while it ran (the window shows its last lines).
    Stopped,
}

/// What the canvas window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Shown {
    /// One of Meru's own pages.
    Page(Page),
    /// The project canvas is being looked up (the Starting page stays).
    Opening(Option<PathBuf>),
    /// The canvas page of a project (`None`: the list of canvases, B15).
    Canvas(Option<PathBuf>),
}

/// The canvas window itself (macOS: a `WKWebView` in a `winit` window).
#[cfg(target_os = "macos")]
struct CanvasWindow {
    window: Arc<Window>,
    view: crate::macos::DesignWebView,
}

/// The native Meru Canvas window itself (sprint 007): a `winit` window drawn
/// by a CPUI renderer, no web view. The parked webview window above stays.
#[cfg(target_os = "macos")]
struct NativeCanvasWindow {
    window: Arc<Window>,
    renderer: cpui_render::Renderer,
}

/// What [`Canvas`] needs from the code windows to open or reopen.
#[derive(Debug, Clone, Default)]
pub(crate) struct Setup {
    /// `canvas.doopPath` from the settings.
    pub doop_path: Option<PathBuf>,
    /// The canvas data folder: `doop` next to Meru's state file (B18).
    pub data_dir: Option<PathBuf>,
    /// The project canvases remembered in the state file (B14). Parked web canvas.
    pub by_project: std::collections::BTreeMap<PathBuf, String>,
    /// The project designs remembered in the state file (`canvasDesignByProject`).
    pub design_by_project: std::collections::BTreeMap<PathBuf, String>,
    /// The Meru Canvas database file (`canvas/canvas.db` next to `state.json`).
    pub db_path: Option<PathBuf>,
    /// Where the window was last (B9).
    pub frame: Option<WindowFrame>,
}

/// What the application layer has to do after a canvas event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Followup {
    /// Remember the project canvas `.1` of project `.0` in the state file.
    Remember(PathBuf, String),
    /// A ⌘ key or a menu command while the canvas was in front.
    Route(Route),
    /// The page asks for the design session of the code window of the canvas (sprint 006a).
    Live(LiveRequest),
}

/// The canvas window and its server.
pub(crate) struct Canvas {
    proxy: Option<EventLoopProxy<Envelope>>,
    #[cfg(target_os = "macos")]
    window: Option<CanvasWindow>,
    server: Server,
    /// The number of the current start: events of older starts are dropped.
    run: u64,
    /// The project whose canvas the window shows or is to show (`None`: the canvas list).
    project: Option<PathBuf>,
    shown: Option<Shown>,
    setup: Setup,
    look: Option<Look>,
    /// The page said `ready` and has the theme.
    ready: bool,
    /// The mode last given to the page with `window.__meru.setMode`.
    mode_sent: Option<bool>,
    /// The canvas window has the keyboard focus.
    focused: bool,
    /// The window's last size and place (B9).
    frame: Option<WindowFrame>,
    /// `http://127.0.0.1:<port>` of the running server: the only origin whose page may send
    /// `ready`, `title` and `key` ([`accepts`]).
    origin: Option<String>,
    /// The nonce of Meru's own page shown now; `None` while the canvas page is shown.
    page_nonce: Option<String>,
    /// The live state last given to the page with `window.__meru.setLive`.
    live_sent: Option<LiveState>,
    /// The Svelte project that the page asked for last (`live-start`, `live-switch`).
    live_wanted: Option<String>,
    /// A `live-start` came while no code window had the project open: start when one does (B17).
    live_waiting: bool,
    /// Test only: the window counts as open (tests have no window).
    #[cfg(test)]
    open_for_test: bool,
    /// Native CPUI mode (sprint 007): `Canvas: Open` shows this, not the webview.
    /// The webview path remains behind this flag, unextended.
    native: bool,
    /// The native window's state (document, camera, selection, inspector).
    native_ui: crate::app::canvas_ui::CanvasUi,
    #[cfg(target_os = "macos")]
    native_window: Option<NativeCanvasWindow>,
    /// A design link created by the native load, for `winc` to persist in state.
    pending_link: Option<(PathBuf, String)>,
    /// An Export Svelte press from the native UI (B15, B16), for `winc` to run
    /// in the project's code window: it writes the file and opens it there.
    pending_export: Option<crate::app::canvas_ui::CanvasExportPress>,
    /// The last cursor position in the window (logical pixels).
    cursor: (f32, f32),
    /// The last modifier state reported by winit.
    mods: winit::keyboard::ModifiersState,
}

impl Canvas {
    /// No window and no server yet; `proxy` carries the events back (none in tests).
    pub(crate) fn new(proxy: Option<EventLoopProxy<Envelope>>) -> Canvas {
        Canvas {
            proxy,
            #[cfg(target_os = "macos")]
            window: None,
            server: Server::Idle,
            run: 0,
            project: None,
            shown: None,
            setup: Setup::default(),
            look: None,
            ready: false,
            mode_sent: None,
            focused: false,
            frame: None,
            origin: None,
            page_nonce: None,
            live_sent: None,
            live_wanted: None,
            live_waiting: false,
            #[cfg(test)]
            open_for_test: false,
            native: true,
            native_ui: crate::app::canvas_ui::CanvasUi::new(),
            #[cfg(target_os = "macos")]
            native_window: None,
            pending_link: None,
            pending_export: None,
            cursor: (0.0, 0.0),
            mods: winit::keyboard::ModifiersState::empty(),
        }
    }

    /// Sends `event` back to the event loop.
    fn sender(&self) -> Option<impl Fn(CanvasEvent) + Send + Clone + 'static> {
        let proxy = self.proxy.clone()?;
        Some(move |event| {
            let _ = proxy.send_event(Envelope {
                to: Recipient::Active,
                event: UserEvent::Canvas(event),
            });
        })
    }

    /// Whether the canvas window is open.
    pub(crate) fn is_open(&self) -> bool {
        #[cfg(test)]
        if self.open_for_test {
            return true;
        }
        #[cfg(target_os = "macos")]
        return self.window.is_some() || self.native_window.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// Whether the canvas window has the keyboard focus.
    pub(crate) fn focused(&self) -> bool {
        self.focused && self.is_open()
    }

    /// The project whose canvas the window shows.
    pub(crate) fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    /// Whether the server runs (or starts).
    pub(crate) fn server_up(&self) -> bool {
        matches!(self.server, Server::Starting | Server::Running(_))
    }

    /// The `winit` id of the canvas window.
    pub(crate) fn window_id(&self) -> Option<WindowId> {
        #[cfg(target_os = "macos")]
        if let Some(native) = &self.native_window {
            return Some(native.window.id());
        }
        #[cfg(target_os = "macos")]
        return self.window.as_ref().map(|w| w.window.id());
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// The window's size and place to remember (B9).
    pub(crate) fn frame(&mut self) -> Option<WindowFrame> {
        self.note_frame();
        self.frame
    }

    /// Takes the window's size and place now; not while it is minimized or full screen.
    fn note_frame(&mut self) {
        #[cfg(target_os = "macos")]
        if self.window.is_none()
            && let Some(open) = &self.native_window
        {
            let window = &open.window;
            if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
                return;
            }
            let scale = window.scale_factor();
            let size = window.inner_size().to_logical::<f64>(scale);
            let at = window.outer_position().ok();
            self.frame = Some(WindowFrame {
                position: at.map(|at| (f64::from(at.x), f64::from(at.y))),
                width: size.width,
                height: size.height,
                scale,
                maximized: window.is_maximized(),
            });
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(open) = &self.window {
            let window = &open.window;
            if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
                return;
            }
            let scale = window.scale_factor();
            let size = window.inner_size().to_logical::<f64>(scale);
            let at = window.outer_position().ok();
            self.frame = Some(WindowFrame {
                position: at.map(|at| (f64::from(at.x), f64::from(at.y))),
                width: size.width,
                height: size.height,
                scale,
                maximized: window.is_maximized(),
            });
        }
    }

    /// Opens the canvas window for `project` (or brings it to the front) in the look `look`, and
    /// starts the server the first time (B2, B7, B12, B13).
    #[cfg(target_os = "macos")]
    pub(crate) fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
        project: Option<PathBuf>,
        look: Look,
        setup: Setup,
    ) {
        if self.native {
            self.open_native(event_loop, project, look, setup);
            return;
        }
        if self.window.is_none() {
            self.frame = self.frame.or(setup.frame);
        }
        // What this session learned about project canvases wins over a window's older copy.
        let known = std::mem::take(&mut self.setup.by_project);
        self.setup = setup;
        self.setup.by_project.extend(known);
        if self.window.is_none() && !self.create_window(event_loop, &look) {
            return;
        }
        let same = self.project == project
            && matches!(&self.shown, Some(Shown::Canvas(p) | Shown::Opening(p)) if *p == project);
        self.project = project;
        self.look = Some(look);
        if let Some(open) = &self.window {
            open.window
                .set_title(&window_title(self.project.as_deref()));
        }
        if !same {
            match &self.server {
                Server::Idle | Server::Failed | Server::Stopped => self.start_server(),
                Server::Starting => self.show(Shown::Page(Page::Starting)),
                Server::Running(_) => self.open_project_canvas(),
            }
        }
        self.raise();
    }

    /// Opens the native CPUI Canvas window (sprint 007): the project's design
    /// from the Canvas database, created and linked on first open. No server,
    /// no web view (B12). A load failure stays in `native_ui.error` for the
    /// Retry button (B20); a new link waits in `pending_link` for `winc`.
    #[cfg(target_os = "macos")]
    fn open_native(
        &mut self,
        event_loop: &ActiveEventLoop,
        project: Option<PathBuf>,
        look: Look,
        setup: Setup,
    ) {
        if self.native_window.is_none() && self.window.is_none() {
            self.frame = self.frame.or(setup.frame);
        }
        let known = std::mem::take(&mut self.setup.design_by_project);
        self.setup = setup;
        self.setup.design_by_project.extend(known);
        self.project = project;
        self.look = Some(look);
        if self.native_window.is_none() && !self.create_native_window(event_loop, &look) {
            return;
        }
        if let Some(open) = &self.native_window {
            open.window
                .set_title(&window_title(self.project.as_deref()));
        }
        self.load_native_design();
        self.raise();
        self.request_native_redraw();
    }

    /// (Re)loads the current project's design into `native_ui`.
    fn load_native_design(&mut self) {
        let (Some(project), Some(db_path)) = (self.project.clone(), self.setup.db_path.clone())
        else {
            return;
        };
        let mut links = self.setup.design_by_project.clone();
        match self.native_ui.load(&project, &db_path, &mut links) {
            Ok(Some(link)) => {
                self.setup
                    .design_by_project
                    .insert(link.0.clone(), link.1.clone());
                self.pending_link = Some(link);
            }
            Ok(None) => self.setup.design_by_project = links,
            Err(message) => eprintln!("meru: the Canvas design did not load: {message}"),
        }
    }

    /// The design link created by the last native load, if any (persisted by `winc`).
    pub(crate) fn take_pending_link(&mut self) -> Option<(PathBuf, String)> {
        self.pending_link.take()
    }

    /// The Export Svelte press from the last native press, if any (run by `winc`
    /// in the project's code window, B15, B16).
    pub(crate) fn take_pending_export(
        &mut self,
    ) -> Option<crate::app::canvas_ui::CanvasExportPress> {
        self.pending_export.take()
    }

    /// Makes the native window; `false` when it cannot be made.
    #[cfg(target_os = "macos")]
    fn create_native_window(&mut self, event_loop: &ActiveEventLoop, look: &Look) -> bool {
        use super::lifecycle::placement::{
            DEFAULT_HEIGHT, DEFAULT_WIDTH, place, place_default, screens, window_position,
        };
        use winit::dpi::LogicalSize;
        use winit::platform::macos::WindowAttributesExtMacOS;

        let screens = screens(event_loop);
        let placed = self
            .frame
            .map_or_else(|| place_default(&screens), |f| place(&f, &screens));
        let (width, height) = if self.frame.is_some() {
            (placed.width, placed.height)
        } else {
            (
                DEFAULT_WIDTH.min(placed.width),
                DEFAULT_HEIGHT.min(placed.height),
            )
        };
        let theme = if look.dark {
            winit::window::Theme::Dark
        } else {
            winit::window::Theme::Light
        };
        let mut attributes = Window::default_attributes()
            .with_title(window_title(self.project.as_deref()))
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0))
            .with_theme(Some(theme))
            .with_visible(false)
            .with_titlebar_transparent(true);
        if let (Some(frame), Some(at)) = (self.frame, placed.position) {
            attributes = attributes
                .with_position(window_position(at, frame.scale))
                .with_maximized(frame.maximized);
        }
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                eprintln!("meru: the canvas window could not be made: {e}");
                return false;
            }
        };
        crate::macos::style_canvas_window(&window, rgb(look.bg));
        let renderer = match cpui_render::Renderer::new(
            window.clone(),
            look.bg,
            &cpui_render::FontSet::default(),
        ) {
            Ok(renderer) => renderer,
            Err(e) => {
                eprintln!("meru: the canvas window's renderer could not start: {e}");
                return false;
            }
        };
        self.native_window = Some(NativeCanvasWindow { window, renderer });
        true
    }

    /// Asks winit for another native frame.
    #[cfg(target_os = "macos")]
    fn request_native_redraw(&self) {
        if let Some(open) = &self.native_window {
            open.window.request_redraw();
        }
    }

    /// Draws one native frame.
    #[cfg(target_os = "macos")]
    fn draw_native(&mut self) {
        let Some(mut native) = self.native_window.take() else {
            return;
        };
        let look = self.look.unwrap_or(FALLBACK);
        let scale = native.window.scale_factor();
        let size = native.window.inner_size().to_logical::<f32>(scale);
        native.renderer.draw(|frame| {
            crate::view::canvas::draw(
                &mut self.native_ui,
                &look,
                frame,
                (size.width.max(1.0), size.height.max(1.0)),
            )
        });
        self.native_window = Some(native);
    }

    /// Forwards a keyboard event to the native UI: space pans, ⌘Z undoes,
    /// ⌘W closes here, typing goes to the focused inspector field.
    fn native_key(&mut self, event: &winit::event::KeyEvent) {
        use crate::app::canvas_ui::CanvasKey;
        use winit::event::ElementState;
        use winit::keyboard::{Key, ModifiersState, NamedKey};
        let pressed = event.state == ElementState::Pressed;
        let command = self.mods.contains(ModifiersState::SUPER)
            || self.mods.contains(ModifiersState::CONTROL);
        match &event.logical_key {
            Key::Named(NamedKey::Space) => {
                if self.native_ui.focused_field.is_none() {
                    self.native_ui.set_space(pressed);
                }
            }
            Key::Named(NamedKey::Enter) if pressed => {
                self.native_ui.key(CanvasKey::Enter);
            }
            Key::Named(NamedKey::Backspace) if pressed => {
                self.native_ui.key(CanvasKey::Backspace);
            }
            Key::Named(NamedKey::Escape) if pressed => {
                self.native_ui.key(CanvasKey::Escape);
            }
            Key::Named(NamedKey::ArrowLeft) if pressed => {
                let extend = self.mods.contains(ModifiersState::SHIFT);
                self.native_ui.key(CanvasKey::Left(extend));
            }
            Key::Named(NamedKey::ArrowRight) if pressed => {
                let extend = self.mods.contains(ModifiersState::SHIFT);
                self.native_ui.key(CanvasKey::Right(extend));
            }
            Key::Named(NamedKey::Home) if pressed => {
                let extend = self.mods.contains(ModifiersState::SHIFT);
                self.native_ui.key(CanvasKey::Home(extend));
            }
            Key::Named(NamedKey::End) if pressed => {
                let extend = self.mods.contains(ModifiersState::SHIFT);
                self.native_ui.key(CanvasKey::End(extend));
            }
            Key::Named(NamedKey::Delete) if pressed => {
                self.native_ui.key(CanvasKey::Delete);
            }
            Key::Named(NamedKey::Tab) if pressed => {
                let backward = self.mods.contains(ModifiersState::SHIFT);
                self.native_ui.key(CanvasKey::Tab(backward));
            }
            Key::Character(text) if pressed => {
                if command {
                    let shift = self.mods.contains(ModifiersState::SHIFT);
                    match text.as_str() {
                        "z" if shift => {
                            self.native_ui.key(CanvasKey::Redo);
                        }
                        "z" => {
                            self.native_ui.key(CanvasKey::Undo);
                        }
                        "+" | "=" => {
                            self.native_ui.key(CanvasKey::Char('+'));
                        }
                        "-" => {
                            self.native_ui.key(CanvasKey::Char('-'));
                        }
                        "0" => {
                            self.native_ui.key(CanvasKey::Char('0'));
                        }
                        "a" if self.native_ui.focused_field.is_some() => {
                            self.native_ui.key(CanvasKey::SelectAll);
                        }
                        _ => {}
                    }
                } else if self.native_ui.focused_field.is_some()
                    && let Some(text) = &event.text
                {
                    for c in text.chars() {
                        if c == '\n' || c == '\r' {
                            self.native_ui.key(CanvasKey::Enter);
                        } else {
                            self.native_ui.key(CanvasKey::Char(c));
                        }
                    }
                } else if text.chars().count() == 1 {
                    let c = text.chars().next().expect("one char");
                    self.native_ui.key(CanvasKey::Char(c));
                }
            }
            _ => {}
        }
    }

    /// Makes the window; `false` when it cannot be made.
    #[cfg(target_os = "macos")]
    fn create_window(&mut self, event_loop: &ActiveEventLoop, look: &Look) -> bool {
        use super::lifecycle::placement::{
            DEFAULT_HEIGHT, DEFAULT_WIDTH, place, place_default, screens, window_position,
        };
        use winit::dpi::LogicalSize;
        use winit::platform::macos::WindowAttributesExtMacOS;

        let screens = screens(event_loop);
        let placed = self
            .frame
            .map_or_else(|| place_default(&screens), |f| place(&f, &screens));
        let (width, height) = if self.frame.is_some() {
            (placed.width, placed.height)
        } else {
            (
                DEFAULT_WIDTH.min(placed.width),
                DEFAULT_HEIGHT.min(placed.height),
            )
        };
        let theme = if look.dark {
            winit::window::Theme::Dark
        } else {
            winit::window::Theme::Light
        };
        let mut attributes = Window::default_attributes()
            .with_title(window_title(self.project.as_deref()))
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0))
            .with_theme(Some(theme))
            .with_visible(false)
            // The title bar shows the window's background: Meru's frame color (B17).
            .with_titlebar_transparent(true);
        if let (Some(frame), Some(at)) = (self.frame, placed.position) {
            attributes = attributes
                .with_position(window_position(at, frame.scale))
                .with_maximized(frame.maximized);
        }
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                eprintln!("meru: the canvas window could not be made: {e}");
                return false;
            }
        };
        let Some(send) = self.sender() else {
            return false;
        };
        let view =
            crate::macos::DesignWebView::with_handler(&window, HANDLER, move |text, frame| {
                let from = MessageFrom {
                    main_frame: frame.main_frame,
                    origin: frame.origin,
                };
                send(CanvasEvent::Message(text, from));
            });
        let Some(mut view) = view else {
            eprintln!("meru: WebKit is not available for the canvas window");
            return false;
        };
        crate::macos::style_canvas_window(&window, rgb(look.bg));
        view.fill(&window);
        view.set_visible(&window, true);
        self.window = Some(CanvasWindow { window, view });
        self.ready = false;
        self.mode_sent = None;
        self.live_sent = None;
        self.shown = None;
        true
    }

    /// Brings the canvas window to the front with the keyboard in the page.
    #[cfg(target_os = "macos")]
    pub(crate) fn raise(&mut self) {
        if let Some(open) = &self.native_window {
            open.window.set_visible(true);
            open.window.set_minimized(false);
            open.window.focus_window();
            self.request_native_redraw();
            return;
        }
        if let Some(open) = &self.window {
            open.window.set_visible(true);
            open.window.set_minimized(false);
            open.window.focus_window();
            open.view.focus(&open.window);
        }
    }

    /// Shows `shown` in the window: Meru's own page, or the sign-in address of a canvas.
    fn show(&mut self, shown: Shown) {
        if self.shown.as_ref() == Some(&shown) {
            return;
        }
        let page = match &shown {
            Shown::Page(page) => Some(page.clone()),
            Shown::Opening(_) if !matches!(self.shown, Some(Shown::Page(Page::Starting))) => {
                Some(Page::Starting)
            }
            Shown::Opening(_) | Shown::Canvas(_) => None,
        };
        if let Some(page) = page {
            if matches!(shown, Shown::Page(_)) {
                self.ready = false;
            }
            self.load_page(&page);
        }
        self.shown = Some(shown);
    }

    /// Loads Meru's own `page` in the window, with a new nonce for its button.
    fn load_page(&mut self, page: &Page) {
        let nonce = meru_canvas::random_hex(16);
        #[cfg(target_os = "macos")]
        if let Some(open) = &mut self.window {
            let look = self.look.unwrap_or(FALLBACK);
            open.view.load_html(&page_html(page, &look, &nonce));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = page;
        self.page_nonce = Some(nonce);
    }

    /// Starts the server on a background thread; the window shows "Starting the canvas…".
    fn start_server(&mut self) {
        self.run += 1;
        self.origin = None;
        let run = self.run;
        self.show(Shown::Page(Page::Starting));
        let Some(send) = self.sender() else {
            return;
        };
        let Some(data_dir) = self.setup.data_dir.clone() else {
            let message = winc_i18n::t!("canvas-unavailable").to_owned();
            self.server = Server::Failed;
            self.show(Shown::Page(Page::Failed(message, Vec::new())));
            return;
        };
        self.server = Server::Starting;
        let doop_path = self.setup.doop_path.clone();
        let spawned = std::thread::Builder::new()
            .name("meru-canvas-start".to_owned())
            .spawn(move || {
                let exited = send.clone();
                let started = meru_canvas::Options::for_meru(doop_path.as_deref(), data_dir)
                    .and_then(|options| {
                        meru_canvas::DoopServer::start(&options, move |log| {
                            exited(CanvasEvent::Exited(run, log));
                        })
                    });
                send(CanvasEvent::Started(run, started.map(Box::new)));
            });
        if let Err(e) = spawned {
            let message = format!("The canvas could not be started: {e}");
            self.show(Shown::Page(Page::Failed(message, Vec::new())));
            self.server = Server::Failed;
        }
    }

    /// Finds or makes the canvas of the current project on a background thread, then shows it;
    /// without a project, shows the list of canvases (B15).
    fn open_project_canvas(&mut self) {
        let Server::Running(server) = &self.server else {
            return;
        };
        let client = server.client();
        let Some(project) = self.project.clone() else {
            self.load(&client.sign_in_url("/"));
            self.shown = Some(Shown::Canvas(None));
            return;
        };
        let remembered = self.setup.by_project.get(&project).cloned();
        let name = project_name(&project).unwrap_or_else(|| "Canvas".to_owned());
        self.show(Shown::Opening(Some(project.clone())));
        let (Some(send), run) = (self.sender(), self.run) else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("meru-canvas-open".to_owned())
            .spawn(move || {
                let canvas = client.ensure_canvas(remembered.as_deref(), &name);
                send(CanvasEvent::Opened(
                    run,
                    Some(project),
                    canvas.map(|c| c.id),
                ));
            });
    }

    /// Loads `url` in the page; the page says `ready` again once it has mounted.
    fn load(&mut self, url: &str) {
        self.ready = false;
        self.mode_sent = None;
        self.page_nonce = None;
        // Another page (or canvas): it asks again for what it shows.
        self.live_sent = None;
        self.live_wanted = None;
        self.live_waiting = false;
        #[cfg(target_os = "macos")]
        if let Some(open) = &mut self.window {
            open.view.clear_last_url();
            open.view.load_url(url);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = url;
    }

    /// Handles an event of the window's page or of the server.
    pub(crate) fn event(&mut self, event: CanvasEvent) -> Option<Followup> {
        match event {
            CanvasEvent::Message(text, from) => match parse_message(&text)? {
                message
                    if !accepts(
                        &message,
                        &from,
                        self.origin.as_deref(),
                        self.page_nonce.as_deref(),
                    ) =>
                {
                    eprintln!(
                        "meru: the canvas window refused a page message from {} ({})",
                        if from.origin.is_empty() {
                            "an opaque origin"
                        } else {
                            &from.origin
                        },
                        if from.main_frame {
                            "main frame"
                        } else {
                            "a frame inside the page"
                        }
                    );
                    None
                }
                PageMessage::Ready => {
                    self.ready = true;
                    self.mode_sent = None;
                    self.live_sent = None;
                    self.sync_mode();
                    None
                }
                PageMessage::LiveStart(project) => {
                    if project.is_some() {
                        self.live_wanted.clone_from(&project);
                    }
                    Some(Followup::Live(LiveRequest::Start(project)))
                }
                PageMessage::LiveRetry => Some(Followup::Live(LiveRequest::Retry)),
                PageMessage::LiveSwitch(project) => {
                    self.live_wanted = Some(project.clone());
                    Some(Followup::Live(LiveRequest::Switch(project)))
                }
                PageMessage::LiveSelect(live, r#ref) => {
                    Some(Followup::Live(LiveRequest::Select(live, r#ref)))
                }
                PageMessage::LiveOpen(live, r#ref) => {
                    Some(Followup::Live(LiveRequest::Open(live, r#ref)))
                }
                PageMessage::LiveDesign(live) => Some(Followup::Live(LiveRequest::Design(live))),
                PageMessage::LiveOpenFile(live) => {
                    Some(Followup::Live(LiveRequest::OpenFile(live)))
                }
                // The window keeps "Canvas — <project>" (B17).
                PageMessage::Title(_) => None,
                PageMessage::Key(stroke) => Some(Followup::Route(route_stroke(stroke))),
                PageMessage::Retry(_) => {
                    if !self.server_up() {
                        self.start_server();
                    }
                    None
                }
            },
            CanvasEvent::Started(run, _) if run != self.run => None,
            CanvasEvent::Started(_, Ok(server)) => {
                self.origin = Some(server.client().base_url());
                self.server = Server::Running(server);
                if self.is_open() {
                    self.shown = None;
                    self.open_project_canvas();
                }
                None
            }
            CanvasEvent::Started(_, Err(error)) => {
                eprintln!("meru: the canvas could not start: {}", error.message);
                self.show(Shown::Page(Page::Failed(error.message, error.log)));
                self.server = Server::Failed;
                None
            }
            // A canvas made for a project that the window no longer shows is still that
            // project's canvas: remember it, so the next open does not make another one.
            CanvasEvent::Opened(run, project, Ok(id)) => {
                let current = run == self.run && project == self.project;
                if current && let Server::Running(server) = &self.server {
                    let url = server.client().sign_in_url(&format!("/c/{id}"));
                    self.load(&url);
                    self.shown = Some(Shown::Canvas(project.clone()));
                }
                let project = project?;
                if self.setup.by_project.get(&project) == Some(&id) {
                    return None;
                }
                self.setup.by_project.insert(project.clone(), id.clone());
                Some(Followup::Remember(project, id))
            }
            CanvasEvent::Opened(run, project, Err(_))
                if run != self.run || project != self.project =>
            {
                None
            }
            CanvasEvent::Opened(_, _, Err(message)) => {
                let log = match &self.server {
                    Server::Running(server) => server.log_tail(),
                    _ => Vec::new(),
                };
                self.show(Shown::Page(Page::Failed(message, log)));
                None
            }
            CanvasEvent::Exited(run, _) if run != self.run => None,
            CanvasEvent::Exited(_, log) => {
                eprintln!("meru: the canvas server stopped");
                self.origin = None;
                self.show(Shown::Page(Page::Stopped(log)));
                self.server = Server::Stopped;
                None
            }
        }
    }

    /// Follows Meru's look: the title bar, Meru's own pages and the canvas's mode (B16).
    pub(crate) fn set_look(&mut self, look: Look) {
        if self.look == Some(look) {
            return;
        }
        self.look = Some(look);
        #[cfg(target_os = "macos")]
        if let Some(open) = &mut self.window {
            let theme = if look.dark {
                winit::window::Theme::Dark
            } else {
                winit::window::Theme::Light
            };
            open.window.set_theme(Some(theme));
            crate::macos::style_canvas_window(&open.window, rgb(look.bg));
        }
        #[cfg(target_os = "macos")]
        if let Some(open) = &mut self.native_window {
            let theme = if look.dark {
                winit::window::Theme::Dark
            } else {
                winit::window::Theme::Light
            };
            open.window.set_theme(Some(theme));
            crate::macos::style_canvas_window(&open.window, rgb(look.bg));
            open.renderer.invalidate();
            open.window.request_redraw();
        }
        if let Some(Shown::Page(page)) = self.shown.clone() {
            self.load_page(&page);
        }
        self.sync_mode();
    }

    /// Gives the page Meru's light or dark mode once it is ready and when it changes.
    fn sync_mode(&mut self) {
        let Some(look) = self.look else {
            return;
        };
        if !self.ready || self.mode_sent == Some(look.dark) {
            return;
        }
        let mode = if look.dark { "dark" } else { "light" };
        #[cfg(target_os = "macos")]
        if let Some(open) = &self.window {
            open.view
                .eval_js(&format!("window.__meru && window.__meru.setMode('{mode}')"));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = mode;
        self.mode_sent = Some(look.dark);
    }

    /// Whether the page said `ready`: it takes `window.__meru.setLive` now.
    pub(crate) fn ready(&self) -> bool {
        self.ready && self.is_open()
    }

    /// The Svelte project that the page asked for last.
    pub(crate) fn live_wanted(&self) -> Option<&str> {
        self.live_wanted.as_deref()
    }

    /// Notes that a `live-start` waits for a code window of the canvas's project (B17).
    pub(crate) fn set_live_waiting(&mut self, waiting: bool) {
        self.live_waiting = waiting;
    }

    /// Whether a `live-start` waited for a code window; it waits no more.
    pub(crate) fn take_live_waiting(&mut self) -> bool {
        std::mem::take(&mut self.live_waiting)
    }

    /// Gives the page the live state `state` (sprint 006a) once it is ready and when it changed,
    /// as [`Self::sync_mode`] does for the look.
    pub(crate) fn set_live(&mut self, state: LiveState) {
        if !self.ready || self.live_sent.as_ref() == Some(&state) {
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(open) = &self.window {
            open.view.eval_js(&live_script(&state));
        }
        self.live_sent = Some(state);
    }

    /// Whether the native CPUI window is the one shown.
    fn native_shown(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.native_window.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// A window event of the canvas window; returns `true` when the window was closed.
    pub(crate) fn window_event(&mut self, event: &winit::event::WindowEvent) -> bool {
        use winit::event::WindowEvent;
        match event {
            WindowEvent::CloseRequested => {
                self.close();
                return true;
            }
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
                // ⌘` or a click on the title bar: the keys go to the page, not to `winit`.
                #[cfg(target_os = "macos")]
                if *focused && let Some(open) = &self.window {
                    open.view.focus(&open.window);
                }
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                self.note_frame();
                #[cfg(target_os = "macos")]
                if self.native_window.is_some() {
                    if let Some(mut native) = self.native_window.take() {
                        native.renderer.resize();
                        self.native_window = Some(native);
                    }
                    self.request_native_redraw();
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.mods = mods.state();
            }
            WindowEvent::CursorMoved { position, .. } =>
            {
                #[cfg(target_os = "macos")]
                if let Some(open) = &self.native_window {
                    // winit reports physical pixels; every rect the native UI hit-tests is
                    // logical (the view draws at the logical size), so a Retina click would
                    // otherwise land at twice its coordinates and miss everything.
                    let scale = open.window.scale_factor() as f32;
                    self.cursor = to_logical(position.x as f32, position.y as f32, scale);
                    let (x, y) = self.cursor;
                    self.native_ui.pointer = (x, y);
                    let dragged = self.native_ui.drag_to(x, y);
                    if dragged || self.look.is_some_and(|look| look.probe) {
                        self.request_native_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } if self.native => {
                #[cfg(target_os = "macos")]
                if self.native_window.is_some() {
                    use winit::event::{ElementState, MouseButton};
                    let (x, y) = self.cursor;
                    if *button == MouseButton::Left {
                        match state {
                            ElementState::Pressed => {
                                self.native_ui.press(x, y);
                                if self.native_ui.take_retry() {
                                    self.load_native_design();
                                }
                                // An Export Svelte press waits for `winc` to
                                // run it in the project's code window (B15, B16).
                                if let Some(press) = self.native_ui.take_export() {
                                    self.pending_export = Some(press);
                                }
                            }
                            ElementState::Released => {
                                self.native_ui.release();
                            }
                        }
                        self.request_native_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } =>
            {
                #[cfg(target_os = "macos")]
                if self.native_window.is_some() {
                    use winit::event::MouseScrollDelta;
                    let amount = match delta {
                        MouseScrollDelta::LineDelta(_, y) => *y,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                    };
                    let (x, y) = self.cursor;
                    if self.native_ui.wheel(x, y, amount) {
                        self.request_native_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // ⌘W closes the native Canvas window (the webview routed it to `winc`).
                {
                    use winit::event::ElementState;
                    use winit::keyboard::{Key, ModifiersState};
                    let command = self.mods.contains(ModifiersState::SUPER)
                        || self.mods.contains(ModifiersState::CONTROL);
                    let cmd_w = command
                        && event.state == ElementState::Pressed
                        && matches!(&event.logical_key, Key::Character(c) if c.as_str() == "w");
                    if cmd_w && self.native {
                        self.close();
                        return true;
                    }
                }
                #[cfg(target_os = "macos")]
                if self.native_window.is_some() {
                    self.native_key(event);
                    self.request_native_redraw();
                }
                #[cfg(not(target_os = "macos"))]
                let _ = event;
            }
            WindowEvent::RedrawRequested if self.native_shown() => {
                #[cfg(target_os = "macos")]
                self.draw_native();
            }
            _ => {}
        }
        false
    }

    /// Closes the canvas window; the server keeps running for a quick reopen. Returns the size
    /// and place to remember.
    pub(crate) fn close(&mut self) -> Option<WindowFrame> {
        self.note_frame();
        #[cfg(target_os = "macos")]
        if let Some(open) = self.window.take() {
            open.window.set_visible(false);
            drop(open.view);
            drop(open.window);
        }
        #[cfg(target_os = "macos")]
        if let Some(open) = self.native_window.take() {
            open.window.set_visible(false);
            drop(open.renderer);
            drop(open.window);
        }
        #[cfg(test)]
        {
            self.open_for_test = false;
        }
        self.focused = false;
        self.shown = None;
        self.ready = false;
        self.live_sent = None;
        self.live_waiting = false;
        self.frame
    }

    /// Hides the window without forgetting that it was open (Meru is leaving the screen).
    pub(crate) fn hide(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(open) = &self.window {
            open.window.set_visible(false);
        }
        #[cfg(target_os = "macos")]
        if let Some(open) = &self.native_window {
            open.window.set_visible(false);
        }
    }

    /// Stops the server. `wait`: here and now (Meru quits); else on a thread of its own.
    pub(crate) fn stop_server(&mut self, wait: bool) {
        let server = std::mem::replace(&mut self.server, Server::Idle);
        self.run += 1;
        self.origin = None;
        if let Server::Running(server) = server {
            if wait {
                drop(server);
            } else {
                let _ = std::thread::Builder::new()
                    .name("meru-canvas-stop".to_owned())
                    .spawn(move || drop(server));
            }
        }
    }
}

#[cfg(test)]
impl Canvas {
    /// Test only: the window shows the canvas of `project`.
    pub(crate) fn set_project_for_test(&mut self, project: Option<PathBuf>) {
        self.project = project;
    }

    /// Test only: the window counts as open.
    pub(crate) fn set_open_for_test(&mut self, open: bool) {
        self.open_for_test = open;
    }

    /// Test only: the running server's address, as if it had started.
    pub(crate) fn set_server_origin_for_test(&mut self, origin: &str) {
        self.origin = Some(origin.to_owned());
    }

    /// Test only: the nonce of Meru's own page shown now.
    pub(crate) fn page_nonce_for_test(&self) -> Option<&str> {
        self.page_nonce.as_deref()
    }

    /// Test only: shows Meru's own `page` (as with no window: only the nonce changes).
    pub(crate) fn show_page_for_test(&mut self, page: Page) {
        self.show(Shown::Page(page));
    }

    /// Test only: the mode last given to the page (`Some(true)`: dark).
    pub(crate) fn mode_sent_for_test(&self) -> Option<bool> {
        self.mode_sent
    }

    /// Test only: the live state last given to the page.
    pub(crate) fn live_sent_for_test(&self) -> Option<&LiveState> {
        self.live_sent.as_ref()
    }

    /// Test only: the native UI state.
    pub(crate) fn native_ui_for_test(&mut self) -> &mut crate::app::canvas_ui::CanvasUi {
        &mut self.native_ui
    }

    /// Test only: an Export Svelte press waits, as if the button was pressed
    /// for `root` (`None`: the whole design) named `frame_name`.
    pub(crate) fn export_pressed_for_test(&mut self, root: Option<String>, frame_name: &str) {
        self.pending_export = Some(crate::app::canvas_ui::CanvasExportPress {
            root,
            frame_name: frame_name.to_owned(),
        });
    }

    /// Test only: loads a project's design into the native UI (no window),
    /// returning the new link to persist, if this load created it.
    pub(crate) fn load_native_for_test(
        &mut self,
        project: Option<PathBuf>,
        db_path: Option<PathBuf>,
        links: std::collections::BTreeMap<PathBuf, String>,
    ) -> Option<(PathBuf, String)> {
        self.project = project;
        self.setup.db_path = db_path;
        self.setup.design_by_project = links;
        self.load_native_design();
        self.take_pending_link()
    }
}

/// The script that gives the page the live state `state`. The JSON is a JavaScript object.
pub(crate) fn live_script(state: &LiveState) -> String {
    format!(
        "window.__meru && window.__meru.setLive && window.__meru.setLive({})",
        state.to_json()
    )
}

/// The 0–1 RGB of `color` for `AppKit`.
#[cfg(target_os = "macos")]
fn rgb(color: Color) -> (f64, f64, f64) {
    (f64::from(color.r), f64::from(color.g), f64::from(color.b))
}

impl App {
    /// `Canvas: Open` (⌘Y): asks the application layer to open the canvas window for this
    /// window's project (B7, B12, B13).
    pub(in crate::app) fn open_canvas(&mut self) {
        self.link
            .shared
            .request(Request::OpenCanvas(self.canvas_project()));
    }

    /// The project folder of this window for the canvas: the opened local folder, or `None` on
    /// the start page and in a window on a remote host.
    pub(crate) fn canvas_project(&self) -> Option<PathBuf> {
        let root = self.editor.root()?;
        (!winc_backend::is_remote(root)).then(|| root.to_path_buf())
    }

    /// Runs `actions` (the first that runs wins) for the canvas window, as the key that it
    /// forwarded or the menu item would here (B10, B11).
    pub(crate) fn run_canvas_actions(&mut self, actions: &[Action]) -> bool {
        let modal = self.settings.open
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some();
        if modal {
            return false;
        }
        let done = actions
            .iter()
            .any(|&action| self.run_action(self.keyboard_action(action)));
        self.request_redraw();
        done
    }

    /// The look of this window, for the canvas window.
    pub(crate) fn canvas_look(&self) -> Look {
        let mut look = Look::of(&self.palette);
        look.ui = self.fonts.ui;
        look.ui_small = self.fonts.ui_small;
        look.probe = self.design_probe;
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(spec: &str) -> Stroke {
        keymap::parse_spec(spec).unwrap().0
    }

    #[test]
    fn page_messages_parse() {
        assert_eq!(
            parse_message(r#"{"type":"ready"}"#),
            Some(PageMessage::Ready)
        );
        assert_eq!(
            parse_message(r#"{"type":"retry"}"#),
            Some(PageMessage::Retry(None))
        );
        assert_eq!(
            parse_message(r#"{"type":"restart","nonce":"ab12"}"#),
            Some(PageMessage::Retry(Some("ab12".to_owned())))
        );
        assert_eq!(
            parse_message(r#"{"type":"title","title":"fracta"}"#),
            Some(PageMessage::Title("fracta".to_owned()))
        );
        let key = r#"{"type":"key","key":"P","code":"KeyP","meta":true,"shift":true,"alt":false,"ctrl":false}"#;
        assert_eq!(
            parse_message(key),
            Some(PageMessage::Key(stroke("shift+cmd+p")))
        );
        // Only ⌘ keys are Meru's.
        let plain = r#"{"type":"key","key":"p","code":"KeyP","meta":false}"#;
        assert_eq!(parse_message(plain), None);
        assert_eq!(parse_message("{}"), None);
        assert_eq!(parse_message("not json"), None);
    }

    #[test]
    fn forwarded_keys_use_the_us_key_and_their_modifiers() {
        let none = (false, false, false);
        assert_eq!(stroke_of("p", "KeyP", none), Some(stroke("cmd+p")));
        assert_eq!(
            stroke_of("π", "KeyP", (false, true, false)),
            Some(stroke("alt+cmd+p"))
        );
        assert_eq!(stroke_of(",", "Comma", none), Some(stroke("cmd+,")));
        assert_eq!(stroke_of("1", "Digit1", none), Some(stroke("cmd+1")));
        assert_eq!(
            stroke_of("~", "Backquote", (true, false, false)),
            Some(stroke("shift+cmd+`"))
        );
        assert_eq!(
            stroke_of("ArrowLeft", "ArrowLeft", none),
            Some(stroke("cmd+left"))
        );
        assert_eq!(stroke_of("F5", "F5", none), Some(stroke("cmd+f5")));
        // No `code` (some keyboards): the typed key.
        assert_eq!(stroke_of("j", "", none), Some(stroke("cmd+j")));
        assert_eq!(stroke_of("Unidentified", "", none), None);
    }

    /// B10, B11: what the canvas's ⌘ keys do in Meru's VS Code keymap.
    #[test]
    fn canvas_keys_route_to_meru() {
        keymap::install(keymap::Preset::VsCode, &keymap::Custom::default());
        let route = |spec: &str| route_stroke(stroke(spec));
        assert_eq!(route("cmd+y"), Route::Front);
        // ⇧⌘D is Toggle Code / Design, a Mode menu item: the menu bar runs it.
        assert_eq!(route("shift+cmd+d"), Route::Menu(stroke("shift+cmd+d")));
        assert_eq!(route("cmd+w"), Route::Close);
        assert_eq!(route("cmd+`"), Route::NextWindow);
        assert_eq!(route("shift+cmd+`"), Route::NextWindow);
        assert_eq!(route("cmd+q"), Route::InApp(vec![Action::Quit]));
        assert_eq!(route("cmd+,"), Route::InApp(vec![Action::Settings]));
        let first = |spec: &str| match route(spec) {
            Route::InCode(actions) => actions.first().copied(),
            other => panic!("{spec}: {other:?}"),
        };
        assert_eq!(first("shift+cmd+p"), Some(Action::ShowCommands));
        assert_eq!(first("cmd+p"), Some(Action::QuickOpen));
        assert_eq!(first("alt+cmd+b"), Some(Action::ToggleRightPanel));
        assert_eq!(first("cmd+j"), Some(Action::ToggleBottomPanel));
        // A key that Meru's keymap does not use outside the editor goes to the menu bar.
        assert_eq!(route("cmd+m"), Route::Menu(stroke("cmd+m")));
        // The Edit menu, picked with the pointer, edits in the web view.
        assert_eq!(route_actions(vec![Action::Undo]), Route::Edit("undo:"));
        assert_eq!(route_actions(vec![Action::Paste]), Route::Edit("paste:"));
        assert_eq!(route_actions(vec![Action::CloseWindow]), Route::Close);
        assert_eq!(route("ctrl+cmd+1"), Route::Menu(stroke("ctrl+cmd+1")));
    }

    /// B12, B14: the canvas id of a project is remembered once, also when the window moved on to
    /// another project before the canvas was made.
    #[test]
    fn project_canvases_are_remembered_once() {
        let mut canvas = Canvas::new(None);
        let fracta = PathBuf::from("/Users/me/apps/fracta");
        canvas.set_project_for_test(Some(PathBuf::from("/Users/me/apps/other")));
        let opened = |id: &str| CanvasEvent::Opened(0, Some(fracta.clone()), Ok(id.to_owned()));
        assert_eq!(
            canvas.event(opened("RZWhJ0R8Kp")),
            Some(Followup::Remember(fracta.clone(), "RZWhJ0R8Kp".to_owned()))
        );
        assert_eq!(canvas.event(opened("RZWhJ0R8Kp")), None);
        // Without a project (the canvas list) there is nothing to remember.
        assert_eq!(
            canvas.event(CanvasEvent::Opened(0, None, Ok("x".to_owned()))),
            None
        );
        // Messages of the page.
        canvas.set_server_origin_for_test(SERVER);
        assert_eq!(
            canvas.event(CanvasEvent::Message(
                r#"{"type":"title","title":"fracta"}"#.to_owned(),
                from(true, SERVER)
            )),
            None
        );
        keymap::install(keymap::Preset::VsCode, &keymap::Custom::default());
        assert_eq!(
            canvas.event(CanvasEvent::Message(KEY_P.to_owned(), from(true, SERVER))),
            Some(Followup::Route(Route::InCode(vec![Action::QuickOpen])))
        );
    }

    const SERVER: &str = "http://127.0.0.1:52011";
    const KEY_P: &str = r#"{"type":"key","key":"p","code":"KeyP","meta":true,"shift":false,"alt":false,"ctrl":false}"#;
    const KEY_Q: &str = r#"{"type":"key","key":"q","code":"KeyQ","meta":true,"shift":false,"alt":false,"ctrl":false}"#;

    fn from(main_frame: bool, origin: &str) -> MessageFrom {
        MessageFrom {
            main_frame,
            origin: origin.to_owned(),
        }
    }

    /// Fix round 1: who may say what. Only the main frame counts; the canvas page only from the
    /// running server's origin, Meru's own pages only `retry`/`restart` with the nonce of the
    /// page shown now.
    #[test]
    fn only_the_expected_frame_may_post() {
        let key = parse_message(KEY_Q).unwrap();
        let ready = PageMessage::Ready;
        let title = PageMessage::Title("x".to_owned());
        let retry = |nonce: Option<&str>| PageMessage::Retry(nonce.map(str::to_owned));
        let server = Some(SERVER);

        // The canvas page itself.
        for message in [&key, &ready, &title] {
            assert!(accepts(message, &from(true, SERVER), server, None));
            assert!(accepts(message, &from(true, SERVER), server, Some("n1")));
        }
        // A frame inside the canvas (a frame's HTML), even of the same origin.
        for message in [&key, &ready, &title, &retry(Some("n1"))] {
            assert!(!accepts(message, &from(false, SERVER), server, Some("n1")));
            assert!(!accepts(message, &from(false, ""), server, Some("n1")));
        }
        // Another origin as the main frame: another port, another host, `localhost`, opaque.
        for origin in [
            "http://127.0.0.1:52012",
            "http://127.0.0.1",
            "https://127.0.0.1:52011",
            "http://localhost:52011",
            "http://evil.example",
            "",
        ] {
            assert!(
                !accepts(&key, &from(true, origin), server, None),
                "{origin}"
            );
            assert!(
                !accepts(&ready, &from(true, origin), server, None),
                "{origin}"
            );
        }
        // No server running: no canvas page message at all.
        assert!(!accepts(&key, &from(true, SERVER), None, None));
        assert!(!accepts(&key, &from(true, ""), None, None));

        // Meru's own pages: the button's message with the page's nonce, and nothing else.
        assert!(accepts(
            &retry(Some("n1")),
            &from(true, ""),
            server,
            Some("n1")
        ));
        assert!(accepts(
            &retry(Some("n1")),
            &from(true, ""),
            None,
            Some("n1")
        ));
        assert!(!accepts(
            &retry(Some("n0")),
            &from(true, ""),
            None,
            Some("n1")
        ));
        assert!(!accepts(&retry(None), &from(true, ""), None, Some("n1")));
        assert!(!accepts(&retry(Some("")), &from(true, ""), None, Some("")));
        // The canvas page shows (no nonce): no retry, also from the server's own origin.
        assert!(!accepts(
            &retry(Some("n1")),
            &from(true, SERVER),
            server,
            None
        ));
        assert!(!accepts(&retry(None), &from(true, SERVER), server, None));
        // A page with an address (the server's, any other) never sends Meru's page's message,
        // even with the right nonce: Meru's own pages have an opaque origin.
        assert!(!accepts(
            &retry(Some("n1")),
            &from(true, SERVER),
            server,
            Some("n1")
        ));
        assert!(!accepts(
            &retry(Some("n1")),
            &from(true, "http://evil.example"),
            None,
            Some("n1")
        ));
        // Meru's own page has no keys.
        assert!(!accepts(&key, &from(true, ""), None, Some("n1")));
    }

    /// The canvas window drops what [`accepts`] refuses: ⌘Q from a frame inside the canvas does
    /// nothing, while the same key from the canvas page quits; a Restart from Meru's page needs
    /// that page's nonce.
    #[test]
    fn refused_messages_do_nothing() {
        keymap::install(keymap::Preset::VsCode, &keymap::Custom::default());
        let mut canvas = Canvas::new(None);
        let quit = |canvas: &mut Canvas, from: MessageFrom| {
            canvas.event(CanvasEvent::Message(KEY_Q.to_owned(), from))
        };
        // Before the server runs, nobody may send a key.
        assert_eq!(quit(&mut canvas, from(true, SERVER)), None);
        canvas.set_server_origin_for_test(SERVER);
        assert_eq!(quit(&mut canvas, from(false, SERVER)), None);
        assert_eq!(quit(&mut canvas, from(false, "")), None);
        assert_eq!(quit(&mut canvas, from(true, "http://127.0.0.1:1")), None);
        assert_eq!(
            quit(&mut canvas, from(true, SERVER)),
            Some(Followup::Route(Route::InApp(vec![Action::Quit])))
        );

        // Meru's own page gets a new nonce each time it is shown.
        canvas.show_page_for_test(Page::Stopped(Vec::new()));
        let first = canvas.page_nonce_for_test().unwrap().to_owned();
        assert_eq!(first.len(), 32);
        canvas.show_page_for_test(Page::Failed("x".to_owned(), Vec::new()));
        let nonce = canvas.page_nonce_for_test().unwrap().to_owned();
        assert_ne!(first, nonce);
        let html = page_html(&Page::Stopped(Vec::new()), &FALLBACK, &nonce);
        assert!(
            html.contains(&format!("type:'restart',nonce:'{nonce}'")),
            "{html}"
        );
        // Restart starts the server only with the shown page's nonce. Without a proxy the start
        // shows the Failed page at once, with a new nonce: that change is the sign of a start.
        let restart = |nonce: &str| {
            CanvasEvent::Message(
                format!(r#"{{"type":"restart","nonce":"{nonce}"}}"#),
                from(true, ""),
            )
        };
        assert_eq!(canvas.event(restart(&first)), None);
        assert_eq!(canvas.page_nonce_for_test(), Some(nonce.as_str()));
        assert_eq!(
            canvas.event(CanvasEvent::Message(
                format!(r#"{{"type":"restart","nonce":"{nonce}"}}"#),
                from(false, "")
            )),
            None
        );
        assert_eq!(canvas.page_nonce_for_test(), Some(nonce.as_str()));
        assert_eq!(canvas.event(restart(&nonce)), None);
        assert_ne!(canvas.page_nonce_for_test(), Some(nonce.as_str()));
    }

    /// Sprint 006a: the messages of the live frames parse.
    #[test]
    fn live_messages_parse() {
        assert_eq!(
            parse_message(r#"{"type":"live-start"}"#),
            Some(PageMessage::LiveStart(None))
        );
        assert_eq!(
            parse_message(r#"{"type":"live-start","project":"ui"}"#),
            Some(PageMessage::LiveStart(Some("ui".to_owned())))
        );
        // An empty or a non-string project is no project.
        assert_eq!(
            parse_message(r#"{"type":"live-start","project":""}"#),
            Some(PageMessage::LiveStart(None))
        );
        assert_eq!(
            parse_message(r#"{"type":"live-start","project":3}"#),
            Some(PageMessage::LiveStart(None))
        );
        assert_eq!(
            parse_message(r#"{"type":"live-retry"}"#),
            Some(PageMessage::LiveRetry)
        );
        assert_eq!(
            parse_message(r#"{"type":"live-switch","project":"apps/fracta/ui"}"#),
            Some(PageMessage::LiveSwitch("apps/fracta/ui".to_owned()))
        );
        // A switch names its project.
        assert_eq!(parse_message(r#"{"type":"live-switch"}"#), None);
        assert_eq!(
            parse_message(r#"{"type":"live-switch","project":""}"#),
            None
        );
        assert_eq!(parse_message(r#"{"type":"live-stop"}"#), None);
    }

    /// A Retina pointer position becomes logical points (owner live check: physical pixels
    /// hit-tested against logical rects made every click in the native Canvas miss).
    #[test]
    fn physical_pointer_becomes_logical_points() {
        assert_eq!(to_logical(1400.0, 800.0, 2.0), (700.0, 400.0));
        assert_eq!(to_logical(700.0, 400.0, 1.0), (700.0, 400.0));
        assert_eq!(to_logical(700.0, 400.0, 0.0), (700.0, 400.0));
    }

    /// Sprint 006b: the select/open/design/open-file messages parse, with their live target and
    /// element reference.
    #[test]
    fn live_select_messages_parse() {
        let page = r#"{"type":"live-select","live":{"project":".","kind":"page","target":"/about","width":768},"ref":{"file":"src/routes/about/+page.svelte","line":5,"col":3,"tag":"h1","text":"Hi"}}"#;
        let expected_ref = ElementRef {
            file: "src/routes/about/+page.svelte".to_owned(),
            line: 5,
            col: 3,
            tag: "h1".to_owned(),
            text: "Hi".to_owned(),
            component: None,
            fsi: None,
            fsu: None,
            i: None,
            sel: None,
            fs: None,
        };
        let expected = LiveTarget {
            project: ".".to_owned(),
            target: "/about".to_owned(),
            page: true,
            width: Some(768),
        };
        match parse_message(page) {
            Some(PageMessage::LiveSelect(live, r#ref)) => {
                assert_eq!(live, expected);
                assert_eq!(*r#ref, expected_ref);
            }
            other => panic!("unexpected parse: {other:?}"),
        }
        // live-open carries the same fields.
        let open = page.replace("live-select", "live-open");
        assert!(matches!(
            parse_message(&open),
            Some(PageMessage::LiveOpen(..))
        ));
        // live-design and live-open-file carry only the target.
        let design = r#"{"type":"live-design","live":{"project":".","kind":"component","target":"src/lib/Button.svelte","width":"natural"}}"#;
        assert_eq!(
            parse_message(design),
            Some(PageMessage::LiveDesign(LiveTarget {
                project: ".".to_owned(),
                target: "src/lib/Button.svelte".to_owned(),
                page: false,
                width: None,
            }))
        );
        let open_file = design.replace("live-design", "live-open-file");
        assert!(matches!(
            parse_message(&open_file),
            Some(PageMessage::LiveOpenFile(..))
        ));
        // A malformed live object or a missing ref is nothing.
        assert_eq!(parse_message(r#"{"type":"live-select"}"#), None);
        assert_eq!(
            parse_message(
                r#"{"type":"live-select","live":{"project":".","kind":"page","target":"/"}}"#
            ),
            None
        );
        assert_eq!(parse_message(r#"{"type":"live-design"}"#), None);
    }

    /// B33: a live frame is an `<iframe>` of the dev server inside the canvas page. Its messages
    /// reach the handler with `main_frame: false`, and the dev server's origin is not the canvas
    /// server's: neither counts. Only the canvas page itself may ask for the session.
    #[test]
    fn live_messages_come_only_from_the_canvas_page() {
        let server = Some(SERVER);
        let messages = [
            PageMessage::LiveStart(None),
            PageMessage::LiveStart(Some("ui".to_owned())),
            PageMessage::LiveRetry,
            PageMessage::LiveSwitch("ui".to_owned()),
        ];
        for message in &messages {
            assert!(
                accepts(message, &from(true, SERVER), server, None),
                "{message:?}"
            );
            // A frame inside the canvas: a live frame, or the HTML of a static frame.
            for origin in [SERVER, "http://localhost:5173", ""] {
                assert!(
                    !accepts(message, &from(false, origin), server, None),
                    "{message:?} from an inner frame of {origin}"
                );
            }
            // Another origin as the main frame, also the dev server's.
            for origin in ["http://localhost:5173", "http://127.0.0.1:52012", ""] {
                assert!(
                    !accepts(message, &from(true, origin), server, Some("n1")),
                    "{message:?} from {origin}"
                );
            }
            // No server running, and Meru's own pages (opaque origin, with their nonce).
            assert!(!accepts(message, &from(true, SERVER), None, None));
            assert!(!accepts(message, &from(true, ""), None, Some("n1")));
        }

        // The canvas window passes on only what it accepts.
        let mut canvas = Canvas::new(None);
        canvas.set_server_origin_for_test(SERVER);
        let start = |main_frame: bool, origin: &str| {
            CanvasEvent::Message(
                r#"{"type":"live-start","project":"ui"}"#.to_owned(),
                from(main_frame, origin),
            )
        };
        assert_eq!(canvas.event(start(false, "http://localhost:5173")), None);
        assert_eq!(canvas.event(start(true, "http://localhost:5173")), None);
        assert_eq!(canvas.live_wanted(), None);
        assert_eq!(
            canvas.event(start(true, SERVER)),
            Some(Followup::Live(LiveRequest::Start(Some("ui".to_owned()))))
        );
        assert_eq!(canvas.live_wanted(), Some("ui"));
        let message = |text: &str| CanvasEvent::Message(text.to_owned(), from(true, SERVER));
        assert_eq!(
            canvas.event(message(r#"{"type":"live-retry"}"#)),
            Some(Followup::Live(LiveRequest::Retry))
        );
        assert_eq!(
            canvas.event(message(r#"{"type":"live-switch","project":"site"}"#)),
            Some(Followup::Live(LiveRequest::Switch("site".to_owned())))
        );
        assert_eq!(canvas.live_wanted(), Some("site"));
        // A start without a project keeps the project that the page asked for.
        assert_eq!(
            canvas.event(message(r#"{"type":"live-start"}"#)),
            Some(Followup::Live(LiveRequest::Start(None)))
        );
        assert_eq!(canvas.live_wanted(), Some("site"));
    }

    /// The state that `window.__meru.setLive` gets: the names of the contract, `null` for what
    /// is not known, and the page gets it once it is ready and again only when it changed.
    #[test]
    fn live_state_has_the_contract_shape() {
        let state = LiveState {
            state: LiveStatus::Live,
            project: Some("ui".to_owned()),
            wanted_project: Some("ui".to_owned()),
            origin: Some("http://localhost:5199".to_owned()),
            pages: vec![
                LivePage {
                    route: "/".to_owned(),
                    dynamic: false,
                    file: Some("src/routes/+page.svelte".to_owned()),
                },
                LivePage {
                    route: "/blog/[slug]".to_owned(),
                    dynamic: true,
                    file: None,
                },
            ],
            components: vec![LiveComponent {
                name: "Button".to_owned(),
                file: "src/lib/components/button/ButtonRoot.svelte".to_owned(),
                folder: Some("button".to_owned()),
            }],
            error: None,
        };
        assert_eq!(
            state.to_json(),
            serde_json::json!({
                "state": "live",
                "project": "ui",
                "wantedProject": "ui",
                "origin": "http://localhost:5199",
                "pages": [
                    { "route": "/", "dynamic": false, "file": "src/routes/+page.svelte" },
                    { "route": "/blog/[slug]", "dynamic": true, "file": null },
                ],
                "components": [{
                    "name": "Button",
                    "file": "src/lib/components/button/ButtonRoot.svelte",
                    "folder": "button",
                }],
                "error": null,
            })
        );
        let names: Vec<_> = [
            LiveStatus::Idle,
            LiveStatus::Starting,
            LiveStatus::Live,
            LiveStatus::Error,
            LiveStatus::NoWindow,
            LiveStatus::OtherProject,
        ]
        .map(LiveStatus::as_str)
        .into();
        assert_eq!(
            names,
            [
                "idle",
                "starting",
                "live",
                "error",
                "no-window",
                "other-project"
            ]
        );
        assert_eq!(
            LiveState::no_window(Some("ui")).to_json(),
            serde_json::json!({
                "state": "no-window", "project": null, "wantedProject": "ui", "origin": null,
                "pages": [], "components": [], "error": null,
            })
        );
        // The script calls the page's function with the object, and only where it exists.
        let script = live_script(&state);
        assert!(
            script
                .starts_with("window.__meru && window.__meru.setLive && window.__meru.setLive({\""),
            "{script}"
        );
        assert!(script.ends_with("})"), "{script}");
        let json = &script[script.find('(').unwrap() + 1..script.len() - 1];
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(json).unwrap(),
            state.to_json()
        );

        // Sent once the page is ready, and again only after a change.
        let mut canvas = Canvas::new(None);
        canvas.set_open_for_test(true);
        canvas.set_server_origin_for_test(SERVER);
        canvas.set_live(state.clone());
        assert_eq!(canvas.live_sent_for_test(), None);
        let ready = CanvasEvent::Message(r#"{"type":"ready"}"#.to_owned(), from(true, SERVER));
        assert_eq!(canvas.event(ready), None);
        canvas.set_live(state.clone());
        assert_eq!(canvas.live_sent_for_test(), Some(&state));
        let starting = LiveState {
            state: LiveStatus::Starting,
            origin: None,
            ..state.clone()
        };
        canvas.set_live(starting.clone());
        assert_eq!(canvas.live_sent_for_test(), Some(&starting));
        // A page that says `ready` again (a reload) gets the state again.
        let ready = CanvasEvent::Message(r#"{"type":"ready"}"#.to_owned(), from(true, SERVER));
        assert_eq!(canvas.event(ready), None);
        assert_eq!(canvas.live_sent_for_test(), None);
    }

    // The interface language is the process's (other tests read it): compare with the catalog.
    #[test]
    fn titles_name_the_project() {
        let fracta = window_title(Some(Path::new("/Users/me/apps/fracta")));
        assert!(fracta.ends_with(" — fracta"), "{fracta}");
        assert_eq!(
            fracta,
            winc_i18n::t!("canvas-window-title", project = "fracta")
        );
        assert_eq!(
            window_title(None),
            winc_i18n::t!("canvas-window-title-plain")
        );
        assert_eq!(project_name(Path::new("/")), None);
    }

    #[test]
    fn own_pages_escape_and_offer_the_retry() {
        let look = FALLBACK;
        let starting = page_html(&Page::Starting, &look, "ab12");
        assert!(starting.contains(&escape(winc_i18n::t!("canvas-starting"))));
        assert!(!starting.contains("<button"));
        let failed = page_html(
            &Page::Failed(
                "Node <26> was not found".to_owned(),
                vec!["line <1>".to_owned()],
            ),
            &look,
            "ab12",
        );
        assert!(failed.contains("Node &lt;26&gt; was not found"));
        assert!(failed.contains("line &lt;1&gt;"));
        assert!(failed.contains(&escape(winc_i18n::t!("canvas-try-again"))));
        assert!(failed.contains("messageHandlers.meruCanvas.postMessage"));
        assert!(failed.contains("type:'retry',nonce:'ab12'"));
        // Only hex digits of a nonce reach the page.
        assert!(page_html(&Page::Stopped(vec![]), &look, "ab'</x>").contains("nonce:'ab'"));
        let stopped = page_html(&Page::Stopped(vec![]), &look, "ab12");
        assert!(stopped.contains(&escape(winc_i18n::t!("canvas-stopped-title"))));
        assert!(stopped.contains(&escape(winc_i18n::t!("canvas-restart"))));
    }
}
