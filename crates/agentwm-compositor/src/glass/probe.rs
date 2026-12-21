//! What colour lies under each shape of an island, eased over time. Each frame the copy of the
//! screen under the island is shrunk to a small grid on the GPU and read back without waiting;
//! a later frame averages the cells under each shape. The glass tints from these averages, so
//! it follows what is behind each part of it, and changes its tint gradually instead of jumping
//! whenever text or edges pass under it.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use agentwm_gfx::{MAX_SHAPES, sdf};
use smithay::backend::renderer::gles::{GlesRenderer, ffi};

const GRID_W: i32 = 32;
const GRID_H: i32 = 16;
/// The copy is first scaled to this, then halved by mipmaps down to the grid, so every cell is
/// a true average of what it covers rather than a few points that may fall into step with
/// lines of text.
const STAGE_W: i32 = 512;
const STAGE_H: i32 = 256;
const GRID_LEVEL: i32 = 4;
const SLOTS: usize = 3;
/// How long the tint takes to get most of the way (1 - 1/e) to a new background, in seconds.
const EASE: f32 = 0.18;
/// How long glass takes to get most of the way between its dark look and its light one, in seconds.
const FADE: f32 = 0.12;
/// How long a glass leans the way another glass of its program turned, in seconds.
const LEAN: f32 = 1.5;

/// Whether some tint is still on its way to its background, so frames must keep coming.
pub static SETTLING: AtomicBool = AtomicBool::new(false);

/// A shape in area-local logical pixels, with its radius.
pub type Outline = ([f32; 4], f32);

#[derive(Debug, Default)]
struct Slot {
    pbo: u32,
    fence: Option<usize>,
    /// The size of the area and the shapes the read was taken for.
    size: [f32; 2],
    shapes: Vec<Outline>,
    /// Taken before the probe forgot what it read: thrown away when it comes back.
    stale: bool,
}

#[derive(Debug, Default)]
pub struct Probe {
    grid: u32,
    grid_fbo: u32,
    slots: [Slot; SLOTS],
    next: usize,
    /// Eased colour under each shape; none until the first read comes back.
    colour: Option<[[f32; 3]; MAX_SHAPES]>,
    last: Option<Instant>,
    /// How light a page the first shape is on, eased (0 dark, 1 light), and which it is heading
    /// for: it turns only once the page is clearly past the middle, so it does not flicker.
    light: Option<f32>,
    light_page: bool,
    /// Whether the last update turned it toward the other look.
    turned: bool,
    /// Another glass of the same program turned this way (light or not): this one turns too
    /// once its page is past the middle, rather than once it is clearly so.
    lean: Option<(bool, Instant)>,
    /// The luminance under the first shape as last read, before easing.
    measured: Option<f32>,
    /// When the last read came back.
    read_at: Option<Instant>,
    /// When the last read was started, and whether what is under it changed since.
    started: Option<Instant>,
    wanted: bool,
}

/// Reads are started no more often than this: the tint changes almost invisibly, so a short
/// delay costs nothing to look at, and a read every frame costs a copy and a mipmap chain.
pub const READ_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// How long frames keep coming for a read on its way.
const FENCE_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// How many reads were started, for tests of what drawing costs.
pub static READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub type Shared = Rc<RefCell<Probe>>;

