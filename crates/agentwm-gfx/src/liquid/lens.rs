//! One frame of one glass shape and what its shader is given for it: `GlassLens` and the uniforms
//! `draw` sets in src/components/liquid-glass/engine.ts, and the lenses `GlassLayer`
//! (glass-layer.tsx) and `GlassCard` (glass-card.tsx) make, of github.com/bilalgursen/liquid-glass
//! at ce60ac1, MIT. Lengths are logical pixels (the kit's CSS px) unless said otherwise.

use super::tokens::{DESIGN_HEIGHT, light, mirror};
use crate::theme::{Appearance, Material, PANEL_BLUR, panel_dark};

pub type Rgb = [f32; 3];

/// A shape and look of glass, as `GlassLens`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Lens {
    /// The canvas the glass is drawn in, from the screen's corner: room around the glass for its
    /// shadow and its rim.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    /// Room in the canvas for the glass alone (each side and top, logical px), not for its
    /// shadow: a pull that enlarges the canvas does not enlarge its drop shadow.
    #[serde(default)]
    pub room: [f32; 2],
    /// Logical pixels per design unit (the shading is designed for a 120-unit-tall lens).
    pub unit: f32,
    /// The body's centre in the canvas, and its half size.
    pub cx: f32,
    pub cy: f32,
    pub hx: f32,
    pub hy: f32,
    pub radius: f32,
    /// Each corner's radius where they differ: top left, top right, bottom right, bottom left.
    pub corners: Option<[f32; 4]>,
    pub body_x: f32,
    /// A droplet leaving the body: centre x from the lens centre, radius, bridge softness.
    pub droplet: Option<[f32; 3]>,
    /// Up to four more, each melted into the shape before it: x, y, radius, softness.
    pub droplets: Vec<[f32; 4]>,
    /// A second rounded box melted into the body: centre from the body's, half size, radius,
    /// softness, optional neck/fade, and optional card material of its own.
    pub blob: Option<Blob>,
    /// Bevel width, design units.
    pub bevel: f32,
    pub band: Option<f32>,
    pub shadow: f32,
    pub shadow_softness: f32,
    pub shadow_offset: f32,
    pub shadow_flush: bool,
    /// 0 flat, 1 full glass lighting.
    pub strength: f32,
    pub color: Rgb,
    /// What the glass shows where nothing is behind it, and what it is lit against.
    pub surface: Rgb,
    pub edge_clear: f32,
    pub border: Option<Rgb>,
    pub border_alpha: f32,
    pub border_width: f32,
    pub outline: Option<(Rgb, f32, f32)>,
    pub refraction: Option<Refraction>,
    pub tune: Tune,
    /// Clear glass mirrors its surroundings along its rim: the height it is designed at.
    pub reflection: Option<f32>,
    /// Whether the pointer's light turns its rim light.
    pub cursor_light: bool,
    /// Which of the kit's glasses it is, for the colours it takes on a page.
    pub kind: Kind,
    /// The glass it melts into (COHESION), nearest first, as its shader takes each: nine vec4s
    /// and a pair. Filled by [`cohere`].
    #[serde(skip)]
    pub near: Vec<[f32; NEAR_VALUES]>,
    /// The flash of a press (GLOW) and the light of a press (LIGHT): centre from the lens centre,
    /// radius (logical px) and amount.
    pub glow: Option<[f32; 4]>,
    /// Light spilling past the glass's edge (`uGlowHalo`): `[mode, amount]` where `mode` is 1
    /// around the body or 2 around the blob.
    #[serde(default)]
    pub glow_halo: Option<[f32; 2]>,
    /// How much of `glow` reaches the melted blob (0–1, default 1).
    #[serde(default = "default_one")]
    pub glow_blob: f32,
    pub light: Option<[f32; 4]>,
    /// Drawn over the content of the surface it belongs to, bending it (the kit's Badge draws
    /// its words under its glass), rather than under it.
    #[serde(default)]
    pub over: bool,
    /// Index of another lens on the same surface whose probed tone (light/dark) this lens
    /// inherits instead of probing its own backdrop.
    #[serde(default)]
    pub tone_of: Option<usize>,
    /// True for a detached popup surface (GlassPopup's CARD + LINE): `on_page_eased` keeps its
    /// hairline border (black 8% on light, white 79% on dark) in sync with its tone.
    #[serde(default)]
    pub popup_surface: bool,
    /// True for a Tabs sliding lens: `on_page_eased` blends between neutral-700 (dark) and white
    /// (light) rather than black and white.
    #[serde(default)]
    pub tabs_lens: bool,
    /// True for a `Kind::Surface` lens whose tint colour is fixed (e.g. SlideToConfirm's frosted
    /// white thumb dissolving into `fill_bg`) rather than adapting to light/dark page tone.
    #[serde(default)]
    pub fixed_color: bool,
    /// Opacity multiplier (0..=1, default 1) set by [`Lens::with_opacity`] so `on_page_eased`
    /// preserves surface fade-in/fade-out on `border_alpha`.
    #[serde(default = "default_one")]
    pub surface_opacity: f32,
    /// How much of it shows (0..=1, default 1): all of it, light and shadow included, over what
    /// is behind. Glass that is fading melts into nothing (`cohere`).
    #[serde(default = "default_one")]
    pub fade: f32,
    /// How much of it is the frosted panel's one glass (`theme::Material`, 0 to 1): set by
    /// [`Lens::as_panel`]; `on_page_eased` paints it.
    #[serde(default)]
    pub panel: f32,
    /// How dark that panel is (`theme::panel_dark`).
    #[serde(default)]
    pub panel_dark: f32,
    /// Keeps a button's light on its edge whatever share of a panel it is (the open island's
    /// side islets), instead of the panel's quiet edge (`edge`).
    #[serde(default)]
    pub keeps_light: bool,
    /// Draws nothing: only reads the page under its body, so content straight on the page
    /// learns how light it is (agentwm-glass-v1 `lens_light`).
    #[serde(default)]
    pub probe_only: bool,
    /// The most a press may light its face, as relative luminance, so its text stays readable
    /// (`theme::lit_max`); 1 (the default) is no limit.
    #[serde(default = "default_one")]
    pub lit_max: f32,
}

fn default_one() -> f32 {
    1.0
}

/// A second rounded box melted into a lens's body (`GlassLens.blob`).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Blob {
    pub x: f32,
    pub y: f32,
    pub hx: f32,
    pub hy: f32,
    pub r: f32,
    pub k: f32,
    #[serde(default)]
    pub neck: Option<[f32; 2]>,
    #[serde(default)]
    pub fade: Option<[f32; 2]>,
    #[serde(default)]
    pub material: Option<BlobMaterial>,
}

/// The blob's own glass (`GlassLens.blob.material`), when it wears Card's glass while melted
/// into a clear control.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BlobMaterial {
    pub frost: f32,
    pub blur: f32,
    pub bend_curve: f32,
    pub bend_depth: f32,
    pub border_alpha: f32,
    pub border_width: f32,
    #[serde(default)]
    pub color: Option<Rgb>,
    /// Whether `color` is its own: the page's tone leaves it as it is.
    #[serde(default)]
    pub fixed_color: bool,
    #[serde(default)]
    pub saturation: Option<f32>,
    #[serde(default = "default_one")]
    pub border_shade: f32,
    /// How much of it is the frosted panel's glass, as [`Lens::panel`].
    #[serde(default)]
    pub panel: f32,
}

