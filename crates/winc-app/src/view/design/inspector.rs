//! Native `cpui_render` view for the right-hand Design Inspector panel (`Design | Props`).

use cpui_render::{Color, Font, Frame, Rect};

use super::{
    draw_segmented_group, draw_thin_scrollbar, draw_wrapped_centered_note, wrap_lines,
    wrap_lines_with,
};
use crate::app::design::{
    DesignFieldId, DesignHit, DesignSubMode, InspectorTab, is_boolean_prop, is_internal_prop,
    live_prop_bool, live_prop_options, live_prop_value,
};
use crate::app::tools::oklch_lab::color::to_render_color;
use crate::app::{App, Focus, Hover};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::{draw_form_field, ellipsize, mono_label, ui_text_small};

const HEADER_H: f32 = 32.0;
const PAD: f32 = 12.0;
const FIELD_H: f32 = 24.0;
const BTN_H: f32 = 24.0;

/// Draws the right-hand Design Inspector panel inside `insp`.
pub(super) fn draw_inspector(app: &mut App, frame: &mut Frame<'_>, insp: Rect) {
    if insp.w <= 0.0 || insp.h <= 0.0 {
        return;
    }

    let p = &*app.palette;
    frame.rect_clipped(insp, 0.0, p.sidebar_bg, insp);
    frame.rect_clipped(Rect::new(insp.x, insp.y, 1.0, insp.h), 0.0, p.border, insp);

    let inner = Rect::new(insp.x + 1.0, insp.y, (insp.w - 1.0).max(0.0), insp.h);
    let header = Rect::new(inner.x, inner.y, inner.w, HEADER_H.min(inner.h));
    frame.rect_clipped(
        Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0),
        0.0,
        p.border,
        header,
    );

    let collapse_size = 20.0;
    let collapse_btn = Rect::new(
        (insp.right() - 8.0 - collapse_size).max(header.x + 4.0),
        header.y + (header.h - collapse_size) * 0.5,
        collapse_size,
        collapse_size,
    );
    if header.w >= 96.0 && header.h >= 22.0 {
        let seg_h = 24.0;
        let seg_w = (collapse_btn.x - 6.0 - (header.x + 10.0)).max(60.0);
        let seg_group = Rect::new(
            header.x + 10.0,
            header.y + (header.h - seg_h) * 0.5,
            seg_w,
            seg_h,
        );
        let each_w = ((seg_group.w - 4.0) * 0.5).max(24.0);
        draw_segmented_group(
            app,
            frame,
            seg_group,
            header,
            &[
                (
                    "Design",
                    app.design.inspector_tab == InspectorTab::Design,
                    DesignHit::InspectorTab(InspectorTab::Design),
                    each_w,
                ),
                (
                    "Props",
                    app.design.inspector_tab == InspectorTab::Props,
                    DesignHit::InspectorTab(InspectorTab::Props),
                    each_w,
                ),
            ],
        );
    }
    let collapse_visible = collapse_btn.intersect(header);
    if header.w >= 32.0 && header.h >= 22.0 && collapse_visible.w > 0.0 && collapse_visible.h > 0.0 {
        let p = &*app.palette;
        let (mx, my) = app.mouse();
        let hovered = app.pointer.hover == Hover::Design(DesignHit::ToggleInspector)
            && collapse_btn.contains(mx, my);
        let hover_bg = p.hover;
        let icon_color = if hovered { p.text } else { p.text_muted };
        if hovered {
            frame.rect_clipped(collapse_btn, RADIUS_ROW, hover_bg, header);
        }
        crate::icons::collapse(
            frame,
            (
                collapse_btn.x + collapse_btn.w * 0.5,
                collapse_btn.y + collapse_btn.h * 0.5,
            ),
            crate::icons::Direction::Right,
            icon_color,
            header,
        );
        app.hits
            .design
            .push((collapse_visible, DesignHit::ToggleInspector));
    }

    let body = Rect::new(
        inner.x,
        header.bottom(),
        inner.w,
        (inner.bottom() - header.bottom()).max(0.0),
    );
    if body.w <= 24.0 || body.h <= 20.0 {
        app.design.inspector_max_scroll = 0.0;
        app.design.inspector_scroll = 0.0;
        return;
    }

    let content_h = match app.design.inspector_tab {
        InspectorTab::Design => draw_design_tab(app, frame, body),
        InspectorTab::Props => draw_props_tab(app, frame, body),
    };

    let max_scroll = (content_h - body.h).max(0.0);
    app.design.inspector_max_scroll = max_scroll;
    let prev_scroll = app.design.inspector_scroll;
    let clamped = prev_scroll.clamp(0.0, max_scroll);
    if clamped != prev_scroll {
        app.design.inspector_scroll = clamped;
        app.request_redraw();
    }
    draw_thin_scrollbar(frame, &app.palette, body, app.design.inspector_scroll, content_h);
}

