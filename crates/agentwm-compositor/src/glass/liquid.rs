//! Draws Liquid Glass UI's glass (agentwm_gfx::liquid) with a GL program of its own: the kit's
//! shader wants GLSL ES 3.00, mipmaps of what is behind and several textures, none of which
//! smithay's texture shaders give. What is on screen under the glass's canvas is copied, its
//! mipmaps made, and the shader drawn over the canvas.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use agentwm_gfx::liquid::{self, Frame, Lens, Value, edge::Glint};
use smithay::{
    backend::renderer::{
        Frame as _,
        element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
        gles::{GlesRenderer, ffi},
        utils::{CommitCounter, DamageBag, DamageSet, DamageSnapshot, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size},
};

use crate::effects::AsGles;

/// The program, its uniforms' places, its quad and a clear texture for the content layer.
#[derive(Debug)]
struct Program {
    id: u32,
    places: HashMap<&'static str, i32>,
    quad: u32,
    clear: u32,
    /// Each glass's copy of what is behind, with room for its mipmaps: by screen and slot, its
    /// size and whether it holds a copy yet.
    copies: HashMap<(u64, usize), (u32, i32, i32, bool)>,
}

/// Made the first time a GL context draws liquid glass; None when it could not be.
type Made = Rc<RefCell<Option<Program>>>;

const SAMPLERS: [(&str, u32); 4] = [
    ("uBack", 0),
    ("uFront", 1),
    ("uAround", 2),
    ("uFrostPic", 3),
];

pub(super) unsafe fn compile(gl: &ffi::Gles2, kind: u32, source: &str) -> Result<u32, String> {
    unsafe {
        let shader = gl.CreateShader(kind);
        let text = std::ffi::CString::new(source).map_err(|e| e.to_string())?;
        gl.ShaderSource(shader, 1, &text.as_ptr(), std::ptr::null());
        gl.CompileShader(shader);
        let mut ok = 0;
        gl.GetShaderiv(shader, ffi::COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 4096];
            let mut len = 0;
            gl.GetShaderInfoLog(shader, 4096, &mut len, log.as_mut_ptr() as *mut _);
            gl.DeleteShader(shader);
            return Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned());
        }
        Ok(shader)
    }
}

unsafe fn make(gl: &ffi::Gles2) -> Result<Program, String> {
    unsafe {
        let version = gl.GetString(ffi::SHADING_LANGUAGE_VERSION);
        if version.is_null() {
            return Err("no shading language version".into());
        }
        let vertex = compile(gl, ffi::VERTEX_SHADER, liquid::VERTEX)?;
        // The kit's main with the theme tint and background hint (agentwm_gfx::tint) added to
        // the glass's colour before its light, then all of its output faded as a whole.
        let rest = "glass = mix(glass, mix(uColor, uBlobLook.rgb, own), frostCover * step(0.5, uTextured));";
        let source = liquid::fragment()
            .replacen(
                rest,
                &format!(
                    "{rest}\n  glass = clamp(glass + mix(uTintShift, uBlobShift, own), 0.0, 1.0);"
                ),
                1,
            )
            .replacen(
                "void main() {",
                "uniform vec3 uTintShift, uBlobShift;\nvoid glassMain() {",
                1,
            )
            + "\nuniform float uFade;\nvoid main() {\n  glassMain();\n  outColor *= uFade;\n}\n";
        let fragment = compile(gl, ffi::FRAGMENT_SHADER, &source)?;
        let id = gl.CreateProgram();
        gl.AttachShader(id, vertex);
        gl.AttachShader(id, fragment);
        gl.BindAttribLocation(id, 0, c"a".as_ptr());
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
            places: HashMap::new(),
            quad,
            clear,
            copies: HashMap::new(),
        })
    }
}

impl Program {
    /// The copy texture of `slot`, `w` by `h` with every mip level, made or remade to that size,
    /// and whether it holds a copy yet.
    unsafe fn copy(&mut self, gl: &ffi::Gles2, slot: (u64, usize), w: i32, h: i32) -> (u32, bool) {
        if let Some(&(tex, cw, ch, held)) = self.copies.get(&slot) {
            if (cw, ch) == (w, h) {
                return (tex, held);
            }
            unsafe { gl.DeleteTextures(1, &tex) };
        }
        let levels = (w.max(h).max(1) as f32).log2().floor() as i32 + 1;
        let mut tex = 0;
        unsafe {
            gl.GenTextures(1, &mut tex);
            gl.BindTexture(ffi::TEXTURE_2D, tex);
            gl.TexStorage2D(ffi::TEXTURE_2D, levels, ffi::RGBA8, w, h);
            gl.BindTexture(ffi::TEXTURE_2D, 0);
        }
        self.copies.insert(slot, (tex, w, h, false));
        (tex, false)
    }

    unsafe fn place(&mut self, gl: &ffi::Gles2, name: &'static str) -> i32 {
        *self.places.entry(name).or_insert_with(|| {
            let text = std::ffi::CString::new(name).expect("uniform names have no nul");
            unsafe { gl.GetUniformLocation(self.id, text.as_ptr()) }
        })
    }

    unsafe fn set(&mut self, gl: &ffi::Gles2, name: &'static str, value: Value) {
        unsafe {
            let at = self.place(gl, name);
            if at < 0 {
                return;
            }
            match value {
                Value::F1(a) => gl.Uniform1f(at, a),
                Value::F2([a, b]) => gl.Uniform2f(at, a, b),
                Value::F3([a, b, c]) => gl.Uniform3f(at, a, b, c),
                Value::F4([a, b, c, d]) => gl.Uniform4f(at, a, b, c, d),
            }
        }
    }
}

/// This GL context's program for liquid glass, made the first time; None when it cannot draw it.
/// Compiles the program on this GL context if it is not yet.
pub fn warm(renderer: &mut GlesRenderer) {
    let _ = ready(renderer);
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
        .map_err(|e| tracing::warn!("liquid glass is off, its shader did not compile: {e}"))
        .ok();
    let ok = made.is_some();
    let made: Made = Rc::new(RefCell::new(made));
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| Held(made.clone()));
    ok.then_some(made)
}

