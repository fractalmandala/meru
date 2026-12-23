//! Native `cpui_render` view for Hungnotes (right side panel Markdown scratchpad).

use cpui_render::{Font, Frame, Rect};

use super::{
    CodeHighlight, draw_action_button, draw_code_area, draw_divider, draw_panel_scrollbar,
    draw_panel_subheader, draw_row_highlight,
};
use crate::app::tools::{ToolFocus, ToolHit};
use crate::app::{App, Focus, Hover};
use crate::view::{draw_bar_field, ellipsize, ui_text, ui_text_small};

const PAD: f32 = 12.0;

/// Draw Hungnotes inside `area`.
pub(super) fn draw_hungnotes(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 20.0 || area.h <= 20.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    // Header bar: HUNGNOTES + Open in Editor + New Note + Previous Docs Drawer.
    let small_font = Font::ui(app.fonts.ui_small);
    let btn_gap = 8.0;
    let open_w = frame.measure(small_font, "Open").ceil() + 14.0;
    let new_w = frame.measure(small_font, "+New").ceil() + 14.0;
    let drawer_w = frame.measure(small_font, "Docs").ceil() + 14.0;
    let right_reserved = open_w + new_w + drawer_w + btn_gap * 2.0 + PAD;

    let header = draw_panel_subheader(app, frame, area, "HUNGNOTES", right_reserved);
    let btn_h = 22.0;
    let btn_y = header.y + (header.h - btn_h) * 0.5;
    let mut rx = header.right() - PAD;

    let drawer_open = app.tools.hungnotes.drawer_open;
    rx -= drawer_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, drawer_w, btn_h),
        header,
        "Docs",
        drawer_open,
        ToolHit::HungnotesToggleDrawer,
    );
    rx -= btn_gap;

    rx -= new_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, new_w, btn_h),
        header,
        "+New",
        false,
        ToolHit::HungnotesNewNote,
    );
    rx -= btn_gap;

    rx -= open_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, open_w, btn_h),
        header,
        "Open",
        false,
        ToolHit::HungnotesOpenInEditor,
    );

    let below = Rect::new(
        area.x,
        header.bottom(),
        area.w,
        (area.bottom() - header.bottom()).max(0.0),
    );

    if drawer_open {
        draw_drawer(app, frame, below);
        return;
    }

    // Editable note title bar.
    let title_bar = Rect::new(below.x, below.y, below.w, 32.0);
    let ext_w = frame.measure(Font::ui(app.fonts.ui_small), ".md") + 6.0;
    let save_dirty = app.tools.hungnotes.save_due.is_some();
    let status_w = if save_dirty { 14.0 } else { 0.0 };
    let title_rect = Rect::new(
        title_bar.x + PAD,
        title_bar.y + 4.0,
        (title_bar.w - PAD * 2.0 - ext_w - status_w).max(40.0),
        24.0,
    );
    let title_focused = app.focus == Focus::Tool(ToolFocus::HungnotesTitle);
    if title_focused {
        frame.rect_clipped(
            Rect::new(title_rect.x, title_rect.bottom() - 1.0, title_rect.w, 1.0),
            0.0,
            p.accent,
            title_bar,
        );
    }
    let mut title_field = std::mem::take(&mut app.tools.hungnotes.title);
    let title_caret = frame.within(title_bar, |frame| {
        draw_bar_field(app, frame, title_rect, &mut title_field, "note-title", title_focused)
    });
    app.tools.hungnotes.title = title_field;
    if let Some(c) = title_caret {
        app.ime.cursor = Some(c);
    }
    app.hits
        .tools
        .push((title_rect.intersect(below), ToolHit::HungnotesTitleField));

    ui_text_small(
        frame,
        app,
        title_rect.right() + 2.0,
        title_bar,
        ".md",
        p.text_dim,
        title_bar,
    );
    if save_dirty {
        let dot = Rect::new(title_bar.right() - PAD - 6.0, title_bar.y + 13.0, 6.0, 6.0);
        frame.rect_clipped(dot, 3.0, p.accent, title_bar);
    }
    draw_divider(frame, p, below, title_bar.bottom() - 1.0, below);

    // Full-height Markdown scratchpad editor.
    let body_rect = Rect::new(
        below.x,
        title_bar.bottom(),
        below.w,
        (below.bottom() - title_bar.bottom()).max(0.0),
    );
    app.tools.hungnotes.body_rect = body_rect;
    let body_focused = app.focus == Focus::Tool(ToolFocus::HungnotesBody);
    let mut body = std::mem::take(&mut app.tools.hungnotes.body);
    let body_caret = draw_code_area(
        app,
        frame,
        body_rect,
        &mut body,
        "Start writing markdown notes…",
        body_focused,
        false,
        CodeHighlight::Markdown,
    );
    app.tools.hungnotes.body = body;
    if let Some(c) = body_caret {
        app.ime.cursor = Some(c);
    }
    if body_rect.w > 0.0 && body_rect.h > 0.0 {
        app.hits.tools.push((body_rect, ToolHit::HungnotesBodyField));
    }
}