impl Probe {
    /// Takes in reads that have arrived and eases toward them; returns the colour under each
    /// shape, if known.
    pub fn update(&mut self, renderer: &mut GlesRenderer) -> Option<[[f32; 3]; MAX_SHAPES]> {
        let mut measured = None;
        let slots = &mut self.slots;
        let _ = renderer.with_context(|gl| unsafe {
            for slot in slots.iter_mut() {
                let Some(fence) = slot.fence else { continue };
                let sync = fence as ffi::types::GLsync;
                let state = gl.ClientWaitSync(sync, 0, 0);
                if state != ffi::ALREADY_SIGNALED && state != ffi::CONDITION_SATISFIED {
                    continue;
                }
                gl.DeleteSync(sync);
                slot.fence = None;
                if std::mem::take(&mut slot.stale) {
                    continue;
                }
                let bytes = (GRID_W * GRID_H * 4) as isize;
                gl.BindBuffer(ffi::PIXEL_PACK_BUFFER, slot.pbo);
                let ptr = gl.MapBufferRange(ffi::PIXEL_PACK_BUFFER, 0, bytes, ffi::MAP_READ_BIT);
                if !ptr.is_null() {
                    let cells = std::slice::from_raw_parts(ptr as *const u8, bytes as usize);
                    measured = Some(averages(cells, slot.size, &slot.shapes));
                    gl.UnmapBuffer(ffi::PIXEL_PACK_BUFFER);
                }
                gl.BindBuffer(ffi::PIXEL_PACK_BUFFER, 0);
            }
        });
        let now = Instant::now();
        let dt = self
            .last
            .map_or(0.0, |l| now.duration_since(l).as_secs_f32());
        self.last = Some(now);
        if let Some(m) = measured {
            self.measured = Some(0.2126 * m[0][0] + 0.7152 * m[0][1] + 0.0722 * m[0][2]);
            // (Reads come back only every few frames: the colour eases by the time since the last.)
            let since = self
                .read_at
                .map_or(0.0, |r| now.duration_since(r).as_secs_f32());
            self.read_at = Some(now);
            if self.colour.is_none() {
                // The first read after forgetting: one more frame, so those following the
                // tone (the switcher's look) take it.
                SETTLING.store(true, Ordering::Relaxed);
            }
            self.colour = Some(match self.colour {
                None => m,
                Some(c) => ease(c, m, since),
            });
            if self.colour.is_some_and(|c| far(c, m)) {
                SETTLING.store(true, Ordering::Relaxed);
            }
        } else if self.slots.iter().any(|s| s.fence.is_some())
            && self
                .started
                .is_some_and(|s| now.saturating_duration_since(s) < FENCE_WAIT)
        {
            // A read on its way keeps frames coming until it is back, but never for long: a
            // fence that does not come back must not keep the screen drawing.
            SETTLING.store(true, Ordering::Relaxed);
        }
        if self.wanted && !self.due(now) {
            // The next read is due soon: a frame then takes it.
            SETTLING.store(true, Ordering::Relaxed);
        }
        if let Some(c) = self.colour {
            let l = 0.2126 * c[0][0] + 0.7152 * c[0][1] + 0.0722 * c[0][2];
            let was = self.light_page;
            if self.light.is_none() {
                self.light_page = agentwm_gfx::theme::page_is_light(l, None);
            } else if let Some(to) = self.leaning() {
                // Leaning the way another glass turned: it goes that way once its page is past
                // the middle, and not back while the lean lasts.
                if to != self.light_page && (l > 0.5) == to {
                    self.light_page = to;
                }
            } else {
                self.light_page = agentwm_gfx::theme::page_is_light(l, Some(self.light_page));
            }
            self.turned = self.light.is_some() && was != self.light_page;
            let target = if self.light_page { 1.0 } else { 0.0 };
            let now = self.light.unwrap_or(target);
            let mut next = now + (target - now) * (1.0 - (-dt / FADE).exp());
            if (next - target).abs() < 0.01 {
                next = target;
            } else {
                SETTLING.store(true, Ordering::Relaxed);
            }
            self.light = Some(next);
        }
        self.colour
    }

    /// Whether the last update turned it toward the other look.
    pub fn turned(&self) -> Option<bool> {
        self.turned.then_some(self.light_page)
    }

    fn leaning(&self) -> Option<bool> {
        self.lean
            .filter(|(_, since)| since.elapsed().as_secs_f32() < LEAN)
            .map(|(to, _)| to)
    }

    /// Another glass of the same program turned toward `light` (or dark): this one turns that
    /// way too once its page is past the middle, rather than once it is clearly so, so the
    /// two turn together.
    pub fn follow(&mut self, light: bool) {
        if self.light.is_none() || self.light_page == light {
            return;
        }
        // Its page past the middle that way already, or turning that way now (as when the
        // wallpaper changes and fades in): it turns now, with the other.
        let eased = self
            .colour
            .map(|c| 0.2126 * c[0][0] + 0.7152 * c[0][1] + 0.0722 * c[0][2]);
        let heading = match (self.measured, eased) {
            (Some(m), Some(e)) => {
                (m > 0.5) == light || (m - e > 0.02) == light && (m - e).abs() > 0.02
            }
            _ => false,
        };
        if heading {
            self.light_page = light;
        }
        self.lean = Some((light, Instant::now()));
        SETTLING.store(true, Ordering::Relaxed);
    }

