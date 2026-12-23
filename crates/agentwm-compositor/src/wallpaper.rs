//! The wallpaper: a picture behind the windows of every screen, made to the screen's size in a
//! thread of its own, and a smaller blurred copy that see-through windows show behind them.
//! Tiled windows have nothing but the wallpaper behind them, so the copy is blurred once, when
//! the picture or the screen changes, instead of on every frame.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use agentwm_config::Fit;
use image::{RgbaImage, imageops};
use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    output::Output,
    reexports::calloop::{
        RegistrationToken,
        channel::{Event, Sender, channel},
        timer::{TimeoutAction, Timer},
    },
    utils::Transform,
};

use crate::state::State;

/// The blurred copy is made this many times smaller than the screen: blurring needs no detail,
/// and the GPU spreads it back out smoothly.
const BLUR_SHRINK: u32 = 4;
/// The side of the small copy the accent is found on.
const ACCENT_SIZE: u32 = 96;

#[derive(Debug, Clone, PartialEq)]
struct Key {
    path: PathBuf,
    fit: Fit,
    size: (u32, u32),
    /// Blur strength in the copy's own pixels, rounded; 0 for no copy.
    blur: u32,
}

/// A wallpaper ready to draw on one screen.
#[derive(Clone)]
pub struct Shown {
    pub image: MemoryRenderBuffer,
    /// The picture before it, while it fades out.
    pub fading: Option<Fading>,
    /// The blurred copy, `BLUR_SHRINK` times smaller.
    pub blurred: Option<MemoryRenderBuffer>,
    /// Its size in pixels.
    pub blurred_size: (f64, f64),
}

/// How long one picture of a slideshow takes to fade into the next.
const FADE: Duration = Duration::from_millis(1200);

/// A picture fading out under the one that replaced it.
#[derive(Clone)]
pub struct Fading {
    pub image: MemoryRenderBuffer,
    since: Instant,
}

impl Fading {
    /// How far the new picture has come in, 0 to 1, eased.
    pub fn progress(&self) -> f32 {
        let t = (self.since.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

impl Shown {
    pub const BLUR_SHRINK: f64 = BLUR_SHRINK as f64;
}

struct Made {
    output: String,
    key: Key,
    /// The picture, its blurred copy and its dominant colour.
    result: Result<(RgbaImage, Option<RgbaImage>, [f32; 3]), String>,
}

#[derive(Default)]
pub struct Wallpapers {
    shown: HashMap<String, (Key, Shown)>,
    /// What each screen's thread is making.
    asked: HashMap<String, Key>,
    /// What could not be made for each screen; not tried again until the settings change.
    failed: HashMap<String, Key>,
    send: Option<Sender<Made>>,
    slides: Slides,
    /// The accent the picture shown gives: its dominant colour, or the system blue.
    accent: Option<[f32; 3]>,
}

/// The pictures of a folder shown one after another.
#[derive(Default)]
struct Slides {
    folder: Option<PathBuf>,
    interval: f64,
    /// Its pictures in a shuffled order, and which one is shown.
    order: Vec<PathBuf>,
    at: usize,
    timer: Option<RegistrationToken>,
    seed: u64,
}

impl Slides {
    fn shuffle(&mut self) {
        for i in (1..self.order.len()).rev() {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            self.order.swap(i, (self.seed % (i as u64 + 1)) as usize);
        }
    }
}

/// The pictures in `folder`, by name.
fn pictures(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["png", "jpg", "jpeg", "webp", "jxl"].contains(&e.to_ascii_lowercase().as_str())
            })
        })
        .collect();
    found.sort();
    found
}

