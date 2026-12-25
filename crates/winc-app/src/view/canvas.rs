//! Native `cpui_render` view for the Meru Canvas window (sprint 007, piece A):
//! the design surface (frames, shapes, text from the taken layout boxes) and
//! the inspector panel on the right. Drawn from
//! [`CanvasUi`](crate::app::canvas_ui::CanvasUi); this module also records the
//! screen rects of the canvas area, the inspector fields, the Retry button and
//! the Export Svelte button back into the state, so hit-testing uses the same
//! geometry as painting.

use cpui_render::{Color, Font, Frame, Rect, StrokeStyle};
use meru_canvas_css::color::Rgba;

use crate::app::canvas::Look;
use crate::app::canvas_ui::{CanvasUi, InspectorField, PaintKind, selection_handle};

const INSPECTOR_W: f32 = 248.0;
const FIELD_LABEL_H: f32 = 14.0;
const FIELD_H: f32 = 24.0;
const FIELD_GAP: f32 = 10.0;

/// Byte index of character `idx` in `text` (clamped to the end).
fn byte_of(text: &str, idx: usize) -> usize {
    text.char_indices().nth(idx).map_or(text.len(), |(b, _)| b)
}

/// Draws one inspector field's text: the selection highlight and the caret while focused, with
/// horizontal scroll that keeps the caret visible.
fn draw_field_text(
    ui: &mut CanvasUi,
    look: &Look,
    frame: &mut Frame<'_>,
    field: InspectorField,
    input: &Rect,
    value: &str,
) {
    let font = Font::ui(look.ui);
    let inner_w = (input.w - 12.0).max(0.0);
    let focused = ui.focused_field == Some(field);
    let caret = if focused {
        ui.caret.min(value.chars().count())
    } else {
        0
    };
    // Prefix widths per character index: widths[i] is the width of the first i characters.
    let mut widths: Vec<f32> = vec![0.0];
    for c in value.chars() {
        let w = frame.measure(font, &c.to_string());
        widths.push(widths.last().copied().unwrap_or(0.0) + w);
    }
    let width_of = |idx: usize| widths.get(idx).copied().unwrap_or(0.0);
    let mut scroll = if focused {
        ui.field_scroll.get(&field).copied().unwrap_or(0.0)
    } else {
        0.0
    };
    if focused {
        let caret_w = width_of(caret);
        if caret_w < scroll {
            scroll = caret_w;
        } else if caret_w > scroll + inner_w {
            scroll = caret_w - inner_w;
        }
        ui.field_scroll.insert(field, scroll);
    }
    // First visible character: the first whose end lies past the scroll offset.
    let mut start = value.chars().count();
    for i in 0..value.chars().count() {
        if width_of(i + 1) > scroll {
            start = i;
            break;
        }
    }
    let text_x = input.x + 6.0;
    let width_to = |idx: usize| {
        if idx <= start {
            0.0
        } else {
            width_of(idx) - width_of(start)
        }
    };
    let selection = if focused { ui.selection_range() } else { None };
    if let Some((lo, hi)) = selection {
        let x0 = text_x + width_to(lo) - scroll;
        let x1 = text_x + width_to(hi) - scroll;
        let sel = Rect::new(
            x0.max(input.x),
            input.y + 2.0,
            (x1 - x0).max(1.0),
            FIELD_H - 4.0,
        );
        frame.rect_clipped(sel, 2.0, look.accent, *input);
    }
    let visible = &value[byte_of(value, start)..];
    frame.text(
        font,
        (text_x - scroll, input.y + 16.0),
        visible,
        look.text,
        *input,
    );
    if let Some((lo, hi)) = selection {
        let sel_text = &value[byte_of(value, lo)..byte_of(value, hi)];
        frame.text(
            font,
            (text_x + width_to(lo) - scroll, input.y + 16.0),
            sel_text,
            Color::hex(0xffffff),
            *input,
        );
    }
    if focused {
        let caret_x = text_x + width_to(caret) - scroll;
        frame.rect_clipped(
            Rect::new(caret_x, input.y + 4.0, 1.5, FIELD_H - 8.0),
            0.0,
            look.text,
            *input,
        );
    }
}

