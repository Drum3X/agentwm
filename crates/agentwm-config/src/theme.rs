use serde::Deserialize;

use crate::{Color, Error};

/// The colours agentwm draws with, and what it tells programs about light and dark.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub preset: String,
    /// The ring of the focused window, the snapping preview.
    pub accent: Color,
    /// Whether the user set `accent` themselves; if not, a wallpaper's dominant colour is
    /// the accent agentwm's own UI and the shell use.
    pub accent_own: bool,
    /// Where a gradient from the accent ends (`decoration.border.gradient`).
    pub accent2: Color,
    /// Behind the windows, where no wallpaper covers it.
    pub background: Color,
    /// Frames around the user's windows an agent works in, and an agent's screen preview.
    pub agent: Color,
    /// GTK and icon themes to set for programs when agentwm is the session.
    pub gtk_theme: Option<String>,
    pub icon_theme: Option<String>,
    /// The tint of the glass agentwm draws (its own UI and the shell's glass).
    pub glass: GlassTint,
    /// Light or dark, as macOS's system appearance: agentwm's own UI, the shell and what
    /// programs are told all follow it; what is behind the glass only nudges it.
    pub appearance: Appearance,
    /// Settings that still work but will go (the old `color_scheme`), to warn about.
    pub warnings: Vec<String>,
}

pub use agentwm_gfx::theme::Appearance;

/// The glass's tint: a main colour from the theme, and a faint hint of what is behind each glass
/// (as macOS's "wallpaper tinting" gives window backgrounds the average colour behind them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassTint {
    pub color: Color,
    /// How much of the main colour's hue the glass takes, 0..=1.
    pub amount: f32,
    /// How much of the hue of what is behind it the glass takes, 0..=1; 0 turns it off.
    pub background: f32,
}

/// Default amounts: both a hint, not a colour change.
pub const GLASS_TINT_AMOUNT: f32 = 0.08;
pub const BACKGROUND_TINT: f32 = 0.05;

/// macOS's accent colours (System Settings > Appearance), as its light-mode system colours.
pub const ACCENTS: &[(&str, &str)] = &[
    ("blue", "#007aff"),
    ("purple", "#af52de"),
    ("pink", "#ff2d55"),
    ("red", "#ff3b30"),
    ("orange", "#ff9500"),
    ("yellow", "#ffcc00"),
    ("green", "#28cd41"),
    ("graphite", "#8e8e93"),
];

/// accent, accent2, background, agent, appearance.
type Preset = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Appearance,
);

/// The ready themes. Colours from each palette's published values.
pub const PRESETS: &[(&str, Preset)] = &[
    (
        "agentwm",
        ("#7aa2f7", "#bb9af7", "#1f1f24", "#f28c1a", Appearance::Dark),
    ),
    (
        "tokyo-night",
        ("#7aa2f7", "#bb9af7", "#1a1b26", "#ff9e64", Appearance::Dark),
    ),
    (
        "catppuccin-mocha",
        ("#cba6f7", "#89b4fa", "#1e1e2e", "#fab387", Appearance::Dark),
    ),
    (
        "catppuccin-latte",
        (
            "#8839ef",
            "#1e66f5",
            "#eff1f5",
            "#fe640b",
            Appearance::Light,
        ),
    ),
    (
        "gruvbox-dark",
        ("#83a598", "#d3869b", "#282828", "#fe8019", Appearance::Dark),
    ),
    (
        "gruvbox-light",
        (
            "#076678",
            "#8f3f71",
            "#fbf1c7",
            "#af3a03",
            Appearance::Light,
        ),
    ),
    (
        "nord",
        ("#88c0d0", "#b48ead", "#2e3440", "#d08770", Appearance::Dark),
    ),
    (
        "rose-pine",
        ("#c4a7e7", "#ebbcba", "#191724", "#f6c177", Appearance::Dark),
    ),
    (
        "dracula",
        ("#bd93f9", "#ff79c6", "#282a36", "#ffb86c", Appearance::Dark),
    ),
    (
        "everforest",
        ("#a7c080", "#83c092", "#2d353b", "#e69875", Appearance::Dark),
    ),
    (
        "solarized-light",
        (
            "#268bd2",
            "#6c71c4",
            "#fdf6e3",
            "#cb4b16",
            Appearance::Light,
        ),
    ),
];

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawTheme {
    preset: Option<String>,
    accent: Option<String>,
    accent2: Option<String>,
    background: Option<String>,
    agent: Option<String>,
    color_scheme: Option<String>,
    gtk_theme: Option<String>,
    icon_theme: Option<String>,
    glass_tint: Option<String>,
    glass_tint_amount: Option<f32>,
    background_tint: Option<f32>,
    appearance: Option<String>,
}

