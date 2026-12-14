//! Liquid Glass UI's controls that draw their own glass: Switch, Checkbox and RangeSlider
//! (github.com/bilalgursen/liquid-glass at ce60ac1, MIT; src/components/liquid-glass/controls).
//! Each paints what lies beneath its glass (a track, a box) into a layer of its own and puts one
//! lens over it, which [`CONTROLS_FRAGMENT`] draws; nothing behind the control is read.
//! Lengths are design units of the control unless said otherwise; places on screen are logical
//! pixels.

use serde::{Deserialize, Serialize};

use super::tokens::{Motion, Spring, springs};

/// The controls' shader, as the kit has it.
pub const CONTROLS_FRAGMENT: &str = include_str!("../shaders/liquid_controls.frag");
/// Its vertex shader: each corner with its place in the layers (v = 1 at the top).
pub const CONTROLS_VERTEX: &str = "#version 300 es
in vec2 aPos;
in vec2 aUv;
out vec2 vUv;
void main() {
  vUv = aUv;
  gl_Position = vec4(aPos, 0.0, 1.0);
}
";
/// The members of the shader's `Lens` block.
pub const CONTROLS_UNIFORMS: [&str; 31] = [
    "uSize",
    "uUnit",
    "uCenter",
    "uStretch",
    "uHalf",
    "uRadius",
    "uBevel",
    "uRefract",
    "uShift",
    "uMag",
    "uDisp",
    "uBlurC",
    "uBlurE",
    "uBlurShift",
    "uSurface",
    "uTopRefl",
    "uFrostCenter",
    "uFrostEdge",
    "uFrost",
    "uInner",
    "uLightDir",
    "uLightMix",
    "uDevicePx",
    "uRim",
    "uCaustic",
    "uLight",
    "uLensOn",
    "uFgHide",
    "uShSoft",
    "uShOff",
    "uShOp",
];

/// Device px per design unit of the hero slider on a typical laptop.
const SHADER_DPR_REF: f32 = 2.27;

pub type Rgb = [f32; 3];

fn hex(v: u32) -> Rgb {
    [
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
    ]
}

/// `glassTokens`: the colours of every control, light and dark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    pub surface: Rgb,
    pub track: Rgb,
    pub accent: Rgb,
    pub frost_center: Rgb,
    pub frost_edge: Rgb,
    /// The recessed box under a checkbox's cap: colour and alpha.
    pub well: [f32; 4],
}

impl Tokens {
    pub fn light() -> Tokens {
        Tokens {
            surface: hex(0xdedfe2),
            track: hex(0xc6c5c9),
            accent: hex(0x3291ff),
            frost_center: hex(0xf9fafc),
            frost_edge: hex(0xe2e4e9),
            well: [0.0, 0.0, 0.0, 0.055],
        }
    }

    pub fn dark() -> Tokens {
        Tokens {
            surface: hex(0x17181c),
            track: hex(0x34353b),
            accent: hex(0x3291ff),
            frost_center: hex(0x2a2c31),
            frost_edge: hex(0x1c1d21),
            well: [1.0, 1.0, 1.0, 0.06],
        }
    }