/// Draws the `Design` tab body and returns total logical content height.
fn draw_design_tab(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> f32 {
    if app.design.inspection.is_none() && app.design.selected_ref.is_none() {
        let p = &*app.palette;
        draw_wrapped_centered_note(
            app,
            frame,
            body,
            "Click any element in the preview to inspect and edit its source.",
            p.text_muted,
        );
        return 0.0;
    }

    let scroll = app.design.inspector_scroll;
    let x = body.x + PAD;
    let w = (body.w - PAD * 2.0 - 4.0).max(60.0);
    let mut y = body.y + 10.0 - scroll;

    let ins = app.design.inspection.clone();
    let sel = app.design.selected_ref.clone();
    let dom = app.design.dom_state.clone();
    let computed = app.design.computed_styles.clone();
    let small_font = Font::ui(app.fonts.ui_small);

    // 1. Element Header: <name> (or <name> → <liveTag> · W×H), file:line:col, and Jump to Code pill.
    let name = ins
        .as_ref()
        .map(|i| i.name.as_str())
        .or_else(|| sel.as_ref().map(|s| s.tag.as_str()))
        .unwrap_or("element");
    let live_tag = dom.live_tag.trim();
    let base_tag = if !live_tag.is_empty() && !live_tag.eq_ignore_ascii_case(name) {
        format!("<{name}> → <{live_tag}>")
    } else {
        format!("<{name}>")
    };
    let tag_text = if let Some(b) = dom.box_size {
        format!(
            "{base_tag} · {:.0}×{:.0}",
            b.width.round(),
            b.height.round()
        )
    } else {
        base_tag
    };
    let jump_w = (frame.measure(small_font, "Jump to Code").ceil() + 16.0).min(w);
    let tag_w = (frame.measure(Font::mono(app.fonts.ui_small), &tag_text).ceil() + 12.0).min(w);

    if tag_w + 8.0 + jump_w <= w {
        let tag_rect = Rect::new(x, y, tag_w, 22.0);
        if in_body(tag_rect, body) {
            let p = &*app.palette;
            frame.rect_clipped(tag_rect, 4.0, p.selected, body);
            let shown = ellipsize(frame, &tag_text, app.fonts.ui_small, (tag_w - 10.0).max(8.0));
            mono_label(
                frame,
                app,
                app.fonts.ui_small,
                (tag_rect.x + 6.0, tag_rect),
                &shown,
                p.accent,
                body.intersect(tag_rect),
            );
        }
        let jump_rect = Rect::new(x + w - jump_w, y, jump_w, 22.0);
        draw_insp_button(
            app,
            frame,
            jump_rect,
            body,
            "Jump to Code",
            if sel.is_some() {
                ButtonKind::Normal
            } else {
                ButtonKind::Disabled
            },
            DesignHit::JumpToCode,
        );
        y += 26.0;
    } else {
        let tag_rect = Rect::new(x, y, tag_w, 22.0);
        if in_body(tag_rect, body) {
            let p = &*app.palette;
            frame.rect_clipped(tag_rect, 4.0, p.selected, body);
            let shown = ellipsize(frame, &tag_text, app.fonts.ui_small, (tag_w - 10.0).max(8.0));
            mono_label(
                frame,
                app,
                app.fonts.ui_small,
                (tag_rect.x + 6.0, tag_rect),
                &shown,
                p.accent,
                body.intersect(tag_rect),
            );
        }
        y += 26.0;
        let jump_rect = Rect::new(x, y, jump_w, 22.0);
        draw_insp_button(
            app,
            frame,
            jump_rect,
            body,
            "Jump to Code",
            if sel.is_some() {
                ButtonKind::Normal
            } else {
                ButtonKind::Disabled
            },
            DesignHit::JumpToCode,
        );
        y += 26.0;
    }

    if let Some(sel_ref) = &sel {
        let loc_row = Rect::new(x, y, w, 16.0);
        if in_body(loc_row, body) {
            let loc_text = format!("{}:{}:{}", sel_ref.file, sel_ref.line, sel_ref.col);
            let loc_shown = ellipsize(frame, &loc_text, app.fonts.ui_small, w);
            mono_label(
                frame,
                app,
                app.fonts.ui_small,
                (x, loc_row),
                &loc_shown,
                app.palette.text_muted,
                body.intersect(loc_row),
            );
        }
        y += 22.0;
    }

    // 2. Hierarchy Nav row: ↑ Parent | ← Prev | Next → | ↓ Child.
    let nav_items = [
        (
            "↑ Parent",
            ins.as_ref().is_some_and(|i| i.parent.is_some()),
            DesignHit::NavParent,
        ),
        (
            "← Prev",
            ins.as_ref().is_some_and(|i| i.prev.is_some()),
            DesignHit::NavPrev,
        ),
        (
            "Next →",
            ins.as_ref().is_some_and(|i| i.next.is_some()),
            DesignHit::NavNext,
        ),
        (
            "↓ Child",
            ins.as_ref().is_some_and(|i| i.child.is_some()),
            DesignHit::NavChild,
        ),
    ];
    let nav_gap = 4.0;
    let nav_min_w: f32 = nav_items
        .iter()
        .map(|(lbl, _, _)| frame.measure(small_font, lbl).ceil() + 10.0)
        .fold(0.0, f32::max);
    if nav_min_w * 4.0 + nav_gap * 3.0 <= w {
        let col_w = ((w - nav_gap * 3.0) * 0.25).max(28.0);
        for (idx, (lbl, enabled, hit)) in nav_items.into_iter().enumerate() {
            let rect = Rect::new(x + idx as f32 * (col_w + nav_gap), y, col_w, BTN_H);
            let kind = if enabled {
                ButtonKind::Normal
            } else {
                ButtonKind::Disabled
            };
            draw_insp_button(app, frame, rect, body, lbl, kind, hit);
        }
        y += BTN_H + 10.0;
    } else {
        let col_w = ((w - nav_gap) * 0.5).max(28.0);
        for (idx, (lbl, enabled, hit)) in nav_items.into_iter().enumerate() {
            let col = (idx % 2) as f32;
            let row_y = y + (idx / 2) as f32 * (BTN_H + 4.0);
            let rect = Rect::new(x + col * (col_w + nav_gap), row_y, col_w, BTN_H);
            let kind = if enabled {
                ButtonKind::Normal
            } else {
                ButtonKind::Disabled
            };
            draw_insp_button(app, frame, rect, body, lbl, kind, hit);
        }
        y += BTN_H * 2.0 + 14.0;
    }

    draw_section_divider(frame, &app.palette, body, y);
    y += 10.0;

    // 3. Style & Box section (2-column grid of all 9 STYLE_SPECS fields + OKLCH apply pills).
    draw_section_header(app, frame, body, Rect::new(x, y, w, 16.0), "STYLE & BOX", None);
    y += 20.0;

    let col_gap = 8.0;
    let col_w = ((w - col_gap) * 0.5).max(40.0);
    // Pair 0..6 in 2-col rows, put Opacity (6) on its own row, and Color (7) + Bg (8) together
    // so both color fields sit directly above the OKLCH apply buttons.
    let style_rows: [&[(usize, DesignFieldId, &'static str)]; 5] = [
        &[
            (0, DesignFieldId::STYLE_SPECS[0].0, DesignFieldId::STYLE_SPECS[0].1),
            (1, DesignFieldId::STYLE_SPECS[1].0, DesignFieldId::STYLE_SPECS[1].1),
        ],
        &[
            (2, DesignFieldId::STYLE_SPECS[2].0, DesignFieldId::STYLE_SPECS[2].1),
            (3, DesignFieldId::STYLE_SPECS[3].0, DesignFieldId::STYLE_SPECS[3].1),
        ],
        &[
            (4, DesignFieldId::STYLE_SPECS[4].0, DesignFieldId::STYLE_SPECS[4].1),
            (5, DesignFieldId::STYLE_SPECS[5].0, DesignFieldId::STYLE_SPECS[5].1),
        ],
        &[(6, DesignFieldId::STYLE_SPECS[6].0, DesignFieldId::STYLE_SPECS[6].1)],
        &[
            (7, DesignFieldId::STYLE_SPECS[7].0, DesignFieldId::STYLE_SPECS[7].1),
            (8, DesignFieldId::STYLE_SPECS[8].0, DesignFieldId::STYLE_SPECS[8].1),
        ],
    ];

    for row_specs in style_rows {
        for (col_idx, &(_, field_id, css_prop)) in row_specs.iter().enumerate() {
            let fx = x + col_idx as f32 * (col_w + col_gap);
            let lbl_rect = Rect::new(fx, y, col_w, 15.0);
            if in_body(lbl_rect, body) {
                ui_text_small(
                    frame,
                    app,
                    fx,
                    lbl_rect,
                    style_label(field_id),
                    app.palette.text_muted,
                    body.intersect(lbl_rect),
                );
            }
            let frect = Rect::new(fx, y + 16.0, col_w, FIELD_H);
            let placeholder = computed.get(css_prop).map(String::as_str).unwrap_or("");
            draw_inspector_field(app, frame, field_id, frect, body, placeholder);
        }
        y += 16.0 + FIELD_H + 8.0;
    }

    // OKLCH → Text and OKLCH → Bg swatch pill buttons.
    let swatch = to_render_color(app.tools.oklch.color, true);
    let ok_text_w = frame.measure(small_font, "OKLCH → Text").ceil() + 30.0;
    let ok_bg_w = frame.measure(small_font, "OKLCH → Bg").ceil() + 30.0;
    if ok_text_w + col_gap + ok_bg_w <= w {
        let half = ((w - col_gap) * 0.5).max(40.0);
        draw_oklch_button(
            app,
            frame,
            Rect::new(x, y, half, BTN_H),
            body,
            "OKLCH → Text",
            swatch,
            DesignHit::ApplyOklchColor,
        );
        draw_oklch_button(
            app,
            frame,
            Rect::new(x + half + col_gap, y, half, BTN_H),
            body,
            "OKLCH → Bg",
            swatch,
            DesignHit::ApplyOklchBg,
        );
        y += BTN_H + 12.0;
    } else {
        draw_oklch_button(
            app,
            frame,
            Rect::new(x, y, w, BTN_H),
            body,
            "OKLCH → Text",
            swatch,
            DesignHit::ApplyOklchColor,
        );
        y += BTN_H + 6.0;
        draw_oklch_button(
            app,
            frame,
            Rect::new(x, y, w, BTN_H),
            body,
            "OKLCH → Bg",
            swatch,
            DesignHit::ApplyOklchBg,
        );
        y += BTN_H + 12.0;
    }

    draw_section_divider(frame, &app.palette, body, y);
    y += 10.0;

    // 4. Classes section.
    let classes_dynamic = ins.as_ref().is_some_and(|i| i.classes_dynamic);
    let classes_locked = ins.as_ref().is_some_and(|i| i.classes_locked);
    let classes: Vec<String> = ins
        .as_ref()
        .and_then(|i| i.classes.as_deref())
        .map(|c| c.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();

    draw_section_header(
        app,
        frame,
        body,
        Rect::new(x, y, w, 16.0),
        "CLASSES",
        (classes_dynamic && !classes_locked).then_some("dynamic"),
    );
    y += 20.0;

    if !classes.is_empty() {
        let chip_h = 22.0;
        let chip_gap = 6.0;
        let mut cx = x;
        let mut cy = y;
        for (idx, cls) in classes.iter().enumerate() {
            let cls_w = frame.measure(Font::mono(app.fonts.ui_small), cls).ceil();
            let close_w = if classes_locked { 0.0 } else { 18.0 };
            let chip_w = (cls_w + 14.0 + close_w).min(w);
            if cx > x && cx + chip_w > x + w {
                cx = x;
                cy += chip_h + 5.0;
            }
            let chip = Rect::new(cx, cy, chip_w, chip_h);
            if in_body(chip, body) {
                let p = &*app.palette;
                frame.rect_clipped(chip, RADIUS_ROW, p.border, body);
                frame.rect_clipped(chip.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.group_bg, body);
                let text_max = (chip_w - 10.0 - close_w).max(8.0);
                let shown = ellipsize(frame, cls, app.fonts.ui_small, text_max);
                mono_label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (chip.x + 7.0, chip),
                    &shown,
                    p.text,
                    body.intersect(Rect::new(chip.x + 4.0, chip.y, text_max + 3.0, chip.h)),
                );

                if !classes_locked {
                    let hit = DesignHit::RemoveClass(idx);
                    let close_rect = Rect::new(chip.right() - close_w, chip.y, close_w, chip_h);
                    let hovered = app.pointer.hover == Hover::Design(hit);
                    if hovered {
                        frame.rect_clipped(
                            close_rect.inset(2.0, 2.0),
                            3.0,
                            p.error.alpha(0.16),
                            body,
                        );
                    }
                    let xw = frame.measure(small_font, "×");
                    ui_text_small(
                        frame,
                        app,
                        close_rect.x + (close_rect.w - xw) * 0.5,
                        close_rect,
                        "×",
                        if hovered { p.error } else { p.text_muted },
                        body.intersect(close_rect),
                    );
                    let vis = close_rect.intersect(body);
                    if vis.w > 0.0 && vis.h > 0.0 {
                        app.hits.design.push((vis, hit));
                    }
                }
            }
            cx += chip_w + chip_gap;
        }
        y = cy + chip_h + 8.0;
    }

    let live_only_classes: Vec<String> = dom
        .live_classes
        .iter()
        .filter(|cls| !classes.iter().any(|ast_c| ast_c == *cls))
        .cloned()
        .collect();
    if !live_only_classes.is_empty() {
        let lbl = Rect::new(x, y, w, 15.0);
        if in_body(lbl, body) {
            ui_text_small(
                frame,
                app,
                x,
                lbl,
                "Live runtime classes",
                app.palette.text_dim,
                body.intersect(lbl),
            );
        }
        y += 18.0;
        let chip_h = 20.0;
        let chip_gap = 5.0;
        let mut cx = x;
        let mut cy = y;
        for cls in &live_only_classes {
            let cls_w = frame.measure(Font::mono(app.fonts.ui_small), cls).ceil();
            let chip_w = (cls_w + 14.0).min(w);
            if cx > x && cx + chip_w > x + w {
                cx = x;
                cy += chip_h + 5.0;
            }
            let chip = Rect::new(cx, cy, chip_w, chip_h);
            if in_body(chip, body) {
                let p = &*app.palette;
                frame.rect_clipped(chip, RADIUS_ROW, p.border.alpha(0.75), body);
                frame.rect_clipped(chip.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.group_bg, body);
                let text_max = (chip_w - 10.0).max(8.0);
                let shown = ellipsize(frame, cls, app.fonts.ui_small, text_max);
                mono_label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (chip.x + 7.0, chip),
                    &shown,
                    p.text_muted,
                    body.intersect(chip),
                );
            }
            cx += chip_w + chip_gap;
        }
        y = cy + chip_h + 8.0;
    }

    if classes_locked {
        y = draw_wrapped_note_block(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            "Dynamic class={…} — edit in Code mode",
            app.palette.text_dim,
        );
        y += 8.0;
    } else {
        draw_inspector_field(
            app,
            frame,
            DesignFieldId::AddClass,
            Rect::new(x, y, w, FIELD_H),
            body,
            "Add class…",
        );
        y += FIELD_H + 12.0;
    }

    draw_section_divider(frame, &app.palette, body, y);
    y += 10.0;

    // 5. Text section.
    draw_section_header(app, frame, body, Rect::new(x, y, w, 16.0), "TEXT", None);
    y += 20.0;

    let is_component = ins.as_ref().is_some_and(|i| i.kind == "component");
    let text_locked = ins.as_ref().is_some_and(|i| i.text_locked);
    if is_component {
        y = draw_wrapped_note_block(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            "Component wrapper — edit text via Label (children) in Props",
            app.palette.text_dim,
        );
        y += 8.0;
    } else if text_locked {
        y = draw_wrapped_note_block(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            "Contains expressions/markup — select inner element",
            app.palette.text_dim,
        );
        y += 8.0;
    } else {
        draw_inspector_field(
            app,
            frame,
            DesignFieldId::Text,
            Rect::new(x, y, w, FIELD_H),
            body,
            "Element text…",
        );
        y += FIELD_H + 12.0;
    }

    // 6. Attributes section (AST attrs merged with live DOM attributes).
    let (attrs, has_live_attrs) = merge_design_attributes(ins.as_ref(), &dom);

    if !attrs.is_empty() {
        draw_section_divider(frame, &app.palette, body, y);
        y += 10.0;
        draw_section_header(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            "ATTRIBUTES",
            has_live_attrs.then_some("live"),
        );
        y += 20.0;

        for (attr_name, attr_val, dynamic) in &attrs {
            let row = Rect::new(x, y, w, 20.0);
            if in_body(row, body) {
                let p = &*app.palette;
                let key_max = (w * 0.44).max(40.0);
                let key_shown = ellipsize(frame, attr_name, app.fonts.ui_small, key_max);
                let key_end = mono_label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (x, row),
                    &key_shown,
                    p.text_muted,
                    body.intersect(Rect::new(x, row.y, key_max, row.h)),
                );
                let val_x = (key_end + 8.0).max(x + key_max * 0.65);
                let val_room = (x + w - val_x).max(0.0);
                if val_room > 12.0 {
                    if *dynamic {
                        let raw = attr_val.as_deref().unwrap_or("expr");
                        let badge_text = format!("{{{raw}}}");
                        let shown = ellipsize(
                            frame,
                            &badge_text,
                            app.fonts.ui_small,
                            (val_room - 10.0).max(8.0),
                        );
                        let bw = (frame.measure(Font::mono(app.fonts.ui_small), &shown).ceil()
                            + 10.0)
                            .min(val_room);
                        let badge = Rect::new(x + w - bw, row.y + 1.0, bw, 18.0);
                        frame.rect_clipped(badge, 4.0, p.border, body);
                        frame.rect_clipped(badge.inset(1.0, 1.0), 3.0, p.group_bg, body);
                        mono_label(
                            frame,
                            app,
                            app.fonts.ui_small,
                            (badge.x + 5.0, badge),
                            &shown,
                            p.accent,
                            body.intersect(badge),
                        );
                    } else {
                        let val_text = attr_val.as_deref().unwrap_or("true");
                        let shown = ellipsize(frame, val_text, app.fonts.ui_small, val_room);
                        let vw = frame.measure(Font::mono(app.fonts.ui_small), &shown);
                        let vx = (x + w - vw).max(val_x);
                        mono_label(
                            frame,
                            app,
                            app.fonts.ui_small,
                            (vx, row),
                            &shown,
                            if attr_val.is_some() { p.text } else { p.text_dim },
                            body.intersect(Rect::new(val_x, row.y, val_room, row.h)),
                        );
                    }
                }
            }
            y += 22.0;
        }
        y += 6.0;
    }

    draw_section_divider(frame, &app.palette, body, y);
    y += 10.0;

    // 7. Actions row: Duplicate | Delete.
    let act_gap = 8.0;
    let act_w = ((w - act_gap) * 0.5).max(48.0);
    let enabled = sel.is_some();
    draw_insp_button(
        app,
        frame,
        Rect::new(x, y, act_w, 26.0),
        body,
        "Duplicate",
        if enabled {
            ButtonKind::Normal
        } else {
            ButtonKind::Disabled
        },
        DesignHit::DuplicateNode,
    );
    draw_insp_button(
        app,
        frame,
        Rect::new(x + act_w + act_gap, y, act_w, 26.0),
        body,
        "Delete",
        if enabled {
            ButtonKind::Danger
        } else {
            ButtonKind::Disabled
        },
        DesignHit::DeleteNode,
    );
    y += 34.0;

    // 8. Footer feedback.
    if let Some(err) = app.design.last_edit_error.clone() {
        y = draw_wrapped_note_block(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            &err,
            app.palette.error,
        );
        y += 6.0;
    } else if let Some(lbl) = app.design.last_edit_label.clone() {
        y = draw_wrapped_note_block(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            &lbl,
            app.palette.accent,
        );
        y = draw_wrapped_note_block(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            "Edit applied to buffer · ⌘Z in Code to undo",
            app.palette.text_dim,
        );
        y += 6.0;
    }

    // 9. Matched CSS Rules section.
    if !dom.matched_rules.is_empty() {
        draw_section_divider(frame, &app.palette, body, y);
        y += 10.0;
        draw_section_header(
            app,
            frame,
            body,
            Rect::new(x, y, w, 16.0),
            "MATCHED CSS RULES",
            None,
        );
        y += 20.0;

        for rule in &dom.matched_rules {
            let sel_lines = wrap_mono_lines(frame, &rule.selector, app.fonts.ui_small, w);
            for line in sel_lines {
                let row = Rect::new(x, y, w, 16.0);
                if in_body(row, body) {
                    mono_label(
                        frame,
                        app,
                        app.fonts.ui_small,
                        (x, row),
                        &line,
                        app.palette.accent,
                        body.intersect(row),
                    );
                }
                y += 16.0;
            }
            if !rule.declarations.trim().is_empty() {
                let decl_w = (w - 8.0).max(24.0);
                let decl_lines =
                    wrap_mono_lines(frame, &rule.declarations, app.fonts.ui_small, decl_w);
                for line in decl_lines {
                    let row = Rect::new(x + 8.0, y, decl_w, 15.0);
                    if in_body(row, body) {
                        mono_label(
                            frame,
                            app,
                            app.fonts.ui_small,
                            (x + 8.0, row),
                            &line,
                            app.palette.text_muted,
                            body.intersect(row),
                        );
                    }
                    y += 15.0;
                }
            }
            y += 6.0;
        }
    }

    (y + scroll - body.y) + 12.0
}

/// Draws the `Props` tab body (**BF-005**) and returns total logical content height.
fn draw_props_tab(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> f32 {
    if app.design.sub_mode != DesignSubMode::Component {
        let p = &*app.palette;
        draw_wrapped_centered_note(
            app,
            frame,
            body,
            "Switch to Component mode to test live $props().",
            p.text_muted,
        );
        return 0.0;
    }

    let dom = app.design.dom_state.clone();
    if app.design.component_props.is_empty() && dom.live_text.is_empty() {
        let p = &*app.palette;
        draw_wrapped_centered_note(app, frame, body, "No declared props found.", p.text_muted);
        return 0.0;
    }

    let scroll = app.design.inspector_scroll;
    let x = body.x + PAD;
    let w = (body.w - PAD * 2.0 - 4.0).max(60.0);
    let mut y = body.y + 10.0 - scroll;

    let props = app.design.component_props.clone();
    let prop_values = app.design.prop_values.clone();
    let small_font = Font::ui(app.fonts.ui_small);

    // Render `Label (children)` at the very top when `children` is declared or `live_text` is non-empty.
    let children_idx = props.iter().position(|p| p.name == "children");
    if children_idx.is_some() || !dom.live_text.is_empty() {
        let hdr = Rect::new(x, y, w, 18.0);
        if in_body(hdr, body) {
            let p = &*app.palette;
            let name_shown = ellipsize(frame, "Label (children)", app.fonts.ui_small, (w * 0.7).max(40.0));
            let cursor_x = ui_text_small(
                frame,
                app,
                x,
                hdr,
                &name_shown,
                p.text,
                body.intersect(hdr),
            );
            let ty_x = cursor_x + 6.0;
            let ty_room = (x + w - ty_x).max(0.0);
            if ty_room > 16.0 {
                let ty = children_idx
                    .and_then(|idx| props[idx].r#type.as_deref())
                    .unwrap_or("Snippet");
                let ty_shown = ellipsize(frame, ty, app.fonts.ui_small, ty_room);
                let tw = frame.measure(Font::mono(app.fonts.ui_small), &ty_shown);
                let right_x = (x + w - tw).max(ty_x);
                mono_label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (right_x, hdr),
                    &ty_shown,
                    p.text_dim,
                    body.intersect(Rect::new(ty_x, hdr.y, ty_room, hdr.h)),
                );
            }
        }
        y += 20.0;
        let field_id = children_idx.map_or(DesignFieldId::PropChildren, DesignFieldId::Prop);
        draw_inspector_field(app, frame, field_id, Rect::new(x, y, w, FIELD_H), body, "Label…");
        y += FIELD_H + 12.0;
    }

    for (prop_idx, prop) in props.iter().enumerate() {
        if prop.name == "children" || is_internal_prop(prop) {
            continue;
        }

        let active_val = live_prop_value(prop, &prop_values, &dom);
        let is_bool = is_boolean_prop(prop);
        let opts = if is_bool {
            None
        } else {
            live_prop_options(prop, &dom)
        };
        let show_required_dot = prop.required
            && prop.default.is_none()
            && active_val.is_none()
            && !is_bool
            && !prop
                .r#type
                .as_deref()
                .is_some_and(|t| t.contains("undefined"));

        // Prop name + true-required indicator + muted type hint.
        let hdr = Rect::new(x, y, w, 18.0);
        if in_body(hdr, body) {
            let p = &*app.palette;
            let name_shown = ellipsize(frame, &prop.name, app.fonts.ui_small, (w * 0.65).max(40.0));
            let mut cursor_x = ui_text_small(
                frame,
                app,
                x,
                hdr,
                &name_shown,
                p.text,
                body.intersect(hdr),
            );
            if show_required_dot {
                let dot = Rect::new(cursor_x + 5.0, hdr.y + (hdr.h - 5.0) * 0.5, 5.0, 5.0);
                frame.rect_clipped(dot, 2.5, p.accent, body);
                cursor_x = dot.right() + 2.0;
            }
            if let Some(ty) = prop.r#type.as_deref() {
                let ty_x = cursor_x + 6.0;
                let ty_room = (x + w - ty_x).max(0.0);
                if ty_room > 16.0 {
                    let ty_shown = ellipsize(frame, ty, app.fonts.ui_small, ty_room);
                    let tw = frame.measure(Font::mono(app.fonts.ui_small), &ty_shown);
                    let right_x = (x + w - tw).max(ty_x);
                    mono_label(
                        frame,
                        app,
                        app.fonts.ui_small,
                        (right_x, hdr),
                        &ty_shown,
                        p.text_dim,
                        body.intersect(Rect::new(ty_x, hdr.y, ty_room, hdr.h)),
                    );
                }
            }
        }
        y += 20.0;

        if is_bool {
            let on = live_prop_bool(prop, &prop_values, &dom);
            let hit = DesignHit::PropToggle(prop_idx);
            let label = if on { "true" } else { "false" };
            let pill_w = (frame.measure(small_font, label).ceil() + 44.0).min(w);
            let rect = Rect::new(x, y, pill_w, 24.0);
            if in_body(rect, body) {
                let p = &*app.palette;
                let hovered = app.pointer.hover == Hover::Design(hit);
                let border = if on { p.accent.alpha(0.55) } else { p.border };
                let bg = if on { p.selected } else { p.group_bg };
                frame.rect_clipped(rect, RADIUS_ROW, border, body);
                frame.rect_clipped(rect.inset(1.0, 1.0), RADIUS_ROW - 1.0, bg, body);
                if hovered {
                    frame.rect_clipped(rect.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.hover, body);
                }

                let track = Rect::new(rect.x + 7.0, rect.y + (rect.h - 14.0) * 0.5, 24.0, 14.0);
                frame.rect_clipped(
                    track,
                    7.0,
                    if on { p.accent } else { p.switch_off },
                    body,
                );
                let knob_x = if on {
                    track.right() - 12.0
                } else {
                    track.x + 2.0
                };
                frame.rect_clipped(
                    Rect::new(knob_x, track.y + 2.0, 10.0, 10.0),
                    5.0,
                    p.switch_knob,
                    body,
                );
                ui_text_small(
                    frame,
                    app,
                    track.right() + 7.0,
                    rect,
                    label,
                    if on { p.accent } else { p.text_muted },
                    body.intersect(rect),
                );
                let vis = rect.intersect(body);
                if vis.w > 0.0 && vis.h > 0.0 {
                    app.hits.design.push((vis, hit));
                }
            }
            y += 32.0;
        } else if let Some(opts) = opts {
            let pill_h = 22.0;
            let pill_gap = 6.0;
            let mut px = x;
            let mut py = y;
            for (opt_idx, opt) in opts.iter().enumerate() {
                let pw = (frame.measure(small_font, opt).ceil() + 16.0).min(w);
                if px > x && px + pw > x + w {
                    px = x;
                    py += pill_h + 5.0;
                }
                let active = active_val.as_deref() == Some(opt.as_str());
                draw_insp_button(
                    app,
                    frame,
                    Rect::new(px, py, pw, pill_h),
                    body,
                    opt,
                    if active {
                        ButtonKind::Active
                    } else {
                        ButtonKind::Normal
                    },
                    DesignHit::PropOption(prop_idx, opt_idx),
                );
                px += pw + pill_gap;
            }
            y = py + pill_h + 12.0;
        } else {
            let placeholder = prop.r#type.as_deref().unwrap_or("Value…");
            draw_inspector_field(
                app,
                frame,
                DesignFieldId::Prop(prop_idx),
                Rect::new(x, y, w, FIELD_H),
                body,
                placeholder,
            );
            y += FIELD_H + 12.0;
        }
    }

    (y + scroll - body.y) + 12.0
}

fn in_body(rect: Rect, body: Rect) -> bool {
    rect.bottom() > body.y && rect.y < body.bottom()
}

fn style_label(id: DesignFieldId) -> &'static str {
    match id {
        DesignFieldId::StyleWidth => "Width",
        DesignFieldId::StyleHeight => "Height",
        DesignFieldId::StylePadding => "Padding",
        DesignFieldId::StyleMargin => "Margin",
        DesignFieldId::StyleGap => "Gap",
        DesignFieldId::StyleRadius => "Radius",
        DesignFieldId::StyleOpacity => "Opacity",
        DesignFieldId::StyleColor => "Color",
        DesignFieldId::StyleBg => "Bg",
        _ => "",
    }
}

