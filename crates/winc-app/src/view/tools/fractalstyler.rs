//! Native `cpui_render` view for Fractalstyler (right side panel Sass/SCSS/CSS sidebar editor).

use cpui_render::{Font, Frame, Rect};

use super::{
    CodeHighlight, draw_action_button, draw_chip_button, draw_code_area, draw_divider,
    draw_input_frame, draw_panel_scrollbar, draw_row_highlight,
};
use crate::app::tools::{ToolFocus, ToolHit};
use crate::app::{App, Focus, Hover};
use crate::view::{draw_bar_field, ellipsize, ui_text, ui_text_small};

const PAD: f32 = 10.0;

/// Draw Fractalstyler inside `area`.
pub(super) fn draw_fractalstyler(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 20.0 || area.h <= 20.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    // 1. Header bar: clickable file badge + action buttons (New, Pin, Search, Files, Folder).
    let header = Rect::new(area.x, area.y, area.w, 30.0);
    let small_font = Font::ui(app.fonts.ui_small);
    let btn_h = 22.0;
    let btn_y = header.y + (header.h - btn_h) * 0.5;
    let btn_gap = 6.0;
    let mut rx = header.right() - PAD;

    let drawer_open = app.tools.fractalstyler.drawer_open;
    let search_open = app.tools.fractalstyler.search_open;
    let new_open = app.tools.fractalstyler.new_file_open;
    let current = app.tools.fractalstyler.current_file.clone();
    let pinned_cur = !current.is_empty() && app.tools.fractalstyler.is_pinned(&current);

    let folder_w = frame.measure(small_font, "Dir").ceil() + 12.0;
    rx -= folder_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, folder_w, btn_h),
        header,
        "Dir",
        false,
        ToolHit::FractalPickFolder,
    );
    rx -= btn_gap;

    let files_w = frame.measure(small_font, "List").ceil() + 12.0;
    rx -= files_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, files_w, btn_h),
        header,
        "List",
        drawer_open,
        ToolHit::FractalToggleDrawer,
    );
    rx -= btn_gap;

    let find_w = frame.measure(small_font, "Find").ceil() + 12.0;
    rx -= find_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, find_w, btn_h),
        header,
        "Find",
        search_open,
        ToolHit::FractalToggleSearch,
    );
    rx -= btn_gap;

    let pin_w = 24.0;
    rx -= pin_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, pin_w, btn_h),
        header,
        if pinned_cur { "★" } else { "☆" },
        pinned_cur,
        ToolHit::FractalTogglePin,
    );
    rx -= btn_gap;

    let new_w = 24.0;
    rx -= new_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, new_w, btn_h),
        header,
        "+",
        new_open,
        ToolHit::FractalNewFileToggle,
    );
    rx -= 8.0;

    // Left badge: current filename (click to open in main editor).
    let badge_w = (rx - (header.x + PAD)).max(36.0);
    let badge_rect = Rect::new(header.x + PAD, btn_y, badge_w, btn_h);
    let badge_text = if current.is_empty() {
        "FRACTALSTYLER".to_owned()
    } else {
        current.clone()
    };
    let shown = ellipsize(frame, &badge_text, app.fonts.ui_small, badge_w - 6.0);
    let badge_hovered = app.pointer.hover == Hover::Tool(ToolHit::FractalOpenInEditor);
    if badge_hovered && !current.is_empty() {
        frame.rect_clipped(badge_rect, 3.0, p.hover, header);
    }
    let badge_ink = if badge_hovered && !current.is_empty() {
        p.accent
    } else if current.is_empty() {
        p.text_muted
    } else {
        p.text
    };
    ui_text_small(
        frame,
        app,
        badge_rect.x + 3.0,
        badge_rect,
        &shown,
        badge_ink,
        header,
    );
    if !current.is_empty() {
        app.hits
            .tools
            .push((badge_rect.intersect(header), ToolHit::FractalOpenInEditor));
    }

    draw_divider(frame, p, area, header.bottom() - 1.0, area);
    let mut top = header.bottom();

    // No styles folder found state.
    if app.tools.fractalstyler.styles_dir.is_none() {
        let empty = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));
        let msg1 = Rect::new(empty.x + 14.0, empty.y + 18.0, empty.w - 28.0, 20.0);
        ui_text(
            frame,
            app,
            msg1.x,
            msg1,
            "No fractalstyler styles folder found",
            p.text,
            empty,
        );
        let msg2 = Rect::new(empty.x + 14.0, empty.y + 40.0, empty.w - 28.0, 18.0);
        let hint = ellipsize(
            frame,
            "Checked src/lib/styles, node_modules/@fractaldesign/fractalstyler, styles/",
            app.fonts.ui_small,
            msg2.w.max(40.0),
        );
        ui_text_small(frame, app, msg2.x, msg2, &hint, p.text_muted, empty);
        let btn = Rect::new(empty.x + 14.0, empty.y + 68.0, 136.0, 26.0);
        draw_chip_button(
            app,
            frame,
            btn,
            empty,
            "Choose styles folder…",
            true,
            ToolHit::FractalPickFolder,
        );
        return;
    }

    // 2. Pinned files strip (when any pinned files exist in this styles dir).
    let pinned: Vec<String> = app
        .tools
        .fractalstyler
        .existing_pinned()
        .into_iter()
        .map(str::to_owned)
        .collect();
    if !pinned.is_empty() {
        let strip = Rect::new(area.x, top, area.w, 26.0);
        let mut px = strip.x + PAD;
        for (idx, name) in pinned.iter().enumerate() {
            let tw = frame.measure(Font::ui(app.fonts.ui_small), name) + 12.0;
            if px + tw > strip.right() - PAD && idx > 0 {
                break;
            }
            let chip = Rect::new(px, strip.y + 3.0, tw.min(strip.right() - px - PAD), 20.0);
            draw_chip_button(
                app,
                frame,
                chip,
                strip,
                name,
                *name == current,
                ToolHit::FractalPinnedTab(idx),
            );
            px = chip.right() + 4.0;
        }
        draw_divider(frame, p, area, strip.bottom() - 1.0, area);
        top = strip.bottom();
    }

    // 3. Inline New File input bar (when toggled).
    if new_open {
        let bar = Rect::new(area.x, top, area.w, 34.0);
        let frect = Rect::new(bar.x + PAD, bar.y + 5.0, (bar.w - PAD * 2.0).max(40.0), 24.0);
        let focused = app.focus == Focus::Tool(ToolFocus::FractalstylerNewFile);
        draw_input_frame(frame, p, frect, bar, focused, false);
        let mut field = std::mem::take(&mut app.tools.fractalstyler.new_file_input);
        let caret = frame.within(bar, |frame| {
            draw_bar_field(
                app,
                frame,
                frect.inset(6.0, 2.0),
                &mut field,
                "_09_custom.sass  (Enter to create)",
                focused,
            )
        });
        app.tools.fractalstyler.new_file_input = field;
        if let Some(c) = caret {
            app.ime.cursor = Some(c);
        }
        app.hits
            .tools
            .push((frect.intersect(bar), ToolHit::FractalNewFileField));
        draw_divider(frame, p, area, bar.bottom() - 1.0, area);
        top = bar.bottom();
    }

    let below = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));

    // 4. Search overlay OR File Drawer OR Sass Code Editor.
    if search_open {
        draw_search_view(app, frame, below);
    } else if drawer_open {
        draw_file_drawer(app, frame, below);
    } else {
        draw_editor_view(app, frame, below);
    }
}

