//! The icons the kit's components show: Hugeicons' free set (github.com/hugeicons/hugeicons,
//! @hugeicons/core-free-icons 4.5.0, MIT, see icons/LICENSE), as 24x24 SVG drawn in a colour.

use std::collections::HashMap;

/// An icon of the set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    AlarmClock,
    Archive,
    ArrowLeft,
    ArrowRight,
    Bell,
    BellOff,
    ChevronDown,
    Clock,
    Close,
    Cloud,
    Copy,
    Delete,
    Download,
    Ellipsis,
    Flag,
    Folder,
    Grid,
    Heart,
    MailOpen,
    Moon,
    Navigation,
    Pencil,
    Plus,
    RotateCcw,
    Search,
    Share,
    Sunrise,
    Tag,
    Users,
    Zap,
}

impl Icon {
    fn svg(self) -> &'static str {
        match self {
            Icon::AlarmClock => include_str!("../icons/alarm-clock.svg"),
            Icon::Archive => include_str!("../icons/archive.svg"),
            Icon::ArrowLeft => include_str!("../icons/arrow-left-02.svg"),
            Icon::ArrowRight => include_str!("../icons/arrow-right-02.svg"),
            Icon::Bell => include_str!("../icons/bell.svg"),
            Icon::BellOff => include_str!("../icons/bell-off.svg"),
            Icon::ChevronDown => include_str!("../icons/arrow-down-01.svg"),
            Icon::Clock => include_str!("../icons/clock-01.svg"),
            Icon::Close => include_str!("../icons/cancel-01.svg"),
            Icon::Cloud => include_str!("../icons/cloud.svg"),
            Icon::Copy => include_str!("../icons/copy.svg"),
            Icon::Delete => include_str!("../icons/delete-02.svg"),
            Icon::Download => include_str!("../icons/download-01.svg"),
            Icon::Ellipsis => include_str!("../icons/ellipsis.svg"),
            Icon::Flag => include_str!("../icons/flag-02.svg"),
            Icon::Folder => include_str!("../icons/folder-01.svg"),
            Icon::Grid => include_str!("../icons/layout-grid.svg"),
            Icon::Heart => include_str!("../icons/heart.svg"),
            Icon::MailOpen => include_str!("../icons/mail-open.svg"),
            Icon::Moon => include_str!("../icons/moon-02.svg"),
            Icon::Navigation => include_str!("../icons/navigation.svg"),
            Icon::Pencil => include_str!("../icons/pencil.svg"),
            Icon::Plus => include_str!("../icons/plus.svg"),
            Icon::RotateCcw => include_str!("../icons/rotate-ccw.svg"),
            Icon::Search => include_str!("../icons/search-01.svg"),
            Icon::Share => include_str!("../icons/share-08.svg"),
            Icon::Sunrise => include_str!("../icons/sunrise.svg"),
            Icon::Tag => include_str!("../icons/tag-01.svg"),
            Icon::Users => include_str!("../icons/users.svg"),
            Icon::Zap => include_str!("../icons/zap.svg"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    icon: Icon,
    pixels: u32,
    colour: [u8; 3],
    filled: bool,
}

/// An icon drawn: its side in device pixels and its premultiplied pixels.
type Drawn = (u32, Vec<[f32; 4]>);

/// Icons drawn so far, as premultiplied RGBA coverage of their own size.
#[derive(Default)]
pub struct Icons {
    drawn: HashMap<Key, Option<Drawn>>,
}

impl Icons {
    /// Draws `icon`, `size` logical px square with its corner at (`x`, `y`), into `layer`
    /// (premultiplied RGBA, `width` device pixels a row) at `scale`; `filled` fills its shapes
    /// as well, as the kit's `fill-current` does.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        icon: Icon,
        x: f32,
        y: f32,
        size: f32,
        colour: [f32; 3],
        filled: bool,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        self.paint_alpha(icon, x, y, size, colour, 1.0, filled, scale, layer, width);
    }

    /// As [`paint`], multiplied by `alpha` (0 to 1).
    #[allow(clippy::too_many_arguments)]
    pub fn paint_alpha(
        &mut self,
        icon: Icon,
        x: f32,
        y: f32,
        size: f32,
        colour: [f32; 3],
        alpha: f32,
        filled: bool,
        scale: f32,
        layer: &mut [[f32; 4]],
        width: usize,
    ) {
        let alpha = alpha.clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        let pixels = (size * scale).round().max(1.0) as u32;
        let key = Key {
            icon,
            pixels,
            colour: colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8),
            filled,
        };
        let drawn = self.drawn.entry(key).or_insert_with(|| draw(key));
        let Some((side, pixels)) = drawn else {
            return;
        };
        let (ox, oy) = ((x * scale).round() as i64, (y * scale).round() as i64);
        let height = layer.len() / width.max(1);
        for row in 0..*side as i64 {
            for col in 0..*side as i64 {
                let (tx, ty) = (ox + col, oy + row);
                if tx < 0 || ty < 0 || tx as usize >= width || ty as usize >= height {
                    continue;
                }
                let raw = pixels[(row * *side as i64 + col) as usize];
                if raw[3] <= 0.0 {
                    continue;
                }
                let s = raw.map(|v| v * alpha);
                let p = &mut layer[ty as usize * width + tx as usize];
                for i in 0..4 {
                    p[i] = s[i] + p[i] * (1.0 - s[3]);
                }
            }
        }
    }
}

