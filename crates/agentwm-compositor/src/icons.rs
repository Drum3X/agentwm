//! App icons, for the switcher: found through the app's desktop file and the icon themes, as the
//! freedesktop desktop entry and icon theme specs lay out, and read (PNG or SVG) in a thread of
//! their own so a large theme never holds up a frame.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use image::{RgbaImage, imageops};
use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    reexports::calloop::channel::{Event, Sender, channel},
    utils::Transform,
};

use crate::state::State;

/// Icons by app id and size in pixels; None once looked for and not found.
#[derive(Default)]
pub struct Icons {
    made: HashMap<(String, u32), Option<MemoryRenderBuffer>>,
    send: Option<Sender<Made>>,
}

struct Made {
    key: (String, u32),
    image: Option<RgbaImage>,
}

impl State {
    /// The icon of `app_id`, `px` pixels square, once it is read; asks for it the first time.
    pub fn app_icon(&mut self, app_id: &str, px: u32) -> Option<MemoryRenderBuffer> {
        let key = (app_id.to_string(), px);
        if let Some(made) = self.icons.made.get(&key) {
            return made.clone();
        }
        if self.icons.send.is_none() {
            let (send, receive) = channel::<Made>();
            let inserted = self.loop_handle.insert_source(receive, |event, _, state| {
                if let Event::Msg(made) = event {
                    let buffer = made.image.as_ref().map(|image| {
                        MemoryRenderBuffer::from_slice(
                            image.as_raw(),
                            Fourcc::Abgr8888,
                            (image.width() as i32, image.height() as i32),
                            1,
                            Transform::Normal,
                            None,
                        )
                    });
                    state.icons.made.insert(made.key, buffer);
                    state.redraw_requested = true;
                }
            });
            if let Err(e) = inserted {
                tracing::warn!("cannot show app icons: {e}");
                return None;
            }
            self.icons.send = Some(send);
        }
        let send = self.icons.send.clone()?;
        // Asked once: until it comes, it counts as not found.
        self.icons.made.insert(key.clone(), None);
        let theme = self.config.theme.icon_theme.clone();
        std::thread::spawn(move || {
            let image = find(&key.0, theme.as_deref()).and_then(|path| read(&path, key.1));
            let _ = send.send(Made { key, image });
        });
        None
    }
}

/// Where data files are looked for, the user's own first.
fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".local/share")))
        .into_iter()
        .collect();
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    // NixOS keeps programs here; a session started without them in XDG_DATA_DIRS still finds them.
    dirs.push(PathBuf::from("/run/current-system/sw/share"));
    if let Ok(user) = std::env::var("USER") {
        dirs.push(PathBuf::from(format!(
            "/etc/profiles/per-user/{user}/share"
        )));
    }
    if let Some(home) = &home {
        dirs.push(home.join(".nix-profile/share"));
    }
    dirs.dedup();
    dirs
}

/// The icon file of the app `app_id`.
fn find(app_id: &str, theme: Option<&str>) -> Option<PathBuf> {
    let dirs = data_dirs();
    let name = desktop_icon(app_id, &dirs).unwrap_or_else(|| app_id.to_string());
    if Path::new(&name).is_absolute() {
        return Some(PathBuf::from(name));
    }
    let lower = app_id.to_lowercase();
    [name.as_str(), lower.as_str(), "application-x-executable"]
        .iter()
        .find_map(|n| themed(n, theme, &dirs))
}

/// The `Icon=` of the app's desktop file: named after its id, or saying it is that window class.
fn desktop_icon(app_id: &str, dirs: &[PathBuf]) -> Option<String> {
    let lower = app_id.to_lowercase();
    let mut fallback = None;
    for dir in dirs.iter().map(|d| d.join("applications")) {
        let exact = dir.join(format!("{app_id}.desktop"));
        if let Some(icon) = std::fs::read_to_string(&exact)
            .ok()
            .and_then(|t| entry(&t, "Icon"))
        {
            return Some(icon);
        }
        if fallback.is_some() {
            continue;
        }
        for file in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = file.path();
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_lowercase();
            if path.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let class = entry(&text, "StartupWMClass").map(|c| c.to_lowercase());
            let named = stem == lower || stem.rsplit('.').next() == Some(lower.as_str());
            if named || class.as_deref() == Some(lower.as_str()) {
                fallback = entry(&text, "Icon");
                if fallback.is_some() {
                    break;
                }
            }
        }
    }
    fallback
}

/// A key of a desktop file's main group.
fn entry(text: &str, key: &str) -> Option<String> {
    let mut main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
            continue;
        }
        if main
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_string()).filter(|v| !v.is_empty());
        }
    }
    None
}

/// The best file for icon `name` in the themes: scalable first, else the largest picture.
fn themed(name: &str, theme: Option<&str>, dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut themes: Vec<&str> = theme.into_iter().collect();
    themes.extend(["hicolor", "Adwaita", "breeze", "breeze-dark"]);
    themes.dedup();
    let mut bases: Vec<PathBuf> = dirs.iter().map(|d| d.join("icons")).collect();
    if let Some(home) = std::env::var_os("HOME") {
        bases.insert(0, PathBuf::from(home).join(".icons"));
    }
    for theme in themes {
        let mut best: Option<(u32, PathBuf)> = None;
        for base in &bases {
            walk(&base.join(theme), name, 0, &mut best);
        }
        if let Some((_, path)) = best {
            return Some(path);
        }
    }
    dirs.iter()
        .map(|d| d.join("pixmaps"))
        .flat_map(|d| ["svg", "png"].map(|e| d.join(format!("{name}.{e}"))))
        .find(|p| p.is_file())
}

