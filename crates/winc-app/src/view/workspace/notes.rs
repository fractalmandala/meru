//! Notes mode list, drawn like the file tree: indent guides, a chevron per
//! group and folder, a folder icon or the file-kind icon, then the name.

use std::f32::consts::FRAC_PI_2;

use cpui_render::{Frame, Rect};

use crate::app::workspace::notes::{NotesRow, row_rect};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::{TREE_INDENT, TREE_ROW};

use super::super::{center, draw_bar_field, draw_file_icon, icon_center_y, ui_text, ui_text_small};

pub(in crate::view) fn draw_notes(app: &mut App, frame: &mut Frame<'_>) {
    app.ensure_notes();
    let p = &*app.palette;
    let sidebar = app.layout.sidebar;
    let header = app.layout.sidebar_header;
    let list = Rect::new(
        sidebar.x,
        header.bottom(),
        sidebar.w,
        (sidebar.bottom() - header.bottom()).max(0.0),
    );
    frame.surface_clipped(list, 0.0, p.sidebar_bg, sidebar);

    // Filter field at the top of the list, with the sort toggle at its right.
    let field_h = 26.0;
    let full_rect = app.notes_filter_rect();
    let sort_w = 58.0;
    let field_rect = Rect::new(full_rect.x, full_rect.y, (full_rect.w - sort_w - 8.0).max(40.0), field_h);
    let sort_rect = Rect::new(field_rect.right() + 8.0, full_rect.y, sort_w, field_h);
    let (mx, my) = app.mouse();
    let sort_hot = sort_rect.contains(mx, my);
    frame.rect_clipped(sort_rect, 4.0, if sort_hot { p.hover } else { p.border }, list);
    frame.surface_clipped(sort_rect.inset(1.0, 1.0), 3.0, p.group_bg, list);
    let sort_label = app.notes_sort().label();
    let label_w = frame.measure(cpui_render::Font::ui(app.fonts.ui_small), sort_label);
    ui_text_small(
        frame,
        app,
        sort_rect.x + (sort_rect.w - label_w) / 2.0,
        sort_rect,
        sort_label,
        p.text,
        list,
    );
    app.hits.notes_sort = Some(sort_rect);
    let focused = app.focus == Focus::NotesFilter;
    {
        let border = if focused { p.accent } else { p.border };
        frame.rect_clipped(field_rect, 4.0, border, list);
        frame.surface_clipped(field_rect.inset(1.0, 1.0), 3.0, p.group_bg, list);
    }
    let mut field = std::mem::take(&mut app.notes.filter);
    let caret = frame.within(list, |frame| {
        draw_bar_field(app, frame, field_rect.inset(6.0, 2.0), &mut field, "Filter notes", focused)
    });
    app.notes.filter = field;
    if let Some(c) = caret {
        app.ime.cursor = Some(c);
    }

    let rows_top = list.y + field_h + 12.0;
    let rows_area = Rect::new(list.x, rows_top, list.w, (list.bottom() - rows_top).max(0.0));
    let row_h = TREE_ROW;
    let content_h = app.notes.rows.len() as f32 * row_h;
    app.notes.max_scroll = (content_h - rows_area.h).max(0.0);
    app.notes.scroll = app.notes.scroll.clamp(0.0, app.notes.max_scroll);
    let scroll = app.notes.scroll;
    app.hits.notes.clear();

    if app.notes.rows.is_empty() && app.notes.scanning() {
        ui_text(
            frame,
            app,
            rows_area.x + 12.0,
            Rect::new(rows_area.x, rows_area.y + 6.0, rows_area.w, 18.0),
            "Loading notes…",
            p.text_dim,
            rows_area,
        );
    }

    let active_path = app.editor.active().and_then(|d| d.path.clone());
    let rows: Vec<NotesRow> = app.notes.rows.clone();
    for (i, row) in rows.iter().enumerate() {
        let rect = row_rect(rows_area, i, scroll, row_h);
        if rect.bottom() < rows_area.y || rect.y > rows_area.bottom() {
            continue;
        }
        let hit = rect.intersect(rows_area);
        let hovered = app.pointer.hover == Hover::NotesRow(i);
        let is_file = matches!(row, NotesRow::File { .. });
        let current = is_file
            && active_path.as_ref().is_some_and(|path| match row {
                NotesRow::File { path: p, .. } => p == path,
                _ => false,
            });
        if current {
            frame.rect_clipped(hit, 0.0, p.current_file, rows_area);
        } else if hovered {
            frame.rect_clipped(hit, 0.0, p.hover, rows_area);
        }

        let depth = match row {
            NotesRow::Group(_) => 0usize,
            NotesRow::Folder { depth, .. } | NotesRow::File { depth, .. } => *depth as usize,
        };
        let indent = rect.x + 14.0;
        if app.config.tree_show_indent_guides != Some(false) {
            for level in 0..depth {
                let x = (indent + level as f32 * TREE_INDENT + 4.0).round();
                frame.rect_clipped(
                    Rect::new(x, rect.y, 1.0, rect.h),
                    0.0,
                    p.indent_guide,
                    rows_area,
                );
            }
        }
        let cy = icon_center_y(app, rect, app.fonts.ui);
        let mut x = indent + depth as f32 * TREE_INDENT;
        let folder_like = !is_file;
        if folder_like {
            let open = row_open(app, row);
            let angle = if open { FRAC_PI_2 } else { 0.0 };
            icons::chevron_turned(frame, (x + 4.0, cy), 6.0, angle, p.text_dim, rows_area);
        }
        x += 14.0;

        let label_x = rect.x + 48.0 + depth as f32 * TREE_INDENT;
        match row {
            NotesRow::Group(name) => {
                let top = (cy - 6.0).round();
                let open = row_open(app, row);
                icons::folder(frame, (x, top), open, p.folder, rows_area);
                ui_text(frame, app, label_x, rect, name, p.text_muted, rows_area);
            }
            NotesRow::Folder { title, .. } => {
                let top = (cy - 6.0).round();
                let open = row_open(app, row);
                icons::folder(frame, (x, top), open, p.folder, rows_area);
                ui_text(frame, app, label_x, rect, title, p.text, rows_area);
            }
            NotesRow::File { name, .. } => {
                draw_file_icon(frame, p, (x + 1.5, cy), name, rows_area);
                ui_text(frame, app, label_x, rect, name, p.text, rows_area);
            }
        }
        if hit.w > 0.0 && hit.h > 0.0 {
            app.hits.notes.push((hit, i));
        }
    }
    let _ = center(rows_area);
}

fn collapse_key(row: &NotesRow) -> String {
    match row {
        NotesRow::Group(label) => format!("G:{label}"),
        NotesRow::Folder { path, .. } => format!("F:{}", path.display()),
        NotesRow::File { .. } => String::new(),
    }
}


/// Whether a group or folder row is open: groups live in `collapsed`, folders
/// in `expanded` — the same default as the file tree (root open, subfolders shut).
fn row_open(app: &App, row: &NotesRow) -> bool {
    match row {
        NotesRow::Group(_) => !app.notes.collapsed.contains(&collapse_key(row)),
        NotesRow::Folder { .. } => app.notes.expanded.contains(&collapse_key(row)),
        NotesRow::File { .. } => false,
    }
}
