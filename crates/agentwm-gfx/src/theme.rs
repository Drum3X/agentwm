//! agentwm's one theme: everything agentwm and its shell draw takes its light or dark look from
//! the appearance in `[theme]`, as macOS's system appearance. What is behind a glass may only
//! nudge it within `PAGE_NUDGE`; it never picks light or dark (docs/LIQUIDGLASS.md §9, L6 Tema).
//!
//! The light and dark values are the kit's own (bilalgursen/liquid-glass, its `glassTokens` and
//! CSS for both `data-glass-tone`s) and the one glass of §9 for the frosted
//! panels, which the owner chose.

use crate::tint::{Rgb, Tint};

/// Light or dark, for agentwm's own UI, the shell and what programs are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

impl Appearance {
    /// 1 for dark, 0 for light: the `dark` the painters take.
    pub fn dark(self) -> f32 {
        match self {
            Appearance::Dark => 1.0,
            Appearance::Light => 0.0,
        }
    }

    /// 1 for light, 0 for dark: the `light` the glass takes.
    pub fn light(self) -> f32 {
        1.0 - self.dark()
    }
}

/// How far what is behind may move glass from its appearance, on the 0 (dark) to 1 (light)
/// scale the glass and painters use. Below the middle by far, so the class never flips.
pub const PAGE_NUDGE: f32 = 0.12;

/// How light (0..=1) glass of `appearance` comes out over a page of lightness `page` (0..=1, or
/// none if not known): the appearance's end, nudged a little toward the page.
pub fn shade(appearance: Appearance, page: Option<f32>) -> f32 {
    let base = appearance.light();
    let Some(page) = page else {
        return base;
    };
    let page = page.clamp(0.0, 1.0);
    base + (page - base) * PAGE_NUDGE
}

/// Glass with less frost than this is too clear to carry the appearance's tone: what is drawn
/// on it reads against the page, so the page picks its ink. The kit's default clear glass (0.6),
/// cards and panels lie above it and keep the appearance.
pub const CLEAR_FROST: f32 = 0.4;

/// Where a page's luminance (0..=1) turns it from dark to light and back: apart, so a page
/// near the middle does not flicker between the two.
pub const PAGE_TURNS: [f32; 2] = [0.45, 0.55];

/// Whether a page of luminance `luma` counts as light, given what it counted as before (`was`,
/// none the first time): it changes only once past the far end of `PAGE_TURNS`.
pub fn page_is_light(luma: f32, was: Option<bool>) -> bool {
    match was {
        None => luma > 0.5,
        Some(true) => luma >= PAGE_TURNS[0],
        Some(false) => luma > PAGE_TURNS[1],
    }
}

/// The one place the page picks light or dark: how light (0..=1) what is drawn on glass of
/// `frost` (0 for no glass at all) should read against, over a page of eased lightness `page`.
/// Glass at or above `CLEAR_FROST` gives its appearance's `shade`; clearer glass, and content
/// straight on the page, gives the page's own lightness.
pub fn ink_light(appearance: Appearance, page: Option<f32>, frost: f32) -> f32 {
    match page {
        Some(page) if frost < CLEAR_FROST => page.clamp(0.0, 1.0),
        _ => shade(appearance, page),
    }
}

/// The most a press may light glass whose text reads against `ink` (as `ink_light` gives it), as
/// relative luminance: what leaves that text 4.5:1, and a little to spare. Dark ink needs no
/// limit (1): light only helps it.
pub fn lit_max(ink: f32) -> f32 {
    const SPARE: f32 = 1.05;
    let ink = ink.clamp(0.0, 1.0);
    let (light, dark) = (Tokens::LIGHT.text, Tokens::DARK.text);
    let text = [0, 1, 2].map(|i| dark[i] + (light[i] - dark[i]) * ink);
    // Contrast with black is (L + 0.05) / 0.05.
    let against_black = crate::design::contrast(text, [0.0; 3]);
    let most = (0.05 * against_black / (4.5 * SPARE) - 0.05).max(0.0);
    let t = ((ink - PAGE_NUDGE) / (0.5 - PAGE_NUDGE)).clamp(0.0, 1.0);
    most + (1.0 - most) * t * t * (3.0 - 2.0 * t)
}