/// One glass on screen: its lens, its canvas on the screen and its own copy of what is behind.
#[derive(Debug, Clone)]
pub struct LiquidElement {
    id: Id,
    commit: CommitCounter,
    /// The canvas, physical, on the screen as drawn; the part of it on screen.
    canvas: Rectangle<i32, Physical>,
    area: Rectangle<i32, Physical>,
    /// Which copy it uses, what it copies (the canvas and as far around it as the rim
    /// mirrors, on screen) and that copy's size as the framebuffer holds it.
    slot: usize,
    copy: Rectangle<i32, Physical>,
    held: Size<i32, Physical>,
    lens: Lens,
    frame: Frame,
    program: Made,
    /// Reads what is under the glass, for the colour of the page it stands on: the body, physical
    /// on the screen as drawn, its radius, and the screen's scale.
    probe: Option<(super::probe::Shared, Rectangle<f64, Physical>, f32, f64)>,
    /// Its lens's place in the list it was made from, and how light a page it stands on (eased;
    /// none for tinted glass, or before it is known).
    index: usize,
    light: Option<f32>,
    /// How far it has faded in: all of it, light and rim included, is mixed with what is
    /// behind by this much.
    fade: f32,
    /// Added to the colour of the glass and of its blob: the theme tint and the hint of what is
    /// behind it.
    tint: [[f32; 3]; 2],
    /// The screen whose copy it uses, set by `settle`.
    screen: u64,
    /// Set by `settle`: whether a copy taken now may show a changed backdrop.
    fresh_backdrop: bool,
    /// Set on the element that draws only the glint of this glass's edge, over the glass.
    glint: Option<GlintDraw>,
}

/// A glint as one frame draws it, and where it changed since the frames before.
#[derive(Debug, Clone)]
struct GlintDraw {
    glint: Glint,
    damage: DamageSnapshot<i32, Physical>,
}

/// One panel's glint between frames.
struct GlintState {
    glint: Glint,
    last: Duration,
    places: Vec<Rectangle<i32, Physical>>,
    damage: DamageBag<i32, Physical>,
    seen: bool,
}

/// The glints of one screen's panels, stepped once for a frame. Each is an element of its own that
/// stays as long as its panel does, also unlit: one that came and went would have every glass on
/// the screen copy what is behind it again.
pub struct Glints {
    screen: u64,
    now: Option<Duration>,
    held: bool,
}

impl Glints {
    /// For the screen `screen`, at `now` on the animation clock (None: animations are off).
    /// `held`: a picture for a program, which leaves panels out and is not a frame of the screen: it
    /// shows the glints as they are, and neither moves them nor lets any go.
    pub fn new(screen: u64, now: Option<Duration>, held: bool) -> Glints {
        Glints { screen, now, held }
    }

    /// The glint over `glass` with the user's pointer at `pointer`, logical from the screen's
    /// corner; None for glass without a panel's edge.
    pub fn of(
        &mut self,
        glass: &LiquidElement,
        pointer: Option<[f32; 2]>,
    ) -> Option<LiquidElement> {
        let lens = &glass.lens;
        if lens.quiet_edge().iter().all(|q| *q <= 0.0) {
            return None;
        }
        let scale = glass.frame.scale as f64;
        GLINTS.with(|all| {
            let mut all = all.borrow_mut();
            if self.held {
                return all
                    .get(&(self.screen, glass.slot))
                    .map(|state| over(glass, state));
            }
            let state = all
                .entry((self.screen, glass.slot))
                .or_insert_with(|| GlintState {
                    glint: Glint::default(),
                    last: self.now.unwrap_or_default(),
                    places: Vec::new(),
                    damage: DamageBag::default(),
                    seen: true,
                });
            state.seen = true;
            let was = state.glint;
            let dt = self
                .now
                .map(|now| now.saturating_sub(state.last).as_secs_f32());
            state.last = self.now.unwrap_or(state.last);
            if state.glint.step(lens, pointer, dt) {
                super::probe::SETTLING.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // Only what it lights now and lit before is drawn; when the glass itself changed,
            // that draws all of it anyway.
            let lit = was.strength() > 0.0 || state.glint.strength() > 0.0;
            if lit && was != state.glint {
                let places: Vec<_> = state
                    .glint
                    .places(lens)
                    .into_iter()
                    .map(|[x, y, w, h]| {
                        let at = |v: f32| v as f64 * scale;
                        let (x0, y0) = (at(x).floor() as i32, at(y).floor() as i32);
                        let (x1, y1) = (at(x + w).ceil() as i32, at(y + h).ceil() as i32);
                        Rectangle::new(
                            glass.canvas.loc - glass.area.loc + Point::from((x0, y0)),
                            Size::from((x1 - x0, y1 - y0)),
                        )
                    })
                    .collect();
                let before = std::mem::replace(&mut state.places, places);
                state
                    .damage
                    .add(before.into_iter().chain(state.places.iter().copied()));
            }
            Some(over(glass, state))
        })
    }

    /// Lets go of the glints of panels that are gone.
    pub fn done(self) {
        if self.held {
            return;
        }
        GLINTS.with(|all| {
            all.borrow_mut()
                .retain(|(screen, _), g| *screen != self.screen || std::mem::take(&mut g.seen));
        });
    }
}

/// The element that draws the glint `state` over `glass`.
fn over(glass: &LiquidElement, state: &GlintState) -> LiquidElement {
    LiquidElement {
        id: glint_id(glass.slot),
        glint: Some(GlintDraw {
            glint: state.glint,
            damage: state.damage.snapshot(),
        }),
        probe: None,
        ..glass.clone()
    }
}

/// The id of the glint over the glass drawn from copy `slot`.
fn glint_id(slot: usize) -> Id {
    thread_local! {
        static IDS: RefCell<HashMap<usize, Id>> = RefCell::default();
    }
    IDS.with(|ids| ids.borrow_mut().entry(slot).or_insert_with(Id::new).clone())
}

/// A value as the key holds it: rounded to 1/4096, far below what a frame can show, so that a
/// tone eased a last few float bits after a read does not count as a change (that change would
/// bring a copy, the copy a read, and the read the next such change, about ten times a second).
fn fine(x: f32) -> i64 {
    (x as f64 * 4096.0).round() as i64
}

/// How many times glass copied what is behind it, for tests of what drawing costs.
pub static COPIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Each glass's key, place and commit as last drawn, and whether a copy since its last read went
/// unread, by screen and slot.
type Settled = HashMap<(u64, usize), (u64, u64, CommitCounter, bool)>;

thread_local! {
    static GLINTS: RefCell<HashMap<(u64, usize), GlintState>> = RefCell::default();
    static SETTLED: RefCell<Settled> =
        RefCell::new(HashMap::new());
}

impl LiquidElement {
    /// Its lens's index and how light its glass came out (the theme's, nudged), if known.
    pub fn light(&self) -> Option<(usize, f32)> {
        self.light.map(|l| (self.index, l))
    }

