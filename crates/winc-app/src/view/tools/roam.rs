//! Roam panel view: a Pi switcher toolbar over the embedded Pi Roam page.

use std::sync::Arc;

use cpui_render::{Frame, Rect};

use super::{draw_action_button, draw_divider};
use crate::app::tools::{ToolHit, browser::TOOLBAR_H};
use crate::app::{App, Hover};
use crate::view::{ui_text, ui_text_small};

const PAD: f32 = 8.0;

pub(super) fn draw_roam(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 40.0 || area.h <= TOOLBAR_H + 10.0 {
        return;
    }
    app.poll_roam();
    let palette = Arc::clone(&app.palette);
    let p = &*palette;
    frame.surface_clipped(area, 0.0, p.editor_bg, area);

    // Toolbar: Pi switcher, Reload, Pop Out.
    let bar = Rect::new(area.x, area.y, area.w, TOOLBAR_H);
    let reload_w = 58.0;
    let pop_w = 64.0;
    let gap = 6.0;
    let switch_w = (bar.w - PAD * 2.0 - reload_w - pop_w - gap * 2.0).max(80.0);
    let switch_rect = Rect::new(area.x + PAD, area.y + 5.0, switch_w, TOOLBAR_H - 10.0);
    let switch_hot = app.pointer.hover == Hover::Tool(ToolHit::RoamSwitcher);
    frame.rect_clipped(
        switch_rect,
        4.0,
        if switch_hot { p.hover } else { p.group_bg },
        bar,
    );
    let current = app
        .tools
        .roam
        .selected
        .clone()
        .unwrap_or_else(|| "Pi Roam".to_owned());
    let label = format!("{current}  ▾");
    ui_text_small(frame, app, switch_rect.x + 8.0, switch_rect, &label, p.text, bar);
    app.hits.tools.push((switch_rect.intersect(bar), ToolHit::RoamSwitcher));

    let mut x = switch_rect.right() + gap;
    let reload = Rect::new(x, switch_rect.y, reload_w, switch_rect.h);
    draw_action_button(app, frame, reload, bar, "Reload", false, ToolHit::RoamReload);
    x += reload_w + gap;
    let pop = Rect::new(x, switch_rect.y, pop_w, switch_rect.h);
    draw_action_button(app, frame, pop, bar, "Pop Out", false, ToolHit::RoamPopOut);
    draw_divider(frame, p, area, bar.bottom() - 1.0, area);

    // Pi switcher dropdown.
    if app.tools.roam.picker_open {
        let row_h = 26.0;
        let h = (app.tools.roam.pis.len() as f32 * row_h).max(row_h);
        let menu = Rect::new(switch_rect.x, bar.bottom() + 4.0, switch_w.max(200.0), h);
        frame.shadow(menu, 6.0, 12.0, 4.0, p.shadow.alpha(0.22), None);
        frame.rect_clipped(menu, 6.0, p.popup_bg, area);
        frame.rect_clipped(
            Rect::new(menu.x, menu.y, menu.w, 1.0),
            0.0,
            p.popup_border,
            area,
        );
        for (i, pi) in app.tools.roam.pis.clone().iter().enumerate() {
            let row = Rect::new(menu.x, menu.y + i as f32 * row_h, menu.w, row_h);
            if app.pointer.hover == Hover::Tool(ToolHit::RoamPi(i)) {
                frame.rect_clipped(row, 0.0, p.hover, menu);
            }
            let detail = match pi.port {
                Some(port) => format!("{} · {port}", pi.state),
                None => pi.state.clone(),
            };
            ui_text_small(frame, app, row.x + 10.0, row, &pi.name, p.text, menu);
            let dw = frame.measure(cpui_render::Font::ui(app.fonts.ui_small), &detail);
            ui_text_small(
                frame,
                app,
                row.right() - dw - 10.0,
                row,
                &detail,
                p.text_muted,
                menu,
            );
            app.hits.tools.push((row.intersect(menu), ToolHit::RoamPi(i)));
        }
        if app.tools.roam.pis.is_empty() {
            ui_text_small(
                frame,
                app,
                menu.x + 10.0,
                Rect::new(menu.x, menu.y, menu.w, row_h),
                "No Pis found",
                p.text_dim,
                menu,
            );
        }
    }

    // Page area: the web view covers this once a Pi page is loaded.
    let content = Rect::new(
        area.x,
        bar.bottom(),
        area.w,
        (area.bottom() - bar.bottom()).max(0.0),
    );
    app.tools.roam.page.content_rect = content;
    if app.tools.roam.page.current_url.is_empty() {
        let msg = if app.tools.roam.status.is_empty() {
            "Starting Pi…".to_owned()
        } else {
            app.tools.roam.status.clone()
        };
        ui_text(
            frame,
            app,
            content.x + PAD,
            Rect::new(content.x, content.y + 8.0, content.w, 18.0),
            &msg,
            p.text_dim,
            content,
        );
    }
    app.hits.tools.push((content.intersect(area), ToolHit::RoamPanel));
}
