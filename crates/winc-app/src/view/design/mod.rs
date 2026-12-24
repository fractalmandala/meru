//! Native `cpui_render` views for Meru's top-bar `Code | Design` mode switch,
//! Design toolbar, Layers rail, canvas backdrop/viewport, Design Inspector, and bottom selection bar.

mod inspector;
mod layers;

use std::path::Path;

use cpui_render::{Color, Font, Frame, Rect};

use super::{
    draw_card, ellipsize, mono_label, scrollbar_thumb, ui_text, ui_text_small,
};
use crate::app::design::{
    AppMode, Breakpoint, DesignHit, DesignSide, DesignStatus, DesignSubMode, DesignTool,
};
use crate::app::{App, Hover};
use crate::theme::{Palette, RADIUS_CARD, RADIUS_ROW};

/// Draws the `Code | Design` segmented pill in the top bar (shown in both modes).
pub(in crate::view) fn draw_mode_switch(app: &mut App, frame: &mut Frame<'_>) {
    let d = app.design.layout;
    if d.mode_switch.w <= 0.0 || d.mode_switch.h <= 0.0 {
        return;
    }
    let clip = app.layout.top_bar;
    let p = &*app.palette;
    frame.rect_clipped(d.mode_switch, RADIUS_ROW, p.border, clip);
    frame.rect_clipped(d.mode_switch.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.group_bg, clip);

    for (hit, rect, text) in [
        (DesignHit::Mode(AppMode::Code), d.mode_code, "Code"),
        (DesignHit::Mode(AppMode::Design), d.mode_design, "Design"),
        // Opens the canvas window: an action, so it is never shown as the active segment.
        (DesignHit::Canvas, d.mode_canvas, "Canvas"),
    ] {
        let active = matches!(hit, DesignHit::Mode(mode) if app.design.mode == mode);
        let hovered = app.pointer.hover == Hover::Design(hit);
        if active {
            frame.rect_clipped(rect, RADIUS_ROW - 1.5, p.tab_fill, clip);
        } else if hovered {
            frame.rect_clipped(rect, RADIUS_ROW - 1.5, p.hover, clip);
        }
        let color = if active || hovered {
            p.text
        } else {
            p.text_muted
        };
        let tw = frame.measure(Font::ui(app.fonts.ui_small), text);
        let tx = rect.x + ((rect.w - tw) * 0.5).max(4.0);
        ui_text_small(frame, app, tx, rect, text, color, clip.intersect(rect));
        let visible = rect.intersect(clip);
        if visible.w > 0.0 && visible.h > 0.0 {
            app.hits.design.push((visible, hit));
        }
    }
}

/// Draws the entire Design mode center surface (toolbar, Layers rail, canvas backdrop,
/// empty/error states, framed viewport chrome, Design Inspector, and bottom selection bar).
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let dl = app.design.layout;
    if dl.toolbar.w <= 0.0 {
        return;
    }
    draw_toolbar(app, frame, dl.toolbar);
    if dl.layers_rail.w > 0.0 && dl.layers_rail.h > 0.0 {
        layers::draw_layers_rail(app, frame, dl.layers_rail);
    }
    draw_canvas(app, frame, dl.canvas, dl.viewport);
    if dl.inspector.w > 0.0 && dl.inspector.h > 0.0 {
        inspector::draw_inspector(app, frame, dl.inspector);
    }
    if dl.selection_bar.h > 0.0 {
        draw_selection_bar(app, frame, dl.selection_bar);
    } else {
        app.design.layout.open_suggested_route = None;
    }

    draw_splitter_highlights(app, frame, dl);
}