fn draw_section_divider(frame: &mut Frame<'_>, p: &Palette, body: Rect, y: f32) {
    if y >= body.y && y < body.bottom() {
        frame.rect_clipped(Rect::new(body.x, y, body.w, 1.0), 0.0, p.border, body);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Normal,
    Active,
    Disabled,
    Danger,
}

fn draw_section_header(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    row: Rect,
    title: &str,
    badge: Option<&str>,
) {
    if !in_body(row, body) {
        return;
    }
    let p = &*app.palette;
    ui_text_small(
        frame,
        app,
        row.x,
        row,
        title,
        p.text_muted,
        body.intersect(row),
    );
    if let Some(badge_text) = badge {
        let bw = frame.measure(Font::ui(app.fonts.ui_small), badge_text).ceil() + 10.0;
        let brect = Rect::new(row.right() - bw, row.y, bw, row.h);
        frame.rect_clipped(brect, 4.0, p.group_bg, body);
        ui_text_small(
            frame,
            app,
            brect.x + 5.0,
            brect,
            badge_text,
            p.text_dim,
            body.intersect(brect),
        );
    }
}

fn draw_inspector_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    id: DesignFieldId,
    rect: Rect,
    body: Rect,
    placeholder: &str,
) {
    if !in_body(rect, body) {
        return;
    }
    let p = &*app.palette;
    let focused = app.focus == Focus::DesignField(id);
    let border = if focused { p.accent } else { p.border };
    frame.rect_clipped(rect, 3.0, border, body);
    frame.surface_clipped(rect.inset(1.0, 1.0), 2.0, p.group_bg, body);

    if let Some(slot) = app.design.fields.get_mut(id) {
        let mut field = std::mem::take(slot);
        let inner = rect.inset(6.0, 2.0);
        let caret = frame.within(body, |frame| {
            draw_form_field(app, frame, inner, &mut field, placeholder, focused)
        });
        if let Some(slot) = app.design.fields.get_mut(id) {
            *slot = field;
        }
        if let Some(c) = caret {
            app.ime.cursor = Some(c);
        }
    }

    let hit_rect = rect.intersect(body);
    if hit_rect.w > 0.0 && hit_rect.h > 0.0 {
        app.hits.design.push((hit_rect, DesignHit::Field(id)));
    }
}

