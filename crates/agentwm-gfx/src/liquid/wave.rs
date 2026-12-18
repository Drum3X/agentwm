//! The timeline of the wave Sweep turns a page behind: where its front, its colour, its edges and
//! its particles are at each moment. Ported from `src/components/liquid-glass/glass-wave-model.ts`
//! of github.com/bilalgursen/liquid-glass at ce60ac1, which takes it whole from Distortion Waves
//! 0.1.0 by Jakub Antalik (github.com/Jakubantalik/Libraries.dev,
//! packages/distortion-waves/src/model.ts, 2ac798e).
//!
//! MIT License. Copyright (c) 2026 Jakub Antalik.
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this software
//! and associated documentation files (the "Software"), to deal in the Software without
//! restriction, including without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
//! Software is furnished to do so, subject to the following conditions: The above copyright
//! notice and this permission notice shall be included in all copies or substantial portions of
//! the Software.
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
//! BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
//! NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//! DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! Everything is a pure function of one progress number. Lengths are in points, times in
//! seconds. Computed in f64, as JavaScript does: the particles' hashes depend on it.

use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveType {
    Vertical,
    Horizontal,
    Center,
}

pub type Rgb = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteName {
    Colorful,
    Green,
    Ocean,
    Sunset,
    Mono,
}

/// `builtin` stands for the kit's object identity: only a palette taken from `PALETTES` (not one
/// equal to it) has a light version.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub colors: Vec<Rgb>,
    /// The fringe riding ahead of the front.
    pub ahead: Rgb,
    /// The fringe trailing behind it.
    pub behind: Rgb,
    pub builtin: Option<(PaletteName, bool)>,
}

fn named(
    colors: [[f64; 3]; 7],
    ahead: Rgb,
    behind: Rgb,
    name: PaletteName,
    light: bool,
) -> Palette {
    Palette {
        colors: colors.to_vec(),
        ahead,
        behind,
        builtin: Some((name, light)),
    }
}

pub fn palette(name: PaletteName) -> Palette {
    use PaletteName::*;
    match name {
        Colorful => named(
            [
                [255.0, 201.0, 21.0],
                [126.0, 196.0, 255.0],
                [180.0, 40.0, 230.0],
                [235.0, 100.0, 160.0],
                [255.0, 176.0, 122.0],
                [154.0, 160.0, 255.0],
                [127.0, 217.0, 238.0],
            ],
            [255.0, 122.0, 182.0],
            [90.0, 190.0, 255.0],
            name,
            false,
        ),
        Green => named(
            [
                [53.0, 186.0, 0.0],
                [140.0, 235.0, 90.0],
                [0.0, 196.0, 110.0],
                [190.0, 250.0, 130.0],
                [40.0, 160.0, 60.0],
                [110.0, 225.0, 160.0],
                [90.0, 210.0, 40.0],
            ],
            [196.0, 255.0, 120.0],
            [0.0, 150.0, 70.0],
            name,
            false,
        ),
        Ocean => named(
            [
                [40.0, 120.0, 255.0],
                [90.0, 200.0, 255.0],
                [20.0, 80.0, 200.0],
                [120.0, 230.0, 240.0],
                [60.0, 150.0, 255.0],
                [150.0, 180.0, 255.0],
                [0.0, 180.0, 220.0],
            ],
            [150.0, 230.0, 255.0],
            [30.0, 70.0, 220.0],
            name,
            false,
        ),
        Sunset => named(
            [
                [255.0, 140.0, 60.0],
                [255.0, 90.0, 120.0],
                [255.0, 200.0, 80.0],
                [240.0, 70.0, 90.0],
                [255.0, 170.0, 120.0],
                [220.0, 90.0, 200.0],
                [255.0, 120.0, 80.0],
            ],
            [255.0, 220.0, 120.0],
            [200.0, 60.0, 160.0],
            name,
            false,
        ),
        Mono => named(
            [
                [240.0, 240.0, 245.0],
                [200.0, 205.0, 215.0],
                [255.0, 255.0, 255.0],
                [170.0, 175.0, 190.0],
                [225.0, 228.0, 235.0],
                [190.0, 195.0, 205.0],
                [245.0, 245.0, 250.0],
            ],
            [255.0, 255.0, 255.0],
            [160.0, 165.0, 180.0],
            name,
            false,
        ),
    }
}

