//! Cached RGBA pixel-buffer renderers for OKLCH Lab's 1D sliders, 2D gamut cross-sections,
//! and orthographic 3D gamut solid point cloud.

use super::color::{C_MAX, Gamut, Oklch, in_gamut, max_chroma, oklch_to_encoded};

/// One of the three cylindrical OKLCH axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Lightness (`0..=1`).
    L,
    /// Chroma (`0..=C_MAX`).
    C,
    /// Hue (`0..=360`).
    H,
}

impl Axis {
    /// Value range `[lo, hi]` for this axis.
    pub const fn range(self) -> (f64, f64) {
        match self {
            Self::L => (0.0, 1.0),
            Self::C => (0.0, C_MAX),
            Self::H => (0.0, 360.0),
        }
    }

    /// Read this axis from `col`.
    pub const fn get(self, col: Oklch) -> f64 {
        match self {
            Self::L => col.l,
            Self::C => col.c,
            Self::H => col.h,
        }
    }

    /// Set this axis on `(l, c, h)`.
    pub fn set(self, v: &mut (f64, f64, f64), val: f64) {
        match self {
            Self::L => v.0 = val,
            Self::C => v.1 = val,
            Self::H => v.2 = val,
        }
    }
}

/// Which wide-gamut layers are visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Layers {
    /// Show Display P3 gamut boundary & colors.
    pub p3: bool,
    /// Show Rec.2020 gamut boundary & colors (implies P3).
    pub rec2020: bool,
}

/// Cached RGBA pixel buffer ready for `cpui_render::Frame::pixels`.
#[derive(Debug, Default, Clone)]
pub struct PixelCache {
    /// Cache key describing the parameters used to produce `rgba`.
    pub key: u64,
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Tightly packed RGBA8 pixel data (`width * height * 4`).
    pub rgba: Vec<u8>,
}

fn active_gamuts(layers: Layers) -> &'static [Gamut] {
    const SRGB: &[Gamut] = &[Gamut::Srgb];
    const P3: &[Gamut] = &[Gamut::Srgb, Gamut::P3];
    const REC: &[Gamut] = &[Gamut::Srgb, Gamut::P3, Gamut::Rec2020];
    if layers.rec2020 {
        REC
    } else if layers.p3 {
        P3
    } else {
        SRGB
    }
}

#[inline]
fn level(l: f64, c: f64, h: f64, active: &[Gamut]) -> Option<usize> {
    for (k, &g) in active.iter().enumerate() {
        if in_gamut(l, c, h, g) {
            return Some(k);
        }
    }
    None
}

#[inline]
fn lerp((lo, hi): (f64, f64), t: f64) -> f64 {
    lo + (hi - lo) * t
}

#[inline]
fn to_u8(v: f64) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Paint a 1D slider track (`width x height` RGBA8) with transparent gaps outside active gamuts.
pub fn paint_slider(
    cache: &mut PixelCache,
    key: u64,
    width: usize,
    height: usize,
    axis: Axis,
    col: Oklch,
    layers: Layers,
) {
    if width == 0 || height == 0 {
        return;
    }
    if cache.key == key && cache.width == width && cache.height == height && !cache.rgba.is_empty()
    {
        return;
    }
    cache.key = key;
    cache.width = width;
    cache.height = height;
    cache.rgba.clear();
    cache.rgba.resize(width * height * 4, 0);

    let active = active_gamuts(layers);
    let mut row = vec![0u8; width * 4];
    let mut v = (col.l, col.c, col.h);
    let range = axis.range();
    for i in 0..width {
        let t = (i as f64 + 0.5) / width as f64;
        axis.set(&mut v, lerp(range, t));
        let Some(lv) = level(v.0, v.1, v.2, active) else {
            continue;
        };
        let [r, g, b] = oklch_to_encoded(v.0, v.1, v.2, Gamut::Srgb);
        let p = i * 4;
        row[p] = to_u8(r);
        row[p + 1] = to_u8(g);
        row[p + 2] = to_u8(b);
        // Subtle alpha tint distinguishes P3/Rec2020 zones even on sRGB displays.
        row[p + 3] = match lv {
            0 => 255,
            1 => 235,
            _ => 210,
        };
    }
    for y in 0..height {
        let dst = y * width * 4;
        cache.rgba[dst..dst + width * 4].copy_from_slice(&row);
    }
}

