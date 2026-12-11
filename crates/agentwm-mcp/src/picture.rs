//! Screenshots: cutting a window out of a screen image and making it smaller.

use std::io::Cursor;

/// An RGB image.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Picture {
    pub fn decode_png(bytes: &[u8]) -> Result<Picture, String> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut buf = vec![0; reader.output_buffer_size().ok_or("image too large")?];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let channels = info.color_type.samples();
        let rgb = buf[..info.buffer_size()]
            .chunks_exact(channels)
            .flat_map(|px| match channels {
                1 | 2 => [px[0], px[0], px[0]],
                _ => [px[0], px[1], px[2]],
            })
            .collect();
        Ok(Picture {
            width: info.width,
            height: info.height,
            rgb,
        })
    }

    pub fn encode_png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("writing to memory");
        writer
            .write_image_data(&self.rgb)
            .expect("the buffer matches the size");
        writer.finish().expect("writing to memory");
        out
    }

    /// The part inside the rectangle, clipped to the image.
    pub fn crop(&self, x: i64, y: i64, width: i64, height: i64) -> Picture {
        let x0 = x.clamp(0, self.width as i64) as u32;
        let y0 = y.clamp(0, self.height as i64) as u32;
        let x1 = (x + width).clamp(0, self.width as i64) as u32;
        let y1 = (y + height).clamp(0, self.height as i64) as u32;
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for row in y0..y1 {
            let start = ((row * self.width + x0) * 3) as usize;
            rgb.extend_from_slice(&self.rgb[start..start + (w * 3) as usize]);
        }
        Picture {
            width: w,
            height: h,
            rgb,
        }
    }

    /// Shrinks the image to at most `max_width` × `max_height`, keeping its shape; each new
    /// pixel is the average of the pixels it covers.
    pub fn fit(&self, max_width: u32, max_height: u32) -> Picture {
        let ratio = (max_width as f64 / self.width.max(1) as f64)
            .min(max_height as f64 / self.height.max(1) as f64);
        if ratio >= 1.0 {
            return self.clone();
        }
        let width = ((self.width as f64 * ratio).round() as u32).max(1);
        let height = ((self.height as f64 * ratio).round() as u32).max(1);
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            let sy0 = y * self.height / height;
            let sy1 = ((y + 1) * self.height / height).max(sy0 + 1);
            for x in 0..width {
                let sx0 = x * self.width / width;
                let sx1 = ((x + 1) * self.width / width).max(sx0 + 1);
                let mut sum = [0u64; 3];
                for sy in sy0..sy1 {
                    for sx in sx0..sx1 {
                        let i = ((sy * self.width + sx) * 3) as usize;
                        for (s, v) in sum.iter_mut().zip(&self.rgb[i..i + 3]) {
                            *s += *v as u64;
                        }
                    }
                }
                let n = ((sy1 - sy0) * (sx1 - sx0)) as u64;
                rgb.extend(sum.iter().map(|s| (s / n) as u8));
            }
        }
        Picture { width, height, rgb }
    }
}