    /// Blends smoothly from [`Tokens::light`] (`dark = 0`) to [`Tokens::dark`] (`dark = 1`).
    pub fn eased(dark: f32) -> Tokens {
        let t = saturate(dark);
        let a = Tokens::light();
        let b = Tokens::dark();
        let mix3 = |x: Rgb, y: Rgb| [0, 1, 2].map(|i| lerp(x[i], y[i], t));
        let mix4 = |x: [f32; 4], y: [f32; 4]| [0, 1, 2, 3].map(|i| lerp(x[i], y[i], t));
        Tokens {
            surface: mix3(a.surface, b.surface),
            track: mix3(a.track, b.track),
            accent: mix3(a.accent, b.accent),
            frost_center: mix3(a.frost_center, b.frost_center),
            frost_edge: mix3(a.frost_edge, b.frost_edge),
            well: mix4(a.well, b.well),
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn saturate(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// The glass's optics (`GlassOptics`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Optics {
    pub refraction: f32,
    pub rest_refraction: f32,
    pub bevel_width: f32,
    pub corner_radius: f32,
    pub magnification: f32,
    pub dispersion: f32,
    pub blur_center: f32,
    pub blur_edge: f32,
    pub frost_blur: f32,
    pub rim_intensity: f32,
    pub top_reflection: f32,
    pub inner_shading: f32,
    pub caustic_strength: f32,
    pub shadow_opacity: f32,
    pub shadow_softness: f32,
    pub shadow_offset: f32,
}

/// The hero slider's optics (`sliderOptics`).
pub const SLIDER_OPTICS: Optics = Optics {
    refraction: 37.0,
    rest_refraction: 6.0,
    bevel_width: 62.0,
    corner_radius: 126.0,
    magnification: 0.0,
    dispersion: 0.12,
    blur_center: 0.35,
    blur_edge: 2.2,
    frost_blur: 4.0,
    rim_intensity: 0.55,
    top_reflection: 0.3,
    inner_shading: 0.1,
    caustic_strength: 0.08,
    shadow_opacity: 0.12,
    shadow_softness: 34.0,
    shadow_offset: 22.0,
};

impl Optics {
    /// `scaleOptics`: the slider's lengths for a lens `k` times its height.
    pub fn scaled(self, k: f32) -> Optics {
        Optics {
            refraction: self.refraction * k,
            rest_refraction: self.rest_refraction * k,
            bevel_width: self.bevel_width * k,
            shadow_softness: self.shadow_softness * k,
            shadow_offset: self.shadow_offset * k,
            ..self
        }
    }
}

/// One lens as the shader takes it (`LensState`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensState {
    pub x: f32,
    pub y: f32,
    pub hx: f32,
    pub hy: f32,
    pub radius: f32,
    pub bevel: f32,
    pub refract: f32,
    pub mag: f32,
    pub disp: f32,
    pub blur_center: f32,
    pub blur_edge: f32,
    pub frost: f32,
    pub rim: f32,
    pub caustic: f32,
    pub inner: f32,
    pub top_refl: f32,
    pub shadow_opacity: f32,
    pub shadow_softness: f32,
    pub shadow_offset: f32,
    pub stretch_x: f32,
    pub stretch_y: f32,
    pub shift_x: f32,
    pub frost_center: Option<Rgb>,
    pub frost_edge: Option<Rgb>,
    /// False: no lens, only the layer (`visible: false`).
    pub visible: bool,
}

/// `pressedLens`: between a small resting pill (`rest`, w and h) and the big pressed lens.
pub fn pressed_lens(
    press: f32,
    rest: [f32; 2],
    lens: [f32; 2],
    frost_at_rest: f32,
    o: Optics,
) -> LensState {
    let p = press.clamp(-0.12, 1.15);
    let pc = saturate(press);
    let hx = lerp(rest[0] / 2.0, lens[0] / 2.0, p);
    let hy = lerp(rest[1] / 2.0, lens[1] / 2.0, p);
    let frost = frost_at_rest * (1.0 - pc);
    let clear = 1.0 - frost;
    LensState {
        x: 0.0,
        y: 0.0,
        hx,
        hy,
        radius: lerp(rest[1] / 2.0, o.corner_radius, pc).min(hx.min(hy) - 1.0),
        bevel: lerp(rest[1] * 0.42, o.bevel_width, pc).max(2.0),
        refract: lerp(o.rest_refraction, o.refraction, pc) * lerp(0.06, 1.0, clear),
        mag: o.magnification * pc,
        disp: o.dispersion * clear,
        blur_center: lerp(o.blur_center, o.frost_blur, frost),
        blur_edge: lerp(o.blur_edge, o.frost_blur, frost),
        frost,
        rim: o.rim_intensity * lerp(0.04, 1.0, clear),
        caustic: o.caustic_strength * clear,
        inner: o.inner_shading * clear,
        top_refl: o.top_reflection * clear,
        shadow_opacity: o.shadow_opacity * lerp(0.55, 1.0, pc) * clear,
        shadow_softness: o.shadow_softness * lerp(0.6, 1.0, pc),
        shadow_offset: o.shadow_offset * lerp(0.5, 1.0, pc),
        stretch_x: 1.0,
        stretch_y: 1.0,
        shift_x: 0.0,
        frost_center: None,
        frost_edge: None,
        visible: true,
    }
}

/// A layer a control paints beneath its glass, as a 2D canvas holds it: premultiplied RGBA,
/// device pixels, top row first.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 4]>,
    /// Device px per logical px.
    pub scale: f32,
}

impl Layer {
    pub fn new(width: usize, height: usize, scale: f32) -> Layer {
        Layer {
            width,
            height,
            pixels: vec![[0.0; 4]; width * height],
            scale,
        }
    }

    /// Lays `colour` over a pixel by `cover` of it (source over).
    fn blend(&mut self, x: usize, y: usize, colour: Rgb, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let p = &mut self.pixels[y * self.width + x];
        for i in 0..3 {
            p[i] = colour[i] * alpha + p[i] * (1.0 - alpha);
        }
        p[3] = alpha + p[3] * (1.0 - alpha);
    }

    /// Paints every pixel by its signed distance (logical px, negative inside), one pixel soft.
    fn paint(&mut self, colour: Rgb, alpha: f32, bounds: [f32; 4], sdf: impl Fn(f32, f32) -> f32) {
        let s = self.scale;
        let x0 = ((bounds[0] * s).floor().max(0.0)) as usize;
        let y0 = ((bounds[1] * s).floor().max(0.0)) as usize;
        let x1 = (((bounds[0] + bounds[2]) * s).ceil() as usize).min(self.width);
        let y1 = (((bounds[1] + bounds[3]) * s).ceil() as usize).min(self.height);
        for y in y0..y1 {
            for x in x0..x1 {
                let d = sdf((x as f32 + 0.5) / s, (y as f32 + 0.5) / s) * s;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                self.blend(x, y, colour, cover * alpha);
            }
        }
    }

    /// `roundRect` filled, in logical px.
    pub fn round_rect(&mut self, rect: [f32; 4], radius: f32, colour: Rgb, alpha: f32) {
        let [x, y, w, h] = rect;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = radius.clamp(0.0, w.min(h) / 2.0);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        self.paint(colour, alpha, rect, |px, py| {
            let qx = (px - cx).abs() - (w / 2.0 - r);
            let qy = (py - cy).abs() - (h / 2.0 - r);
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
        });
    }