/// Draws a subtle 2px accent line along whichever Design sidebar splitter is hovered or dragged.
fn draw_splitter_highlights(
    app: &App,
    frame: &mut Frame<'_>,
    dl: crate::app::design::DesignLayout,
) {
    let p = &*app.palette;
    let clip = app.layout.editor;
    if clip.w <= 0.0 || clip.h <= 0.0 {
        return;
    }
    if app.design_splitter_active(DesignSide::Layers) {
        let line = if dl.layers_rail.w > 0.0 && dl.layers_rail.h > 0.0 {
            Rect::new(
                dl.layers_rail.right() - 1.0,
                dl.layers_rail.y,
                2.0,
                dl.layers_rail.h,
            )
        } else if dl.canvas.h > 0.0 {
            Rect::new(dl.canvas.x, dl.canvas.y, 2.0, dl.canvas.h)
        } else {
            Rect::default()
        };
        if line.w > 0.0 && line.h > 0.0 {
            frame.rect_clipped(line, 0.0, p.accent, clip);
        }
    }

    if app.design_splitter_active(DesignSide::Inspector) {
        let line = if dl.inspector.w > 0.0 && dl.inspector.h > 0.0 {
            Rect::new(dl.inspector.x, dl.inspector.y, 2.0, dl.inspector.h)
        } else if dl.canvas.h > 0.0 {
            Rect::new(dl.canvas.right() - 2.0, dl.canvas.y, 2.0, dl.canvas.h)
        } else {
            Rect::default()
        };
        if line.w > 0.0 && line.h > 0.0 {
            frame.rect_clipped(line, 0.0, p.accent, clip);
        }
    }
}

/// Pre-measured layout and colors for the right-aligned status badge.
struct StatusBadgeSpec {
    dot_color: Color,
    ink: Color,
    text: String,
    width: f32,
}

/// Measures and builds the status badge specification for `app.design.status`.
fn status_badge_spec(app: &App, frame: &mut Frame<'_>) -> StatusBadgeSpec {
    let p = &*app.palette;
    let (dot_color, text) = match &app.design.status {
        DesignStatus::Idle => (p.text_dim, "Idle".to_owned()),
        DesignStatus::Starting => (p.warning, "Starting…".to_owned()),
        DesignStatus::Live { port, .. } => (p.git_added, format!("Live :{port}")),
        DesignStatus::Error(_) => (p.error, "Error".to_owned()),
    };
    let ink = if matches!(app.design.status, DesignStatus::Error(_)) {
        p.error
    } else {
        p.text_muted
    };
    let text_w = frame.measure(Font::ui(app.fonts.ui_small), &text);
    StatusBadgeSpec {
        dot_color,
        ink,
        text,
        width: (text_w + 24.0).ceil(),
    }
}