fn draw_insp_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    body: Rect,
    label: &str,
    kind: ButtonKind,
    hit: DesignHit,
) {
    if !in_body(rect, body) {
        return;
    }
    let p = &*app.palette;
    let enabled = kind != ButtonKind::Disabled;
    let hovered = enabled && app.pointer.hover == Hover::Design(hit);
    let (border, fill, ink) = match kind {
        ButtonKind::Disabled => (p.border.alpha(0.5), p.group_bg, p.text_dim),
        ButtonKind::Danger if hovered => (p.error.alpha(0.65), p.error.alpha(0.16), p.error),
        ButtonKind::Danger => (p.border, p.group_bg, p.error.alpha(0.85)),
        ButtonKind::Active => (p.accent.alpha(0.55), p.selected, p.accent),
        ButtonKind::Normal if hovered => (p.border, p.hover, p.text),
        ButtonKind::Normal => (p.border, p.group_bg, p.text_muted),
    };
    frame.rect_clipped(rect, RADIUS_ROW, border, body);
    frame.rect_clipped(rect.inset(1.0, 1.0), RADIUS_ROW - 1.0, fill, body);
    let shown = ellipsize(frame, label, app.fonts.ui_small, (rect.w - 10.0).max(8.0));
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &shown);
    let tx = rect.x + ((rect.w - tw) * 0.5).max(5.0);
    ui_text_small(frame, app, tx, rect, &shown, ink, body.intersect(rect));
    if enabled {
        let vis = rect.intersect(body);
        if vis.w > 0.0 && vis.h > 0.0 {
            app.hits.design.push((vis, hit));
        }
    }
}

