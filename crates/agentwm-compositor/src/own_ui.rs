//! The compositor's own interface (Alt-Tab now; notifications, permission questions and the
//! screen-share tag later) drawn with the same library as the shell: `agentwm-ui` lays out and
//! paints the content on the CPU into a canvas kept here, and its glass goes as
//! `agentwm_gfx::liquid::Lens`es straight to the compositor's own glass renderer, without the
//! `agentwm-glass-v1` round trip a program needs.
//!
//! A sheet is painted again only when what it shows changed (its node, scale or tone), and then
//! only the rows that came out different are marked damaged.

/// The colours of the switcher's frosted liquid glass (`switcher::panel_glass`).
pub mod frosted {
    /// What the frosted glass averages to over a common page, light and dark: the colour of the
    /// solid panel without glass and the page the selection's lens is made for.
    pub const FALLBACK_LIGHT: [f32; 3] = [0.878, 0.881, 0.890];
    pub const FALLBACK_DARK: [f32; 3] = [0.172, 0.174, 0.182];

    pub fn fallback(dark: f32) -> [f32; 3] {
        let t = dark.clamp(0.0, 1.0);
        [0, 1, 2].map(|i| FALLBACK_LIGHT[i] + (FALLBACK_DARK[i] - FALLBACK_LIGHT[i]) * t)
    }
}

use std::{collections::HashMap, time::Duration};

