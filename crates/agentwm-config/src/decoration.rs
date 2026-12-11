use serde::Deserialize;

use crate::Error;

/// How windows look: rounded corners, the ring around them and their shadow.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoration {
    /// Radius of the window corners in logical pixels; 0 keeps them square.
    pub corner_radius: f64,
    /// Opacity of the focused window and of the others, from 0 to 1.
    pub active_opacity: f64,
    pub inactive_opacity: f64,
    /// How much darker windows without focus are drawn, from 0 (not at all) to 1 (black).
    pub dim_inactive: f64,
    pub border: Border,
    pub shadow: Shadow,
}

/// A ring drawn around each window, outside it, in the gap.
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    /// Logical pixels; 0 turns the ring off.
    pub width: f64,
    pub active: Paint,
    pub inactive: Paint,
}

/// A colour, or a gradient between two colours along an angle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    pub from: Color,
    pub to: Color,
    /// Degrees, clockwise from left to right: 0 runs left to right, 90 top to bottom.
    pub angle: f64,
}

impl Paint {
    pub fn solid(color: Color) -> Self {
        Self {
            from: color,
            to: color,
            angle: 0.0,
        }
    }

    pub fn is_clear(&self) -> bool {
        self.from.a == 0.0 && self.to.a == 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub on: bool,
    /// How far the shadow fades out, in logical pixels.
    pub softness: f64,
    /// How much larger than the window the shadow is before it fades.
    pub spread: f64,
    pub offset: (f64, f64),
    pub color: Color,
    pub inactive_color: Color,
}

/// Straight (not premultiplied) RGBA, each from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
    pub fn parse(s: &str) -> Result<Color, String> {
        let hex = s
            .strip_prefix('#')
            .ok_or_else(|| format!("colour {s:?} must start with #"))?;
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| {
                c.to_digit(16)
                    .map(|d| d as u8)
                    .ok_or_else(|| format!("colour {s:?} is not hexadecimal"))
            })
            .collect::<Result<_, _>>()?;
        let channels: Vec<u8> = match digits.len() {
            3 | 4 => digits.iter().map(|d| d * 17).collect(),
            6 | 8 => digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect(),
            _ => return Err(format!("colour {s:?} needs 3, 4, 6 or 8 digits")),
        };
        let f = |i: usize| channels.get(i).map_or(1.0, |c| f32::from(*c) / 255.0);
        Ok(Color {
            r: f(0),
            g: f(1),
            b: f(2),
            a: f(3),
        })
    }

    pub fn premultiplied(self) -> [f32; 4] {
        [self.r * self.a, self.g * self.a, self.b * self.a, self.a]
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawDecoration {
    corner_radius: Option<f64>,
    active_opacity: Option<f64>,
    inactive_opacity: Option<f64>,
    dim_inactive: Option<f64>,
    border: Option<RawBorder>,
    shadow: Option<RawShadow>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawBorder {
    width: Option<f64>,
    gradient: Option<bool>,
    gradient_angle: Option<f64>,
    active: Option<String>,
    inactive: Option<String>,
    active_gradient: Option<RawGradient>,
    inactive_gradient: Option<RawGradient>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct RawGradient {
    from: String,
    to: String,
    #[serde(default)]
    angle: f64,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawShadow {
    off: Option<bool>,
    softness: Option<f64>,
    spread: Option<f64>,
    offset: Option<RawOffset>,
    color: Option<String>,
    inactive_color: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct RawOffset {
    x: f64,
    y: f64,
}

fn color(what: &str, s: Option<String>) -> Result<Color, Error> {
    Color::parse(s.as_deref().unwrap_or("#0000"))
        .map_err(|e| Error(format!("decoration.{what}: {e}")))
}

fn paint(what: &str, solid: Option<String>, gradient: Option<RawGradient>) -> Result<Paint, Error> {
    match gradient {
        Some(g) => {
            let err = |e| Error(format!("decoration.border.{what}_gradient: {e}"));
            Ok(Paint {
                from: Color::parse(&g.from).map_err(err)?,
                to: Color::parse(&g.to).map_err(err)?,
                angle: g.angle,
            })
        }
        None => Ok(Paint::solid(color(&format!("border.{what}"), solid)?)),
    }
}

fn non_negative(what: &str, v: f64) -> Result<f64, Error> {
    if v.is_finite() && v >= 0.0 {
        Ok(v)
    } else {
        Err(Error(format!("decoration.{what} must be 0 or more")))
    }
}

pub(crate) fn merge(
    base: RawDecoration,
    user: RawDecoration,
    theme: &crate::Theme,
) -> Result<Decoration, Error> {
    let (bb, ub) = (
        base.border.unwrap_or_default(),
        user.border.unwrap_or_default(),
    );
    // A colour the user gives replaces the built-in gradient for that state, and the other way
    // round.
    let pick = |u_solid: Option<String>,
                u_grad: Option<RawGradient>,
                b_solid: Option<String>,
                b_grad: Option<RawGradient>| {
        if u_solid.is_some() || u_grad.is_some() {
            (u_solid, u_grad)
        } else {
            (b_solid, b_grad)
        }
    };
    let (active, active_gradient) =
        pick(ub.active, ub.active_gradient, bb.active, bb.active_gradient);
    let (inactive, inactive_gradient) = pick(
        ub.inactive,
        ub.inactive_gradient,
        bb.inactive,
        bb.inactive_gradient,
    );
    let border = Border {
        width: non_negative("border.width", ub.width.or(bb.width).unwrap_or(0.0))?,
        active: if active.is_none() && active_gradient.is_none() {
            if ub.gradient.or(bb.gradient).unwrap_or(false) {
                Paint {
                    from: theme.accent,
                    to: theme.accent2,
                    angle: ub.gradient_angle.or(bb.gradient_angle).unwrap_or(45.0),
                }
            } else {
                Paint::solid(theme.accent)
            }
        } else {
            paint("active", active, active_gradient)?
        },
        inactive: paint("inactive", inactive, inactive_gradient)?,
    };

    let (bs, us) = (
        base.shadow.unwrap_or_default(),
        user.shadow.unwrap_or_default(),
    );
    let offset = us.offset.or(bs.offset).map_or((0.0, 0.0), |o| (o.x, o.y));
    let shadow = Shadow {
        on: !us.off.or(bs.off).unwrap_or(true),
        softness: non_negative(
            "shadow.softness",
            us.softness.or(bs.softness).unwrap_or(0.0),
        )?,
        spread: us.spread.or(bs.spread).unwrap_or(0.0),
        offset,
        color: color("shadow.color", us.color.or(bs.color))?,
        inactive_color: color(
            "shadow.inactive_color",
            us.inactive_color.or(bs.inactive_color),
        )?,
    };

    let share = |what: &str, v: Option<f64>, default: f64| {
        let v = v.unwrap_or(default);
        if (0.0..=1.0).contains(&v) {
            Ok(v)
        } else {
            Err(Error(format!("decoration.{what} must be between 0 and 1")))
        }
    };
    Ok(Decoration {
        active_opacity: share(
            "active_opacity",
            user.active_opacity.or(base.active_opacity),
            1.0,
        )?,
        inactive_opacity: share(
            "inactive_opacity",
            user.inactive_opacity.or(base.inactive_opacity),
            1.0,
        )?,
        dim_inactive: share("dim_inactive", user.dim_inactive.or(base.dim_inactive), 0.0)?,
        corner_radius: non_negative(
            "corner_radius",
            user.corner_radius.or(base.corner_radius).unwrap_or(0.0),
        )?,
        border,
        shadow,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse_in_every_length() {
        let c = |s| Color::parse(s).unwrap();
        assert_eq!(
            c("#fff"),
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0
            }
        );
        assert_eq!(c("#ff000080").a, 128.0 / 255.0);
        let half_green = c("#0f08");
        assert_eq!(
            half_green.premultiplied(),
            [0.0, half_green.a, 0.0, half_green.a]
        );
        assert!(Color::parse("fff").is_err());
        assert!(Color::parse("#ffff0").is_err());
        assert!(Color::parse("#ggg").is_err());
    }

    #[test]
    fn user_settings_merge_over_the_defaults() {
        let d = crate::Config::parse("").unwrap().decoration;
        assert_eq!(d.corner_radius, 10.0);
        assert_eq!(d.border.width, 3.0);
        assert!(d.border.inactive.is_clear() && !d.border.active.is_clear());
        assert!(d.shadow.on);

        let d = crate::Config::parse(
            "[decoration]\ncorner_radius = 0\n[decoration.border]\nactive_gradient = { from = \"#f00\", to = \"#00f\", angle = 90 }\n[decoration.shadow]\noff = true\n",
        )
        .unwrap()
        .decoration;
        assert_eq!(d.corner_radius, 0.0);
        assert_eq!(d.border.active.angle, 90.0);
        assert_eq!(d.border.active.to, Color::parse("#00f").unwrap());
        assert_eq!(d.border.width, 3.0);
        assert!(!d.shadow.on);

        for bad in [
            "[decoration]\ncorner_radius = -1\n",
            "[decoration.border]\nactive = \"blue\"\n",
            "[decoration.shadow]\nsoftness = -3\n",
        ] {
            assert!(crate::Config::parse(bad).is_err(), "{bad}");
        }
    }
}