/// Draws the Design toolbar inside the window's top bar.
fn draw_toolbar(app: &mut App, frame: &mut Frame<'_>, toolbar: Rect) {
    let badge_spec = status_badge_spec(app, frame);
    let small_font = Font::ui(app.fonts.ui_small);
    let ctrl_h = 24.0;
    let ctrl_y = toolbar.y + (toolbar.h - ctrl_h) * 0.5;
    let gap = 8.0;

    let badge_x = (toolbar.right() - badge_spec.width).max(toolbar.x);
    let insp_w = frame.measure(small_font, "Inspector").ceil() + 18.0;
    let insp_x = badge_x - gap - insp_w;
    let show_insp_btn = insp_x >= toolbar.x;
    let right_limit = if show_insp_btn {
        insp_x - gap
    } else {
        badge_x - gap
    };

    let p = &*app.palette;
    let top_bar = app.layout.top_bar;
    if top_bar.w > 0.0 && top_bar.h > 0.0 {
        frame.rect_clipped(
            Rect::new(top_bar.x, top_bar.bottom() - 1.0, top_bar.w, 1.0),
            0.0,
            p.border,
            top_bar,
        );
    }

    let mut x = toolbar.x;

    // 1. Left Layers rail toggle.
    let layers_w = frame.measure(small_font, "Layers").ceil() + 18.0;
    if x + layers_w <= right_limit {
        let layers_active = app.design.show_layers && app.design.layout.layers_rail.w > 0.0;
        let layers_rect = Rect::new(x, ctrl_y, layers_w, ctrl_h);
        draw_pill_button(
            app,
            frame,
            layers_rect,
            toolbar,
            "Layers",
            layers_active,
            DesignHit::ToggleLayers,
        );
        x = layers_rect.right() + gap;
    }

    // 2. Page | Component segmented toggle.
    let page_w = frame.measure(small_font, "Page").ceil() + 16.0;
    let comp_w = frame.measure(small_font, "Component").ceil() + 16.0;
    let sub_w = page_w + comp_w + 4.0;
    if x + sub_w <= right_limit {
        let sub_group = Rect::new(x, ctrl_y, sub_w, ctrl_h);
        draw_segmented_group(
            app,
            frame,
            sub_group,
            toolbar,
            &[
                (
                    "Page",
                    app.design.sub_mode == DesignSubMode::Page,
                    DesignHit::SubMode(DesignSubMode::Page),
                    page_w,
                ),
                (
                    "Component",
                    app.design.sub_mode == DesignSubMode::Component,
                    DesignHit::SubMode(DesignSubMode::Component),
                    comp_w,
                ),
            ],
        );
        x = sub_group.right() + gap;
    }

    // 3. Active route / component selector pill.
    let target_name = match app.design.sub_mode {
        DesignSubMode::Page => app.design.active_route.as_str(),
        DesignSubMode::Component => app
            .design
            .active_component
            .as_deref()
            .and_then(|rel| Path::new(rel).file_name().and_then(|n| n.to_str()))
            .unwrap_or("No component"),
    };
    let target_label = format!("{target_name} ▾");
    let avail = right_limit - x;
    if avail >= 56.0 {
        let max_selector_w = 180.0_f32.min(avail);
        let measured = frame.measure(small_font, &target_label).ceil() + 22.0;
        let selector_w = measured.clamp(56.0_f32.min(max_selector_w), max_selector_w);
        if x + selector_w <= right_limit {
            let selector_rect = Rect::new(x, ctrl_y, selector_w, ctrl_h);
            draw_pill_button(
                app,
                frame,
                selector_rect,
                toolbar,
                &target_label,
                false,
                DesignHit::TargetSelector,
            );
            x = selector_rect.right() + gap;
        }
    }

    // 4. Breakpoint segmented pills: Fit | 1280 | 768 | 390.
    let bp_items: Vec<_> = Breakpoint::ALL
        .iter()
        .map(|&bp| {
            let w = (frame.measure(small_font, bp.label()).ceil() + 14.0).max(34.0);
            (
                bp.label(),
                app.design.breakpoint == bp,
                DesignHit::Breakpoint(bp),
                w,
            )
        })
        .collect();
    let bp_w: f32 = bp_items.iter().map(|item| item.3).sum::<f32>() + 4.0;
    if x + bp_w <= right_limit {
        let bp_group = Rect::new(x, ctrl_y, bp_w, ctrl_h);
        draw_segmented_group(app, frame, bp_group, toolbar, &bp_items);
        x = bp_group.right() + gap;
    }

    // 5. Select | Interact tool toggle.
    let sel_w = frame.measure(small_font, DesignTool::Select.label()).ceil() + 16.0;
    let int_w = frame.measure(small_font, DesignTool::Preview.label()).ceil() + 16.0;
    let tool_w = sel_w + int_w + 4.0;
    if x + tool_w <= right_limit {
        let tool_group = Rect::new(x, ctrl_y, tool_w, ctrl_h);
        draw_segmented_group(
            app,
            frame,
            tool_group,
            toolbar,
            &[
                (
                    DesignTool::Select.label(),
                    app.design.tool == DesignTool::Select,
                    DesignHit::Tool(DesignTool::Select),
                    sel_w,
                ),
                (
                    DesignTool::Preview.label(),
                    app.design.tool == DesignTool::Preview,
                    DesignHit::Tool(DesignTool::Preview),
                    int_w,
                ),
            ],
        );
        x = tool_group.right() + gap;
    }

    // 6. Reload button.
    let reload_w = frame.measure(small_font, "Reload").ceil() + 18.0;
    if x + reload_w <= right_limit {
        let reload_rect = Rect::new(x, ctrl_y, reload_w, ctrl_h);
        draw_pill_button(
            app,
            frame,
            reload_rect,
            toolbar,
            "Reload",
            false,
            DesignHit::Reload,
        );
    }

    // 7. Right-aligned Inspector toggle (beside status badge).
    if show_insp_btn {
        let insp_active = app.design.show_inspector && app.design.layout.inspector.w > 0.0;
        let insp_rect = Rect::new(insp_x, ctrl_y, insp_w, ctrl_h);
        draw_pill_button(
            app,
            frame,
            insp_rect,
            toolbar,
            "Inspector",
            insp_active,
            DesignHit::ToggleInspector,
        );
    }

    // 8. Right-aligned status badge.
    draw_status_badge(app, frame, toolbar, badge_x, ctrl_y, ctrl_h, &badge_spec);
}