    /// The first `part` (0 to 1) of a polyline stroked `width` wide with round caps and joins.
    pub fn stroke(&mut self, points: &[[f32; 2]], width: f32, part: f32, colour: Rgb, alpha: f32) {
        let lengths: Vec<f32> = points
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .collect();
        let mut left = lengths.iter().sum::<f32>() * saturate(part);
        let mut segments = Vec::new();
        for (w, len) in points.windows(2).zip(&lengths) {
            if left <= 0.0 {
                break;
            }
            let t = (left / len).min(1.0);
            let end = [
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ];
            segments.push((w[0], end));
            left -= len;
        }
        if segments.is_empty() {
            return;
        }
        let half = width / 2.0;
        let xs = segments.iter().flat_map(|(a, b)| [a[0], b[0]]);
        let ys = segments.iter().flat_map(|(a, b)| [a[1], b[1]]);
        let (x0, x1) = xs.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let (y0, y1) = ys.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let bounds = [
            x0 - half - 1.0,
            y0 - half - 1.0,
            x1 - x0 + width + 2.0,
            y1 - y0 + width + 2.0,
        ];
        self.paint(colour, alpha, bounds, |px, py| {
            segments
                .iter()
                .map(|(a, b)| {
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let l2 = (dx * dx + dy * dy).max(1e-9);
                    let t = (((px - a[0]) * dx + (py - a[1]) * dy) / l2).clamp(0.0, 1.0);
                    (px - a[0] - dx * t).hypot(py - a[1] - dy * t)
                })
                .fold(f32::MAX, f32::min)
                - half
        });
    }

    /// `drawTrack`: a flat pill and an accent fill ending at `fill_end` over it.
    #[allow(clippy::too_many_arguments)]
    fn track(
        &mut self,
        x: f32,
        y: f32,
        length: f32,
        height: f32,
        fill_end: f32,
        t: &Tokens,
        accent: Rgb,
        fill: f32,
    ) {
        self.round_rect(
            [x, y - height / 2.0, length, height],
            height / 2.0,
            t.track,
            1.0,
        );
        let end = (x + height).max(fill_end);
        if fill_end <= x || fill <= 0.0 {
            return;
        }
        self.round_rect(
            [x, y - height / 2.0, end - x, height],
            height / 2.0,
            accent,
            fill,
        );
    }
}

/// What the pointer does to a control this frame, in its own logical px from its box's corner.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Touch {
    pub at: Option<[f32; 2]>,
    pub down: bool,
}

/// What a control draws: its canvas (logical size, and where it lies from the control's box),
/// design units per logical px, the layer beneath the glass and the lens.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub canvas: [f32; 4],
    pub unit: f32,
    pub layer: Layer,
    pub lens: LensState,
}

/// Which control, and its own state.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Switch(Switch),
    Checkbox(Checkbox),
    Slider(Slider),
}

impl Control {
    /// Its box (the part the pointer works on): logical width and height.
    pub fn size(&self) -> [f32; 2] {
        match self {
            Control::Switch(s) => s.size(),
            Control::Checkbox(c) => [c.box_size, c.box_size],
            Control::Slider(s) => [s.width, REST.1 * s.unit() + 8.0],
        }
    }

    /// Moves it `dt` seconds on; false once nothing moves. `now`: seconds, for flicks.
    pub fn step(&mut self, touch: Touch, now: f32, dt: f32) -> bool {
        match self {
            Control::Switch(s) => s.step(touch, now, dt),
            Control::Checkbox(c) => c.step(touch, dt),
            Control::Slider(s) => s.step(touch, dt),
        }
    }

    pub fn draw(&self, tokens: &Tokens, scale: f32) -> Drawn {
        match self {
            Control::Switch(s) => s.draw(tokens, scale),
            Control::Checkbox(c) => c.draw(tokens, scale),
            Control::Slider(s) => s.draw(tokens, scale),
        }
    }

    /// Whether it is on (a switch or checkbox), or its value from 0 to 1 (a slider).
    pub fn value(&self) -> f32 {
        match self {
            Control::Switch(s) => s.on as u8 as f32,
            Control::Checkbox(c) => c.on as u8 as f32,
            Control::Slider(s) => s.value,
        }
    }

    /// The lens centre and half-size `[cx, cy, hx, hy]` in control-local logical pixels, for
    /// placing press light where the pointer landed on the knob or cap.
    pub fn lens_box(&self) -> [f32; 4] {
        match self {
            Control::Switch(s) => {
                let u = s.unit();
                let (kw, kh) = SWITCH_KNOB;
                let pad = (SWITCH_TRACK.1 - kh) / 2.0;
                let k = kh * s.lens_scale / 120.0;
                let o = Optics {
                    refraction: s.refraction,
                    corner_radius: 999.0,
                    ..SLIDER_OPTICS.scaled(k)
                };
                let l = pressed_lens(
                    s.press.x,
                    [kw, kh],
                    [kw * s.lens_scale, kh * s.lens_scale],
                    1.0,
                    o,
                );
                [
                    (pad + kw / 2.0 + s.pos.x * Switch::travel()) * u,
                    (SWITCH_TRACK.1 / 2.0) * u,
                    l.hx * u,
                    l.hy * u,
                ]
            }
            Control::Checkbox(c) => {
                let b = c.box_size;
                let u = b / BOX;
                let scaled = SLIDER_OPTICS.scaled(BOX * CAP * c.swell / 120.0);
                let l = pressed_lens(
                    c.press.x,
                    [BOX * CAP, BOX * CAP],
                    [BOX * CAP * c.swell, BOX * CAP * c.swell],
                    0.0,
                    scaled,
                );
                [b / 2.0, b / 2.0, l.hx * u, l.hy * u]
            }
            Control::Slider(s) => {
                let u = s.unit();
                let area_h = REST.1 * u + 8.0;
                let (l, gx) = s.glass();
                [
                    gx * u,
                    area_h / 2.0,
                    l.hx * (1.0 + s.stretch.abs()) * u,
                    l.hy * (1.0 - s.stretch.abs() * 0.45) * u,
                ]
            }
        }
    }