/// The colour of the page glass of `appearance` is made for over what it saw (`seen`): the
/// kit's page for that appearance, moved toward what is behind by `PAGE_NUDGE`.
pub fn surface(appearance: Appearance, seen: Option<Rgb>) -> Rgb {
    let base = Tokens::of(appearance).page;
    match seen {
        None => base,
        Some(s) => [0, 1, 2].map(|i| base[i] + (s[i].clamp(0.0, 1.0) - base[i]) * PAGE_NUDGE),
    }
}

/// The one glass of every frosted panel (docs/TASARIM.md §5): what is behind, blurred by
/// `PANEL_BLUR`, under a grey `fill` at `fill_alpha`, its lightness then held where the text can
/// be read (`calm`). Close to macOS Tahoe's light File menu; decided by the owner, 2026-12-24.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    pub saturation: f32,
    pub fill: f32,
    pub fill_alpha: f32,
}

/// A panel's blur, logical px.
pub const PANEL_BLUR: f32 = 5.0;
/// The lightest dark panels get and the darkest light ones do, as luma, over any page.
pub const CALM_DARK_MOST: f32 = 0.32;
pub const CALM_LIGHT_LEAST: f32 = 0.77;
/// How far before its bound the lightness starts to be squeezed.
pub const CALM_EASE: f32 = 0.03;

/// The panel's lightness step, `dark` of the way from light (0) to dark (1): `glass` past the
/// bound its text can bear is scaled toward black (dark) or white (light), so its hue stays;
/// smoothly, and never past the bound. The shader's `calm` is the same.
pub fn calm(glass: Rgb, dark: f32) -> Rgb {
    let squeeze = |far: Rgb, most: f32| {
        let knee = most - CALM_EASE;
        let l = crate::tint::luma(far);
        if l <= knee {
            return far;
        }
        let k = (knee + CALM_EASE * (1.0 - (-(l - knee) / CALM_EASE).exp())) / l;
        far.map(|c| c * k)
    };
    let night = squeeze(glass, CALM_DARK_MOST);
    let day = squeeze(glass.map(|c| 1.0 - c), 1.0 - CALM_LIGHT_LEAST).map(|c| 1.0 - c);
    pick(day, night, dark)
}

/// How dark a panel is on glass whose lightness is `light` as `shade` gives it: the appearance's
/// end whatever the page, for the page already shows through the panel; between the two only
/// while the appearance changes.
pub fn panel_dark(light: f32) -> f32 {
    1.0 - ((light - PAGE_NUDGE) / (1.0 - 2.0 * PAGE_NUDGE)).clamp(0.0, 1.0)
}

impl Material {
    pub const DARK: Material = Material {
        saturation: 1.0,
        fill: 0.16,
        fill_alpha: 0.78,
    };
    pub const LIGHT: Material = Material {
        fill: 0.945,
        ..Material::DARK
    };

    pub fn of(appearance: Appearance) -> Material {
        match appearance {
            Appearance::Dark => Material::DARK,
            Appearance::Light => Material::LIGHT,
        }
    }

    /// The material from light (0) to dark (1), for an appearance changing while shown.
    pub fn eased(dark: f32) -> Material {
        let t = dark.clamp(0.0, 1.0);
        let (l, d) = (Material::LIGHT, Material::DARK);
        if t <= 0.0 || t >= 1.0 {
            return if t > 0.5 { d } else { l };
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Material {
            saturation: mix(l.saturation, d.saturation),
            fill: mix(l.fill, d.fill),
            fill_alpha: mix(l.fill_alpha, d.fill_alpha),
        }
    }

    /// What it shows over a (blurred) backdrop, `dark` as `eased` made it, with the tint's
    /// `shift` in its paint, before the glass's light.
    pub fn over(&self, backdrop: Rgb, shift: Rgb, dark: f32) -> Rgb {
        let luma = crate::tint::luma(backdrop);
        let glass = backdrop.map(|c| {
            let c = (luma + (c - luma) * self.saturation).max(0.0);
            c + (self.fill - c) * self.fill_alpha
        });
        calm(crate::tint::apply(glass, shift), dark)
    }
}

/// A colour with how much of it covers what is under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub color: Rgb,
    pub alpha: f32,
}