fn draw_editor_view(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    // Subtle footer strip showing directory + registry count + dirty indicator.
    let footer_h = 22.0;
    let body_rect = Rect::new(area.x, area.y, area.w, (area.h - footer_h).max(0.0));
    let footer = Rect::new(area.x, body_rect.bottom(), area.w, footer_h);

    app.tools.fractalstyler.body_rect = body_rect;
    let focused = app.focus == Focus::Tool(ToolFocus::FractalstylerBody);
    let mut body = std::mem::take(&mut app.tools.fractalstyler.body);
    let caret = draw_code_area(
        app,
        frame,
        body_rect,
        &mut body,
        "Select a .sass file from List or create one with +",
        focused,
        true,
        CodeHighlight::Sass,
    );
    app.tools.fractalstyler.body = body;
    if let Some(c) = caret {
        app.ime.cursor = Some(c);
    }
    if body_rect.w > 0.0 && body_rect.h > 0.0 {
        app.hits.tools.push((body_rect, ToolHit::FractalBodyField));
    }

    draw_divider(frame, p, area, footer.y, area);
    let dir_name = app
        .tools
        .fractalstyler
        .styles_dir
        .as_ref()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("styles");
    let reg = app.tools.fractalstyler.registry_count;
    let status = if reg > 0 {
        format!("{dir_name}/ · {} files · {reg} classes", app.tools.fractalstyler.files.len())
    } else {
        format!("{dir_name}/ · {} files", app.tools.fractalstyler.files.len())
    };
    let shown = ellipsize(frame, &status, app.fonts.ui_small, (footer.w - 30.0).max(40.0));
    ui_text_small(frame, app, footer.x + PAD, footer, &shown, p.text_dim, footer);
    if app.tools.fractalstyler.save_due.is_some() {
        let dot = Rect::new(footer.right() - PAD - 6.0, footer.y + 8.0, 6.0, 6.0);
        frame.rect_clipped(dot, 3.0, p.accent, footer);
    }
}