/// Paint a 2D gamut cross-section (`x` horizontal, `y` vertical) with gamut-edge outlines.
#[allow(clippy::too_many_arguments)]
pub fn paint_field(
    cache: &mut PixelCache,
    key: u64,
    width: usize,
    height: usize,
    x: Axis,
    y: Axis,
    col: Oklch,
    layers: Layers,
) {
    if width == 0 || height == 0 {
        return;
    }
    if cache.key == key && cache.width == width && cache.height == height && !cache.rgba.is_empty()
    {
        return;
    }
    cache.key = key;
    cache.width = width;
    cache.height = height;
    cache.rgba.clear();
    cache.rgba.resize(width * height * 4, 0);

    let active = active_gamuts(layers);
    let mut top = vec![vec![-1i32; width]; active.len()];
    let mut bot = vec![vec![-1i32; width]; active.len()];
    let mut v = (col.l, col.c, col.h);
    let rx = x.range();
    let ry = y.range();

    for i in 0..width {
        x.set(&mut v, lerp(rx, (i as f64 + 0.5) / width as f64));
        for j in 0..height {
            y.set(&mut v, lerp(ry, 1.0 - (j as f64 + 0.5) / height as f64));
            let Some(lv) = level(v.0, v.1, v.2, active) else {
                continue;
            };
            let [r, g, b] = oklch_to_encoded(v.0, v.1, v.2, Gamut::Srgb);
            let p = (j * width + i) * 4;
            cache.rgba[p] = to_u8(r);
            cache.rgba[p + 1] = to_u8(g);
            cache.rgba[p + 2] = to_u8(b);
            cache.rgba[p + 3] = 255;
            for k in lv..active.len() {
                if top[k][i] < 0 {
                    top[k][i] = j as i32;
                }
                bot[k][i] = j as i32;
            }
        }
    }

    // Draw dark gamut edge outlines directly into the RGBA buffer.
    let blend_dark = |rgba: &mut [u8], ix: usize, iy: usize| {
        if ix >= width || iy >= height {
            return;
        }
        let p = (iy * width + ix) * 4;
        if rgba[p + 3] == 0 {
            rgba[p] = 0;
            rgba[p + 1] = 0;
            rgba[p + 2] = 0;
            rgba[p + 3] = 115;
        } else {
            // Multiply by ~0.55 for crisp dark contour
            rgba[p] = ((u16::from(rgba[p]) * 140) / 255) as u8;
            rgba[p + 1] = ((u16::from(rgba[p + 1]) * 140) / 255) as u8;
            rgba[p + 2] = ((u16::from(rgba[p + 2]) * 140) / 255) as u8;
        }
    };
    let h_last = (height as i32) - 1;
    for k in 0..active.len() {
        for i in 0..width {
            let t = top[k][i];
            if t > 0 {
                blend_dark(&mut cache.rgba, i, t as usize);
            }
            let b = bot[k][i];
            if b >= 0 && b < h_last {
                blend_dark(&mut cache.rgba, i, b as usize);
            }
        }
    }
}

/// Precomputed 3D point cloud shell for a gamut surface.
#[derive(Debug, Clone)]
pub struct GamutShell {
    /// Unit-space `(x, y, z)` coordinates.
    pos: Vec<[f32; 3]>,
    /// Pre-encoded sRGB `[r, g, b]` bytes.
    rgb: Vec<[u8; 3]>,
}

/// Orthographic 3D gamut solid renderer.
#[derive(Debug, Clone)]
pub struct Cloud3d {
    /// Horizontal rotation in radians.
    pub yaw: f32,
    /// Vertical tilt in radians (`-1.4..=1.4`).
    pub pitch: f32,
    srgb: Option<GamutShell>,
    p3: Option<GamutShell>,
    rec2020: Option<GamutShell>,
    /// Rendered RGBA cache.
    pub cache: PixelCache,
}

impl Default for Cloud3d {
    fn default() -> Self {
        Self {
            yaw: -0.7,
            pitch: 0.38,
            srgb: None,
            p3: None,
            rec2020: None,
            cache: PixelCache::default(),
        }
    }
}

impl Cloud3d {
    /// Reset camera angle to default.
    pub fn reset(&mut self) {
        self.yaw = -0.7;
        self.pitch = 0.38;
        self.cache.key = 0;
    }

    fn build_shell(gamut: Gamut) -> GamutShell {
        const L_STEPS: usize = 52;
        const H_STEPS: usize = 120;
        let total = L_STEPS * H_STEPS;
        let mut pos = Vec::with_capacity(total);
        let mut rgb = Vec::with_capacity(total);
        for i in 0..L_STEPS {
            let l = (i as f64 + 0.5) / L_STEPS as f64;
            for j in 0..H_STEPS {
                let h = (j as f64 / H_STEPS as f64) * 360.0;
                let c = max_chroma(l, h, gamut);
                let hr = h.to_radians();
                pos.push([
                    ((c * hr.cos()) / C_MAX) as f32,
                    ((l - 0.5) * 1.8) as f32,
                    ((c * hr.sin()) / C_MAX) as f32,
                ]);
                let [r, g, b] = oklch_to_encoded(l, c, h, Gamut::Srgb);
                rgb.push([to_u8(r), to_u8(g), to_u8(b)]);
            }
        }
        GamutShell { pos, rgb }
    }

    fn ensure_shells(&mut self, layers: Layers) {
        if self.srgb.is_none() {
            self.srgb = Some(Self::build_shell(Gamut::Srgb));
        }
        if (layers.p3 || layers.rec2020) && self.p3.is_none() {
            self.p3 = Some(Self::build_shell(Gamut::P3));
        }
        if layers.rec2020 && self.rec2020.is_none() {
            self.rec2020 = Some(Self::build_shell(Gamut::Rec2020));
        }
    }