/// Looks through a theme's folders for `name`, keeping the best: an SVG, or the PNG of the
/// largest size its folder names.
fn walk(dir: &Path, name: &str, depth: u32, best: &mut Option<(u32, PathBuf)>) {
    if depth > 3 {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !path.to_string_lossy().contains("symbolic") {
                walk(&path, name, depth + 1, best);
            }
            continue;
        }
        let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        let rank = if file == format!("{name}.svg") {
            u32::MAX
        } else if file == format!("{name}.png") {
            size_of(&path)
        } else {
            continue;
        };
        if best.as_ref().is_none_or(|(r, _)| rank > *r) {
            *best = Some((rank, path));
        }
    }
}

/// The largest size a path's folders name, as `256x256`, `48` or `48@2x`.
fn size_of(path: &Path) -> u32 {
    path.components()
        .filter_map(|c| c.as_os_str().to_str())
        .filter_map(|c| {
            let digits: String = c.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            let scale = if c.ends_with("@2x") { 2 } else { 1 };
            digits.parse::<u32>().ok().map(|n| n * scale)
        })
        .max()
        .unwrap_or(1)
}

/// The picture at `path` made `px` pixels square, premultiplied.
fn read(path: &Path, px: u32) -> Option<RgbaImage> {
    let px = px.max(1);
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        use resvg::{tiny_skia, usvg};
        let data = std::fs::read(path).ok()?;
        let tree = usvg::Tree::from_data(&data, &usvg::Options::default()).ok()?;
        let size = tree.size();
        let s = px as f32 / size.width().max(size.height());
        let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
        let (dx, dy) = (
            (px as f32 - size.width() * s) / 2.0,
            (px as f32 - size.height() * s) / 2.0,
        );
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(s, s).post_translate(dx, dy),
            &mut pixmap.as_mut(),
        );
        return RgbaImage::from_raw(px, px, pixmap.take());
    }
    let picture = image::open(path).ok()?.to_rgba8();
    let (w, h) = picture.dimensions();
    let s = px as f64 / w.max(h).max(1) as f64;
    let scaled = imageops::resize(
        &picture,
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
        imageops::FilterType::CatmullRom,
    );
    let mut square = RgbaImage::new(px, px);
    imageops::overlay(
        &mut square,
        &scaled,
        i64::from((px - scaled.width()) / 2),
        i64::from((px - scaled.height()) / 2),
    );
    crate::wallpaper::premultiply(&mut square);
    Some(square)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_files_name_the_icon_by_id_or_window_class() {
        let dir = std::env::temp_dir().join(format!("agentwm-icons-{}", std::process::id()));
        let apps = dir.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(
            apps.join("org.example.Notes.desktop"),
            "[Desktop Entry]\nName=Notes\nIcon=notes-app\n[Desktop Action new]\nIcon=other\n",
        )
        .unwrap();
        std::fs::write(
            apps.join("browser.desktop"),
            "[Desktop Entry]\nIcon=web-browser\nStartupWMClass=Browser-Window\n",
        )
        .unwrap();
        let dirs = [dir.clone()];
        assert_eq!(
            desktop_icon("org.example.Notes", &dirs).as_deref(),
            Some("notes-app")
        );
        assert_eq!(desktop_icon("notes", &dirs).as_deref(), Some("notes-app"));
        assert_eq!(
            desktop_icon("browser-window", &dirs).as_deref(),
            Some("web-browser")
        );
        assert_eq!(desktop_icon("nothing", &dirs), None);

        let theme = dir.join("icons/hicolor");
        for sub in ["48x48/apps", "256x256/apps", "scalable/apps"] {
            std::fs::create_dir_all(theme.join(sub)).unwrap();
        }
        std::fs::write(theme.join("48x48/apps/notes-app.png"), b"").unwrap();
        std::fs::write(theme.join("256x256/apps/notes-app.png"), b"").unwrap();
        assert_eq!(
            themed("notes-app", None, &dirs),
            Some(theme.join("256x256/apps/notes-app.png")),
            "the largest picture"
        );
        std::fs::write(theme.join("scalable/apps/notes-app.svg"), b"").unwrap();
        assert_eq!(
            themed("notes-app", None, &dirs),
            Some(theme.join("scalable/apps/notes-app.svg")),
            "scalable before any size"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn svg_and_png_icons_come_out_square_at_the_size_asked() {
        let dir = std::env::temp_dir().join(format!("agentwm-icon-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svg = dir.join("a.svg");
        std::fs::write(
            &svg,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="32" height="16" fill="#ff0000"/></svg>"##,
        )
        .unwrap();
        let image = read(&svg, 64).expect("an SVG");
        assert_eq!(image.dimensions(), (64, 64));
        assert_eq!(image.get_pixel(32, 32).0, [255, 0, 0, 255]);
        assert_eq!(
            image.get_pixel(32, 2).0[3],
            0,
            "the wide picture is centred"
        );
        let png = dir.join("b.png");
        RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 255, 255]))
            .save(&png)
            .unwrap();
        let image = read(&png, 48).expect("a PNG");
        assert_eq!(image.dimensions(), (48, 48));
        assert_eq!(image.get_pixel(24, 24).0, [0, 0, 255, 255]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