use agentwm_gfx::liquid::{Lens, controls::Layer};
use agentwm_ui::{
    Fonts, Item, Node, Ui,
    design::{Highlight, Reached},
};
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
    /// Plain panels, by name and tone (glass ones keep a light and a dark picture, so a
    /// page that turns does not have them painted again): what they were painted for and
    /// their picture.
    panels: HashMap<(&'static str, u8), (String, MemoryRenderBuffer)>,
    /// Flat icon buttons' hover and press, set by the caller: part of what a sheet shows.
    icon_states: std::collections::BTreeMap<u32, (bool, bool)>,
    /// The rows selected with the keyboard in select lists whose highlight the caller keeps:
    /// their words' ink is part of what a sheet shows (the fill is the caller's picture). And
    /// whether every hint is in the ink of a lit row.
    list_rows: std::collections::BTreeMap<u32, (Option<usize>, bool)>,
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

    /// Sets flat icon button `id`'s hover and press, which the compositor tracks itself.
    pub fn set_icon_button(&mut self, id: u32, hovered: bool, pressed: bool) {
        self.icon_states.insert(id, (hovered, pressed));
        self.ui().set_icon_button_state(id, hovered, pressed);
    }

    /// Sets select list `id`'s highlight, which the compositor moves itself; only its words are
    /// painted for it, their hints as on a hovered or pressed row if `lit`.
    pub fn set_list_highlight(&mut self, id: u32, highlight: Highlight, lit: bool) {
        let keyed = (highlight.reached == Reached::Keyboard).then_some(highlight.row);
        self.list_rows.insert(id, (keyed.flatten(), lit));
        self.ui().set_list_highlight(id, highlight, lit);
    }

    /// The places of the rows of the select lists in `node`, from its corner.
    pub fn list_places(&mut self, node: &Node) -> Vec<[f32; 4]> {
        let items = self.ui().layout(node, [0.0, 0.0], 0.0);
        let rows = items.iter().filter_map(|i| match i {
            Item::SelectList { rows, .. } => Some(rows.iter().map(|r| r.3)),
            _ => None,
        });
        rows.flatten().collect()
    }

    /// How big `node` lays out, logical pixels.
    pub fn measure(&mut self, node: &Node) -> [f32; 2] {
        self.ui().measure(node)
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
        let key = format!(
            "{scale} {:.3} {surface:?} {:?} {:?} {node:?}",
            dark, self.icon_states, self.list_rows
        );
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

    /// Sheet `name` as painted: premultiplied pixels and how many to a row.
    #[cfg(test)]
    pub fn pixels(&self, name: &str) -> (&[[f32; 4]], usize) {
        let canvas = &self.sheets[name].canvas;
        (&canvas.pixels, canvas.width)
    }

    /// Lets a sheet go, as when its piece closes.
    pub fn forget(&mut self, name: &str) {
        self.sheets.remove(name);
        self.panels.retain(|(n, _), _| *n != name);
    }

    /// Paints a plain (not glass) panel `size` big with corners of `radius` as sheet `name`, in
    /// `look` for a page `dark` of the way from light (0) to dark (1), with its shadow around
    /// it. The picture is [`PANEL_MARGIN`] bigger on every side than the panel. The glass
    /// looks are only light or dark (past the middle), so a page that turns slowly does not
    /// have the panel painted again on every frame.
    pub fn paint_panel(
        &mut self,
        name: &'static str,
        size: [f32; 2],
        radius: f32,
        scale: i32,
        dark: f32,
        look: PanelLook,
    ) -> Painted {
        let scale = scale.max(1);
        let dark = match look {
            PanelLook::Popover => dark,
            PanelLook::Glass | PanelLook::GlassFallback => f32::from(u8::from(dark > 0.5)),
        };
        let key = format!("{scale} {:.3} {radius} {size:?} {look:?}", dark);
        let full = [size[0] + 2.0 * PANEL_MARGIN, size[1] + 2.0 * PANEL_MARGIN];
        let tone = (look != PanelLook::Popover && dark > 0.5) as u8;
        if let Some((had, buffer)) = self.panels.get(&(name, tone))
            && *had == key
        {
            return Painted {
                buffer: buffer.clone(),
                size: full,
                lenses: Vec::new(),
                fresh: false,
            };
        }
        let began = std::time::Instant::now();
        let w = (full[0] * scale as f32).ceil().max(1.0) as usize;
        let h = (full[1] * scale as f32).ceil().max(1.0) as usize;
        let pixels = panel_pixels(size, radius, scale as f32, dark, look, w, h);
        let buffer = MemoryRenderBuffer::from_slice(
            &to_argb(&pixels),
            Fourcc::Argb8888,
            (w as i32, h as i32),
            scale,
            Transform::Normal,
            None,
        );
        self.panels.insert((name, tone), (key, buffer.clone()));
        if self.paints.len() >= 4096 {
            self.paints.drain(..2048);
        }
        self.paints.push(began.elapsed());
        Painted {
            buffer,
            size: full,
            lenses: Vec::new(),
            fresh: true,
        }
    }
}

/// What a plain panel looks like inside its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelLook {
    /// The kit's solid popover.
    #[allow(
        dead_code,
        reason = "the kit's solid panels are for the pieces still to come"
    )]
    Popover,
    /// Nothing inside and no edge: the frosted glass drawn on the GPU under it shows with its
    /// own hairline rim; only the shadow is painted.
    Glass,
    /// Solid, in the frosted glass's average colour ([`frosted::fallback`]), with the kit's
    /// border: for when there is no glass.
    GlassFallback,
}

/// Room around a plain panel's picture for its shadow, logical pixels.
pub const PANEL_MARGIN: f32 = 72.0;

/// The kit's solid popover (`bg-popover` = `--background`, `border-border`, and the popover's
/// `shadow-[0_16px_48px_-12px_rgba(0,0,0,0.25),0_2px_6px_rgba(0,0,0,0.05)]` in
/// `ui/navigation-menu.tsx`; colours from `styles.css`), light and dark.
pub mod popover {
    /// `--background`: #fbfbfc light, #08090a dark.
    pub const FILL_LIGHT: [f32; 3] = [
        0xfb as f32 / 255.0,
        0xfb as f32 / 255.0,
        0xfc as f32 / 255.0,
    ];
    pub const FILL_DARK: [f32; 3] = [
        0x08 as f32 / 255.0,
        0x09 as f32 / 255.0,
        0x0a as f32 / 255.0,
    ];
    /// `--border`: black at 8 % light, white at 7.5 % dark; one pixel inside the edge.
    pub const BORDER_LIGHT: [f32; 4] = [0.0, 0.0, 0.0, 0.08];
    pub const BORDER_DARK: [f32; 4] = [1.0, 1.0, 1.0, 0.075];
    /// The shadow's layers: y offset, blur, spread, alpha.
    pub const SHADOW: [[f32; 4]; 2] = [[16.0, 48.0, -12.0, 0.25], [2.0, 6.0, 0.0, 0.05]];

