//! Sweep: a page turns behind a wave of colour. Ported from `sweepPage` of
//! `src/components/liquid-glass/glass-sweep.ts` and the WebGL2 renderer of
//! `glass-wave-renderer.ts` (Distortion Waves 0.1.0 by Jakub Antalik, MIT, notice in `wave.rs`)
//! of github.com/bilalgursen/liquid-glass at ce60ac1, MIT.
//!
//! The kit turns a page inside a view transition: a picture of the old page stays over the new
//! one, cut to what is still ahead of the front, and the wave's canvas bends and blurs pictures of
//! both pages where it passes. Here the page is the screen: the program drives the turn on its
//! own clock ([`Turn`]) and sends a [`SweepFrame`] each frame; agentwm takes the two pictures
//! from the screen itself and draws the cut and the wave over everything ([`MAIN_FRAGMENT`]).
//!
//! Of the kit's turn, the way a page a slide has pulled in leans and is struck (`leanPage`,
//! `pullPage`) is not here: a page nothing pulled in is turned `plain`, and that is what both of
//! the kit's Sweep demos play.

use serde::{Deserialize, Serialize};

use super::wave::{
    self, COVER_ZONE, Front, Palette, Particle, Rect, Rgb, WaveStyle, WaveType, default_style,
    duration, light_style, make_particles, particle_at, rim_lumps, wave_front,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SweepFrom {
    Top,
    Bottom,
    Left,
    Right,
    Center,
}

/// `SWEEP` of the kit, as far as a plain turn behind the wave reads it.
pub mod params {
    /// ms the page takes to let go of its lean as the wave leaves (none on a plain turn).
    pub const LET_GO: f64 = 240.0;
    /// ms the blow waits once the work is done.
    pub const BEAT: f64 = 0.0;
    /// a + b × cos(2π(c × t + d)), a triplet each.
    pub const PALETTE_A: [f64; 3] = [0.3868, 0.4775, 0.9051];
    pub const PALETTE_B: [f64; 3] = [0.3987, 0.2431, 0.0931];
    pub const PALETTE_C: [f64; 3] = [0.5, 0.5, 0.5];
    pub const PALETTE_D: [f64; 3] = [0.4333, 0.0268, 0.7671];
    /// The screen the wave was tuned on: a point is as many px as this screen is larger.
    pub const PHONE: f64 = 393.0 * 852.0;
    /// The renderer's near blur, pt.
    pub const NEAR: f64 = 7.0;
}

fn rgb255(hex: &str) -> Rgb {
    wave::hex_to_rgb(hex)
}

fn blend(a: Rgb, b: Rgb, t: f64) -> Rgb {
    wave::mix(a, b, t)
}

/// The wave's colours: four of your own (deep, vivid, light, pale), or the kit's palette read at
/// seven places.
pub fn palette_of(colors: Option<&[&str]>) -> Palette {
    use params::*;
    if let Some(colors) = colors.filter(|c| !c.is_empty()) {
        let c = |i: usize| rgb255(colors[i % colors.len()]);
        let (deep, vivid, light, pale) = (c(0), c(1), c(2), c(3));
        return Palette {
            colors: vec![
                vivid,
                light,
                deep,
                pale,
                vivid,
                blend(light, pale, 0.5),
                blend(vivid, deep, 0.5),
            ],
            ahead: pale,
            behind: deep,
            builtin: None,
        };
    }
    let at = |t: f64| -> Rgb {
        std::array::from_fn(|i| {
            (PALETTE_A[i]
                + PALETTE_B[i]
                    * (2.0 * std::f64::consts::PI * (PALETTE_C[i] * t + PALETTE_D[i])).cos())
            .clamp(0.0, 1.0)
                * 255.0
        })
    };
    Palette {
        colors: (0..7).map(|i| at(i as f64 / 7.0)).collect(),
        ahead: blend(at(0.2), [255.0; 3], 0.45),
        behind: blend(at(0.7), [0.0; 3], 0.3),
        builtin: None,
    }
}

/// Whether a colour (0 to 255) is a light surface: Distortion Waves' own rule.
pub fn on_light(c: [u8; 3]) -> bool {
    let lin = |x: u8| {
        let x = x as f64 / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]) > 0.3
}