/// The glass the kit draws: its body colour (the lens's `color`), and for cards its frost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    pub color: Rgb,
    pub frost: Option<f32>,
}

/// A popup's or card's shadow: blur and spread, and how dark, of up to two layers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub layers: [(f32, f32, f32); 2],
}

/// How strongly text that carries meaning but is dimmed (`Node::Dim` over `Tokens::text`: a
/// question's description, an error's body, the description in a popover, dialog, toast or
/// accordion) is drawn: still 4.5:1 on the glass over any page.
pub const SECONDARY_DIM: f32 = 0.8;

/// Every look of one appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    pub appearance: Appearance,
    /// The page the kit's glass is made for (its `--page` per tone).
    pub page: Rgb,
    /// The frosted panel (Alt-Tab, menus, popovers as panels).
    pub panel: Material,
    /// The solid fallback of the frosted panel without glass.
    pub panel_fallback: Rgb,
    /// Clear glass (Button "clear"): white on light, black on dark, as the kit's lens colour.
    pub clear: Glass,
    /// Regular glass of surfaces (Card) and of the segmented control (Tabs lens).
    pub card: Glass,
    pub tabs_lens: Rgb,
    /// Tinted glass keeps the accent; only the text on it changes.
    pub tinted_text: Rgb,
    /// Switch, Checkbox, Slider: the track under the glass knob.
    pub control_track: Ink,
    /// Text on glass: neutral-900 / white.
    pub text: Rgb,
    /// Key hints and other secondary text: 4.5:1 on the glass over any page, paler than `text`.
    pub text_secondary: Rgb,
    /// The same on a hovered or pressed row, whose fill takes some of that contrast.
    pub text_secondary_lit: Rgb,
    /// neutral-500 / neutral-400.
    pub text_tertiary: Rgb,
    /// Destructive actions (the kit's red-600 / red-400).
    pub destructive: Rgb,
    /// Apple's systemRed, as the kit's DateReel uses it.
    pub system_red: Rgb,
    /// iOS 26's systemBlue, the kit's accent for text selection and the Dialog's confirm.
    pub system_blue: Rgb,
    /// The Dialog's destructive confirm.
    pub alert_red: Rgb,
    /// Hairlines and separators (the popup border per tone).
    pub separator: Ink,
    /// Selection and hover highlight in lists and menus.
    pub highlight: Ink,
    /// A list row selected with the keyboard (and a list's initially selected row): a soft
    /// neutral fill, clearly stronger than `highlight`; never a hue. Its words and its key
    /// hint are in `text`, which the page does not move there.
    pub selection: Ink,
    /// The selected segment of Tabs.
    pub selected_segment: Rgb,
    /// Popup shadow.
    pub shadow: Shadow,
}

impl Tokens {
    pub const DARK: Tokens = Tokens {
        appearance: Appearance::Dark,
        page: [0.06, 0.06, 0.06],
        panel: Material::DARK,
        panel_fallback: [0.172, 0.174, 0.182],
        clear: Glass {
            color: [0.0; 3],
            frost: None,
        },
        card: Glass {
            color: [40.0 / 255.0; 3],
            frost: Some(0.62),
        },
        tabs_lens: [64.0 / 255.0; 3],
        tinted_text: [1.0; 3],
        control_track: Ink {
            color: [1.0; 3],
            alpha: 0.08,
        },
        text: [1.0; 3],
        text_secondary: [224.0 / 255.0; 3],
        text_secondary_lit: [253.0 / 255.0; 3],
        text_tertiary: [163.0 / 255.0; 3],
        destructive: [248.0 / 255.0, 113.0 / 255.0, 113.0 / 255.0],
        system_red: [1.0, 69.0 / 255.0, 58.0 / 255.0],
        system_blue: [0.0, 145.0 / 255.0, 1.0],
        alert_red: [1.0, 66.0 / 255.0, 69.0 / 255.0],
        separator: Ink {
            color: [1.0; 3],
            alpha: 0.79,
        },
        highlight: Ink {
            color: [1.0; 3],
            alpha: 0.12,
        },
        selection: Ink {
            color: [1.0; 3],
            alpha: 0.20,
        },
        selected_segment: [64.0 / 255.0; 3],
        shadow: Shadow {
            layers: [(22.0, 55.0, 0.34), (0.0, 1.0, 0.0)],
        },
    };

