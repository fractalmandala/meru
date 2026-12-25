//! Native `cpui_render` views for the built-in right-side panel tools:
//! OKLCH Lab, Hungnotes, and Fractalstyler.

mod browser;
mod chat;
mod fractalstyler;
mod hungnotes;
mod livethemer;
mod oklch_lab;
mod problems;

use cpui_render::{Color, Font, Frame, Rect};
use unicode_segmentation::UnicodeSegmentation;

use super::{baseline_in, draw_button, ellipsize, grapheme_widths, scrollbar_thumb, ui_text_small};
use crate::app::tools::{ToolHit, ToolKind};
use crate::app::{App, Hover};
use crate::field::{FieldView, TextField};
use crate::theme::{Palette, RADIUS_ROW};

/// Draw whichever built-in right-panel tools are currently visible.
pub(in crate::view) fn draw_tools(app: &mut App, frame: &mut Frame<'_>) {
    app.hits.tools.clear();
    for kind in ToolKind::ALL {
        let Some(area) = app.tool_content_rect(kind) else {
            continue;
        };
        let dock = app.aux_tab_dock(kind.aux_tab());
        let fade = app
            .terminal
            .dock(dock)
            .theme_fade
            .map_or(1.0, |(_, _, clock)| clock.progress());
        frame.with_opacity(fade, |frame| match kind {
            ToolKind::OklchLab => oklch_lab::draw_oklch_lab(app, frame, area),
            ToolKind::Hungnotes => hungnotes::draw_hungnotes(app, frame, area),
            ToolKind::Fractalstyler => fractalstyler::draw_fractalstyler(app, frame, area),
            ToolKind::Problems => problems::draw_problems(app, frame, area),
            ToolKind::Chat => chat::draw_chat(app, frame, area),
            ToolKind::LiveThemer => livethemer::draw_livethemer(app, frame, area),
            ToolKind::Browser => browser::draw_browser(app, frame, area),
        });
    }
}

/// Draw a subtle 1px horizontal divider inside a tool panel.
pub(super) fn draw_divider(frame: &mut Frame<'_>, p: &Palette, area: Rect, y: f32, clip: Rect) {
    frame.rect_clipped(Rect::new(area.x, y, area.w, 1.0), 0.0, p.border, clip);
}

/// Draw a compact pill/chip toggle button and register its hit rect.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_chip_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    label: &str,
    active: bool,
    hit: ToolHit,
) {
    let p = &*app.palette;
    let hovered = app.pointer.hover == Hover::Tool(hit);
    let fill = if active {
        p.accent.alpha(if hovered { 0.28 } else { 0.20 })
    } else if hovered {
        p.hover
    } else {
        p.group_bg
    };
    let ink = if active {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    frame.rect_clipped(rect, 3.0, fill, clip);
    // A full rim. Top and bottom lines alone look like the sides were clipped off.
    let border = if active {
        p.accent.alpha(0.55)
    } else {
        p.border
    };
    let edge = clip.inset(-1.0, -1.0);
    frame.rect_clipped(Rect::new(rect.x, rect.y, rect.w, 1.0), 0.0, border, edge);
    frame.rect_clipped(
        Rect::new(rect.x, rect.bottom() - 1.0, rect.w, 1.0),
        0.0,
        border,
        edge,
    );
    frame.rect_clipped(Rect::new(rect.x, rect.y, 1.0, rect.h), 0.0, border, edge);
    frame.rect_clipped(
        Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.h),
        0.0,
        border,
        edge,
    );
    let tw = frame.measure(Font::ui(app.fonts.ui_small), label);
    let tx = rect.x + ((rect.w - tw) * 0.5).max(4.0);
    ui_text_small(frame, app, tx, rect, label, ink, clip.intersect(rect));
    let visible = rect.intersect(clip);
    if visible.w > 0.0 && visible.h > 0.0 {
        app.hits.tools.push((visible, hit));
    }
}

