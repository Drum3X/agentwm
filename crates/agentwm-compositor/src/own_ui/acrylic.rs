//! Windows 11's Acrylic material: its values and its recipe on the CPU, as the compositor's
//! acrylic shader (`glass/acrylic.rs`) does it.
//!
//! The recipe and its values are microsoft-ui-xaml's AcrylicBrush
//! (github.com/microsoft/microsoft-ui-xaml, 9acd38c, MIT):
//! `controls/dev/Materials/Acrylic/AcrylicBrush.cpp` (the luminosity recipe, BlurAmount 30,
//! noise opacity 0.02; the effects there have Color and Luminosity named the wrong way round,
//! as its comments say, so its "Color" step is the W3C luminosity blend and its "Luminosity"
//! step the color blend) and `AcrylicBrush_themeresources.xaml`
//! (`AcrylicBackgroundFillColorDefaultBrush`, the flyout material, light and dark).

/// `AcrylicBackgroundFillColorDefaultBrush` in the Light theme: TintColor #FCFCFC,
/// TintOpacity 0, TintLuminosityOpacity 0.85, FallbackColor #F9F9F9.
pub const LIGHT: Recipe = Recipe {
    tint: [
        0xfc as f32 / 255.0,
        0xfc as f32 / 255.0,
        0xfc as f32 / 255.0,
    ],
    tint_opacity: 0.0,
    luminosity_opacity: 0.85,
    fallback: [
        0xf9 as f32 / 255.0,
        0xf9 as f32 / 255.0,
        0xf9 as f32 / 255.0,
    ],
};
/// The same in the Dark theme: TintColor #2C2C2C, TintOpacity 0.15, TintLuminosityOpacity
/// 0.96, FallbackColor #2C2C2C.
pub const DARK: Recipe = Recipe {
    tint: [
        0x2c as f32 / 255.0,
        0x2c as f32 / 255.0,
        0x2c as f32 / 255.0,
    ],
    tint_opacity: 0.15,
    luminosity_opacity: 0.96,
    fallback: [
        0x2c as f32 / 255.0,
        0x2c as f32 / 255.0,
        0x2c as f32 / 255.0,
    ],
};
/// AcrylicBrush's `sc_blurRadius`: the Gaussian blur's standard deviation, logical pixels.
#[cfg_attr(not(feature = "glass"), allow(dead_code))]
pub const BLUR: f32 = 30.0;
/// AcrylicBrush's `sc_noiseOpacity`.
#[cfg_attr(not(feature = "glass"), allow(dead_code))]
pub const NOISE: f32 = 0.02;
/// The flyout's one-pixel edge, `SurfaceStrokeColorFlyout` in
/// `controls/dev/CommonStyles/Common_themeresources_any.xaml` (same commit): black at #0F
/// light and #33 dark. Straight RGB and opacity.
pub const STROKE_LIGHT: [f32; 4] = [0.0, 0.0, 0.0, 15.0 / 255.0];
pub const STROKE_DARK: [f32; 4] = [0.0, 0.0, 0.0, 51.0 / 255.0];

/// An acrylic panel to draw, logical from the screen's corner: its body and corner, where it
/// rests (it never grows past that, so its copy of what is behind keeps one size while it
/// moves), how far it has faded in, and from light (0) to dark (1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Acrylic {
    pub body: [f32; 4],
    pub radius: f32,
    pub room: [f32; 4],
    pub alpha: f32,
    pub dark: f32,
}

/// One theme's acrylic. With TintLuminosityOpacity given, AcrylicBrush uses the tint's own
/// colour for the luminosity layer and does not scale the tint opacity
/// (`GetEffectiveTintColor`, `GetLuminosityColor`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recipe {
    pub tint: [f32; 3],
    pub tint_opacity: f32,
    pub luminosity_opacity: f32,
    pub fallback: [f32; 3],
}