fn draw_oklch_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    body: Rect,
    label: &str,
    swatch: Color,
    hit: DesignHit,
) {
    if !in_body(rect, body) {
        return;
    }
    let p = &*app.palette;
    let hovered = app.pointer.hover == Hover::Design(hit);
    frame.rect_clipped(rect, RADIUS_ROW, p.border, body);
    frame.rect_clipped(
        rect.inset(1.0, 1.0),
        RADIUS_ROW - 1.0,
        if hovered { p.hover } else { p.group_bg },
        body,
    );

    let dot_d = 10.0;
    let text_max = (rect.w - dot_d - 22.0).max(8.0);
    let shown = ellipsize(frame, label, app.fonts.ui_small, text_max);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &shown);
    let total_w = dot_d + 6.0 + tw;
    let start_x = rect.x + ((rect.w - total_w) * 0.5).max(6.0);
    let dot_rect = Rect::new(start_x, rect.y + (rect.h - dot_d) * 0.5, dot_d, dot_d);
    frame.rect_clipped(dot_rect, dot_d * 0.5, p.border, body);
    frame.rect_clipped(dot_rect.inset(1.0, 1.0), (dot_d - 2.0) * 0.5, swatch, body);
    ui_text_small(
        frame,
        app,
        dot_rect.right() + 6.0,
        rect,
        &shown,
        if hovered { p.text } else { p.text_muted },
        body.intersect(rect),
    );
    let vis = rect.intersect(body);
    if vis.w > 0.0 && vis.h > 0.0 {
        app.hits.design.push((vis, hit));
    }
}

