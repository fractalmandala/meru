//! Native `cpui_render` view for OKLCH Lab (right side panel).

use cpui_render::{Color, ColorStop, Font, Frame, GradientShape, Rect};

use super::{
    draw_action_button, draw_checkerboard, draw_chip_button, draw_divider, draw_input_frame,
    draw_panel_scrollbar,
};
use crate::app::Focus;
use crate::app::tools::oklch_lab::color::{
    C_MAX, FormatId, Gamut, smallest_gamut, to_render_color, to_srgb_mapped,
};
use crate::app::tools::oklch_lab::paint::{Axis, paint_field, paint_slider};
use crate::app::tools::{ToolFocus, ToolHit};
use crate::app::App;
use crate::view::{draw_bar_field, ellipsize, ui_text, ui_text_small};

const PAD: f32 = 12.0;

/// Draw OKLCH Lab inside `area`.
pub(super) fn draw_oklch_lab(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 20.0 || area.h <= 20.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    // Header bar (pinned at top).
    let header = Rect::new(area.x, area.y, area.w, 30.0);
    let small_font = Font::ui(app.fonts.ui_small);
    let btn_h = 22.0;
    let btn_y = header.y + (header.h - btn_h) * 0.5;
    let btn_gap = 6.0;
    let mut rx = header.right() - PAD;
    let hex_upper = app.tools.oklch.format.hex_upper;
    let modern = app.tools.oklch.format.modern_syntax;

    let hex_label = if hex_upper { "AA" } else { "aa" };
    let hex_w = frame.measure(small_font, hex_label).ceil() + 12.0;
    rx -= hex_w;
    draw_chip_button(
        app,
        frame,
        Rect::new(rx, btn_y, hex_w, btn_h),
        header,
        hex_label,
        hex_upper,
        ToolHit::OklchToggleHexUpper,
    );
    rx -= btn_gap;

    let syn_label = if modern { "CSS4" } else { "CSS3" };
    let syn_w = frame.measure(small_font, syn_label).ceil() + 12.0;
    rx -= syn_w;
    draw_chip_button(
        app,
        frame,
        Rect::new(rx, btn_y, syn_w, btn_h),
        header,
        syn_label,
        modern,
        ToolHit::OklchToggleSyntax,
    );
    rx -= btn_gap;

    let rand_w = frame.measure(small_font, "Rand").ceil() + 12.0;
    rx -= rand_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, rand_w, btn_h),
        header,
        "Rand",
        false,
        ToolHit::OklchRandom,
    );
    rx -= btn_gap;

    let load_w = frame.measure(small_font, "Pick").ceil() + 12.0;
    rx -= load_w;
    draw_action_button(
        app,
        frame,
        Rect::new(rx, btn_y, load_w, btn_h),
        header,
        "Pick",
        false,
        ToolHit::OklchLoadSelection,
    );
    rx -= 8.0;

    let title_budget = (rx - (header.x + PAD)).max(36.0);
    let title = ellipsize(frame, "OKLCH LAB", app.fonts.ui_small, title_budget);
    ui_text_small(frame, app, header.x + PAD, header, &title, p.text_muted, header);

    draw_divider(frame, p, area, header.bottom() - 1.0, area);

    // Scrollable body below header.
    let body = Rect::new(
        area.x,
        header.bottom(),
        area.w,
        (area.bottom() - header.bottom()).max(0.0),
    );
    let scroll = app.tools.oklch.scroll;
    let x = body.x + PAD;
    let w = (body.w - PAD * 2.0 - 4.0).max(80.0);
    let mut y = body.y + 10.0 - scroll;

    // 1. Live Swatch + Gamut Badge.
    let col = app.tools.oklch.color;
    let swatch_h = 44.0;
    let swatch = Rect::new(x, y, w, swatch_h);
    if swatch.bottom() > body.y && swatch.y < body.bottom() {
        draw_checkerboard(frame, swatch, body, 6.0);
        frame.rect_clipped(swatch, 4.0, to_render_color(col, true), body);
        frame.rect_clipped(
            Rect::new(swatch.x, swatch.y, swatch.w, 1.0),
            0.0,
            p.border,
            body,
        );
        frame.rect_clipped(
            Rect::new(swatch.x, swatch.bottom() - 1.0, swatch.w, 1.0),
            0.0,
            p.border,
            body,
        );
    }
    y += swatch_h + 6.0;

    let gamut = smallest_gamut(col);
    let mapped = to_srgb_mapped(col).mapped;
    let gamut_text = match gamut {
        Some(Gamut::Srgb) => "In sRGB gamut",
        Some(Gamut::P3) => "Display P3 only — HEX/RGB/HSL gamut-mapped",
        Some(Gamut::Rec2020) => "Rec.2020 only — HEX/RGB/HSL gamut-mapped",
        None => "Outside Rec.2020 — HEX/RGB/HSL gamut-mapped",
    };
    let gamut_row = Rect::new(x, y, w, 16.0);
    if gamut_row.bottom() > body.y && gamut_row.y < body.bottom() {
        let gcolor = if mapped { p.warning } else { p.text_muted };
        let shown = ellipsize(frame, gamut_text, app.fonts.ui_small, w);
        ui_text_small(frame, app, x, gamut_row, &shown, gcolor, body);
    }
    y += 22.0;

    // 2. Converter Fields (OKLCH, HEX, RGB, HSL) with Copy + Insert buttons.
    let label_w = 42.0;
    let act_w = 24.0;
    let act_gap = 4.0;
    let field_h = 24.0;
    let field_w = (w - label_w - act_w * 2.0 - act_gap * 2.0 - 6.0).max(60.0);

    for fmt in FormatId::ALL {
        let idx = fmt.index();
        let row = Rect::new(x, y, w, field_h);
        let visible = row.bottom() > body.y && row.y < body.bottom();
        if visible {
            ui_text_small(frame, app, x, row, fmt.label(), p.text_muted, body);
            let frect = Rect::new(x + label_w, y, field_w, field_h);
            let focused = app.focus == Focus::Tool(ToolFocus::OklchFormat(idx));
            let invalid = app.tools.oklch.format_invalid[idx];
            draw_input_frame(frame, p, frect, body, focused, invalid);
            let mut field = std::mem::take(&mut app.tools.oklch.format_fields[idx]);
            let inner = frect.inset(6.0, 2.0);
            let caret = frame.within(body, |frame| {
                draw_bar_field(app, frame, inner, &mut field, "", focused)
            });
            app.tools.oklch.format_fields[idx] = field;
            if let Some(c) = caret {
                app.ime.cursor = Some(c);
            }
            let hit_rect = frect.intersect(body);
            if hit_rect.w > 0.0 && hit_rect.h > 0.0 {
                app.hits.tools.push((hit_rect, ToolHit::OklchFormatField(idx)));
            }

            let copied_here = app.tools.oklch.copied.is_some_and(|(i, _)| i == idx);
            let copy_rect = Rect::new(frect.right() + 6.0, y, act_w, field_h);
            draw_action_button(
                app,
                frame,
                copy_rect,
                body,
                if copied_here { "✓" } else { "Cp" },
                copied_here,
                ToolHit::OklchCopy(idx),
            );
            let ins_rect = Rect::new(copy_rect.right() + act_gap, y, act_w, field_h);
            draw_action_button(
                app,
                frame,
                ins_rect,
                body,
                "↵",
                false,
                ToolHit::OklchInsert(idx),
            );
        }
        y += field_h + 6.0;
    }

    if let Some(hint) = app.tools.oklch.hint.clone() {
        let hrow = Rect::new(x, y, w, 16.0);
        if hrow.bottom() > body.y && hrow.y < body.bottom() {
            let shown = ellipsize(frame, &hint, app.fonts.ui_small, w);
            ui_text_small(frame, app, x, hrow, &shown, p.error, body);
        }
        y += 20.0;
    }

    y += 4.0;
    draw_divider(frame, p, body, y, body);
    y += 10.0;

    // 3. Layer & Display Toggles: Graphs, P3, Rec.2020, 3D.
    let show_graphs = app.tools.oklch.show_graphs;
    let show_p3 = app.tools.oklch.show_p3;
    let show_rec = app.tools.oklch.show_rec2020;
    let show_3d = app.tools.oklch.show_3d;
    let toggle_row = Rect::new(x, y, w, 22.0);
    if toggle_row.bottom() > body.y && toggle_row.y < body.bottom() {
        let mut tx = x;
        let items = [
            ("Graphs", show_graphs, ToolHit::OklchToggleGraphs),
            ("P3", show_p3, ToolHit::OklchToggleP3),
            ("Rec.2020", show_rec, ToolHit::OklchToggleRec2020),
            ("3D", show_3d, ToolHit::OklchToggle3d),
        ];
        for (lbl, on, hit) in items {
            let cw = frame.measure(small_font, lbl).ceil() + 14.0;
            draw_chip_button(
                app,
                frame,
                Rect::new(tx, y, cw, 22.0),
                body,
                lbl,
                on,
                hit,
            );
            tx += cw + 6.0;
        }
    }
    y += 30.0;

    // 4. Optional 3D Gamut Solid Card.
    let layers = app.tools.oklch.layers();
    if show_3d {
        let cloud_h = (w * 0.62).clamp(140.0, 220.0);
        let crect = Rect::new(x, y, w, cloud_h);
        app.tools.oklch.cloud_rect = crect;
        if crect.bottom() > body.y && crect.y < body.bottom() {
            frame.rect_clipped(crect, 4.0, p.group_bg, body);
            let pw = (crect.w.round() as usize).clamp(40, 640);
            let ph = (crect.h.round() as usize).clamp(40, 420);
            let key = app.tools.oklch.cloud_key();
            app.tools.oklch.cloud.paint(key, pw, ph, col, layers);
            let c = &app.tools.oklch.cloud.cache;
            if !c.rgba.is_empty() {
                frame.pixels(
                    (crect.x, crect.y),
                    c.width as u32,
                    c.height as u32,
                    &c.rgba,
                    body.intersect(crect),
                );
            }
            let tip_rect = Rect::new(crect.x + 6.0, crect.bottom() - 16.0, crect.w - 12.0, 14.0);
            ui_text_small(
                frame,
                app,
                tip_rect.x,
                tip_rect,
                "Drag to orbit · Double-click to reset",
                p.text_dim,
                body,
            );
            let vis = crect.intersect(body);
            if vis.w > 0.0 && vis.h > 0.0 {
                app.hits.tools.push((vis, ToolHit::OklchCloud));
            }
        }
        y += cloud_h + 12.0;
    }

    // 5. Channel Cards: Lightness (L×C), Chroma (H×C), Hue (H×L), Alpha.
    type ChannelSpec = (&'static str, Option<(Axis, Axis, Axis)>);
    let channels: [ChannelSpec; 4] = [
        ("Lightness", Some((Axis::L, Axis::C, Axis::H))),
        ("Chroma", Some((Axis::H, Axis::C, Axis::L))),
        ("Hue", Some((Axis::H, Axis::L, Axis::C))),
        ("Alpha %", None),
    ];

    let num_w = 64.0;
    let slider_h = 18.0;
    let graph_h = (w * 0.36).clamp(84.0, 136.0);
    let opaque_handle = to_render_color(col, false);

    for (idx, (name, plot)) in channels.into_iter().enumerate() {
        // Channel title + numeric input on top row.
        let top_row = Rect::new(x, y, w, 22.0);
        if top_row.bottom() > body.y && top_row.y < body.bottom() {
            ui_text(frame, app, x, top_row, name, p.text, body);
            let nrect = Rect::new(x + w - num_w, y, num_w, 22.0);
            let focused = app.focus == Focus::Tool(ToolFocus::OklchChannel(idx));
            draw_input_frame(frame, p, nrect, body, focused, false);
            let mut field = std::mem::take(&mut app.tools.oklch.channel_fields[idx]);
            let caret = frame.within(body, |frame| {
                draw_bar_field(app, frame, nrect.inset(6.0, 1.0), &mut field, "", focused)
            });
            app.tools.oklch.channel_fields[idx] = field;
            if let Some(c) = caret {
                app.ime.cursor = Some(c);
            }
            let vis = nrect.intersect(body);
            if vis.w > 0.0 && vis.h > 0.0 {
                app.hits.tools.push((vis, ToolHit::OklchChannelField(idx)));
            }
        }
        y += 26.0;

        // 1D Slider track.
        let srect = Rect::new(x, y, w, slider_h);
        app.tools.oklch.slider_rects[idx] = srect;
        if srect.bottom() > body.y && srect.y < body.bottom() {
            let clip = body.intersect(srect);
            if idx < 3 {
                let axis = match idx {
                    0 => Axis::L,
                    1 => Axis::C,
                    _ => Axis::H,
                };
                draw_checkerboard(frame, srect, body, 5.0);
                let pw = (srect.w.round() as usize).clamp(32, 640);
                let ph = (srect.h.round() as usize).clamp(4, 32);
                let key = app.tools.oklch.slider_key(axis);
                paint_slider(
                    &mut app.tools.oklch.slider_cache[idx],
                    key,
                    pw,
                    ph,
                    axis,
                    col,
                    layers,
                );
                let c = &app.tools.oklch.slider_cache[idx];
                if !c.rgba.is_empty() {
                    frame.pixels(
                        (srect.x, srect.y),
                        c.width as u32,
                        c.height as u32,
                        &c.rgba,
                        clip,
                    );
                }
            } else {
                draw_checkerboard(frame, srect, body, 5.0);
                let stops = [
                    ColorStop::new(opaque_handle.alpha(0.0), 0.0),
                    ColorStop::new(opaque_handle, 1.0),
                ];
                frame.fill_gradient(srect, 3.0, GradientShape::Linear(90.0), &stops, clip);
            }
            // Slider border & handle.
            frame.rect_clipped(
                Rect::new(srect.x, srect.y, srect.w, 1.0),
                0.0,
                p.border,
                body,
            );
            frame.rect_clipped(
                Rect::new(srect.x, srect.bottom() - 1.0, srect.w, 1.0),
                0.0,
                p.border,
                body,
            );
            let t = match idx {
                0 => col.l,
                1 => col.c / C_MAX,
                2 => col.h / 360.0,
                _ => col.a,
            }
            .clamp(0.0, 1.0) as f32;
            let hx = srect.x + t * srect.w;
            let handle = Rect::new(hx - 5.0, srect.y - 2.0, 10.0, srect.h + 4.0);
            frame.rect_clipped(handle, 3.0, Color::hex(0x000000).alpha(0.6), body);
            frame.rect_clipped(handle.inset(1.0, 1.0), 2.0, Color::hex(0xffffff), body);
            frame.rect_clipped(handle.inset(2.5, 2.5), 1.5, opaque_handle, body);

            if clip.w > 0.0 && clip.h > 0.0 {
                app.hits.tools.push((clip, ToolHit::OklchSlider(idx)));
            }
        }
        y += slider_h + 8.0;

        // 2D Gamut Cross-section graph.
        if show_graphs && let Some((ax, ay, fixed)) = plot {
            let grect = Rect::new(x, y, w, graph_h);
            app.tools.oklch.graph_rects[idx] = grect;
            if grect.bottom() > body.y && grect.y < body.bottom() {
                let clip = body.intersect(grect);
                frame.rect_clipped(grect, 3.0, p.group_bg, body);
                let pw = (grect.w.round() as usize).clamp(40, 520);
                let ph = (grect.h.round() as usize).clamp(32, 240);
                let key = app.tools.oklch.graph_key(fixed);
                paint_field(
                    &mut app.tools.oklch.graph_cache[idx],
                    key,
                    pw,
                    ph,
                    ax,
                    ay,
                    col,
                    layers,
                );
                let c = &app.tools.oklch.graph_cache[idx];
                if !c.rgba.is_empty() {
                    frame.pixels(
                        (grect.x, grect.y),
                        c.width as u32,
                        c.height as u32,
                        &c.rgba,
                        clip,
                    );
                }
                // Crosshair lines & center dot.
                let (xlo, xhi) = ax.range();
                let (ylo, yhi) = ay.range();
                let ux = ((ax.get(col) - xlo) / (xhi - xlo)).clamp(0.0, 1.0) as f32;
                let uy = ((ay.get(col) - ylo) / (yhi - ylo)).clamp(0.0, 1.0) as f32;
                let cx = grect.x + ux * grect.w;
                let cy = grect.y + (1.0 - uy) * grect.h;
                let hair = Color::hex(0xffffff).alpha(0.65);
                frame.rect_clipped(Rect::new(cx, grect.y, 1.0, grect.h), 0.0, hair, clip);
                frame.rect_clipped(Rect::new(grect.x, cy, grect.w, 1.0), 0.0, hair, clip);
                let dot = Rect::new(cx - 4.5, cy - 4.5, 9.0, 9.0);
                frame.rect_clipped(dot, 4.5, Color::hex(0x000000).alpha(0.7), clip);
                frame.rect_clipped(dot.inset(1.0, 1.0), 3.5, Color::hex(0xffffff), clip);
                frame.rect_clipped(dot.inset(2.5, 2.5), 2.0, opaque_handle, clip);

                // Subtle axis corner label.
                let lbl = format!(
                    "{} × {}",
                    match ax {
                        Axis::L => "L",
                        Axis::C => "C",
                        Axis::H => "H",
                    },
                    match ay {
                        Axis::L => "L",
                        Axis::C => "C",
                        Axis::H => "H",
                    }
                );
                let lw = frame.measure(Font::ui(app.fonts.ui_small), &lbl);
                let pill = Rect::new(grect.right() - lw - 12.0, grect.y + 4.0, lw + 8.0, 15.0);
                frame.rect_clipped(pill, 2.0, p.editor_bg.alpha(0.75), clip);
                ui_text_small(frame, app, pill.x + 4.0, pill, &lbl, p.text_muted, clip);

                if clip.w > 0.0 && clip.h > 0.0 {
                    app.hits.tools.push((clip, ToolHit::OklchGraph(idx)));
                }
            }
            y += graph_h + 12.0;
        } else {
            y += 6.0;
        }
    }

    let content_h = (y + scroll - body.y) + 12.0;
    app.tools.oklch.max_scroll = (content_h - body.h).max(0.0);
    app.tools.oklch.scroll = app.tools.oklch.scroll.clamp(0.0, app.tools.oklch.max_scroll);
    draw_panel_scrollbar(frame, p, body, app.tools.oklch.scroll, content_h);
}
