use serde::Deserialize;

use crate::{Color, Error};

/// The colours agentwm draws with, and what it tells programs about light and dark.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub preset: String,
    /// The ring of the focused window, the snapping preview.
    pub accent: Color,
    /// Where a gradient from the accent ends (`decoration.border.gradient`).
    pub accent2: Color,
    /// Behind the windows, where no wallpaper covers it.
    pub background: Color,
    /// Frames around the user's windows an agent works in, and an agent's screen preview.
    pub agent: Color,
    pub color_scheme: ColorScheme,
    /// GTK and icon themes to set for programs when agentwm is the session.
    pub gtk_theme: Option<String>,
    pub icon_theme: Option<String>,
}

/// Whether programs should draw themselves light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    /// Leave the setting as it is.
    Default,
    Dark,
    Light,
}

/// accent, accent2, background, agent, scheme.
type Preset = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    ColorScheme,
);

/// The ready themes. Colours from each palette's published values.
pub const PRESETS: &[(&str, Preset)] = &[
    (
        "agentwm",
        (
            "#7aa2f7",
            "#bb9af7",
            "#1f1f24",
            "#f28c1a",
            ColorScheme::Dark,
        ),
    ),
    (
        "tokyo-night",
        (
            "#7aa2f7",
            "#bb9af7",
            "#1a1b26",
            "#ff9e64",
            ColorScheme::Dark,
        ),
    ),
    (
        "catppuccin-mocha",
        (
            "#cba6f7",
            "#89b4fa",
            "#1e1e2e",
            "#fab387",
            ColorScheme::Dark,
        ),
    ),
    (
        "catppuccin-latte",
        (
            "#8839ef",
            "#1e66f5",
            "#eff1f5",
            "#fe640b",
            ColorScheme::Light,
        ),
    ),
    (
        "gruvbox-dark",
        (
            "#83a598",
            "#d3869b",
            "#282828",
            "#fe8019",
            ColorScheme::Dark,
        ),
    ),
    (
        "gruvbox-light",
        (
            "#076678",
            "#8f3f71",
            "#fbf1c7",
            "#af3a03",
            ColorScheme::Light,
        ),
    ),
    (
        "nord",
        (
            "#88c0d0",
            "#b48ead",
            "#2e3440",
            "#d08770",
            ColorScheme::Dark,
        ),
    ),
    (
        "rose-pine",
        (
            "#c4a7e7",
            "#ebbcba",
            "#191724",
            "#f6c177",
            ColorScheme::Dark,
        ),
    ),
    (
        "dracula",
        (
            "#bd93f9",
            "#ff79c6",
            "#282a36",
            "#ffb86c",
            ColorScheme::Dark,
        ),
    ),
    (
        "everforest",
        (
            "#a7c080",
            "#83c092",
            "#2d353b",
            "#e69875",
            ColorScheme::Dark,
        ),
    ),
    (
        "solarized-light",
        (
            "#268bd2",
            "#6c71c4",
            "#fdf6e3",
            "#cb4b16",
            ColorScheme::Light,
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
    let color_scheme = match user.color_scheme.or(base.color_scheme).as_deref() {
        None | Some("preset") => *scheme,
        Some("default") => ColorScheme::Default,
        Some("dark") => ColorScheme::Dark,
        Some("light") => ColorScheme::Light,
        Some(other) => {
            return Err(Error(format!(
                "theme.color_scheme: unknown value {other:?} (preset, dark, light or default)"
            )));
        }
    };
    Ok(Theme {
        accent: color("accent", user.accent, accent)?,
        accent2: color("accent2", user.accent2, accent2)?,
        background: color("background", user.background, background)?,
        agent: color("agent", user.agent, agent)?,
        preset,
        color_scheme,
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
        assert_eq!(t.color_scheme, ColorScheme::Light);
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
}