/// What agentwm does with the screen on a frame of the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Take {
    /// Nothing: the pictures it has are the turn's.
    None,
    /// The old page, as the screen is now; nothing is drawn yet.
    Old,
    /// The new page, as the screen is now under the old page's picture.
    New,
}

/// One frame of the wave as agentwm draws it: the renderer's uniforms, in the wave's own points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SweepFrame {
    pub take: Take,
    /// Nothing is drawn (the frame the old page is taken on).
    pub idle: bool,
    /// The old page's picture still lies ahead of the front (the view transition is on).
    pub old: bool,
    /// Points per logical px of the screen: the wave's area is the screen divided by it.
    pub k: f32,
    pub size: [f32; 2],
    pub flip: [bool; 2],
    pub field: [f32; 19],
    pub content: bool,
    pub revealed: bool,
    pub lens: bool,
    pub same: bool,
    pub release: f32,
    pub amplitude: f32,
    pub lens_width: f32,
    pub aberration: f32,
    pub blur: f32,
    pub far: f32,
    pub blur_ahead: f32,
    pub blur_behind: f32,
    pub palette: Vec<[f32; 3]>,
    pub ahead: [f32; 3],
    pub behind: [f32; 3],
    pub lead: f32,
    pub tail: f32,
    pub strength: f32,
    pub rim_width: f32,
    pub rim_softness: f32,
    pub corner: f32,
    pub uneven: f32,
    pub pulse: f32,
    pub hair_w: f32,
    pub hair_o: f32,
    pub hair_white: f32,
    pub light: bool,
    pub lumps: Vec<f32>,
    pub particle_size: f32,
    /// x, y (points) and `floor(size × 10) + opacity` of each speck.
    pub dots: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The work runs.
    Waiting,
    /// It is done: the next frame takes the old page.
    Snap,
    /// The old page is being taken.
    Turn,
    /// The wave crosses.
    Run,
    /// Over.
    Done,
}

/// One turn of the page, on a clock in seconds the caller passes in.
#[derive(Debug, Clone)]
pub struct Turn {
    pub phase: Phase,
    pub from: SweepFrom,
    style: WaveStyle,
    particles: Vec<Particle>,
    total: f64,
    k: f64,
    size: [f64; 2],
    src: Rect,
    flip: [bool; 2],
    light: bool,
    run_at: Option<f64>,
    /// The new page's picture has been asked for.
    two: bool,
    /// The old page's picture is still over the new page.
    transition: bool,
    front: Option<Front>,
    first: bool,
}