    pub fn over(&self) -> bool {
        self.lens.over
    }

    /// Faded in by `alpha` as a whole (a lens's own opacity only weakens its frost and bend).
    pub fn faded(mut self, alpha: f32) -> LiquidElement {
        self.fade = (self.lens.fade * alpha).clamp(0.0, 1.0);
        self
    }

    /// Everything it draws from apart from what is behind it: its shape, its params, its place
    /// and its fade. Two frames with the same key draw the same over the same backdrop.
    fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (name, value) in self.lens.uniforms(&self.frame) {
            name.hash(&mut h);
            let v: &[f32] = match &value {
                Value::F1(a) => std::slice::from_ref(a),
                Value::F2(a) => a,
                Value::F3(a) => a,
                Value::F4(a) => a,
            };
            for x in v {
                fine(*x).hash(&mut h);
            }
        }
        for r in [self.canvas, self.copy] {
            (r.loc.x, r.loc.y, r.size.w, r.size.h).hash(&mut h);
        }
        (self.held.w, self.held.h).hash(&mut h);
        fine(self.fade).hash(&mut h);
        self.tint.map(|t| t.map(fine)).hash(&mut h);
        self.lens.probe_only.hash(&mut h);
        h.finish()
    }

    /// Gives it its commit on the screen `screen`: a new one only when what it draws from
    /// changed, or when its probe wants a read that is due (the damage tracker then copies what
    /// is behind it again, and the read is taken from that copy). Otherwise it keeps the last,
    /// and the damage tracker copies what is behind it only when something there changed.
    pub fn settle(&mut self, screen: u64) {
        use std::hash::{Hash, Hasher};
        self.screen = screen;
        let key = self.key();
        let place = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let l = &self.lens;
            for v in [
                l.left, l.top, l.width, l.height, l.cx, l.cy, l.hx, l.hy, l.radius,
            ] {
                v.to_bits().hash(&mut h);
            }
            for r in [self.canvas, self.copy] {
                (r.loc.x, r.loc.y, r.size.w, r.size.h).hash(&mut h);
            }
            h.finish()
        };
        let read = self.probe.as_ref().is_some_and(|(p, ..)| {
            let p = p.borrow();
            p.wanted() && p.due(std::time::Instant::now())
        });
        let (commit, fresh) = SETTLED.with(|s| {
            let mut s = s.borrow_mut();
            let mut moved = false;
            let entry = s.entry((screen, self.slot)).or_insert_with(|| {
                moved = true;
                (key, place, CommitCounter::default(), false)
            });
            moved |= entry.1 != place;
            let toned = entry.0 != key && !moved;
            // Copies taken while only its own tone changed are not read (that would feed
            // itself), but what is behind may have changed in one of those frames too: once the
            // tone rests, one copy is read to make sure.
            let confirm = !moved && !toned && !read && entry.3;
            let bumped = moved || toned || read || confirm;
            if bumped {
                let unread = (entry.3 || toned) && !(moved || read || confirm);
                *entry = (key, place, entry.2, unread);
                entry.2.increment();
            }
            (entry.2, !bumped || moved || confirm)
        });
        self.commit = commit;
        self.fresh_backdrop = fresh;
    }

    /// The glass of `lenses` on a screen of `screen` physical size (as drawn) and `scale`; the
    /// copies of what is behind are numbered from `first`.
    pub fn of<R: AsGles>(
        renderer: &mut R,
        lenses: &[(Lens, Frame)],
        scale: f64,
        screen: Size<i32, Physical>,
        first: usize,
        turned: bool,
    ) -> Vec<LiquidElement> {
        let Some(program) = ready(renderer.gles()) else {
            return Vec::new();
        };
        let commit = CommitCounter::default();
        let whole = Rectangle::from_size(screen);
        let mut out = Vec::new();
        let mut tones: Vec<Tone> = vec![None; lenses.len()];
        for (i, (lens, frame)) in lenses.iter().enumerate() {
            let canvas = Rectangle::new(
                Point::<f64, Physical>::from((
                    (lens.left as f64 * scale).round(),
                    (lens.top as f64 * scale).round(),
                )),
                Size::from((
                    (lens.width as f64 * scale).round().max(2.0),
                    (lens.height as f64 * scale).round().max(2.0),
                )),
            )
            .to_i32_round();
            let Some(area) = canvas.intersection(whole) else {
                continue;
            };
            let reach = (lens.mirror_reach() as f64 * scale).ceil() as i32 + 2;
            let Some(copy) = Rectangle::new(
                canvas.loc - Point::from((reach, reach)),
                canvas.size + Size::from((2 * reach, 2 * reach)),
            )
            .intersection(whole) else {
                continue;
            };
            let held = if turned {
                Size::from((copy.size.h, copy.size.w))
            } else {
                copy.size
            };
            // The kit takes the colour of the page under the glass: white glass on a light
            // one, black on a dark one. Here the page is what is really under it.
            let mut lens = lens.clone();
            let fade = lens.fade;
            let s = scale as f32;
            snap_to_canvas(&mut lens, canvas.loc, s);
            let mut light = None;
            let probe = lens
                .tone_of
                .is_none()
                .then(|| super::probe_for(renderer.gles(), first + i));
            let seen = probe.as_ref().and_then(|p| {
                let mut p = p.borrow_mut();
                let seen = p.update(renderer.gles())?;
                Some((seen, p.light().unwrap_or(1.0)))
            });
            if lens.tone_of.is_none() {
                // The theme picks light or dark; what is behind only nudges it (themed).
                let (look, shade) = themed(seen.map(|(s, l)| (s[0], l)));
                tones[i] = Some((look, shade, seen.map(|s| s.0[0])));
                let frost = ink_frost(&lens);
                apply_tone(&mut lens, look, shade);
                if lens.kind != agentwm_gfx::liquid::Kind::Tinted {
                    // What is drawn on it: on frosted glass the theme's shade, on clear glass
                    // and straight on the page the page's own lightness.
                    light = Some(agentwm_gfx::theme::ink_light(
                        super::appearance(),
                        seen.map(|s| s.1),
                        frost,
                    ));
                }
                if lens.kind == agentwm_gfx::liquid::Kind::Button
                    && super::appearance() == agentwm_gfx::theme::Appearance::Dark
                {
                    lens.lit_max = light.map_or(1.0, agentwm_gfx::theme::lit_max);
                }
            }
            let body = Rectangle::new(
                Point::from((
                    (lens.left + lens.cx - lens.hx) as f64 * scale,
                    (lens.top + lens.cy - lens.hy) as f64 * scale,
                )),
                Size::from((2.0 * lens.hx as f64 * scale, 2.0 * lens.hy as f64 * scale)),
            );
            let radius = lens.radius.min(lens.hx).min(lens.hy);
            out.push(LiquidElement {
                id: super::slot_id(first + i),
                commit,
                canvas,
                area,
                slot: first + i,
                copy,
                held,
                lens,
                frame: Frame {
                    around: Some([
                        (copy.loc.x - canvas.loc.x) as f32 / s,
                        (copy.loc.y - canvas.loc.y) as f32 / s,
                        copy.size.w as f32 / s,
                        copy.size.h as f32 / s,
                    ]),
                    ..*frame
                },
                program: program.clone(),
                probe: probe.map(|p| (p, body, radius, scale)),
                index: i,
                light,
                fade,
                tint: [[0.0; 3]; 2],
                screen: 0,
                fresh_backdrop: true,
                glint: None,
            });
        }
        // Lenses that inherit another lens's tone (e.g. a detached popup surface taking its
        // control's tone) copy it immediately without probing their own backdrop.
        for e in &mut out {
            if let Some(owner) = e.lens.tone_of
                && let Some((look, shade, _)) = tones.get(owner).copied().flatten()
            {
                apply_tone(&mut e.lens, look, shade);
                if e.lens.kind != agentwm_gfx::liquid::Kind::Tinted {
                    e.light = Some(shade);
                }
            }
        }
        // The glass of one program turns between light and dark together: when one turns, the
        // others already past the middle turn with it.
        let probes: Vec<_> = out
            .iter()
            .filter_map(|e| e.probe.as_ref().map(|p| p.0.clone()))
            .collect();
        let turned: Vec<bool> = probes.iter().filter_map(|p| p.borrow().turned()).collect();
        if let Some(&light) = turned.first() {
            for p in &probes {
                p.borrow_mut().follow(light);
            }
        }
        let tint = super::tint();
        for e in &mut out {
            let behind = tones
                .get(e.lens.tone_of.unwrap_or(e.index))
                .copied()
                .flatten()
                .and_then(|(_, _, seen)| seen);
            e.tint = tint_shift(&e.lens, &tint, behind);
        }
        // Buttons near each other melt into one body, with the colours they took here.
        let mut melting: Vec<Lens> = out.iter().map(|e| e.lens.clone()).collect();
        let aims: Vec<f32> = out.iter().map(|e| e.frame.aim).collect();
        agentwm_gfx::liquid::cohere(&mut melting, &aims);
        for (element, lens) in out.iter_mut().zip(melting) {
            element.lens = lens;
        }
        out
    }
}

