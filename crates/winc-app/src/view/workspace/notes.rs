//! Notes mode list: groups, applicable folders, and markdown files.

use cpui_render::{Frame, Rect};

use crate::app::workspace::notes::{NotesRow, row_rect};
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::TREE_ROW;

use super::super::{center, ui_text_small};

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

    let add = Rect::new(header.x + 8.0, header.y + 4.0, 22.0, 22.0);
    let add_hot = app.pointer.hover == Hover::NotesAdd;
    if add_hot {
        frame.rect_clipped(add, 4.0, p.hover, header);
    }
    icons::plus(frame, center(add), 12.0, p.text, header);
    app.hits.notes_add = Some(add);

    let row_h = TREE_ROW;
    let content_h = app.notes.rows.len() as f32 * row_h;
    app.notes.max_scroll = (content_h - list.h).max(0.0);
    app.notes.scroll = app.notes.scroll.clamp(0.0, app.notes.max_scroll);
    let scroll = app.notes.scroll;
    app.hits.notes.clear();

    for (i, row) in app.notes.rows.iter().enumerate() {
        let rect = row_rect(list, i, scroll, row_h);
        if rect.bottom() < list.y || rect.y > list.bottom() {
            continue;
        }
        let hit = rect.intersect(list);
        let hovered = app.pointer.hover == Hover::NotesRow(i);
        if hovered && !matches!(row, NotesRow::Group(_)) {
            frame.rect_clipped(hit, 0.0, p.hover, list);
        }
        let depth = match row {
            NotesRow::Group(_) => 0u8,
            NotesRow::Folder { depth, .. } | NotesRow::File { depth, .. } => *depth,
        };
        let x = list.x + 12.0 + f32::from(depth) * 14.0;
        let (label, color) = match row {
            NotesRow::Group(name) => (*name, p.text_muted),
            NotesRow::Folder { title, .. } => (title.as_str(), p.text),
            NotesRow::File { name, .. } => (name.as_str(), p.text),
        };
        ui_text_small(frame, app, x, rect, label, color, list);
        if hit.w > 0.0 && hit.h > 0.0 {
            app.hits.notes.push((hit, i));
        }
    }
}
