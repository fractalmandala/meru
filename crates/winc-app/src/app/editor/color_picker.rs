//! 颜色装饰器的交互式取色器浮窗：点击编辑器中的颜色色块弹出，支持 HSV 色域选择、色相与
//! 透明度滑块、原色/当前色对比预览以及 `hex` / `rgb` / `hsl` / `oklch` 四种格式切换，拖动时实时
//! 写回文档。

use std::ops::Range;

use cpui_render::{Font, Rect};
use winc_editor::{ColorFormat, DocumentId, format_color};

use crate::app::{App, Focus};
use crate::field::TextField;

/// 格式切换按钮上最宽的标签。
pub(crate) const WIDEST_TAG: &str = "OKLCH";

/// 编辑区中绘制的一个色块的命中信息（每帧绘制时记录）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct SwatchHit {
    /// 所属文档编号。
    pub doc: DocumentId,
    /// 行号（从 0 起）。
    pub line: usize,
    /// 行内列（字符偏移）。
    pub col: usize,
    /// 色块在窗口中的矩形。
    pub rect: Rect,
}

/// 正在取色器中拖动的区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColorDrag {
    /// 饱和度 / 明度二维区域。
    Sv,
    /// 色相滑块。
    Hue,
    /// 透明度滑块。
    Alpha,
}

/// 取色器编辑的对象。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PickerTarget {
    /// 编辑区文档 `doc` 中 `range` 处的颜色字面量，拖动时实时写回文档。
    Editor {
        /// 正在编辑的文档编号。
        doc: DocumentId,
        /// 当前颜色字面量在文档中的字符范围；实时修改后随之更新。
        range: Range<usize>,
    },
    /// Live Themer 中的主题变量 `var`，拖动时改到现场配色上。
    ThemeVar(crate::theme::VarId),
}

/// 取色器浮窗的状态。
#[derive(Debug, Clone)]
pub(crate) struct ColorPicker {
    /// 正在编辑的对象。
    pub target: PickerTarget,
    /// 当前输出格式。
    pub format: ColorFormat,
    /// 色相（0.0..360.0）。
    pub h: f32,
    /// 饱和度（0.0..=1.0）。
    pub s: f32,
    /// 明度（0.0..=1.0）。
    pub v: f32,
    /// 不透明度（0.0..=1.0）。
    pub alpha: f32,
    /// 打开时的原始 RGBA 与格式，用于对比预览及按 `Esc` 撤销。
    pub original: ([u8; 4], ColorFormat),
    /// 打开时的原字面量：`oklch()` 的色值与格式回到原始值时原样写回，不因 8 位色值而改变写法。
    pub original_text: String,
    /// 格式切换按钮的宽度：按最宽的标签 `OKLCH` 量出。
    pub tag_w: f32,
    /// 触发取色器的色块矩形，用于定位浮窗。
    pub anchor: Rect,
    /// 当前正在拖动的滑块或区域。
    pub drag: Option<ColorDrag>,
    /// The editable value text (hex/rgb/…). Clicking the readout edits it;
    /// typing or pasting a parseable color applies it live.
    pub value_field: TextField,
    /// Whether the value field is being edited.
    pub value_editing: bool,
    /// Focus to restore when the picker closes.
    pub return_focus: Focus,
    /// 本次取色器交互是否已开启撤销分组（使整次调色合并为一个撤销单元）。
    undo_grouped: bool,
}

/// 取色器浮窗各部件的布局矩形，供绘制与鼠标命中测试共用。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ColorPickerParts {
    /// 整个浮窗矩形。
    pub panel: Rect,
    /// 顶部原色预览半块（点击恢复原色）。
    pub preview_old: Rect,
    /// 顶部当前色预览半块。
    pub preview_new: Rect,
    /// 顶部颜色字面量与格式切换按钮（点击在 Hex / RGB / HSL 间切换）。
    pub format_button: Rect,
    /// 可编辑的颜色值文本区（点击进入编辑）。
    pub readout: Rect,
    /// 饱和度 / 明度二维面板。
    pub sv_box: Rect,
    /// 色相滑块条。
    pub hue_bar: Rect,
    /// 不透明度滑块条。
    pub alpha_bar: Rect,
}