    /// The panel's fill on a page `dark` of the way to dark.
    pub fn fill(dark: f32) -> [f32; 3] {
        let t = dark.clamp(0.0, 1.0);
        [0, 1, 2].map(|i| FILL_LIGHT[i] + (FILL_DARK[i] - FILL_LIGHT[i]) * t)
    }

    pub fn border(dark: f32) -> [f32; 4] {
        let t = dark.clamp(0.0, 1.0);
        [0, 1, 2, 3].map(|i| BORDER_LIGHT[i] + (BORDER_DARK[i] - BORDER_LIGHT[i]) * t)
    }
}

/// Premultiplied pixels of a plain panel `size` with corners of `radius`, [`PANEL_MARGIN`] in
/// from the corner of a `w` by `h` picture at `scale`.
fn panel_pixels(
    size: [f32; 2],
    radius: f32,
    scale: f32,
    dark: f32,
    look: PanelLook,
    w: usize,
    h: usize,
) -> Vec<[f32; 4]> {
    let (fill, border) = match look {
        PanelLook::Popover => {
            let [r, g, b] = popover::fill(dark);
            ([r, g, b, 1.0], popover::border(dark))
        }
        PanelLook::Glass => ([0.0; 4], [0.0; 4]),
        PanelLook::GlassFallback => {
            let [r, g, b] = frosted::fallback(dark);
            ([r, g, b, 1.0], popover::border(dark))
        }
    };
    let r = radius.min(size[0] / 2.0).min(size[1] / 2.0);
    // Signed distance (logical) from a rounded box of half size `half` and corner `r`.
    let sdf = |px: f32, py: f32, half: [f32; 2], r: f32| {
        let qx = px.abs() - (half[0] - r);
        let qy = py.abs() - (half[1] - r);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };
    let half = [size[0] / 2.0, size[1] / 2.0];
    let centre = [PANEL_MARGIN + half[0], PANEL_MARGIN + half[1]];
    let span = |t: f32, a: f32, b: f32, sigma: f32| {
        let k = 1.0 / (sigma * std::f32::consts::SQRT_2);
        0.5 * (erf((b - t) * k) - erf((a - t) * k))
    };
    let shadow_x: Vec<[f32; 2]> = (0..w)
        .map(|px| {
            let x = (px as f32 + 0.5) / scale - PANEL_MARGIN;
            popover::SHADOW
                .map(|[_, blur, spread, _]| span(x, -spread, size[0] + spread, blur / 2.0))
        })
        .collect();
    let mut out = Vec::with_capacity(w * h);
    for py in 0..h {
        let y = (py as f32 + 0.5) / scale;
        let ly = y - PANEL_MARGIN;
        let shadow_y = popover::SHADOW.map(|[dy, blur, spread, a]| {
            a * span(ly, dy - spread, dy + size[1] + spread, blur / 2.0)
        });
        for (px, sx) in shadow_x.iter().enumerate() {
            let x = (px as f32 + 0.5) / scale;
            let d = sdf(x - centre[0], y - centre[1], half, r) * scale;
            let outer = (0.5 - d).clamp(0.0, 1.0);
            let inner = (0.5 - d - scale).clamp(0.0, 1.0);
            let shade = 1.0 - (1.0 - shadow_y[0] * sx[0]) * (1.0 - shadow_y[1] * sx[1]);
            // The shadow (black), then the fill over it, then the hairline over the fill.
            let mut p = [0.0, 0.0, 0.0, shade.clamp(0.0, 1.0) * (1.0 - outer)];
            for i in 0..3 {
                p[i] += fill[i] * fill[3] * outer;
            }
            p[3] += fill[3] * outer;
            let ba = border[3] * (outer - inner);
            for i in 0..3 {
                p[i] = border[i] * ba + p[i] * (1.0 - ba);
            }
            p[3] = ba + p[3] * (1.0 - ba);
            out.push(p);
        }
    }
    out
}