impl Turn {
    /// `screen` is the screen's size and `point`, `under` what was pressed, all in logical px;
    /// `colors` four of your own or None for the kit's palette; `light` whether the page is a
    /// light surface.
    pub fn new(
        from: SweepFrom,
        colors: Option<&[&str]>,
        screen: [f64; 2],
        point: [f64; 2],
        under: Option<[f64; 4]>,
        light: bool,
    ) -> Turn {
        let [w, h] = screen;
        let ring = from == SweepFrom::Center;
        let kind = if ring {
            WaveType::Center
        } else if matches!(from, SweepFrom::Left | SweepFrom::Right) {
            WaveType::Horizontal
        } else {
            WaveType::Vertical
        };
        let flip = [from == SweepFrom::Right, from == SweepFrom::Top];
        let k = ((w * h) / params::PHONE).sqrt().clamp(0.6, 2.2);
        let mut base = default_style(kind);
        base.palette = palette_of(colors);
        base.corner_radius = 0.0;
        base.hairline_width /= k.sqrt();
        base.particle_size /= k.sqrt();
        let style = if light { light_style(&base) } else { base };
        let total = duration(&style);
        let particles = make_particles(&style);
        let px = if flip[0] { w - point[0] } else { point[0] };
        let py = if flip[1] { h - point[1] } else { point[1] };
        let css = if ring {
            match under.filter(|u| u[2] > 0.0) {
                Some([x, y, uw, uh]) => [x, y, uw, uh],
                None => [px - 29.0 * k, py - 29.0 * k, 58.0 * k, 58.0 * k],
            }
        } else if kind == WaveType::Horizontal {
            let long = h - 48.0 * k;
            [-20.0 * k, (h - long) / 2.0, 40.0 * k, long]
        } else {
            let long = w - 48.0 * k;
            [(w - long) / 2.0, h - 20.0 * k, long, 40.0 * k]
        };
        Turn {
            phase: Phase::Waiting,
            from,
            particles,
            total,
            k,
            size: [w / k, h / k],
            src: Rect {
                x: css[0] / k,
                y: css[1] / k,
                w: css[2] / k,
                h: css[3] / k,
            },
            flip,
            light,
            style,
            run_at: None,
            two: false,
            transition: false,
            front: None,
            first: false,
        }
    }

    pub fn style(&self) -> &WaveStyle {
        &self.style
    }

    /// Seconds the wave takes once it runs.
    pub fn total(&self) -> f64 {
        self.total
    }

    /// The work the page waited on is done (`beat` is 0: the turn begins on the next frame).
    pub fn work_done(&mut self) {
        if self.phase == Phase::Waiting {
            self.phase = Phase::Snap;
        }
    }

    /// Moves the turn on to `now` (seconds). Returns whether it still plays.
    pub fn step(&mut self, now: f64) -> bool {
        self.first = false;
        match self.phase {
            Phase::Waiting => {}
            Phase::Snap => self.phase = Phase::Turn,
            Phase::Turn => {
                // The view transition is ready: the new page is there and its picture taken.
                self.two = true;
                self.transition = true;
                self.first = true;
                self.run_at = Some(now);
                self.phase = Phase::Run;
                self.run(now);
            }
            Phase::Run => self.run(now),
            Phase::Done => {}
        }
        self.phase != Phase::Done
    }

    fn run(&mut self, now: f64) {
        let since = now - self.run_at.unwrap_or(now);
        let p = (since / self.total).clamp(0.0, 1.0);
        if p >= 1.0 {
            self.phase = Phase::Done;
            self.front = None;
            return;
        }
        let front = wave_front(p, self.src, self.size[0], self.size[1], &self.style, None);
        if self.transition && front.has_cleared {
            self.transition = false;
        }
        self.front = Some(front);
    }

    /// Whether the page should show the new page now (from the frame after the old was taken).
    pub fn turned(&self) -> bool {
        matches!(self.phase, Phase::Run | Phase::Done)
    }

    pub fn front(&self) -> Option<&Front> {
        self.front.as_ref()
    }