impl Recipe {
    /// Part of the way from light (0) to dark (1).
    pub fn at(dark: f32) -> Recipe {
        let t = dark.clamp(0.0, 1.0);
        let m = |a: f32, b: f32| a + (b - a) * t;
        Recipe {
            tint: [0, 1, 2].map(|i| m(LIGHT.tint[i], DARK.tint[i])),
            tint_opacity: m(LIGHT.tint_opacity, DARK.tint_opacity),
            luminosity_opacity: m(LIGHT.luminosity_opacity, DARK.luminosity_opacity),
            fallback: [0, 1, 2].map(|i| m(LIGHT.fallback[i], DARK.fallback[i])),
        }
    }

    /// The material over an already blurred backdrop colour, without the noise: the same
    /// steps as the shader.
    #[cfg_attr(not(test), allow(dead_code, reason = "the shader's twin, for tests"))]
    pub fn over(&self, blurred: [f32; 3]) -> [f32; 3] {
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        // Luminosity: the backdrop's hue and saturation with the tint's lightness.
        let lit = mix(
            blurred,
            set_lum(blurred, lum(self.tint)),
            self.luminosity_opacity,
        );
        // Color: the tint's hue and saturation with that layer's lightness.
        mix(lit, set_lum(self.tint, lum(lit)), self.tint_opacity)
    }
}

/// W3C compositing's non-separable blend helpers (Lum, ClipColor, SetLum), as Direct2D's
/// blend effect uses.
#[cfg_attr(not(test), allow(dead_code, reason = "the shader's twin, for tests"))]
pub fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

#[cfg_attr(not(test), allow(dead_code, reason = "the shader's twin, for tests"))]
fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut c = c;
    if n < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    c
}

#[cfg_attr(not(test), allow(dead_code, reason = "the shader's twin, for tests"))]
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_are_the_flyout_acrylic_of_microsoft_ui_xaml() {
        assert_eq!(LIGHT.tint, [252.0 / 255.0; 3]);
        assert_eq!((LIGHT.tint_opacity, LIGHT.luminosity_opacity), (0.0, 0.85));
        assert_eq!(LIGHT.fallback, [249.0 / 255.0; 3]);
        assert_eq!(DARK.tint, [44.0 / 255.0; 3]);
        assert_eq!((DARK.tint_opacity, DARK.luminosity_opacity), (0.15, 0.96));
        assert_eq!(DARK.fallback, [44.0 / 255.0; 3]);
        assert_eq!((BLUR, NOISE), (30.0, 0.02));
        assert_eq!(Recipe::at(0.0), LIGHT);
        let dark = Recipe::at(1.0);
        assert!((dark.luminosity_opacity - DARK.luminosity_opacity).abs() < 1e-6);
        assert!((dark.tint_opacity - DARK.tint_opacity).abs() < 1e-6);
        assert!((0..3).all(|i| (dark.tint[i] - DARK.tint[i]).abs() < 1e-6));
    }

    #[test]
    fn colour_behind_shows_through_as_its_hue_at_the_materials_lightness() {
        let red = [0.9, 0.1, 0.1];
        for (recipe, want) in [(LIGHT, lum(LIGHT.tint)), (DARK, lum(DARK.tint))] {
            let out = recipe.over(red);
            // Still reddish: the hue of what is behind comes through.
            assert!(out[0] > out[1] + 0.05 && out[0] > out[2] + 0.05, "{out:?}");
            // Its lightness is mostly the material's, so text on it keeps its contrast.
            let l = lum(out);
            assert!((l - want).abs() < 0.2, "{l} against {want}");
        }
        // On grey it is a plain grey near the tint: light near white, dark near #2C2C2C.
        let grey = LIGHT.over([0.5; 3]);
        assert!(grey.iter().all(|v| (*v - grey[0]).abs() < 1e-5 && *v > 0.9));
        let grey = DARK.over([0.5; 3]);
        assert!(
            grey.iter()
                .all(|v| (*v - grey[0]).abs() < 1e-5 && *v < 0.25)
        );
    }

    #[test]
    fn set_lum_keeps_colours_in_range() {
        for c in [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 0.0]] {
            for l in [0.0, 0.2, 0.8, 1.0] {
                let out = set_lum(c, l);
                assert!(
                    out.iter().all(|v| (-1e-5..=1.0 + 1e-5).contains(v)),
                    "{out:?}"
                );
                assert!((lum(out) - l).abs() < 1e-4);
            }
        }
    }
}