impl State {
    /// The wallpaper of `output` as far as it is made. Asks for a new one when the settings or
    /// the screen changed; until it is ready the one before stays.
    pub fn wallpaper(&mut self, output: &Output) -> Option<Shown> {
        let name = output.name();
        let Some(path) = self.picture_now() else {
            self.wallpapers.shown.remove(&name);
            return None;
        };
        let mode = output
            .current_transform()
            .transform_size(output.current_mode()?.size);
        let scale = output.current_scale().fractional_scale();
        let size = (mode.w.max(1) as u32, mode.h.max(1) as u32);
        let blur = (self.config.background.blur * scale / BLUR_SHRINK as f64).round() as u32;
        let key = Key {
            path,
            fit: self.config.background.fit,
            size,
            blur,
        };
        let current = self.wallpapers.shown.get(&name);
        if current.is_none_or(|(k, _)| *k != key)
            && self.wallpapers.asked.get(&name) != Some(&key)
            && self.wallpapers.failed.get(&name) != Some(&key)
        {
            self.ask_wallpaper(name.clone(), key);
        }
        self.wallpapers.shown.get(&name).map(|(_, s)| s.clone())
    }

    /// The picture to show now: the one set, or a folder's current one, starting the folder's
    /// slideshow when it is new.
    fn picture_now(&mut self) -> Option<PathBuf> {
        let Some(image) = self.config.background.image.clone() else {
            self.stop_slides();
            return None;
        };
        let interval = self.config.background.interval;
        let slides = &self.wallpapers.slides;
        if slides.folder.as_ref() == Some(&image) && slides.interval == interval {
            return slides.order.get(slides.at).cloned();
        }
        if !image.is_dir() {
            self.stop_slides();
            return Some(image);
        }
        self.stop_slides();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64)
            | 1;
        let order = pictures(&image);
        let timer = Timer::from_duration(Duration::from_secs_f64(interval));
        let token = self
            .loop_handle
            .insert_source(timer, |_, _, state| {
                state.next_slide();
                TimeoutAction::ToDuration(Duration::from_secs_f64(state.config.background.interval))
            })
            .map_err(|e| tracing::warn!("cannot change the wallpaper over time: {e}"))
            .ok();
        let slides = &mut self.wallpapers.slides;
        *slides = Slides {
            folder: Some(image),
            interval,
            order,
            at: 0,
            timer: token,
            seed,
        };
        slides.shuffle();
        slides.order.first().cloned()
    }

    fn stop_slides(&mut self) {
        if let Some(token) = self.wallpapers.slides.timer.take() {
            self.loop_handle.remove(token);
        }
        self.wallpapers.slides.folder = None;
    }

    /// On to the next picture of the folder, shuffled again (and read again, for pictures put
    /// in it since) once all were shown.
    fn next_slide(&mut self) {
        let slides = &mut self.wallpapers.slides;
        slides.at += 1;
        if slides.at >= slides.order.len() {
            if let Some(folder) = &slides.folder {
                slides.order = pictures(folder);
            }
            slides.shuffle();
            slides.at = 0;
        }
        self.redraw_requested = true;
    }

    /// The theme's accent: the user's own `theme.accent` if they set one; else, with a
    /// wallpaper, its dominant colour (the system blue if it has no vivid colour); else the
    /// preset's.
    pub fn accent(&self) -> [f32; 3] {
        let own = &self.config.theme;
        let c = own.accent;
        match self.wallpapers.accent {
            Some(a) if !own.accent_own && self.config.background.image.is_some() => a,
            _ => [c.r, c.g, c.b],
        }
    }

    /// The wallpaper's accent changed: the glass programs, agentwm's own UI and what programs
    /// are told take it.
    fn accent_changed(&mut self) {
        self.tell_theme();
        self.apply_accent_setting();
        self.redraw_requested = true;
    }

    /// Whether a wallpaper is fading into the next.
    pub fn wallpaper_fading(&self) -> bool {
        self.wallpapers
            .shown
            .values()
            .any(|(_, s)| s.fading.as_ref().is_some_and(|f| f.progress() < 1.0))
    }

    fn ask_wallpaper(&mut self, output: String, key: Key) {
        if self.wallpapers.send.is_none() {
            let (send, receive) = channel::<Made>();
            let inserted = self.loop_handle.insert_source(receive, |event, _, state| {
                if let Event::Msg(made) = event {
                    state.wallpaper_made(made);
                }
            });
            if let Err(e) = inserted {
                tracing::warn!("cannot show a wallpaper: {e}");
                return;
            }
            self.wallpapers.send = Some(send);
        }
        let Some(send) = self.wallpapers.send.clone() else {
            return;
        };
        self.wallpapers.asked.insert(output.clone(), key.clone());
        std::thread::spawn(move || {
            let result = make(&key);
            let _ = send.send(Made {
                output,
                key,
                result,
            });
        });
    }

    fn wallpaper_made(&mut self, made: Made) {
        if self.wallpapers.asked.get(&made.output) != Some(&made.key) {
            return;
        }
        self.wallpapers.asked.remove(&made.output);
        match made.result {
            Ok((image, blurred, accent)) => {
                if self.wallpapers.accent != Some(accent) {
                    self.wallpapers.accent = Some(accent);
                    self.accent_changed();
                }
                self.wallpapers.failed.remove(&made.output);
                let before = self
                    .wallpapers
                    .shown
                    .get(&made.output)
                    .filter(|(k, _)| k.path != made.key.path)
                    .map(|(_, s)| s.image.clone());
                let shown = Shown {
                    fading: before.map(|image| Fading {
                        image,
                        since: Instant::now(),
                    }),
                    image: buffer(&image),
                    blurred: blurred.as_ref().map(buffer),
                    blurred_size: blurred.as_ref().map_or((0.0, 0.0), |b| {
                        (f64::from(b.width()), f64::from(b.height()))
                    }),
                };
                self.wallpapers.shown.insert(made.output, (made.key, shown));
            }
            Err(e) => {
                tracing::warn!("cannot show the wallpaper: {e}");
                self.show_notice(
                    crate::notice::NoticeKind::Error,
                    format!("Duvar kağıdı açılamadı:\n{e}"),
                );
                self.wallpapers.shown.remove(&made.output);
                self.wallpapers.failed.insert(made.output, made.key);
            }
        }
        self.redraw_requested = true;
    }
}