/// Draw a small text-icon action button in a tool header or row.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_action_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    label: &str,
    active: bool,
    hit: ToolHit,
) {
    let p = &*app.palette;
    let hovered = app.pointer.hover == Hover::Tool(hit);
    draw_button(frame, p, rect, clip, hovered, active);
    let ink = if active {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    let tw = frame.measure(Font::ui(app.fonts.ui_small), label);
    let tx = rect.x + ((rect.w - tw) * 0.5).max(2.0);
    ui_text_small(frame, app, tx, rect, label, ink, clip.intersect(rect));
    let visible = rect.intersect(clip);
    if visible.w > 0.0 && visible.h > 0.0 {
        app.hits.tools.push((visible, hit));
    }
}

/// Draw a bordered single-line input box background.
pub(super) fn draw_input_frame(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
    focused: bool,
    invalid: bool,
) {
    let border = if invalid {
        p.error
    } else if focused {
        p.accent
    } else {
        p.border
    };
    frame.rect_clipped(rect, 3.0, border, clip);
    frame.surface_clipped(rect.inset(1.0, 1.0), 2.0, p.group_bg, clip);
}

/// Draw a subtle checkerboard pattern inside `rect` (used behind translucent color swatches/sliders).
pub(super) fn draw_checkerboard(frame: &mut Frame<'_>, rect: Rect, clip: Rect, cell: f32) {
    let dark = Color::hex(0x73737a).alpha(0.32);
    let light = Color::hex(0xd1d1d9).alpha(0.28);
    let cols = (rect.w / cell).ceil() as usize;
    let rows = (rect.h / cell).ceil() as usize;
    for r in 0..rows {
        let y = rect.y + r as f32 * cell;
        let h = cell.min(rect.bottom() - y);
        if h <= 0.0 {
            break;
        }
        for c in 0..cols {
            let x = rect.x + c as f32 * cell;
            let w = cell.min(rect.right() - x);
            if w <= 0.0 {
                break;
            }
            let col = if (r + c) % 2 == 0 { light } else { dark };
            frame.rect_clipped(Rect::new(x, y, w, h), 0.0, col, clip.intersect(rect));
        }
    }
}

/// Syntax highlighting mode for the embedded multiline tool editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CodeHighlight {
    /// Markdown (Hungnotes).
    Markdown,
    /// Sass / SCSS / CSS (Fractalstyler).
    Sass,
    /// Plain text (Agent chat composer).
    Plain,
}