    pub const LIGHT: Tokens = Tokens {
        appearance: Appearance::Light,
        page: [1.0; 3],
        panel: Material::LIGHT,
        panel_fallback: [0.878, 0.881, 0.890],
        clear: Glass {
            color: [1.0; 3],
            frost: None,
        },
        card: Glass {
            color: [1.0; 3],
            frost: Some(0.85),
        },
        tabs_lens: [1.0; 3],
        tinted_text: [1.0; 3],
        control_track: Ink {
            color: [0.0; 3],
            alpha: 0.05,
        },
        text: [23.0 / 255.0; 3],
        text_secondary: [61.0 / 255.0; 3],
        text_secondary_lit: [61.0 / 255.0; 3],
        text_tertiary: [115.0 / 255.0; 3],
        destructive: [220.0 / 255.0, 38.0 / 255.0, 38.0 / 255.0],
        system_red: [1.0, 59.0 / 255.0, 48.0 / 255.0],
        system_blue: [0.0, 136.0 / 255.0, 1.0],
        alert_red: [1.0, 56.0 / 255.0, 60.0 / 255.0],
        separator: Ink {
            color: [0.0; 3],
            alpha: 0.08,
        },
        highlight: Ink {
            color: [0.0; 3],
            alpha: 0.08,
        },
        selection: Ink {
            color: [0.0; 3],
            alpha: 0.14,
        },
        selected_segment: [1.0; 3],
        shadow: Shadow {
            layers: [(20.0, 48.0, 0.105), (3.0, 10.0, 0.045)],
        },
    };

    pub fn of(appearance: Appearance) -> Tokens {
        match appearance {
            Appearance::Dark => Tokens::DARK,
            Appearance::Light => Tokens::LIGHT,
        }
    }

    /// A pressed list row: the highlight one step stronger.
    pub fn highlight_pressed(&self) -> Ink {
        Ink {
            color: self.highlight.color,
            alpha: (self.highlight.alpha * crate::design::PRESSED_STEP).min(1.0),
        }
    }

    /// The tokens for glass `dark` of the way from light (0) to dark (1): the class past the
    /// middle, as the painters pick it.
    pub fn for_dark(dark: f32) -> Tokens {
        if dark > 0.5 {
            Tokens::DARK
        } else {
            Tokens::LIGHT
        }
    }
}

/// A pair of colours, one for each appearance, mixed by `dark` while glass fades.
pub fn pick(light: Rgb, dark: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| light[i] + (dark[i] - light[i]) * t)
}

/// The theme as the compositor tells the shell: the appearance, the accent and the glass tint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub appearance: Appearance,
    pub accent: Rgb,
    pub tint: Tint,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            appearance: Appearance::Dark,
            accent: [0.0, 0.478, 1.0],
            tint: Tint::default(),
        }
    }
}

impl Theme {
    pub fn tokens(&self) -> Tokens {
        Tokens::of(self.appearance)
    }

    /// How strongly the glass leans toward what is behind it (the faint background hint).
    pub fn background_hint(&self) -> f32 {
        self.tint.background
    }
}

/// An RGB colour as 0xRRGGBB, for the wire.
pub fn pack(c: Rgb) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (b(c[0]) << 16) | (b(c[1]) << 8) | b(c[2])
}

