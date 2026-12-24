//! The glass's tint: the theme's colour and a faint hint of the average colour behind the glass,
//! as macOS's wallpaper tinting gives window backgrounds. Both only move the hue: the result is
//! a shift added to the glass's colour whose luminance is zero, so light and dark stay as they are.

pub type Rgb = [f32; 3];

/// Most of a background's own hue the hint may carry: a vivid wall still gives only a hint.
pub const MAX_BACKGROUND_CHROMA: f32 = 0.35;

/// How much of the theme's hint glass takes that is no panel (buttons, cards, fields): it shows
/// what is behind it anyway, and stays as faint as before the panels leaned more (0.05).
pub const CLEAR_HINT: f32 = 0.3125;

/// The theme's tint: its colour, how much of its hue, how much of the background's (0 = off).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    pub color: Rgb,
    pub amount: f32,
    pub background: f32,
}

impl Default for Tint {
    /// No tint at all.
    fn default() -> Self {
        Tint {
            color: [0.5; 3],
            amount: 0.0,
            background: 0.0,
        }
    }
}

pub fn luma(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// `c` less its grey: its hue and saturation as a colour of zero luminance.
fn chroma(c: Rgb) -> Rgb {
    let l = luma(c);
    c.map(|v| v - l)
}

impl Tint {
    /// The tint as glass takes it that is `panel` (0 to 1) of the frosted panel's.
    pub fn on(&self, panel: f32) -> Tint {
        let share = CLEAR_HINT + (1.0 - CLEAR_HINT) * panel.clamp(0.0, 1.0);
        Tint {
            background: self.background * share,
            ..*self
        }
    }

    /// What to add to the glass's colour, given the (eased) average colour behind it, if known.
    pub fn shift(&self, behind: Option<Rgb>) -> Rgb {
        let main = chroma(self.color).map(|v| v * self.amount.clamp(0.0, 1.0));
        let Some(behind) = behind else {
            return main;
        };
        let mut hint = chroma(behind.map(|v| v.clamp(0.0, 1.0)));
        let much = hint.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if much > MAX_BACKGROUND_CHROMA {
            hint = hint.map(|v| v * MAX_BACKGROUND_CHROMA / much);
        }
        let k = self.background.clamp(0.0, 1.0);
        [0, 1, 2].map(|i| main[i] + hint[i] * k)
    }
}

/// `glass` with `shift` added, kept within 0..=1.
pub fn apply(glass: Rgb, shift: Rgb) -> Rgb {
    [0, 1, 2].map(|i| (glass[i] + shift[i]).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [1.0, 0.0, 0.0];
    const BLUE: Rgb = [0.0, 0.0, 1.0];
    const GREY: Rgb = [0.5; 3];

    fn tint(background: f32) -> Tint {
        Tint {
            color: GREY,
            amount: 0.08,
            background,
        }
    }

    #[test]
    fn the_shift_keeps_luminance() {
        let t = Tint {
            color: [0.0, 0.48, 1.0],
            amount: 0.3,
            background: 0.5,
        };
        assert!(luma(t.shift(Some(RED))).abs() < 1e-6);
    }

    #[test]
    fn a_grey_tint_over_grey_changes_nothing_and_zero_turns_the_hint_off() {
        assert_eq!(tint(0.05).shift(Some(GREY)), [0.0; 3]);
        assert_eq!(tint(0.0).shift(Some(RED)), [0.0; 3]);
        assert_eq!(tint(0.05).shift(None), [0.0; 3]);
    }

    #[test]
    fn red_and_blue_behind_differ_only_slightly_at_the_default() {
        let t = tint(0.05);
        let (r, b) = (t.shift(Some(RED)), t.shift(Some(BLUE)));
        let most = (0..3).map(|i| (r[i] - b[i]).abs()).fold(0.0, f32::max);
        assert!(most > 0.005, "{r:?} {b:?}");
        assert!(
            most <= 2.0 * 0.05 * MAX_BACKGROUND_CHROMA + 1e-6,
            "{r:?} {b:?}"
        );
    }

    #[test]
    fn the_strength_is_clamped() {
        let over = tint(7.0).shift(Some(RED));
        assert_eq!(over, tint(1.0).shift(Some(RED)));
        assert_eq!(tint(-1.0).shift(Some(RED)), [0.0; 3]);
        let t = Tint {
            color: RED,
            amount: 3.0,
            background: 0.0,
        };
        assert_eq!(t.shift(None), chroma(RED));
    }

    #[test]
    fn the_theme_colour_moves_the_hue_toward_itself() {
        let t = Tint {
            color: [0.0, 0.48, 1.0],
            amount: 0.08,
            background: 0.0,
        };
        let s = apply(GREY, t.shift(None));
        assert!(s[2] > s[0], "{s:?}");
        assert_eq!(apply([1.0; 3], [0.5, -2.0, 0.0]), [1.0, 0.0, 1.0]);
    }
}