/// The palettes on a light surface: the same hues less their pale tints.
pub fn light_palette_of(name: PaletteName) -> Palette {
    use PaletteName::*;
    match name {
        Colorful => named(
            [
                [255.0, 186.0, 0.0],
                [70.0, 160.0, 255.0],
                [180.0, 40.0, 230.0],
                [235.0, 90.0, 150.0],
                [255.0, 140.0, 80.0],
                [120.0, 110.0, 255.0],
                [40.0, 190.0, 220.0],
            ],
            [235.0, 90.0, 150.0],
            [70.0, 160.0, 255.0],
            name,
            true,
        ),
        Green => named(
            [
                [53.0, 186.0, 0.0],
                [40.0, 160.0, 60.0],
                [0.0, 196.0, 110.0],
                [90.0, 210.0, 40.0],
                [0.0, 150.0, 70.0],
                [60.0, 200.0, 120.0],
                [70.0, 180.0, 20.0],
            ],
            [53.0, 186.0, 0.0],
            [0.0, 150.0, 70.0],
            name,
            true,
        ),
        Ocean => named(
            [
                [40.0, 120.0, 255.0],
                [20.0, 80.0, 200.0],
                [60.0, 150.0, 255.0],
                [0.0, 140.0, 220.0],
                [30.0, 70.0, 220.0],
                [90.0, 130.0, 255.0],
                [0.0, 160.0, 230.0],
            ],
            [60.0, 150.0, 255.0],
            [30.0, 70.0, 220.0],
            name,
            true,
        ),
        Sunset => named(
            [
                [255.0, 140.0, 60.0],
                [255.0, 90.0, 120.0],
                [240.0, 150.0, 40.0],
                [240.0, 70.0, 90.0],
                [255.0, 120.0, 80.0],
                [220.0, 90.0, 200.0],
                [235.0, 100.0, 60.0],
            ],
            [255.0, 140.0, 60.0],
            [200.0, 60.0, 160.0],
            name,
            true,
        ),
        Mono => named(
            [
                [150.0, 154.0, 162.0],
                [120.0, 124.0, 134.0],
                [175.0, 178.0, 186.0],
                [105.0, 109.0, 118.0],
                [140.0, 144.0, 152.0],
                [165.0, 168.0, 176.0],
                [128.0, 132.0, 140.0],
            ],
            [175.0, 178.0, 186.0],
            [100.0, 104.0, 112.0],
            name,
            true,
        ),
    }
}

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// One colour, lighter ahead of the front and deeper behind it.
pub fn single_palette(c: Rgb) -> Palette {
    Palette {
        colors: vec![c, mix(c, [255.0; 3], 0.25), c, mix(c, [0.0; 3], 0.15)],
        ahead: mix(c, [255.0; 3], 0.45),
        behind: mix(c, [0.0; 3], 0.3),
        builtin: None,
    }
}

/// One colour for a light surface: no pale tint ahead of the front.
pub fn light_single_palette(c: Rgb) -> Palette {
    Palette {
        colors: vec![c, mix(c, [255.0; 3], 0.1), c, mix(c, [0.0; 3], 0.15)],
        ahead: c,
        behind: mix(c, [0.0; 3], 0.3),
        builtin: None,
    }
}

/// A palette's light-surface version: a built-in palette's own light one; any other as it is.
pub fn light_palette(p: &Palette) -> Palette {
    match p.builtin {
        Some((name, false)) => light_palette_of(name),
        _ => p.clone(),
    }
}

