//! What the theme and cursor settings tell programs when agentwm is the login session: light or
//! dark, the accent colour, and the GTK, icon and cursor themes. They go into GNOME's interface
//! settings, which GTK reads, and xdg-desktop-portal-gnome hands on to Qt, browsers and Electron
//! programs through the portal.

use agentwm_config::{Appearance, Color};

use crate::state::State;

impl State {
    pub fn apply_desktop_settings(&self) {
        if !self.session {
            return;
        }
        let theme = &self.config.theme;
        let cursor = &self.config.cursor;
        let mut set: Vec<(&str, String)> = Vec::new();
        set.push(("color-scheme", color_scheme(theme.appearance).into()));
        set.push(("accent-color", self.gnome_accent_now().into()));
        set.extend(theme.gtk_theme.clone().map(|t| ("gtk-theme", t)));
        set.extend(theme.icon_theme.clone().map(|t| ("icon-theme", t)));
        set.extend(cursor.theme.clone().map(|t| ("cursor-theme", t)));
        set.extend(cursor.size.map(|s| ("cursor-size", s.to_string())));
        gsettings(set);
    }

    /// Only the accent, after the wallpaper's changed.
    pub fn apply_accent_setting(&self) {
        if self.session {
            gsettings(vec![("accent-color", self.gnome_accent_now().into())]);
        }
    }

    fn gnome_accent_now(&self) -> &'static str {
        let [r, g, b] = self.accent();
        gnome_accent(Color { r, g, b, a: 1.0 })
    }
}

fn gsettings(set: Vec<(&'static str, String)>) {
    std::thread::spawn(move || {
        for (key, value) in set {
            let status = std::process::Command::new("gsettings")
                .args(["set", "org.gnome.desktop.interface", key, &value])
                .stdin(std::process::Stdio::null())
                .status();
            if !status.is_ok_and(|s| s.success()) {
                tracing::debug!(key, value, "gsettings did not take the setting");
            }
        }
    });
}

/// The GNOME accent colour (GNOME 47 and later offer nine) whose hues `c` falls in; greyish
/// colours become slate.
pub fn gnome_accent(c: Color) -> &'static str {
    let (r, g, b) = (c.r, c.g, c.b);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if max <= 0.0 || delta / max < 0.2 {
        return "slate";
    }
    let hue = if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    // Where each accent's hues end, going round from red.
    const UP_TO: [(f32, &str); 8] = [
        (15.0, "red"),
        (35.0, "orange"),
        (65.0, "yellow"),
        (165.0, "green"),
        (200.0, "teal"),
        (255.0, "blue"),
        (300.0, "purple"),
        (345.0, "pink"),
    ];
    UP_TO
        .iter()
        .find(|(end, _)| hue < *end)
        .map_or("red", |(_, name)| name)
}

/// What GNOME's color-scheme says for `appearance`: the same light or dark agentwm draws itself.
pub fn color_scheme(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Dark => "prefer-dark",
        Appearance::Light => "prefer-light",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_told_the_appearance_agentwm_draws() {
        assert_eq!(color_scheme(Appearance::Dark), "prefer-dark");
        assert_eq!(color_scheme(Appearance::Light), "prefer-light");
    }

    #[test]
    fn accents_map_to_the_nearest_gnome_one() {
        let accent = |s| gnome_accent(Color::parse(s).unwrap());
        assert_eq!(accent("#7aa2f7"), "blue");
        assert_eq!(accent("#cba6f7"), "purple");
        assert_eq!(accent("#a7c080"), "green");
        assert_eq!(accent("#88c0d0"), "teal");
        assert_eq!(accent("#fe8019"), "orange");
        assert_eq!(accent("#ff0010"), "red");
        assert_eq!(accent("#ff79c6"), "pink");
        assert_eq!(accent("#808080"), "slate");
    }
}