/// Draws the right-aligned daemon/dev-server status badge inside the toolbar.
fn draw_status_badge(
    app: &App,
    frame: &mut Frame<'_>,
    toolbar: Rect,
    badge_x: f32,
    y: f32,
    h: f32,
    spec: &StatusBadgeSpec,
) {
    let p = &*app.palette;
    let badge = Rect::new(badge_x, y, spec.width, h);
    frame.rect_clipped(badge, RADIUS_ROW, p.group_bg, toolbar);
    let dot_r = 6.0;
    let dot = Rect::new(badge.x + 8.0, badge.y + (badge.h - dot_r) * 0.5, dot_r, dot_r);
    frame.rect_clipped(dot, dot_r * 0.5, spec.dot_color, toolbar);
    ui_text_small(
        frame,
        app,
        dot.right() + 6.0,
        badge,
        &spec.text,
        spec.ink,
        toolbar,
    );
}

/// Draws the canvas backdrop, framed viewport border/label, or centered empty/error state.
fn draw_canvas(app: &mut App, frame: &mut Frame<'_>, canvas: Rect, viewport: Rect) {
    if canvas.w <= 0.0 || canvas.h <= 0.0 {
        return;
    }
    let p = &*app.palette;
    frame.rect_clipped(canvas, 0.0, p.group_bg, canvas);

    if let Some((heading, detail, can_retry)) = app.design_empty_state() {
        draw_empty_card(app, frame, canvas, heading, &detail, can_retry);
        return;
    }

    if viewport.w <= 0.0 || viewport.h <= 0.0 {
        return;
    }

    // Draw framed device label above non-Fit viewports.
    if let Some(label_text) = app.design.breakpoint.frame_label() {
        let tw = frame.measure(Font::ui(app.fonts.ui_small), label_text);
        let label_row = Rect::new(
            viewport.x + (viewport.w - tw) * 0.5,
            (viewport.y - 22.0).max(canvas.y + 2.0),
            tw + 8.0,
            18.0,
        );
        ui_text_small(
            frame,
            app,
            label_row.x,
            label_row,
            label_text,
            p.text_muted,
            canvas,
        );
    }

    // Draw a subtle border around the viewport container.
    let frame_outer = viewport.inset(-1.0, -1.0).intersect(canvas);
    frame.rect_clipped(frame_outer, 4.0, p.border, canvas);
    frame.rect_clipped(viewport, 3.0, p.editor_bg, canvas);
}