impl ColorPicker {
    /// 将当前 HSVA 换算为 RGBA 字节数组。
    pub(crate) fn rgba(&self) -> [u8; 4] {
        let [r, g, b] = hsv_to_rgb(self.h, self.s, self.v);
        let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        [byte(r), byte(g), byte(b), byte(self.alpha)]
    }

    /// 返回当前格式化后的颜色字面量文本。
    pub(crate) fn formatted(&self) -> String {
        let rgba = self.rgba();
        // 只对 `oklch()`：其余格式保持原来的写法。
        let oklch = matches!(self.format, ColorFormat::Oklch(_));
        if oklch && rgba == self.original.0 && self.format == self.original.1 {
            return self.original_text.clone();
        }
        format_color(rgba, self.format)
    }

    /// 返回当前格式短标签（`HEX` / `RGB` / `HSL` / `OKLCH`）。
    pub(crate) fn format_tag(&self) -> &'static str {
        match self.format {
            ColorFormat::Hex => "HEX",
            ColorFormat::Rgb => "RGB",
            ColorFormat::Hsl => "HSL",
            ColorFormat::Oklch(_) => WIDEST_TAG,
        }
    }

    /// 若当前色值或格式相对打开时已修改，则恢复原始值并返回 `true`。
    fn restore_original(&mut self) -> bool {
        if self.rgba() == self.original.0 && self.format == self.original.1 {
            return false;
        }
        let (rgba, format) = self.original;
        let (h, s, v, alpha) = rgba_to_hsva(rgba);
        (self.h, self.s, self.v, self.alpha, self.format) = (h, s, v, alpha, format);
        true
    }

    /// 计算取色器在窗口 `(window_w, window_h)` 中的各部件矩形。
    pub(crate) fn parts(&self, window_w: f32, window_h: f32) -> ColorPickerParts {
        const W: f32 = 236.0;
        const PAD: f32 = 12.0;
        const SV_H: f32 = 132.0;
        const CONTROLS_H: f32 = 28.0;
        const BAR_H: f32 = 10.0;
        const FOOTER_H: f32 = 26.0;
        const GAP: f32 = 10.0;
        const H: f32 = PAD + SV_H + GAP + CONTROLS_H + GAP + FOOTER_H + PAD;
        const MARGIN: f32 = 8.0;

        let x = self
            .anchor
            .x
            .clamp(MARGIN, (window_w - W - MARGIN).max(MARGIN));
        let below = self.anchor.bottom() + 6.0;
        let y = if below + H + MARGIN <= window_h {
            below
        } else {
            (self.anchor.y - H - 6.0).max(MARGIN)
        };
        let panel = Rect::new(x.round(), y.round(), W, H);
        let inner_w = W - 2.0 * PAD;
        let inner_x = panel.x + PAD;
        let mut cy = panel.y + PAD;

        let sv_box = Rect::new(inner_x, cy, inner_w, SV_H);
        cy += SV_H + GAP;

        let preview_size = CONTROLS_H;
        let preview_old = Rect::new(inner_x, cy, preview_size / 2.0, preview_size);
        let preview_new = Rect::new(preview_old.right(), cy, preview_size / 2.0, preview_size);
        let bar_x = preview_new.right() + 10.0;
        let bar_w = (panel.right() - PAD - bar_x).max(0.0);
        let hue_bar = Rect::new(bar_x, cy, bar_w, BAR_H);
        let alpha_bar = Rect::new(bar_x, cy + CONTROLS_H - BAR_H, bar_w, BAR_H);
        cy += CONTROLS_H + GAP;

        let tag_w = self.tag_w.max(44.0);
        let format_button = Rect::new(panel.right() - PAD - tag_w, cy, tag_w, FOOTER_H);
        let readout = Rect::new(
            sv_box.x,
            cy,
            (format_button.x - 6.0 - sv_box.x).max(0.0),
            FOOTER_H,
        );

        ColorPickerParts {
            panel,
            preview_old,
            preview_new,
            format_button,
            readout,
            sv_box,
            hue_bar,
            alpha_bar,
        }
    }
}

/// 将 HSV（`h` 为 0..360，`s`、`v` 为 0..=1）换算为线性 0..=1 的 RGB。
pub(crate) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let [r, g, b] = match h as u32 {
        0..60 => [c, x, 0.0],
        60..120 => [x, c, 0.0],
        120..180 => [0.0, c, x],
        180..240 => [0.0, x, c],
        240..300 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    [r + m, g + m, b + m]
}

