//! Liquid Glass UI's controls (agentwm_gfx::liquid::controls) on screen: each paints its layer
//! beneath the glass, which is uploaded with its mipmaps and drawn under the kit's control
//! shader. They read nothing behind them, so they are drawn as they are wherever they lie.
//! `agentwm msg debug-controls` shows a set of them, which the pointer works.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::Duration};

use agentwm_gfx::liquid::{
    Spring,
    controls::{
        self, CONTROLS_FRAGMENT, CONTROLS_UNIFORMS, CONTROLS_VERTEX, Checkbox, Control, Drawn,
        Layer, LensState, Light, Slider, Switch, Tokens, Touch, Value,
    },
    tokens::Motion,
};
use smithay::{
    backend::renderer::{
        Frame as _,
        element::{Element, Id, Kind, RenderElement},
        gles::{GlesRenderer, ffi},
        utils::{CommitCounter, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale},
};

use crate::{effects::AsGles, state::State};

/// LIGHT: how the light of a press comes up and fades.
const LIGHT_RISE: f32 = 0.24;
const LIGHT_RISE_BOUNCE: f32 = 0.2;
const LIGHT_FADE: f32 = 0.42;

/// One control of the set: where its box lies (logical, from the screen's corner), its light,
/// and what it drew last.
struct Item {
    control: Control,
    at: [f32; 2],
    id: Id,
    commit: CommitCounter,
    glow: Spring,
    glow_at: [f32; 2],
    lit: bool,
    drawn: Option<(Arc<Picture>, [f32; 4], [f32; 4])>,
    moving: bool,
    /// Where the pointer was when it was last drawn.
    seen: Option<[f32; 2]>,
    /// Its shape as last drawn, kept for when only its light changes.
    shape: Option<Drawn>,
}

/// The set of controls shown on a screen.
pub struct Shown {
    output: String,
    dark: bool,
    items: Vec<Item>,
    /// A press that began on a control: it and its release are the controls'.
    grabbed: bool,
    clock: f32,
    last: Option<Duration>,
    /// The panel as painted for a scale, painted again only when that changes.
    panel: Option<(f32, CommitCounter, Arc<Picture>)>,
}

/// A control's layer as uploaded (premultiplied bytes, bottom row first) and its uniforms.
#[derive(Debug)]
pub struct Picture {
    width: i32,
    height: i32,
    bytes: Arc<Vec<u8>>,
    /// Which bytes these are: the texture is uploaded again only when it changes.
    stamp: u64,
    uniforms: Vec<(&'static str, Value)>,
}

fn picture(drawn: &Drawn, tokens: &Tokens, light: Light, dark: bool) -> Picture {
    static STAMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let Layer {
        width,
        height,
        pixels,
        ..
    } = &drawn.layer;
    let mut bytes = Vec::with_capacity(width * height * 4);
    for row in pixels.chunks(*width).rev() {
        for p in row {
            bytes.extend(p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    Picture {
        width: *width as i32,
        height: *height as i32,
        bytes: Arc::new(bytes),
        stamp: STAMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        uniforms: controls::uniforms(drawn, tokens, None, light, dark),
    }
}

/// Builds a [`View`] for one shell-surface [`ControlSnapshot`] at screen offset `origin`.
pub(super) fn view_for_snapshot(
    id: Id,
    commit: CommitCounter,
    snap: &controls::ControlSnapshot,
    origin: [f32; 2],
    pointer: Option<[f32; 2]>,
    scale: f32,
) -> View {
    let (drawn, tokens) = snap.draw(scale);
    let at = [origin[0] + snap.at[0], origin[1] + snap.at[1]];
    let l = &drawn.lens;
    let lens_cx = at[0] + drawn.canvas[0] + l.x * drawn.unit;
    let lens_cy = at[1] + drawn.canvas[1] + l.y * drawn.unit;
    let (aim, aim_mix) = match pointer {
        Some(p) => {
            let (dx, dy) = (p[0] - lens_cx, p[1] - lens_cy);
            let a = (dy.atan2(dx) * (360.0 / std::f32::consts::PI)).round();
            (a * std::f32::consts::PI / 360.0, 1.0)
        }
        None => (-std::f32::consts::FRAC_PI_2, 0.0),
    };
    let light = Light {
        aim,
        aim_mix,
        press: snap.press_light,
    };
    let pic = picture(&drawn, &tokens, light, snap.dark > 0.5);
    let canvas = [
        at[0] + drawn.canvas[0],
        at[1] + drawn.canvas[1],
        drawn.canvas[2],
        drawn.canvas[3],
    ];
    View {
        id,
        commit,
        canvas,
        picture: Arc::new(pic),
    }
}

/// The surface the set sits on, as the site's page around its demos: a panel with no lens.
fn panel(size: [f32; 2], tokens: &Tokens, scale: f32) -> Drawn {
    let mut layer = Layer::new(
        (size[0] * scale).round() as usize,
        (size[1] * scale).round() as usize,
        scale,
    );
    layer.round_rect([0.0, 0.0, size[0], size[1]], 24.0, tokens.surface, 1.0);
    let lens = LensState {
        visible: false,
        ..controls::pressed_lens(0.0, [2.0, 2.0], [2.0, 2.0], 0.0, controls::SLIDER_OPTICS)
    };
    Drawn {
        canvas: [0.0, 0.0, size[0], size[1]],
        unit: 1.0,
        layer,
        lens,
    }
}

const PANEL: [f32; 2] = [360.0, 240.0];

impl Shown {
    fn new(output: String, dark: bool, screen: [f32; 2]) -> Shown {
        let x = ((screen[0] - PANEL[0]) / 2.0).round();
        let y = ((screen[1] - PANEL[1]) / 2.0).round();
        let item = |control, at: [f32; 2]| Item {
            control,
            at: [x + at[0], y + at[1]],
            id: Id::new(),
            commit: CommitCounter::default(),
            glow: Spring::default(),
            glow_at: [0.0; 2],
            lit: false,
            drawn: None,
            moving: true,
            seen: None,
            shape: None,
        };
        Shown {
            output,
            dark,
            items: vec![
                item(Control::Switch(Switch::new(true, 28.0)), [40.0, 40.0]),
                item(
                    Control::Checkbox(Checkbox::new(true, 22.0, false)),
                    [40.0, 98.0],
                ),
                item(
                    Control::Checkbox(Checkbox::new(false, 22.0, true)),
                    [90.0, 98.0],
                ),
                item(
                    Control::Slider(Slider::new(0.4, 280.0, 12.0)),
                    [40.0, 150.0],
                ),
            ],
            grabbed: false,
            clock: 0.0,
            last: None,
            panel: None,
        }
    }

    fn panel_at(&self) -> [f32; 2] {
        let first = self.items[0].at;
        [first[0] - 40.0, first[1] - 40.0]
    }
}

fn over(item: &Item, p: [f32; 2]) -> bool {
    let [w, h] = item.control.size();
    p[0] >= item.at[0] && p[1] >= item.at[1] && p[0] <= item.at[0] + w && p[1] <= item.at[1] + h
}

impl State {
    /// Shows the set of controls on `output`, or takes it away.
    pub fn show_controls(&mut self, output: Option<String>, dark: bool) {
        self.glass.controls = output.and_then(|name| {
            let o = self.space.outputs().find(|o| o.name() == name)?;
            let g = self.space.output_geometry(o)?;
            Some(Shown::new(name, dark, [g.size.w as f32, g.size.h as f32]))
        });
        self.redraw_requested = true;
    }

    /// The pointer where the controls' screen has it, if on it.
    fn controls_pointer(&self, output: &str) -> Option<[f32; 2]> {
        let p = self.seat.get_pointer()?.current_location();
        let o = self.space.outputs().find(|o| o.name() == output)?;
        let g = self.space.output_geometry(o)?;
        let (x, y) = (p.x - g.loc.x as f64, p.y - g.loc.y as f64);
        (x >= 0.0 && y >= 0.0 && x < g.size.w as f64 && y < g.size.h as f64)
            .then_some([x as f32, y as f32])
    }

    /// Whether this press or release of a pointer button belongs to the controls: one that
    /// lands on a control, and its release.
    pub fn controls_take_button(&mut self, pressed: bool) -> bool {
        let Some(name) = self.glass.controls.as_ref().map(|s| s.output.clone()) else {
            return false;
        };
        let at = self.controls_pointer(&name);
        let shown = self.glass.controls.as_mut().expect("shown");
        if pressed {
            let on = at.is_some_and(|p| shown.items.iter().any(|i| over(i, p)));
            shown.grabbed |= on;
            on
        } else {
            std::mem::take(&mut shown.grabbed)
        }
    }

    /// Moves the controls on and paints what changed; their views for `output`.
    pub fn controls_views(&mut self, output: &str, now: Duration, scale: f32) -> Vec<View> {
        let Some(name) = self.glass.controls.as_ref().map(|s| s.output.clone()) else {
            return Vec::new();
        };
        if name != output {
            return Vec::new();
        }
        let pointer = self.controls_pointer(output);
        let down = !self.glass.held.is_empty();
        let shown = self.glass.controls.as_mut().expect("shown");
        let dt = shown
            .last
            .map_or(0.0, |l| now.saturating_sub(l).as_secs_f32())
            .min(1.0 / 30.0);
        shown.last = Some(now);
        shown.clock += dt;
        let tokens = if shown.dark {
            Tokens::dark()
        } else {
            Tokens::light()
        };
        let mut views = Vec::new();
        let base = shown.panel_at();
        if shown.panel.as_ref().is_none_or(|p| p.0 != scale) {
            let mut commit = shown
                .panel
                .as_ref()
                .map_or_else(CommitCounter::default, |p| p.1);
            commit.increment();
            let pic = picture(
                &panel(PANEL, &tokens, scale),
                &tokens,
                Light::default(),
                shown.dark,
            );
            shown.panel = Some((scale, commit, Arc::new(pic)));
        }
        let (_, commit, pic) = shown.panel.as_ref().expect("painted above");
        let surface = View {
            id: panel_id(),
            commit: *commit,
            canvas: [base[0], base[1], PANEL[0], PANEL[1]],
            picture: pic.clone(),
        };
        for item in shown.items.iter_mut() {
            let touch = Touch {
                at: pointer.map(|p| [p[0] - item.at[0], p[1] - item.at[1]]),
                down: down && shown.grabbed,
            };
            let moved = item.control.step(touch, shown.clock, dt);
            // The light of a press stays where the press began on the lens (`pointerLight`).
            let held = touch.down;
            let lens_now = item.drawn.as_ref().map(|d| d.1);
            if held && !item.lit {
                if let (Some([lx, ly, hx, hy]), Some(p)) = (lens_now, pointer)
                    && (p[0] - lx).abs() <= hx
                    && (p[1] - ly).abs() <= hy
                {
                    item.lit = true;
                    item.glow_at = [p[0] - lx, p[1] - ly];
                }
            } else if !touch.down {
                item.lit = false;
            }
            let motion = if item.lit {
                Motion {
                    omega: 2.0 * std::f32::consts::PI / LIGHT_RISE,
                    zeta: (1.0 - LIGHT_RISE_BOUNCE).clamp(0.05, 1.0),
                }
            } else {
                Motion {
                    omega: 2.0 * std::f32::consts::PI / LIGHT_FADE,
                    zeta: 1.0,
                }
            };
            let glowing = item.glow.step(item.lit as u8 as f32, motion, dt);
            let lens_at = lens_now.map_or(item.at, |l| [l[0], l[1]]);
            let aim = match pointer {
                Some(p) => {
                    let (dx, dy) = (p[0] - lens_at[0], p[1] - lens_at[1]);
                    let a = (dy.atan2(dx) * (360.0 / std::f32::consts::PI)).round();
                    (a * std::f32::consts::PI / 360.0, 1.0)
                }
                None => (-std::f32::consts::FRAC_PI_2, 0.0),
            };
            let light = Light {
                aim: aim.0,
                aim_mix: aim.1,
                press: (item.glow.x > 0.0).then_some((item.glow_at, item.glow.x)),
            };
            // (The light follows the pointer: it is drawn again when the pointer moved.)
            let changed =
                moved || glowing || item.moving || item.drawn.is_none() || pointer != item.seen;
            item.seen = pointer;
            item.moving = moved || glowing;
            let reshape = moved || item.shape.is_none() || item.drawn.is_none();
            if changed && !reshape {
                // Only its light moved: the same layer with new uniforms.
                if let (Some(shape), Some((old, lens, canvas))) = (&item.shape, &item.drawn) {
                    let uniforms = controls::uniforms(shape, &tokens, None, light, shown.dark);
                    if uniforms != old.uniforms {
                        let pic = Picture {
                            width: old.width,
                            height: old.height,
                            bytes: old.bytes.clone(),
                            stamp: old.stamp,
                            uniforms,
                        };
                        item.commit.increment();
                        item.drawn = Some((Arc::new(pic), *lens, *canvas));
                    }
                }
            } else if changed {
                let drawn = item.control.draw(&tokens, scale);
                let l = &drawn.lens;
                let lens = [
                    item.at[0] + drawn.canvas[0] + l.x * drawn.unit,
                    item.at[1] + drawn.canvas[1] + l.y * drawn.unit,
                    l.hx * l.stretch_x * drawn.unit,
                    l.hy * l.stretch_y * drawn.unit,
                ];
                let canvas = [
                    item.at[0] + drawn.canvas[0],
                    item.at[1] + drawn.canvas[1],
                    drawn.canvas[2],
                    drawn.canvas[3],
                ];
                let mut pic = picture(&drawn, &tokens, light, shown.dark);
                if let Some((old, _, _)) = &item.drawn
                    && old.bytes == pic.bytes
                {
                    pic.bytes = old.bytes.clone();
                    pic.stamp = old.stamp;
                }
                let same = item.drawn.as_ref().is_some_and(|(old, _, _)| {
                    old.stamp == pic.stamp && old.uniforms == pic.uniforms
                });
                if !same {
                    item.commit.increment();
                    item.drawn = Some((Arc::new(pic), lens, canvas));
                }
                item.shape = Some(drawn);
            }
            let (pic, _, drawn_canvas) = item.drawn.as_ref().expect("drawn above");
            views.push(View {
                id: item.id.clone(),
                commit: item.commit,
                canvas: *drawn_canvas,
                picture: pic.clone(),
            });
        }
        // Drawn first in the list, the front: the panel goes last, under them.
        views.push(surface);
        views
    }

    pub fn controls_animating(&self) -> bool {
        self.glass
            .controls
            .as_ref()
            .is_some_and(|s| s.grabbed || s.items.iter().any(|i| i.moving))
    }
}

fn panel_id() -> Id {
    static ID: std::sync::OnceLock<Id> = std::sync::OnceLock::new();
    ID.get_or_init(Id::new).clone()
}

/// A control as drawn now: its canvas, logical from the screen's corner, and its picture.
#[derive(Debug, Clone)]
pub struct View {
    id: Id,
    commit: CommitCounter,
    canvas: [f32; 4],
    picture: Arc<Picture>,
}

/// The program for the controls, its uniform block and the textures of their layers.
#[derive(Debug)]
struct Program {
    id: u32,
    quad: u32,
    clear: u32,
    block: u32,
    offsets: Vec<usize>,
    size: usize,
    layers: HashMap<Id, (u32, u64)>,
}

type Made = Rc<RefCell<Option<Program>>>;

unsafe fn make(gl: &ffi::Gles2) -> Result<Program, String> {
    unsafe {
        let vertex = super::liquid::compile(gl, ffi::VERTEX_SHADER, CONTROLS_VERTEX)?;
        let fragment = super::liquid::compile(gl, ffi::FRAGMENT_SHADER, CONTROLS_FRAGMENT)?;
        let id = gl.CreateProgram();
        gl.AttachShader(id, vertex);
        gl.AttachShader(id, fragment);
        gl.BindAttribLocation(id, 0, c"aPos".as_ptr());
        gl.BindAttribLocation(id, 1, c"aUv".as_ptr());
        gl.LinkProgram(id);
        gl.DeleteShader(vertex);
        gl.DeleteShader(fragment);
        let mut ok = 0;
        gl.GetProgramiv(id, ffi::LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 4096];
            let mut len = 0;
            gl.GetProgramInfoLog(id, 4096, &mut len, log.as_mut_ptr() as *mut _);
            return Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned());
        }
        let index = gl.GetUniformBlockIndex(id, c"Lens".as_ptr());
        if index == ffi::INVALID_INDEX {
            return Err("no Lens block".into());
        }
        gl.UniformBlockBinding(id, index, 0);
        let mut size = 0;
        gl.GetActiveUniformBlockiv(id, index, ffi::UNIFORM_BLOCK_DATA_SIZE, &mut size);
        let names: Vec<std::ffi::CString> = CONTROLS_UNIFORMS
            .iter()
            .map(|n| std::ffi::CString::new(*n).expect("no nul"))
            .collect();
        let pointers: Vec<*const i8> = names.iter().map(|n| n.as_ptr()).collect();
        let mut indices = vec![0u32; names.len()];
        gl.GetUniformIndices(
            id,
            names.len() as i32,
            pointers.as_ptr(),
            indices.as_mut_ptr(),
        );
        let mut offsets = vec![0i32; names.len()];
        gl.GetActiveUniformsiv(
            id,
            names.len() as i32,
            indices.as_ptr(),
            ffi::UNIFORM_OFFSET,
            offsets.as_mut_ptr(),
        );
        let mut block = 0;
        gl.GenBuffers(1, &mut block);
        let mut quad = 0;
        gl.GenBuffers(1, &mut quad);
        let mut clear = 0;
        gl.GenTextures(1, &mut clear);
        gl.BindTexture(ffi::TEXTURE_2D, clear);
        let none = [0u8; 4];
        gl.TexImage2D(
            ffi::TEXTURE_2D,
            0,
            ffi::RGBA as i32,
            1,
            1,
            0,
            ffi::RGBA,
            ffi::UNSIGNED_BYTE,
            none.as_ptr() as *const _,
        );
        gl.BindTexture(ffi::TEXTURE_2D, 0);
        Ok(Program {
            id,
            quad,
            clear,
            block,
            offsets: offsets.iter().map(|o| (*o).max(0) as usize / 4).collect(),
            size: size.max(0) as usize / 4,
            layers: HashMap::new(),
        })
    }
}

fn ready(renderer: &mut GlesRenderer) -> Option<Made> {
    struct Held(Made);
    let data = renderer.egl_context().user_data();
    if let Some(Held(made)) = data.get::<Held>() {
        return made.borrow().is_some().then(|| made.clone());
    }
    let made = renderer
        .with_context(|gl| unsafe { make(gl) })
        .map_err(|e| e.to_string())
        .and_then(|r| r)
        .map_err(|e| tracing::warn!("glass controls are off, their shader did not compile: {e}"))
        .ok();
    let ok = made.is_some();
    let made: Made = Rc::new(RefCell::new(made));
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| Held(made.clone()));
    ok.then_some(made)
}

/// One control on screen.
#[derive(Debug, Clone)]
pub struct ControlElement {
    view: View,
    canvas: Rectangle<f64, Physical>,
    area: Rectangle<i32, Physical>,
    program: Made,
}

impl ControlElement {
    pub fn of<R: AsGles>(
        renderer: &mut R,
        views: &[View],
        scale: f64,
        screen: smithay::utils::Size<i32, Physical>,
    ) -> Vec<ControlElement> {
        let Some(program) = ready(renderer.gles()) else {
            return Vec::new();
        };
        let whole = Rectangle::from_size(screen);
        views
            .iter()
            .filter_map(|v| {
                let [x, y, w, h] = v.canvas.map(|c| c as f64 * scale);
                let canvas = Rectangle::new(Point::from((x, y)), (w, h).into());
                let area = canvas.to_i32_up().intersection(whole)?;
                Some(ControlElement {
                    view: v.clone(),
                    canvas,
                    area,
                    program: program.clone(),
                })
            })
            .collect()
    }
}

impl Element for ControlElement {
    fn id(&self) -> &Id {
        &self.view.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.view.commit
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((self.area.size.w as f64, self.area.size.h as f64).into())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.area
    }
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: AsGles> RenderElement<R> for ControlElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        let frame_gl = R::gles_frame(frame);
        let turn = frame_gl.transformation();
        let screen = frame_gl.output_size();
        let native = turn.transform_size(screen);
        let to_ndc = |x: f64, y: f64| {
            let q = turn.transform_point_in(Point::<f64, Physical>::from((x, y)), &screen.to_f64());
            [
                (2.0 * q.x / native.w as f64 - 1.0) as f32,
                (2.0 * q.y / native.h as f64 - 1.0) as f32,
            ]
        };
        let c = self.canvas;
        let (x0, y0, x1, y1) = (c.loc.x, c.loc.y, c.loc.x + c.size.w, c.loc.y + c.size.h);
        let corner = |x: f64, y: f64| {
            let [a, b] = to_ndc(x, y);
            let u = ((x - x0) / (x1 - x0).max(1.0)) as f32;
            let v = 1.0 - ((y - y0) / (y1 - y0).max(1.0)) as f32;
            [a, b, u, v]
        };
        // Only where the screen is drawn again this frame: elsewhere the layer is already there,
        // and blending it twice would leave its soft edges darker each frame.
        let quad: Vec<[f32; 4]> = damage
            .iter()
            .filter_map(|d| {
                Rectangle::new(dst.loc + d.loc, d.size)
                    .to_f64()
                    .intersection(c)
            })
            .flat_map(|r| {
                let (a, b) = (r.loc, r.loc + r.size);
                [
                    corner(a.x, a.y),
                    corner(b.x, a.y),
                    corner(a.x, b.y),
                    corner(b.x, b.y),
                ]
            })
            .collect();
        if quad.is_empty() {
            return Ok(());
        }
        let view = self.view.clone();
        let made = self.program.clone();
        frame_gl
            .with_context(|gl| unsafe {
                let mut made = made.borrow_mut();
                let Some(program) = made.as_mut() else {
                    return;
                };
                let pic = &view.picture;
                let scissor = gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE;
                gl.Disable(ffi::SCISSOR_TEST);
                // The layer, uploaded again only when it changed, with its mipmaps for the frost.
                let (tex, had) = *program.layers.entry(view.id.clone()).or_insert_with(|| {
                    let mut t = 0;
                    gl.GenTextures(1, &mut t);
                    (t, 0)
                });
                gl.ActiveTexture(ffi::TEXTURE0);
                gl.BindTexture(ffi::TEXTURE_2D, tex);
                if had != pic.stamp {
                    // Whatever smithay left for its own uploads is put aside.
                    let (mut align, mut row, mut unpack) = (0, 0, 0);
                    gl.GetIntegerv(ffi::UNPACK_ALIGNMENT, &mut align);
                    gl.GetIntegerv(ffi::UNPACK_ROW_LENGTH, &mut row);
                    gl.GetIntegerv(ffi::PIXEL_UNPACK_BUFFER_BINDING, &mut unpack);
                    gl.BindBuffer(ffi::PIXEL_UNPACK_BUFFER, 0);
                    gl.PixelStorei(ffi::UNPACK_ALIGNMENT, 1);
                    gl.PixelStorei(ffi::UNPACK_ROW_LENGTH, 0);
                    gl.TexImage2D(
                        ffi::TEXTURE_2D,
                        0,
                        ffi::RGBA8 as i32,
                        pic.width,
                        pic.height,
                        0,
                        ffi::RGBA,
                        ffi::UNSIGNED_BYTE,
                        pic.bytes.as_ptr() as *const _,
                    );
                    gl.PixelStorei(ffi::UNPACK_ALIGNMENT, align);
                    gl.PixelStorei(ffi::UNPACK_ROW_LENGTH, row);
                    gl.BindBuffer(ffi::PIXEL_UNPACK_BUFFER, unpack as u32);
                    gl.GenerateMipmap(ffi::TEXTURE_2D);
                    program.layers.insert(view.id.clone(), (tex, pic.stamp));
                }
                gl.TexParameteri(
                    ffi::TEXTURE_2D,
                    ffi::TEXTURE_MIN_FILTER,
                    ffi::LINEAR_MIPMAP_LINEAR as i32,
                );
                gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_MAG_FILTER, ffi::LINEAR as i32);
                gl.TexParameteri(
                    ffi::TEXTURE_2D,
                    ffi::TEXTURE_WRAP_S,
                    ffi::CLAMP_TO_EDGE as i32,
                );
                gl.TexParameteri(
                    ffi::TEXTURE_2D,
                    ffi::TEXTURE_WRAP_T,
                    ffi::CLAMP_TO_EDGE as i32,
                );
                gl.ActiveTexture(ffi::TEXTURE1);
                gl.BindTexture(ffi::TEXTURE_2D, program.clear);
                gl.UseProgram(program.id);
                gl.Uniform1i(gl.GetUniformLocation(program.id, c"uBack".as_ptr()), 0);
                gl.Uniform1i(gl.GetUniformLocation(program.id, c"uFront".as_ptr()), 1);
                let mut block = vec![0f32; program.size];
                for (name, value) in &pic.uniforms {
                    let Some(i) = CONTROLS_UNIFORMS.iter().position(|n| n == name) else {
                        continue;
                    };
                    let at = program.offsets[i];
                    let values: &[f32] = match value {
                        Value::F1(a) => std::slice::from_ref(a),
                        Value::F2(a) => a,
                        Value::F3(a) => a,
                        Value::F4(a) => a,
                    };
                    block[at..at + values.len()].copy_from_slice(values);
                }
                let mut bound = 0;
                gl.GetIntegerv(ffi::UNIFORM_BUFFER_BINDING, &mut bound);
                gl.BindBuffer(ffi::UNIFORM_BUFFER, program.block);
                gl.BufferData(
                    ffi::UNIFORM_BUFFER,
                    (block.len() * 4) as isize,
                    block.as_ptr() as *const _,
                    ffi::DYNAMIC_DRAW,
                );
                gl.BindBufferBase(ffi::UNIFORM_BUFFER, 0, program.block);
                let mut vao = 0;
                gl.GetIntegerv(ffi::VERTEX_ARRAY_BINDING, &mut vao);
                gl.BindVertexArray(0);
                gl.BindBuffer(ffi::ARRAY_BUFFER, program.quad);
                gl.BufferData(
                    ffi::ARRAY_BUFFER,
                    std::mem::size_of_val(quad.as_slice()) as isize,
                    quad.as_ptr() as *const _,
                    ffi::STREAM_DRAW,
                );
                gl.EnableVertexAttribArray(0);
                gl.VertexAttribPointer(0, 2, ffi::FLOAT, ffi::FALSE, 16, std::ptr::null());
                // smithay draws its quads instanced: its divisors are put aside for this draw.
                let mut divisors = [0i32; 2];
                for (i, d) in divisors.iter_mut().enumerate() {
                    gl.GetVertexAttribiv(i as u32, ffi::VERTEX_ATTRIB_ARRAY_DIVISOR, d);
                    gl.VertexAttribDivisor(i as u32, 0);
                }
                gl.EnableVertexAttribArray(1);
                gl.VertexAttribPointer(1, 2, ffi::FLOAT, ffi::FALSE, 16, 8 as *const _);
                gl.Viewport(0, 0, native.w, native.h);
                gl.Enable(ffi::BLEND);
                gl.BlendFunc(ffi::ONE, ffi::ONE_MINUS_SRC_ALPHA);
                for i in 0..quad.len() / 4 {
                    gl.DrawArrays(ffi::TRIANGLE_STRIP, (4 * i) as i32, 4);
                }
                gl.DisableVertexAttribArray(0);
                gl.DisableVertexAttribArray(1);
                for (i, d) in divisors.iter().enumerate() {
                    gl.VertexAttribDivisor(i as u32, *d as u32);
                }
                gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
                gl.BindBufferBase(ffi::UNIFORM_BUFFER, 0, 0);
                gl.BindBuffer(ffi::UNIFORM_BUFFER, bound as u32);
                gl.BindVertexArray(vao as u32);
                gl.UseProgram(0);
                gl.ActiveTexture(ffi::TEXTURE1);
                gl.BindTexture(ffi::TEXTURE_2D, 0);
                gl.ActiveTexture(ffi::TEXTURE0);
                gl.BindTexture(ffi::TEXTURE_2D, 0);
                if scissor {
                    gl.Enable(ffi::SCISSOR_TEST);
                }
            })
            .map_err(R::from_gles)
    }
}