/// Draws a centered card inside `canvas` explaining why the live surface isn't shown yet.
fn draw_empty_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    canvas: Rect,
    heading: &str,
    detail: &str,
    can_retry: bool,
) {
    let p = &*app.palette;
    let card_w = 420.0_f32.min((canvas.w - 32.0).max(180.0));
    let card_h = if can_retry { 132.0 } else { 96.0 };
    if canvas.w < 120.0 || canvas.h < 80.0 {
        return;
    }
    let card = Rect::new(
        (canvas.x + (canvas.w - card_w) * 0.5).round(),
        (canvas.y + (canvas.h - card_h) * 0.5).round(),
        card_w,
        card_h,
    );
    draw_card(frame, p, card, RADIUS_CARD, p.editor_bg);

    let inner_x = card.x + 20.0;
    let inner_w = (card.w - 40.0).max(40.0);
    let title_row = Rect::new(inner_x, card.y + 18.0, inner_w, 22.0);
    let heading_shown = ellipsize(frame, heading, app.fonts.ui, inner_w);
    ui_text(frame, app, inner_x, title_row, &heading_shown, p.text, card);

    let detail_row = Rect::new(inner_x, title_row.bottom() + 4.0, inner_w, 20.0);
    let detail_shown = ellipsize(frame, detail, app.fonts.ui_small, inner_w);
    let detail_color = if app.design.has_error() {
        p.error
    } else {
        p.text_muted
    };
    ui_text_small(
        frame,
        app,
        inner_x,
        detail_row,
        &detail_shown,
        detail_color,
        card,
    );

    if can_retry {
        let btn_w = 78.0;
        let btn_h = 26.0;
        let btn = Rect::new(inner_x, detail_row.bottom() + 14.0, btn_w, btn_h);
        let hovered = app.pointer.hover == Hover::Design(DesignHit::Retry);
        let fill = if hovered {
            p.accent
        } else {
            p.accent_fill
        };
        frame.rect_clipped(btn, RADIUS_ROW, fill, card);
        let tw = frame.measure(Font::ui(app.fonts.ui_small), "Retry");
        ui_text_small(
            frame,
            app,
            btn.x + (btn.w - tw) * 0.5,
            btn,
            "Retry",
            p.text_on_accent,
            btn,
        );
        let visible = btn.intersect(canvas);
        if visible.w > 0.0 && visible.h > 0.0 {
            app.hits.design.push((visible, DesignHit::Retry));
        }
    }
}