fn buffer(image: &RgbaImage) -> MemoryRenderBuffer {
    MemoryRenderBuffer::from_slice(
        image.as_raw(),
        Fourcc::Abgr8888,
        (image.width() as i32, image.height() as i32),
        1,
        Transform::Normal,
        None,
    )
}

fn make(key: &Key) -> Result<(RgbaImage, Option<RgbaImage>, [f32; 3]), String> {
    let picture = read(&key.path).map_err(|e| format!("{}: {e}", key.path.display()))?;
    let accent = accent_of(&picture);
    let mut screen = place(&picture, key.fit, key.size);
    premultiply(&mut screen);
    let blurred = (key.blur > 0).then(|| {
        let (w, h) = key.size;
        let small = imageops::resize(
            &screen,
            (w / BLUR_SHRINK).max(1),
            (h / BLUR_SHRINK).max(1),
            imageops::FilterType::Triangle,
        );
        imageops::fast_blur(&small, key.blur as f32)
    });
    Ok((screen, blurred, accent))
}

/// The accent `picture` gives (`agentwm_gfx::accent`), found on a small copy of it; clear
/// pixels count for nothing.
fn accent_of(picture: &RgbaImage) -> [f32; 3] {
    let small = imageops::thumbnail(picture, ACCENT_SIZE, ACCENT_SIZE);
    agentwm_gfx::accent::accent_of(
        small
            .pixels()
            .filter(|p| p[3] > 127)
            .map(|p| [p[0], p[1], p[2]]),
    )
}

/// A PNG, JPEG, WebP or JPEG XL (GNOME's own wallpapers) picture.
fn read(path: &std::path::Path) -> Result<RgbaImage, String> {
    let is_jxl = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("jxl"));
    if is_jxl {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let decoder = jxl_oxide::integration::JxlDecoder::new(std::io::BufReader::new(file))
            .map_err(|e| e.to_string())?;
        return image::DynamicImage::from_decoder(decoder)
            .map(|i| i.to_rgba8())
            .map_err(|e| e.to_string());
    }
    image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map(|i| i.to_rgba8())
        .map_err(|e| e.to_string())
}

