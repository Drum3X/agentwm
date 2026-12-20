//! agentwm's one theme: everything agentwm and its shell draw takes its light or dark look from
//! the appearance in `[theme]`, as macOS's system appearance. What is behind a glass may only
//! nudge it within `PAGE_NUDGE`; it never picks light or dark (docs/LIQUIDGLASS.md §9, L6 Tema).
//!
//! The light and dark values are the kit's own (bilalgursen/liquid-glass, its `glassTokens` and
//! CSS for both `data-glass-tone`s) and the NSVisualEffectView recipe of §9 for the frosted
//! panel; none are new looks.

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

/// The colour of the page glass of `appearance` is made for over what it saw (`seen`): the
/// kit's page for that appearance, moved toward what is behind by `PAGE_NUDGE`.
pub fn surface(appearance: Appearance, seen: Option<Rgb>) -> Rgb {
    let base = Tokens::of(appearance).page;
    match seen {
        None => base,
        Some(s) => [0, 1, 2].map(|i| base[i] + (s[i].clamp(0.0, 1.0) - base[i]) * PAGE_NUDGE),
    }
}

/// A vibrancy material, after macOS's NSVisualEffectView (§9): the blurred backdrop more
/// saturated, clamped to `range` by the tint layer, then a grey `fill` over it at `fill_alpha`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    pub saturation: f32,
    pub range: [f32; 2],
    pub fill: f32,
    pub fill_alpha: f32,
}

impl Material {
    /// Dark: the `dark` effect of the DIY NSVisualEffectView (lighten tint white 0.16, fill
    /// white 0.12), its fill thicker (0.45 there) so the panel stays dark grey over white.
    pub const DARK: Material = Material {
        saturation: 1.8,
        range: [0.16, 1.0],
        fill: 0.12,
        fill_alpha: 0.62,
    };
    /// Light: its `light` effect as it is (darken tint white 0.94, fill white 0.97 at 0.70).
    pub const LIGHT: Material = Material {
        saturation: 1.8,
        range: [0.0, 0.94],
        fill: 0.97,
        fill_alpha: 0.70,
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
            range: [mix(l.range[0], d.range[0]), mix(l.range[1], d.range[1])],
            fill: mix(l.fill, d.fill),
            fill_alpha: mix(l.fill_alpha, d.fill_alpha),
        }
    }

    /// What it shows over a (blurred) backdrop, before the glass's light: saturation around
    /// Rec. 709 luma, the tint layer's range, then the fill.
    pub fn over(&self, backdrop: Rgb) -> Rgb {
        let luma = 0.2126 * backdrop[0] + 0.7152 * backdrop[1] + 0.0722 * backdrop[2];
        backdrop.map(|c| {
            let c = (luma + (c - luma) * self.saturation).max(0.0);
            let c = c.clamp(self.range[0], self.range[1]);
            c + (self.fill - c) * self.fill_alpha
        })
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
    /// neutral-600 / neutral-400.
    pub text_secondary: Rgb,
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
        text_secondary: [163.0 / 255.0; 3],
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
        text_secondary: [82.0 / 255.0; 3],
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
    fn the_frosted_panel_stays_its_appearance_over_white_and_black() {
        for page in [[1.0; 3], [0.0; 3], [0.75; 3], [0.25; 3], [0.9, 0.1, 0.4]] {
            assert!(luma(Material::DARK.over(page)) < 0.5, "{page:?}");
            assert!(luma(Material::LIGHT.over(page)) > 0.6, "{page:?}");
        }
        // The page nudges it: dark comes out a little lighter over white than over black.
        assert!(luma(Material::DARK.over([1.0; 3])) > luma(Material::DARK.over([0.0; 3])));
        assert!(luma(Material::LIGHT.over([0.0; 3])) < luma(Material::LIGHT.over([1.0; 3])));
        assert_eq!(Material::eased(1.0), Material::DARK);
        assert_eq!(Material::eased(0.0), Material::LIGHT);
        let mid = Material::eased(0.5);
        assert!(mid.fill > Material::DARK.fill && mid.fill < Material::LIGHT.fill);
        assert_eq!(Material::of(Appearance::Light), Material::LIGHT);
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
    fn appearance_ends() {
        assert_eq!(Appearance::default(), Appearance::Dark);
        assert_eq!(Appearance::Dark.dark(), 1.0);
        assert_eq!(Appearance::Light.light(), 1.0);
        let t = Theme::default();
        assert_eq!(t.tokens(), Tokens::DARK);
        assert_eq!(t.background_hint(), 0.0);
    }
}