fn draw(key: Key) -> Option<Drawn> {
    let [r, g, b] = key.colour;
    let hex = format!("#{r:02x}{g:02x}{b:02x}");
    let mut svg = key.icon.svg().replace("currentColor", &hex);
    if key.filled {
        svg = svg
            .replace("<path ", &format!("<path fill=\"{hex}\" "))
            .replace("<circle ", &format!("<circle fill=\"{hex}\" "));
    }
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(key.pixels, key.pixels)?;
    let k = key.pixels as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .data()
        .chunks_exact(4)
        .map(|p| [0, 1, 2, 3].map(|i| p[i] as f32 / 255.0))
        .collect();
    Some((key.pixels, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_in_its_colour_and_a_filled_one_covers_more() {
        let all = [
            Icon::AlarmClock,
            Icon::Archive,
            Icon::ArrowLeft,
            Icon::ArrowRight,
            Icon::Bell,
            Icon::BellOff,
            Icon::ChevronDown,
            Icon::Clock,
            Icon::Close,
            Icon::Cloud,
            Icon::Copy,
            Icon::Delete,
            Icon::Download,
            Icon::Ellipsis,
            Icon::Flag,
            Icon::Folder,
            Icon::Grid,
            Icon::Heart,
            Icon::MailOpen,
            Icon::Moon,
            Icon::Navigation,
            Icon::Pencil,
            Icon::Plus,
            Icon::RotateCcw,
            Icon::Search,
            Icon::Share,
            Icon::Sunrise,
            Icon::Tag,
            Icon::Users,
            Icon::Zap,
        ];
        let mut icons = Icons::default();
        let ink = |icon, filled| {
            let mut layer = vec![[0.0f32; 4]; 48 * 48];
            Icons::default().paint(
                icon,
                4.0,
                4.0,
                16.0,
                [1.0, 0.0, 0.0],
                filled,
                2.0,
                &mut layer,
                48,
            );
            assert!(
                layer.iter().all(|p| p[1] == 0.0 && p[2] == 0.0),
                "{icon:?} in red"
            );
            layer.iter().map(|p| p[3]).sum::<f32>()
        };
        for icon in all {
            assert!(ink(icon, false) > 10.0, "{icon:?} draws");
        }
        assert!(ink(Icon::Cloud, true) > ink(Icon::Cloud, false) * 2.0);
        let mut layer = vec![[0.0f32; 4]; 10 * 10];
        icons.paint(
            Icon::Plus,
            -100.0,
            0.0,
            16.0,
            [1.0; 3],
            false,
            1.0,
            &mut layer,
            10,
        );
        assert!(
            layer.iter().all(|p| p[3] == 0.0),
            "off the layer draws nothing"
        );
    }
}