/// The picture laid out on a screen of `(w, h)` pixels; uncovered parts stay clear.
fn place(picture: &RgbaImage, fit: Fit, (w, h): (u32, u32)) -> RgbaImage {
    let (pw, ph) = (
        picture.width().max(1) as f64,
        picture.height().max(1) as f64,
    );
    let resized = |s: f64| {
        imageops::resize(
            picture,
            ((pw * s).round() as u32).max(1),
            ((ph * s).round() as u32).max(1),
            imageops::FilterType::CatmullRom,
        )
    };
    let centred = |img: &RgbaImage| {
        let mut canvas = RgbaImage::new(w, h);
        let x = (i64::from(w) - i64::from(img.width())) / 2;
        let y = (i64::from(h) - i64::from(img.height())) / 2;
        imageops::overlay(&mut canvas, img, x, y);
        canvas
    };
    match fit {
        Fit::Stretch => imageops::resize(picture, w, h, imageops::FilterType::CatmullRom),
        Fit::Fill => centred(&resized((w as f64 / pw).max(h as f64 / ph))),
        Fit::Fit => centred(&resized((w as f64 / pw).min(h as f64 / ph))),
        Fit::Center => centred(picture),
        Fit::Tile => {
            let mut canvas = RgbaImage::new(w, h);
            for y in (0..h).step_by(picture.height().max(1) as usize) {
                for x in (0..w).step_by(picture.width().max(1) as usize) {
                    imageops::replace(&mut canvas, picture, i64::from(x), i64::from(y));
                }
            }
            canvas
        }
    }
}

/// GL draws textures as premultiplied alpha.
pub(crate) fn premultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut() {
        let a = u16::from(p[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    fn picture() -> RgbaImage {
        // 4x2: left half red, right half blue.
        RgbaImage::from_fn(4, 2, |x, _| {
            if x < 2 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        })
    }

    #[test]
    fn pictures_fill_fit_and_tile_screens() {
        // A square screen: fill cuts the sides off, fit leaves bands clear.
        let fill = place(&picture(), Fit::Fill, (8, 8));
        assert_eq!(fill.dimensions(), (8, 8));
        assert_eq!(fill.get_pixel(0, 4).0, [255, 0, 0, 255]);
        assert_eq!(fill.get_pixel(7, 4).0, [0, 0, 255, 255]);
        let fit = place(&picture(), Fit::Fit, (8, 8));
        assert_eq!(fit.get_pixel(4, 0).0[3], 0);
        assert_eq!(fit.get_pixel(0, 4).0, [255, 0, 0, 255]);
        let tile = place(&picture(), Fit::Tile, (8, 4));
        assert_eq!(tile.get_pixel(4, 3).0, [255, 0, 0, 255]);
        assert_eq!(tile.get_pixel(7, 0).0, [0, 0, 255, 255]);
        let center = place(&picture(), Fit::Center, (8, 8));
        assert_eq!(center.get_pixel(2, 3).0, [255, 0, 0, 255]);
        assert_eq!(center.get_pixel(0, 0).0[3], 0);
    }

    #[test]
    fn the_accent_is_found_on_a_small_copy_and_skips_clear_pixels() {
        // A large picture, mostly blue with a red stripe, under a clear band of green.
        let big = RgbaImage::from_fn(1200, 800, |x, y| {
            if y < 300 {
                Rgba([0, 255, 0, 0])
            } else if x < 200 {
                Rgba([220, 30, 30, 255])
            } else {
                Rgba([30, 90, 220, 255])
            }
        });
        let [r, g, b] = accent_of(&big);
        assert!(b > 0.8 && r < 0.2 && g < 0.5, "{:?}", [r, g, b]);
        let grey = RgbaImage::from_pixel(64, 64, Rgba([90, 90, 90, 255]));
        assert_eq!(accent_of(&grey), agentwm_gfx::accent::SYSTEM_BLUE);
    }
    #[test]
    fn half_clear_pixels_are_premultiplied() {
        let mut img = RgbaImage::from_pixel(1, 1, Rgba([200, 100, 0, 128]));
        premultiply(&mut img);
        assert_eq!(img.get_pixel(0, 0).0, [100, 50, 0, 128]);
    }
}