impl Element for LiquidElement {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        match &self.glint {
            Some(g) => g.damage.current_commit(),
            None => self.commit,
        }
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((self.held.w as f64, self.held.h as f64).into())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        // All it reads: the damage tracker copies it again when anything under it changed. (Its
        // glint reads nothing.)
        if self.glint.is_some() {
            self.area
        } else {
            self.copy
        }
    }
    fn is_framebuffer_effect(&self) -> bool {
        self.glint.is_none()
    }
    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        let whole = || DamageSet::from_slice(&[Rectangle::from_size(self.geometry(scale).size)]);
        match &self.glint {
            Some(g) => g.damage.damage_since(commit).unwrap_or_else(whole),
            None if commit == Some(self.commit) => DamageSet::default(),
            None => whole(),
        }
    }
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

/// The affine map through three points: where (0, 0), (1, 0) and (0, 1) go.
pub(super) fn affine(o: [f64; 2], x: [f64; 2], y: [f64; 2]) -> [[f64; 3]; 2] {
    [
        [x[0] - o[0], y[0] - o[0], o[0]],
        [x[1] - o[1], y[1] - o[1], o[1]],
    ]
}

pub(super) fn apply(m: [[f64; 3]; 2], p: [f64; 2]) -> [f64; 2] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2],
    ]
}

pub(super) fn invert(m: [[f64; 3]; 2]) -> [[f64; 3]; 2] {
    let [[a, b, c], [d, e, f]] = m;
    let det = a * e - b * d;
    let (ia, ib, id, ie) = (e / det, -b / det, -d / det, a / det);
    [[ia, ib, -(ia * c + ib * f)], [id, ie, -(id * c + ie * f)]]
}

pub(super) fn rows(m: [[f64; 3]; 2]) -> ([f32; 3], [f32; 3]) {
    (m[0].map(|v| v as f32), m[1].map(|v| v as f32))
}

/// What a probe reads and for which shapes.
type ProbeAt = (super::probe::Shared, [f32; 2], Vec<super::probe::Outline>);

impl LiquidElement {
    /// The body as the copy holds it, turned with the screen, in logical px, for its probe.
    fn probe_at(
        &self,
        turn: smithay::utils::Transform,
        screen: Size<i32, Physical>,
        fbc: Rectangle<i32, Physical>,
    ) -> Option<ProbeAt> {
        let to_fb = |p: [f64; 2]| {
            let q = turn
                .transform_point_in(Point::<f64, Physical>::from((p[0], p[1])), &screen.to_f64());
            [q.x, q.y]
        };
        self.probe.as_ref().map(|(probe, body, radius, scale)| {
            let a = to_fb([body.loc.x, body.loc.y]);
            let b = to_fb([body.loc.x + body.size.w, body.loc.y + body.size.h]);
            let s = *scale;
            let rect = [
                ((a[0].min(b[0]) - fbc.loc.x as f64) / s) as f32,
                ((a[1].min(b[1]) - fbc.loc.y as f64) / s) as f32,
                ((a[0] - b[0]).abs() / s) as f32,
                ((a[1] - b[1]).abs() / s) as f32,
            ];
            let size = [
                (fbc.size.w as f64 / s) as f32,
                (fbc.size.h as f64 / s) as f32,
            ];
            let shape = if self.lens.over && self.lens.fixed_color {
                fixed_color_probe_shape(rect, size)
            } else {
                (rect, *radius)
            };
            (probe.clone(), size, vec![shape])
        })
    }
}