pub(crate) fn merge(base: RawTheme, user: RawTheme) -> Result<Theme, Error> {
    let preset = user
        .preset
        .or(base.preset)
        .unwrap_or_else(|| "agentwm".into());
    let Some((_, (accent, accent2, background, agent, scheme))) =
        PRESETS.iter().find(|(name, _)| *name == preset)
    else {
        let names: Vec<_> = PRESETS.iter().map(|(n, _)| *n).collect();
        return Err(Error(format!(
            "theme.preset: unknown theme {preset:?}; known: {}",
            names.join(", ")
        )));
    };
    // Only the user's own colours override the preset's; the built-in file names a preset only.
    let color = |what: &str, own: Option<String>, preset: &str| {
        Color::parse(own.as_deref().unwrap_or(preset))
            .map_err(|e| Error(format!("theme.{what}: {e}")))
    };
    let accent_own = user.accent.is_some();
    let accent = color("accent", user.accent, accent)?;
    let tint = user
        .glass_tint
        .or(base.glass_tint)
        .unwrap_or_else(|| "accent".into());
    let tint_color = match tint.as_str() {
        "accent" => accent,
        name => match ACCENTS.iter().find(|(n, _)| *n == name) {
            Some((_, hex)) => Color::parse(hex).expect("valid accent"),
            None => Color::parse(name).map_err(|e| {
                let names: Vec<_> = ACCENTS.iter().map(|(n, _)| *n).collect();
                Error(format!(
                    "theme.glass_tint: {e} (a colour, \"accent\" or one of: {})",
                    names.join(", ")
                ))
            })?,
        },
    };
    let amount = |what: &str, v: Option<f32>, default: f32| match v {
        None => Ok(default),
        Some(v) if (0.0..=1.0).contains(&v) => Ok(v),
        Some(v) => Err(Error(format!("theme.{what}: {v} is not between 0 and 1"))),
    };
    let glass = GlassTint {
        color: tint_color,
        amount: amount(
            "glass_tint_amount",
            user.glass_tint_amount.or(base.glass_tint_amount),
            GLASS_TINT_AMOUNT,
        )?,
        background: amount(
            "background_tint",
            user.background_tint.or(base.background_tint),
            BACKGROUND_TINT,
        )?,
    };
    // `appearance` is the one setting; the old `color_scheme` still works for a while, with a
    // warning, when `appearance` is not given in the same file.
    let mut warnings = Vec::new();
    let pick = |what: &str, v: &str, warnings: &mut Vec<String>| match v {
        "preset" => Ok(*scheme),
        "dark" => Ok(Appearance::Dark),
        "light" => Ok(Appearance::Light),
        "default" if what == "color_scheme" => {
            warnings.push(
                "theme.color_scheme = \"default\" is gone: programs are always told the \
                 appearance; using the preset's"
                    .into(),
            );
            Ok(*scheme)
        }
        other => Err(Error(format!(
            "theme.{what}: unknown value {other:?} (dark, light or preset)"
        ))),
    };
    let from = |appearance: Option<&str>,
                old: Option<&str>,
                warnings: &mut Vec<String>|
     -> Result<Option<Appearance>, Error> {
        if let Some(v) = appearance {
            return pick("appearance", v, warnings).map(Some);
        }
        if let Some(v) = old {
            warnings.push(
                "theme.color_scheme is deprecated and will be removed: use theme.appearance \
                 (\"dark\" or \"light\")"
                    .into(),
            );
            return pick("color_scheme", v, warnings).map(Some);
        }
        Ok(None)
    };
    let appearance = match from(
        user.appearance.as_deref(),
        user.color_scheme.as_deref(),
        &mut warnings,
    )? {
        Some(a) => a,
        None => from(
            base.appearance.as_deref(),
            base.color_scheme.as_deref(),
            &mut warnings,
        )?
        .unwrap_or(*scheme),
    };
    Ok(Theme {
        accent_own,
        accent,
        glass,
        appearance,
        warnings,
        accent2: color("accent2", user.accent2, accent2)?,
        background: color("background", user.background, background)?,
        agent: color("agent", user.agent, agent)?,
        preset,
        gtk_theme: user.gtk_theme.or(base.gtk_theme),
        icon_theme: user.icon_theme.or(base.icon_theme),
    })
}

