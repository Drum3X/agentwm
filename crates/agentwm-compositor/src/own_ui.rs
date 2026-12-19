//! The compositor's own interface (Alt-Tab now; notifications, permission questions and the
//! screen-share tag later) drawn with the same library as the shell: `agentwm-ui` lays out and
//! paints the content on the CPU into a canvas kept here, and its glass goes as
//! `agentwm_gfx::liquid::Lens`es straight to the compositor's own glass renderer, without the
//! `agentwm-glass-v1` round trip a program needs.
//!
//! A sheet is painted again only when what it shows changed (its node, scale or tone), and then
//! only the rows that came out different are marked damaged.

use std::{collections::HashMap, time::Duration};

use agentwm_gfx::liquid::{Lens, controls::Layer};
use agentwm_ui::{Fonts, Node, Ui};
use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::{Buffer, Rectangle, Transform},
};

/// Every sheet painted by the compositor, with the one `Ui` (fonts, widget states) they share.
/// Callers keep their widget ids apart.
#[derive(Default)]
pub struct OwnUi {
    ui: Option<Ui>,
    sheets: HashMap<&'static str, Sheet>,
    /// How long each paint took, newest last, for the frame-time bench.
    pub paints: Vec<Duration>,
}

/// One painted piece: its picture and its size in logical pixels, and the glass its nodes ask
/// for, logical from the piece's corner.
#[allow(
    dead_code,
    reason = "the glass and freshness are for the pieces still to come"
)]
pub struct Painted {
    pub buffer: MemoryRenderBuffer,
    pub size: [f32; 2],
    pub lenses: Vec<Lens>,
    /// Whether it was painted now; false when the picture of the frame before still holds.
    pub fresh: bool,
}

struct Sheet {
    key: String,
    canvas: Layer,
    bytes: Vec<u8>,
    buffer: MemoryRenderBuffer,
    size: [f32; 2],
    lenses: Vec<Lens>,
}

impl OwnUi {
    fn ui(&mut self) -> &mut Ui {
        self.ui.get_or_insert_with(|| Ui::new(Fonts::system()))
    }

    /// Paints `node` as sheet `name` at `scale`, its text in the colours for glass `dark` of the
    /// way from light (0) to dark (1); `surface` is the page colour its glass is made for.
    pub fn paint(
        &mut self,
        name: &'static str,
        node: &Node,
        scale: i32,
        dark: f32,
        surface: [f32; 3],
    ) -> Painted {
        let scale = scale.max(1);
        let key = format!("{scale} {:.3} {surface:?} {node:?}", dark);
        if let Some(sheet) = self.sheets.get(name)
            && sheet.key == key
        {
            return Painted {
                buffer: sheet.buffer.clone(),
                size: sheet.size,
                lenses: sheet.lenses.clone(),
                fresh: false,
            };
        }
        let began = std::time::Instant::now();
        let ui = self.ui();
        let size = ui.measure(node).map(|v| v.ceil());
        let items = ui.layout(node, [0.0, 0.0], dark);
        let lenses = ui.lenses(&items, surface);
        let (w, h) = (
            (size[0] as usize * scale as usize).max(1),
            (size[1] as usize * scale as usize).max(1),
        );
        let sheet = self.sheets.entry(name).or_insert_with(|| Sheet {
            key: String::new(),
            canvas: Layer::new(0, 0, 1.0),
            bytes: Vec::new(),
            buffer: MemoryRenderBuffer::new(Fourcc::Argb8888, (1, 1), 1, Transform::Normal, None),
            size: [0.0; 2],
            lenses: Vec::new(),
        });
        let resized = sheet.canvas.width != w || sheet.canvas.height != h;
        if resized || sheet.canvas.scale != scale as f32 {
            sheet.canvas = Layer::new(w, h, scale as f32);
        } else {
            sheet.canvas.pixels.fill([0.0; 4]);
        }
        let ui = self.ui.as_mut().expect("made above");
        ui.paint(&items, scale as f32, &mut sheet.canvas.pixels, w);
        let old = std::mem::take(&mut sheet.bytes);
        sheet.bytes = to_argb(&sheet.canvas.pixels);
        let damage = if resized || old.len() != sheet.bytes.len() {
            sheet.buffer = MemoryRenderBuffer::from_slice(
                &sheet.bytes,
                Fourcc::Argb8888,
                (w as i32, h as i32),
                scale,
                Transform::Normal,
                None,
            );
            None
        } else {
            changed_rows(&old, &sheet.bytes, w)
        };
        if let Some(rect) = damage {
            let bytes = &sheet.bytes;
            let _ = sheet.buffer.render().draw(|mem| {
                mem.copy_from_slice(bytes);
                Ok::<_, ()>(vec![rect])
            });
        }
        sheet.key = key;
        sheet.size = size;
        sheet.lenses = lenses.clone();
        let painted = Painted {
            buffer: sheet.buffer.clone(),
            size,
            lenses,
            fresh: true,
        };
        if self.paints.len() >= 4096 {
            self.paints.drain(..2048);
        }
        self.paints.push(began.elapsed());
        painted
    }