/// Copies what the framebuffer holds at `fbc` into the copy of `slot`, makes its mipmaps for
/// the frost; when what is behind may have changed (`changed`), its probe wants a read, taken
/// now if one is due.
///
/// # Safety
/// Needs the renderer's GL context current, with the framebuffer to copy bound for drawing.
unsafe fn capture(
    gl: &ffi::Gles2,
    program: &mut Program,
    slot: (u64, usize),
    fbc: Rectangle<i32, Physical>,
    probe_at: Option<&ProbeAt>,
    changed: bool,
) {
    unsafe {
        let (tex, _) = program.copy(gl, slot, fbc.size.w, fbc.size.h);
        if let Some(entry) = program.copies.get_mut(&slot) {
            entry.3 = true;
        }
        COPIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let scissor = gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE;
        gl.Disable(ffi::SCISSOR_TEST);
        let (mut read, mut draw) = (0, 0);
        gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read);
        gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw);
        let mut fbo = 0;
        gl.GenFramebuffers(1, &mut fbo);
        gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, draw as u32);
        gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, fbo);
        gl.FramebufferTexture2D(
            ffi::DRAW_FRAMEBUFFER,
            ffi::COLOR_ATTACHMENT0,
            ffi::TEXTURE_2D,
            tex,
            0,
        );
        gl.BlitFramebuffer(
            fbc.loc.x,
            fbc.loc.y,
            fbc.loc.x + fbc.size.w,
            fbc.loc.y + fbc.size.h,
            0,
            0,
            fbc.size.w,
            fbc.size.h,
            ffi::COLOR_BUFFER_BIT,
            ffi::NEAREST,
        );
        gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
        gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
        gl.DeleteFramebuffers(1, &fbo);
        if let Some((probe, size, outlines)) = probe_at {
            let mut p = probe.borrow_mut();
            if changed {
                p.want();
            }
            if p.wanted() && p.due(std::time::Instant::now()) {
                p.read(gl, tex, fbc.size.w, fbc.size.h, *size, outlines);
            }
        }
        gl.BindTexture(ffi::TEXTURE_2D, tex);
        gl.GenerateMipmap(ffi::TEXTURE_2D);
        gl.BindTexture(ffi::TEXTURE_2D, 0);
        if scissor {
            gl.Enable(ffi::SCISSOR_TEST);
        }
    }
}