fn draw_wrapped_note_block(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    origin: Rect,
    text: &str,
    color: Color,
) -> f32 {
    let mut y = origin.y;
    let lines = wrap_lines(frame, text, app.fonts.ui_small, origin.w);
    for line in lines {
        let row = Rect::new(origin.x, y, origin.w, origin.h);
        if in_body(row, body) {
            ui_text_small(frame, app, origin.x, row, &line, color, body.intersect(row));
        }
        y += origin.h;
    }
    y
}

fn merge_design_attributes(
    ins: Option<&meru_design::InspectResult>,
    dom: &crate::app::design::LiveDomState,
) -> (Vec<(String, Option<String>, bool)>, bool) {
    let mut attrs: Vec<(String, Option<String>, bool)> = ins
        .map(|i| {
            i.attrs
                .iter()
                .filter_map(|a| {
                    let attr_name = a.get("name").and_then(|v| v.as_str())?.to_owned();
                    let attr_val = a
                        .get("value")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned);
                    let dynamic = a
                        .get("dynamic")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    Some((attr_name, attr_val, dynamic))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut has_live_attrs = false;
    for (k, v) in &dom.live_attrs {
        if matches!(
            k.as_str(),
            "data-fs" | "data-fsi" | "data-fsu" | "data-fs-index" | "class" | "style"
        ) {
            continue;
        }
        has_live_attrs = true;
        if let Some((_, existing_val, is_dyn)) = attrs.iter_mut().find(|(ak, _, _)| ak == k) {
            if *is_dyn {
                let ast_expr = existing_val.as_deref().unwrap_or("expr");
                *existing_val = Some(format!("{v}  ({ast_expr})"));
                *is_dyn = false;
            }
        } else {
            attrs.push((k.clone(), Some(v.clone()), false));
        }
    }
    (attrs, has_live_attrs)
}

fn wrap_mono_lines(
    frame: &mut Frame<'_>,
    text: &str,
    font_size: f32,
    max_w: f32,
) -> Vec<String> {
    wrap_lines_with(frame, Font::mono(font_size), text, max_w)
}

#[cfg(test)]
mod tests {
    use super::merge_design_attributes;
    use crate::app::design::LiveDomState;
    use meru_design::InspectResult;

    #[test]
    fn merge_design_attributes_deduplicates_dynamic_ast_and_live_attrs() {
        let ins = InspectResult {
            kind: "element".to_owned(),
            name: "button".to_owned(),
            line: 1,
            col: 1,
            classes: None,
            classes_dynamic: false,
            classes_locked: false,
            attrs: vec![
                serde_json::json!({ "name": "data-variant", "value": "variant", "dynamic": true }),
                serde_json::json!({ "name": "type", "value": "button", "dynamic": false }),
                serde_json::json!({ "name": "data-only-ast", "value": "expr", "dynamic": true }),
            ],
            text: None,
            text_locked: false,
            can_have_children: true,
            child: None,
            prev: None,
            next: None,
            parent: None,
            extra: serde_json::Map::new(),
        };
        let mut dom = LiveDomState::default();
        dom.live_attrs
            .insert("data-variant".to_owned(), "primary".to_owned());
        dom.live_attrs
            .insert("type".to_owned(), "submit".to_owned());
        dom.live_attrs
            .insert("data-size".to_owned(), "h-lg".to_owned());

        let (rows, has_live) = merge_design_attributes(Some(&ins), &dom);
        assert!(has_live);
        assert_eq!(
            rows,
            vec![
                (
                    "data-variant".to_owned(),
                    Some("primary  (variant)".to_owned()),
                    false,
                ),
                ("type".to_owned(), Some("button".to_owned()), false),
                (
                    "data-only-ast".to_owned(),
                    Some("expr".to_owned()),
                    true,
                ),
                ("data-size".to_owned(), Some("h-lg".to_owned()), false),
            ]
        );
    }
}
