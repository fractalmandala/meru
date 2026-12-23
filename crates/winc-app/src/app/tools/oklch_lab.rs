//! OKLCH Lab right-panel tool: state, converter sync, slider/graph/3D interaction,
//! and editor integration (load selected color, copy, insert into active editor).

pub mod color;
pub mod paint;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use cpui_render::Rect;
use winc_core::Lines;
use winc_editor::Command;

use self::color::{
    ACHROMATIC, C_MAX, FormatId, FormatOptions, Gamut, Oklch, color_literal_at, fmt_num,
    format_color, max_chroma, parse_color,
};
use self::paint::{Axis, Cloud3d, Layers, PixelCache};
use super::{ToolDrag, ToolFocus, ToolHit};
use crate::app::{App, Focus};
use crate::field::TextField;

/// Persistent state for the OKLCH Lab right-side panel.
pub struct OklchLabState {
    /// Current color in OKLCH space.
    pub color: Oklch,
    /// Output formatting options (modern vs legacy CSS syntax, uppercase HEX).
    pub format: FormatOptions,
    /// Show 2D gamut cross-section graphs under L/C/H sliders.
    pub show_graphs: bool,
    /// Show Display P3 gamut layer.
    pub show_p3: bool,
    /// Show Rec.2020 gamut layer.
    pub show_rec2020: bool,
    /// Show interactive 3D orthographic gamut point cloud.
    pub show_3d: bool,
    /// Four editable format text fields (`OKLCH`, `HEX`, `RGB`, `HSL`).
    pub format_fields: [TextField; 4],
    /// Whether each format field currently holds an unparseable value.
    pub format_invalid: [bool; 4],
    /// Four editable numeric channel fields (`L`, `C`, `H`, `A%`).
    pub channel_fields: [TextField; 4],
    /// Error/status hint text displayed under the converter fields.
    pub hint: Option<String>,
    /// Index of the format whose Copy button was recently clicked, plus timestamp.
    pub copied: Option<(usize, Instant)>,
    /// Vertical scroll offset inside the panel (logical pixels).
    pub scroll: f32,
    /// Maximum vertical scroll computed during last frame.
    pub max_scroll: f32,
    /// Last drawn slider rects `[L, C, H, A]` for drag mapping.
    pub slider_rects: [Rect; 4],
    /// Last drawn 2D graph rects `[L×C, H×C, H×L]` for drag mapping.
    pub graph_rects: [Rect; 3],
    /// Last drawn 3D cloud rect for drag rotation.
    pub cloud_rect: Rect,
    /// Cached RGBA tracks for L, C, H sliders.
    pub slider_cache: [PixelCache; 3],
    /// Cached RGBA images for the three 2D gamut cross-sections.
    pub graph_cache: [PixelCache; 3],
    /// Orthographic 3D gamut solid renderer.
    pub cloud: Cloud3d,
    /// Simple PRNG seed for the Random color button.
    rng: u64,
}

impl Default for OklchLabState {
    fn default() -> Self {
        let color = Oklch {
            l: 0.7,
            c: 0.1,
            h: 143.0,
            a: 1.0,
        };
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0x9e37_79b9_7f4a_7c15, |d| d.as_nanos() as u64)
            | 1;
        let mut state = Self {
            color,
            format: FormatOptions::default(),
            show_graphs: true,
            show_p3: true,
            show_rec2020: false,
            show_3d: false,
            format_fields: std::array::from_fn(|_| TextField::default()),
            format_invalid: [false; 4],
            channel_fields: std::array::from_fn(|_| TextField::default()),
            hint: None,
            copied: None,
            scroll: 0.0,
            max_scroll: 0.0,
            slider_rects: [Rect::default(); 4],
            graph_rects: [Rect::default(); 3],
            cloud_rect: Rect::default(),
            slider_cache: std::array::from_fn(|_| PixelCache::default()),
            graph_cache: std::array::from_fn(|_| PixelCache::default()),
            cloud: Cloud3d::default(),
            rng: seed,
        };
        state.sync_fields(None, None);
        state
    }
}

impl OklchLabState {
    /// Active gamut layers from the toggle switches.
    pub fn layers(&self) -> Layers {
        Layers {
            p3: self.show_p3,
            rec2020: self.show_rec2020,
        }
    }

    /// Apply a new color, preserving current hue when input is achromatic unless `keep_hue_if_grey` is false.
    pub fn set_color(&mut self, col: Oklch, keep_hue_if_grey: bool) {
        self.color.l = col.l.clamp(0.0, 1.0);
        self.color.c = col.c.clamp(0.0, C_MAX);
        self.color.a = col.a.clamp(0.0, 1.0);
        if !(keep_hue_if_grey && col.c < ACHROMATIC) {
            self.color.h = ((col.h % 360.0) + 360.0) % 360.0;
        }
    }