    /// Render the 3D gamut solid + current color marker into `self.cache`.
    pub fn paint(&mut self, key: u64, width: usize, height: usize, col: Oklch, layers: Layers) {
        if width == 0 || height == 0 {
            return;
        }
        if self.cache.key == key
            && self.cache.width == width
            && self.cache.height == height
            && !self.cache.rgba.is_empty()
        {
            return;
        }
        self.ensure_shells(layers);
        self.cache.key = key;
        self.cache.width = width;
        self.cache.height = height;
        self.cache.rgba.clear();
        self.cache.rgba.resize(width * height * 4, 0);

        let scale = (width.min(height) as f32) * 0.44;
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let (sin_y, cos_y) = self.yaw.sin_cos();
        let (sin_p, cos_p) = self.pitch.sin_cos();

        let project = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
            let x1 = x * cos_y + z * sin_y;
            let z1 = -x * sin_y + z * cos_y;
            let y1 = y * cos_p - z1 * sin_p;
            let z2 = y * sin_p + z1 * cos_p;
            (cx + x1 * scale, cy - y1 * scale, z2)
        };

        const BINS: usize = 128;
        type BinPoint = (i32, i32, u8, [u8; 3]);
        let mut bins: Vec<Vec<BinPoint>> = vec![Vec::new(); BINS];
        let mut push_shell = |shell: &GamutShell, alpha: u8| {
            for (p, &rgb) in shell.pos.iter().zip(&shell.rgb) {
                let (sx, sy, depth) = project(p[0], p[1], p[2]);
                let bin = ((((depth + 1.6) / 3.2) * BINS as f32) as isize)
                    .clamp(0, (BINS - 1) as isize) as usize;
                bins[bin].push((sx.round() as i32, sy.round() as i32, alpha, rgb));
            }
        };

        if let Some(s) = &self.srgb {
            push_shell(s, 255);
        }
        if (layers.p3 || layers.rec2020)
            && let Some(s) = &self.p3
        {
            push_shell(s, 82);
        }
        if layers.rec2020
            && let Some(s) = &self.rec2020
        {
            push_shell(s, 56);
        }

        let rgba = &mut self.cache.rgba;
        for bin in &bins {
            for &(sx, sy, alpha, [r, g, b]) in bin {
                for dy in -1..=1 {
                    let py = sy + dy;
                    if py < 0 || py >= height as i32 {
                        continue;
                    }
                    for dx in -1..=1 {
                        let px = sx + dx;
                        if px < 0 || px >= width as i32 {
                            continue;
                        }
                        let idx = (py as usize * width + px as usize) * 4;
                        if alpha == 255 || rgba[idx + 3] == 0 {
                            rgba[idx] = r;
                            rgba[idx + 1] = g;
                            rgba[idx + 2] = b;
                            rgba[idx + 3] = alpha;
                        } else {
                            let a = u16::from(alpha);
                            let inv = 255 - a;
                            rgba[idx] = ((u16::from(r) * a + u16::from(rgba[idx]) * inv) / 255) as u8;
                            rgba[idx + 1] =
                                ((u16::from(g) * a + u16::from(rgba[idx + 1]) * inv) / 255) as u8;
                            rgba[idx + 2] =
                                ((u16::from(b) * a + u16::from(rgba[idx + 2]) * inv) / 255) as u8;
                            rgba[idx + 3] = 255;
                        }
                    }
                }
            }
        }

        // Draw current color marker dot with white+dark ring.
        let hr = col.h.to_radians();
        let (mx, my, _) = project(
            ((col.c * hr.cos()) / C_MAX) as f32,
            ((col.l - 0.5) * 1.8) as f32,
            ((col.c * hr.sin()) / C_MAX) as f32,
        );
        let [mr, mg, mb] = oklch_to_encoded(col.l, col.c, col.h, Gamut::Srgb);
        let fill = [to_u8(mr), to_u8(mg), to_u8(mb)];
        let imx = mx.round() as i32;
        let imy = my.round() as i32;
        for dy in -7..=7 {
            let py = imy + dy;
            if py < 0 || py >= height as i32 {
                continue;
            }
            for dx in -7..=7 {
                let px = imx + dx;
                if px < 0 || px >= width as i32 {
                    continue;
                }
                let d2 = dx * dx + dy * dy;
                if d2 > 49 {
                    continue;
                }
                let idx = (py as usize * width + px as usize) * 4;
                let (c, a) = if d2 <= 20 {
                    (fill, 255)
                } else if d2 <= 36 {
                    ([255, 255, 255], 255)
                } else {
                    ([0, 0, 0], 180)
                };
                rgba[idx] = c[0];
                rgba[idx + 1] = c[1];
                rgba[idx + 2] = c[2];
                rgba[idx + 3] = a;
            }
        }
    }
}