/// 将 RGBA 字节数组换算为 `(h, s, v, alpha)`。
fn rgba_to_hsva([r, g, b, a]: [u8; 4]) -> (f32, f32, f32, f32) {
    let (rf, gf, bf) = (
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == rf {
        60.0 * (((gf - bf) / d).rem_euclid(6.0))
    } else if max == gf {
        60.0 * ((bf - rf) / d + 2.0)
    } else {
        60.0 * ((rf - gf) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max, f32::from(a) / 255.0)
}

impl App {
    /// 返回坐标 `(x, y)` 命中的编辑区颜色色块。
    pub(in crate::app) fn swatch_at(&self, x: f32, y: f32) -> Option<SwatchHit> {
        self.overlays
            .swatch_hits
            .borrow()
            .iter()
            .copied()
            .find(|hit| hit.rect.contains(x, y))
    }

    /// 打开对应色块 `hit` 的交互式取色器浮窗。
    pub(in crate::app) fn open_color_picker(&mut self, hit: SwatchHit) {
        self.close_color_picker(false);
        let Some(doc) = self.editor.document(hit.doc) else {
            return;
        };
        if doc.unwritable_reason().is_some() {
            return;
        }
        let Some((range, rgba, format)) = doc.swatch_at(hit.line, hit.col) else {
            return;
        };
        let Some(original_text) = doc
            .text()
            .rope()
            .filter(|rope| range.end <= rope.len_chars())
            .map(|rope| rope.slice(range.clone()).to_string())
        else {
            return;
        };
        let (h, s, v, alpha) = rgba_to_hsva(rgba);
        let font = Font::ui(self.fonts.ui_small);
        let tag_w = self.frame.fonts.measure(font, WIDEST_TAG).ceil() + 16.0;
        self.overlays.color_picker = Some(ColorPicker {
            target: PickerTarget::Editor {
                doc: hit.doc,
                range,
            },
            format,
            h,
            s,
            v,
            alpha,
            original: (rgba, format),
            original_text,
            tag_w,
            anchor: hit.rect,
            drag: None,
            value_field: TextField::default(),
            value_editing: false,
            return_focus: self.focus,
            undo_grouped: false,
        });
        if let Some(picker) = &mut self.overlays.color_picker {
            let text = picker.formatted();
            picker.value_field.set_text(&text);
        }
        self.request_redraw();
    }

    /// 为 Live Themer 的主题变量 `var` 打开取色器，色块矩形为 `anchor`。拖动时改到现场配色，
    /// 不写文档；按 `Esc` 关闭时恢复打开前的颜色。
    pub(in crate::app) fn open_theme_color_picker(
        &mut self,
        var: crate::theme::VarId,
        color: cpui_render::Color,
        anchor: Rect,
    ) {
        self.close_color_picker(false);
        let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rgba = [byte(color.r), byte(color.g), byte(color.b), byte(color.a)];
        let (h, s, v, alpha) = rgba_to_hsva(rgba);
        let font = Font::ui(self.fonts.ui_small);
        let tag_w = self.frame.fonts.measure(font, WIDEST_TAG).ceil() + 16.0;
        self.tools.livethemer.picker_undo = Some((var, color));
        self.overlays.color_picker = Some(ColorPicker {
            target: PickerTarget::ThemeVar(var),
            format: ColorFormat::Hex,
            h,
            s,
            v,
            alpha,
            original: (rgba, ColorFormat::Hex),
            original_text: format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2]),
            tag_w,
            anchor,
            drag: None,
            value_field: TextField::default(),
            value_editing: false,
            return_focus: self.focus,
            undo_grouped: false,
        });
        if let Some(picker) = &mut self.overlays.color_picker {
            let text = picker.formatted();
            picker.value_field.set_text(&text);
        }
        self.request_redraw();
    }

    /// 关闭取色器浮窗；`revert` 为 `true` 且已改动时恢复打开前的原始色值与格式。
    pub(in crate::app) fn close_color_picker(&mut self, revert: bool) {
        let Some(picker) = self.overlays.color_picker.take() else {
            return;
        };
        let back = picker.return_focus;
        if picker.value_editing && self.focus == Focus::ColorPickerValue {
            self.set_focus(back);
        }
        if let PickerTarget::Editor { doc, .. } = picker.target
            && picker.undo_grouped
            && let Some(document) = self.editor.document_mut(doc)
        {
            document.end_undo_group();
        }
        match picker.target {
            PickerTarget::Editor { doc, .. }
                if revert
                    && picker.undo_grouped
                    && self.editor.active().is_some_and(|active| active.id == doc) =>
            {
                self.run(winc_editor::Command::Undo);
            }
            PickerTarget::ThemeVar(_) => self.live_themer_picker_closed(revert),
            _ => {}
        }
        self.request_redraw();
    }

    /// 处理取色器浮窗内的鼠标按下；返回是否已消费此次点击。
    pub(in crate::app) fn press_color_picker(&mut self, x: f32, y: f32) -> bool {
        let Some(picker) = self.overlays.color_picker.as_ref() else {
            return false;
        };
        let parts = picker.parts(self.layout.window.w, self.layout.window.h);
        if !parts.panel.contains(x, y) {
            self.close_color_picker(false);
            return false;
        }
        let mut picker = self.overlays.color_picker.take().unwrap();
        if parts.readout.contains(x, y) {
            picker.value_editing = true;
            let text = picker.formatted();
            picker.value_field.set_text(&text);
            picker.value_field.select_all();
            self.overlays.color_picker = Some(picker);
            self.set_focus(Focus::ColorPickerValue);
            self.request_redraw();
            return true;
        }
        if picker.value_editing {
            picker.value_editing = false;
            let back = picker.return_focus;
            self.overlays.color_picker = Some(picker);
            if self.focus == Focus::ColorPickerValue {
                self.set_focus(back);
            }
            return self.press_color_picker(x, y);
        }
        let drag = [
            (parts.sv_box, ColorDrag::Sv),
            (parts.hue_bar, ColorDrag::Hue),
            (parts.alpha_bar, ColorDrag::Alpha),
        ]
        .into_iter()
        .find(|(rect, _)| rect.contains(x, y))
        .map(|(_, drag)| drag);
        let changed = if parts.preview_old.contains(x, y) {
            picker.restore_original()
        } else if parts.format_button.contains(x, y) {
            picker.format = picker.format.next();
            true
        } else if let Some(drag) = drag {
            picker.drag = Some(drag);
            Self::update_color_from_point(&mut picker, parts, x, y);
            true
        } else {
            false
        };
        if changed {
            self.write_color_picker(&mut picker);
        }
        self.overlays.color_picker = Some(picker);
        self.request_redraw();
        true
    }

    /// 处理取色器浮窗内的鼠标拖动；返回是否正在拖动取色器。
    pub(in crate::app) fn drag_color_picker(&mut self, x: f32, y: f32) -> bool {
        let Some(mut picker) = self.overlays.color_picker.take() else {
            return false;
        };
        let dragging = picker.drag.is_some();
        if dragging {
            let parts = picker.parts(self.layout.window.w, self.layout.window.h);
            Self::update_color_from_point(&mut picker, parts, x, y);
            self.write_color_picker(&mut picker);
            self.request_redraw();
        }
        self.overlays.color_picker = Some(picker);
        dragging
    }

    /// 结束取色器中的拖动状态。
    pub(in crate::app) fn release_color_picker(&mut self) {
        if let Some(picker) = &mut self.overlays.color_picker {
            picker.drag = None;
        }
    }

    fn update_color_from_point(picker: &mut ColorPicker, parts: ColorPickerParts, x: f32, y: f32) {
        match picker.drag {
            Some(ColorDrag::Sv) => {
                picker.s = ((x - parts.sv_box.x) / parts.sv_box.w.max(1.0)).clamp(0.0, 1.0);
                picker.v = 1.0 - ((y - parts.sv_box.y) / parts.sv_box.h.max(1.0)).clamp(0.0, 1.0);
            }
            Some(ColorDrag::Hue) => {
                let t = ((x - parts.hue_bar.x) / parts.hue_bar.w.max(1.0)).clamp(0.0, 1.0);
                picker.h = (t * 360.0).min(359.99);
            }
            Some(ColorDrag::Alpha) => {
                picker.alpha =
                    ((x - parts.alpha_bar.x) / parts.alpha_bar.w.max(1.0)).clamp(0.0, 1.0);
            }
            None => {}
        }
    }

    /// Parse the value field text and, when it is a color, apply it live.
    /// Called after every edit in the field, so typing and pasting both work.
    pub(crate) fn apply_picker_value_text(&mut self) {
        let Some(mut picker) = self.overlays.color_picker.take() else {
            return;
        };
        if let Some(col) = winc_editor::oklch::parse_color(picker.value_field.text()) {
            let mapped = winc_editor::oklch::to_srgb_mapped(col);
            let byte = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            let rgba = [byte(mapped.rgb[0]), byte(mapped.rgb[1]), byte(mapped.rgb[2]), byte(col.a)];
            let (h, s, v, a) = rgba_to_hsva(rgba);
            (picker.h, picker.s, picker.v, picker.alpha) = (h, s, v, a);
            self.write_color_picker(&mut picker);
        }
        self.overlays.color_picker = Some(picker);
        self.request_redraw();
    }

    /// 将 `picker` 当前色值写回正在编辑的对象：文档字面量实时改写，Live Themer 的变量改到
    /// 现场配色上。
    fn write_color_picker(&mut self, picker: &mut ColorPicker) {
        if let PickerTarget::ThemeVar(var) = picker.target {
            let [r, g, b, a] = picker.rgba();
            let rgb = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
            let color = cpui_render::Color::hex(rgb).alpha(f32::from(a) / 255.0);
            self.live_themer_apply(var, color);
            return;
        }
        let (doc, start, end) = match picker.target {
            PickerTarget::Editor { doc, ref range } => (doc, range.start, range.end),
            PickerTarget::ThemeVar(_) => return,
        };
        let Some(index) = self.editor.index_of(doc) else {
            return;
        };
        if self.editor.active != Some(index) {
            return;
        }
        let text = picker.formatted();
        let Some(rope) = self.editor.documents[index].text().rope() else {
            return;
        };
        if start > end || end > rope.len_chars() {
            return;
        }
        if rope.slice(start..end) == text.as_str() {
            return;
        }
        if !picker.undo_grouped {
            self.editor.documents[index].begin_undo_group();
            picker.undo_grouped = true;
        }
        self.editor.documents[index].selection = winc_core::Selection::new(start, end);
        self.run(winc_editor::Command::Insert(text.clone()));
        let new_end = start + text.chars().count();
        if let PickerTarget::Editor { range, .. } = &mut picker.target {
            *range = start..new_end;
        }
        if let Some(document) = self.editor.document_mut(doc) {
            document.selection = winc_core::Selection::new(new_end, new_end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_picker_drags_collapse_into_single_undo_and_esc_reverts_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("style.css");
        std::fs::write(&file, "a { color: #ff0000; }").unwrap();
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        app.open_path(&file);
        app.editor
            .active_mut()
            .unwrap()
            .update_swatches(std::slice::from_ref(&(0..1)), true);
        let doc_id = app.editor.active().unwrap().id;
        let hit = SwatchHit {
            doc: doc_id,
            line: 0,
            col: 11,
            rect: Rect::new(0.0, 0.0, 12.0, 12.0),
        };

        // 多次拖动调整颜色后关闭，一次 Undo 即可回到原色。
        app.open_color_picker(hit);
        let mut picker = app.overlays.color_picker.take().unwrap();
        for h in [60.0, 120.0, 200.0, 280.0] {
            picker.h = h;
            app.write_color_picker(&mut picker);
        }
        app.overlays.color_picker = Some(picker);
        app.close_color_picker(false);
        assert_ne!(
            app.editor
                .active()
                .unwrap()
                .text()
                .rope()
                .unwrap()
                .to_string(),
            "a { color: #ff0000; }"
        );
        app.run(winc_editor::Command::Undo);
        assert_eq!(
            app.editor
                .active()
                .unwrap()
                .text()
                .rope()
                .unwrap()
                .to_string(),
            "a { color: #ff0000; }"
        );

        // 打开后修改再按 Esc（revert = true）直接撤销回原状，不留多余历史。
        app.editor
            .active_mut()
            .unwrap()
            .update_swatches(std::slice::from_ref(&(0..1)), true);
        app.open_color_picker(hit);
        let mut picker = app.overlays.color_picker.take().unwrap();
        picker.h = 180.0;
        app.write_color_picker(&mut picker);
        app.overlays.color_picker = Some(picker);
        app.close_color_picker(true);
        assert_eq!(
            app.editor
                .active()
                .unwrap()
                .text()
                .rope()
                .unwrap()
                .to_string(),
            "a { color: #ff0000; }"
        );
    }

    fn text(app: &App) -> String {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    }

    fn center(r: Rect) -> (f32, f32) {
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    #[test]
    fn color_picker_writes_oklch_forms() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("colors.css");
        let original =
            "a { color: oklch(77.4% 0.15 57); }\nb { color: oklch(0.774 0.15 57 / 0.5); }\n";
        std::fs::write(&file, original).unwrap();
        let mut app = App::for_test(
            winc_editor::Editor::default(),
            winc_config::Config::default(),
        );
        app.open_path(&file);
        let doc_id = app.editor.active().unwrap().id;
        let scan = |app: &mut App| {
            app.editor
                .active_mut()
                .unwrap()
                .update_swatches(std::slice::from_ref(&(0..2)), true);
        };
        let hit = |line: usize| SwatchHit {
            doc: doc_id,
            line,
            col: 11,
            rect: Rect::new(20.0, 20.0, 12.0, 12.0),
        };
        let parts = |app: &App| {
            let picker = app.overlays.color_picker.as_ref().unwrap();
            picker.parts(app.layout.window.w, app.layout.window.h)
        };

        // B40: opening the picker does not change the text.
        scan(&mut app);
        app.open_color_picker(hit(1));
        let picker = app.overlays.color_picker.as_ref().unwrap();
        assert_eq!(picker.format_tag(), "OKLCH");
        assert_eq!(picker.formatted(), "oklch(0.774 0.15 57 / 0.5)");
        assert_eq!(text(&app), original);
        // B42: the button is wide enough for `OKLCH`.
        let font = cpui_render::Font::ui(app.fonts.ui_small);
        let tag = app.frame.fonts.measure(font, "OKLCH");
        assert!(
            parts(&app).format_button.w >= tag,
            "{} < {tag}",
            parts(&app).format_button.w
        );

        // B41: a hue change keeps the decimal form and the alpha.
        let mut picker = app.overlays.color_picker.take().unwrap();
        picker.h = 200.0;
        app.write_color_picker(&mut picker);
        app.overlays.color_picker = Some(picker);
        let line = text(&app).lines().nth(1).unwrap().to_owned();
        assert!(line.starts_with("b { color: oklch(0."), "{line}");
        assert!(line.ends_with(" / 0.502); }"), "{line}");
        assert!(!line.contains('%'), "{line}");
        // B43: a click on the old color half restores the original text.
        let (x, y) = center(parts(&app).preview_old);
        assert!(app.press_color_picker(x, y));
        assert_eq!(text(&app), original);
        // B43: one undo step for the whole session.
        let mut picker = app.overlays.color_picker.take().unwrap();
        for h in [40.0, 90.0, 150.0] {
            picker.h = h;
            app.write_color_picker(&mut picker);
        }
        app.overlays.color_picker = Some(picker);
        app.close_color_picker(false);
        assert_ne!(text(&app), original);
        app.run(winc_editor::Command::Undo);
        assert_eq!(text(&app), original);

        // B41: the percent form stays the percent form.
        scan(&mut app);
        app.open_color_picker(hit(0));
        let mut picker = app.overlays.color_picker.take().unwrap();
        picker.h = 120.0;
        app.write_color_picker(&mut picker);
        app.overlays.color_picker = Some(picker);
        let line = text(&app).lines().next().unwrap().to_owned();
        assert!(line.starts_with("a { color: oklch("), "{line}");
        assert!(line.contains("% "), "{line}");
        assert!(!line.contains(" / "), "{line}");

        // B42: four clicks on the format button give HEX, RGB, HSL, and OKLCH, and the code
        // follows.
        let mut seen = Vec::new();
        for _ in 0..4 {
            let (x, y) = center(parts(&app).format_button);
            app.press_color_picker(x, y);
            let picker = app.overlays.color_picker.as_ref().unwrap();
            let code = text(&app).lines().next().unwrap().to_owned();
            assert!(code.contains(&picker.formatted()), "{code}");
            seen.push(picker.format_tag());
        }
        assert_eq!(seen, ["HEX", "RGB", "HSL", "OKLCH"]);
        let code = text(&app).lines().next().unwrap().to_owned();
        assert!(
            code.starts_with("a { color: oklch(") && code.contains("% "),
            "{code}"
        );
        // B43: Escape restores the original text.
        app.close_color_picker(true);
        assert_eq!(text(&app), original);
    }
}