    /// Forgets what it read, also reads still on their way, so the next read is taken as it
    /// is: for glass that shows again over what may be another page.
    pub fn forget(&mut self) {
        for slot in &mut self.slots {
            slot.stale = slot.fence.is_some();
        }
        self.colour = None;
        self.light = None;
        self.light_page = false;
        self.turned = false;
        self.lean = None;
        self.measured = None;
        self.read_at = None;
        self.started = None;
        self.wanted = true;
    }

    /// Whether a read may start now: none was started for `READ_EVERY`.
    pub fn due(&self, now: Instant) -> bool {
        self.started
            .is_none_or(|s| now.saturating_duration_since(s) >= READ_EVERY)
    }

    /// What is under it changed (or it forgot): a read is wanted once one is due.
    pub fn wanted(&self) -> bool {
        self.wanted
    }

    pub fn want(&mut self) {
        self.wanted = true;
        if !self.due(Instant::now()) {
            SETTLING.store(true, Ordering::Relaxed);
        }
    }

    /// How light a page the first shape is on, eased: 0 dark, 1 light.
    pub fn light(&self) -> Option<f32> {
        self.light
    }

    /// Starts reading what is in `copy` (the screen under an island, `w` by `h` physical
    /// pixels), for the shapes as they are now. Runs while drawing; skipped if every slot is
    /// still busy.
    ///
    /// # Safety
    /// Needs the renderer's GL context current, as inside `with_context`.
    pub unsafe fn read(
        &mut self,
        gl: &ffi::Gles2,
        copy: u32,
        w: i32,
        h: i32,
        size: [f32; 2],
        shapes: &[Outline],
    ) {
        unsafe {
            if self.grid == 0 {
                gl.GenTextures(1, &mut self.grid);
                gl.BindTexture(ffi::TEXTURE_2D, self.grid);
                gl.TexImage2D(
                    ffi::TEXTURE_2D,
                    0,
                    ffi::RGBA8 as i32,
                    STAGE_W,
                    STAGE_H,
                    0,
                    ffi::RGBA,
                    ffi::UNSIGNED_BYTE,
                    std::ptr::null(),
                );
                gl.GenerateMipmap(ffi::TEXTURE_2D);
                gl.BindTexture(ffi::TEXTURE_2D, 0);
                gl.GenFramebuffers(1, &mut self.grid_fbo);
                for slot in &mut self.slots {
                    gl.GenBuffers(1, &mut slot.pbo);
                    gl.BindBuffer(ffi::PIXEL_PACK_BUFFER, slot.pbo);
                    gl.BufferData(
                        ffi::PIXEL_PACK_BUFFER,
                        (GRID_W * GRID_H * 4) as isize,
                        std::ptr::null(),
                        ffi::STREAM_READ,
                    );
                }
                gl.BindBuffer(ffi::PIXEL_PACK_BUFFER, 0);
            }
            let k = self.next;
            if self.slots[k].fence.is_some() {
                self.wanted = true;
                return;
            }
            self.next = (k + 1) % SLOTS;
            self.wanted = false;
            self.started = Some(Instant::now());
            READS.fetch_add(1, Ordering::Relaxed);

            let (mut read, mut draw) = (0, 0);
            gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read);
            gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw);
            let mut from = 0;
            gl.GenFramebuffers(1, &mut from);
            gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, from);
            gl.FramebufferTexture2D(
                ffi::READ_FRAMEBUFFER,
                ffi::COLOR_ATTACHMENT0,
                ffi::TEXTURE_2D,
                copy,
                0,
            );
            gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, self.grid_fbo);
            gl.FramebufferTexture2D(
                ffi::DRAW_FRAMEBUFFER,
                ffi::COLOR_ATTACHMENT0,
                ffi::TEXTURE_2D,
                self.grid,
                0,
            );
            gl.BlitFramebuffer(
                0,
                0,
                w,
                h,
                0,
                0,
                STAGE_W,
                STAGE_H,
                ffi::COLOR_BUFFER_BIT,
                ffi::LINEAR,
            );
            gl.BindTexture(ffi::TEXTURE_2D, self.grid);
            gl.GenerateMipmap(ffi::TEXTURE_2D);
            gl.BindTexture(ffi::TEXTURE_2D, 0);
            gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, self.grid_fbo);
            gl.FramebufferTexture2D(
                ffi::READ_FRAMEBUFFER,
                ffi::COLOR_ATTACHMENT0,
                ffi::TEXTURE_2D,
                self.grid,
                GRID_LEVEL,
            );
            let slot = &mut self.slots[k];
            gl.BindBuffer(ffi::PIXEL_PACK_BUFFER, slot.pbo);
            gl.ReadPixels(
                0,
                0,
                GRID_W,
                GRID_H,
                ffi::RGBA,
                ffi::UNSIGNED_BYTE,
                std::ptr::null_mut(),
            );
            gl.BindBuffer(ffi::PIXEL_PACK_BUFFER, 0);
            slot.stale = false;
            slot.fence = Some(gl.FenceSync(ffi::SYNC_GPU_COMMANDS_COMPLETE, 0) as usize);
            slot.size = size;
            slot.shapes = shapes.to_vec();
            gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
            gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
            gl.DeleteFramebuffers(1, &from);
        }
    }
}

