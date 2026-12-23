//! Helpers that measure screenshots and frames.

use std::path::Path;

use crate::support::Image;

pub(crate) fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

pub(crate) fn reddish([r, g, b]: [u8; 3]) -> bool {
    r > 100 && g < 80 && b < 80
}

/// A binary PPM picture: width, height and RGB rows.
pub(crate) fn read_ppm(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    let mut fields = Vec::new();
    let mut at = 0;
    while fields.len() < 4 {
        while bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        fields.push(String::from_utf8_lossy(&bytes[start..at]).to_string());
    }
    let (w, h): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let data = bytes.get(at + 1..at + 1 + w * h * 3)?.to_vec();
    Some((w, h, data))
}

pub(crate) fn wallpaper(name: &str, colour: impl Fn(u32, u32) -> [u8; 3]) -> std::path::PathBuf {
    let (w, h) = (1280u32, 720u32);
    let path = std::env::temp_dir().join(format!("agentwm-{name}-{}.png", std::process::id()));
    let file = std::fs::File::create(&path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::NoCompression);
    let mut data = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            data.extend_from_slice(&colour(x, y));
        }
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
    path
}

/// How many red pixels lie in the band at the top of the screen where the island is.
pub(crate) fn island_red(shot: &Image) -> usize {
    let mut n = 0;
    for y in 8..48 {
        for x in 300..980 {
            n += usize::from(reddish(shot.rgb(x, y)));
        }
    }
    n
}