/// Draws the bottom bar for element selection, harness mount errors, or auto-wrap status.
fn draw_selection_bar(app: &mut App, frame: &mut Frame<'_>, bar: Rect) {
    app.design.layout.open_suggested_route = None;
    let p = &*app.palette;
    frame.rect_clipped(bar, 0.0, p.editor_bg, bar);
    frame.rect_clipped(Rect::new(bar.x, bar.y, bar.w, 1.0), 0.0, p.border, bar);

    if let Some(sel) = app.design.selected_ref.clone() {
        let mut x = bar.x + 10.0;
        let tag_text = format!("<{}>", sel.tag);
        let tag_w = frame.measure(Font::mono(app.fonts.ui_small), &tag_text) + 12.0;
        let tag_rect = Rect::new(x, bar.y + 4.0, tag_w, bar.h - 8.0);
        frame.rect_clipped(tag_rect, 4.0, p.selected, bar);
        mono_label(
            frame,
            app,
            app.fonts.ui_small,
            (tag_rect.x + 6.0, tag_rect),
            &tag_text,
            p.accent,
            tag_rect,
        );
        x = tag_rect.right() + 10.0;

        let jump_w = 96.0;
        let interact_pill_w = if app.design.tool == DesignTool::Preview {
            frame.measure(Font::ui(app.fonts.ui_small), "Interact").ceil() + 16.0
        } else {
            0.0
        };
        let jump_rect = Rect::new(
            (bar.right() - 10.0 - jump_w).max(x + 8.0),
            bar.y + 3.0,
            jump_w,
            bar.h - 6.0,
        );
        let right_edge = if interact_pill_w > 0.0 {
            let pill_x = jump_rect.x - 8.0 - interact_pill_w;
            if pill_x > x + 28.0 {
                let pill_rect = Rect::new(pill_x, bar.y + 4.0, interact_pill_w, bar.h - 8.0);
                frame.rect_clipped(pill_rect, RADIUS_ROW, p.selected, bar);
                ui_text_small(
                    frame,
                    app,
                    pill_rect.x + 8.0,
                    pill_rect,
                    "Interact",
                    p.accent,
                    pill_rect,
                );
                pill_rect.x
            } else {
                jump_rect.x
            }
        } else {
            jump_rect.x
        };

        let loc_room = (right_edge - x - 10.0).max(0.0);
        if loc_room > 20.0 {
            let loc_text = if let Some(root) = &app.design.wrapped_by {
                format!("{}:{}:{} · via {root}", sel.file, sel.line, sel.col)
            } else {
                format!("{}:{}:{}", sel.file, sel.line, sel.col)
            };
            let loc_shown = ellipsize(frame, &loc_text, app.fonts.ui_small, loc_room);
            mono_label(
                frame,
                app,
                app.fonts.ui_small,
                (x, bar),
                &loc_shown,
                p.text_muted,
                Rect::new(x, bar.y, loc_room, bar.h),
            );
        }

        let hovered = app.pointer.hover == Hover::Design(DesignHit::JumpToCode);
        let fill = if hovered { p.accent } else { p.accent_fill };
        frame.rect_clipped(jump_rect, RADIUS_ROW, fill, bar);
        let tw = frame.measure(Font::ui(app.fonts.ui_small), "Jump to Code");
        ui_text_small(
            frame,
            app,
            jump_rect.x + (jump_rect.w - tw) * 0.5,
            jump_rect,
            "Jump to Code",
            p.text_on_accent,
            jump_rect,
        );
        app.hits.design.push((jump_rect, DesignHit::JumpToCode));
        return;
    }

    if let Some(err) = app.design.harness_error.clone() {
        let dot_r = 6.0;
        let dot = Rect::new(bar.x + 10.0, bar.y + (bar.h - dot_r) * 0.5, dot_r, dot_r);
        let dot_color = if err.missing_context.is_some() {
            p.warning
        } else {
            p.error
        };
        frame.rect_clipped(dot, dot_r * 0.5, dot_color, bar);
        let msg_x = dot.right() + 8.0;

        let msg_text = if let Some(ctx) = &err.missing_context {
            let from_parent = err
                .suggested_parent
                .as_deref()
                .map_or_else(String::new, |parent| format!(" (from {parent})"));
            format!("Needs context \"{ctx}\"{from_parent} — cannot render standalone")
        } else {
            err.message.split_whitespace().collect::<Vec<_>>().join(" ")
        };

        let mut msg_right = bar.right() - 10.0;
        if let Some(route) = &err.suggested_route {
            let btn_label = format!("Open {route} in Page Mode");
            let max_btn_w = (bar.right() - 10.0 - msg_x - 40.0).max(80.0);
            let measured_w = frame.measure(Font::ui(app.fonts.ui_small), &btn_label) + 16.0;
            let btn_w = measured_w.min(max_btn_w);
            let btn_rect = Rect::new(
                (bar.right() - 10.0 - btn_w).max(msg_x + 8.0),
                bar.y + 3.0,
                btn_w,
                bar.h - 6.0,
            );
            msg_right = btn_rect.x - 10.0;

            let hovered = app.pointer.hover == Hover::Design(DesignHit::OpenSuggestedRoute);
            let fill = if hovered { p.accent } else { p.accent_fill };
            frame.rect_clipped(btn_rect, RADIUS_ROW, fill, bar);
            let shown_btn = ellipsize(
                frame,
                &btn_label,
                app.fonts.ui_small,
                (btn_rect.w - 12.0).max(8.0),
            );
            let tw = frame.measure(Font::ui(app.fonts.ui_small), &shown_btn);
            ui_text_small(
                frame,
                app,
                btn_rect.x + (btn_rect.w - tw) * 0.5,
                btn_rect,
                &shown_btn,
                p.text_on_accent,
                btn_rect,
            );
            app.design.layout.open_suggested_route = Some(btn_rect);
            app.hits
                .design
                .push((btn_rect, DesignHit::OpenSuggestedRoute));
        }

        let msg_room = (msg_right - msg_x).max(0.0);
        if msg_room > 20.0 {
            let msg_shown = ellipsize(frame, &msg_text, app.fonts.ui_small, msg_room);
            let msg_color = if err.missing_context.is_some() {
                p.warning
            } else {
                p.error
            };
            ui_text_small(
                frame,
                app,
                msg_x,
                bar,
                &msg_shown,
                msg_color,
                Rect::new(msg_x, bar.y, msg_room, bar.h),
            );
        }
        return;
    }

    if let Some(root) = app.design.wrapped_by.clone() {
        let msg_x = bar.x + 10.0;
        let msg_room = (bar.right() - 10.0 - msg_x).max(0.0);
        if msg_room > 20.0 {
            let msg = if app.design.tool == DesignTool::Preview {
                format!(
                    "Interact mode — clicks pass directly to the live component · Auto-wrapped in {root}"
                )
            } else {
                format!("Auto-wrapped in {root}")
            };
            let msg_shown = ellipsize(frame, &msg, app.fonts.ui_small, msg_room);
            ui_text_small(
                frame,
                app,
                msg_x,
                bar,
                &msg_shown,
                p.text_muted,
                Rect::new(msg_x, bar.y, msg_room, bar.h),
            );
        }
        return;
    }

    if app.design.tool == DesignTool::Preview {
        let dot_r = 6.0;
        let dot = Rect::new(bar.x + 10.0, bar.y + (bar.h - dot_r) * 0.5, dot_r, dot_r);
        frame.rect_clipped(dot, dot_r * 0.5, p.accent, bar);
        let msg_x = dot.right() + 8.0;
        let msg_room = (bar.right() - 10.0 - msg_x).max(0.0);
        if msg_room > 20.0 {
            let msg_shown = ellipsize(
                frame,
                "Interact mode — clicks pass directly to the live component",
                app.fonts.ui_small,
                msg_room,
            );
            ui_text_small(
                frame,
                app,
                msg_x,
                bar,
                &msg_shown,
                p.text_muted,
                Rect::new(msg_x, bar.y, msg_room, bar.h),
            );
        }
    }
}