    /// Lets a sheet go, as when its piece closes.
    pub fn forget(&mut self, name: &str) {
        self.sheets.remove(name);
    }
}

/// Premultiplied RGBA floats as ARGB8888 bytes (B, G, R, A in memory).
fn to_argb(pixels: &[[f32; 4]]) -> Vec<u8> {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    pixels
        .iter()
        .flat_map(|p| [byte(p[2]), byte(p[1]), byte(p[0]), byte(p[3])])
        .collect()
}

/// The rows of a `w` pixels wide picture that differ between `old` and `new`, as one area;
/// None when nothing did.
fn changed_rows(old: &[u8], new: &[u8], w: usize) -> Option<Rectangle<i32, Buffer>> {
    let stride = w * 4;
    let differ = |y: &usize| old[y * stride..(y + 1) * stride] != new[y * stride..(y + 1) * stride];
    let rows = new.len() / stride.max(1);
    let first = (0..rows).find(differ)?;
    let last = (0..rows).rev().find(differ)?;
    Some(Rectangle::new(
        (0, first as i32).into(),
        (w as i32, (last - first + 1) as i32).into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentwm_ui::{Colour, Style};

    fn label(text: &str) -> Node {
        Node::Row {
            children: vec![Node::Text {
                text: text.into(),
                style: Style::new(14.0, 500),
                colour: Colour::TEXT,
            }],
            gap: 0.0,
            pad: [8.0, 16.0, 8.0, 16.0],
            align: agentwm_ui::Align::Center,
        }
    }

    #[test]
    fn a_sheet_is_painted_once_until_what_it_shows_changes() {
        let mut own = OwnUi::default();
        let first = own.paint("t", &label("Firefox"), 1, 0.0, [1.0; 3]);
        assert!(first.fresh);
        assert!(first.size[0] > 32.0 && first.size[1] > 16.0);
        let again = own.paint("t", &label("Firefox"), 1, 0.0, [1.0; 3]);
        assert!(!again.fresh, "nothing changed, nothing is painted");
        assert_eq!(own.paints.len(), 1);
        assert!(own.paint("t", &label("Firefox"), 1, 1.0, [1.0; 3]).fresh);
        assert!(own.paint("t", &label("Files"), 1, 1.0, [1.0; 3]).fresh);
        let big = own.paint("t", &label("Files"), 2, 1.0, [1.0; 3]);
        assert!(big.fresh);
        assert_eq!(own.sheets["t"].canvas.width, (big.size[0] * 2.0) as usize);
    }

    #[test]
    fn text_is_painted_into_the_picture_in_the_tone_asked_for() {
        let mut own = OwnUi::default();
        own.paint("t", &label("Terminal"), 1, 0.0, [1.0; 3]);
        let sheet = &own.sheets["t"];
        let inked: Vec<_> = sheet.bytes.chunks_exact(4).filter(|p| p[3] > 128).collect();
        assert!(!inked.is_empty(), "the text left ink");
        assert!(inked.iter().all(|p| p[0] < 80), "dark text on light glass");
        own.paint("t", &label("Terminal"), 1, 1.0, [1.0; 3]);
        let sheet = &own.sheets["t"];
        let inked: Vec<_> = sheet.bytes.chunks_exact(4).filter(|p| p[3] > 200).collect();
        assert!(inked.iter().all(|p| p[0] > 180), "white text on dark glass");
    }

    #[test]
    fn only_the_rows_that_changed_are_damaged() {
        let w = 3;
        let old = vec![0u8; w * 4 * 5];
        let mut new = old.clone();
        assert_eq!(changed_rows(&old, &new, w), None);
        new[w * 4 * 2] = 9;
        new[w * 4 * 3 + 5] = 9;
        assert_eq!(
            changed_rows(&old, &new, w),
            Some(Rectangle::new((0, 2).into(), (3, 2).into()))
        );
    }

    #[test]
    fn premultiplied_floats_become_bgra_bytes() {
        assert_eq!(to_argb(&[[1.0, 0.5, 0.0, 1.0]]), vec![0, 128, 255, 255]);
        assert_eq!(to_argb(&[[2.0, -1.0, f32::NAN, 0.0]])[..2], [0, 0]);
    }
}
