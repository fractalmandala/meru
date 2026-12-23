//! OKLCH color math, gamut boundaries, CSS Color 4 gamut mapping, parsing, and formatting.
//!
//! Ported faithfully from `oklch-lab/src/color.ts` to pure Rust. The OKLCH Lab, the Design
//! inspector, and the color boxes of the editor use this module.

/// An OKLCH color with opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Lightness in `[0.0, 1.0]`.
    pub l: f64,
    /// Chroma in `[0.0, C_MAX]`.
    pub c: f64,
    /// Hue in degrees `[0.0, 360.0)`.
    pub h: f64,
    /// Alpha in `[0.0, 1.0]`.
    pub a: f64,
}

/// Supported RGB color gamuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gamut {
    /// Standard sRGB gamut.
    Srgb,
    /// Display P3 wide gamut.
    P3,
    /// ITU-R BT.2020 ultra-wide gamut.
    Rec2020,
}

/// Format identifiers displayed in OKLCH Lab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatId {
    /// CSS `oklch(...)`.
    Oklch,
    /// Hex `#rrggbb` / `#rrggbbaa`.
    Hex,
    /// CSS `rgb(...)` / `rgba(...)`.
    Rgb,
    /// CSS `hsl(...)` / `hsla(...)`.
    Hsl,
}

impl FormatId {
    /// All four formats in display order.
    pub const ALL: [Self; 4] = [Self::Oklch, Self::Hex, Self::Rgb, Self::Hsl];

    /// Short uppercase label for the UI.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Oklch => "OKLCH",
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
            Self::Hsl => "HSL",
        }
    }

    /// Zero-based index into [`Self::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Self::Oklch => 0,
            Self::Hex => 1,
            Self::Rgb => 2,
            Self::Hsl => 3,
        }
    }

    /// Look up by index in [`Self::ALL`].
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Oklch),
            1 => Some(Self::Hex),
            2 => Some(Self::Rgb),
            3 => Some(Self::Hsl),
            _ => None,
        }
    }
}

/// Output formatting options.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    /// When `true`, emit CSS Color 4 space-separated `rgb(r g b / a)` and `hsl(h s% l% / a)`;
    /// when `false`, emit legacy comma-separated `rgb(r, g, b)` / `rgba(r, g, b, a)`.
    pub modern_syntax: bool,
    /// When `true`, emit uppercase hex digits (`#AABBCC`).
    pub hex_upper: bool,
}

/// Upper bound of the chroma axis; covers all of sRGB, Display P3, and Rec.2020.
pub const C_MAX: f64 = 0.4;

/// Chroma below this threshold is treated as achromatic (hue is meaningless).
pub const ACHROMATIC: f64 = 1e-4;

/// Small epsilon for gamut membership checks so floating-point round-trips stay in-gamut.
const GAMUT_EPS: f64 = 1e-4;

/// CSS Color 4 Just-Noticeable-Difference threshold for `OKLab` binary-search gamut mapping.
const JND: f64 = 0.02;

/// Number of binary search iterations for `max_chroma`.
const BISECT_STEPS: usize = 20;

type Mat3 = [f64; 9];

/// Linear sRGB -> XYZ D65.
const SRGB_TO_XYZ: Mat3 = [
    0.4123907992659595,
    0.357584339383878,
    0.1804807884018343,
    0.21263900587151036,
    0.715168678767756,
    0.07219231536073371,
    0.01933081871559185,
    0.11919477979462599,
    0.9505321522496607,
];

/// XYZ D65 -> linear Display P3.
const XYZ_TO_P3: Mat3 = [
    2.493496911941425,
    -0.9313836179191239,
    -0.40271078445071684,
    -0.8294889695615747,
    1.7626640603183463,
    0.023624685841943577,
    0.03584583024378447,
    -0.07617238926804182,
    0.9568845240076872,
];

/// XYZ D65 -> linear Rec.2020.
const XYZ_TO_REC2020: Mat3 = [
    1.716651187971268,
    -0.355670783776392,
    -0.25336628137366,
    -0.666684351832489,
    1.616481236634939,
    0.015768545813911,
    0.017639857445311,
    -0.042770613257809,
    0.942103121235474,
];