/// Draw a scrollable, line-wrapped, syntax-tinted multiline [`TextField`] with optional line numbers,
/// populating `field.view` so native click/drag/caret/arrow-key navigation works seamlessly.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_code_area(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
    line_numbers: bool,
    highlight: CodeHighlight,
) -> Option<Rect> {
    let p = &*app.palette;
    let font_size = (app.fonts.code - 1.0).max(11.0);
    let font = Font::mono(font_size);
    let line_h = (font_size * 1.55).round().max(18.0);
    let ascent = app.metrics.mono.ascent * (font_size / app.fonts.code.max(1.0));
    let descent = app.metrics.mono.descent * (font_size / app.fonts.code.max(1.0));

    let gutter_w = if line_numbers { 34.0 } else { 0.0 };
    let text_area = Rect::new(
        area.x + gutter_w + 6.0,
        area.y + 4.0,
        (area.w - gutter_w - 14.0).max(20.0),
        (area.h - 8.0).max(line_h),
    );

    let preedit = if focused {
        app.ime.field_preedit.as_str()
    } else {
        ""
    };
    let caret = field.caret().min(field.text().len());
    let pl = preedit.len();
    // Expand tabs to two spaces for display while preserving exact byte offsets per grapheme.
    let raw_text = field.text();
    let display = if pl > 0 {
        format!("{}{preedit}{}", &raw_text[..caret], &raw_text[caret..])
    } else {
        raw_text.to_owned()
    };
    let to_field = |pos: usize| if pos <= caret { pos } else { pos - pl };
    let in_preedit = |pos: usize| pos > caret && pos <= caret + pl;

    let tab_w = frame.measure(font, "  ");
    let widths = grapheme_widths(frame, font, &display);

    let mut stops = std::mem::take(&mut field.view.stops);
    let mut rows = std::mem::take(&mut field.view.rows);
    let mut ends = std::mem::take(&mut field.view.ends);
    stops.clear();
    rows.clear();
    ends.clear();

    // Track logical line index (1-based) per visual row so line numbers stay accurate across wraps.
    let mut row_starts: Vec<usize> = vec![0];
    let mut row_logical_line: Vec<Option<usize>> = vec![Some(1)];
    let mut logical_line = 1usize;

    struct Bnd {
        pos: usize,
        x: f32,
        row: u32,
    }
    let mut all = vec![Bnd {
        pos: 0,
        x: 0.0,
        row: 0,
    }];
    let (mut x, mut row) = (0.0f32, 0u32);

    for ((start, grapheme), &measured_w) in display.grapheme_indices(true).zip(&widths) {
        let end = start + grapheme.len();
        if grapheme == "\n" {
            row += 1;
            x = 0.0;
            logical_line += 1;
            row_starts.push(end);
            row_logical_line.push(Some(logical_line));
            all.push(Bnd { pos: end, x, row });
            continue;
        }
        let w = if grapheme == "\t" { tab_w } else { measured_w };
        if x > 0.0 && x + w > text_area.w {
            if !in_preedit(start) {
                ends.push((row, to_field(start), x));
            }
            row += 1;
            x = 0.0;
            row_starts.push(start);
            row_logical_line.push(None);
            if let Some(last) = all.last_mut() {
                last.x = 0.0;
                last.row = row;
            }
        }
        x += w;
        all.push(Bnd { pos: end, x, row });
    }

    let place = |pos: usize| -> (u32, f32) {
        all.iter()
            .find(|b| b.pos >= pos)
            .or(all.last())
            .map_or((0, 0.0), |b| (b.row, b.x))
    };
    let (mut pre_start, mut pre_end) = (place(caret), place(caret + pl));
    if pl == 0
        && field.caret_upstream()
        && let Some(&(r, _, ex)) = ends.iter().find(|&&(_, pos, _)| pos == caret)
    {
        pre_start = (r, ex);
        pre_end = (r, ex);
    }
    let caret_at = if pl == 0 {
        Some(pre_end)
    } else {
        app.preedit_cursor(preedit).map(|at| place(caret + at))
    };

    for b in all.iter().filter(|b| !in_preedit(b.pos)) {
        stops.push((to_field(b.pos), b.x));
        rows.push(b.row);
    }

    let total_rows = row_starts.len() as u32;
    let visible = (text_area.h / line_h).floor().max(1.0) as u32;
    let follow = (field.caret(), display.len());
    let mut scroll = field.view.scroll;
    if field.view.follow != Some(follow) {
        let caret_top = pre_end.0 as f32 * line_h;
        if caret_top < scroll {
            scroll = caret_top;
        } else if caret_top + line_h > scroll + text_area.h {
            scroll = (caret_top + line_h - text_area.h).max(0.0);
        }
    }
    let content_h = total_rows as f32 * line_h;
    let max_scroll = (content_h - text_area.h).max(0.0);
    scroll = scroll.clamp(0.0, max_scroll);
    let top = text_area.y - scroll;

    field.view = FieldView {
        area: text_area,
        origin: text_area.x,
        scroll,
        stops,
        rows,
        ends,
        top,
        line_height: line_h,
        measured: None,
        follow: Some(follow),
        wheeled: None,
    };

    if line_numbers {
        let gutter = Rect::new(area.x, area.y, gutter_w, area.h);
        frame.rect_clipped(
            Rect::new(gutter.right() - 1.0, area.y, 1.0, area.h),
            0.0,
            p.border.alpha(0.5),
            area,
        );
    }

    let band = |r: u32| Rect::new(text_area.x, top + r as f32 * line_h, text_area.w, line_h);
    let (sel_from, sel_to) = field.selection();

    // Subtle 10% overlay on the active line when focused without an active selection,
    // so selection colors remain crisp and unaffected.
    if focused && sel_from == sel_to {
        let cur = band(pre_end.0);
        if cur.bottom() > area.y && cur.y < area.bottom() {
            let line_tint = Color::hex(if p.dark { 0xffffff } else { 0x000000 }).alpha(0.10);
            frame.rect_clipped(
                Rect::new(area.x + gutter_w, cur.y, area.w - gutter_w, line_h),
                0.0,
                line_tint,
                area,
            );
        }
    }

    if display.is_empty() {
        let row0 = band(0);
        let bl = baseline_in(row0, ascent, descent);
        frame.text(font, (text_area.x, bl), placeholder, p.text_dim, text_area);
        if focused && app.blink.visible {
            frame.rect_clipped(
                Rect::new(text_area.x, row0.y + 2.0, 1.5, line_h - 4.0),
                0.0,
                p.caret,
                area,
            );
        }
        return focused.then(|| Rect::new(text_area.x, row0.y + 2.0, 2.0, line_h - 4.0));
    }

    // Draw selection ranges across visible rows.
    if sel_from != sel_to {
        let sel_color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        let mut start = 0;
        let last_row = total_rows.saturating_sub(1);
        for r in 0..=last_row {
            let end = start + field.view.rows[start..].partition_point(|&rr| rr <= r);
            let in_row = &field.view.stops[start..end];
            start = end;
            let (Some(first), Some(last)) = (in_row.first(), in_row.last()) else {
                continue;
            };
            let (a, b) = (sel_from.max(first.0), sel_to.min(last.0));
            let crosses_end = sel_from <= last.0 && sel_to > last.0;
            if a >= b && !crosses_end {
                continue;
            }
            let x_at = |pos: usize| in_row.iter().find(|s| s.0 >= pos).map_or(last.1, |s| s.1);
            let tail = if sel_to > last.0 { 6.0 } else { 0.0 };
            let x0 = text_area.x + x_at(a);
            let x1 = text_area.x + x_at(b) + tail;
            let r_rect = band(r);
            if r_rect.bottom() > area.y && r_rect.y < area.bottom() {
                frame.rect_clipped(
                    Rect::new(x0, r_rect.y + 1.0, (x1 - x0).max(2.0), line_h - 2.0),
                    2.0,
                    sel_color,
                    text_area,
                );
            }
        }
    }

    // Draw visible rows with syntax coloring and line numbers.
    for (r, &start) in row_starts.iter().enumerate() {
        let line_rect = band(r as u32);
        if line_rect.bottom() <= area.y {
            continue;
        }
        if line_rect.y >= area.bottom() {
            break;
        }
        let bl = baseline_in(line_rect, ascent, descent);
        if line_numbers
            && let Some(ln) = row_logical_line[r]
        {
            let num_str = ln.to_string();
            let nw = frame.measure(Font::mono(font_size - 1.0), &num_str);
            let active_ln = r as u32 == pre_end.0 && focused;
            let lc = if active_ln { p.text_muted } else { p.text_dim };
            frame.text(
                Font::mono(font_size - 1.0),
                (area.x + gutter_w - nw - 6.0, bl),
                &num_str,
                lc,
                area,
            );
        }
        let end = row_starts.get(r + 1).copied().unwrap_or(display.len());
        let raw_seg = display[start..end].trim_end_matches('\n');
        draw_highlighted_segment(
            frame,
            font,
            p,
            raw_seg,
            text_area.x,
            bl,
            tab_w,
            text_area,
            highlight,
        );
    }

    // Preedit underline.
    if pl > 0 {
        for r in pre_start.0..=pre_end.0 {
            let x0 = if r == pre_start.0 { pre_start.1 } else { 0.0 };
            let x1 = if r == pre_end.0 {
                pre_end.1
            } else {
                text_area.w
            };
            let lrect = band(r);
            frame.rect_clipped(
                Rect::new(text_area.x + x0, lrect.bottom() - 2.0, x1 - x0, 1.0),
                0.0,
                p.accent,
                text_area,
            );
        }
    }

    // Caret.
    if let Some((r, cx)) = caret_at.filter(|_| focused && app.blink.visible && sel_from == sel_to) {
        let lrect = band(r);
        if lrect.bottom() > area.y && lrect.y < area.bottom() {
            frame.rect_clipped(
                Rect::new(text_area.x + cx - 0.75, lrect.y + 2.0, 1.5, line_h - 4.0),
                0.0,
                p.caret,
                area,
            );
        }
    }

    // Thin vertical scrollbar when content exceeds viewport.
    if max_scroll > 0.0 {
        let track = Rect::new(area.right() - 5.0, area.y + 4.0, 3.0, area.h - 8.0);
        if let Some(thumb) = scrollbar_thumb(track, scroll, content_h) {
            frame.rect_clipped(thumb, 1.5, p.text_dim.alpha(0.35), area);
        }
    }

    let _ = visible;
    let (cr, cx) = caret_at.unwrap_or(pre_end);
    focused.then(|| Rect::new(text_area.x + cx, band(cr).y + 2.0, 2.0, line_h - 4.0))
}