    /// Synchronize format and channel text fields from `self.color`, skipping any field currently being edited.
    pub fn sync_fields(&mut self, skip_format: Option<usize>, skip_channel: Option<usize>) {
        for fmt in FormatId::ALL {
            let idx = fmt.index();
            if skip_format != Some(idx) {
                let text = format_color(self.color, fmt, self.format);
                self.format_fields[idx].set_text(&text);
                self.format_invalid[idx] = false;
            }
        }
        let values = [
            fmt_num(self.color.l, 3),
            fmt_num(self.color.c, 4),
            fmt_num(self.color.h, 1),
            fmt_num(self.color.a * 100.0, 1),
        ];
        for (idx, val) in values.into_iter().enumerate() {
            if skip_channel != Some(idx) {
                self.channel_fields[idx].set_text(&val);
            }
        }
    }

    /// Set a single channel value (`0=L, 1=C, 2=H, 3=A`).
    pub fn set_channel(&mut self, idx: usize, v: f64) {
        match idx {
            0 => self.color.l = v.clamp(0.0, 1.0),
            1 => self.color.c = v.clamp(0.0, C_MAX),
            2 => self.color.h = v.clamp(0.0, 360.0),
            3 => self.color.a = v.clamp(0.0, 1.0),
            _ => {}
        }
    }

    /// Compute a stable cache key for a 1D slider track.
    pub fn slider_key(&self, axis: Axis) -> u64 {
        let mut h = DefaultHasher::new();
        axis.hash(&mut h);
        self.layers().hash(&mut h);
        let q = |v: f64| (v * 10000.0).round() as i64;
        if axis != Axis::L {
            q(self.color.l).hash(&mut h);
        }
        if axis != Axis::C {
            q(self.color.c).hash(&mut h);
        }
        if axis != Axis::H {
            q(self.color.h).hash(&mut h);
        }
        h.finish()
    }

    /// Compute a stable cache key for a 2D gamut cross-section.
    pub fn graph_key(&self, fixed: Axis) -> u64 {
        let mut h = DefaultHasher::new();
        fixed.hash(&mut h);
        self.layers().hash(&mut h);
        ((fixed.get(self.color) * 10000.0).round() as i64).hash(&mut h);
        h.finish()
    }

    /// Compute a stable cache key for the 3D gamut solid.
    pub fn cloud_key(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.layers().hash(&mut h);
        (self.cloud.yaw * 500.0).round().to_bits().hash(&mut h);
        (self.cloud.pitch * 500.0).round().to_bits().hash(&mut h);
        ((self.color.l * 1000.0).round() as i64).hash(&mut h);
        ((self.color.c * 10000.0).round() as i64).hash(&mut h);
        ((self.color.h * 10.0).round() as i64).hash(&mut h);
        h.finish()
    }

    fn next_rand(&mut self) -> f64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let v = x.wrapping_mul(0x2545_f491_4f6c_dd1d);
        (v >> 11) as f64 / ((1u64 << 53) as f64)
    }

    /// Pick a pleasing random in-sRGB OKLCH color.
    pub fn randomize(&mut self) {
        let h = self.next_rand() * 360.0;
        let l = 0.35 + self.next_rand() * 0.55;
        let c = max_chroma(l, h, Gamut::Srgb) * (0.25 + self.next_rand() * 0.75);
        let a = self.color.a;
        self.set_color(Oklch { l, c, h, a }, false);
        self.hint = None;
        self.sync_fields(None, None);
    }
}

impl App {
    /// Handle edits inside one of OKLCH Lab's 4 format fields.
    pub(super) fn oklch_format_field_changed(&mut self, idx: usize) {
        let raw = self.tools.oklch.format_fields[idx].text().to_owned();
        let trimmed = raw.trim();
        if let Some(parsed) = parse_color(trimmed) {
            self.tools.oklch.format_invalid[idx] = false;
            self.tools.oklch.hint = None;
            self.tools.oklch.set_color(parsed, true);
            self.tools.oklch.sync_fields(Some(idx), None);
        } else {
            self.tools.oklch.format_invalid[idx] = !trimmed.is_empty();
            self.tools.oklch.hint = (!trimmed.is_empty())
                .then(|| format!("Can't read \"{trimmed}\" as a color"));
        }
        self.request_redraw();
    }

