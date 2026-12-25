//! Native `cpui_render` view for the Live Themer tool (right side panel).

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};

use super::{draw_action_button, draw_divider, draw_input_frame, draw_panel_scrollbar};
use crate::app::tools::{ToolFocus, ToolHit};
use crate::app::{App, Focus};
use crate::theme::{VarGroup, var_hex};
use crate::view::controls::switch;
use crate::view::{draw_bar_field, ellipsize, ui_text, ui_text_small};

const PAD: f32 = 12.0;
/// Height of the pinned header.
const HEADER_H: f32 = 30.0;
/// Height of the Live switch row.
const LIVE_ROW_H: f32 = 26.0;
/// Height of one color card.
const CARD_H: f32 = 72.0;
/// Gap between color cards.
const CARD_GAP: f32 = 8.0;
/// Side of a card's color box.
const SWATCH: f32 = 36.0;

/// Draw the Live Themer panel inside `area`.
pub(super) fn draw_livethemer(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 20.0 || area.h <= 20.0 {
        return;
    }
    app.live_themer_sync();
    let palette = Arc::clone(&app.palette);
    let p = &*palette;
    let themes = Arc::clone(&app.themes);
    let dark = p.dark;
    let Some(entry) = themes.list(dark).get(app.theme_slot(dark)) else {
        return;
    };

    // Header (pinned at top).
    let header = Rect::new(area.x, area.y, area.w, HEADER_H);
    let title_budget = (header.w - PAD * 2.0).max(36.0);
    let title = ellipsize(frame, "LIVE THEMER", app.fonts.ui_small, title_budget);
    ui_text_small(frame, app, header.x + PAD, header, &title, p.text_muted, header);
    draw_divider(frame, p, area, header.bottom() - 1.0, area);

    // Scrollable body.
    let body = Rect::new(
        area.x,
        header.bottom(),
        area.w,
        (area.bottom() - header.bottom()).max(0.0),
    );
    let state_scroll = app.tools.livethemer.scroll;
    let x = body.x + PAD;
    let w = (body.w - PAD * 2.0 - 4.0).max(80.0);
    let mut y = body.y + 10.0 - state_scroll;
    let live = app.tools.livethemer.live;
    let working = app.tools.livethemer.working;
    let tokens = working.unwrap_or_else(|| entry.tokens());
    let user_theme = entry.path().is_some();

    // 1. The Live switch row: label left, switch right, the whole row toggles.
    let live_row = Rect::new(x, y, w, LIVE_ROW_H);
    if live_row.bottom() > body.y && live_row.y < body.bottom() {
        ui_text(frame, app, x, live_row, "Live", p.text, body);
        let track = Rect::new(
            live_row.right() - 32.0,
            live_row.y + (LIVE_ROW_H - 18.0) / 2.0,
            32.0,
            18.0,
        );
        switch(frame, p, track, f32::from(live), body);
        let hit = live_row.intersect(body);
        if hit.w > 0.0 && hit.h > 0.0 {
            app.hits.tools.push((hit, ToolHit::LiveThemerToggle));
        }
    }
    y += LIVE_ROW_H + 4.0;
    let probe_row = Rect::new(x, y, w, LIVE_ROW_H);
    if probe_row.bottom() > body.y && probe_row.y < body.bottom() {
        ui_text(frame, app, x, probe_row, "Probe", p.text, body);
        let track = Rect::new(
            probe_row.right() - 32.0,
            probe_row.y + (LIVE_ROW_H - 18.0) / 2.0,
            32.0,
            18.0,
        );
        switch(frame, p, track, f32::from(app.design_probe), body);
        let hit = probe_row.intersect(body);
        if hit.w > 0.0 && hit.h > 0.0 {
            app.hits.tools.push((hit, ToolHit::LiveThemerProbe));
        }
    }
    y += LIVE_ROW_H + 4.0;

    // 2. Status line: the active theme's name and where it lives.
    let status_row = Rect::new(x, y, w, 16.0);
    if status_row.bottom() > body.y && status_row.y < body.bottom() {
        let status = format!(
            "{} · {}",
            entry.name(),
            if user_theme { "user theme" } else { "built-in theme" }
        );
        let shown = ellipsize(frame, &status, app.fonts.ui_small, w);
        ui_text_small(frame, app, x, status_row, &shown, p.text_dim, body);
    }
    y += 22.0;

    // 3. Save row: save over the active theme file. User themes only: a built-in theme has no
    // file to write, so the button gives way to a hint to save a copy as a new theme instead.
    let save_h = 22.0;
    if live && user_theme {
        draw_action_button(
            app,
            frame,
            Rect::new(x, y, 64.0, save_h),
            body,
            "Save",
            false,
            ToolHit::LiveThemerSave,
        );
    } else {
        let rect = Rect::new(x, y, 64.0, save_h);
        if rect.bottom() > body.y && rect.y < body.bottom() {
            draw_dimmed_button(app, frame, rect, body, "Save");
        }
    }
    // The hint sits right of the button: what the button needs before it can act.
    let note = if !live {
        "Turn Live on to edit"
    } else if !user_theme {
        "Save as new instead"
    } else {
        ""
    };
    if !note.is_empty() && y + save_h > body.y && y < body.bottom() {
        let shown = ellipsize(frame, note, app.fonts.ui_small, (w - 72.0).max(40.0));
        ui_text_small(
            frame,
            app,
            x + 72.0,
            Rect::new(x + 72.0, y, w - 72.0, save_h),
            &shown,
            p.text_dim,
            body,
        );
    }
    y += save_h + 6.0;

    // 4. Save-as-new row: a name field plus its button.
    let name_w = (w - 96.0 - 6.0).max(60.0);
    let name_rect = Rect::new(x, y, name_w, save_h);
    if name_rect.bottom() > body.y && name_rect.y < body.bottom() {
        let focused = app.focus == Focus::Tool(ToolFocus::LiveThemerName);
        draw_input_frame(frame, p, name_rect, body, focused, false);
        let mut field = std::mem::take(&mut app.tools.livethemer.name_field);
        let caret = frame.within(body, |frame| {
            draw_bar_field(app, frame, name_rect.inset(6.0, 2.0), &mut field, "", focused)
        });
        app.tools.livethemer.name_field = field;
        if let Some(c) = caret {
            app.ime.cursor = Some(c);
        }
        if live {
            let vis = name_rect.intersect(body);
            if vis.w > 0.0 && vis.h > 0.0 {
                app.hits.tools.push((vis, ToolHit::LiveThemerNewField));
            }
        }
    }
    let new_name = app.tools.livethemer.name_field.text().trim().to_owned();
    if live && !new_name.is_empty() {
        draw_action_button(
            app,
            frame,
            Rect::new(x + name_w + 6.0, y, w - name_w - 6.0, save_h),
            body,
            "Save New",
            false,
            ToolHit::LiveThemerNewSave,
        );
    } else {
        let rect = Rect::new(x + name_w + 6.0, y, w - name_w - 6.0, save_h);
        if rect.bottom() > body.y && rect.y < body.bottom() {
            draw_dimmed_button(app, frame, rect, body, "Save New");
        }
    }
    y += save_h + 10.0;
    draw_divider(frame, p, body, y, body);
    y += 10.0;

    // 5. The variable rows, grouped as in the theme file.
    let rows = app.tools.livethemer.rows.clone();
    let selected = app.tools.livethemer.selected;
    if app.tools.livethemer.swatch_rects.len() != rows.len() {
        app.tools.livethemer.swatch_rects = vec![Rect::default(); rows.len()];
    }
    let cols: usize = if w < 280.0 { 2 } else { 3 };
    let card_w = ((w - CARD_GAP * (cols - 1) as f32) / cols as f32).max(40.0);
    let mut last_group: Option<VarGroup> = None;
    let mut col = 0usize;
    for (index, row) in rows.iter().enumerate() {
        if Some(row.id.group) != last_group {
            if col != 0 {
                y += CARD_H + CARD_GAP;
                col = 0;
            }
            if last_group.is_some() {
                y += 4.0;
            }
            let group_row = Rect::new(x, y, w, 18.0);
            if group_row.bottom() > body.y && group_row.y < body.bottom() {
                ui_text_small(
                    frame,
                    app,
                    x,
                    group_row,
                    row.id.group.label(),
                    p.text_muted,
                    body,
                );
            }
            y += 22.0;
            last_group = Some(row.id.group);
        }
        let cx = x + col as f32 * (card_w + CARD_GAP);
        let rect = Rect::new(cx, y, card_w, CARD_H);
        let visible = rect.bottom() > body.y && rect.y < body.bottom();
        if visible {
            if selected == Some(index) {
                frame.rect_clipped(rect, 6.0, p.selected, body);
            }
            let color = row.id.get(&tokens);
            let swatch = Rect::new(
                cx + (card_w - SWATCH) / 2.0,
                rect.y + 8.0,
                SWATCH,
                SWATCH,
            );
            frame.rect_clipped(swatch, 6.0, color, body);
            let rim = p.border;
            let edge = body.inset(-1.0, -1.0);
            frame.rect_clipped(Rect::new(swatch.x, swatch.y, swatch.w, 1.0), 0.0, rim, edge);
            frame.rect_clipped(
                Rect::new(swatch.x, swatch.bottom() - 1.0, swatch.w, 1.0),
                0.0,
                rim,
                edge,
            );
            frame.rect_clipped(Rect::new(swatch.x, swatch.y, 1.0, swatch.h), 0.0, rim, edge);
            frame.rect_clipped(
                Rect::new(swatch.right() - 1.0, swatch.y, 1.0, swatch.h),
                0.0,
                rim,
                edge,
            );
            app.tools.livethemer.swatch_rects[index] = swatch;
            let name_row = Rect::new(cx + 4.0, swatch.bottom() + 2.0, card_w - 8.0, 14.0);
            let shown = ellipsize(frame, row.key, app.fonts.ui_small, name_row.w);
            let ink = if live { p.text } else { p.text_dim };
            ui_text_small(frame, app, name_row.x, name_row, &shown, ink, body);
            let hex_row = Rect::new(name_row.x, name_row.bottom(), name_row.w, 12.0);
            ui_text_small(
                frame,
                app,
                hex_row.x,
                hex_row,
                &var_hex(color),
                p.text_dim,
                body,
            );
            if live {
                let hit = rect.intersect(body);
                if hit.w > 0.0 && hit.h > 0.0 {
                    app.hits.tools.push((hit, ToolHit::LiveThemerVar(index)));
                }
            }
        } else if index < app.tools.livethemer.swatch_rects.len() {
            app.tools.livethemer.swatch_rects[index] = Rect::default();
        }
        col += 1;
        if col == cols {
            col = 0;
            y += CARD_H + CARD_GAP;
        }
    }
    if col != 0 {
        y += CARD_H;
    }

    let content_h = (y + state_scroll - body.y) + 12.0;
    app.tools.livethemer.max_scroll = (content_h - body.h).max(0.0);
    app.tools.livethemer.scroll = app
        .tools
        .livethemer
        .scroll
        .clamp(0.0, app.tools.livethemer.max_scroll);
    draw_panel_scrollbar(frame, p, body, app.tools.livethemer.scroll, content_h);
}

/// Draw a button-shaped pill that does nothing: the dimmed stand-in for a disabled action.
fn draw_dimmed_button(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    label: &str,
) {
    let p = &*app.palette;
    frame.rect_clipped(rect, 3.0, p.group_bg, clip);
    let ink = p.text_dim.alpha(p.text_dim.a * 0.6);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), label);
    let tx = rect.x + ((rect.w - tw) * 0.5).max(2.0);
    ui_text_small(frame, app, tx, rect, label, ink, clip.intersect(rect));
}
