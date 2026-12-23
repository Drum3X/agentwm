//! The accent taken from a wallpaper, as Android's Material You does: the most prevalent vivid
//! colour of the picture, found in a hue histogram weighted by saturation. Near-grey,
//! near-black and near-white pixels count for nothing; a picture without any vivid colour
//! gives the system blue.

/// The accent when the wallpaper has no vivid colour.
pub const SYSTEM_BLUE: [f32; 3] = [0.0, 0.478, 1.0];

/// Hue bins of the histogram, 10° each.
const BINS: usize = 36;
/// Below this saturation (HSV) a pixel is grey.
const MIN_SATURATION: f32 = 0.2;
/// Below this value a pixel is black.
const MIN_VALUE: f32 = 0.15;
/// The share of the picture's pixels, weighted, that must be vivid for a colour to count.
const MIN_SHARE: f32 = 0.01;

/// The most prevalent vivid colour of `pixels` (sRGB bytes), or None if there is none.
pub fn dominant(pixels: impl IntoIterator<Item = [u8; 3]>) -> Option<[f32; 3]> {
    let mut weight = [0.0f32; BINS];
    let mut sum = [[0.0f32; 3]; BINS];
    let mut count = 0usize;
    for p in pixels {
        count += 1;
        let c = p.map(|v| f32::from(v) / 255.0);
        let max = c[0].max(c[1]).max(c[2]);
        let min = c[0].min(c[1]).min(c[2]);
        let delta = max - min;
        if max < MIN_VALUE || max <= 0.0 || delta / max < MIN_SATURATION {
            continue;
        }
        let hue = if max == c[0] {
            60.0 * ((c[1] - c[2]) / delta).rem_euclid(6.0)
        } else if max == c[1] {
            60.0 * ((c[2] - c[0]) / delta + 2.0)
        } else {
            60.0 * ((c[0] - c[1]) / delta + 4.0)
        };
        let bin = ((hue / 360.0 * BINS as f32) as usize).min(BINS - 1);
        let w = delta / max;
        weight[bin] += w;
        for i in 0..3 {
            sum[bin][i] += c[i] * w;
        }
    }
    let total: f32 = weight.iter().sum();
    if count == 0 || total < MIN_SHARE * count as f32 {
        return None;
    }
    // A hue band split over two bins still wins: each bin is judged with its neighbours.
    let near = |b: usize| weight[(b + BINS - 1) % BINS] + weight[b] + weight[(b + 1) % BINS];
    let best = (0..BINS).max_by(|a, b| near(*a).total_cmp(&near(*b)))?;
    let mut w = 0.0;
    let mut rgb = [0.0; 3];
    for b in [(best + BINS - 1) % BINS, best, (best + 1) % BINS] {
        w += weight[b];
        for i in 0..3 {
            rgb[i] += sum[b][i];
        }
    }
    (w > 0.0).then(|| rgb.map(|v| v / w))
}

/// The accent for a wallpaper: its dominant colour, or the system blue.
pub fn accent_of(pixels: impl IntoIterator<Item = [u8; 3]>) -> [f32; 3] {
    dominant(pixels).unwrap_or(SYSTEM_BLUE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue_of(c: [f32; 3]) -> f32 {
        let max = c[0].max(c[1]).max(c[2]);
        let min = c[0].min(c[1]).min(c[2]);
        let d = max - min;
        if max == c[0] {
            60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
        } else if max == c[1] {
            60.0 * ((c[2] - c[0]) / d + 2.0)
        } else {
            60.0 * ((c[0] - c[1]) / d + 4.0)
        }
    }

    #[test]
    fn a_mostly_blue_picture_with_some_red_gives_blue() {
        let px = (0..1000).map(|i| {
            if i % 10 < 7 {
                [30, 80, 220]
            } else {
                [230, 30, 30]
            }
        });
        let c = dominant(px).unwrap();
        assert!(c[2] > 0.8 && c[0] < 0.2, "{c:?}");
    }

    #[test]
    fn grey_black_and_white_fall_back_to_the_system_blue() {
        let px = (0..3000u32).map(|i| match i % 3 {
            0 => [128, 128, 130],
            1 => [5, 5, 8],
            _ => [250, 250, 250],
        });
        assert_eq!(dominant(px.clone()), None);
        assert_eq!(accent_of(px), SYSTEM_BLUE);
        assert_eq!(accent_of([]), SYSTEM_BLUE);
    }

    #[test]
    fn grey_does_not_outweigh_a_smaller_vivid_part() {
        let px = (0..1000).map(|i| {
            if i < 900 {
                [120, 120, 120]
            } else {
                [240, 140, 20]
            }
        });
        let c = dominant(px).unwrap();
        assert!((20.0..45.0).contains(&hue_of(c)), "{c:?}");
    }

    #[test]
    fn a_colourful_gradient_gives_its_largest_band() {
        // Red to yellow over 20%, green to cyan over 50%, blue to violet over 30%, each a
        // smooth gradient within its band.
        let px = (0..1000).map(|i| {
            let (from, to, t) = if i < 200 {
                ([220.0, 20.0, 20.0], [220.0, 200.0, 20.0], i as f32 / 200.0)
            } else if i < 700 {
                (
                    [20.0, 200.0, 40.0],
                    [20.0, 200.0, 110.0],
                    (i - 200) as f32 / 500.0,
                )
            } else {
                (
                    [30.0, 40.0, 220.0],
                    [140.0, 30.0, 220.0],
                    (i - 700) as f32 / 300.0,
                )
            };
            [0, 1, 2].map(|k| (from[k] + (to[k] - from[k]) * t) as u8)
        });
        let c = dominant(px).unwrap();
        let h = hue_of(c);
        assert!((110.0..160.0).contains(&h), "{c:?} hue {h}");
    }
}