/// The mean colour of the grid cells under each shape (the nearest cell for a shape too small
/// to cover one).
fn averages(cells: &[u8], size: [f32; 2], shapes: &[Outline]) -> [[f32; 3]; MAX_SHAPES] {
    let mut out = [[0.0; 3]; MAX_SHAPES];
    let cell = |cx: i32, cy: i32| {
        let i = ((cy * GRID_W + cx) * 4) as usize;
        [cells[i], cells[i + 1], cells[i + 2]].map(|c| c as f32 / 255.0)
    };
    let at = |cx: i32, cy: i32| {
        (
            (cx as f32 + 0.5) / GRID_W as f32 * size[0],
            (cy as f32 + 0.5) / GRID_H as f32 * size[1],
        )
    };
    for (j, ([x, y, w, h], r)) in shapes.iter().take(MAX_SHAPES).enumerate() {
        let rect = sdf::Rect::new(*x, *y, *w, *h);
        let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
        for cy in 0..GRID_H {
            for cx in 0..GRID_W {
                let (px, py) = at(cx, cy);
                if sdf::round_rect(px, py, rect, *r) < 0.0 {
                    let c = cell(cx, cy);
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                    n += 1.0;
                }
            }
        }
        out[j] = if n > 0.0 {
            sum.map(|s| s / n)
        } else {
            let cx = ((x + w / 2.0) / size[0].max(1.0) * GRID_W as f32) as i32;
            let cy = ((y + h / 2.0) / size[1].max(1.0) * GRID_H as f32) as i32;
            cell(cx.clamp(0, GRID_W - 1), cy.clamp(0, GRID_H - 1))
        };
    }
    out
}

fn ease(
    from: [[f32; 3]; MAX_SHAPES],
    to: [[f32; 3]; MAX_SHAPES],
    dt: f32,
) -> [[f32; 3]; MAX_SHAPES] {
    let k = 1.0 - (-dt / EASE).exp();
    let mut out = from;
    for (o, t) in out.iter_mut().zip(to) {
        for (a, b) in o.iter_mut().zip(t) {
            *a += (b - *a) * k;
        }
    }
    out
}

fn far(a: [[f32; 3]; MAX_SHAPES], b: [[f32; 3]; MAX_SHAPES]) -> bool {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .any(|(x, y)| (x - y).abs() > 0.004)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shape_takes_the_colour_under_itself() {
        // Left half black, right half white.
        let mut cells = vec![0u8; (GRID_W * GRID_H * 4) as usize];
        for cy in 0..GRID_H {
            for cx in GRID_W / 2..GRID_W {
                let i = ((cy * GRID_W + cx) * 4) as usize;
                cells[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let size = [320.0, 160.0];
        let shapes = [
            ([20.0, 40.0, 100.0, 80.0], 40.0),
            ([200.0, 40.0, 100.0, 80.0], 40.0),
        ];
        let c = averages(&cells, size, &shapes);
        assert!(c[0][0] < 0.01, "{:?}", c[0]);
        assert!(c[1][0] > 0.99, "{:?}", c[1]);
    }

    #[test]
    fn the_tint_eases_toward_a_new_background_instead_of_jumping() {
        let dark = [[0.0; 3]; MAX_SHAPES];
        let light = [[1.0; 3]; MAX_SHAPES];
        let one_frame = ease(dark, light, 1.0 / 60.0)[0][0];
        assert!(one_frame > 0.0 && one_frame < 0.2, "{one_frame}");
        let half_second = ease(dark, light, 0.5)[0][0];
        assert!(half_second > 0.9, "{half_second}");
        // A line of text passing under for one frame barely moves it.
        let blip = ease(ease(dark, light, 1.0 / 60.0), dark, 1.0 / 60.0)[0][0];
        assert!(blip < 0.1, "{blip}");
    }
}
