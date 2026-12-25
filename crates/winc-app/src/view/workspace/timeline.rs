//! File timeline under the outline: an arrow, the title Timeline, and the commit rows.
//!
//! The header matches the outline header (separator, arrow that turns as the section opens,
//! small muted title). Each row is the subject, a short author, and a relative time.

use std::f32::consts::FRAC_PI_2;
use std::time::{SystemTime, UNIX_EPOCH};

use cpui_render::Font;

use super::*;
use crate::app::git::log::display_local;
use crate::app::{OUTLINE_GAP, OUTLINE_TOP, TimelineTarget};
use crate::theme::{RADIUS_ROW, TREE_ROW};

/// Arrow center, same column as the outline header.
const ARROW: f32 = 10.0;
/// Title start, to the right of the arrow.
const TITLE: f32 = ARROW + 10.0;
/// Left inset of a row's text.
const LABEL: f32 = 16.0;

/// Draw the timeline under the outline. Does nothing when the section is not placed.
pub(in crate::view) fn draw_timeline(app: &mut App, frame: &mut Frame<'_>) {
    let section = app.layout.timeline;
    if section.h <= 0.0 || section.w <= 0.0 {
        return;
    }
    app.sync_timeline();
    let mut hits = Vec::new();
    let p = &*app.palette;
    let clip = app.layout.sidebar.intersect(section);
    frame.surface_clipped(section, 0.0, p.sidebar_bg, clip);
    let line = Rect::new(section.x, section.y, section.w, 1.0);
    frame.rect_clipped(line, 0.0, p.separator, clip);
    draw_header(app, frame, clip, &mut hits);
    let list = app.timeline_list();
    if list.h > 0.0 {
        if app.panels.timeline.rows.is_empty() {
            let title = app.timeline_empty_message();
            draw_empty_state(app, frame, (list, list), title, None);
        } else {
            draw_rows(app, frame, list, clip, &mut hits);
        }
    }
    app.hits.timeline = hits;
}

fn draw_header(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    hits: &mut Vec<(Rect, TimelineTarget)>,
) {
    let p = &*app.palette;
    let header = app.timeline_header();
    let band = Rect::new(
        header.x + 8.0,
        header.y + OUTLINE_TOP,
        (header.w - 16.0).max(0.0),
        (header.h - OUTLINE_TOP - OUTLINE_GAP).max(0.0),
    );
    let hovered = app.pointer.hover == Hover::Timeline(TimelineTarget::Header);
    if hovered {
        let shade = Rect::new(band.x, band.y + 1.0, band.w, band.h - 2.0);
        frame.rect_clipped(shade, RADIUS_ROW, p.hover, clip);
    }
    let cy = band.y + band.h / 2.0;
    let open = f32::from(u8::from(app.panels.timeline.open));
    let share = app.panels.timeline.motion.map_or(open, |(_, clock)| {
        let progress = clock.progress();
        if app.panels.timeline.open {
            progress
        } else {
            1.0 - progress
        }
    });
    icons::chevron_turned(
        frame,
        (band.x + ARROW, cy),
        6.0,
        share * FRAC_PI_2,
        p.text_dim,
        clip,
    );
    label(
        frame,
        app,
        app.fonts.ui_small,
        (band.x + TITLE, band),
        "Timeline",
        p.text_muted,
        clip,
    );
    hits.push((band, TimelineTarget::Header));
}

fn draw_rows(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    clip: Rect,
    hits: &mut Vec<(Rect, TimelineTarget)>,
) {
    let p = &*app.palette;
    let rows = app.panels.timeline.rows.len();
    let content = rows as f32 * TREE_ROW;
    let scroll = app
        .panels
        .timeline
        .scroll
        .clamp(0.0, (content - list.h).max(0.0));
    app.panels.timeline.scroll = scroll;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let first = (scroll / TREE_ROW).floor().max(0.0) as usize;
    let shown = (list.h / TREE_ROW).ceil() as usize + 1;
    let row_clip = list.intersect(clip);
    for i in first..(first + shown).min(rows) {
        let row = Rect::new(
            list.x,
            list.y + i as f32 * TREE_ROW - scroll,
            list.w,
            TREE_ROW,
        );
        if row.bottom() <= row_clip.y || row.y >= row_clip.bottom() {
            continue;
        }
        let commit = &app.panels.timeline.rows[i];
        let hovered = app.pointer.hover == Hover::Timeline(TimelineTarget::Row(i));
        let pill = Rect::new(
            row.x + 8.0,
            row.y + 1.0,
            (row.w - 16.0).max(0.0),
            row.h - 2.0,
        );
        if hovered {
            frame.rect_clipped(pill, RADIUS_ROW, p.hover, row_clip);
        }
        let time = display_local(&commit.local, commit.time, now);
        let size = app.fonts.ui_small;
        let time_w = frame.measure(Font::ui(size), &time);
        let author_w = frame.measure(Font::ui(size), &commit.author);
        let right = row.right() - 12.0;
        let time_x = right - time_w;
        label(frame, app, size, (time_x, row), &time, p.text_dim, row_clip);
        let author_x = time_x - 8.0 - author_w;
        label(
            frame,
            app,
            size,
            (author_x, row),
            &commit.author,
            p.text_muted,
            row_clip,
        );
        let text_right = author_x - 8.0;
        let room = (text_right - (row.x + LABEL)).max(0.0);
        let subject = ellipsize(frame, &commit.subject, app.fonts.ui, room);
        ui_text(
            frame,
            app,
            row.x + LABEL,
            row,
            &subject,
            p.text,
            row_clip,
        );
        let band = pill.intersect(row_clip);
        hits.push((band, TimelineTarget::Row(i)));
    }
}