    /// Handle edits inside one of OKLCH Lab's 4 numeric channel fields (`L`, `C`, `H`, `A%`).
    pub(super) fn oklch_channel_field_changed(&mut self, idx: usize) {
        let raw = self.tools.oklch.channel_fields[idx].text().trim().to_owned();
        if let Ok(v) = raw.parse::<f64>()
            && v.is_finite()
        {
            let mapped = if idx == 3 { v / 100.0 } else { v };
            self.tools.oklch.set_channel(idx, mapped);
            self.tools.oklch.hint = None;
            self.tools.oklch.sync_fields(None, Some(idx));
            self.request_redraw();
        }
    }

    /// Normalize all OKLCH Lab text fields (e.g. on Enter or blur).
    pub(super) fn oklch_normalize_fields(&mut self) {
        self.tools.oklch.hint = None;
        self.tools.oklch.sync_fields(None, None);
        self.request_redraw();
    }

    /// Handle pointer press inside OKLCH Lab.
    pub(super) fn press_oklch_hit(&mut self, hit: ToolHit, x: f32, y: f32, clicks: u8) {
        match hit {
            ToolHit::OklchPanel => {
                self.oklch_normalize_fields();
                self.set_focus(Focus::Tool(ToolFocus::OklchPanel));
            }
            ToolHit::OklchRandom => {
                self.tools.oklch.randomize();
                self.set_focus(Focus::Tool(ToolFocus::OklchPanel));
            }
            ToolHit::OklchLoadSelection => {
                self.oklch_load_selection();
            }
            ToolHit::OklchToggleSyntax => {
                self.tools.oklch.format.modern_syntax = !self.tools.oklch.format.modern_syntax;
                self.tools.oklch.sync_fields(None, None);
            }
            ToolHit::OklchToggleHexUpper => {
                self.tools.oklch.format.hex_upper = !self.tools.oklch.format.hex_upper;
                self.tools.oklch.sync_fields(None, None);
            }
            ToolHit::OklchToggleGraphs => {
                self.tools.oklch.show_graphs = !self.tools.oklch.show_graphs;
            }
            ToolHit::OklchToggleP3 => {
                self.tools.oklch.show_p3 = !self.tools.oklch.show_p3;
            }
            ToolHit::OklchToggleRec2020 => {
                self.tools.oklch.show_rec2020 = !self.tools.oklch.show_rec2020;
            }
            ToolHit::OklchToggle3d => {
                self.tools.oklch.show_3d = !self.tools.oklch.show_3d;
            }
            ToolHit::OklchCopy(idx) => {
                if let Some(fmt) = FormatId::from_index(idx) {
                    let text = format_color(self.tools.oklch.color, fmt, self.tools.oklch.format);
                    self.set_clipboard(text.clone(), false);
                    self.tools.oklch.copied = Some((idx, Instant::now()));
                    self.flash(format!("OKLCH Lab: copied {text}"));
                }
            }
            ToolHit::OklchInsert(idx) => {
                if let Some(fmt) = FormatId::from_index(idx) {
                    let text = format_color(self.tools.oklch.color, fmt, self.tools.oklch.format);
                    self.oklch_insert_into_editor(&text);
                }
            }
            ToolHit::OklchFormatField(idx) => {
                self.set_focus(Focus::Tool(ToolFocus::OklchFormat(idx)));
                if clicks >= 2 {
                    self.tools.oklch.format_fields[idx].select_all();
                } else {
                    let pos = self.tools.oklch.format_fields[idx].view.position_at(x);
                    self.tools.oklch.format_fields[idx].set_caret(pos, false);
                    self.pointer.drag = crate::app::Drag::Field;
                }
            }
            ToolHit::OklchChannelField(idx) => {
                self.set_focus(Focus::Tool(ToolFocus::OklchChannel(idx)));
                if clicks >= 2 {
                    self.tools.oklch.channel_fields[idx].select_all();
                } else {
                    let pos = self.tools.oklch.channel_fields[idx].view.position_at(x);
                    self.tools.oklch.channel_fields[idx].set_caret(pos, false);
                    self.pointer.drag = crate::app::Drag::Field;
                }
            }
            ToolHit::OklchSlider(idx) => {
                self.set_focus(Focus::Tool(ToolFocus::OklchPanel));
                self.oklch_update_slider(idx, x);
                self.pointer.drag = crate::app::Drag::Tool(ToolDrag::Slider(idx));
            }
            ToolHit::OklchGraph(idx) => {
                self.set_focus(Focus::Tool(ToolFocus::OklchPanel));
                self.oklch_update_graph(idx, x, y);
                self.pointer.drag = crate::app::Drag::Tool(ToolDrag::Graph(idx));
            }
            ToolHit::OklchCloud => {
                self.set_focus(Focus::Tool(ToolFocus::OklchPanel));
                if clicks >= 2 {
                    self.tools.oklch.cloud.reset();
                } else {
                    self.pointer.drag =
                        crate::app::Drag::Tool(ToolDrag::Cloud { last: (x, y) });
                }
            }
            _ => {}
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// Update slider `idx` (`0=L, 1=C, 2=H, 3=A`) from pointer coordinate `x`.
    pub(super) fn oklch_update_slider(&mut self, idx: usize, x: f32) {
        let Some(&rect) = self.tools.oklch.slider_rects.get(idx) else {
            return;
        };
        if rect.w <= 0.0 {
            return;
        }
        let t = f64::from(((x - rect.x) / rect.w).clamp(0.0, 1.0));
        let (lo, hi) = match idx {
            0 => Axis::L.range(),
            1 => Axis::C.range(),
            2 => Axis::H.range(),
            _ => (0.0, 1.0),
        };
        self.tools.oklch.set_channel(idx, lo + (hi - lo) * t);
        self.tools.oklch.hint = None;
        self.tools.oklch.sync_fields(None, None);
        self.request_redraw();
    }

    /// Update 2D gamut graph `idx` (`0: L×C, 1: H×C, 2: H×L`) from pointer `(x, y)`.
    pub(super) fn oklch_update_graph(&mut self, idx: usize, x: f32, y: f32) {
        let Some(&rect) = self.tools.oklch.graph_rects.get(idx) else {
            return;
        };
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let u = f64::from(((x - rect.x) / rect.w).clamp(0.0, 1.0));
        let v = 1.0 - f64::from(((y - rect.y) / rect.h).clamp(0.0, 1.0));
        let (ax, ay) = match idx {
            0 => (Axis::L, Axis::C),
            1 => (Axis::H, Axis::C),
            _ => (Axis::H, Axis::L),
        };
        let (xlo, xhi) = ax.range();
        let (ylo, yhi) = ay.range();
        let mut set = |axis: Axis, val: f64| match axis {
            Axis::L => self.tools.oklch.set_channel(0, val),
            Axis::C => self.tools.oklch.set_channel(1, val),
            Axis::H => self.tools.oklch.set_channel(2, val),
        };
        set(ax, xlo + (xhi - xlo) * u);
        set(ay, ylo + (yhi - ylo) * v);
        self.tools.oklch.hint = None;
        self.tools.oklch.sync_fields(None, None);
        self.request_redraw();
    }

    /// Read color under selection or cursor in the active text editor and load it into OKLCH Lab.
    pub(in crate::app) fn oklch_load_selection(&mut self) {
        let found = self.editor.active().and_then(|doc| {
            let sel = doc.selection;
            let (from, to) = (sel.anchor.min(sel.head), sel.anchor.max(sel.head));
            if from != to
                && let Some(text) = doc.text_range(from, to)
                && let Some(c) = parse_color(&text)
            {
                return Some((text.trim().to_owned(), c));
            }
            let head = sel.head;
            let text = doc.text();
            let line_idx = text.line_of(head);
            let line_start = text.line_start(line_idx);
            let line = text.line_content(line_idx);
            let line_str: String = line.slice().chars().collect();
            let col_chars = head.saturating_sub(line_start);
            let col_byte = line_str
                .char_indices()
                .nth(col_chars)
                .map_or(line_str.len(), |(b, _)| b);
            let lit = color_literal_at(&line_str, col_byte)?;
            let c = parse_color(lit)?;
            Some((lit.to_owned(), c))
        });
        if let Some((text, col)) = found {
            self.tools.oklch.set_color(col, true);
            self.tools.oklch.hint = None;
            self.tools.oklch.sync_fields(None, None);
            self.show_tool_tab(super::ToolKind::OklchLab);
            self.flash(format!("OKLCH Lab: loaded {text}"));
        } else {
            self.flash("OKLCH Lab: no color found at cursor or selection");
        }
    }

    /// Insert `text` at the current selection/cursor in the active editor document.
    fn oklch_insert_into_editor(&mut self, text: &str) {
        if self.editor.active().is_none() {
            self.flash("OKLCH Lab: open a file to insert into");
            return;
        }
        self.run(Command::Insert(text.to_owned()));
        self.flash(format!("OKLCH Lab: inserted {text}"));
        self.request_redraw();
    }
}