/// Linear sRGB -> linear Display P3 (pre-multiplied).
const SRGB_TO_P3: Mat3 = mul_mat3(XYZ_TO_P3, SRGB_TO_XYZ);

/// Linear sRGB -> linear Rec.2020 (pre-multiplied).
const SRGB_TO_REC2020: Mat3 = mul_mat3(XYZ_TO_REC2020, SRGB_TO_XYZ);

const fn mul_mat3(a: Mat3, b: Mat3) -> Mat3 {
    let mut o = [0.0; 9];
    let mut r = 0;
    while r < 3 {
        let mut c = 0;
        while c < 3 {
            o[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
            c += 1;
        }
        r += 1;
    }
    o
}

#[inline]
fn mul3(m: &Mat3, x: f64, y: f64, z: f64) -> [f64; 3] {
    [
        m[0] * x + m[1] * y + m[2] * z,
        m[3] * x + m[4] * y + m[5] * z,
        m[6] * x + m[7] * y + m[8] * z,
    ]
}

#[inline]
fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn mod360(h: f64) -> f64 {
    ((h % 360.0) + 360.0) % 360.0
}

#[inline]
fn srgb_to_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(v: f64) -> f64 {
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn linear_to_rec2020(v: f64) -> f64 {
    const A: f64 = 1.09929682680944;
    const B: f64 = 0.018053968510807;
    if v < B {
        4.5 * v
    } else {
        A * v.powf(0.45) - (A - 1.0)
    }
}

/// Convert `OKLab` `(L, a, b)` to linear sRGB (unclamped).
#[inline]
pub fn oklab_to_linear_srgb(l: f64, a: f64, b: f64) -> [f64; 3] {
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;
    [
        4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3,
        -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3,
        -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3,
    ]
}

/// Convert linear sRGB to `OKLab` `(L, a, b)`.
#[inline]
pub fn linear_srgb_to_oklab(r: f64, g: f64, b: f64) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// Convert OKLCH `(l, c, h)` to linear RGB in the specified `gamut` (unclamped).
#[inline]
pub fn oklch_to_linear(l: f64, c: f64, h: f64, gamut: Gamut) -> [f64; 3] {
    let hr = h.to_radians();
    let srgb = oklab_to_linear_srgb(l, c * hr.cos(), c * hr.sin());
    match gamut {
        Gamut::Srgb => srgb,
        Gamut::P3 => mul3(&SRGB_TO_P3, srgb[0], srgb[1], srgb[2]),
        Gamut::Rec2020 => mul3(&SRGB_TO_REC2020, srgb[0], srgb[1], srgb[2]),
    }
}

/// Convert OKLCH `(l, c, h)` to gamma-encoded `[0, 1]` RGB in `gamut` (clamped).
#[inline]
pub fn oklch_to_encoded(l: f64, c: f64, h: f64, gamut: Gamut) -> [f64; 3] {
    let [r, g, b] = oklch_to_linear(l, c, h, gamut);
    let enc = if gamut == Gamut::Rec2020 {
        linear_to_rec2020
    } else {
        linear_to_srgb
    };
    [enc(clamp01(r)), enc(clamp01(g)), enc(clamp01(b))]
}

/// Convert encoded sRGB `[0, 1]` + alpha to [`Oklch`].
pub fn srgb_to_oklch(r: f64, g: f64, b: f64, a: f64) -> Oklch {
    let [l, oa, ob] = linear_srgb_to_oklab(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b));
    let c = oa.hypot(ob);
    let h = if c < ACHROMATIC {
        0.0
    } else {
        mod360(ob.atan2(oa).to_degrees())
    };
    Oklch {
        l: clamp01(l),
        c: if c < ACHROMATIC { 0.0 } else { c },
        h,
        a: clamp01(a),
    }
}

/// Return `true` if `(l, c, h)` fits inside `gamut`.
#[inline]
pub fn in_gamut(l: f64, c: f64, h: f64, gamut: Gamut) -> bool {
    if !(0.0..=1.0).contains(&l) || c < 0.0 {
        return false;
    }
    let [r, g, b] = oklch_to_linear(l, c, h, gamut);
    let range = -GAMUT_EPS..=1.0 + GAMUT_EPS;
    range.contains(&r) && range.contains(&g) && range.contains(&b)
}

/// Smallest gamut containing `col`, or `None` if outside Rec.2020.
pub fn smallest_gamut(col: Oklch) -> Option<Gamut> {
    if in_gamut(col.l, col.c, col.h, Gamut::Srgb) {
        Some(Gamut::Srgb)
    } else if in_gamut(col.l, col.c, col.h, Gamut::P3) {
        Some(Gamut::P3)
    } else if in_gamut(col.l, col.c, col.h, Gamut::Rec2020) {
        Some(Gamut::Rec2020)
    } else {
        None
    }
}

/// Maximum in-gamut chroma at lightness `l` and hue `h` via binary search.
pub fn max_chroma(l: f64, h: f64, gamut: Gamut) -> f64 {
    if l <= 0.0 || l >= 1.0 {
        return 0.0;
    }
    let mut lo = 0.0;
    let mut hi = C_MAX;
    for _ in 0..BISECT_STEPS {
        let mid = 0.5 * (lo + hi);
        if in_gamut(l, mid, h, gamut) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Result of CSS Color 4 gamut mapping into sRGB.
#[derive(Debug, Clone, Copy)]
pub struct MappedSrgb {
    /// Gamma-encoded sRGB channels in `[0, 1]`.
    pub rgb: [f64; 3],
    /// Whether chroma reduction / gamut mapping was needed.
    pub mapped: bool,
}

/// Map an OKLCH color into sRGB following CSS Color 4 binary-search chroma reduction.
pub fn to_srgb_mapped(col: Oklch) -> MappedSrgb {
    if col.l <= 0.0 {
        return MappedSrgb {
            rgb: [0.0, 0.0, 0.0],
            mapped: col.c > ACHROMATIC,
        };
    }
    if col.l >= 1.0 {
        return MappedSrgb {
            rgb: [1.0, 1.0, 1.0],
            mapped: col.c > ACHROMATIC,
        };
    }
    if in_gamut(col.l, col.c, col.h, Gamut::Srgb) {
        let [r, g, b] = oklch_to_linear(col.l, col.c, col.h, Gamut::Srgb);
        return MappedSrgb {
            rgb: [
                linear_to_srgb(clamp01(r)),
                linear_to_srgb(clamp01(g)),
                linear_to_srgb(clamp01(b)),
            ],
            mapped: false,
        };
    }
    let hr = col.h.to_radians();
    let cos_h = hr.cos();
    let sin_h = hr.sin();
    let mut lo = 0.0;
    let mut hi = col.c;
    let mut best = [0.0, 0.0, 0.0];
    for _ in 0..BISECT_STEPS {
        let mid = 0.5 * (lo + hi);
        let lin = oklab_to_linear_srgb(col.l, mid * cos_h, mid * sin_h);
        let clipped = [clamp01(lin[0]), clamp01(lin[1]), clamp01(lin[2])];
        let [cl, ca, cb] = linear_srgb_to_oklab(clipped[0], clipped[1], clipped[2]);
        let dl = cl - col.l;
        let da = ca - mid * cos_h;
        let db = cb - mid * sin_h;
        let de = (dl * dl + da * da + db * db).sqrt();
        if de < JND {
            best = clipped;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    MappedSrgb {
        rgb: [
            linear_to_srgb(best[0]),
            linear_to_srgb(best[1]),
            linear_to_srgb(best[2]),
        ],
        mapped: true,
    }
}

/// Convert sRGB `[0, 1]` to HSL `(h: 0..360, s: 0..100, l: 0..100)`.
pub fn srgb_to_hsl(r: f64, g: f64, b: f64) -> [f64; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = 0.5 * (max + min);
    let s = if d == 0.0 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs())
    };
    let h = if d == 0.0 {
        0.0
    } else if (max - r).abs() < f64::EPSILON {
        60.0 * (((g - b) / d) % 6.0)
    } else if (max - g).abs() < f64::EPSILON {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    [mod360(h), s * 100.0, l * 100.0]
}

/// Convert HSL `(h: deg, s: 0..100, l: 0..100)` to encoded sRGB `[0, 1]`.
pub fn hsl_to_srgb(h: f64, s: f64, l: f64) -> [f64; 3] {
    let s = clamp01(s / 100.0);
    let l = clamp01(l / 100.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = mod360(h) / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r1, g1, b1) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - 0.5 * c;
    [r1 + m, g1 + m, b1 + m]
}

/// Format a floating-point number to at most `places` decimals with trailing zeroes stripped.
pub fn fmt_num(v: f64, places: usize) -> String {
    let factor = 10_f64.powi(places as i32);
    let rounded = (v * factor).round() / factor;
    let clean = if rounded.abs() < 1e-12 { 0.0 } else { rounded };
    let mut s = format!("{clean:.places$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_owned() } else { s }
}

/// Format an [`Oklch`] color in the requested [`FormatId`].
pub fn format_color(col: Oklch, fmt: FormatId, opts: FormatOptions) -> String {
    let has_alpha = col.a < 0.9995;
    let alpha = fmt_num(col.a, 3);
    match fmt {
        FormatId::Oklch => {
            let l = fmt_num(col.l * 100.0, 2);
            let c = fmt_num(col.c, 4);
            let h = if col.c < ACHROMATIC {
                "0".to_owned()
            } else {
                fmt_num(col.h, 2)
            };
            if has_alpha {
                format!("oklch({l}% {c} {h} / {alpha})")
            } else {
                format!("oklch({l}% {c} {h})")
            }
        }
        FormatId::Hex => {
            let [r, g, b] = to_srgb_mapped(col).rgb;
            let ri = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            let gi = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            let bi = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            let raw = if has_alpha {
                let ai = (col.a * 255.0).round().clamp(0.0, 255.0) as u8;
                format!("#{ri:02x}{gi:02x}{bi:02x}{ai:02x}")
            } else {
                format!("#{ri:02x}{gi:02x}{bi:02x}")
            };
            if opts.hex_upper {
                raw.to_uppercase()
            } else {
                raw
            }
        }
        FormatId::Rgb => {
            let [r, g, b] = to_srgb_mapped(col).rgb;
            let ri = (r * 255.0).round().clamp(0.0, 255.0) as u8;
            let gi = (g * 255.0).round().clamp(0.0, 255.0) as u8;
            let bi = (b * 255.0).round().clamp(0.0, 255.0) as u8;
            if opts.modern_syntax {
                if has_alpha {
                    format!("rgb({ri} {gi} {bi} / {alpha})")
                } else {
                    format!("rgb({ri} {gi} {bi})")
                }
            } else if has_alpha {
                format!("rgba({ri}, {gi}, {bi}, {alpha})")
            } else {
                format!("rgb({ri}, {gi}, {bi})")
            }
        }
        FormatId::Hsl => {
            let [r, g, b] = to_srgb_mapped(col).rgb;
            let [h, s, l] = srgb_to_hsl(r, g, b);
            let hs = fmt_num(h, 1);
            let ss = fmt_num(s, 1);
            let ls = fmt_num(l, 1);
            if opts.modern_syntax {
                if has_alpha {
                    format!("hsl({hs} {ss}% {ls}% / {alpha})")
                } else {
                    format!("hsl({hs} {ss}% {ls}%)")
                }
            } else if has_alpha {
                format!("hsla({hs}, {ss}%, {ls}%, {alpha})")
            } else {
                format!("hsl({hs}, {ss}%, {ls}%)")
            }
        }
    }
}

/// Parse a user-entered color string in HEX, `rgb()`/`rgba()`, `hsl()`/`hsla()`, `oklch()`,
/// Rust/gpui `rgb(0x...)`/`rgba(0x...)`, or CSS named colors.
pub fn parse_color(input: &str) -> Option<Oklch> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lower = s.to_ascii_lowercase();
    if let Some(inner) = strip_call(&lower, "oklch") {
        return parse_oklch(inner);
    }
    if let Some(inner) = strip_call(&lower, "rgba").or_else(|| strip_call(&lower, "rgb")) {
        return parse_rgb(inner);
    }
    if let Some(inner) = strip_call(&lower, "hsla").or_else(|| strip_call(&lower, "hsl")) {
        return parse_hsl(inner);
    }
    // Bare 3/4/6/8 hex without `#` if it's pure hex digits and 6 or 8 chars
    if (s.len() == 6 || s.len() == 8) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return parse_hex(s);
    }
    parse_named_color(&lower)
}

fn strip_call<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(name)?.trim_start();
    let rest = rest.strip_prefix('(')?;
    let rest = rest.strip_suffix(')')?;
    Some(rest.trim())
}

fn parse_hex(hex: &str) -> Option<Oklch> {
    let bytes = hex.as_bytes();
    let (r, g, b, a) = match bytes.len() {
        3 => (
            hex_nibble(bytes[0])? * 17,
            hex_nibble(bytes[1])? * 17,
            hex_nibble(bytes[2])? * 17,
            255,
        ),
        4 => (
            hex_nibble(bytes[0])? * 17,
            hex_nibble(bytes[1])? * 17,
            hex_nibble(bytes[2])? * 17,
            hex_nibble(bytes[3])? * 17,
        ),
        6 => (
            hex_byte(bytes[0], bytes[1])?,
            hex_byte(bytes[2], bytes[3])?,
            hex_byte(bytes[4], bytes[5])?,
            255,
        ),
        8 => (
            hex_byte(bytes[0], bytes[1])?,
            hex_byte(bytes[2], bytes[3])?,
            hex_byte(bytes[4], bytes[5])?,
            hex_byte(bytes[6], bytes[7])?,
        ),
        _ => return None,
    };
    Some(srgb_to_oklch(
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
        f64::from(a) / 255.0,
    ))
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some((hex_nibble(hi)? << 4) | hex_nibble(lo)?)
}

fn split_args(inner: &str) -> (Vec<&str>, Option<&str>) {
    if let Some((head, tail)) = inner.split_once('/') {
        let parts: Vec<&str> = head
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .collect();
        (parts, Some(tail.trim()))
    } else {
        let parts: Vec<&str> = inner
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .collect();
        if parts.len() == 4 {
            (parts[..3].to_vec(), Some(parts[3]))
        } else {
            (parts, None)
        }
    }
}

fn parse_alpha(tok: Option<&str>) -> Option<f64> {
    let Some(tok) = tok else {
        return Some(1.0);
    };
    if let Some(pct) = tok.strip_suffix('%') {
        Some(clamp01(pct.trim().parse::<f64>().ok()? / 100.0))
    } else {
        Some(clamp01(tok.trim().parse::<f64>().ok()?))
    }
}

fn parse_angle(tok: &str) -> Option<f64> {
    let tok = tok.trim();
    if tok == "none" {
        return Some(0.0);
    }
    // `grad` before `rad`: "200grad" also ends with "rad".
    if let Some(v) = tok.strip_suffix("deg") {
        Some(mod360(v.trim().parse::<f64>().ok()?))
    } else if let Some(v) = tok.strip_suffix("grad") {
        Some(mod360(v.trim().parse::<f64>().ok()? * 0.9))
    } else if let Some(v) = tok.strip_suffix("rad") {
        Some(mod360(v.trim().parse::<f64>().ok()?.to_degrees()))
    } else if let Some(v) = tok.strip_suffix("turn") {
        Some(mod360(v.trim().parse::<f64>().ok()? * 360.0))
    } else {
        Some(mod360(tok.parse::<f64>().ok()?))
    }
}

fn parse_oklch(inner: &str) -> Option<Oklch> {
    let (parts, alpha_tok) = split_args(inner);
    if parts.len() != 3 {
        return None;
    }
    let l = if let Some(pct) = parts[0].strip_suffix('%') {
        clamp01(pct.parse::<f64>().ok()? / 100.0)
    } else {
        clamp01(parts[0].parse::<f64>().ok()?)
    };
    let c = if let Some(pct) = parts[1].strip_suffix('%') {
        (pct.parse::<f64>().ok()? / 100.0 * C_MAX).clamp(0.0, C_MAX)
    } else {
        parts[1].parse::<f64>().ok()?.clamp(0.0, C_MAX)
    };
    let h = parse_angle(parts[2])?;
    let a = parse_alpha(alpha_tok)?;
    Some(Oklch { l, c, h, a })
}

fn parse_rgb(inner: &str) -> Option<Oklch> {
    // Support Rust / GPUI `rgb(0xRRGGBB)` and `rgba(0xRRGGBBAA)`
    if let Some(hex) = inner.strip_prefix("0x")
        && (hex.len() == 6 || hex.len() == 8)
    {
        return parse_hex(hex);
    }
    let (parts, alpha_tok) = split_args(inner);
    if parts.len() != 3 {
        return None;
    }
    let ch = |tok: &str| -> Option<f64> {
        if let Some(pct) = tok.strip_suffix('%') {
            Some(clamp01(pct.parse::<f64>().ok()? / 100.0))
        } else {
            Some(clamp01(tok.parse::<f64>().ok()? / 255.0))
        }
    };
    let r = ch(parts[0])?;
    let g = ch(parts[1])?;
    let b = ch(parts[2])?;
    let a = parse_alpha(alpha_tok)?;
    Some(srgb_to_oklch(r, g, b, a))
}

fn parse_hsl(inner: &str) -> Option<Oklch> {
    let (parts, alpha_tok) = split_args(inner);
    if parts.len() != 3 {
        return None;
    }
    let h = parse_angle(parts[0])?;
    let s = parts[1]
        .strip_suffix('%')
        .unwrap_or(parts[1])
        .parse::<f64>()
        .ok()?;
    let l = parts[2]
        .strip_suffix('%')
        .unwrap_or(parts[2])
        .parse::<f64>()
        .ok()?;
    let a = parse_alpha(alpha_tok)?;
    let [r, g, b] = hsl_to_srgb(h, s, l);
    Some(srgb_to_oklch(r, g, b, a))
}

/// Find a color literal around `col_byte` inside `line`, returning the matched slice.
pub fn color_literal_at(line: &str, col_byte: usize) -> Option<&str> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        // Check hex `#...`
        if bytes[i] == b'#' {
            let start = i;
            i += 1;
            while i < len && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            let hex_len = i - start - 1;
            if matches!(hex_len, 3 | 4 | 6 | 8) && col_byte >= start && col_byte <= i {
                return Some(&line[start..i]);
            }
            continue;
        }
        // Check functional color `oklch(...)`, `rgb(...)`, `rgba(...)`, `hsl(...)`, `hsla(...)`
        for prefix in ["oklch(", "rgba(", "rgb(", "hsla(", "hsl("] {
            if line[i..].len() >= prefix.len()
                && line[i..i + prefix.len()].eq_ignore_ascii_case(prefix)
                && let Some(rel_end) = line[i..].find(')')
            {
                let end = i + rel_end + 1;
                if col_byte >= i && col_byte <= end && parse_color(&line[i..end]).is_some() {
                    return Some(&line[i..end]);
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    None
}

fn parse_named_color(name: &str) -> Option<Oklch> {
    let hex = match name {
        "transparent" => "00000000",
        "black" => "000000",
        "white" => "ffffff",
        "red" => "ff0000",
        "green" => "008000",
        "lime" => "00ff00",
        "blue" => "0000ff",
        "yellow" => "ffff00",
        "cyan" | "aqua" => "00ffff",
        "magenta" | "fuchsia" => "ff00ff",
        "gray" | "grey" => "808080",
        "silver" => "c0c0c0",
        "maroon" => "800000",
        "olive" => "808000",
        "purple" => "800080",
        "teal" => "008080",
        "navy" => "000080",
        "orange" => "ffa500",
        "coral" => "ff7f50",
        "tomato" => "ff6347",
        "crimson" => "dc143c",
        "gold" => "ffd700",
        "indigo" => "4b0082",
        "violet" => "ee82ee",
        "pink" => "ffc0cb",
        "hotpink" => "ff69b4",
        "rebeccapurple" => "663399",
        "cornflowerblue" => "6495ed",
        "dodgerblue" => "1e90ff",
        "royalblue" => "4169e1",
        "steelblue" => "4682b4",
        "slategray" | "slategrey" => "708090",
        "darkslategray" | "darkslategrey" => "2f4f4f",
        "lightgray" | "lightgrey" => "d3d3d3",
        "darkgray" | "darkgrey" => "a9a9a9",
        "dimgray" | "dimgrey" => "696969",
        "whitesmoke" => "f5f5f5",
        "ivory" => "fffff0",
        "beige" => "f5f5dc",
        "linen" => "faf0e6",
        "mintcream" => "f5fffa",
        "aliceblue" => "f0f8ff",
        "lavender" => "e6e6fa",
        "salmon" => "fa8072",
        "khaki" => "f0e68c",
        "plum" => "dda0dd",
        "orchid" => "da70d6",
        "turquoise" => "40e0d0",
        "seagreen" => "2e8b57",
        "forestgreen" => "228b22",
        "chocolate" => "d2691e",
        "sienna" => "a0522d",
        "peru" => "cd853f",
        "tan" => "d2b48c",
        "wheat" => "f5deb3",
        "snow" => "fffafa",
        "midnightblue" => "191970",
        "skyblue" => "87ceeb",
        "deepskyblue" => "00bfff",
        "springgreen" => "00ff7f",
        "chartreuse" => "7fff00",
        "orangered" => "ff4500",
        "firebrick" => "b22222",
        "brown" => "a52a2a",
        _ => return None,
    };
    parse_hex(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_losslessly() {
        for hex in [
            "#000000",
            "#ffffff",
            "#ff5500",
            "#3b82f6",
            "#663399",
            "#12345680",
        ] {
            let parsed = parse_color(hex).expect("valid hex");
            let formatted = format_color(parsed, FormatId::Hex, FormatOptions::default());
            assert_eq!(formatted, hex, "round-trip failed for {hex}");
        }
    }

    #[test]
    fn oklch_rgb_hsl_and_named_parsing() {
        let c = parse_color("oklch(70% 0.1 143)").expect("oklch");
        assert!((c.l - 0.7).abs() < 1e-6);
        assert!((c.c - 0.1).abs() < 1e-6);
        assert!((c.h - 143.0).abs() < 1e-6);
        assert_eq!(smallest_gamut(c), Some(Gamut::Srgb));

        let p3 = Oklch {
            l: 0.7,
            c: 0.28,
            h: 145.0,
            a: 1.0,
        };
        assert_eq!(smallest_gamut(p3), Some(Gamut::P3));
        assert!(to_srgb_mapped(p3).mapped);

        assert!(parse_color("rgb(255, 128, 0)").is_some());
        assert!(parse_color("rgb(255 128 0 / 0.5)").is_some());
        assert!(parse_color("rgba(0x3b82f6ff)").is_some());
        assert!(parse_color("hsl(210, 80%, 50%)").is_some());
        assert!(parse_color("rebeccapurple").is_some());
    }

    #[test]
    fn hue_units() {
        let hue = |code: &str| parse_color(code).unwrap().h;
        assert!((hue("oklch(70% 0.1 200grad)") - 180.0).abs() < 1e-9);
        assert!((hue("oklch(70% 0.1 0.5turn)") - 180.0).abs() < 1e-9);
        assert!((hue("oklch(70% 0.1 3.14159265rad)") - 180.0).abs() < 1e-6);
        assert!((hue("oklch(70% 0.1 180deg)") - 180.0).abs() < 1e-9);
    }

    #[test]
    fn finds_color_literal_under_cursor() {
        let line = "  color: oklch(70% 0.1 143); background: #3b82f6;";
        assert_eq!(color_literal_at(line, 12), Some("oklch(70% 0.1 143)"));
        assert_eq!(color_literal_at(line, 44), Some("#3b82f6"));
        assert_eq!(color_literal_at(line, 2), None);
    }
}