/// The error function (Abramowitz and Stegun 7.1.26, error under 1.5e-7).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_7) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-x * x).exp();
    y.copysign(x)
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
    use agentwm_ui::{Colour, text_style, ts};

    fn label(text: &str) -> Node {
        Node::Row {
            children: vec![Node::Text {
                text: text.into(),
                style: text_style(ts::BODY, 500),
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
    fn a_plain_panel_is_the_kits_popover_with_its_shadow_painted_once() {
        let mut own = OwnUi::default();
        let (w, h) = (200.0, 100.0);
        let first = own.paint_panel("p", [w, h], 26.0, 1, 0.0, PanelLook::Popover);
        assert!(first.fresh);
        assert!(
            !own.paint_panel("p", [w, h], 26.0, 1, 0.0, PanelLook::Popover)
                .fresh,
            "kept"
        );
        let m = PANEL_MARGIN as usize;
        let pw = (w as usize) + 2 * m;
        let pixels = panel_pixels(
            [w, h],
            26.0,
            1.0,
            0.0,
            PanelLook::Popover,
            pw,
            h as usize + 2 * m,
        );
        let at = |x: usize, y: usize| pixels[y * pw + x];
        let mid = at(m + 100, m + 50);
        assert_eq!(mid[3], 1.0, "opaque, not glass");
        assert!((mid[0] - popover::FILL_LIGHT[0]).abs() < 1e-4);
        // The hairline darkens the edge a little; the shadow falls mostly below.
        assert!(at(m + 100, m)[0] < mid[0] && at(m + 100, m)[0] > 0.85);
        let below = at(m + 100, m + 100 + 20)[3];
        let above = at(m + 100, m - 20)[3];
        assert!(
            below > above && below > 0.05 && below < 0.3,
            "{below} {above}"
        );
        assert!(at(0, 0)[3] < 0.005, "nothing far out");
        let dark = panel_pixels(
            [w, h],
            26.0,
            1.0,
            1.0,
            PanelLook::Popover,
            pw,
            h as usize + 2 * m,
        );
        assert!((dark[(m + 50) * pw + m + 100][0] - popover::FILL_DARK[0]).abs() < 1e-4);
        // Over glass nothing is painted inside or on the edge (the glass has its own rim); the
        // shadow stays outside.
        for d in [0.0, 1.0] {
            let over = panel_pixels(
                [w, h],
                26.0,
                1.0,
                d,
                PanelLook::Glass,
                pw,
                h as usize + 2 * m,
            );
            assert_eq!(over[(m + 50) * pw + m + 100][3], 0.0, "the glass shows");
            assert!(over[(m + 1) * pw + m + 100][3] < 0.01);
            assert!(over[(m + h as usize + 20) * pw + m + 100][3] > 0.05);
            let solid = panel_pixels(
                [w, h],
                26.0,
                1.0,
                d,
                PanelLook::GlassFallback,
                pw,
                h as usize + 2 * m,
            );
            let mid = solid[(m + 50) * pw + m + 100];
            assert_eq!(mid[3], 1.0);
            assert!((mid[0] - frosted::fallback(d)[0]).abs() < 1e-4);
        }
    }

    #[test]
    fn a_glass_panel_is_painted_again_only_when_it_turns_light_or_dark() {
        let mut own = OwnUi::default();
        assert!(
            own.paint_panel("p", [200.0, 100.0], 26.0, 1, 0.0, PanelLook::Glass)
                .fresh
        );
        for d in [0.1, 0.2, 0.3, 0.45] {
            assert!(
                !own.paint_panel("p", [200.0, 100.0], 26.0, 1, d, PanelLook::Glass)
                    .fresh
            );
        }
        assert!(
            own.paint_panel("p", [200.0, 100.0], 26.0, 1, 0.6, PanelLook::Glass)
                .fresh
        );
        assert!(
            !own.paint_panel("p", [200.0, 100.0], 26.0, 1, 0.9, PanelLook::Glass)
                .fresh
        );
        // Both tones are kept: turning back is not painted again either.
        assert!(
            !own.paint_panel("p", [200.0, 100.0], 26.0, 1, 0.2, PanelLook::Glass)
                .fresh
        );
        assert_eq!(own.paints.len(), 2);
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