    /// The frame for agentwm, or None when nothing is to be drawn or taken.
    pub fn frame(&self) -> Option<SweepFrame> {
        let s = &self.style;
        let base = |take: Take| SweepFrame {
            take,
            idle: true,
            old: false,
            k: self.k as f32,
            size: self.size.map(|v| v as f32),
            flip: self.flip,
            field: [0.0; 19],
            content: false,
            revealed: false,
            lens: false,
            same: true,
            release: 0.0,
            amplitude: s.amplitude as f32,
            lens_width: s.lens_width as f32,
            aberration: s.aberration as f32,
            blur: 0.0,
            far: s.blur.max(params::NEAR) as f32,
            blur_ahead: s.blur_ahead as f32,
            blur_behind: s.blur_behind as f32,
            palette: Vec::new(),
            ahead: [0.0; 3],
            behind: [0.0; 3],
            lead: s.lead as f32,
            tail: s.tail as f32,
            strength: s.strength as f32,
            rim_width: s.rim_width as f32,
            rim_softness: s.rim_softness as f32,
            corner: s.corner_radius as f32,
            uneven: s.rim_unevenness as f32,
            pulse: s.rim_pulse as f32,
            hair_w: s.hairline_width as f32,
            hair_o: s.hairline_opacity as f32,
            hair_white: s.hairline_white as f32,
            light: self.light,
            lumps: Vec::new(),
            particle_size: s.particle_size as f32,
            dots: Vec::new(),
        };
        match self.phase {
            Phase::Turn => Some(base(Take::Old)),
            Phase::Run => {
                let front = self.front.as_ref()?;
                let mut f = base(if self.first { Take::New } else { Take::None });
                f.idle = false;
                f.old = self.transition;
                f.field = [
                    front.ox,
                    front.oy,
                    front.spine,
                    front.radius,
                    front.squash,
                    front.time,
                    front.energy,
                    front.swell,
                    front.width,
                    front.height,
                    front.gravity,
                    front.glow,
                    front.clear_radius,
                    front.rim,
                    front.tilt,
                    if front.ring { 1.0 } else { 0.0 },
                    front.hold,
                    if front.launched { 1.0 } else { 0.0 },
                    front.hair_clear_radius,
                ]
                .map(|v| v as f32);
                f.content = !front.has_cleared;
                f.revealed = front.launched;
                f.lens = front.energy > 0.0 || front.gravity > 0.0;
                f.same = !self.two;
                f.release = if self.two {
                    (COVER_ZONE + s.swell + 12.0) as f32
                } else {
                    0.0
                };
                f.blur = if front.energy > 0.0 {
                    s.blur.max(params::NEAR) as f32
                } else {
                    0.0
                };
                f.palette = s
                    .palette
                    .colors
                    .iter()
                    .take(9)
                    .map(|c| wave::oklab(*c).map(|v| v as f32))
                    .collect();
                f.ahead = wave::oklab(s.palette.ahead).map(|v| v as f32);
                f.behind = wave::oklab(s.palette.behind).map(|v| v as f32);
                let p = front.time / self.total;
                f.lumps = rim_lumps(p * self.total, self.size[0], self.size[1], 0.0, s.rim_pulse)
                    .to_vec();
                f.dots = self
                    .particles
                    .iter()
                    .filter_map(|particle| {
                        let spot = particle_at(particle, front, self.src, s);
                        (spot.a > 0.002).then(|| {
                            [
                                spot.x as f32,
                                spot.y as f32,
                                ((particle.size * 10.0).floor() + spot.a.min(0.999)) as f32,
                            ]
                        })
                    })
                    .collect();
                Some(f)
            }
            _ => None,
        }
    }
}

/// The quad's vertex shader, as the renderer's.
pub const VERTEX: &str = "#version 300 es
in vec2 aPos;
out vec2 vUv;
void main() {
  vUv = aPos * 0.5 + 0.5;
  gl_Position = vec4(aPos, 0.0, 1.0);
}";

/// Separable gaussian, one axis per pass; the input is already downsampled.
pub const BLUR_FRAGMENT: &str = "#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uTex;
uniform vec2 uStep;
uniform float uSigma;
out vec4 outColor;
void main() {
  float r = ceil(uSigma * 3.0);
  vec4 acc = vec4(0.0);
  float wsum = 0.0;
  for (float i = -48.0; i <= 48.0; i += 1.0) {
    if (abs(i) > r) continue;
    float w = exp(-0.5 * i * i / (uSigma * uSigma));
    acc += texture(uTex, vUv + uStep * i) * w;
    wsum += w;
  }
  outColor = acc / wsum;
}";

/// Plain copy, for the downsample (bilinear from a mipmapped source).
pub const COPY_FRAGMENT: &str = "#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uTex;
uniform float uLod;
out vec4 outColor;
void main() { outColor = textureLod(uTex, vUv, uLod); }";