/// Draws a bordered segmented pill group and registers each segment's hit rect.
pub(super) fn draw_segmented_group(
    app: &mut App,
    frame: &mut Frame<'_>,
    group: Rect,
    clip: Rect,
    items: &[(&str, bool, DesignHit, f32)],
) {
    let p = &*app.palette;
    frame.rect_clipped(group, RADIUS_ROW, p.border, clip);
    frame.rect_clipped(group.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.group_bg, clip);

    let mut x = group.x + 2.0;
    let y = group.y + 2.0;
    let h = (group.h - 4.0).max(0.0);
    for &(text, active, hit, w) in items {
        let seg = Rect::new(x, y, w, h);
        let hovered = app.pointer.hover == Hover::Design(hit);
        if active {
            frame.rect_clipped(seg, RADIUS_ROW - 1.5, p.tab_fill, clip);
        } else if hovered {
            frame.rect_clipped(seg, RADIUS_ROW - 1.5, p.hover, clip);
        }
        let color = if active || hovered {
            p.text
        } else {
            p.text_muted
        };
        let tw = frame.measure(Font::ui(app.fonts.ui_small), text);
        ui_text_small(
            frame,
            app,
            seg.x + ((seg.w - tw) * 0.5).max(3.0),
            seg,
            text,
            color,
            clip.intersect(seg),
        );
        let visible = seg.intersect(clip);
        if visible.w > 0.0 && visible.h > 0.0 {
            app.hits.design.push((visible, hit));
        }
        x += w;
    }
}