    /// Serializable visual snapshot for sending over `agentwm-glass-v1`.
    pub fn snapshot(
        &self,
        at: [f32; 2],
        dark: f32,
        press_light: Option<([f32; 2], f32)>,
    ) -> ControlSnapshot {
        let kind = match self {
            Control::Switch(s) => SnapshotKind::Switch {
                height: s.height,
                color: s.color,
                pos: s.pos.x,
                press: s.press.x,
                lens_scale: s.lens_scale,
                refraction: s.refraction,
            },
            Control::Checkbox(c) => SnapshotKind::Checkbox {
                box_size: c.box_size,
                circle: c.circle,
                color: c.color,
                swell: c.swell,
                fill: c.fill.x,
                press: c.press.x,
            },
            Control::Slider(s) => SnapshotKind::Slider {
                width: s.width,
                track_height: s.track_height,
                color: s.color,
                rest_frost: s.rest_frost,
                shown: s.shown.x,
                press: s.press.x,
                stretch: s.stretch,
            },
        };
        ControlSnapshot {
            at,
            dark: saturate(dark),
            press_light,
            kind,
        }
    }
}

/// Visual state of one control on a shell surface, sent as JSON over `agentwm-glass-v1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlSnapshot {
    pub at: [f32; 2],
    /// Smooth theme blend from light (`0.0`) to dark (`1.0`).
    pub dark: f32,
    pub press_light: Option<([f32; 2], f32)>,
    pub kind: SnapshotKind,
}

/// Which control a [`ControlSnapshot`] describes and its current spring positions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SnapshotKind {
    Switch {
        height: f32,
        color: Option<Rgb>,
        pos: f32,
        press: f32,
        lens_scale: f32,
        refraction: f32,
    },
    Checkbox {
        box_size: f32,
        circle: bool,
        color: Option<Rgb>,
        swell: f32,
        fill: f32,
        press: f32,
    },
    Slider {
        width: f32,
        track_height: f32,
        color: Option<Rgb>,
        rest_frost: f32,
        shown: f32,
        press: f32,
        stretch: f32,
    },
}

impl ControlSnapshot {
    /// Renders this snapshot's track/box layer and lens parameters at `scale`.
    pub fn draw(&self, scale: f32) -> (Drawn, Tokens) {
        let tokens = Tokens::eased(self.dark);
        let drawn = match self.kind {
            SnapshotKind::Switch {
                height,
                color,
                pos,
                press,
                lens_scale,
                refraction,
            } => {
                let mut s = Switch::new(pos > 0.5, height);
                s.color = color;
                s.pos = Spring::at(pos);
                s.press = Spring::at(press);
                s.lens_scale = lens_scale;
                s.refraction = refraction;
                s.draw(&tokens, scale)
            }
            SnapshotKind::Checkbox {
                box_size,
                circle,
                color,
                swell,
                fill,
                press,
            } => {
                let mut c = Checkbox::new(fill > 0.5, box_size, circle);
                c.color = color;
                c.swell = swell;
                c.fill = Spring::at(fill);
                c.press = Spring::at(press);
                c.draw(&tokens, scale)
            }
            SnapshotKind::Slider {
                width,
                track_height,
                color,
                rest_frost,
                shown,
                press,
                stretch,
            } => {
                let mut s = Slider::new(shown, width, track_height);
                s.color = color;
                s.rest_frost = rest_frost;
                s.shown = Spring::at(shown);
                s.press = Spring::at(press);
                s.stretch = stretch;
                s.draw(&tokens, scale)
            }
        };
        (drawn, tokens)
    }
}

fn canvas_layer(canvas: [f32; 4], scale: f32) -> Layer {
    Layer::new(
        ((canvas[2] * scale).round() as usize).max(2),
        ((canvas[3] * scale).round() as usize).max(2),
        scale,
    )
}

/// A held pointer: where it pressed, and where it has been lately.
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    start_x: f32,
    start_pos: f32,
    moved: bool,
    trail: Vec<(f32, f32)>,
}

const SWITCH_TRACK: (f32, f32) = (137.0, 60.0);
const SWITCH_KNOB: (f32, f32) = (81.0, 51.0);
const SWITCH_MARGIN: (f32, f32, f32) = (60.0, 50.0, 130.0);
/// A flick: let go while the knob moves at least this fast (logical px per ms) over this long.
const FLICK_SPEED: f32 = 0.11;
const FLICK_WINDOW: f32 = 0.08;

/// The Switch: a track and a frosted knob that swells into clear glass as it crosses.
#[derive(Debug, Clone, PartialEq)]
pub struct Switch {
    pub on: bool,
    /// Its height (22, 28 or 36 for sm, md, lg).
    pub height: f32,
    pub color: Option<Rgb>,
    pub lens_scale: f32,
    pub refraction: f32,
    pub knob_bounce: f32,
    pos: Spring,
    press: Spring,
    pressed: bool,
    drag_pos: Option<f32>,
    drag: Option<Drag>,
}

impl Switch {
    pub fn new(on: bool, height: f32) -> Switch {
        Switch {
            on,
            height,
            color: None,
            lens_scale: 1.55,
            refraction: 26.0,
            knob_bounce: 0.3,
            pos: Spring::at(on as u8 as f32),
            press: Spring::default(),
            pressed: false,
            drag_pos: None,
            drag: None,
        }
    }

    fn unit(&self) -> f32 {
        self.height / SWITCH_TRACK.1
    }

    fn travel() -> f32 {
        let pad = (SWITCH_TRACK.1 - SWITCH_KNOB.1) / 2.0;
        SWITCH_TRACK.0 - SWITCH_KNOB.0 - pad * 2.0
    }

    pub fn size(&self) -> [f32; 2] {
        [SWITCH_TRACK.0 * self.unit(), self.height]
    }