#[allow(clippy::too_many_arguments)]
fn draw_highlighted_segment(
    frame: &mut Frame<'_>,
    font: Font,
    p: &Palette,
    segment: &str,
    start_x: f32,
    baseline: f32,
    tab_w: f32,
    clip: Rect,
    mode: CodeHighlight,
) {
    // Handle leading tabs explicitly so indentation aligns with `tab_w` and shows subtle tab guides.
    let mut x = start_x;
    let mut rest = segment;
    while let Some(after) = rest.strip_prefix('\t') {
        // Subtle vertical indent guide for tabs in Sass/Markdown.
        frame.rect_clipped(
            Rect::new(x + 1.0, baseline - 10.0, 1.0, 13.0),
            0.0,
            p.border.alpha(0.45),
            clip,
        );
        x += tab_w;
        rest = after;
    }

    let expanded = if rest.contains('\t') {
        rest.replace('\t', "  ")
    } else {
        rest.to_owned()
    };
    let trimmed = expanded.trim_start();
    let color = match mode {
        CodeHighlight::Plain => p.text,
        CodeHighlight::Markdown => {
            if trimmed.starts_with('#') {
                p.accent
            } else if trimmed.starts_with('>') || trimmed.starts_with("---") {
                p.text_muted
            } else {
                p.text
            }
        }
        CodeHighlight::Sass => {
            if trimmed.starts_with("//") || trimmed.starts_with("/*") {
                p.text_dim
            } else if trimmed.starts_with('@') {
                p.accent
            } else if trimmed.starts_with('$') || trimmed.starts_with("--") {
                p.git_added
            } else if trimmed.starts_with('.')
                || trimmed.starts_with('#')
                || trimmed.starts_with('&')
                || trimmed.starts_with(':')
            {
                p.warning
            } else {
                // Split `property: value` for clean Sass readability.
                if let Some((prop, val)) = expanded.split_once(':') {
                    let prop_with_colon = format!("{prop}:");
                    frame.text(font, (x, baseline), &prop_with_colon, p.text_muted, clip);
                    let pw = frame.measure(font, &prop_with_colon);
                    frame.text(font, (x + pw, baseline), val, p.text, clip);
                    return;
                }
                p.text
            }
        }
    };
    frame.text(font, (x, baseline), &expanded, color, clip);
}