fn draw_drawer(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    app.tools.hungnotes.drawer_rect = area;

    // Folder path caption.
    let caption_h = 24.0;
    let caption = Rect::new(area.x, area.y, area.w, caption_h);
    let dir_str = app.tools.hungnotes.dir.display().to_string();
    let count = app.tools.hungnotes.notes.len();
    let cap_text = format!("{dir_str}  ({count})");
    let shown = ellipsize(frame, &cap_text, app.fonts.ui_small, (area.w - PAD * 2.0).max(40.0));
    ui_text_small(frame, app, area.x + PAD, caption, &shown, p.text_dim, caption);
    draw_divider(frame, p, area, caption.bottom() - 1.0, area);

    let list_area = Rect::new(
        area.x,
        caption.bottom(),
        area.w,
        (area.bottom() - caption.bottom()).max(0.0),
    );
    let row_h = 28.0;
    let content_h = app.tools.hungnotes.notes.len() as f32 * row_h + 8.0;
    app.tools.hungnotes.drawer_max_scroll = (content_h - list_area.h).max(0.0);
    app.tools.hungnotes.drawer_scroll = app
        .tools
        .hungnotes
        .drawer_scroll
        .clamp(0.0, app.tools.hungnotes.drawer_max_scroll);
    let scroll = app.tools.hungnotes.drawer_scroll;

    if app.tools.hungnotes.notes.is_empty() {
        let msg = Rect::new(list_area.x + PAD, list_area.y + 12.0, list_area.w - PAD * 2.0, 20.0);
        ui_text_small(frame, app, msg.x, msg, "No notes yet. Click +New.", p.text_dim, list_area);
        return;
    }

    let current = app.tools.hungnotes.current_file.clone();
    let notes = app.tools.hungnotes.notes.clone();
    for (idx, note) in notes.iter().enumerate() {
        let y = list_area.y + 4.0 + idx as f32 * row_h - scroll;
        if y + row_h <= list_area.y {
            continue;
        }
        if y >= list_area.bottom() {
            break;
        }
        let row = Rect::new(list_area.x + 6.0, y, (list_area.w - 14.0).max(20.0), row_h - 2.0);
        let active = note.filename == current;
        let del_hit = ToolHit::HungnotesDrawerDelete(idx);
        let item_hit = ToolHit::HungnotesDrawerItem(idx);
        let hovered = matches!(app.pointer.hover, Hover::Tool(h) if h == item_hit || h == del_hit);
        draw_row_highlight(frame, p, row, list_area, active, hovered);

        let del_w = 20.0;
        let del_rect = Rect::new(row.right() - del_w - 2.0, row.y + 3.0, del_w, row.h - 6.0);
        let size_text = if note.size < 1024 {
            format!("{} B", note.size)
        } else {
            format!("{:.1} KB", note.size as f64 / 1024.0)
        };
        let size_w = frame.measure(Font::ui(app.fonts.ui_small), &size_text);
        let name_budget = (row.w - del_w - size_w - 24.0).max(40.0);
        let title_shown = ellipsize(frame, &note.title, app.fonts.ui, name_budget);
        let ink = if active { p.text } else { p.text_muted };
        ui_text(frame, app, row.x + 8.0, row, &title_shown, ink, list_area);

        if hovered {
            // Register delete button BEFORE row so click hits delete first.
            draw_action_button(app, frame, del_rect, list_area, "×", false, del_hit);
        } else {
            ui_text_small(
                frame,
                app,
                row.right() - size_w - 8.0,
                row,
                &size_text,
                p.text_dim,
                list_area,
            );
        }
        let vis = row.intersect(list_area);
        if vis.w > 0.0 && vis.h > 0.0 {
            app.hits.tools.push((vis, item_hit));
        }
    }

    draw_panel_scrollbar(frame, p, list_area, scroll, content_h);
}
