//! Browser panel tool: a small web view for the dev servers Meru runs.
//!
//! The address bar sits at the top of the panel. The page fills the rest. On
//! macOS the page is a real `WKWebView` placed over the panel, the same host
//! the Design surface uses. Pop Out opens the same address in the system
//! browser, in its own window.

use cpui_render::Rect;

use super::{ToolFocus, ToolHit};
use crate::app::{App, Focus};
use crate::field::TextField;

/// Height of the browser toolbar (address bar row), logical pixels.
pub(crate) const TOOLBAR_H: f32 = 34.0;

/// State of the Browser panel.
pub struct BrowserState {
    /// The address field.
    pub url_field: TextField,
    /// The address currently loaded (normalized), empty before the first Go.
    pub current_url: String,
    /// The address last handed to the web view; a reload clears it.
    pub loaded_url: String,
    /// The page area from the last frame, filled by the view.
    pub content_rect: Rect,
    /// The native web view (macOS only), created on first show.
    #[cfg(target_os = "macos")]
    pub webview: Option<crate::macos::DesignWebView>,
}

impl Default for BrowserState {
    fn default() -> Self {
        let mut url_field = TextField::default();
        url_field.set_text("http://localhost:5173");
        Self {
            url_field,
            current_url: String::new(),
            loaded_url: String::new(),
            content_rect: Rect::default(),
            #[cfg(target_os = "macos")]
            webview: None,
        }
    }
}

/// Normalize typed text into a loadable address: trim, add `http://` when the
/// scheme is missing. Returns `None` for empty or whitespace-only text.
pub fn normalize_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains("://") {
        Some(text.to_owned())
    } else {
        Some(format!("http://{text}"))
    }
}

impl App {
    /// Load the address in the field into the panel.
    pub(crate) fn browser_navigate(&mut self) {
        let Some(url) = normalize_url(self.tools.browser.url_field.text()) else {
            return;
        };
        self.tools.browser.current_url = url;
        self.tools.browser.loaded_url.clear();
        self.sync_browser_webview();
        self.request_redraw();
    }

    /// Reload the current page.
    pub(super) fn browser_reload(&mut self) {
        if self.tools.browser.current_url.is_empty() {
            self.browser_navigate();
            return;
        }
        self.tools.browser.loaded_url.clear();
        self.sync_browser_webview();
        self.request_redraw();
    }

    /// Open the current address in the system browser, in its own window.
    pub(super) fn browser_pop_out(&mut self) {
        let url = if self.tools.browser.current_url.is_empty() {
            normalize_url(self.tools.browser.url_field.text())
        } else {
            Some(self.tools.browser.current_url.clone())
        };
        let Some(url) = url else {
            self.flash("Browser: type an address first");
            return;
        };
        if let Err(error) = crate::system::open_url(&url) {
            self.flash(format!("Browser: {error}"));
        }
    }

    /// Sync the Browser panel's native web view with its page state.
    #[cfg(target_os = "macos")]
    pub(crate) fn sync_browser_webview(&mut self) {
        let Some(window) = self.window.handle.clone() else {
            return;
        };
        let shown = self.tool_tab_shown(super::ToolKind::Browser)
            && !self.window.hidden
            && !self.settings.open
            && !self.overlays.picker.open
            && self.overlays.form_dialog.is_none()
            && !self.tools.browser.current_url.is_empty();
        let (window_h, zoom) = (self.layout.window.h, self.zoom());
        sync_page(&window, window_h, zoom, shown, &mut self.tools.browser);
    }

    /// Non-macOS no-op stub for [`Self::sync_browser_webview`].
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn sync_browser_webview(&mut self) {}

    /// Handle pointer press inside the Browser panel.
    pub(super) fn press_browser_hit(&mut self, hit: ToolHit, x: f32, _y: f32, clicks: u8) {
        match hit {
            ToolHit::BrowserPanel => {
                self.set_focus(Focus::Tool(ToolFocus::BrowserPanel));
            }
            ToolHit::BrowserUrl => {
                self.set_focus(Focus::Tool(ToolFocus::BrowserUrl));
                if clicks == 2 {
                    self.tools.browser.url_field.select_all();
                } else {
                    let pos = self.tools.browser.url_field.view.position_at(x);
                    self.tools.browser.url_field.set_caret(pos, false);
                }
            }
            ToolHit::BrowserGo => self.browser_navigate(),
            ToolHit::BrowserReload => self.browser_reload(),
            ToolHit::BrowserPopOut => self.browser_pop_out(),
            _ => {}
        }
        self.reset_blink();
        self.request_redraw();
    }
}

/// Sync one page state's native web view: bounds, visibility, and the loaded
/// address. Shared by the Browser and Roam panels.
#[cfg(target_os = "macos")]
pub(crate) fn sync_page(
    window: &winit::window::Window,
    window_h: f32,
    zoom: f32,
    shown: bool,
    state: &mut BrowserState,
) {
    let rect = state.content_rect;
    let drawable = rect.w > 10.0 && rect.h > 10.0;
    if shown && drawable && state.webview.is_none() {
        state.webview = crate::macos::DesignWebView::new(window, |_| {});
    }
    let current = state.current_url.clone();
    if let Some(webview) = &mut state.webview {
        webview.set_frame(window, rect, window_h, zoom);
        webview.set_visible(window, shown && drawable);
        if shown && drawable && state.loaded_url != current {
            webview.load_url(&current);
            state.loaded_url = current;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses_gain_a_scheme() {
        assert_eq!(normalize_url(" localhost:3000 ").as_deref(), Some("http://localhost:3000"));
        assert_eq!(normalize_url("https://example.com/a").as_deref(), Some("https://example.com/a"));
        assert_eq!(normalize_url(""), None);
    }
}
