//! OKLCH color math for the OKLCH Lab. The code is in [`winc_editor::oklch`], so that the color
//! boxes of the editor use it too. Only the conversion to a render color stays here.

pub use winc_editor::oklch::*;

/// Convert an [`Oklch`] color to a `cpui_render::Color` (gamut-mapped to sRGB).
pub fn to_render_color(col: Oklch, with_alpha: bool) -> cpui_render::Color {
    let [r, g, b] = to_srgb_mapped(col).rgb;
    let a = if with_alpha { col.a } else { 1.0 };
    cpui_render::Color {
        r: r as f32,
        g: g as f32,
        b: b as f32,
        a: a.clamp(0.0, 1.0) as f32,
    }
}