    #[allow(clippy::collapsible_match)]
    fn step(&mut self, touch: Touch, now: f32, dt: f32) -> bool {
        let [w, h] = self.size();
        let unit = self.unit();
        match (&mut self.drag, touch.at, touch.down) {
            (None, Some([x, y]), true) if (0.0..=w).contains(&x) && (0.0..=h).contains(&y) => {
                self.pressed = true;
                self.drag = Some(Drag {
                    start_x: x,
                    start_pos: self.on as u8 as f32,
                    moved: false,
                    trail: vec![(x, now)],
                });
            }
            (Some(d), at, true) => {
                if let Some([x, _]) = at {
                    d.trail.push((x, now));
                    while d.trail.len() > 2 && now - d.trail[0].1 > FLICK_WINDOW {
                        d.trail.remove(0);
                    }
                    let dx = x - d.start_x;
                    if d.moved || dx.abs() >= 3.0 {
                        d.moved = true;
                        self.drag_pos =
                            Some(saturate(d.start_pos + dx / (Switch::travel() * unit)));
                    }
                }
            }
            (Some(_), at, false) => {
                let d = self.drag.take().expect("held");
                self.pressed = false;
                let x = at.map_or(d.trail.last().map_or(d.start_x, |t| t.0), |a| a[0]);
                let first = d.trail[0];
                let span = (now - first.1) * 1000.0;
                let speed = if span > 0.0 && span <= FLICK_WINDOW * 2000.0 {
                    (x - first.0) / span
                } else {
                    0.0
                };
                self.on = if !d.moved {
                    !self.on
                } else if speed.abs() >= FLICK_SPEED {
                    speed > 0.0
                } else {
                    self.drag_pos.unwrap_or(0.0) > 0.5
                };
                self.drag_pos = None;
            }
            _ => {}
        }
        let target = self.drag_pos.unwrap_or(self.on as u8 as f32);
        let travelling = self.drag_pos.is_none() && (self.pos.x - target).abs() > 0.08;
        let a = if self.drag_pos.is_some() {
            self.pos.step(
                target,
                Motion {
                    omega: 40.0,
                    zeta: 1.0,
                },
                dt,
            )
        } else {
            self.pos.step(
                target,
                Motion {
                    omega: 15.0,
                    zeta: 1.0 - self.knob_bounce,
                },
                dt,
            )
        };
        let b = self.press.step(
            if self.pressed || travelling { 1.0 } else { 0.0 },
            springs::PRESS,
            dt,
        );
        a || b || self.drag.is_some()
    }

    fn draw(&self, t: &Tokens, scale: f32) -> Drawn {
        let u = self.unit();
        let (mx, top, bottom) = SWITCH_MARGIN;
        let (tw, th) = SWITCH_TRACK;
        let canvas = [
            -mx * u,
            -top * u,
            (tw + mx * 2.0) * u,
            (th + top + bottom) * u,
        ];
        let mut layer = canvas_layer(canvas, scale);
        layer.track(
            mx * u,
            (top + th / 2.0) * u,
            tw * u,
            self.height,
            (mx + tw) * u,
            t,
            self.color.unwrap_or(t.accent),
            saturate(self.pos.x),
        );
        let (kw, kh) = SWITCH_KNOB;
        let k = kh * self.lens_scale / 120.0;
        let o = Optics {
            refraction: self.refraction,
            corner_radius: 999.0,
            ..SLIDER_OPTICS.scaled(k)
        };
        let mut lens = pressed_lens(
            self.press.x,
            [kw, kh],
            [kw * self.lens_scale, kh * self.lens_scale],
            1.0,
            o,
        );
        let pad = (th - kh) / 2.0;
        lens.x = mx + pad + kw / 2.0 + self.pos.x * Switch::travel();
        lens.y = top + th / 2.0;
        lens.frost_center = Some([1.0; 3]);
        lens.frost_edge = Some(hex(0xe9ebef));
        Drawn {
            canvas,
            unit: u,
            layer,
            lens,
        }
    }
}

const BOX: f32 = 100.0;
const BOX_MARGIN: (f32, f32, f32) = (40.0, 40.0, 120.0);
const CAP: f32 = 1.2;
const REST_BEND: f32 = 0.55;

/// The Checkbox: a glass cap over a recessed box whose fill and check draw in beneath it.
#[derive(Debug, Clone, PartialEq)]
pub struct Checkbox {
    pub on: bool,
    /// Its box's side (18, 22 or 28 for sm, md, lg).
    pub box_size: f32,
    pub circle: bool,
    pub color: Option<Rgb>,
    pub swell: f32,
    fill: Spring,
    press: Spring,
    pressed: bool,
}

impl Checkbox {
    pub fn new(on: bool, box_size: f32, circle: bool) -> Checkbox {
        Checkbox {
            on,
            box_size,
            circle,
            color: None,
            swell: 1.18,
            fill: Spring::at(on as u8 as f32),
            press: Spring::default(),
            pressed: false,
        }
    }

    fn step(&mut self, touch: Touch, dt: f32) -> bool {
        let b = self.box_size;
        let over = touch
            .at
            .is_some_and(|[x, y]| (0.0..=b).contains(&x) && (0.0..=b).contains(&y));
        if touch.down && over && !self.pressed {
            self.pressed = true;
        } else if self.pressed && !touch.down {
            self.pressed = false;
            if over {
                self.on = !self.on;
            }
        } else if self.pressed && !over {
            // `onPointerLeave`: the press lets go, and nothing is toggled.
            self.pressed = false;
        }
        let a = self.fill.step(
            self.on as u8 as f32,
            Motion {
                omega: 18.0,
                zeta: 1.0,
            },
            dt,
        );
        let c = self
            .press
            .step(self.pressed as u8 as f32, springs::PRESS, dt);
        a || c || self.pressed
    }