impl<R: AsGles> RenderElement<R> for LiquidElement {
    fn capture_framebuffer(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _cache: &smithay::utils::user_data::UserDataMap,
    ) -> Result<(), R::Error> {
        let frame_gl = R::gles_frame(frame);
        let turn = frame_gl.transformation();
        let screen = frame_gl.output_size();
        let fbc = turn.transform_rect_in(self.copy, &screen);
        if (fbc.size.w, fbc.size.h) != (self.held.w, self.held.h) {
            return Ok(());
        }
        let probe_at = self.probe_at(turn, screen, fbc);
        let made = self.program.clone();
        let slot = (self.screen, self.slot);
        let fresh = self.fresh_backdrop;
        frame_gl
            .with_context(|gl| unsafe {
                if let Some(program) = made.borrow_mut().as_mut() {
                    capture(gl, program, slot, fbc, probe_at.as_ref(), fresh);
                }
            })
            .map_err(R::from_gles)
    }

    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        // A glint that is out has nothing to draw.
        let glint = self.glint.as_ref().map(|g| g.glint);
        if glint.is_some_and(|g| g.strength() <= 0.0) {
            return Ok(());
        }
        let frame_gl = R::gles_frame(frame);
        let turn = frame_gl.transformation();
        let screen = frame_gl.output_size();
        let native = turn.transform_size(screen);
        let held = self.held;
        let fb = turn.transform_rect_in(self.area, &screen);
        let fbc = turn.transform_rect_in(self.copy, &screen);
        if (fbc.size.w, fbc.size.h) != (held.w, held.h) {
            return Ok(());
        }
        // A point of the screen as drawn to where it lies in the framebuffer.
        let to_fb = |p: [f64; 2]| {
            let q = turn
                .transform_point_in(Point::<f64, Physical>::from((p[0], p[1])), &screen.to_f64());
            [q.x, q.y]
        };
        // From the canvas (device px, from its top left) to the framebuffer...
        let c = self.canvas;
        let (cx, cy) = (c.loc.x as f64, c.loc.y as f64);
        let canvas_to_fb = affine(
            to_fb([cx, cy]),
            to_fb([cx + 1.0, cy]),
            to_fb([cx, cy + 1.0]),
        );
        let (w, h) = (c.size.w as f64, c.size.h as f64);
        // ...so a pixel of the framebuffer to WebGL's gl_FragCoord on the canvas (y up)...
        let fb_to_canvas = invert(canvas_to_fb);
        let flip = [[1.0, 0.0, 0.0], [0.0, -1.0, h]];
        let frag = {
            let [[a, b, c0], [d, e, f]] = fb_to_canvas;
            [
                [flip[0][0] * a, flip[0][0] * b, flip[0][0] * c0],
                [flip[1][1] * d, flip[1][1] * e, flip[1][1] * f + flip[1][2]],
            ]
        };
        // ...and the kit's texture coordinates (top at v = 1) of the canvas and of the picture of
        // what surrounds it to the copy's.
        let in_copy = |p: [f64; 2]| {
            [
                (p[0] - fbc.loc.x as f64) / fbc.size.w as f64,
                (p[1] - fbc.loc.y as f64) / fbc.size.h as f64,
            ]
        };
        let st_to_copy = {
            let at = |s: f64, t: f64| in_copy(apply(canvas_to_fb, [s * w, (1.0 - t) * h]));
            affine(at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0))
        };
        let around_to_copy = {
            let k = self.copy;
            let at = |s: f64, t: f64| {
                in_copy(to_fb([
                    k.loc.x as f64 + s * k.size.w as f64,
                    k.loc.y as f64 + (1.0 - t) * k.size.h as f64,
                ]))
            };
            affine(at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0))
        };
        let (around_x, around_y) = rows(around_to_copy);
        let (frag_x, frag_y) = rows(frag);
        let (back_x, back_y) = rows(st_to_copy);
        let mut uniforms = self.lens.uniforms(&self.frame);
        uniforms.push(("uSize", Value::F2([w as f32, h as f32])));
        uniforms.push(("uFade", Value::F1(self.fade)));
        uniforms.push((
            "uGlintPass",
            Value::F1(if glint.is_some() { 1.0 } else { 0.0 }),
        ));
        if let Some(g) = glint {
            let unit = self.lens.unit;
            uniforms.push((
                "uGlint",
                Value::F4([g.at[0] / unit, g.at[1] / unit, g.far / unit, g.strength()]),
            ));
        }
        uniforms.push(("uTintShift", Value::F3(self.tint[0])));
        uniforms.push(("uBlobShift", Value::F3(self.tint[1])));
        uniforms.push(("uFragX", Value::F3(frag_x)));
        uniforms.push(("uFragY", Value::F3(frag_y)));
        uniforms.push(("uBackX", Value::F3(back_x)));
        uniforms.push(("uBackY", Value::F3(back_y)));
        uniforms.push(("uAroundX", Value::F3(around_x)));
        uniforms.push(("uAroundY", Value::F3(around_y)));
        let probe_at = self.probe_at(turn, screen, fbc);
        let made = self.program.clone();
        frame_gl
            .with_context(|gl| unsafe {
                let mut made = made.borrow_mut();
                let Some(program) = made.as_mut() else {
                    return;
                };
                let (tex, filled) =
                    program.copy(gl, (self.screen, self.slot), fbc.size.w, fbc.size.h);
                let scissor = gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE;
                let mut boxed = [0i32; 4];
                gl.GetIntegerv(ffi::SCISSOR_BOX, boxed.as_mut_ptr());
                gl.Disable(ffi::SCISSOR_TEST);
                if !filled {
                    // Drawn before the damage tracker asked it to copy what is behind.
                    capture(
                        gl,
                        program,
                        (self.screen, self.slot),
                        fbc,
                        probe_at.as_ref(),
                        true,
                    );
                }
                if self.lens.probe_only {
                    if scissor {
                        gl.Enable(ffi::SCISSOR_TEST);
                    }
                    return;
                }
                gl.BindTexture(ffi::TEXTURE_2D, tex);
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

                gl.UseProgram(program.id);
                for (name, unit) in SAMPLERS {
                    let at = program.place(gl, name);
                    gl.Uniform1i(at, unit as i32);
                    gl.ActiveTexture(ffi::TEXTURE0 + unit);
                    gl.BindTexture(
                        ffi::TEXTURE_2D,
                        if name == "uFront" { program.clear } else { tex },
                    );
                }
                gl.ActiveTexture(ffi::TEXTURE0);
                for (name, value) in uniforms {
                    program.set(gl, name, value);
                }
                // The quad over the canvas's part on screen, in clip space.
                let ndc = |x: f64, y: f64| {
                    [
                        (2.0 * x / native.w as f64 - 1.0) as f32,
                        (2.0 * y / native.h as f64 - 1.0) as f32,
                    ]
                };
                let (x0, y0, x1, y1) = (
                    fb.loc.x as f64,
                    fb.loc.y as f64,
                    (fb.loc.x + fb.size.w) as f64,
                    (fb.loc.y + fb.size.h) as f64,
                );
                let corners = [ndc(x0, y0), ndc(x1, y0), ndc(x0, y1), ndc(x1, y1)];
                let mut vao = 0;
                gl.GetIntegerv(ffi::VERTEX_ARRAY_BINDING, &mut vao);
                gl.BindVertexArray(0);
                gl.BindBuffer(ffi::ARRAY_BUFFER, program.quad);
                gl.BufferData(
                    ffi::ARRAY_BUFFER,
                    std::mem::size_of_val(&corners) as isize,
                    corners.as_ptr() as *const _,
                    ffi::STREAM_DRAW,
                );
                gl.EnableVertexAttribArray(0);
                gl.VertexAttribPointer(0, 2, ffi::FLOAT, ffi::FALSE, 0, std::ptr::null());
                gl.Viewport(0, 0, native.w, native.h);
                gl.Enable(ffi::BLEND);
                gl.BlendFunc(ffi::ONE, ffi::ONE_MINUS_SRC_ALPHA);
                // Only where the screen is drawn anew: elsewhere it already shows this glass.
                gl.Enable(ffi::SCISSOR_TEST);
                for d in damage {
                    let r =
                        turn.transform_rect_in(Rectangle::new(dst.loc + d.loc, d.size), &screen);
                    gl.Scissor(r.loc.x, r.loc.y, r.size.w, r.size.h);
                    gl.DrawArrays(ffi::TRIANGLE_STRIP, 0, 4);
                }
                gl.Scissor(boxed[0], boxed[1], boxed[2], boxed[3]);
                gl.Disable(ffi::SCISSOR_TEST);
                gl.DisableVertexAttribArray(0);
                gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
                gl.BindVertexArray(vao as u32);
                gl.UseProgram(0);
                for (_, unit) in SAMPLERS {
                    gl.ActiveTexture(ffi::TEXTURE0 + unit);
                    gl.BindTexture(ffi::TEXTURE_2D, 0);
                }
                gl.ActiveTexture(ffi::TEXTURE0);
                if scissor {
                    gl.Enable(ffi::SCISSOR_TEST);
                }
            })
            .map_err(R::from_gles)
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

/// Computes the backdrop probe strip `[x, y, w, h]` below a `fixed_color` + `over` track
/// (`SlideToConfirm`) so its own coloured fill never overrides the page tone.
fn fixed_color_probe_shape(rect: [f32; 4], size: [f32; 2]) -> ([f32; 4], f32) {
    let py = (rect[1] + rect[3] + 24.0).min((size[1] - 4.0).max(0.0));
    ([rect[0], py, rect[2], size[1].min(4.0)], 0.0)
}

