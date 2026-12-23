//! Text shaped to a width.

use super::*;

/// `text` shaped to fit `max_w` wide, with an ellipsis where it was cut.
pub fn shape_truncated(fonts: &mut Fonts, text: &str, style: &Style, max_w: f32) -> Run {
    let full = fonts.shape(text, style);
    if full.width <= max_w || max_w <= 12.0 {
        return full;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut s: String = chars[..mid].iter().collect();
        s.push('…');
        if fonts.shape(&s, style).width <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut s: String = chars[..lo].iter().collect();
    s.push('…');
    fonts.shape(&s, style)
}

pub(crate) fn wrap_lines(fonts: &mut Fonts, text: &str, style: &Style, max_w: f32) -> Vec<Run> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && fonts.shape(&candidate, style).width > max_w {
            lines.push(fonts.shape(&cur, style));
            cur = word.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        lines.push(fonts.shape(&cur, style));
    }
    lines
}