/// Draws a single pill button with subtle border, active accent tint, and hover fill.
pub(super) fn draw_pill_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    text: &str,
    active: bool,
    hit: DesignHit,
) {
    let p = &*app.palette;
    let hovered = app.pointer.hover == Hover::Design(hit);
    let border = if active {
        p.accent.alpha(0.55)
    } else {
        p.border
    };
    let bg = if active { p.selected } else { p.group_bg };
    frame.rect_clipped(rect, RADIUS_ROW, border, clip);
    frame.rect_clipped(rect.inset(1.0, 1.0), RADIUS_ROW - 1.0, bg, clip);
    if hovered {
        frame.rect_clipped(rect.inset(1.0, 1.0), RADIUS_ROW - 1.0, p.hover, clip);
    }
    let inner_w = (rect.w - 12.0).max(8.0);
    let shown = ellipsize(frame, text, app.fonts.ui_small, inner_w);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &shown);
    let tx = rect.x + ((rect.w - tw) * 0.5).max(6.0);
    let color = if active {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, tx, rect, &shown, color, clip.intersect(rect));
    let visible = rect.intersect(clip);
    if visible.w > 0.0 && visible.h > 0.0 {
        app.hits.design.push((visible, hit));
    }
}

/// Word-wraps `text` to fit within `max_w` using `font`.
pub(super) fn wrap_lines_with(
    frame: &mut Frame<'_>,
    font: Font,
    text: &str,
    max_w: f32,
) -> Vec<String> {
    let max_w = max_w.max(24.0);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if frame.measure(font, &candidate) <= max_w {
            current = candidate;
        } else {
            if !current.is_empty() {
                lines.push(current);
                current = String::new();
            }
            if frame.measure(font, word) <= max_w {
                current = word.to_owned();
            } else {
                for ch in word.chars() {
                    let mut next = current.clone();
                    next.push(ch);
                    if !current.is_empty() && frame.measure(font, &next) > max_w {
                        lines.push(current);
                        current = String::new();
                    }
                    current.push(ch);
                }
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Word-wraps `text` to fit within `max_w` using `Font::ui(font_size)`.
pub(super) fn wrap_lines(
    frame: &mut Frame<'_>,
    text: &str,
    font_size: f32,
    max_w: f32,
) -> Vec<String> {
    wrap_lines_with(frame, Font::ui(font_size), text, max_w)
}

/// Draws a centered, word-wrapped muted note inside `body`.
pub(super) fn draw_wrapped_centered_note(
    app: &App,
    frame: &mut Frame<'_>,
    body: Rect,
    text: &str,
    color: Color,
) {
    if body.w < 40.0 || body.h < 24.0 {
        return;
    }
    let max_w = (body.w - 32.0).max(32.0);
    let lines = wrap_lines(frame, text, app.fonts.ui_small, max_w);
    if lines.is_empty() {
        return;
    }
    let row_h = 18.0;
    let total_h = lines.len() as f32 * row_h;
    let start_y = (body.y + (body.h - total_h) * 0.45).max(body.y + 16.0);
    let font = Font::ui(app.fonts.ui_small);
    for (idx, line) in lines.iter().enumerate() {
        let row = Rect::new(body.x + 12.0, start_y + idx as f32 * row_h, body.w - 24.0, row_h);
        if row.bottom() <= body.y || row.y >= body.bottom() {
            continue;
        }
        let lw = frame.measure(font, line);
        let lx = row.x + ((row.w - lw) * 0.5).max(0.0);
        ui_text_small(frame, app, lx, row, line, color, body);
    }
}

/// Draws a thin vertical scrollbar along the right edge of `viewport`.
pub(super) fn draw_thin_scrollbar(
    frame: &mut Frame<'_>,
    p: &Palette,
    viewport: Rect,
    scroll: f32,
    content_h: f32,
) {
    if content_h <= viewport.h + 1.0 || viewport.h < 16.0 {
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