/// How many numbers the shader takes for one glass a lens melts into.
pub const NEAR_VALUES: usize = 38;
const NEAR_NAMES: [[&str; 9]; 4] = [
    [
        "uNear[0]",
        "uNearShape[0]",
        "uNearTint[0]",
        "uNearLine[0]",
        "uNearLook[0]",
        "uNearShade[0]",
        "uNearMirror[0]",
        "uNearGlow[0]",
        "uNearLight[0]",
    ],
    [
        "uNear[1]",
        "uNearShape[1]",
        "uNearTint[1]",
        "uNearLine[1]",
        "uNearLook[1]",
        "uNearShade[1]",
        "uNearMirror[1]",
        "uNearGlow[1]",
        "uNearLight[1]",
    ],
    [
        "uNear[2]",
        "uNearShape[2]",
        "uNearTint[2]",
        "uNearLine[2]",
        "uNearLook[2]",
        "uNearShade[2]",
        "uNearMirror[2]",
        "uNearGlow[2]",
        "uNearLight[2]",
    ],
    [
        "uNear[3]",
        "uNearShape[3]",
        "uNearTint[3]",
        "uNearLine[3]",
        "uNearLook[3]",
        "uNearShade[3]",
        "uNearMirror[3]",
        "uNearGlow[3]",
        "uNearLight[3]",
    ],
];
const NEAR_PAIR: [&str; 4] = [
    "uNearPair[0]",
    "uNearPair[1]",
    "uNearPair[2]",
    "uNearPair[3]",
];

/// Which of the kit's glasses a lens is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Button,
    Card,
    /// Glass painted in a colour of its own (the kit's `tinted` material): the page only
    /// tells it what it stands on.
    Tinted,
    /// A non-button glass surface (a badge, an open list/menu, a lens): never melts into
    /// neighbours via COHESION.
    Surface,
}

/// How the glass bends and frosts what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Refraction {
    pub refract: f32,
    pub magnify: f32,
    pub dispersion: f32,
    pub blur_center: f32,
    pub blur_edge: f32,
    /// How much the tint covers what is behind, 0 to 1.
    pub frost: f32,
    /// Frost in logical pixels.
    pub blur: f32,
    pub blur_mix: f32,
    /// Radial bend, as a share of the screen.
    pub radial: f32,
}

/// Fine-tuning of the light and the bend (`tune`); each 1 (or the default) when left out.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tune {
    pub rim: f32,
    pub caustic: f32,
    pub inner: f32,
    pub reflection: f32,
    pub rim_width: f32,
    pub fresnel: f32,
    pub mirror: f32,
    pub bend_curve: f32,
    pub bend_depth: f32,
    pub saturation: f32,
    pub frost_edge: f32,
}