/// What the theme tint adds to the colour of `lens` and of its blob, over a page of average
/// colour `behind`. Panels take the whole hint of it, other glass its `CLEAR_HINT`. Glass in a
/// colour of its own (the kit's tinted material) keeps that colour and takes only the hint;
/// other glass takes both as much as its frost covers what is behind, so clear glass, which
/// shows what is behind as it is, takes none.
pub(crate) fn tint_shift(
    lens: &Lens,
    tint: &agentwm_gfx::tint::Tint,
    behind: Option<[f32; 3]>,
) -> [[f32; 3]; 2] {
    if lens.kind == agentwm_gfx::liquid::Kind::Tinted {
        let own = agentwm_gfx::tint::Tint {
            amount: 0.0,
            ..tint.on(0.0)
        };
        return [own.shift(behind); 2];
    }
    let shift = |frost: f32, panel: f32| {
        let whole = tint.on(panel).shift(behind);
        whole.map(|v| v * frost.clamp(0.0, 1.0))
    };
    let body = shift(lens.refraction.map_or(0.0, |r| r.frost), lens.panel);
    let blob = lens.blob.and_then(|b| b.material).filter(|m| m.panel > 0.0);
    [body, blob.map_or(body, |m| shift(m.frost, m.panel))]
}

/// Applies a probed page colour and eased lightness to `lens`, keeping custom button/surface frost.
/// A lens's page look and shade as the theme made them, and the colour seen behind it.
type Tone = Option<([f32; 3], f32, Option<[f32; 3]>)>;

/// The page colour and lightness glass is made for, from the theme's appearance: what was seen
/// behind (its colour and eased lightness) only nudges them, so the class never flips.
pub(crate) fn themed(seen: Option<([f32; 3], f32)>) -> ([f32; 3], f32) {
    themed_in(super::appearance(), seen)
}

pub(crate) fn themed_in(
    appearance: agentwm_gfx::theme::Appearance,
    seen: Option<([f32; 3], f32)>,
) -> ([f32; 3], f32) {
    use agentwm_gfx::theme;
    (
        theme::surface(appearance, seen.map(|s| s.0)),
        theme::shade(appearance, seen.map(|s| s.1)),
    )
}

/// The frost the content on `lens` sees the page through, for `theme::ink_light`: none for a
/// probe and for a slide thumb (its words lie on the track, straight on the page), a clear
/// button's own, and full for every frosted kind.
fn ink_frost(lens: &Lens) -> f32 {
    if lens.probe_only || (lens.fixed_color && lens.over) {
        0.0
    } else if lens.kind == agentwm_gfx::liquid::Kind::Button {
        lens.refraction.map_or(1.0, |r| r.frost)
    } else {
        1.0
    }
}

fn apply_tone(lens: &mut Lens, seen: [f32; 3], shade: f32) {
    let frost = lens.refraction.map(|r| r.frost);
    lens.on_page_eased(seen, shade);
    if let (
        Some(f),
        Some(r),
        agentwm_gfx::liquid::Kind::Button | agentwm_gfx::liquid::Kind::Surface,
    ) = (frost, lens.refraction.as_mut(), lens.kind)
    {
        r.frost = f;
    }
}