    fn draw(&self, t: &Tokens, scale: f32) -> Drawn {
        let b = self.box_size;
        let u = b / BOX;
        let (mx, top, bottom) = BOX_MARGIN;
        let canvas = [
            -mx * u,
            -top * u,
            (BOX + mx * 2.0) * u,
            (BOX + top + bottom) * u,
        ];
        let mut layer = canvas_layer(canvas, scale);
        let radius = if self.circle { BOX / 2.0 } else { 30.0 };
        let (x, y) = (mx * u, top * u);
        let r = radius / BOX * b;
        let [wr, wg, wb, wa] = t.well;
        layer.round_rect([x, y, b, b], r, [wr, wg, wb], wa);
        let p = saturate(self.fill.x);
        if p > 0.0 {
            layer.round_rect([x, y, b, b], r, self.color.unwrap_or(t.accent), p);
            if p > 0.02 {
                let (cx, cy) = (x + b / 2.0, y + b / 2.0);
                let points = [[-0.27, 0.02], [-0.08, 0.2], [0.29, -0.2]]
                    .map(|[px, py]| [cx + px * b, cy + py * b]);
                layer.stroke(&points, b * 0.13, p, [1.0; 3], p);
            }
        }
        let scaled = SLIDER_OPTICS.scaled(BOX * CAP * self.swell / 120.0);
        let o = Optics {
            rest_refraction: scaled.refraction * REST_BEND,
            corner_radius: radius * CAP * self.swell,
            ..scaled
        };
        let mut lens = pressed_lens(
            self.press.x,
            [BOX * CAP, BOX * CAP],
            [BOX * CAP * self.swell, BOX * CAP * self.swell],
            0.0,
            o,
        );
        lens.radius = radius * (lens.hy / (BOX / 2.0));
        lens.x = mx + BOX / 2.0;
        lens.y = top + BOX / 2.0;
        Drawn {
            canvas,
            unit: u,
            layer,
            lens,
        }
    }
}

const SLIDER_TRACK: f32 = 32.0;
const LENS: (f32, f32) = (245.0, 120.0);
const REST: (f32, f32) = (132.0, 68.0);
const PRESS_LEAD: f32 = 22.0;
const SLIDER_MARGIN: (f32, f32, f32) = (80.0, 80.0, 220.0);

/// The RangeSlider: a track with an accent fill and a white thumb that turns to clear glass while
/// held.
#[derive(Debug, Clone, PartialEq)]
pub struct Slider {
    /// Its value, 0 to 1.
    pub value: f32,
    /// Its track's length and height (8, 12, 18 or 26 for sm, md, lg, xl).
    pub width: f32,
    pub track_height: f32,
    pub color: Option<Rgb>,
    pub rest_frost: f32,
    shown: Spring,
    press: Spring,
    stretch: f32,
    pressed: bool,
    drag: Option<Drag>,
}

impl Slider {
    pub fn new(value: f32, width: f32, track_height: f32) -> Slider {
        Slider {
            value: saturate(value),
            width,
            track_height,
            color: None,
            rest_frost: 1.0,
            shown: Spring::at(saturate(value)),
            press: Spring::default(),
            stretch: 0.0,
            pressed: false,
            drag: None,
        }
    }

    fn unit(&self) -> f32 {
        self.track_height / SLIDER_TRACK
    }

    fn length(&self) -> f32 {
        (self.width / self.unit()).max(1.0)
    }

    fn glass(&self) -> (LensState, f32) {
        let lens = pressed_lens(
            self.press.x,
            [REST.0, REST.1],
            [LENS.0, LENS.1],
            self.rest_frost,
            SLIDER_OPTICS,
        );
        let pc = saturate(self.press.x);
        let inset = lens.hx * (1.0 - 0.44 * pc);
        let length = self.length();
        let x = (self.shown.x * length - PRESS_LEAD * pc)
            .max(inset)
            .min(length - inset);
        (lens, x)
    }

    fn step(&mut self, touch: Touch, dt: f32) -> bool {
        let u = self.unit();
        let area_h = REST.1 * u + 8.0;
        match (&mut self.drag, touch.at, touch.down) {
            (None, Some([x, y]), true)
                if (0.0..=self.width).contains(&x) && (0.0..=area_h).contains(&y) =>
            {
                self.pressed = true;
                let (lens, gx) = self.glass();
                let mut start = self.value;
                // Pressed on the track rather than the glass: it jumps there.
                if (x / u - gx).abs() > lens.hx + 8.0 {
                    start = saturate(x / self.width);
                    self.value = start;
                }
                self.drag = Some(Drag {
                    start_x: x,
                    start_pos: start,
                    moved: false,
                    trail: Vec::new(),
                });
            }
            (Some(d), Some([x, _]), true) => {
                let dx = x - d.start_x;
                if dx.abs() > 3.0 {
                    d.moved = true;
                }
                self.value = saturate(d.start_pos + dx / self.width);
            }
            (Some(_), _, false) => {
                self.drag = None;
                self.pressed = false;
            }
            _ => {}
        }
        let length = self.length();
        let moving = self.shown.step(
            self.value,
            Motion {
                omega: 30.0,
                zeta: 1.0,
            },
            dt,
        );
        // Squash and stretch with its speed.
        let speed = self.shown.v * length;
        let stretch = (speed * 3e-5 * 3.0).clamp(-0.04, 0.04);
        self.stretch += (stretch - self.stretch) * (dt * 18.0).min(1.0);
        let pressing = self
            .press
            .step(self.pressed as u8 as f32, springs::PRESS, dt);
        moving || pressing || self.stretch.abs() > 1e-4 || self.drag.is_some()
    }