/// The renderer's one pass, with what agentwm changes: a pixel is found in the wave's points
/// through `uFragX`/`uFragY` (the framebuffer to the screen's device px, y down), mirrored by
/// `uFlip` (the kit mirrors its pictures and turns its canvas over), and read from the screen's
/// pictures through `uCopyX`/`uCopyY` (the screen's uv to the pictures'). The old page's picture,
/// cut to what is still ahead of the front, lies under the wave (`uOld`): the view transition's
/// old picture of the kit, which its canvas lies over.
pub fn main_fragment() -> String {
    let source = MAIN_FRAGMENT;
    let swaps = [
        (
            "out vec4 outColor;",
            "uniform vec3 uFragX, uFragY, uCopyX, uCopyY;
uniform float uUnit;
uniform vec2 uFlip;
uniform float uOld;
out vec4 outColor;
vec2 copyUv(vec2 uv) {
  if (uFlip.x > 0.5) uv.x = 1.0 - uv.x;
  if (uFlip.y > 0.5) uv.y = 1.0 - uv.y;
  vec3 q = vec3(uv, 1.0);
  return vec2(dot(uCopyX, q), dot(uCopyY, q));
}
vec2 wavePoint() {
  vec3 f = vec3(gl_FragCoord.xy, 1.0);
  vec2 p = vec2(dot(uFragX, f), dot(uFragY, f)) / uUnit;
  if (uFlip.x > 0.5) p.x = uSize.x - p.x;
  if (uFlip.y > 0.5) p.y = uSize.y - p.y;
  return p;
}",
        ),
        (
            "vec3 col = textureLod(a, uv, 0.0).rgb;",
            "vec3 col = textureLod(a, copyUv(uv), 0.0).rgb;",
        ),
        (
            "if (tn > 0.0) col = mix(col, textureLod(b, uv, 0.0).rgb, tn);",
            "if (tn > 0.0) col = mix(col, textureLod(b, copyUv(uv), 0.0).rgb, tn);",
        ),
        (
            "if (tf > 0.0) col = mix(col, textureLod(c, uv, 0.0).rgb, tf);",
            "if (tf > 0.0) col = mix(col, textureLod(c, copyUv(uv), 0.0).rgb, tf);",
        ),
        (
            "vec2 p = vec2(gl_FragCoord.x, uPx.y - gl_FragCoord.y) * (uSize.x / uPx.x);",
            "",
        ),
        (
            "void main() {",
            "vec4 wave(vec2 p);
void main() {
  vec2 p = wavePoint();
  vec4 o = wave(p);
  if (uOld > 0.5) {
    float l = uF[3] - 60.0;
    float inside = 0.0;
    if (l > 0.0) {
      vec2 raw = p - vec2(uF[0], uF[1]);
      float cs = cos(uF[14]), sn = sin(uF[14]);
      vec2 q = vec2(cs * raw.x + sn * raw.y, -sn * raw.x + cs * raw.y);
      vec2 v = vec2(max(abs(q.x * uF[4]) - uF[2], 0.0), q.y);
      inside = 1.0 - smoothstep(l - 0.5 / uUnit, l + 0.5 / uUnit, length(v));
    }
    vec2 uv = clamp(p, vec2(0.5), uSize - 0.5) / uSize;
    vec4 old = vec4(textureLod(uC0, copyUv(uv), 0.0).rgb, 1.0) * (1.0 - inside);
    o = o + (1.0 - o.a) * old;
  }
  outColor = o;
}
vec4 wave(vec2 p) {
  vec4 outColor;",
        ),
    ];
    let mut out = source.to_string();
    for (from, to) in swaps {
        assert!(out.contains(from), "the renderer's shader has no {from:?}");
        out = out.replacen(from, to, 1);
    }
    // The pass now returns its colour to `main`, which lays it over the old page.
    out = out.replace(
        "    return;\n  }\n\n  Field w",
        "    return outColor;\n  }\n\n  Field w",
    );
    out = out.replace(
        "    outColor = vec4((col + dither(gl_FragCoord.xy) / 255.0) * own, own);\n    return;",
        "    outColor = vec4((col + dither(gl_FragCoord.xy) / 255.0) * own, own);\n    return outColor;",
    );
    out = out.replace(
        "  outColor = vec4(col * own * (1.0 - over) + clamp(rgb + noise, 0.0, 1.0) * over, 1.0 - (1.0 - own) * (1.0 - over));\n}",
        "  outColor = vec4(col * own * (1.0 - over) + clamp(rgb + noise, 0.0, 1.0) * over, 1.0 - (1.0 - own) * (1.0 - over));\n  return outColor;\n}",
    );
    out
}

/// The renderer's main pass as the kit has it (`MAIN_FRAG`, LUMPS = 7, COVER_ZONE = 60.0).
pub const MAIN_FRAGMENT: &str = include_str!("../shaders/wave_main.frag");

/// The specks, a second tiny pass. Points come in the wave's points; agentwm maps them to the
/// screen as the main pass maps pixels the other way (`uToClipX`/`uToClipY` from the screen's
/// device px).
pub const DOT_VERTEX: &str = "#version 300 es
in vec3 aDot;
uniform vec2 uSize;
uniform float uPoint;
uniform float uUnit;
uniform vec2 uFlip;
uniform vec3 uToClipX, uToClipY;
out float vA;
void main() {
  vec2 p = aDot.xy;
  if (uFlip.x > 0.5) p.x = uSize.x - p.x;
  if (uFlip.y > 0.5) p.y = uSize.y - p.y;
  vec3 d = vec3(p * uUnit, 1.0);
  gl_Position = vec4(dot(uToClipX, d), dot(uToClipY, d), 0.0, 1.0);
  gl_PointSize = uPoint;
  vA = aDot.z;
}";

/// aDot.z packs opacity (fraction) and size in pt (integer part / 10).
pub const DOT_FRAGMENT: &str = "#version 300 es
precision highp float;
in float vA;
uniform float uScale;
uniform float uPoint;
uniform float uLight;
out vec4 outColor;
void main() {
  float a = fract(vA);
  float size = floor(vA) / 10.0;
  float r = length(gl_PointCoord - 0.5) * uPoint;
  float edge = size * uScale * 0.5;
  float cov = clamp(edge - r + 0.5, 0.0, 1.0);
  outColor = vec4(mix(vec3(1.0), vec3(0.05), uLight) * a * cov, a * cov);
}";

#[cfg(test)]
mod tests {
    use super::*;

    const OCEAN: [&str; 4] = ["#18c8ff", "#2f6bff", "#5b3dff", "#19e0c4"];

    #[test]
    fn four_colours_are_read_deep_vivid_light_pale() {
        let p = palette_of(Some(&OCEAN));
        assert_eq!(p.colors[0], [47.0, 107.0, 255.0]);
        assert_eq!(p.colors[2], [24.0, 200.0, 255.0]);
        assert_eq!(p.ahead, [25.0, 224.0, 196.0]);
        assert_eq!(p.behind, [24.0, 200.0, 255.0]);
        assert_eq!(p.colors.len(), 7);
        let kit = palette_of(None);
        assert_eq!(kit.colors.len(), 7);
        assert!(
            kit.colors
                .iter()
                .flatten()
                .all(|v| (0.0..=255.0).contains(v))
        );
    }

    #[test]
    fn the_light_rule_is_wcag_luminance_over_three_tenths() {
        assert!(on_light([255, 255, 255]));
        assert!(!on_light([10, 10, 10]));
        assert!(!on_light([128, 128, 128]));
        assert!(on_light([160, 160, 160]));
    }

    #[test]
    fn a_turn_takes_the_old_page_then_the_new_then_runs_to_its_end() {
        let mut turn = Turn::new(
            SweepFrom::Top,
            Some(&OCEAN),
            [1280.0, 720.0],
            [640.0, 0.0],
            None,
            false,
        );
        assert!(turn.frame().is_none());
        turn.step(0.0);
        assert_eq!(turn.phase, Phase::Waiting);
        turn.work_done();
        turn.step(0.3);
        assert_eq!(turn.frame().unwrap().take, Take::Old);
        assert!(!turn.turned());
        turn.step(0.31);
        let f = turn.frame().unwrap();
        assert_eq!(f.take, Take::New);
        assert!(f.old && !f.same && turn.turned());
        turn.step(0.32);
        assert_eq!(turn.frame().unwrap().take, Take::None);
        let total = turn.total();
        let mut t = 0.32;
        let mut cleared = false;
        while turn.step(t) {
            cleared |= !turn.frame().unwrap().old;
            t += 1.0 / 144.0;
        }
        assert!(
            cleared,
            "the old page goes once the front has left the screen"
        );
        assert!((t - 0.31 - total).abs() < 2.0 / 144.0);
        assert!(turn.frame().is_none());
    }

    #[test]
    fn the_wave_is_tuned_on_a_phone_and_scaled_to_the_screen() {
        let turn = Turn::new(SweepFrom::Top, None, [1280.0, 720.0], [0.0; 2], None, false);
        let k = (1280.0 * 720.0 / (393.0 * 852.0f64)).sqrt();
        assert!((turn.k - k).abs() < 1e-12);
        assert!((turn.style().hairline_width - 1.5 / k.sqrt()).abs() < 1e-12);
        // From the top: the bottom edge of the mirrored screen, 48·k short of the sides.
        assert!((turn.src.w - (1280.0 - 48.0 * k) / k).abs() < 1e-9);
        assert!((turn.src.y - (720.0 - 20.0 * k) / k).abs() < 1e-9);
        assert_eq!(turn.flip, [false, true]);
        let ring = Turn::new(
            SweepFrom::Center,
            None,
            [1280.0, 720.0],
            [600.0, 300.0],
            Some([560.0, 280.0, 80.0, 40.0]),
            false,
        );
        assert!((ring.src.x - 560.0 / k).abs() < 1e-9);
    }

    /// The wave depends on the clock alone: at 144 Hz, at 60 Hz and at uneven 6 to 7 ms steps it
    /// is in the same place at the same moment.
    #[test]
    fn the_same_moment_gives_the_same_frame_whatever_the_steps() {
        let play = |steps: &mut dyn Iterator<Item = f64>, until: f64| {
            let mut turn = Turn::new(
                SweepFrom::Center,
                Some(&OCEAN),
                [1280.0, 720.0],
                [640.0, 360.0],
                None,
                true,
            );
            turn.work_done();
            turn.step(0.0);
            turn.step(0.0);
            let mut t = 0.0;
            for dt in steps {
                if t + dt > until {
                    break;
                }
                t += dt;
                turn.step(t);
            }
            turn.step(until);
            turn.frame().unwrap()
        };
        let a = play(&mut std::iter::repeat(1.0 / 144.0), 1.234);
        let b = play(&mut std::iter::repeat(1.0 / 60.0), 1.234);
        let c = play(
            &mut (0..).map(|i| if i % 3 == 0 { 0.006 } else { 0.0068 }),
            1.234,
        );
        assert_eq!(a.field, b.field);
        assert_eq!(a.field, c.field);
        assert_eq!(a.dots, c.dots);
    }

    #[test]
    fn the_shader_is_the_kits_with_agentwms_reads() {
        let s = main_fragment();
        assert!(s.contains("textureLod(a, copyUv(uv), 0.0)"));
        assert!(s.contains("vec2 p = wavePoint();"));
        assert!(!s.contains("uPx.y - gl_FragCoord.y"));
        assert_eq!(s.matches("return outColor;").count(), 4);
    }
}