pub fn unpack(v: u32) -> Rgb {
    let b = |s: u32| ((v >> s) & 0xff) as f32 / 255.0;
    [b(16), b(8), b(0)]
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_keyboard_selection_is_neutral_stronger_than_hover_and_readable() {
        use crate::design::contrast;
        for t in [super::Tokens::DARK, super::Tokens::LIGHT] {
            let [r, g, b] = t.selection.color;
            assert!(
                (r - g).abs() < 0.01 && (g - b).abs() < 0.01,
                "no hue: {r} {g} {b}"
            );
            // Each laid over the page: the selection stands out from it well more than hover.
            let over = |c: [f32; 3], a: f32| -> [f32; 3] {
                std::array::from_fn(|i| c[i] * a + t.page[i] * (1.0 - a))
            };
            let on_page = |ink: super::Ink| over(ink.color, ink.alpha);
            let [hover, pressed, picked] = [t.highlight, t.highlight_pressed(), t.selection]
                .map(|ink| contrast(on_page(ink), t.page) - 1.0);
            assert!(picked > 1.5 * hover, "{picked} {hover}");
            assert!(picked > pressed && pressed > hover, "{pressed}");
            // On the panel over a white and a black page, its words and its hint (both `text`).
            for page in [[1.0; 3], [0.0; 3]] {
                let under = t.panel.over(page, [0.0; 3], t.appearance.dark());
                let row = std::array::from_fn(|i| {
                    under[i] + (t.selection.color[i] - under[i]) * t.selection.alpha
                });
                let c = contrast(t.text, row);
                assert!(c >= 4.5, "{:?} over {page:?}: {c}", t.appearance);
            }
        }
    }

    /// Against the glass as measured where each text reads worst (headless `secondary::`): over
    /// white in the dark appearance, over black and blue in the light one.
    #[test]
    fn secondary_text_reads_on_the_worst_glass_and_stays_paler_than_the_main_text() {
        use crate::design::contrast;
        let on = |p: [u8; 3]| p.map(|c| c as f32 / 255.0);
        // The glass under a plain, a hovered and a pressed row, and under dimmed text.
        let cases = [
            (
                Tokens::DARK,
                [[95, 96, 100], [104, 106, 110], [114, 116, 120]],
                [89, 91, 95],
            ),
            (
                Tokens::LIGHT,
                [[190, 192, 197], [175, 177, 182], [167, 169, 173]],
                [189, 191, 195],
            ),
        ];
        for (t, rows, dimmed_on) in cases {
            let ([plain, hovered, pressed], dimmed_on) = (rows.map(on), on(dimmed_on));
            let dimmed =
                std::array::from_fn(|i| dimmed_on[i] + (t.text[i] - dimmed_on[i]) * SECONDARY_DIM);
            for (what, ink, under) in [
                ("plain", t.text_secondary, plain),
                ("hovered", t.text_secondary_lit, hovered),
                ("pressed", t.text_secondary_lit, pressed),
                ("dimmed", dimmed, dimmed_on),
            ] {
                let (own, main) = (contrast(ink, under), contrast(t.text, under));
                assert!(own >= 4.5, "{:?} {what}: {own:.2}", t.appearance);
                assert!(own < main, "{:?} {what}: {own:.2} {main:.2}", t.appearance);
            }
            assert!(contrast(t.text, t.text_secondary) > 1.3, "visibly paler");
            for ink in [t.text_secondary, t.text_secondary_lit] {
                assert!(ink[0] == ink[1] && ink[1] == ink[2], "no hue: {ink:?}");
            }
        }
    }

    use super::*;

    fn luma(c: Rgb) -> f32 {
        crate::tint::luma(c)
    }

    #[test]
    fn the_page_only_nudges_the_shade_and_never_crosses_the_middle() {
        for i in 0..=100 {
            let page = i as f32 / 100.0;
            let d = shade(Appearance::Dark, Some(page));
            let l = shade(Appearance::Light, Some(page));
            assert!((0.0..=PAGE_NUDGE + 1e-6).contains(&d), "{page}: {d}");
            assert!((1.0 - PAGE_NUDGE - 1e-6..=1.0).contains(&l), "{page}: {l}");
            assert!(d < 0.5 && l > 0.5);
        }
        assert_eq!(shade(Appearance::Dark, None), 0.0);
        assert_eq!(shade(Appearance::Light, None), 1.0);
        assert_eq!(shade(Appearance::Dark, Some(-3.0)), 0.0);
        assert_eq!(shade(Appearance::Light, Some(7.0)), 1.0);
    }

    #[test]
    fn the_shade_moves_with_the_page_in_the_same_direction() {
        for a in [Appearance::Dark, Appearance::Light] {
            let mut last = shade(a, Some(0.0));
            for i in 1..=20 {
                let s = shade(a, Some(i as f32 / 20.0));
                assert!(s >= last);
                last = s;
            }
        }
    }

    #[test]
    fn the_surface_keeps_its_appearance_over_any_page() {
        let pages = [
            [1.0; 3],
            [0.0; 3],
            [0.5; 3],
            [1.0, 0.0, 0.5],
            [0.0, 1.0, 0.0],
        ];
        for p in pages {
            assert!(luma(surface(Appearance::Dark, Some(p))) < 0.2);
            assert!(luma(surface(Appearance::Light, Some(p))) > 0.8);
        }
        assert_eq!(surface(Appearance::Dark, None), Tokens::DARK.page);
    }

    #[test]
    fn dark_and_light_tokens_are_each_others_opposites() {
        let (d, l) = (Tokens::DARK, Tokens::LIGHT);
        assert!(luma(d.text) > 0.9 && luma(l.text) < 0.15);
        assert!(luma(d.text_secondary) > luma(l.text_secondary));
        assert!(luma(d.page) < 0.1 && luma(l.page) > 0.9);
        assert!(luma(d.clear.color) < luma(l.clear.color));
        assert!(luma(d.card.color) < luma(l.card.color));
        assert!(luma(d.panel_fallback) < 0.3 && luma(l.panel_fallback) > 0.8);
        assert!(luma(d.highlight.color) > luma(l.highlight.color));
        assert!(d.shadow.layers[0].2 > l.shadow.layers[0].2);
        for t in [d, l] {
            assert!(luma(t.text) - luma(t.page) != 0.0);
            // The text stands out from the page by a good margin.
            assert!(
                (luma(t.text) - luma(t.page)).abs() > 0.7,
                "{:?}",
                t.appearance
            );
            for a in [t.separator.alpha, t.highlight.alpha, t.control_track.alpha] {
                assert!((0.0..=1.0).contains(&a));
            }
        }
        assert_eq!(Tokens::of(Appearance::Dark), d);
        assert_eq!(Tokens::for_dark(0.9), d);
        assert_eq!(Tokens::for_dark(0.1), l);
    }

    #[test]
    fn a_panel_stays_its_appearance_and_shows_the_page_a_little() {
        let dark = |page| Material::DARK.over(page, [0.0; 3], 1.0);
        let light = |page| Material::LIGHT.over(page, [0.0; 3], 0.0);
        let (dw, db) = (luma(dark([1.0; 3])), luma(dark([0.0; 3])));
        assert!(dw > db + 0.15, "dark is lighter over white: {dw} {db}");
        assert!(dw < 0.5 && db > 0.1, "but dark grey, not black: {dw} {db}");
        let (lw, lb) = (luma(light([1.0; 3])), luma(light([0.0; 3])));
        assert!(lb < lw - 0.15, "light is darker over black: {lw} {lb}");
        assert!(lb > 0.6 && lw < 0.98, "but light, not white: {lw} {lb}");
        for page in cube() {
            let (d, l) = (dark(page), light(page));
            assert!(luma(d) + 0.15 < luma(l), "{page:?}: {d:?} {l:?}");
            // What shows through is bounded by the fill: a nudge, not a change of tone.
            for (m, c) in [(Material::DARK, d), (Material::LIGHT, l)] {
                assert!((luma(c) - m.fill).abs() <= (1.0 - m.fill_alpha) + 1e-4);
            }
        }
        assert_eq!(Material::eased(1.0), Material::DARK);
        assert_eq!(Material::eased(0.0), Material::LIGHT);
        let mid = Material::eased(0.5);
        assert!(mid.fill > Material::DARK.fill && mid.fill < Material::LIGHT.fill);
        assert_eq!(Material::of(Appearance::Light), Material::LIGHT);
    }

    /// Colours over the whole cube.
    fn cube() -> impl Iterator<Item = Rgb> {
        let step = |i: u32| i as f32 / 10.0;
        (0..11 * 11 * 11).map(move |i| [step(i % 11), step(i / 11 % 11), step(i / 121)])
    }

    #[test]
    fn the_lightness_step_keeps_the_hue_and_its_bounds() {
        for c in cube() {
            let (night, day) = (calm(c, 1.0), calm(c, 0.0));
            assert!(luma(night) <= CALM_DARK_MOST + 1e-5, "{c:?} {night:?}");
            assert!(luma(day) >= CALM_LIGHT_LEAST - 1e-5, "{c:?} {day:?}");
            if luma(c) <= CALM_DARK_MOST - CALM_EASE {
                // Far from the bound nothing moves.
                assert!((0..3).all(|i| (night[i] - c[i]).abs() < 1e-6), "{c:?}");
            }
            if luma(c) >= CALM_LIGHT_LEAST + CALM_EASE + 1e-5 {
                assert!((0..3).all(|i| (day[i] - c[i]).abs() < 1e-6), "{c:?}");
            }
            // The hue: the channels' distances from each other keep their proportions.
            let gaps = |c: Rgb| [c[0] - c[1], c[1] - c[2], c[2] - c[0]];
            for out in [night, day] {
                assert!(out.iter().all(|v| (-1e-6..=1.0 + 1e-6).contains(v)));
                let (a, b) = (gaps(c), gaps(out));
                for i in 0..3 {
                    let j = (i + 1) % 3;
                    assert!((a[i] * b[j] - a[j] * b[i]).abs() < 1e-5, "{c:?} {out:?}");
                    assert!(a[i] * b[i] >= 0.0);
                }
            }
        }
    }

    #[test]
    fn the_lightness_step_is_smooth_and_never_turns_lightness_round() {
        const N: usize = 2000;
        let at = |i: usize, dark: f32| luma(calm([i as f32 / N as f32; 3], dark)) * N as f32;
        for dark in [0.0, 0.3, 1.0] {
            let slopes: Vec<f32> = (0..N).map(|i| at(i + 1, dark) - at(i, dark)).collect();
            assert!(slopes.iter().all(|s| (-1e-2..=1.0 + 1e-2).contains(s)));
            // No kink: neighbouring slopes differ by no more than the ease's own curve.
            let most = 1.0 / (CALM_EASE * N as f32) + 2e-2;
            for w in slopes.windows(2) {
                assert!((w[1] - w[0]).abs() < most, "{dark}: {w:?}");
            }
        }
    }

    /// The text of either appearance reads 4.5:1 on its panel over every page, before the
    /// glass's own light.
    #[test]
    fn text_on_a_panel_reads_over_every_page() {
        for (t, dark) in [(Tokens::DARK, 1.0), (Tokens::LIGHT, 0.0)] {
            for page in cube() {
                let hint = crate::tint::Tint {
                    background: 0.16,
                    ..Default::default()
                };
                let glass = t.panel.over(page, hint.shift(Some(page)), dark);
                for ink in [t.text, t.text_secondary] {
                    let c = crate::design::contrast(ink, glass);
                    assert!(c >= 4.5, "{:?} over {page:?}: {c}", t.appearance);
                }
            }
        }
    }

    #[test]
    fn a_panel_takes_its_appearances_end_whatever_the_page() {
        for page in [0.0, 0.3, 1.0] {
            assert_eq!(panel_dark(shade(Appearance::Dark, Some(page))), 1.0);
            assert_eq!(panel_dark(shade(Appearance::Light, Some(page))), 0.0);
        }
        assert!((panel_dark(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn colours_survive_the_wire_and_pick_mixes() {
        for c in [[0.0; 3], [1.0; 3], [0.0, 0.478, 1.0], [0.2, 0.4, 0.6]] {
            let back = unpack(pack(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() <= 0.5 / 255.0 + 1e-6);
            }
        }
        assert_eq!(pack([1.0, 0.0, 0.0]), 0xff0000);
        assert_eq!(pick([0.0; 3], [1.0; 3], 0.25), [0.25; 3]);
        assert_eq!(pick([0.0; 3], [1.0; 3], 4.0), [1.0; 3]);
    }

    #[test]
    fn clear_glass_and_bare_content_take_the_page_frosted_glass_the_appearance() {
        for a in [Appearance::Dark, Appearance::Light] {
            // Straight on the page, and on clear glass: the page decides.
            for frost in [0.0, 0.25, CLEAR_FROST - 0.01] {
                assert_eq!(ink_light(a, Some(1.0), frost), 1.0);
                assert_eq!(ink_light(a, Some(0.0), frost), 0.0);
            }
            // Frosted: the appearance's side whatever the page.
            for frost in [CLEAR_FROST, 0.6, 0.85, 1.0] {
                for page in [0.0, 1.0] {
                    let l = ink_light(a, Some(page), frost);
                    assert_eq!(l > 0.5, a == Appearance::Light, "{a:?} {frost} {page}");
                }
            }
            // Page not known yet: the appearance.
            assert_eq!(ink_light(a, None, 0.0), a.light());
        }
    }

    #[test]
    fn a_press_lights_glass_only_as_far_as_its_ink_stays_readable() {
        let grey = |l: f32| [1.055 * l.powf(1.0 / 2.4) - 0.055; 3];
        for i in 0..=12 {
            let ink = PAGE_NUDGE * i as f32 / 12.0;
            let text =
                [0, 1, 2].map(|c| Tokens::DARK.text[c] * (1.0 - ink) + Tokens::LIGHT.text[c] * ink);
            let held = crate::design::contrast(text, grey(lit_max(ink)));
            assert!((4.5..4.8).contains(&held), "ink {ink}: {held}");
        }
        for ink in [0.5, 0.88, 1.0] {
            assert_eq!(lit_max(ink), 1.0, "dark ink needs no limit");
        }
    }

    #[test]
    fn a_page_turns_only_past_the_far_end() {
        assert!(page_is_light(0.51, None));
        assert!(!page_is_light(0.49, None));
        assert!(page_is_light(0.46, Some(true)));
        assert!(!page_is_light(0.44, Some(true)));
        assert!(!page_is_light(0.54, Some(false)));
        assert!(page_is_light(0.56, Some(false)));
    }

    /// Property checks over a fine sweep of every input.
    #[test]
    fn ink_light_properties() {
        let steps = 40;
        for a in [Appearance::Dark, Appearance::Light] {
            for fi in 0..=steps {
                let frost = fi as f32 / steps as f32;
                let mut last = -1.0;
                for pi in 0..=steps {
                    let page = pi as f32 / steps as f32 * 1.4 - 0.2;
                    let l = ink_light(a, Some(page), frost);
                    // In range, never darker over a lighter page.
                    assert!((0.0..=1.0).contains(&l));
                    assert!(l >= last - 1e-6, "{a:?} {frost} {page}");
                    last = l;
                    if frost >= CLEAR_FROST {
                        assert!((l - a.light()).abs() <= PAGE_NUDGE + 1e-6);
                    } else {
                        assert_eq!(l, page.clamp(0.0, 1.0));
                    }
                }
            }
        }
        // Hysteresis: once turned, a page wobbling inside the band keeps its side.
        for start in [false, true] {
            let mut state = start;
            for i in 0..=100 {
                let luma = PAGE_TURNS[0] + (PAGE_TURNS[1] - PAGE_TURNS[0]) * i as f32 / 100.0;
                let luma = luma.clamp(PAGE_TURNS[0], PAGE_TURNS[1]);
                state = page_is_light(luma, Some(state));
                assert_eq!(state, start, "{luma}");
            }
        }
    }

    #[test]
    fn appearance_ends() {
        assert_eq!(Appearance::default(), Appearance::Dark);
        assert_eq!(Appearance::Dark.dark(), 1.0);
        assert_eq!(Appearance::Light.light(), 1.0);
        let t = Theme::default();
        assert_eq!(t.tokens(), Tokens::DARK);
        assert_eq!(t.background_hint(), 0.0);
    }
}