    fn draw(&self, t: &Tokens, scale: f32) -> Drawn {
        let u = self.unit();
        let (mx, top, bottom) = SLIDER_MARGIN;
        let area_h = REST.1 * u + 8.0;
        let canvas = [
            -mx * u,
            area_h / 2.0 - top * u,
            self.width + mx * 2.0 * u,
            (top + bottom) * u,
        ];
        let mut layer = canvas_layer(canvas, scale);
        let length = self.length();
        layer.track(
            mx * u,
            top * u,
            self.width,
            SLIDER_TRACK * u,
            (mx + self.shown.x * length) * u,
            t,
            self.color.unwrap_or(t.accent),
            1.0,
        );
        let (mut lens, x) = self.glass();
        lens.x = mx + x;
        lens.y = top;
        lens.stretch_x = 1.0 + self.stretch.abs();
        lens.stretch_y = 1.0 - self.stretch.abs() * 0.45;
        lens.shift_x = self.stretch * -60.0;
        lens.frost_center = Some([1.0; 3]);
        lens.frost_edge = Some(hex(0xe9ebef));
        Drawn {
            canvas,
            unit: u,
            layer,
            lens,
        }
    }
}

/// A value of the shader's `Lens` block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    F1(f32),
    F2([f32; 2]),
    F3([f32; 3]),
    F4([f32; 4]),
}

/// The pointer's light on a control: where its rim leans (an angle, and how much, 0 to 1) and the
/// light of a press, from the lens centre in logical px, with how bright it is (0 to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub aim: f32,
    pub aim_mix: f32,
    pub press: Option<([f32; 2], f32)>,
}

impl Default for Light {
    fn default() -> Light {
        Light {
            aim: -std::f32::consts::FRAC_PI_2,
            aim_mix: 0.0,
            press: None,
        }
    }
}