/// A rectangle in image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    fn right(&self) -> u32 {
        self.x + self.width
    }

    fn bottom(&self) -> u32 {
        self.y + self.height
    }

    pub fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    pub fn union(&self, other: &Region) -> Region {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Region {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    /// Whether the two come within `gap` pixels of each other.
    fn near(&self, other: &Region, gap: u32) -> bool {
        self.x <= other.right() + gap
            && other.x <= self.right() + gap
            && self.y <= other.bottom() + gap
            && other.y <= self.bottom() + gap
    }
}

/// Where `new` differs from `old`, as rectangles that do not come within `tile` pixels of each
/// other. The images are compared in square tiles of `tile` pixels, so a rectangle covers whole
/// tiles (clipped to the image). Images of different sizes differ everywhere.
pub fn changes(old: &Picture, new: &Picture, tile: u32) -> Vec<Region> {
    if (old.width, old.height) != (new.width, new.height) {
        let whole = Region {
            x: 0,
            y: 0,
            width: new.width,
            height: new.height,
        };
        return if whole.area() == 0 {
            vec![]
        } else {
            vec![whole]
        };
    }
    let tile = tile.max(1);
    let row_bytes = new.width as usize * 3;
    let mut merged: Vec<Region> = Vec::new();
    for ty in (0..new.height).step_by(tile as usize) {
        let th = tile.min(new.height - ty);
        for tx in (0..new.width).step_by(tile as usize) {
            let tw = tile.min(new.width - tx);
            let differs = (ty..ty + th).any(|y| {
                let start = y as usize * row_bytes + tx as usize * 3;
                let end = start + tw as usize * 3;
                old.rgb[start..end] != new.rgb[start..end]
            });
            if !differs {
                continue;
            }
            let mut region = Region {
                x: tx,
                y: ty,
                width: tw,
                height: th,
            };
            while let Some(i) = merged.iter().position(|m| m.near(&region, tile)) {
                region = region.union(&merged.swap_remove(i));
            }
            merged.push(region);
        }
    }
    merged.sort_by_key(|r| (r.y, r.x));
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Picture {
        let rgb = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| f(x, y))
            .collect();
        Picture { width, height, rgb }
    }

    fn at(p: &Picture, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * p.width + x) * 3) as usize;
        [p.rgb[i], p.rgb[i + 1], p.rgb[i + 2]]
    }

    #[test]
    fn png_round_trip() {
        let p = picture(7, 5, |x, y| [x as u8 * 30, y as u8 * 40, 200]);
        assert_eq!(Picture::decode_png(&p.encode_png()).unwrap(), p);
        assert!(Picture::decode_png(b"not a png").is_err());
    }

    #[test]
    fn crop_keeps_the_rectangle_and_clips() {
        let p = picture(10, 10, |x, y| [x as u8, y as u8, 0]);
        let c = p.crop(2, 3, 4, 5);
        assert_eq!((c.width, c.height), (4, 5));
        assert_eq!(at(&c, 0, 0), [2, 3, 0]);
        assert_eq!(at(&c, 3, 4), [5, 7, 0]);
        let c = p.crop(-3, 8, 5, 10);
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(at(&c, 0, 0), [0, 8, 0]);
        let c = p.crop(20, 20, 5, 5);
        assert_eq!((c.width, c.height), (0, 0));
    }

    #[test]
    fn fit_shrinks_and_averages() {
        let p = picture(8, 4, |x, _| {
            if x % 2 == 0 {
                [0, 0, 0]
            } else {
                [200, 100, 50]
            }
        });
        let f = p.fit(4, 100);
        assert_eq!((f.width, f.height), (4, 2));
        assert!(f.rgb.chunks(3).all(|px| px == [100, 50, 25]));
        assert_eq!(p.fit(100, 100), p);
        let f = p.fit(100, 1);
        assert_eq!((f.width, f.height), (2, 1));
    }

    #[test]
    fn changes_finds_separate_spots_and_joins_close_ones() {
        let old = picture(100, 60, |_, _| [10, 10, 10]);
        assert!(changes(&old, &old, 8).is_empty());
        let mut new = old.clone();
        for (x, y) in [(3, 3), (99, 59), (40, 20), (50, 20)] {
            new.rgb[((y * 100 + x) * 3) as usize] = 255;
        }
        let r = |x, y, width, height| Region {
            x,
            y,
            width,
            height,
        };
        assert_eq!(
            changes(&old, &new, 8),
            [r(0, 0, 8, 8), r(40, 16, 16, 8), r(96, 56, 4, 4)]
        );
        let resized = picture(50, 60, |_, _| [10, 10, 10]);
        assert_eq!(changes(&resized, &new, 8), [r(0, 0, 100, 60)]);
    }

    #[test]
    fn changes_cover_every_changed_pixel_and_stay_apart() {
        let mut seed = 7u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        for _ in 0..300 {
            let (w, h) = (1 + next() % 90, 1 + next() % 70);
            let old = picture(w, h, |_, _| [0, 0, 0]);
            let mut new = old.clone();
            for _ in 0..next() % 12 {
                let (x, y) = (next() % w, next() % h);
                new.rgb[((y * w + x) * 3 + next() % 3) as usize] = 1;
            }
            let tile = 1 + next() % 16;
            let found = changes(&old, &new, tile);
            for y in 0..h {
                for x in 0..w {
                    if at(&old, x, y) != at(&new, x, y) {
                        assert!(
                            found
                                .iter()
                                .any(|r| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
                        );
                    }
                }
            }
            for (i, a) in found.iter().enumerate() {
                assert!(a.right() <= w && a.bottom() <= h);
                for b in &found[i + 1..] {
                    assert!(!a.near(b, tile), "{a:?} {b:?} tile {tile}");
                }
            }
        }
    }
}
