use serde::Deserialize;

use crate::Error;

/// The picture behind the windows, and the blurred copy see-through windows show.
#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    /// PNG, JPEG, WebP or JPEG XL file, or a folder of them shown one after another; None
    /// shows the theme's background colour.
    pub image: Option<std::path::PathBuf>,
    /// Seconds each picture of a folder stays.
    pub interval: f64,
    pub fit: Fit,
    /// How strongly see-through windows blur the picture behind them, in logical pixels;
    /// 0 turns blurring off.
    pub blur: f64,
    /// Namespaces of panels and other layer surfaces that show the blurred picture behind them.
    pub blur_layers: Vec<String>,
}

/// How the picture fills a screen of another shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Covers the screen, cutting off what sticks out.
    Fill,
    /// Shows the whole picture, with the background colour around it.
    Fit,
    Stretch,
    /// At its own size in the middle.
    Center,
    Tile,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawBackground {
    image: Option<String>,
    fit: Option<String>,
    blur: Option<f64>,
    blur_layers: Option<Vec<String>>,
    interval: Option<f64>,
}

pub(crate) fn merge(base: RawBackground, user: RawBackground) -> Result<Background, Error> {
    let image = user
        .image
        .or(base.image)
        .filter(|p| !p.is_empty())
        .map(|p| match p.strip_prefix("~/") {
            Some(rest) => std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_default()
                .join(rest),
            None => p.into(),
        });
    let fit = match user.fit.or(base.fit).as_deref() {
        None | Some("fill") => Fit::Fill,
        Some("fit") => Fit::Fit,
        Some("stretch") => Fit::Stretch,
        Some("center") => Fit::Center,
        Some("tile") => Fit::Tile,
        Some(other) => {
            return Err(Error(format!(
                "background.fit: unknown value {other:?} (fill, fit, stretch, center or tile)"
            )));
        }
    };
    let blur = user.blur.or(base.blur).unwrap_or(0.0);
    if !(blur.is_finite() && (0.0..=200.0).contains(&blur)) {
        return Err(Error("background.blur must be between 0 and 200".into()));
    }
    let interval = user.interval.or(base.interval).unwrap_or(60.0);
    if !(interval.is_finite() && (5.0..=86400.0).contains(&interval)) {
        return Err(Error(
            "background.interval must be between 5 and 86400 seconds".into(),
        ));
    }
    Ok(Background {
        image,
        interval,
        fit,
        blur,
        blur_layers: user.blur_layers.or(base.blur_layers).unwrap_or_default(),
    })
}