/// The pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    /// XCursor theme; None keeps $XCURSOR_THEME.
    pub theme: Option<String>,
    pub size: Option<u32>,
    /// Hides the pointer while typing, until it moves.
    pub hide_when_typing: bool,
    /// Hides the pointer after it has not moved for this long; 0 never does.
    pub hide_after_ms: u64,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawCursor {
    theme: Option<String>,
    size: Option<u32>,
    hide_when_typing: Option<bool>,
    hide_after_ms: Option<u64>,
}

pub(crate) fn merge_cursor(base: RawCursor, user: RawCursor) -> Result<Cursor, Error> {
    let size = user.size.or(base.size);
    if size == Some(0) {
        return Err(Error("cursor.size must be above 0".into()));
    }
    Ok(Cursor {
        theme: user.theme.or(base.theme),
        size,
        hide_when_typing: user
            .hide_when_typing
            .or(base.hide_when_typing)
            .unwrap_or(false),
        hide_after_ms: user.hide_after_ms.or(base.hide_after_ms).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use crate::Config;

    use super::*;

    #[test]
    fn presets_parse_and_own_colours_win() {
        for (name, _) in PRESETS {
            let t = Config::parse(&format!("[theme]\npreset = \"{name}\"\n"))
                .unwrap()
                .theme;
            assert_eq!(&t.preset, name);
        }
        let t = Config::parse(
            "[theme]\npreset = \"nord\"\naccent = \"#ff0000\"\ncolor_scheme = \"light\"\n",
        )
        .unwrap()
        .theme;
        assert_eq!(t.accent, Color::parse("#f00").unwrap());
        assert_eq!(t.background, Color::parse("#2e3440").unwrap());
        assert_eq!(t.appearance, Appearance::Light);
        assert_eq!(t.warnings.len(), 1, "color_scheme warns: {:?}", t.warnings);
        assert!(Config::parse("[theme]\npreset = \"nope\"\n").is_err());
        assert!(Config::parse("[cursor]\nsize = 0\n").is_err());
    }

    #[test]
    fn the_ring_follows_the_accent_unless_given() {
        let c = Config::parse("[theme]\naccent = \"#00ff00\"\n").unwrap();
        assert_eq!(
            c.decoration.border.active.from,
            Color::parse("#0f0").unwrap()
        );
        let c = Config::parse(
            "[theme]\naccent = \"#00ff00\"\n[decoration.border]\nactive = \"#f00\"\n",
        )
        .unwrap();
        assert_eq!(
            c.decoration.border.active.from,
            Color::parse("#f00").unwrap()
        );
        let c = Config::parse("[decoration.border]\ngradient = true\n").unwrap();
        assert_eq!(c.decoration.border.active.to, c.theme.accent2);
    }

    #[test]
    fn the_glass_tint_follows_the_accent_by_default_and_takes_names_and_colours() {
        let t = Config::parse("").unwrap().theme;
        assert_eq!(t.glass.color, t.accent);
        assert_eq!(t.glass.amount, GLASS_TINT_AMOUNT);
        assert_eq!(t.glass.background, BACKGROUND_TINT);
        let t = Config::parse("[theme]\naccent = \"#00ff00\"\n")
            .unwrap()
            .theme;
        assert_eq!(t.glass.color, Color::parse("#0f0").unwrap());
        let t = Config::parse("[theme]\nglass_tint = \"pink\"\nbackground_tint = 0\n")
            .unwrap()
            .theme;
        assert_eq!(t.glass.color, Color::parse("#ff2d55").unwrap());
        assert_eq!(t.glass.background, 0.0);
        let t = Config::parse("[theme]\nglass_tint = \"#123456\"\nglass_tint_amount = 0.5\n")
            .unwrap()
            .theme;
        assert_eq!(t.glass.color, Color::parse("#123456").unwrap());
        assert_eq!(t.glass.amount, 0.5);
        assert!(Config::parse("[theme]\nglass_tint = \"teal-ish\"\n").is_err());
        assert!(Config::parse("[theme]\nbackground_tint = 1.5\n").is_err());
        assert!(Config::parse("[theme]\nglass_tint_amount = -0.1\n").is_err());
    }

    #[test]
    fn the_appearance_is_dark_by_default_takes_light_and_refuses_others() {
        assert_eq!(
            Config::parse("").unwrap().theme.appearance,
            Appearance::Dark
        );
        let light = Config::parse("[theme]\nappearance = \"light\"\n").unwrap();
        assert_eq!(light.theme.appearance, Appearance::Light);
        let dark = Config::parse("[theme]\nappearance = \"dark\"\n").unwrap();
        assert_eq!(dark.theme.appearance, Appearance::Dark);
        assert!(Config::parse("[theme]\nappearance = \"auto\"\n").is_err());
        assert!(Config::parse("").unwrap().theme.warnings.is_empty());
        assert!(light.theme.warnings.is_empty());
    }

    #[test]
    fn the_old_color_scheme_still_works_with_a_warning_and_appearance_wins() {
        let old = Config::parse("[theme]\ncolor_scheme = \"light\"\n").unwrap();
        assert_eq!(old.theme.appearance, Appearance::Light);
        assert_eq!(old.theme.warnings.len(), 1);
        assert!(old.theme.warnings[0].contains("deprecated"));
        let both =
            Config::parse("[theme]\ncolor_scheme = \"light\"\nappearance = \"dark\"\n").unwrap();
        assert_eq!(both.theme.appearance, Appearance::Dark);
        assert!(both.theme.warnings.is_empty());
        let default = Config::parse("[theme]\ncolor_scheme = \"default\"\n").unwrap();
        assert_eq!(default.theme.appearance, Appearance::Dark);
        assert_eq!(default.theme.warnings.len(), 2);
        assert!(Config::parse("[theme]\ncolor_scheme = \"auto\"\n").is_err());
        assert!(Config::parse("[theme]\nappearance = \"default\"\n").is_err());
    }

    #[test]
    fn the_appearance_follows_the_preset_unless_given() {
        let latte = Config::parse("[theme]\npreset = \"catppuccin-latte\"\n").unwrap();
        assert_eq!(latte.theme.appearance, Appearance::Light);
        let latte_dark =
            Config::parse("[theme]\npreset = \"catppuccin-latte\"\nappearance = \"dark\"\n")
                .unwrap();
        assert_eq!(latte_dark.theme.appearance, Appearance::Dark);
        let preset =
            Config::parse("[theme]\npreset = \"nord\"\nappearance = \"preset\"\n").unwrap();
        assert_eq!(preset.theme.appearance, Appearance::Dark);
    }

    #[test]
    fn a_reload_with_the_other_appearance_changes_only_the_appearance() {
        let before = Config::parse("[theme]\nappearance = \"dark\"\n").unwrap();
        let after = Config::parse("[theme]\nappearance = \"light\"\n").unwrap();
        assert_ne!(before.theme, after.theme);
        let mut same = after.theme.clone();
        same.appearance = before.theme.appearance;
        assert_eq!(same, before.theme);
    }
}