fn draw_search_view(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    let input_bar = Rect::new(area.x, area.y, area.w, 34.0);
    let frect = Rect::new(
        input_bar.x + PAD,
        input_bar.y + 5.0,
        (input_bar.w - PAD * 2.0).max(40.0),
        24.0,
    );
    let focused = app.focus == Focus::Tool(ToolFocus::FractalstylerSearch);
    draw_input_frame(frame, p, frect, input_bar, focused, false);
    let mut field = std::mem::take(&mut app.tools.fractalstyler.search_query);
    let caret = frame.within(input_bar, |frame| {
        draw_bar_field(
            app,
            frame,
            frect.inset(6.0, 2.0),
            &mut field,
            "Search all style files… (↑↓ Enter)",
            focused,
        )
    });
    app.tools.fractalstyler.search_query = field;
    if let Some(c) = caret {
        app.ime.cursor = Some(c);
    }
    app.hits
        .tools
        .push((frect.intersect(input_bar), ToolHit::FractalSearchField));
    draw_divider(frame, p, area, input_bar.bottom() - 1.0, area);

    let list_area = Rect::new(
        area.x,
        input_bar.bottom(),
        area.w,
        (area.bottom() - input_bar.bottom()).max(0.0),
    );
    app.tools.fractalstyler.search_rect = list_area;

    let results = app.tools.fractalstyler.search_results.clone();
    let selected = app.tools.fractalstyler.search_selected;
    let query_empty = app.tools.fractalstyler.search_query.text().trim().is_empty();
    if results.is_empty() {
        let msg = if query_empty {
            "Type to search across all .sass / .scss / .css files"
        } else {
            "No matches found"
        };
        let row = Rect::new(list_area.x + PAD, list_area.y + 12.0, list_area.w - PAD * 2.0, 18.0);
        ui_text_small(frame, app, row.x, row, msg, p.text_dim, list_area);
        return;
    }

    let row_h = 38.0;
    let content_h = results.len() as f32 * row_h + 8.0;
    app.tools.fractalstyler.search_max_scroll = (content_h - list_area.h).max(0.0);
    app.tools.fractalstyler.search_scroll = app
        .tools
        .fractalstyler
        .search_scroll
        .clamp(0.0, app.tools.fractalstyler.search_max_scroll);
    let scroll = app.tools.fractalstyler.search_scroll;

    for (idx, item) in results.iter().enumerate() {
        let y = list_area.y + 4.0 + idx as f32 * row_h - scroll;
        if y + row_h <= list_area.y {
            continue;
        }
        if y >= list_area.bottom() {
            break;
        }
        let row = Rect::new(list_area.x + 6.0, y, (list_area.w - 14.0).max(20.0), row_h - 3.0);
        let hit = ToolHit::FractalSearchItem(idx);
        let hovered = app.pointer.hover == Hover::Tool(hit);
        draw_row_highlight(frame, p, row, list_area, idx == selected, hovered);

        let top_line = Rect::new(row.x + 8.0, row.y + 2.0, row.w - 16.0, 16.0);
        let loc = format!("{}:{}", item.filename, item.line);
        let loc_shown = ellipsize(frame, &loc, app.fonts.ui_small, top_line.w.max(40.0));
        ui_text_small(frame, app, top_line.x, top_line, &loc_shown, p.accent, list_area);

        let bot_line = Rect::new(row.x + 8.0, row.y + 17.0, row.w - 16.0, 16.0);
        let preview = ellipsize(frame, &item.line_text, app.fonts.ui_small, bot_line.w.max(40.0));
        ui_text_small(frame, app, bot_line.x, bot_line, &preview, p.text_muted, list_area);

        let vis = row.intersect(list_area);
        if vis.w > 0.0 && vis.h > 0.0 {
            app.hits.tools.push((vis, hit));
        }
    }

    draw_panel_scrollbar(frame, p, list_area, scroll, content_h);
}