/// How the wave changes on a light surface (colour, blur, trail).
pub const LIGHT_COLOUR: f64 = 0.6;
pub const LIGHT_BLUR: f64 = 0.35;
pub const LIGHT_TRAIL: f64 = 0.5;

pub fn light_style(s: &WaveStyle) -> WaveStyle {
    let mut o = s.clone();
    o.strength *= LIGHT_COLOUR;
    o.rim_strength *= LIGHT_COLOUR;
    o.hairline_opacity *= LIGHT_COLOUR;
    o.gather_glow *= LIGHT_COLOUR;
    o.blur *= LIGHT_BLUR;
    o.blur_behind *= LIGHT_TRAIL;
    if matches!(s.palette.builtin, Some((PaletteName::Mono, _))) {
        o.hairline_opacity = 0.0;
    }
    o.palette = light_palette(&s.palette);
    o
}

pub fn hex_to_rgb(hex: &str) -> Rgb {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [
        ((v >> 16) & 255) as f64,
        ((v >> 8) & 255) as f64,
        (v & 255) as f64,
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub struct WaveStyle {
    pub kind: WaveType,
    pub anticipation: f64,
    pub travel: f64,
    pub launch_gap: f64,
    pub linger: f64,
    pub rim_fade: f64,
    pub return_speed: f64,
    pub ease: Option<[f64; 4]>,
    pub pull: f64,
    pub inhale: f64,
    pub gather_glow: f64,
    pub gather_dots: f64,
    pub amplitude: f64,
    pub lens_width: f64,
    pub aberration: f64,
    pub swell: f64,
    pub blur: f64,
    pub blur_ahead: f64,
    pub blur_behind: f64,
    pub lead: f64,
    pub tail: f64,
    pub strength: f64,
    pub rim_width: f64,
    pub rim_unevenness: f64,
    pub rim_strength: f64,
    pub rim_softness: f64,
    pub corner_radius: f64,
    pub rim_pulse: f64,
    pub hairline_width: f64,
    pub hairline_opacity: f64,
    pub hairline_white: f64,
    pub hairline_linger: f64,
    pub hairline_fade: f64,
    pub orientation: f64,
    pub particle_count: f64,
    pub particle_size: f64,
    pub particle_reach: f64,
    pub particle_flight: f64,
    pub particle_gap: f64,
    pub particle_life: f64,
    pub particle_spread: f64,
    pub palette: Palette,
}

/// The tuned defaults for a type, as DistortionWaveStyle(type:).
pub fn default_style(kind: WaveType) -> WaveStyle {
    let base = WaveStyle {
        kind,
        anticipation: 0.5,
        travel: 2.28,
        launch_gap: 0.0,
        linger: -0.35,
        rim_fade: 3.03,
        return_speed: 1.45,
        ease: None,
        pull: 24.0,
        inhale: 56.0,
        gather_glow: 0.33,
        gather_dots: 1.0,
        amplitude: 34.0,
        lens_width: 150.0,
        aberration: 0.78,
        swell: 22.0,
        blur: 18.0,
        blur_ahead: 90.0,
        blur_behind: 240.0,
        lead: 130.0,
        tail: 300.0,
        strength: 0.92,
        rim_width: 14.0,
        rim_unevenness: 1.0,
        rim_strength: 0.82,
        rim_softness: 343.0,
        corner_radius: 62.0,
        rim_pulse: 0.6,
        hairline_width: 1.5,
        hairline_opacity: 0.9,
        hairline_white: 0.95,
        hairline_linger: 0.47,
        hairline_fade: 3.0,
        orientation: 0.5,
        particle_count: 64.0,
        particle_size: 1.8,
        particle_reach: 150.0,
        particle_flight: 30.0,
        particle_gap: 24.0,
        particle_life: 2.19,
        particle_spread: 1.0,
        palette: palette(PaletteName::Colorful),
    };
    if kind != WaveType::Center {
        return base;
    }
    WaveStyle {
        anticipation: 0.25,
        travel: 3.43,
        rim_fade: 2.51,
        hairline_linger: 0.96,
        strength: 0.6,
        rim_strength: 0.6,
        aberration: 0.0,
        gather_glow: 0.0,
        gather_dots: 0.0,
        particle_count: 89.0,
        particle_life: 3.93,
        particle_spread: 0.64,
        palette: palette(PaletteName::Green),
        corner_radius: 48.0,
        pull: 14.4,
        inhale: 33.6,
        amplitude: 20.4,
        lens_width: 90.0,
        swell: 13.2,
        blur: 10.8,
        blur_ahead: 54.0,
        blur_behind: 144.0,
        lead: 78.0,
        tail: 180.0,
        rim_softness: 205.8,
        particle_reach: 90.0,
        particle_flight: 18.0,
        particle_gap: 11.0,
        ..base
    }
}

/// Seconds for the whole of it, by when the swell has settled, the edges have cleared and the
/// last dot has faded.
pub fn duration(s: &WaveStyle) -> f64 {
    s.anticipation
        + (s.travel * 0.6)
            .max(s.linger + s.rim_fade)
            .max(s.linger + s.hairline_linger + s.hairline_fade)
            .max(s.particle_life)
}

/// CSS cubic-bezier(), solved by halving as the Swift easing does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BezierEase(pub [f64; 4]);

impl BezierEase {
    pub fn at(&self, x: f64) -> f64 {
        let [x1, y1, x2, y2] = self.0;
        let b = |s: f64, a: f64, c: f64| {
            let r = 1.0 - s;
            3.0 * r * r * s * a + 3.0 * r * s * s * c + s * s * s
        };
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let s = (lo + hi) / 2.0;
            if b(s, x1, x2) < x {
                lo = s;
            } else {
                hi = s;
            }
        }
        b((lo + hi) / 2.0, y1, y2)
    }
}

const EASING: BezierEase = BezierEase([0.22, 1.0, 0.36, 1.0]);
const RIM_EASING: BezierEase = BezierEase([0.42, 0.0, 0.58, 1.0]);

fn front_easing(s: &WaveStyle) -> BezierEase {
    match s.ease {
        None => EASING,
        Some([a, b, c, d]) if (a, b, c, d) == (0.22, 1.0, 0.36, 1.0) => EASING,
        Some([a, b, c, d]) => BezierEase([a.clamp(0.0, 1.0), b, c.clamp(0.0, 1.0), d]),
    }
}

pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Front {
    pub ox: f64,
    pub oy: f64,
    pub tilt: f64,
    pub spine: f64,
    pub radius: f64,
    pub moved: f64,
    pub squash: f64,
    pub time: f64,
    pub energy: f64,
    pub swell: f64,
    pub width: f64,
    pub height: f64,
    pub gravity: f64,
    pub glow: f64,
    pub clear_radius: f64,
    pub hair_clear_radius: f64,
    pub rim: f64,
    pub sparkle: f64,
    pub flying: f64,
    pub launched: bool,
    pub has_cleared: bool,
    pub ring: bool,
    pub sideways: bool,
    pub hold: f64,
}

pub const COVER_ZONE: f64 = 60.0;
const ARC_SQUASH: f64 = 1.4;
const RELEASE: f64 = 0.22;
const GATHERED_GLOW: f64 = 0.5;
const OVERSHOOT: f64 = 100.0;
const MAX_TILT: f64 = 0.45;
const SETTLE_START: f64 = 0.2;
const SETTLE_END: f64 = 0.55;

/// Where the wave is at `progress`, 0 to 1 of its duration (WaveFront.init).
pub fn wave_front(
    progress: f64,
    source: Rect,
    width: f64,
    height: f64,
    style: &WaveStyle,
    focus: Option<Point>,
) -> Front {
    let dur = duration(style);
    let t = progress.clamp(0.0, 1.0) * dur;
    let since_launch = t - style.anticipation;
    let gathered = smooth(0.0, style.anticipation.max(0.001), t);
    let x = (since_launch / style.travel).clamp(0.0, 1.0);
    let moved = front_easing(style).at(x);

    let ring = style.kind == WaveType::Center;
    let sideways = style.kind == WaveType::Horizontal;
    let full_squash = if ring { 1.0 } else { ARC_SQUASH };
    let mid_x = source.x + source.w / 2.0;
    let mid_y = source.y + source.h / 2.0;
    let start_radius = source.w.min(source.h) / 2.0;
    let length = if sideways { source.h } else { source.w };
    let start_spine = if ring {
        0.0
    } else {
        (length / 2.0 - start_radius).max(0.0)
    };
    let turned = if sideways { PI / 2.0 } else { 0.0 };
    let ax = turned.cos();
    let ay = turned.sin();

    let mut lean = 0.0;
    if let (false, Some(focus)) = (ring, focus) {
        let off = if sideways {
            focus.y - mid_y
        } else {
            focus.x - mid_x
        };
        lean = (off / (length / 2.0).max(1.0)).clamp(-1.0, 1.0);
    }
    let full_shift = ((lean * length) / 2.0) * style.orientation;
    let full_lean = lean * style.orientation * MAX_TILT;
    let full_tilt = turned + full_lean;
    let opening = smooth(0.0, 0.45, moved);

    let cs = full_tilt.cos();
    let sn = full_tilt.sin();
    let mut reach: f64 = 0.0;
    for i in 0..4 {
        let dx = (if i & 1 != 0 { width } else { 0.0 }) - mid_x - full_shift * ax;
        let dy = (if i & 2 != 0 { height } else { 0.0 }) - mid_y - full_shift * ay;
        reach = reach.max(((cs * dx + sn * dy) * full_squash).hypot(-sn * dx + cs * dy));
    }
    let crossed = reach + (style.swell + COVER_ZONE) * full_squash;
    let settling = 1.0 - smooth(SETTLE_START, SETTLE_END, x);
    let launch_radius = start_radius + style.launch_gap.max(0.0);
    let radius = if since_launch < 0.0 {
        launch_radius + style.inhale * (1.0 - gathered)
    } else {
        launch_radius + (crossed + OVERSHOOT - launch_radius) * moved
    };
    let gathered_glow = (GATHERED_GLOW * style.gather_glow.max(0.0)).min(1.0);
    let clear_start = start_radius - style.rim_softness;
    let clear_end = reach + (style.rim_softness + style.swell) * full_squash;
    let facing = smooth(0.0, 0.1, moved);
    Front {
        ox: mid_x + full_shift * facing * ax,
        oy: mid_y + full_shift * facing * ay,
        tilt: turned + full_lean * facing,
        spine: start_spine * (1.0 - opening),
        radius,
        moved,
        squash: 1.0 + (full_squash - 1.0) * smooth(0.0, 0.5, moved),
        time: t,
        energy: smooth(0.0, 0.05, x) * settling,
        swell: style.swell * smooth(0.0, 0.3, moved),
        width,
        height,
        gravity: style.pull * gathered * (1.0 - smooth(0.0, RELEASE, since_launch)),
        glow: if since_launch < 0.0 {
            gathered_glow * gathered
        } else {
            (gathered_glow + (1.0 - gathered_glow) * smooth(0.0, 0.07, x)) * settling
        },
        clear_radius: clear_start
            + (clear_end - clear_start)
                * RIM_EASING.at((since_launch - style.linger) / style.rim_fade.max(0.01)),
        hair_clear_radius: clear_start
            + (clear_end - clear_start)
                * RIM_EASING.at((since_launch - style.linger - style.hairline_linger)
                    / style.hairline_fade.max(0.01)),
        rim: style.rim_strength * smooth(0.0, 0.1, x) * (1.0 - smooth(0.9, 1.0, t / dur)),
        sparkle: smooth(0.0, style.anticipation.max(0.001) * 0.35, t),
        flying: since_launch.max(0.0),
        launched: since_launch > 0.0,
        has_cleared: radius > crossed,
        ring,
        sideways,
        hold: if ring { start_radius } else { 0.0 },
    }
}

/// The lumps on the edges (WaveRim.lumps): centre, length and depth of each, in f32 as the kit's
/// Float32Array keeps them.
pub const LUMPS: usize = 7;

fn lump_hash(i: f64, a: f64, b: f64) -> f64 {
    let v = (i * a + b).sin() * 43758.5453;
    v - v.floor()
}

pub fn rim_lumps(
    time: f64,
    width: f64,
    height: f64,
    corner_radius: f64,
    pulse: f64,
) -> [f32; LUMPS * 3] {
    let ex = (width / 2.0 - corner_radius).max(0.0);
    let ey = (height / 2.0 - corner_radius).max(0.0);
    let perimeter = 4.0 * (ex + ey + 0.5 * PI * corner_radius);
    let mut out = [0.0f32; LUMPS * 3];
    for i in 0..LUMPS {
        let f = i as f64;
        let a = lump_hash(f, 12.9898, 1.3);
        let b = lump_hash(f, 78.233, 4.1);
        let c = lump_hash(f, 39.425, 2.7);
        let centre = (perimeter * (f + 0.35 * a)) / LUMPS as f64
            + time * (-22.0 + 44.0 * b) * (1.0 + 2.0 * pulse);
        let length = (perimeter / LUMPS as f64) * (0.2 + 0.25 * c);
        let breath =
            (0.25 + 0.3 * pulse) * (time * (1.1 + 1.2 * a) * (1.0 + pulse) + f * 2.4).sin();
        out[i * 3] = centre as f32;
        out[i * 3 + 1] = length as f32;
        out[i * 3 + 2] = ((0.2 + 2.6 * b) * (1.0 + breath)) as f32;
    }
    out
}

const FAN: f64 = 0.22;
const BOW: f64 = 0.3;

fn p_hash(i: f64, n: f64, salt: f64) -> f64 {
    let v = (i * 12.9898 + n * 78.233 + salt * 37.719).sin() * 43758.5453;
    v - v.floor()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    pub index: f64,
    pub column: f64,
    pub heading: f64,
    pub pace: f64,
    pub drift: f64,
    pub sway: f64,
    pub sway_rate: f64,
    pub twinkle_rate: f64,
    pub phase: f64,
    pub life: f64,
    pub size: f64,
    pub brightness: f64,
    pub hop: f64,
    pub hop_offset: f64,
}

pub fn make_particles(style: &WaveStyle) -> Vec<Particle> {
    let n = js_round(style.particle_count).max(0.0) as usize;
    (0..n)
        .map(|k| {
            let i = (k + 1) as f64;
            let scatter = |step: f64| (i * step) % 1.0;
            let small = scatter(0.5497004779);
            Particle {
                index: i,
                column: (scatter(0.7548776662) * 2.0 - 1.0) * 0.92,
                heading: scatter(0.7548776662) * 2.0 * PI,
                pace: 0.35 + 0.72 * scatter(0.8191725134).sqrt(),
                drift: 15.0 + 50.0 * scatter(0.6710436067),
                sway: 3.0 + 11.0 * scatter(0.4142135624),
                sway_rate: 2.5 + 3.5 * scatter(0.7320508076),
                twinkle_rate: 8.0 + 12.0 * scatter(0.2360679775),
                phase: scatter(0.6180339887) * 2.0 * PI,
                life: style.particle_life * (0.4 + 0.6 * scatter(0.6457513111)),
                size: style.particle_size * (0.55 + 0.45 * small * small),
                brightness: 0.3 + 0.7 * scatter(0.6055512755),
                hop: 0.16 + 0.14 * scatter(0.1231056256),
                hop_offset: scatter(0.472135955),
            }
        })
        .collect()
}

/// `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// A particle's place and opacity.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub a: f64,
}