/// The block as `render` and `pointerLight` fill it for `drawn` at `scale` device px per
/// logical px, on a page of `surface` (the tokens' when None).
pub fn uniforms(
    drawn: &Drawn,
    tokens: &Tokens,
    surface: Option<Rgb>,
    light: Light,
    dark: bool,
) -> Vec<(&'static str, Value)> {
    use Value::*;
    let l = &drawn.lens;
    let s = drawn.layer.scale;
    let unit = drawn.unit * s;
    let mut u = vec![
        (
            "uSize",
            F2([drawn.layer.width as f32, drawn.layer.height as f32]),
        ),
        ("uUnit", F1(unit)),
        ("uDevicePx", F1(1.0 / unit)),
        ("uBlurShift", F1((unit / SHADER_DPR_REF).max(1e-3).log2())),
        ("uCenter", F2([l.x, l.y])),
        ("uHalf", F2([l.hx.max(0.5), l.hy.max(0.5)])),
        ("uRadius", F1(l.radius.min(l.hx.min(l.hy) - 0.5).max(0.0))),
        ("uBevel", F1(l.bevel.max(1.0))),
        ("uRefract", F1(l.refract)),
        ("uMag", F1(l.mag)),
        ("uDisp", F1(l.disp)),
        ("uBlurC", F1(l.blur_center)),
        ("uBlurE", F1(l.blur_edge)),
        ("uFrost", F1(l.frost)),
        ("uRim", F1(l.rim)),
        ("uCaustic", F1(l.caustic)),
        ("uInner", F1(l.inner)),
        ("uTopRefl", F1(l.top_refl)),
        ("uShOp", F1(l.shadow_opacity)),
        ("uShSoft", F1(l.shadow_softness)),
        ("uShOff", F1(l.shadow_offset)),
        ("uStretch", F2([l.stretch_x, l.stretch_y])),
        ("uShift", F2([l.shift_x, 0.0])),
        (
            "uFrostCenter",
            F3(l.frost_center.unwrap_or(tokens.frost_center)),
        ),
        ("uFrostEdge", F3(l.frost_edge.unwrap_or(tokens.frost_edge))),
        ("uSurface", F3(surface.unwrap_or(tokens.surface))),
        ("uLensOn", F1(if l.visible { 1.0 } else { 0.0 })),
        ("uFgHide", F1(0.0)),
        ("uLightDir", F2([light.aim.cos(), light.aim.sin()])),
        ("uLightMix", F1(light.aim_mix)),
    ];
    let press = light
        .press
        .filter(|(_, shine)| *shine > 0.0)
        .map(|([x, y], shine)| {
            let span = (super::tokens::light::SIZE * 2.0 * l.hx.max(l.hy) * drawn.unit).clamp(
                super::tokens::light::SIZE_MIN,
                super::tokens::light::SIZE_MAX,
            );
            let strength = if dark {
                super::tokens::light::STRENGTH_DARK
            } else {
                super::tokens::light::STRENGTH
            };
            [
                x / drawn.unit,
                y / drawn.unit,
                span / drawn.unit,
                saturate(shine) * strength,
            ]
        });
    u.push(("uLight", F4(press.unwrap_or([0.0, 0.0, 1.0, 0.0]))));
    u
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Control, touch: Touch, t0: f32, seconds: f32) -> f32 {
        let mut now = t0;
        for _ in 0..(seconds * 120.0) as usize {
            now += 1.0 / 120.0;
            c.step(touch, now, 1.0 / 120.0);
        }
        now
    }

    #[test]
    fn the_shader_is_the_kits_and_has_every_member_of_its_block() {
        assert!(CONTROLS_FRAGMENT.starts_with("#version 300 es\n"));
        for name in CONTROLS_UNIFORMS {
            assert!(CONTROLS_FRAGMENT.contains(&format!(" {name};")), "{name}");
        }
    }

    #[test]
    fn a_pressed_lens_at_rest_is_a_white_pill_and_held_it_is_clear_glass() {
        let rest = pressed_lens(0.0, [132.0, 68.0], [245.0, 120.0], 1.0, SLIDER_OPTICS);
        assert_eq!(
            (rest.hx, rest.hy, rest.frost, rest.shadow_opacity),
            (66.0, 34.0, 1.0, 0.0)
        );
        let held = pressed_lens(1.0, [132.0, 68.0], [245.0, 120.0], 1.0, SLIDER_OPTICS);
        assert_eq!(
            (held.hx, held.hy, held.frost, held.refract),
            (122.5, 60.0, 0.0, 37.0)
        );
        assert_eq!(held.radius, 59.0);
    }

    #[test]
    fn a_switch_toggles_on_a_click_and_by_where_it_is_dragged() {
        let mut c = Control::Switch(Switch::new(false, 28.0));
        let at = |x| Touch {
            at: Some([x, 14.0]),
            down: true,
        };
        let t = run(&mut c, at(10.0), 0.0, 0.1);
        let t = run(
            &mut c,
            Touch {
                down: false,
                ..at(10.0)
            },
            t,
            1.0,
        );
        assert_eq!(c.value(), 1.0, "a click turns it on");
        // Dragged slowly back to the left and let go there: off.
        let mut t = run(&mut c, at(50.0), t, 0.1);
        for i in 0..40 {
            t = run(&mut c, at(50.0 - i as f32), t, 0.02);
        }
        run(
            &mut c,
            Touch {
                down: false,
                ..at(10.0)
            },
            t,
            1.0,
        );
        assert_eq!(c.value(), 0.0);
    }

    #[test]
    fn a_switch_knob_swells_into_glass_while_it_crosses() {
        let mut s = Switch::new(false, 28.0);
        s.on = true;
        let mut most: f32 = 0.0;
        for _ in 0..360 {
            s.step(Touch::default(), 0.0, 1.0 / 120.0);
            most = most.max(s.draw(&Tokens::light(), 1.0).lens.hx);
        }
        assert!(most > 81.0 / 2.0 * 1.3, "it swelled to {most}");
        let still = s.draw(&Tokens::light(), 1.0).lens;
        assert_eq!(
            (still.hx, still.frost),
            (40.5, 1.0),
            "and settles a white knob"
        );
    }

    #[test]
    fn a_checkbox_fills_and_draws_its_check_beneath_the_cap() {
        let mut c = Control::Checkbox(Checkbox::new(false, 22.0, false));
        let on = Touch {
            at: Some([11.0, 11.0]),
            down: true,
        };
        let t = run(&mut c, on, 0.0, 0.1);
        run(&mut c, Touch { down: false, ..on }, t, 1.0);
        assert_eq!(c.value(), 1.0);
        let drawn = c.draw(&Tokens::light(), 2.0);
        let px = |x: f32, y: f32| {
            let (x, y) = (
                ((x - drawn.canvas[0]) * 2.0) as usize,
                ((y - drawn.canvas[1]) * 2.0) as usize,
            );
            drawn.layer.pixels[y * drawn.layer.width + x]
        };
        let blue = px(3.0, 3.0);
        assert!(
            (blue[2] - Tokens::light().accent[2]).abs() < 0.01 && blue[3] > 0.99,
            "{blue:?}"
        );
        let check = px(22.0 * (0.5 - 0.08), 22.0 * (0.5 + 0.2));
        assert!(check[0] > 0.95, "the check is white: {check:?}");
        assert_eq!(px(-5.0, -5.0), [0.0; 4], "nothing around the box");
    }

    #[test]
    fn a_slider_follows_a_drag_and_jumps_to_a_press_on_its_track() {
        let mut c = Control::Slider(Slider::new(0.4, 300.0, 12.0));
        let at = |x| Touch {
            at: Some([x, 15.0]),
            down: true,
        };
        let t = run(&mut c, at(285.0), 0.0, 0.05);
        assert!((c.value() - 0.95).abs() < 1e-4, "jumped: {}", c.value());
        let t = run(&mut c, at(225.0), t, 0.3);
        assert!((c.value() - 0.75).abs() < 1e-4, "dragged: {}", c.value());
        run(
            &mut c,
            Touch {
                down: false,
                ..at(225.0)
            },
            t,
            1.0,
        );
        let Control::Slider(s) = &c else {
            unreachable!()
        };
        assert_eq!(
            s.draw(&Tokens::light(), 1.0).lens.frost,
            1.0,
            "let go, a white thumb again"
        );
    }

    #[test]
    fn control_snapshot_round_trips_through_json_and_draws_identically() {
        let cases = [
            Control::Switch(Switch::new(true, 28.0)),
            Control::Checkbox(Checkbox::new(true, 22.0, true)),
            Control::Slider(Slider::new(0.65, 240.0, 12.0)),
        ];
        for c in cases {
            let snap = c.snapshot([12.5, 34.0], 1.0, Some(([1.0, -2.0], 0.5)));
            let json = serde_json::to_vec(&snap).expect("serialize");
            let back: ControlSnapshot = serde_json::from_slice(&json).expect("deserialize");
            assert_eq!(back, snap);
            let direct = c.draw(&Tokens::dark(), 1.0);
            let (from_snap, _) = back.draw(1.0);
            assert_eq!(from_snap.canvas, direct.canvas);
            assert_eq!(from_snap.lens, direct.lens);
        }
    }
}