/// A CSS colour as a CPUI colour.
fn col(c: Rgba) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Draws one frame of the native Canvas window into `frame` (`size` is the
/// window's logical size). Records hit rects into `ui`.
pub(crate) fn draw(ui: &mut CanvasUi, look: &Look, frame: &mut Frame<'_>, size: (f32, f32)) {
    let (w, h) = size;
    let whole = Rect::new(0.0, 0.0, w, h);
    frame.rect(whole, look.bg);

    let inspector_w = INSPECTOR_W.min(w * 0.4);
    let canvas_rect = Rect::new(0.0, 0.0, (w - inspector_w).max(0.0), h);
    ui.canvas_rect = canvas_rect;
    ui.field_rects.clear();
    ui.retry_rect = None;
    ui.export_rect = None;
    ui.new_frame_rect = None;

    let canvas_bg = if look.dark {
        Color::hex(0x2b2d30)
    } else {
        Color::hex(0xe9eaec)
    };
    frame.rect_clipped(canvas_rect, 0.0, canvas_bg, whole);

    draw_surface(ui, look, frame, canvas_rect);
    draw_inspector(
        ui,
        look,
        frame,
        Rect::new(canvas_rect.right(), 0.0, inspector_w, h),
    );
    if look.probe
        && let Some(probe) = crate::app::design_probe::of_canvas(ui, ui.pointer.0, ui.pointer.1)
    {
        super::design_probe::draw_card(
            frame,
            probe,
            ui.pointer,
            whole,
            super::design_probe::Ink {
                bg: look.bg,
                text: look.text,
                muted: look.muted,
                border: look.border,
                ui: look.ui_small,
            },
        );
    }
}

fn draw_surface(ui: &CanvasUi, look: &Look, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let origin = (area.x, area.y);
    let camera = ui.camera;

    // The page box.
    let page = camera.to_screen(origin, [0.0, 0.0, ui.page_size.0, ui.page_size.1]);
    frame.rect_clipped(
        page,
        0.0,
        if look.dark {
            Color::hex(0x3a3d42)
        } else {
            Color::hex(0xffffff)
        },
        area,
    );
    frame.stroke_rounded(page, 0.0, StrokeStyle::new(1.0), look.border, area);

    for b in &ui.boxes {
        let rect = camera.to_screen(origin, b.rect).intersect(area);
        if rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let radius = (b.radius * camera.zoom).min(rect.w / 2.0).min(rect.h / 2.0);
        if let Some(bg) = b.bg {
            frame.rect_clipped(rect, radius, col(bg), area);
        }
        if let Some((border, bw)) = b.border {
            frame.stroke_rounded(
                rect,
                radius,
                StrokeStyle::new((bw * camera.zoom).max(0.5)),
                col(border),
                area,
            );
        }
        match &b.kind {
            PaintKind::Text(text) => {
                let size = (b.font_size * camera.zoom).max(1.0);
                let mut baseline = rect.y + size * 0.95;
                for line in text.split('\n') {
                    if baseline > rect.bottom() + size {
                        break;
                    }
                    frame.text(
                        Font::ui(size),
                        (rect.x + 2.0, baseline),
                        line,
                        col(b.fg),
                        area.intersect(rect),
                    );
                    baseline += size * 1.3;
                }
            }
            PaintKind::Image(_) => placeholder(frame, rect, area, look, "image"),
            PaintKind::Svg => placeholder(frame, rect, area, look, "svg"),
            PaintKind::Box => {}
        }
    }

    // Selection: accent outline, name label, south-east resize handle.
    let selected_rect = match (&ui.selected, &ui.drag_preview) {
        (Some(id), Some((preview_id, preview))) if preview_id == id => Some(*preview),
        (Some(id), _) => ui.node_rect(id),
        (None, _) => None,
    };
    if let (Some(rect), Some(id)) = (selected_rect, &ui.selected) {
        let screen = camera.to_screen(origin, rect);
        let visible = screen.intersect(area);
        if visible.w > 0.0 && visible.h > 0.0 {
            frame.stroke_rounded(visible, 0.0, StrokeStyle::new(1.5), look.accent, area);
            let handle = selection_handle(camera, origin, rect);
            frame.rect_clipped(handle, 2.0, look.accent, area);
            let name = ui
                .drafts
                .get(&InspectorField::Name)
                .map(String::as_str)
                .unwrap_or(id);
            let label_y = (visible.y - 6.0).max(area.y + 12.0);
            frame.text(Font::ui(look.ui_small), (visible.x, label_y), name, look.text, area);
        }
    }

    if let Some(error) = &ui.error
        && error != crate::app::canvas_ui::RETRY_MARKER
    {
        draw_error(frame, look, area, error);
    } else if ui.document.is_none() && ui.error.is_none() {
        let msg = "Open a project, then choose Canvas (⌘Y).";
        let tw = frame.measure(Font::ui(look.ui), msg);
        frame.text(
            Font::ui(look.ui),
            (
                area.x + ((area.w - tw) / 2.0).max(8.0),
                area.y + area.h / 2.0,
            ),
            msg,
            look.muted,
            area,
        );
    }
}

fn placeholder(frame: &mut Frame<'_>, rect: Rect, clip: Rect, look: &Look, label: &str) {
    frame.stroke_rounded(rect, 2.0, StrokeStyle::new(1.0), look.border, clip);
    let size = 11.0;
    let tw = frame.measure(Font::ui(size), label);
    frame.text(
        Font::ui(size),
        (
            rect.x + ((rect.w - tw) / 2.0).max(2.0),
            rect.y + rect.h / 2.0 + 4.0,
        ),
        label,
        look.muted,
        clip.intersect(rect),
    );
}

fn draw_error(frame: &mut Frame<'_>, look: &Look, area: Rect, error: &str) {
    let cx = area.x + area.w / 2.0;
    let cy = area.y + area.h / 2.0;
    let lines: Vec<&str> = error.lines().collect();
    let mut y = cy - 30.0;
    for line in &lines {
        let tw = frame.measure(Font::ui(look.ui), line);
        frame.text(
            Font::ui(look.ui),
            (cx - tw / 2.0, y),
            line,
            look.text,
            area,
        );
        y += 18.0;
    }
    // The Retry button rect is recorded by the caller through `ui.retry_rect`
    // in `draw_inspector`'s shadow copy — here we only paint it; `draw` fixes
    // the rect up right after calling us via `error_button_rect`.
    let rect = error_button_rect(area, lines.len());
    frame.rect_clipped(rect, 6.0, look.accent, area);
    let tw = frame.measure(Font::ui(look.ui), "Try Again");
    frame.text(
        Font::ui(look.ui),
        (rect.x + (rect.w - tw) / 2.0, rect.y + 17.0),
        "Try Again",
        look.on_accent,
        area,
    );
}

/// The Try Again button's rect for an error of `lines` lines in `area`.
pub(crate) fn error_button_rect(area: Rect, lines: usize) -> Rect {
    let cy = area.y + area.h / 2.0;
    Rect::new(
        area.x + area.w / 2.0 - 45.0,
        cy - 30.0 + lines as f32 * 18.0 + 4.0,
        90.0,
        26.0,
    )
}

fn draw_inspector(ui: &mut CanvasUi, look: &Look, frame: &mut Frame<'_>, panel: Rect) {
    if panel.w <= 0.0 || panel.h <= 0.0 {
        return;
    }
    frame.rect_clipped(panel, 0.0, look.bg, panel);
    frame.rect_clipped(
        Rect::new(panel.x, panel.y, 1.0, panel.h),
        0.0,
        look.border,
        panel,
    );

    let pad = 12.0;
    let content_x = panel.x + pad;
    let content_w = (panel.w - pad * 2.0).max(40.0);
    let mut y = panel.y + 12.0;
    frame.text(
        Font::ui(look.ui),
        (content_x, y + 10.0),
        "Inspector",
        look.text,
        panel,
    );
    y += 28.0;

    if ui.error.is_some() {
        if let Some(error) = &ui.error
            && error != crate::app::canvas_ui::RETRY_MARKER
        {
            let area = ui.canvas_rect;
            ui.retry_rect = Some(error_button_rect(area, error.lines().count()));
        }
        return;
    }
    let Some(_) = &ui.selected else {
        frame.text(
            Font::ui(look.ui),
            (content_x, y + 10.0),
            "Select a frame to edit it.",
            look.muted,
            panel,
        );
        // A fresh design has no frame to select: offer to make one (owner live check).
        let btn = Rect::new(content_x, y + 28.0, content_w, 28.0);
        frame.rect_clipped(btn, 5.0, look.accent, panel);
        frame.text(
            Font::ui(look.ui),
            (btn.x + btn.w / 2.0, btn.y + 18.0),
            "New frame",
            look.on_accent,
            btn,
        );
        ui.new_frame_rect = Some(btn);
        return;
    };

    let fields: Vec<InspectorField> = {
        let mut v = vec![
            InspectorField::Name,
            InspectorField::X,
            InspectorField::Y,
            InspectorField::W,
            InspectorField::H,
        ];
        if ui.text_target.is_some() {
            v.push(InspectorField::Text);
        }
        v
    };
    for field in fields {
        if y + FIELD_LABEL_H + FIELD_H > panel.bottom() {
            break;
        }
        frame.text(
            Font::ui(look.ui_small),
            (content_x, y + FIELD_LABEL_H - 3.0),
            field.label(),
            look.muted,
            panel,
        );
        let input = Rect::new(content_x, y + FIELD_LABEL_H, content_w, FIELD_H);
        let focused = ui.focused_field == Some(field);
        frame.rect_clipped(
            input,
            5.0,
            if look.dark {
                Color::hex(0x2b2d30)
            } else {
                Color::hex(0xffffff)
            },
            panel,
        );
        frame.stroke_rounded(
            input,
            5.0,
            StrokeStyle::new(if focused { 1.5 } else { 1.0 }),
            if focused { look.accent } else { look.border },
            panel,
        );
        let value = ui.drafts.get(&field).cloned().unwrap_or_default();
        draw_field_text(ui, look, frame, field, &input, &value);
        ui.field_rects.push((field, input));
        y += FIELD_LABEL_H + FIELD_H + FIELD_GAP;
    }

    let hint = "Enter applies · ⌘Z undo";
    frame.text(
        Font::ui(look.ui_small),
        (content_x, y + 10.0),
        hint,
        look.muted,
        panel,
    );
    y += 26.0;

    // Export Svelte (B15, B16): the selected frame becomes a `.svelte` file in
    // the project and opens in the editor. Only a selected frame can export,
    // so the button (and its hit rect) exists only then; the window runs the
    // press through `CanvasUi::take_export`.
    if y + FIELD_H <= panel.bottom() {
        let button = Rect::new(content_x, y, content_w, FIELD_H);
        frame.rect_clipped(button, 6.0, look.accent, panel);
        let label = "Export Svelte";
        let tw = frame.measure(Font::ui(look.ui), label);
        frame.text(
            Font::ui(look.ui),
            (button.x + (button.w - tw) / 2.0, button.y + 16.0),
            label,
            look.on_accent,
            panel,
        );
        ui.export_rect = Some(button);
    }
}