/// Draw a standard tool panel header bar with left label and right-aligned action buttons.
pub(super) fn draw_panel_subheader(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    right_reserved: f32,
) -> Rect {
    let p = &*app.palette;
    let bar = Rect::new(area.x, area.y, area.w, 30.0);
    let max_w = (bar.w - right_reserved - 20.0).max(40.0);
    let shown = ellipsize(frame, title, app.fonts.ui_small, max_w);
    ui_text_small(frame, app, bar.x + 12.0, bar, &shown, p.text_muted, bar);
    draw_divider(frame, p, area, bar.bottom() - 1.0, area);
    bar
}

/// Draw a thin scrollbar at the right edge of `viewport`.
pub(super) fn draw_panel_scrollbar(
    frame: &mut Frame<'_>,
    p: &Palette,
    viewport: Rect,
    scroll: f32,
    content_h: f32,
) {
    if content_h <= viewport.h + 1.0 {
        return;
    }
    let track = Rect::new(
        viewport.right() - 5.0,
        viewport.y + 4.0,
        3.0,
        (viewport.h - 8.0).max(8.0),
    );
    if let Some(thumb) = scrollbar_thumb(track, scroll, content_h) {
        frame.rect_clipped(thumb, 1.5, p.text_dim.alpha(0.38), viewport);
    }
}

/// Highlight a row inside a tool drawer or search results list.
pub(super) fn draw_row_highlight(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
    active: bool,
    hovered: bool,
) {
    if active {
        frame.rect_clipped(rect, RADIUS_ROW, p.selected, clip);
    } else if hovered {
        frame.rect_clipped(rect, RADIUS_ROW, p.hover, clip);
    }
}