impl Default for Tune {
    fn default() -> Tune {
        Tune {
            rim: 1.0,
            caustic: 1.0,
            inner: 1.0,
            reflection: 1.0,
            rim_width: 1.0,
            fresnel: 1.0,
            mirror: 1.0,
            bend_curve: 1.6,
            bend_depth: 1.0,
            saturation: 1.0,
            frost_edge: 1.0,
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn luminance(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// `cohesionSoftness`: how soft the bridge to glass a button melts into is.
pub fn cohesion_softness(height: f32) -> f32 {
    (1.2 * height).clamp(2.0, 6.0)
}

impl Lens {
    /// A clear glass button at rest (`GlassLayer` with `material="clear"`), `w` by `h` at
    /// (`x`, `y`) with corners of `corner` (None: a pill), over a page of colour `surface`.
    pub fn button(x: f32, y: f32, w: f32, h: f32, corner: Option<f32>, surface: Rgb) -> Lens {
        let (pc, tint) = (0.0, 0.6);
        let unit = h / DESIGN_HEIGHT;
        let hy = h / 2.0;
        let bevel = lerp(DESIGN_HEIGHT * 0.42, 62.0, pc);
        let radius = corner.unwrap_or(999.0);
        let melt = (cohesion_softness(h) / 4.0).ceil() + 3.0;
        let softly = 34.0 * 1.5;
        let below = (22.0 * 1.6 + softly) / DESIGN_HEIGHT;
        let pad_x = (8.0f32).max(melt);
        let above = (10.0f32).max(melt);
        let pad_bottom = (h * (below + 0.08).max(0.8) + 4.0).round().max(0.0);
        let color = if luminance(surface) > 0.5 {
            [1.0; 3]
        } else {
            [0.0; 3]
        };
        Lens {
            left: x - pad_x,
            top: y - above,
            width: w + 2.0 * pad_x,
            height: h + above + pad_bottom,
            room: [0.0, 0.0],
            unit,
            cx: pad_x + w / 2.0,
            cy: above + h / 2.0,
            hx: w / 2.0,
            hy,
            radius,
            corners: None,
            body_x: 0.0,
            droplet: None,
            droplets: Vec::new(),
            blob: None,
            bevel: match corner {
                None => bevel,
                Some(_) => bevel.min(radius / unit * 1.2),
            },
            band: corner.map(|_| bevel * 0.35),
            shadow: 0.12 * lerp(0.55, 1.0, pc),
            shadow_softness: 34.0 * lerp(0.6, 1.0, pc),
            shadow_offset: 22.0 * lerp(0.5, 1.0, pc),
            shadow_flush: false,
            strength: 1.0,
            color,
            surface,
            edge_clear: 0.2,
            border: None,
            border_alpha: 1.0,
            border_width: 1.0,
            outline: None,
            refraction: Some(Refraction {
                refract: lerp(44.0, 37.0, pc),
                magnify: 0.0,
                dispersion: 0.12,
                blur_center: 0.35,
                blur_edge: 2.2,
                frost: tint,
                blur: 0.0,
                blur_mix: 1.0,
                radial: 0.0,
            }),
            tune: Tune::default(),
            reflection: Some(h),
            cursor_light: true,
            kind: Kind::Button,
            near: Vec::new(),
            glow: None,
            glow_halo: None,
            glow_blob: 1.0,
            light: None,
            over: false,
            tone_of: None,
            popup_surface: false,
            tabs_lens: false,
            fixed_color: false,
            surface_opacity: 1.0,
            fade: 1.0,
            panel: 0.0,
            panel_dark: 0.0,
            keeps_light: false,
            probe_only: false,
            lit_max: 1.0,
        }
    }

    /// Reads the page under `[x, y, w, h]` and draws nothing there (`probe_only`).
    pub fn probe(x: f32, y: f32, w: f32, h: f32, surface: Rgb) -> Lens {
        let mut lens = Lens::card(x, y, w, h, 0.0, surface);
        lens.probe_only = true;
        lens
    }

    /// A clear glass card (`GlassCard`): frosted, bent radially at its rim, no light of its own.
    pub fn card(x: f32, y: f32, w: f32, h: f32, corner: f32, surface: Rgb) -> Lens {
        let mut lens = Lens::button(x, y, w, h, Some(corner), surface);
        lens.kind = Kind::Card;
        let (pad_x, above) = (8.0, 10.0);
        lens.left = x - pad_x;
        lens.top = y - above;
        lens.width = w + 2.0 * pad_x;
        lens.height = h + 2.0 * above;
        lens.cx = pad_x + w / 2.0;
        lens.cy = above + h / 2.0;
        lens.strength = 1e-4;
        lens.shadow = 0.0;
        lens.cursor_light = false;
        lens.tune = Tune {
            saturation: 1.5,
            bend_depth: 0.7,
            bend_curve: 12.0,
            ..Tune::default()
        };
        lens.band = Some(lens.bevel.max(DESIGN_HEIGHT * 0.42) * 0.35 * 0.7);
        lens.refraction = Some(Refraction {
            refract: 44.0,
            magnify: 0.0,
            dispersion: 0.0,
            blur_center: 0.35,
            blur_edge: 2.2,
            frost: 0.85,
            blur: 3.0,
            blur_mix: 1.0,
            radial: 0.065,
        });
        lens.on_page(surface);
        lens
    }

    /// A frosted glass surface pane (`CARD` + `LINE` in `glass-popup.tsx`, `glass-dialog.tsx`,
    /// `glass-accordion.tsx`, and `glass-toast.tsx`): detached surface glass with `bendMode: 'radial'`,
    /// hairline border, and no button specular light (`light: 0`).
    pub fn surface_pane(x: f32, y: f32, w: f32, h: f32, corner: f32, surface: Rgb) -> Lens {
        let mut lens = Lens::button(x, y, w, h, Some(corner), surface);
        let pad = 12.0;
        let unit = h.max(24.0) / DESIGN_HEIGHT;
        lens.kind = Kind::Surface;
        lens.popup_surface = true;
        lens.left = x - pad;
        lens.top = y - pad;
        lens.width = w + 2.0 * pad;
        lens.height = h + 2.0 * pad;
        lens.cx = pad + w / 2.0;
        lens.cy = pad + h / 2.0;
        lens.hx = w / 2.0;
        lens.hy = h / 2.0;
        lens.radius = corner;
        lens.unit = unit;
        lens.bevel = (DESIGN_HEIGHT * 0.42).min(corner / unit * 1.2);
        lens.band = Some(lens.bevel.max(DESIGN_HEIGHT * 0.42) * 0.35 * 0.7);
        lens.strength = 1e-4;
        lens.shadow = 0.0;
        lens.cursor_light = false;
        lens.reflection = None;
        lens.tune = Tune {
            bend_curve: 12.0,
            bend_depth: 0.7,
            saturation: 1.5,
            frost_edge: 1.15,
            ..Tune::default()
        };
        lens.refraction = Some(Refraction {
            refract: 44.0,
            magnify: 0.0,
            dispersion: 0.0,
            blur_center: 0.35,
            blur_edge: 2.2,
            frost: 0.6,
            blur: 10.25,
            blur_mix: 0.89,
            radial: 0.065,
        });
        lens.as_panel(1.0)
    }

    /// A surface pane of clear glass: the same shape, rim bend and hairline as `surface_pane`,
    /// with no frost and no blur, so it only bends and shows what is behind it.
    pub fn clear_pane(x: f32, y: f32, w: f32, h: f32, corner: f32, surface: Rgb) -> Lens {
        let mut lens = Lens::surface_pane(x, y, w, h, corner, surface);
        if let Some(r) = lens.refraction.as_mut() {
            r.frost = 0.0;
            r.blur = 0.0;
        }
        lens.panel = 0.0;
        lens.on_page(surface);
        lens
    }

    /// Turns it, `share` of the way, into the frosted panel's one glass (docs/TASARIM.md §5): its
    /// paint, blur and saturation, and the lightness step that keeps its text readable.
    pub fn as_panel(mut self, share: f32) -> Lens {
        let share = share.clamp(0.0, 1.0);
        if share <= 0.0 {
            return self;
        }
        let m = Material::of(if luminance(self.surface) > 0.5 {
            Appearance::Light
        } else {
            Appearance::Dark
        });
        let mix = |a: f32, b: f32| a + (b - a) * share;
        self.panel = share;
        self.tune.saturation = mix(self.tune.saturation, m.saturation);
        if let Some(r) = self.refraction.as_mut() {
            r.frost = mix(r.frost, m.fill_alpha);
            r.blur = mix(r.blur, PANEL_BLUR);
            r.blur_mix = mix(r.blur_mix, 1.0);
        }
        self.on_page(self.surface);
        self
    }

    /// Turns its shadow, `share` of the way, into a panel's wide one (`edge`), with the room its
    /// canvas needs for it. For glass without a blob or droplets yet.
    pub fn with_panel_shadow(mut self, share: f32) -> Lens {
        use super::edge::{WIDE_DOWN, WIDE_SOFT};
        let share = share.clamp(0.0, 1.0);
        if share <= 0.0 {
            return self;
        }
        let mix = |a: f32, b: f32| a + (b - a) * share;
        self.shadow_softness = mix(self.shadow_softness, WIDE_SOFT / self.unit);
        self.shadow_offset = mix(self.shadow_offset, WIDE_DOWN / self.unit);
        // (The shader fades it out over the canvas's last 14 px.)
        let (side, down) = (1.5 * WIDE_SOFT + 14.0, 1.6 * WIDE_DOWN);
        let [left, above] = [self.cx - self.hx, self.cy - self.hy];
        let right = self.width - self.cx - self.hx;
        let below = self.height - self.cy - self.hy;
        let more = [mix(left, side) - left, mix(above, side) - above];
        self.left -= more[0];
        self.top -= more[1];
        self.cx += more[0];
        self.cy += more[1];
        self.width += more[0] + mix(right, side) - right;
        self.height += more[1] + mix(below, side + down) - below;
        self
    }

    /// Leaves its edge a button's, whatever share of a panel it is.
    pub fn keeping_its_light(mut self) -> Lens {
        self.keeps_light = true;
        self
    }

    /// How much of its edge is the panel's quiet one (`edge`): the body's, and its blob's.
    pub fn quiet_edge(&self) -> [f32; 2] {
        if self.keeps_light || self.probe_only {
            return [0.0; 2];
        }
        let blob = self.blob.and_then(|b| b.material).map(|m| m.panel);
        [self.panel, blob.unwrap_or(self.panel)].map(|p| clamp01(p * self.surface_opacity))
    }

    /// How far `p`, from the lens's centre, is outside the outline of its panel (inside it, less
    /// than 0): of its body and its blob, or of a blob alone where only that is a panel.
    pub fn edge_distance(&self, p: [f32; 2]) -> f32 {
        let boxed = |x: f32, y: f32, hx: f32, hy: f32, r: f32| {
            let r = r.min(hx).min(hy).max(0.0);
            let (qx, qy) = (x.abs() - hx + r, y.abs() - hy + r);
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
        };
        let (x, y) = (p[0] - self.body_x, p[1]);
        let corner =
            self.corners
                .map_or(self.radius, |[tl, tr, br, bl]| match (x < 0.0, y < 0.0) {
                    (true, true) => tl,
                    (false, true) => tr,
                    (false, false) => br,
                    (true, false) => bl,
                });
        let body = boxed(x, y, self.hx, self.hy, corner);
        let Some(b) = self.blob else {
            return body;
        };
        let blob = boxed(p[0] - b.x, p[1] - b.y, b.hx, b.hy, b.r);
        if self.quiet_edge()[0] <= 0.0 {
            blob
        } else {
            body.min(blob)
        }
    }

    /// Fades a surface pane's frost, blur, rim bend, and hairline border by `opacity` (0..=1)
    /// so arriving and leaving surfaces (Dialog, Toast) dissolve smoothly into the page.
    pub fn with_opacity(mut self, opacity: f32) -> Lens {
        let a = opacity.clamp(0.0, 1.0);
        self.surface_opacity *= a;
        if a >= 0.999 {
            return self;
        }
        self.border_alpha *= a;
        self.strength *= a;
        self.shadow *= a;
        self.tune.saturation = 1.0 + (self.tune.saturation - 1.0) * a;
        if let Some(r) = self.refraction.as_mut() {
            r.frost *= a;
            r.blur *= a;
            r.radial *= a;
            r.refract *= a;
        }
        if let Some(l) = self.light.as_mut() {
            l[3] *= a;
        }
        self
    }

    /// Takes the colours the kit gives it on a page of colour `surface`: white glass on a light
    /// page, and on a dark one black (a button) or dark grey with a line inside its rim (a card).
    pub fn on_page(&mut self, surface: Rgb) {
        let light = if luminance(surface) > 0.5 { 1.0 } else { 0.0 };
        self.on_page_eased(surface, light);
    }

    /// As `on_page`, part of the way from the dark page's look (`light` 0) to the light page's
    /// (1), so the glass can fade from one to the other as what is behind it changes.
    pub fn on_page_eased(&mut self, surface: Rgb, light: f32) {
        let old_strength = light_strength_for(self.surface);
        let new_strength = light_strength_for(surface);
        if let Some(l) = self.light.as_mut()
            && old_strength > 1e-4
        {
            l[3] *= new_strength / old_strength;
        }
        self.surface = surface;
        let t = light.clamp(0.0, 1.0);
        self.panel_dark = panel_dark(t);
        let fill = Material::eased(self.panel_dark).fill;
        let paint = |clear: f32, panel: f32| [clear + (fill - clear) * panel; 3];
        let mix = |a: f32, b: f32| a + (b - a) * t;
        match self.kind {
            Kind::Button => self.color = paint(t, self.panel),
            Kind::Surface => {
                if !self.fixed_color {
                    self.color = if self.tabs_lens {
                        [mix(64.0 / 255.0, 1.0); 3]
                    } else {
                        paint(t, self.panel)
                    };
                }
                if self.popup_surface {
                    self.border = Some([1.0 - t; 3]);
                    self.border_alpha = mix(0.79, 0.08) * self.surface_opacity;
                    self.border_width = 0.3;
                }
            }
            Kind::Tinted => {}
            Kind::Card => {
                self.color = [mix(40.0 / 255.0, 1.0); 3];
                if let Some(r) = self.refraction.as_mut() {
                    r.frost = mix(0.62, 0.85);
                }
                if t >= 1.0 {
                    self.border = None;
                    self.outline = None;
                } else {
                    self.border = Some([1.0; 3]);
                    self.border_alpha = 0.45 * (1.0 - t);
                    self.border_width = 0.95;
                    self.outline = Some(([0.0; 3], 0.17 * (1.0 - t), 0.1));
                }
            }
        }
        if let Some(mat) = self.blob.as_mut().and_then(|b| b.material.as_mut())
            && self.kind != Kind::Tinted
            && !self.fixed_color
            && !mat.fixed_color
        {
            mat.color = Some(paint(t, mat.panel));
            mat.border_shade = 1.0 - t;
            mat.border_alpha = mix(0.79, 0.08);
        }
    }
}

/// A uniform's value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    F1(f32),
    F2([f32; 2]),
    F3([f32; 3]),
    F4([f32; 4]),
}

/// What the frame around a lens is: the screen's scale, its logical size (for the radial bend),
/// and where the pointer's light comes from (its angle, and how much it counts, 0 to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub scale: f32,
    pub screen: [f32; 2],
    pub aim: f32,
    pub aim_mix: f32,
    /// The picture of what surrounds the glass, from the canvas's corner (logical x, y, w, h);
    /// None: the canvas itself.
    pub around: Option<[f32; 4]>,
}

impl Frame {
    pub fn new(scale: f32, screen: [f32; 2]) -> Frame {
        Frame {
            scale,
            screen,
            aim: -std::f32::consts::FRAC_PI_2,
            aim_mix: 0.0,
            around: None,
        }
    }
}

impl Lens {
    /// How far past its canvas clear glass looks at what surrounds it, logical px; 0 when it
    /// mirrors nothing.
    pub fn mirror_reach(&self) -> f32 {
        let clear = self
            .refraction
            .map_or(0.0, |r| clamp01((1.0 - r.frost) / 0.4));
        let mirror =
            self.strength * self.tune.mirror.max(0.0) * clear * (1.0 - self.quiet_edge()[0]);
        match self.reflection {
            Some(h) if mirror > 1e-3 => {
                (h * mirror::REACH).clamp(mirror::REACH_MIN, mirror::REACH_MAX)
            }
            _ => 0.0,
        }
    }

    /// The canvas in device pixels, as the kit sizes it.
    pub fn device_size(&self, scale: f32) -> [f32; 2] {
        [
            (self.width * scale).round().max(2.0),
            (self.height * scale).round().max(2.0),
        ]
    }

    /// The uniforms `draw` sets for this lens. The picture of what is behind is taken at full
    /// size (no `BACK_SKIP`), and what surrounds the glass is that same picture.
    pub fn uniforms(&self, frame: &Frame) -> Vec<(&'static str, Value)> {
        use Value::*;
        let unit = self.unit;
        let dpr = frame.scale;
        let [dev_w, dev_h] = self.device_size(dpr);
        let r = self.refraction;
        let k = self.tune;
        let mut u: Vec<(&'static str, Value)> = Vec::with_capacity(96);

        let clear = r.map_or(0.0, |r| clamp01((1.0 - r.frost) / 0.4));
        let quiet = self.quiet_edge();
        let mirror = self.strength * k.mirror.max(0.0) * clear * (1.0 - quiet[0]);
        let reflected = self.reflection.filter(|_| mirror > 1e-3);
        match reflected {
            Some(height) => {
                let reach = (height * mirror::REACH).clamp(mirror::REACH_MIN, mirror::REACH_MAX);
                let [x, y, w, h] = frame.around.unwrap_or([0.0, 0.0, self.width, self.height]);
                u.push(("uAroundBox", F4([x / unit, y / unit, w / unit, h / unit])));
                u.push(("uAroundScale", F1(unit * dpr)));
                u.push(("uReach", F1(reach / unit)));
            }
            None => {
                u.push(("uAroundBox", F4([0.0, 0.0, 1.0, 1.0])));
                u.push(("uAroundScale", F1(1.0)));
                u.push(("uReach", F1(0.0)));
            }
        }
        u.push(("uTextured", F1(if r.is_some() { 1.0 } else { 0.0 })));
        u.push(("uRefract", F1(r.map_or(0.0, |r| r.refract))));
        u.push(("uMag", F1(r.map_or(0.0, |r| r.magnify))));
        u.push(("uDisp", F1(r.map_or(0.0, |r| r.dispersion))));
        u.push(("uBlurCenter", F1(r.map_or(0.0, |r| r.blur_center))));
        u.push(("uBlurEdge", F1(r.map_or(0.0, |r| r.blur_edge))));
        u.push(("uBlurShift", F1(((unit * dpr) / 2.27).max(1e-3).log2())));
        u.push(("uFrost", F1(r.map_or(0.0, |r| r.frost))));
        u.push(("uBackSkip", F1(0.0)));
        u.push(("uFrostBlur", F1(r.map_or(0.0, |r| r.blur.max(0.0)) / unit)));
        u.push(("uFrostMix", F1(r.map_or(1.0, |r| clamp01(r.blur_mix)))));
        let radial = r.map_or(0.0, |r| r.radial.max(0.0));
        u.push((
            "uRadial",
            F2([
                radial * frame.screen[0] / unit,
                radial * frame.screen[1] / unit,
            ]),
        ));
        u.push(("uBezel", F4([0.0, 0.0, 1.0, 0.0])));
        u.push(("uBezelShine", F1(0.0)));
        u.push(("uCssPx", F1(1.0 / unit)));
        u.push(("uSize", F2([dev_w, dev_h])));
        u.push((
            "uRoom",
            F2([self.room[0].max(0.0) * dpr, self.room[1].max(0.0) * dpr]),
        ));
        u.push(("uUnit", F1(unit * dpr)));
        u.push(("uDevicePx", F1(1.0 / (unit * dpr))));
        u.push(("uCenter", F2([self.cx / unit, self.cy / unit])));
        u.push((
            "uHalf",
            F2([(self.hx / unit).max(0.5), (self.hy / unit).max(0.5)]),
        ));
        let radius = self.radius.min(self.hx - 0.5).min(self.hy - 0.5).max(0.0) / unit;
        u.push(("uRadius", F1(radius)));
        let band = if r.is_some() {
            self.band.unwrap_or(0.0)
        } else {
            0.0
        };
        u.push(("uBand", F1(band)));
        let most = ((self.hx.min(self.hy) - 0.5) / unit).max(0.0);
        let field = |corner: f32| corner.max(band).min(most);
        u.push(("uFieldRadius", F1(field(radius))));
        let corners = self.corners.map_or([radius; 4], |c| {
            c.map(|c| c.min(self.hx - 0.5).min(self.hy - 0.5).max(0.0) / unit)
        });
        u.push(("uCorners", F4(corners)));
        u.push(("uFieldCorners", F4(corners.map(field))));
        u.push(("uBodyX", F1(self.body_x / unit)));
        let [dx, dr, dk] = self.droplet.unwrap_or([0.0; 3]);
        u.push(("uDrop", F3([dx / unit, dr / unit, dk / unit])));
        let drops = self.droplets.len().min(4);
        u.push(("uDropCount", F1(drops as f32)));
        for (i, d) in self.droplets.iter().take(4).enumerate() {
            const NAMES: [&str; 4] = ["uDrops[0]", "uDrops[1]", "uDrops[2]", "uDrops[3]"];
            u.push((NAMES[i], F4(d.map(|v| v / unit))));
        }
        match self.blob {
            Some(b) => {
                u.push((
                    "uBlob",
                    F4([b.x / unit, b.y / unit, b.hx / unit, b.hy / unit]),
                ));
                u.push(("uBlobShape", F2([b.r / unit, b.k / unit])));
                let [nx, nw] = b.neck.unwrap_or([0.0, 0.0]);
                u.push(("uBlobNeck", F2([nx / unit, nw / unit])));
                let [fa, fr] = b.fade.unwrap_or([0.0, 0.5]);
                u.push(("uBlobFade", F2([fa, fr])));
                if let Some(m) = b.material {
                    u.push((
                        "uBlobMat",
                        F4([
                            clamp01(m.frost),
                            m.blur.max(0.0) / unit,
                            m.bend_curve.max(0.05),
                            0.35 * m.bend_depth.max(0.05),
                        ]),
                    ));
                    u.push((
                        "uBlobLine",
                        F4([
                            m.border_width.max(0.0) / unit,
                            clamp01(m.border_alpha),
                            1.0,
                            clamp01(m.border_shade),
                        ]),
                    ));
                    let look = m.color.unwrap_or(self.color);
                    u.push((
                        "uBlobLook",
                        F4([
                            look[0],
                            look[1],
                            look[2],
                            m.saturation.unwrap_or(k.saturation).max(0.0),
                        ]),
                    ));
                } else {
                    u.push(("uBlobMat", F4([0.0, 0.0, 1.6, 0.35])));
                    u.push(("uBlobLine", F4([0.0, 0.0, 0.0, 1.0])));
                    u.push((
                        "uBlobLook",
                        F4([
                            self.color[0],
                            self.color[1],
                            self.color[2],
                            k.saturation.max(0.0),
                        ]),
                    ));
                }
            }
            None => {
                u.push(("uBlob", F4([0.0; 4])));
                u.push(("uBlobShape", F2([0.0, 0.0])));
                u.push(("uBlobNeck", F2([0.0, 0.0])));
                u.push(("uBlobFade", F2([0.0, 0.5])));
                u.push(("uBlobMat", F4([0.0, 0.0, 1.6, 0.35])));
                u.push(("uBlobLine", F4([0.0, 0.0, 0.0, 1.0])));
                u.push((
                    "uBlobLook",
                    F4([
                        self.color[0],
                        self.color[1],
                        self.color[2],
                        k.saturation.max(0.0),
                    ]),
                ));
            }
        }
        u.push(("uBevel", F1(self.bevel.max(2.0))));
        let s = self.strength;
        u.push(("uRim", F1(0.55 * s * k.rim)));
        u.push(("uCaustic", F1(0.08 * s * k.caustic)));
        u.push(("uInner", F1(0.1 * s * k.inner)));
        u.push(("uTopRefl", F1(0.3 * s * k.reflection)));
        u.push(("uTopBase", F1(0.02 * s * k.reflection)));
        u.push(("uRimWidth", F1(k.rim_width.max(0.05))));
        u.push(("uFresnel", F1(0.02 * k.fresnel)));
        let reached = self.reflection.map_or(0.0, |h| {
            (h * mirror::REACH).clamp(mirror::REACH_MIN, mirror::REACH_MAX)
        });
        let deep_of = if reached > 0.0 {
            reached
        } else {
            f32::INFINITY
        };
        let deep = mirror::DEPTH.max(0.01) * self.hx.min(self.hy).min(deep_of).max(1.0) / unit;
        u.push((
            "uMirror",
            F4([
                clamp01(mirror::LINE) * mirror,
                mirror::BAND * mirror,
                deep,
                clamp01(mirror::DIM),
            ]),
        ));
        u.push(("uSoft", F1(mirror::SOFT.max(0.0) * reached / unit)));
        let shares = (mirror::NEAR + mirror::MID + mirror::FAR).max(1e-3);
        u.push((
            "uSeen",
            F4([
                mirror::NEAR / shares,
                mirror::MID / shares,
                mirror::FAR / shares,
                mirror::GAIN.max(0.0),
            ]),
        ));
        u.push((
            "uBounce",
            F2([mirror::BOUNCE.max(0.0), clamp01(mirror::TINT) * clear]),
        ));
        u.push(("uFall", F1(mirror::FALL.max(0.05))));
        u.push((
            "uUnder",
            F2([
                mirror::UNDER.max(0.0),
                mirror::UNDER_FULL.max(mirror::UNDER + 1e-3),
            ]),
        ));
        u.push(("uBendCurve", F1(k.bend_curve.max(0.05))));
        u.push(("uEdgeBand", F1(0.35 * k.bend_depth.max(0.05))));
        u.push(("uSaturation", F1(k.saturation.max(0.0))));
        u.push(("uFrostEdge", F1(k.frost_edge.max(0.05))));
        u.push(("uShadow", F1(self.shadow * s)));
        u.push(("uShadowSoft", F1(self.shadow_softness)));
        u.push(("uShadowOffset", F1(self.shadow_offset)));
        u.push((
            "uShadowFlush",
            F1(if self.shadow_flush { 1.0 } else { 0.0 }),
        ));
        u.push(("uSurface", F3(self.surface)));
        u.push(("uColor", F3(self.color)));
        u.push(("uEdgeClear", F1(self.edge_clear)));
        u.push((
            "uPanel",
            F3([
                self.panel * self.surface_opacity,
                self.blob
                    .and_then(|b| b.material)
                    .map_or(self.panel * self.surface_opacity, |m| m.panel),
                self.panel_dark,
            ]),
        ));
        u.push(("uEdge", F2(quiet)));
        u.push(("uBorder", F3(self.border.unwrap_or(self.color))));
        let outlined = self
            .outline
            .filter(|(_, alpha, _)| *alpha > 0.0)
            .map_or(0.0, |(_, _, width)| width.max(0.0));
        let border_width = if self.border.is_some() {
            (self.border_width.max(0.0) + outlined) / unit
        } else {
            0.0
        };
        u.push(("uBorderWidth", F1(border_width)));
        let (outline_colour, outline_alpha) =
            self.outline.map_or((self.color, 0.0), |(c, a, _)| {
                (c, if outlined > 0.0 { clamp01(a) } else { 0.0 })
            });
        u.push((
            "uOutline",
            F4([
                outline_colour[0],
                outline_colour[1],
                outline_colour[2],
                outline_alpha,
            ]),
        ));
        u.push(("uOutlineWidth", F1(outlined / unit)));
        u.push(("uBorderAlpha", F1(clamp01(self.border_alpha))));
        // (The quiet edge has no light that turns.)
        let mix = if self.cursor_light && quiet[0] < 1.0 {
            frame.aim_mix
        } else {
            0.0
        };
        let aim = if mix > 0.0 {
            frame.aim
        } else {
            -std::f32::consts::FRAC_PI_2
        };
        u.push(("uLightDir", F2([aim.cos(), aim.sin()])));
        u.push(("uLightMix", F1(mix)));
        let glow = self.glow.unwrap_or([0.0, 0.0, 0.0, 0.0]);
        u.push((
            "uGlow",
            F4([
                glow[0] / unit,
                glow[1] / unit,
                glow[2] / unit,
                glow[3].max(0.0),
            ]),
        ));
        let halo = match self.glow_halo {
            Some([mode, amount]) if amount > 0.0 => {
                let m = if mode >= 1.5 && self.blob.is_some() {
                    2.0
                } else {
                    1.0
                };
                [m, clamp01(amount)]
            }
            _ => [0.0, 0.0],
        };
        u.push(("uGlowHalo", F2(halo)));
        u.push(("uGlowBlob", F1(clamp01(self.glow_blob))));
        u.push(("uLitMax", F1(self.lit_max)));
        match self.light {
            Some([x, y, radius, amount]) => {
                u.push(("uLight", F4([x / unit, y / unit, radius / unit, amount])));
            }
            None => u.push(("uLight", F4([0.0, 0.0, 1.0, 0.0]))),
        }
        let count = self.near.len().min(4);
        u.push(("uNearCount", F1(count as f32)));
        if count > 0 {
            u.push(("uNearFade", F1(1.0)));
        }
        for (i, values) in self.near.iter().take(4).enumerate() {
            for (j, name) in NEAR_NAMES[i].iter().enumerate() {
                let at = j * 4;
                u.push((
                    name,
                    F4([values[at], values[at + 1], values[at + 2], values[at + 3]]),
                ));
            }
            u.push((NEAR_PAIR[i], F2([values[36], values[37]])));
        }
        u.push(("uFrostPass", F4([0.0; 4])));
        u
    }

    /// The light of a press at (`x`, `y`) from the lens centre, `amount` of it (0 to 1), as
    /// `shineOf` works it out.
    pub fn press_light(&self, x: f32, y: f32, amount: f32) -> [f32; 4] {
        let side = self.hx.max(self.hy);
        let span = (light::SIZE * 2.0 * side).clamp(light::SIZE_MIN, light::SIZE_MAX);
        [x, y, span, amount * light_strength_for(self.surface)]
    }
}

fn light_strength_for(surface: Rgb) -> f32 {
    let page = luminance(surface);
    let t = ((page - 0.25) / (0.6 - 0.25)).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    lerp(light::STRENGTH_DARK, light::STRENGTH, smooth)
}

/// How much a lens mirrors of its surroundings (`mirrorOf`).
fn mirror_of(m: &Lens) -> f32 {
    m.refraction.map_or(0.0, |r| {
        m.strength * m.tune.mirror.max(0.0) * clamp01((1.0 - r.frost) / 0.4)
    })
}

/// How deep the mirrored band goes, how far the rim looks and how soft the picture is
/// (`mirrorShapeOf`), logical px.
fn mirror_shape_of(m: &Lens) -> [f32; 3] {
    let reached = m.reflection.map_or(0.0, |h| {
        (h * mirror::REACH).clamp(mirror::REACH_MIN, mirror::REACH_MAX)
    });
    let limit = if reached > 0.0 {
        reached
    } else {
        f32::INFINITY
    };
    let deep = mirror::DEPTH.max(0.01) * m.hx.min(m.hy).min(limit).max(1.0);
    let reach = if mirror_of(m) > 0.0 && m.reflection.is_some() {
        reached
    } else {
        0.0
    };
    [deep, reach, mirror::SOFT.max(0.0) * reached]
}

/// Buttons near each other melt into one body (`cohere`, COHESION): each button takes the ones
/// within reach, nearest first, four at most, a later one drawn over an earlier one. Surfaces
/// (cards, badges, open lists/menus) never melt, and a button never melts into glass it sits
/// inside. `aims` is each lens's pointer light angle.
pub fn cohere(lenses: &mut [Lens], aims: &[f32]) {
    struct Melt {
        index: usize,
        sx: f32,
        sy: f32,
        x: f32,
        y: f32,
        hx: f32,
        hy: f32,
        r: f32,
        fr: f32,
        rest: f32,
        du: f32,
    }
    let pool: Vec<Melt> = lenses
        .iter()
        .enumerate()
        .filter(|(_, m)| m.fade >= 0.999 && matches!(m.kind, Kind::Button | Kind::Tinted))
        .map(|(index, m)| {
            let radius = m.radius.min(m.hx - 0.5).min(m.hy - 0.5).max(0.0);
            let band = if m.refraction.is_some() {
                m.band.unwrap_or(0.0) * m.unit
            } else {
                0.0
            };
            let (sx, sy) = (m.left + m.cx, m.top + m.cy);
            Melt {
                index,
                sx,
                sy,
                x: sx + m.body_x,
                y: sy,
                hx: m.hx.max(0.5 * m.unit),
                hy: m.hy.max(0.5 * m.unit),
                r: radius,
                fr: radius.max(band).min((m.hx.min(m.hy) - 0.5).max(0.0)),
                rest: DESIGN_HEIGHT * m.unit,
                du: m.unit,
            }
        })
        .collect();
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let contains = |outer: &Melt, inner: &Melt| {
        outer.x - outer.hx <= inner.x - inner.hx
            && outer.x + outer.hx >= inner.x + inner.hx
            && outer.y - outer.hy <= inner.y - inner.hy
            && outer.y + outer.hy >= inner.y + inner.hy
    };
    let mut found_all = Vec::with_capacity(pool.len());
    for (pa, a) in pool.iter().enumerate() {
        let mut found: Vec<(usize, f32, f32, f32)> = Vec::new();
        for (pb, b) in pool.iter().enumerate() {
            if pa == pb || contains(a, b) || contains(b, a) {
                continue;
            }
            let soft = cohesion_softness(a.rest.min(b.rest));
            let gap = ((b.x - a.x).abs() - a.hx - b.hx).max((b.y - a.y).abs() - a.hy - b.hy);
            let k = soft * (1.0 - smooth(0.5, 1.0, gap / soft));
            if k > 0.05 {
                let join = (1.0 - smooth(soft / 4.0, soft / 2.0, gap)) * 0.07;
                found.push((pb, gap, k, join));
            }
        }
        found.sort_by(|p, q| p.1.total_cmp(&q.1));
        found.truncate(4);
        found_all.push(found);
    }
    let mut values: Vec<Vec<[f32; NEAR_VALUES]>> = vec![Vec::new(); lenses.len()];
    for (pa, found) in found_all.iter().enumerate() {
        let a = &pool[pa];
        let to = 1.0 / a.du;
        let mine = mirror_of(&lenses[a.index]);
        values[a.index] = found
            .iter()
            .map(|&(pb, _, k, join)| {
                let b = &pool[pb];
                let m = &lenses[b.index];
                let r = m.refraction;
                let width = if m.border.is_some() {
                    m.border_width.max(0.0)
                } else {
                    0.0
                };
                let line = m.border.unwrap_or(m.color);
                let [deep, reach, soft] = mirror_shape_of(m);
                [
                    (b.x - a.sx) * to,
                    (b.y - a.sy) * to,
                    b.hx * to,
                    b.hy * to,
                    b.r * to,
                    b.fr * to,
                    (k * to).max(1e-3),
                    m.bevel.max(2.0) * b.du * to,
                    m.color[0],
                    m.color[1],
                    m.color[2],
                    r.map_or(0.0, |r| clamp01(r.frost)),
                    line[0],
                    line[1],
                    line[2],
                    if width > 0.0 {
                        clamp01(m.border_alpha)
                    } else {
                        0.0
                    },
                    r.map_or(0.0, |r| r.refract) * b.du * to,
                    if r.is_some() { 1.0 } else { 0.0 },
                    width * to,
                    aims.get(b.index)
                        .copied()
                        .unwrap_or(-std::f32::consts::FRAC_PI_2),
                    m.shadow * m.strength,
                    m.shadow_softness * b.du * to,
                    m.shadow_offset * b.du * to,
                    b.du * to,
                    deep * to,
                    reach * to,
                    soft * to,
                    if mine > 0.0 { mirror_of(m) / mine } else { 0.0 },
                    m.glow.map_or(0.0, |g| (b.sx + g[0] - a.sx) * to),
                    m.glow.map_or(0.0, |g| (b.sy + g[1] - a.sy) * to),
                    m.glow.map_or(1.0, |g| g[2] * to),
                    m.glow.map_or(0.0, |g| g[3].max(0.0)),
                    m.light.map_or(0.0, |g| (b.sx + g[0] - a.sx) * to),
                    m.light.map_or(0.0, |g| (b.sy + g[1] - a.sy) * to),
                    m.light.map_or(1.0, |g| g[2] * to),
                    m.light.map_or(0.0, |g| g[3]),
                    if b.index > a.index { 1.0 } else { 0.0 },
                    join,
                ]
            })
            .collect();
    }
    for (lens, near) in lenses.iter_mut().zip(values) {
        lens.near = near;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(u: &[(&str, Value)], name: &str, want: &[f32]) {
        let got: Vec<f32> = match get(u, name) {
            Value::F1(a) => vec![a],
            Value::F2(a) => a.to_vec(),
            Value::F3(a) => a.to_vec(),
            Value::F4(a) => a.to_vec(),
        };
        assert_eq!(got.len(), want.len(), "{name}");
        for (g, w) in got.iter().zip(want) {
            assert!(
                (g - w).abs() <= 1e-3 * w.abs().max(1.0),
                "{name}: {got:?} not {want:?}"
            );
        }
    }

    fn get(u: &[(&str, Value)], name: &str) -> Value {
        u.iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .1
    }

    #[test]
    fn a_button_is_shaded_for_its_height_as_the_kit_shades_it() {
        let lens = Lens::button(100.0, 50.0, 160.0, 40.0, None, [1.0; 3]);
        let u = lens.uniforms(&Frame::new(1.0, [1280.0, 720.0]));
        // 40 px tall: a third of a design unit per px.
        near(&u, "uUnit", &[40.0 / 120.0]);
        near(&u, "uBevel", &[50.4]);
        near(&u, "uHalf", &[240.0, 60.0]);
        // A pill: its radius is the half height, less half a pixel.
        near(&u, "uRadius", &[19.5 * 3.0]);
        assert_eq!(get(&u, "uRefract"), Value::F1(44.0));
        near(&u, "uShadow", &[0.066]);
        assert_eq!(
            get(&u, "uColor"),
            Value::F3([1.0; 3]),
            "white glass on a light page"
        );
        // Clear glass mirrors its surroundings in full while its tint covers 0.6 or less.
        near(&u, "uMirror", &[1.0, 0.7, 0.58 * 20.0 * 3.0, 0.65]);
        near(&u, "uReach", &[24.0 * 3.0]);
        // Room for the shadow below: 0.8 of its height and 4 px.
        assert_eq!((lens.top, lens.height), (40.0, 40.0 + 10.0 + 36.0));
        assert_eq!(lens.left, 92.0);
    }

    #[test]
    fn a_lens_goes_through_json_as_it_is_but_for_what_it_melts_into() {
        let mut lens = Lens::card(10.0, 20.0, 200.0, 120.0, 28.0, [0.1; 3]);
        lens.light = Some([1.0, 2.0, 40.0, 0.3]);
        let back: Lens = serde_json::from_str(&serde_json::to_string(&lens).unwrap()).unwrap();
        assert_eq!(back, lens);
        assert!(
            serde_json::to_string(&lens).unwrap().len() < 2000,
            "fits a Wayland message"
        );
    }

    #[test]
    fn buttons_melt_into_neighbours_within_a_few_pixels_and_not_further() {
        let at = |x: f32| Lens::button(x, 0.0, 100.0, 40.0, None, [1.0; 3]);
        let mut lenses = vec![at(0.0), at(103.0), at(400.0)];
        cohere(&mut lenses, &[]);
        assert_eq!(lenses[0].near.len(), 1, "3 px apart: one body");
        assert_eq!(lenses[1].near.len(), 1);
        assert!(lenses[2].near.is_empty(), "far off: on its own");
        let n = lenses[0].near[0];
        // Its neighbour's centre, 103 px to the right, in the first one's design units.
        assert!((n[0] - 103.0 / (40.0 / 120.0)).abs() < 1e-3);
        assert_eq!(
            (n[36], lenses[1].near[0][36]),
            (1.0, 0.0),
            "the later one lies over"
        );
        let u = lenses[0].uniforms(&Frame::new(1.0, [800.0, 600.0]));
        assert!(
            u.iter()
                .any(|(name, v)| *name == "uNearCount" && *v == Value::F1(1.0))
        );
        let mut apart = vec![at(0.0), at(107.0)];
        cohere(&mut apart, &[]);
        assert!(apart[0].near.is_empty(), "7 px apart: no bridge yet");
    }

    #[test]
    fn a_card_frosts_and_bends_radially_without_light_or_mirror() {
        let lens = Lens::card(0.0, 0.0, 300.0, 200.0, 28.0, [0.95; 3]);
        let u = lens.uniforms(&Frame::new(2.0, [1280.0, 720.0]));
        assert_eq!(get(&u, "uFrost"), Value::F1(0.85));
        assert_eq!(get(&u, "uSaturation"), Value::F1(1.5));
        assert_eq!(get(&u, "uBendCurve"), Value::F1(12.0));
        let Value::F4(m) = get(&u, "uMirror") else {
            unreachable!()
        };
        assert!(m[0] < 1e-3, "light 0 mirrors next to nothing");
        assert_eq!(get(&u, "uShadow"), Value::F1(0.0));
        let Value::F2(radial) = get(&u, "uRadial") else {
            unreachable!()
        };
        assert!((radial[0] - 0.065 * 1280.0 / (200.0 / 120.0)).abs() < 1e-3);
        let dark = Lens::card(0.0, 0.0, 300.0, 200.0, 28.0, [0.1; 3]);
        let u = dark.uniforms(&Frame::new(1.0, [1280.0, 720.0]));
        assert_eq!(get(&u, "uBorderAlpha"), Value::F1(0.45));
        assert_eq!(get(&u, "uFrost"), Value::F1(0.62));
    }

    #[test]
    fn surfaces_and_contained_buttons_never_melt_together() {
        let card = Lens::card(0.0, 0.0, 200.0, 120.0, 28.0, [1.0; 3]);
        let mut badge = Lens::button(202.0, 0.0, 64.0, 22.0, None, [1.0; 3]);
        badge.kind = Kind::Surface;
        let btn_a = Lens::button(202.0, 30.0, 100.0, 40.0, None, [1.0; 3]);
        let btn_inside = Lens::button(210.0, 35.0, 40.0, 20.0, None, [1.0; 3]);
        let mut lenses = vec![card, badge, btn_a, btn_inside];
        cohere(&mut lenses, &[]);
        for (i, l) in lenses.iter().enumerate() {
            assert!(l.near.is_empty(), "lens {i} should not melt: {:?}", l.near);
        }
    }

    #[test]
    fn room_uniform_scales_with_device_pixel_ratio() {
        let mut lens = Lens::button(0.0, 0.0, 100.0, 40.0, None, [1.0; 3]);
        lens.room = [5.0, 3.0];
        let u = lens.uniforms(&Frame::new(2.0, [1280.0, 720.0]));
        assert_eq!(get(&u, "uRoom"), Value::F2([10.0, 6.0]));
    }

    #[test]
    fn a_clear_pane_has_no_frost_or_blur_on_any_page() {
        for page in [[1.0; 3], [0.05; 3]] {
            let mut lens = Lens::clear_pane(0.0, 0.0, 300.0, 112.0, 26.0, page);
            lens.on_page_eased(page, 0.0);
            let r = lens.refraction.unwrap();
            assert_eq!((r.frost, r.blur), (0.0, 0.0));
            assert_eq!(
                get(&lens.uniforms(&Frame::new(1.0, [800.0, 600.0])), "uFrost"),
                Value::F1(0.0)
            );
            assert!(r.refract > 0.0, "it still bends");
        }
    }

    #[test]
    fn with_opacity_survives_compositor_on_page_eased() {
        let mut lens = Lens::surface_pane(0.0, 0.0, 360.0, 72.0, 22.0, [1.0; 3]).with_opacity(0.0);
        assert!(lens.border_alpha <= 1e-6);
        lens.on_page_eased([0.25; 3], 0.25);
        assert!(
            lens.border_alpha <= 1e-6,
            "on_page_eased must preserve surface_opacity=0 instead of resurrecting border_alpha={}",
            lens.border_alpha
        );
        let mut half = Lens::surface_pane(0.0, 0.0, 360.0, 72.0, 22.0, [1.0; 3]).with_opacity(0.5);
        let mut full = Lens::surface_pane(0.0, 0.0, 360.0, 72.0, 22.0, [1.0; 3]);
        half.on_page_eased([0.4; 3], 0.4);
        full.on_page_eased([0.4; 3], 0.4);
        assert!(
            (half.border_alpha - full.border_alpha * 0.5).abs() < 1e-4,
            "border_alpha should scale proportionally with surface_opacity"
        );
        let faded = Lens::button(0.0, 0.0, 100.0, 36.0, None, [1.0; 3]).with_opacity(0.0);
        assert!(faded.shadow <= 1e-6, "shadow should fade to 0");
        assert!(
            (faded.tune.saturation - 1.0).abs() < 1e-5,
            "saturation should interpolate to 1.0 at opacity 0"
        );
    }

    #[test]
    fn fixed_color_surface_preserves_tint_while_adapting_surface_and_light() {
        let mut lens = Lens::button(0.0, 0.0, 88.0, 88.0, None, [1.0; 3]);
        lens.kind = Kind::Surface;
        lens.fixed_color = true;
        lens.color = [0.2, 0.57, 1.0];
        lens.light = Some(lens.press_light(0.0, 0.0, 1.0));
        let light_before = lens.light.unwrap()[3];

        lens.on_page_eased([0.08; 3], 0.0);
        assert_eq!(lens.color, [0.2, 0.57, 1.0]);
        assert_eq!(lens.surface, [0.08; 3]);
        assert!(lens.light.unwrap()[3] < light_before);
    }
}
