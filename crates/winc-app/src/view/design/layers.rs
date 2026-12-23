//! Native `cpui_render` view for the Design mode left Layers rail.

use cpui_render::{Font, Frame, Rect};

use super::{draw_thin_scrollbar, draw_wrapped_centered_note};
use crate::app::design::DesignHit;
use crate::app::{App, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::{ellipsize, mono_label, ui_text_small};

const HEADER_H: f32 = 28.0;
const ROW_H: f32 = 24.0;
const BODY_PAD_Y: f32 = 4.0;

/// Draws the left-hand Layers tree rail inside `rail`.
pub(super) fn draw_layers_rail(app: &mut App, frame: &mut Frame<'_>, rail: Rect) {
    if rail.w <= 0.0 || rail.h <= 0.0 {
        return;
    }

    let p = &*app.palette;
    frame.rect_clipped(rail, 0.0, p.sidebar_bg, rail);
    frame.rect_clipped(
        Rect::new(rail.right() - 1.0, rail.y, 1.0, rail.h),
        0.0,
        p.border,
        rail,
    );

    let inner_w = (rail.w - 1.0).max(0.0);
    let header_h = HEADER_H.min(rail.h);
    let header = Rect::new(rail.x, rail.y, inner_w, header_h);
    frame.rect_clipped(
        Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0),
        0.0,
        p.border,
        header,
    );

    let collapse_size = 20.0;
    let collapse_rect = Rect::new(
        (rail.right() - 8.0 - collapse_size).max(header.x + 4.0),
        header.y + (header.h - collapse_size) * 0.5,
        collapse_size,
        collapse_size,
    );
    let collapse_visible = collapse_rect.intersect(header);
    if collapse_visible.w > 0.0 && collapse_visible.h > 0.0 {
        let (mx, my) = app.mouse();
        let hovered = app.pointer.hover == Hover::Design(DesignHit::ToggleLayers)
            && collapse_rect.contains(mx, my);
        if hovered {
            frame.rect_clipped(collapse_rect, RADIUS_ROW, p.hover, header);
        }
        let icon_color = if hovered { p.text } else { p.text_muted };
        crate::icons::collapse(
            frame,
            (
                collapse_rect.x + collapse_rect.w * 0.5,
                collapse_rect.y + collapse_rect.h * 0.5,
            ),
            crate::icons::Direction::Left,
            icon_color,
            header,
        );
        app.hits
            .design
            .push((collapse_visible, DesignHit::ToggleLayers));
    }

    let count_text = app.design.layers.len().to_string();
    let small_font = Font::ui(app.fonts.ui_small);
    let badge_w = (frame.measure(small_font, &count_text).ceil() + 12.0).max(20.0);
    let badge_h = 16.0;
    let badge_x = collapse_rect.x - 6.0 - badge_w;
    let title_right = if badge_x >= header.x + 8.0 {
        let badge = Rect::new(
            badge_x,
            header.y + (header.h - badge_h) * 0.5,
            badge_w,
            badge_h,
        );
        frame.rect_clipped(badge, 4.0, p.group_bg, header);
        let ctw = frame.measure(small_font, &count_text);
        ui_text_small(
            frame,
            app,
            badge.x + ((badge.w - ctw) * 0.5).max(4.0),
            badge,
            &count_text,
            p.text_muted,
            header,
        );
        badge.x
    } else {
        collapse_rect.x
    };

    let title_room = (title_right - (header.x + 10.0) - 6.0).max(0.0);
    if title_room > 16.0 {
        let title = ellipsize(frame, "LAYERS", app.fonts.ui_small, title_room);
        ui_text_small(
            frame,
            app,
            header.x + 10.0,
            header,
            &title,
            p.text_muted,
            Rect::new(header.x + 10.0, header.y, title_room, header.h),
        );
    }

    let body = Rect::new(
        rail.x,
        header.bottom(),
        inner_w,
        (rail.bottom() - header.bottom()).max(0.0),
    );
    if body.w <= 0.0 || body.h <= 0.0 {
        app.design.layers_max_scroll = 0.0;
        app.design.layers_scroll = 0.0;
        return;
    }

    if app.design.layers.is_empty() {
        app.design.layers_max_scroll = 0.0;
        app.design.layers_scroll = 0.0;
        draw_wrapped_centered_note(
            app,
            frame,
            body,
            "No layers yet — switch to a live page or component.",
            p.text_muted,
        );
        return;
    }

    let content_h = app.design.layers.len() as f32 * ROW_H + BODY_PAD_Y * 2.0;
    let max_scroll = (content_h - body.h).max(0.0);
    app.design.layers_max_scroll = max_scroll;
    app.design.layers_scroll = app.design.layers_scroll.clamp(0.0, max_scroll);
    let scroll = app.design.layers_scroll;

    let row_w = (body.w - 8.0).max(0.0);
    for idx in 0..app.design.layers.len() {
        let row_y = body.y + BODY_PAD_Y + idx as f32 * ROW_H - scroll;
        let row = Rect::new(body.x + 4.0, row_y, row_w, ROW_H);
        if row.bottom() <= body.y {
            continue;
        }
        if row.y >= body.bottom() {
            break;
        }

        let layer = &app.design.layers[idx];
        let hit = DesignHit::LayerRow(idx);
        let hovered = app.pointer.hover == Hover::Design(hit);
        if layer.selected {
            frame.rect_clipped(row, RADIUS_ROW, p.selected, body);
            if hovered {
                frame.rect_clipped(row, RADIUS_ROW, p.hover, body);
            }
        } else if hovered {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, body);
        }

        let indent = (f32::from(layer.depth) * 12.0).min((row.w - 60.0).max(0.0));
        let text_x = row.x + 8.0 + indent;
        let text_right = (row.right() - 8.0).max(text_x);
        let avail_w = (text_right - text_x).max(0.0);

        if avail_w > 8.0 {
            let is_component = layer
                .label
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase())
                || layer.r#ref.component.is_some();
            let primary = if is_component {
                layer.label.clone()
            } else {
                format!("<{}>", layer.label)
            };
            let primary_color = if is_component {
                p.accent
            } else if layer.selected || hovered {
                p.text
            } else {
                p.text_muted
            };
            let primary_shown = ellipsize(frame, &primary, app.fonts.ui_small, avail_w);
            let row_clip = body.intersect(Rect::new(text_x, row.y, avail_w, row.h));
            let after_x = mono_label(
                frame,
                app,
                app.fonts.ui_small,
                (text_x, row),
                &primary_shown,
                primary_color,
                row_clip,
            );

            let hint = layer
                .r#ref
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let hint_x = after_x + 6.0;
            let hint_room = (text_right - hint_x).max(0.0);
            if !hint.is_empty() && hint_room > 16.0 {
                let hint_shown = ellipsize(frame, &hint, app.fonts.ui_small, hint_room);
                ui_text_small(
                    frame,
                    app,
                    hint_x,
                    row,
                    &hint_shown,
                    p.text_dim,
                    body.intersect(Rect::new(hint_x, row.y, hint_room, row.h)),
                );
            }
        }

        let visible = row.intersect(body);
        if visible.w > 0.0 && visible.h > 0.0 {
            app.hits.design.push((visible, hit));
        }
    }

    draw_thin_scrollbar(frame, p, body, scroll, content_h);
}
