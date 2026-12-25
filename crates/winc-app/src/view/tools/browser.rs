//! Native view for the Browser tool: an address bar, then the page area.
//!
//! The page itself is the native web view placed over `content_rect` by
//! [`App::sync_browser_webview`]; here we paint the toolbar and, before the
//! first navigation (or off macOS), a placeholder in the page area.

use cpui_render::{Frame, Rect};

use super::{draw_action_button, draw_divider, draw_input_frame};
use crate::app::tools::{ToolFocus, ToolHit, browser::TOOLBAR_H};
use crate::app::{App, Focus};
use crate::view::{draw_bar_field, ui_text_small};

const PAD: f32 = 8.0;

pub(super) fn draw_browser(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 40.0 || area.h <= TOOLBAR_H + 10.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    frame.surface_clipped(area, 0.0, p.editor_bg, area);
    let _ = &palette;

    // Toolbar: address field, then Go, Reload, Pop Out buttons.
    let bar = Rect::new(area.x, area.y, area.w, TOOLBAR_H);
    let pop_w = 64.0;
    let reload_w = 58.0;
    let go_w = 34.0;
    let gap = 6.0;
    let field_w = (bar.w - PAD * 2.0 - go_w - reload_w - pop_w - gap * 3.0).max(60.0);
    let field_rect = Rect::new(area.x + PAD, area.y + 5.0, field_w, TOOLBAR_H - 10.0);
    let focused = app.focus == Focus::Tool(ToolFocus::BrowserUrl);
    draw_input_frame(frame, p, field_rect, bar, focused, false);
    let mut field = std::mem::take(&mut app.tools.browser.url_field);
    let caret = frame.within(bar, |frame| {
        draw_bar_field(app, frame, field_rect.inset(6.0, 2.0), &mut field, "", focused)
    });
    app.tools.browser.url_field = field;
    if let Some(c) = caret {
        app.ime.cursor = Some(c);
    }
    app.hits.tools.push((field_rect.intersect(bar), ToolHit::BrowserUrl));

    let mut x = field_rect.right() + gap;
    let go = Rect::new(x, field_rect.y, go_w, field_rect.h);
    draw_action_button(app, frame, go, bar, "Go", false, ToolHit::BrowserGo);
    x += go_w + gap;
    let reload = Rect::new(x, field_rect.y, reload_w, field_rect.h);
    draw_action_button(app, frame, reload, bar, "Reload", false, ToolHit::BrowserReload);
    x += reload_w + gap;
    let pop = Rect::new(x, field_rect.y, pop_w, field_rect.h);
    draw_action_button(app, frame, pop, bar, "Pop Out", false, ToolHit::BrowserPopOut);

    draw_divider(frame, p, area, bar.bottom() - 1.0, area);

    // Page area: the web view covers this on macOS once a page is loaded.
    let content = Rect::new(
        area.x,
        bar.bottom(),
        area.w,
        (area.bottom() - bar.bottom()).max(0.0),
    );
    app.tools.browser.content_rect = content;
    if app.tools.browser.current_url.is_empty() {
        let msg = "Type an address and press Enter.";
        ui_text_small(
            frame,
            app,
            content.x + PAD,
            Rect::new(content.x, content.y + 8.0, content.w, 18.0),
            msg,
            p.text_dim,
            content,
        );
    }
    app.hits.tools.push((content.intersect(area), ToolHit::BrowserPanel));
}