/// Aligns `lens` to its rounded physical canvas origin without moving the glass centre on screen.
fn snap_to_canvas(lens: &mut Lens, loc: Point<i32, Physical>, scale: f32) {
    let left = loc.x as f32 / scale;
    let top = loc.y as f32 / scale;
    lens.cx += lens.left - left;
    lens.cy += lens.top - top;
    lens.left = left;
    lens.top = top;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_glass_takes_no_tint_frosted_takes_it_by_its_frost_and_tinted_keeps_its_colour() {
        let tint = agentwm_gfx::tint::Tint {
            color: [0.0, 0.48, 1.0],
            amount: 0.1,
            background: 0.05,
        };
        let red = Some([1.0, 0.0, 0.0]);
        let mut lens = Lens::button(0.0, 0.0, 160.0, 40.0, None, [1.0; 3]);
        let r = lens.refraction.as_mut().unwrap();
        r.frost = 0.0;
        assert_eq!(tint_shift(&lens, &tint, red), [[0.0; 3]; 2]);
        lens.refraction.as_mut().unwrap().frost = 0.5;
        let [half, blob] = tint_shift(&lens, &tint, red);
        assert_eq!(half, blob);
        let whole = tint.on(0.0).shift(red);
        for i in 0..3 {
            assert!((half[i] - 0.5 * whole[i]).abs() < 1e-6);
        }
        lens.kind = agentwm_gfx::liquid::Kind::Tinted;
        let [own, _] = tint_shift(&lens, &tint, red);
        assert!(own[0] > 0.0 && own[2] < 0.0, "only the red behind: {own:?}");
        assert_eq!(tint_shift(&lens, &tint, None), [[0.0; 3]; 2]);
    }

    /// Every kind of the kit's glass keeps the theme's light or dark over a white page and over a
    /// black one: only nudged, never turned.
    #[test]
    fn every_glass_keeps_the_themes_tone_over_white_and_black_pages() {
        use agentwm_gfx::liquid::Kind;
        use agentwm_gfx::theme::{Appearance, PAGE_NUDGE};
        let pages = [
            ([1.0; 3], 1.0),
            ([0.0; 3], 0.0),
            ([0.75; 3], 0.8),
            ([0.25; 3], 0.2),
            ([0.9, 0.1, 0.5], 0.4),
        ];
        let lenses = || {
            let button = Lens::button(0.0, 0.0, 160.0, 40.0, None, [1.0; 3]);
            let mut surface = button.clone();
            surface.kind = Kind::Surface;
            let mut card = button.clone();
            card.kind = Kind::Card;
            let mut popup = surface.clone();
            popup.popup_surface = true;
            let mut tabs = surface.clone();
            tabs.tabs_lens = true;
            [button, surface, card, popup, tabs]
        };
        for appearance in [Appearance::Dark, Appearance::Light] {
            let mut looks = Vec::new();
            for (seen, light) in pages {
                let (look, shade) = themed_in(appearance, Some((seen, light)));
                assert_eq!(shade < 0.5, appearance == Appearance::Dark);
                assert!((shade - appearance.light()).abs() <= PAGE_NUDGE + 1e-6);
                let mut row = Vec::new();
                for mut lens in lenses() {
                    apply_tone(&mut lens, look, shade);
                    row.push(agentwm_gfx::tint::luma(lens.color));
                }
                looks.push(row);
            }
            // The same glass over white and over black: on the same side of the middle, and
            // apart by no more than the nudge.
            for (k, (&w, &b)) in looks[0].iter().zip(&looks[1]).enumerate() {
                assert_eq!(w > 0.5, b > 0.5, "{appearance:?} lens {k}: {w} {b}");
                assert!((w - b).abs() <= PAGE_NUDGE + 1e-3, "{appearance:?} {k}");
            }
        }
        // Unknown page: the appearance's own end.
        assert_eq!(themed_in(Appearance::Light, None).1, 1.0);
        assert_eq!(themed_in(Appearance::Dark, None).1, 0.0);
    }

    /// The only way the page picks light or dark is the ink rule (`theme::ink_light`, with
    /// `theme::page_is_light` under it): the old per-page tone is gone from the compositor, the
    /// shell and the widgets, and the rule is used here and in the probe alone.
    #[test]
    fn nothing_reads_the_page_for_light_or_dark() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for dir in [
            "agentwm-compositor/src",
            "agentwm-shell/src",
            "agentwm-ui/src",
        ] {
            let mut stack = vec![root.join(dir)];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(&d).unwrap().flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|x| x == "rs") {
                        files.push(p);
                    }
                }
            }
        }
        assert!(files.len() > 20);
        let banned = [
            ["tell", "_tone("].concat(),
            ["surface", "_tone("].concat(),
            ["Event::", "Tone {"].concat(),
            ["toned", ": bool"].concat(),
            [".on_", "page("].concat(),
        ];
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for b in &banned {
                assert!(!text.contains(b.as_str()), "{} uses {b}", f.display());
            }
            let name = f.to_string_lossy().replace('\\', "/");
            let allowed = name.ends_with("glass/liquid.rs") || name.ends_with("glass/probe.rs");
            for rule in [["ink", "_light("].concat(), ["page_is", "_light("].concat()] {
                assert!(
                    allowed || !text.contains(rule.as_str()),
                    "{} reads the page for light or dark ({rule})",
                    f.display()
                );
            }
            // The probe's page lightness goes nowhere but into the rule and the nudge.
            if !allowed {
                let read = [".light()", ".unwrap_or(1.0)"].concat();
                assert!(!text.contains(read.as_str()), "{} uses {read}", f.display());
            }
        }
    }

    /// Clear buttons, probes and the slide's track read the page; frosted glass of every other
    /// kind (and the switcher's panel) keeps the appearance.
    #[test]
    fn only_clear_glass_and_bare_content_read_the_page_for_their_ink() {
        use agentwm_gfx::theme::{Appearance, CLEAR_FROST, ink_light};
        let mut clear = Lens::button(0.0, 0.0, 160.0, 40.0, None, [1.0; 3]);
        clear.refraction.as_mut().unwrap().frost = 0.25;
        let mut default_clear = clear.clone();
        default_clear.refraction.as_mut().unwrap().frost = 0.6;
        let probe = Lens::probe(0.0, 0.0, 100.0, 100.0, [1.0; 3]);
        let card = Lens::card(0.0, 0.0, 100.0, 100.0, 20.0, [1.0; 3]);
        let mut thumb = Lens::button(0.0, 0.0, 88.0, 88.0, None, [1.0; 3]);
        thumb.kind = agentwm_gfx::liquid::Kind::Surface;
        thumb.fixed_color = true;
        thumb.over = true;
        let mut panel = thumb.clone();
        panel.over = false;
        let reads = |l: &Lens| ink_frost(l) < CLEAR_FROST;
        assert!(reads(&clear) && reads(&probe) && reads(&thumb));
        assert!(!reads(&default_clear) && !reads(&card) && !reads(&panel));
        // Light appearance over a black page: the clear button's words turn light.
        assert_eq!(
            ink_light(Appearance::Light, Some(0.0), ink_frost(&clear)),
            0.0
        );
        assert!(ink_light(Appearance::Light, Some(0.0), ink_frost(&card)) > 0.5);
        assert!(probe.probe_only && !card.probe_only);
    }

    #[test]
    fn snapping_canvas_to_whole_pixels_keeps_glass_centre_still() {
        let mut lens = Lens::button(100.4, 50.6, 160.0, 40.0, None, [1.0; 3]);
        let before = (lens.left + lens.cx, lens.top + lens.cy);
        let loc = Point::<i32, Physical>::from((lens.left.round() as i32, lens.top.round() as i32));
        snap_to_canvas(&mut lens, loc, 1.0);
        let after = (lens.left + lens.cx, lens.top + lens.cy);
        assert!((after.0 - before.0).abs() < 1e-5, "{after:?} != {before:?}");
        assert!((after.1 - before.1).abs() < 1e-5, "{after:?} != {before:?}");
        assert_eq!((lens.left, lens.top), (loc.x as f32, loc.y as f32));
    }

    #[test]
    fn fixed_color_lens_keeps_white_color_and_probes_below_track() {
        let mut lens = Lens::button(40.0, 20.0, 256.0, 96.0, None, [1.0; 3]);
        lens.kind = agentwm_gfx::liquid::Kind::Surface;
        lens.fixed_color = true;
        lens.over = true;
        apply_tone(&mut lens, [0.06; 3], 0.0);
        assert_eq!(
            lens.color, [1.0; 3],
            "fixed_color thumb stays white on dark page"
        );
        assert_eq!(lens.surface, [0.06; 3]);

        // At xl (d=88, pad_top=32, pad_bottom=105), body sits at y=36..124 in a 233px copy.
        let (probe_rect, radius) =
            fixed_color_probe_shape([166.0, 36.0, 88.0, 88.0], [422.0, 233.0]);
        assert_eq!(radius, 0.0);
        assert!(probe_rect[1] >= 128.0 + 20.0 && probe_rect[1] + probe_rect[3] <= 233.0);
    }
}