fn draw_file_drawer(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    app.tools.fractalstyler.drawer_rect = area;

    let cap_h = 24.0;
    let cap = Rect::new(area.x, area.y, area.w, cap_h);
    let path_str = app
        .tools
        .fractalstyler
        .styles_dir
        .as_ref()
        .map_or_else(String::new, |d| d.display().to_string());
    let shown = ellipsize(frame, &path_str, app.fonts.ui_small, (area.w - PAD * 2.0).max(40.0));
    ui_text_small(frame, app, cap.x + PAD, cap, &shown, p.text_dim, cap);
    draw_divider(frame, p, area, cap.bottom() - 1.0, area);

    let list_area = Rect::new(
        area.x,
        cap.bottom(),
        area.w,
        (area.bottom() - cap.bottom()).max(0.0),
    );
    let files = app.tools.fractalstyler.files.clone();
    let current = app.tools.fractalstyler.current_file.clone();
    if files.is_empty() {
        let msg = Rect::new(list_area.x + PAD, list_area.y + 12.0, list_area.w - PAD * 2.0, 18.0);
        ui_text_small(frame, app, msg.x, msg, "No .sass / .scss / .css files in folder", p.text_dim, list_area);
        return;
    }

    let row_h = 26.0;
    let content_h = files.len() as f32 * row_h + 8.0;
    app.tools.fractalstyler.drawer_max_scroll = (content_h - list_area.h).max(0.0);
    app.tools.fractalstyler.drawer_scroll = app
        .tools
        .fractalstyler
        .drawer_scroll
        .clamp(0.0, app.tools.fractalstyler.drawer_max_scroll);
    let scroll = app.tools.fractalstyler.drawer_scroll;

    for (idx, file) in files.iter().enumerate() {
        let y = list_area.y + 4.0 + idx as f32 * row_h - scroll;
        if y + row_h <= list_area.y {
            continue;
        }
        if y >= list_area.bottom() {
            break;
        }
        let row = Rect::new(list_area.x + 6.0, y, (list_area.w - 14.0).max(20.0), row_h - 2.0);
        let active = file.filename == current;
        let is_pinned = app.tools.fractalstyler.is_pinned(&file.filename);
        let item_hit = ToolHit::FractalDrawerItem(idx);
        let pin_hit = ToolHit::FractalDrawerPin(idx);
        let hovered = matches!(app.pointer.hover, Hover::Tool(h) if h == item_hit || h == pin_hit);
        draw_row_highlight(frame, p, row, list_area, active, hovered);

        let pin_w = 22.0;
        let pin_rect = Rect::new(row.right() - pin_w - 2.0, row.y + 2.0, pin_w, row.h - 4.0);
        if hovered || is_pinned {
            draw_action_button(
                app,
                frame,
                pin_rect,
                list_area,
                if is_pinned { "★" } else { "☆" },
                is_pinned,
                pin_hit,
            );
        }

        let name_w = (row.w - pin_w - 16.0).max(40.0);
        let shown = ellipsize(frame, &file.filename, app.fonts.ui, name_w);
        let ink = if active { p.text } else { p.text_muted };
        ui_text(frame, app, row.x + 8.0, row, &shown, ink, list_area);

        let vis = row.intersect(list_area);
        if vis.w > 0.0 && vis.h > 0.0 {
            app.hits.tools.push((vis, item_hit));
        }
    }

    draw_panel_scrollbar(frame, p, list_area, scroll, content_h);
}