pub fn particle_at(p: &Particle, front: &Front, source: Rect, style: &WaveStyle) -> Spot {
    let twinkle = 0.5 + 0.5 * (front.time * p.twinkle_rate + p.phase).sin();
    let glint = p.brightness * (0.7 + 0.3 * twinkle);
    let spread = style.particle_spread.clamp(0.0, 1.0);
    let mid_x = source.x + source.w / 2.0;
    let mid_y = source.y + source.h / 2.0;
    if !front.launched {
        let hops = front.time / p.hop + p.hop_offset;
        let count = hops.floor();
        let along = hops - count;
        let hopping = smooth(0.0, 0.25, along) * (1.0 - smooth(0.55, 1.0, along));
        let ending = 1.0 - smooth(style.anticipation * 0.75, style.anticipation, front.time);
        let a = front.sparkle * hopping * ending * glint * style.gather_dots;
        if front.ring {
            let angle = p_hash(p.index, count, 1.0) * 2.0 * PI;
            let nearest = source.w.min(source.h) / 2.0 + style.particle_gap + style.particle_flight;
            let away =
                nearest + (style.particle_reach - nearest).max(0.0) * p_hash(p.index, count, 2.0);
            let d = away - style.particle_flight * along * along;
            return Spot {
                x: mid_x + angle.cos() * d,
                y: mid_y + angle.sin() * d,
                a,
            };
        }
        let half = (if front.sideways { source.h } else { source.w }) / 2.0;
        let face = (if front.sideways { source.w } else { source.h }) / 2.0;
        let x = (p_hash(p.index, count, 1.0) * 2.0 - 1.0) * (half + 24.0);
        let nearest = style.particle_gap + style.particle_flight;
        let away =
            nearest + (style.particle_reach - nearest).max(0.0) * p_hash(p.index, count, 2.0);
        let corner = source.w.min(source.h) / 2.0;
        let far = face + away;
        let landing = x.max(-half + corner).min(half - corner);
        let start_x = if front.sideways {
            mid_x + far
        } else {
            mid_x + x
        };
        let start_y = if front.sideways {
            mid_y + x
        } else {
            mid_y - far
        };
        let dx = (if front.sideways {
            mid_x + face
        } else {
            mid_x + landing
        }) - start_x;
        let dy = (if front.sideways {
            mid_y + landing
        } else {
            mid_y - face
        }) - start_y;
        let len = dx.hypot(dy).max(1.0);
        let travelled = style.particle_flight * along * along;
        return Spot {
            x: start_x + (dx / len) * travelled,
            y: start_y + (dy / len) * travelled,
            a,
        };
    }
    let burning = 1.0 - smooth(p.life * 0.55, p.life, front.flying);
    let a = burning * glint;
    let swaying =
        p.sway * (p.sway_rate * front.flying + p.phase).sin() * (front.flying / 0.25).min(1.0);
    if front.ring {
        let edge = source.w.min(source.h) / 2.0;
        let d = edge + ((front.radius - edge) * p.pace + p.drift * front.flying) * spread;
        let dx = p.heading.cos();
        let dy = p.heading.sin();
        return Spot {
            x: front.ox + dx * d - dy * swaying,
            y: front.oy + dy * d + dx * swaying,
            a,
        };
    }
    let start = source.w.min(source.h) / 2.0;
    let widening = 1.0 + FAN * front.moved * p.pace * spread;
    let xx = ((p.column * (if front.sideways { source.h } else { source.w })) / 2.0) * widening
        + swaying;
    let h = (start + (front.radius - start) * p.pace * spread) * (1.0 - BOW * p.column * p.column)
        + p.drift * front.flying * spread;
    let cs = front.tilt.cos();
    let sn = front.tilt.sin();
    Spot {
        x: front.ox + cs * xx + sn * h,
        y: front.oy + sn * xx - cs * h,
        a,
    }
}

pub fn oklab(c: Rgb) -> [f64; 3] {
    let lin = |v: f64| {
        let x = v / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_the_kits() {
        // max(2.28*0.6, -0.35+3.03, -0.35+0.47+3, 2.19) + 0.5
        assert!((duration(&default_style(WaveType::Vertical)) - 3.62).abs() < 1e-12);
        // max(3.43*0.6, -0.35+2.51, -0.35+0.96+3, 3.93) + 0.25
        assert!((duration(&default_style(WaveType::Center)) - 4.18).abs() < 1e-12);
    }

    #[test]
    fn the_front_eases_out_and_its_ends_are_exact() {
        assert_eq!(EASING.at(0.0), 0.0);
        assert_eq!(EASING.at(1.0), 1.0);
        let half = EASING.at(0.5);
        assert!(half > 0.9 && half < 0.97, "{half}");
        let rim = RIM_EASING.at(0.5);
        assert!((rim - 0.5).abs() < 1e-6, "{rim}");
    }

    #[test]
    fn a_ring_waits_breathes_in_then_leaves_and_clears_the_screen() {
        let style = default_style(WaveType::Center);
        let src = Rect {
            x: 100.0,
            y: 100.0,
            w: 58.0,
            h: 58.0,
        };
        let start = wave_front(0.0, src, 393.0, 852.0, &style, None);
        assert!(!start.launched);
        assert_eq!(start.radius, 29.0 + style.inhale);
        let launch = wave_front(0.25 / 4.18, src, 393.0, 852.0, &style, None);
        assert!((launch.radius - 29.0).abs() < 1e-6, "{}", launch.radius);
        let end = wave_front(1.0, src, 393.0, 852.0, &style, None);
        assert!(end.launched && end.has_cleared);
        let mut last = 0.0;
        for i in 0..100 {
            let f = wave_front(0.06 + i as f64 * 0.0094, src, 393.0, 852.0, &style, None);
            assert!(f.radius >= last);
            last = f.radius;
        }
    }

    #[test]
    fn particles_scatter_by_the_golden_steps() {
        let style = default_style(WaveType::Vertical);
        let p = make_particles(&style);
        assert_eq!(p.len(), 64);
        assert!((p[0].column - (0.7548776662 * 2.0 - 1.0) * 0.92).abs() < 1e-12);
        assert!((p[1].phase - ((2.0 * 0.6180339887) % 1.0) * 2.0 * PI).abs() < 1e-12);
        assert_eq!(make_particles(&default_style(WaveType::Center)).len(), 89);
    }

    #[test]
    fn a_light_surface_fades_the_colour_and_takes_a_builtin_palettes_light_one() {
        let dark = default_style(WaveType::Center);
        let light = light_style(&dark);
        assert!((light.strength - 0.36).abs() < 1e-12);
        assert!((light.blur - 10.8 * 0.35).abs() < 1e-12);
        assert_eq!(light.palette, light_palette_of(PaletteName::Green));
        let mut own = dark.clone();
        own.palette = single_palette([10.0, 20.0, 30.0]);
        assert_eq!(light_style(&own).palette, own.palette);
    }

    #[test]
    fn oklab_of_white_is_one() {
        let w = oklab([255.0; 3]);
        assert!((w[0] - 1.0).abs() < 1e-4 && w[1].abs() < 1e-4 && w[2].abs() < 1e-4);
    }

    #[test]
    fn lumps_hash_as_the_kit() {
        let l = rim_lumps(0.0, 400.0, 300.0, 0.0, 0.6);
        let a = lump_hash(0.0, 12.9898, 1.3);
        assert!((l[0] as f64 - 1400.0 * 0.35 * a / 7.0).abs() < 1e-3);
    }
}
