//! Liquid Glass UI's Sweep on screen (agentwm_gfx::liquid::sweep): a program sends a frame of the
//! turn with each commit, and agentwm takes the old and the new page from the screen, then draws
//! the wave over everything, as the kit's WaveRenderer draws its canvas over the page: the
//! pictures' blurred copies are made once, when taken, and every frame is one pass and the specks.

use std::{cell::RefCell, rc::Rc};

use agentwm_gfx::liquid::sweep::{self, SweepFrame, Take};
use smithay::{
    backend::renderer::{
        Frame as _,
        element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
        gles::{GlesRenderer, ffi},
        utils::{CommitCounter, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size},
};

use super::liquid::{affine, invert, rows};
use crate::effects::AsGles;

#[derive(Debug, Clone, Copy)]
struct Target {
    tex: u32,
    fb: u32,
    w: i32,
    h: i32,
}

/// One picture of the screen: sharp, and its near and far blurred copies.
#[derive(Debug, Clone, Copy)]
struct Screen {
    sharp: u32,
    w: i32,
    h: i32,
    near: Target,
    far: Target,
}

#[derive(Debug, Default)]
struct Program {
    main: u32,
    blur: u32,
    copy: u32,
    dot: u32,
    quad: u32,
    dots: u32,
    screens: [Option<Screen>; 2],
    scratch: Vec<Target>,
}

type Made = Rc<RefCell<Option<Program>>>;

unsafe fn link(gl: &ffi::Gles2, vertex: &str, fragment: &str) -> Result<u32, String> {
    unsafe {
        let v = super::liquid::compile(gl, ffi::VERTEX_SHADER, vertex)?;
        let f = super::liquid::compile(gl, ffi::FRAGMENT_SHADER, fragment)?;
        let id = gl.CreateProgram();
        gl.AttachShader(id, v);
        gl.AttachShader(id, f);
        gl.BindAttribLocation(id, 0, c"aPos".as_ptr());
        gl.BindAttribLocation(id, 0, c"aDot".as_ptr());
        gl.LinkProgram(id);
        gl.DeleteShader(v);
        gl.DeleteShader(f);
        let mut ok = 0;
        gl.GetProgramiv(id, ffi::LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 4096];
            let mut len = 0;
            gl.GetProgramInfoLog(id, 4096, &mut len, log.as_mut_ptr() as *mut _);
            return Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned());
        }
        Ok(id)
    }
}

unsafe fn make(gl: &ffi::Gles2) -> Result<Program, String> {
    unsafe {
        let main = link(gl, sweep::VERTEX, &sweep::main_fragment())?;
        let blur = link(gl, sweep::VERTEX, sweep::BLUR_FRAGMENT)?;
        let copy = link(gl, sweep::VERTEX, sweep::COPY_FRAGMENT)?;
        let dot = link(gl, sweep::DOT_VERTEX, sweep::DOT_FRAGMENT)?;
        let (mut quad, mut dots) = (0, 0);
        gl.GenBuffers(1, &mut quad);
        gl.GenBuffers(1, &mut dots);
        let corners: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        gl.BindBuffer(ffi::ARRAY_BUFFER, quad);
        gl.BufferData(
            ffi::ARRAY_BUFFER,
            std::mem::size_of_val(&corners) as isize,
            corners.as_ptr() as *const _,
            ffi::STATIC_DRAW,
        );
        gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
        Ok(Program {
            main,
            blur,
            copy,
            dot,
            quad,
            dots,
            ..Program::default()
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
        .map_err(|e| tracing::warn!("sweep is off, its shaders did not compile: {e}"))
        .ok();
    let ok = made.is_some();
    let made: Made = Rc::new(RefCell::new(made));
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| Held(made.clone()));
    ok.then_some(made)
}

unsafe fn uniform(gl: &ffi::Gles2, program: u32, name: &str) -> i32 {
    let text = std::ffi::CString::new(name).expect("uniform names have no nul");
    unsafe { gl.GetUniformLocation(program, text.as_ptr()) }
}

unsafe fn texture(gl: &ffi::Gles2, w: i32, h: i32) -> u32 {
    let mut tex = 0;
    unsafe {
        gl.GenTextures(1, &mut tex);
        gl.BindTexture(ffi::TEXTURE_2D, tex);
        gl.TexImage2D(
            ffi::TEXTURE_2D,
            0,
            ffi::RGBA8 as i32,
            w,
            h,
            0,
            ffi::RGBA,
            ffi::UNSIGNED_BYTE,
            std::ptr::null(),
        );
        params(gl, ffi::LINEAR);
    }
    tex
}

unsafe fn params(gl: &ffi::Gles2, min: u32) {
    unsafe {
        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_MIN_FILTER, min as i32);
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
    }
}

unsafe fn target(gl: &ffi::Gles2, w: i32, h: i32) -> Target {
    unsafe {
        let tex = texture(gl, w, h);
        let mut fb = 0;
        gl.GenFramebuffers(1, &mut fb);
        gl.BindFramebuffer(ffi::FRAMEBUFFER, fb);
        gl.FramebufferTexture2D(
            ffi::FRAMEBUFFER,
            ffi::COLOR_ATTACHMENT0,
            ffi::TEXTURE_2D,
            tex,
            0,
        );
        Target { tex, fb, w, h }
    }
}

unsafe fn drop_target(gl: &ffi::Gles2, t: Target) {
    unsafe {
        gl.DeleteTextures(1, &t.tex);
        gl.DeleteFramebuffers(1, &t.fb);
    }
}

/// `Math.round`.
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

impl Program {
    unsafe fn quad(&self, gl: &ffi::Gles2, program: u32) {
        unsafe {
            gl.UseProgram(program);
            gl.BindBuffer(ffi::ARRAY_BUFFER, self.quad);
            gl.EnableVertexAttribArray(0);
            gl.VertexAttribPointer(0, 2, ffi::FLOAT, ffi::FALSE, 0, std::ptr::null());
            gl.DrawArrays(ffi::TRIANGLE_STRIP, 0, 4);
        }
    }

    unsafe fn scratch(&mut self, gl: &ffi::Gles2, w: i32, h: i32) -> Target {
        if let Some(t) = self.scratch.iter().find(|t| (t.w, t.h) == (w, h)) {
            return *t;
        }
        let t = unsafe { target(gl, w, h) };
        self.scratch.push(t);
        t
    }

    /// A blurred copy of `sharp` (`w` by `h`, mipmapped): downsampled so the kernel stays short,
    /// then blurred along x and y. `sigma` is the radius in px of `sharp`.
    unsafe fn blurred(
        &mut self,
        gl: &ffi::Gles2,
        sharp: u32,
        w: i32,
        h: i32,
        sigma: f64,
        into: Option<Target>,
    ) -> Target {
        unsafe {
            let f = round(sigma / 5.0).max(1.0);
            let dw = round(w as f64 / f).max(1.0) as i32;
            let dh = round(h as f64 / f).max(1.0) as i32;
            let small = match into {
                Some(t) if (t.w, t.h) == (dw, dh) => t,
                other => {
                    if let Some(t) = other {
                        drop_target(gl, t);
                    }
                    target(gl, dw, dh)
                }
            };
            let tmp = self.scratch(gl, dw, dh);
            gl.Viewport(0, 0, dw, dh);
            gl.BindFramebuffer(ffi::FRAMEBUFFER, small.fb);
            gl.ActiveTexture(ffi::TEXTURE0);
            gl.BindTexture(ffi::TEXTURE_2D, sharp);
            gl.UseProgram(self.copy);
            gl.Uniform1i(uniform(gl, self.copy, "uTex"), 0);
            gl.Uniform1f(uniform(gl, self.copy, "uLod"), f.log2() as f32);
            self.quad(gl, self.copy);
            gl.UseProgram(self.blur);
            gl.Uniform1i(uniform(gl, self.blur, "uTex"), 0);
            gl.Uniform1f(
                uniform(gl, self.blur, "uSigma"),
                ((sigma / f) as f32).max(0.01),
            );
            gl.BindFramebuffer(ffi::FRAMEBUFFER, tmp.fb);
            gl.BindTexture(ffi::TEXTURE_2D, small.tex);
            gl.Uniform2f(uniform(gl, self.blur, "uStep"), 1.0 / dw as f32, 0.0);
            self.quad(gl, self.blur);
            gl.BindFramebuffer(ffi::FRAMEBUFFER, small.fb);
            gl.BindTexture(ffi::TEXTURE_2D, tmp.tex);
            gl.Uniform2f(uniform(gl, self.blur, "uStep"), 0.0, 1.0 / dh as f32);
            self.quad(gl, self.blur);
            small
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Takes the framebuffer `from` (`w` by `h`) as the picture in `slot`, with its blurred
    /// copies `unit` px per point.
    unsafe fn take(
        &mut self,
        gl: &ffi::Gles2,
        slot: usize,
        from: u32,
        w: i32,
        h: i32,
        unit: f64,
        far: f64,
    ) {
        unsafe {
            let old = self.screens[slot].take();
            let sharp = match old {
                Some(s) if (s.w, s.h) == (w, h) => s.sharp,
                other => {
                    if let Some(s) = other {
                        gl.DeleteTextures(1, &s.sharp);
                    }
                    let mut tex = 0;
                    let levels = (w.max(h).max(1) as f32).log2().floor() as i32 + 1;
                    gl.GenTextures(1, &mut tex);
                    gl.BindTexture(ffi::TEXTURE_2D, tex);
                    gl.TexStorage2D(ffi::TEXTURE_2D, levels, ffi::RGBA8, w, h);
                    tex
                }
            };
            let mut fbo = 0;
            gl.GenFramebuffers(1, &mut fbo);
            gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, from);
            gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, fbo);
            gl.FramebufferTexture2D(
                ffi::DRAW_FRAMEBUFFER,
                ffi::COLOR_ATTACHMENT0,
                ffi::TEXTURE_2D,
                sharp,
                0,
            );
            gl.BlitFramebuffer(0, 0, w, h, 0, 0, w, h, ffi::COLOR_BUFFER_BIT, ffi::NEAREST);
            gl.DeleteFramebuffers(1, &fbo);
            gl.BindTexture(ffi::TEXTURE_2D, sharp);
            gl.GenerateMipmap(ffi::TEXTURE_2D);
            params(gl, ffi::LINEAR_MIPMAP_LINEAR);
            let near = self.blurred(
                gl,
                sharp,
                w,
                h,
                sweep::params::NEAR * unit,
                old.map(|s| s.near),
            );
            let far = self.blurred(gl, sharp, w, h, far * unit, old.map(|s| s.far));
            self.screens[slot] = Some(Screen {
                sharp,
                w,
                h,
                near,
                far,
            });
        }
    }
}

/// The turn on one screen this frame.
#[derive(Debug, Clone)]
pub struct SweepElement {
    commit: CommitCounter,
    frame: Rc<SweepFrame>,
    scale: f64,
    area: Rectangle<i32, Physical>,
    program: Made,
}

fn sweep_id() -> &'static Id {
    static ID: std::sync::OnceLock<Id> = std::sync::OnceLock::new();
    ID.get_or_init(Id::new)
}

impl SweepElement {
    pub fn of<R: AsGles>(
        renderer: &mut R,
        frame: SweepFrame,
        scale: f64,
        screen: Size<i32, Physical>,
    ) -> Option<SweepElement> {
        static FRAME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let program = ready(renderer.gles())?;
        Some(SweepElement {
            commit: CommitCounter::from(FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
            frame: Rc::new(frame),
            scale,
            area: Rectangle::from_size(screen),
            program,
        })
    }
}

impl Element for SweepElement {
    fn id(&self) -> &Id {
        sweep_id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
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

impl<R: AsGles> RenderElement<R> for SweepElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        let frame_gl = R::gles_frame(frame);
        let turn = frame_gl.transformation();
        let screen = frame_gl.output_size();
        let native = turn.transform_size(screen);
        let to_fb = |x: f64, y: f64| {
            let q = turn.transform_point_in(Point::<f64, Physical>::from((x, y)), &screen.to_f64());
            [q.x, q.y]
        };
        let (sw, sh) = (screen.w as f64, screen.h as f64);
        let (nw, nh) = (native.w as f64, native.h as f64);
        // The screen's device px (y down) to the framebuffer, and back.
        let to_fb_map = affine(to_fb(0.0, 0.0), to_fb(1.0, 0.0), to_fb(0.0, 1.0));
        let (frag_x, frag_y) = rows(invert(to_fb_map));
        // The screen's uv to the pictures' (which are the framebuffer as it is).
        let (copy_x, copy_y) = rows({
            let at = |u: f64, v: f64| {
                let p = to_fb(u * sw, v * sh);
                [p[0] / nw, p[1] / nh]
            };
            affine(at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0))
        });
        let (clip_x, clip_y) = rows({
            let at = |x: f64, y: f64| {
                let p = to_fb(x, y);
                [2.0 * p[0] / nw - 1.0, 2.0 * p[1] / nh - 1.0]
            };
            affine(at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0))
        });
        let f = self.frame.clone();
        let unit = self.scale * f.k as f64;
        let made = self.program.clone();
        frame_gl
            .with_context(|gl| unsafe {
                let mut made = made.borrow_mut();
                let Some(p) = made.as_mut() else {
                    return;
                };
                let (mut read, mut draw) = (0, 0);
                gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read);
                gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw);
                let scissor = gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE;
                gl.Disable(ffi::SCISSOR_TEST);
                let mut vao = 0;
                gl.GetIntegerv(ffi::VERTEX_ARRAY_BINDING, &mut vao);
                gl.BindVertexArray(0);
                // smithay draws its quads instanced: its divisors are put aside here.
                let mut divisors = [0i32; 2];
                for (i, d) in divisors.iter_mut().enumerate() {
                    gl.GetVertexAttribiv(i as u32, ffi::VERTEX_ATTRIB_ARRAY_DIVISOR, d);
                    gl.VertexAttribDivisor(i as u32, 0);
                }
                gl.Disable(ffi::BLEND);
                match f.take {
                    Take::Old => p.take(gl, 0, draw as u32, native.w, native.h, unit, f.far as f64),
                    Take::New => p.take(gl, 1, draw as u32, native.w, native.h, unit, f.far as f64),
                    Take::None => {}
                }
                gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
                gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
                gl.Viewport(0, 0, native.w, native.h);
                if !f.idle
                    && let Some(content) = p.screens[0]
                {
                    let revealed = if f.same {
                        content
                    } else {
                        p.screens[1].unwrap_or(content)
                    };
                    let m = p.main;
                    gl.UseProgram(m);
                    let textures = [
                        content.sharp,
                        content.near.tex,
                        content.far.tex,
                        revealed.sharp,
                        revealed.near.tex,
                        revealed.far.tex,
                    ];
                    for (i, (name, tex)) in ["uC0", "uC1", "uC2", "uR0", "uR1", "uR2"]
                        .iter()
                        .zip(textures)
                        .enumerate()
                    {
                        gl.ActiveTexture(ffi::TEXTURE0 + i as u32);
                        gl.BindTexture(ffi::TEXTURE_2D, tex);
                        gl.Uniform1i(uniform(gl, m, name), i as i32);
                    }
                    let u1 = |name: &str, v: f32| gl.Uniform1f(uniform(gl, m, name), v);
                    let i1 = |name: &str, v: bool| gl.Uniform1i(uniform(gl, m, name), v as i32);
                    let u3 = |name: &str, v: [f32; 3]| {
                        gl.Uniform3f(uniform(gl, m, name), v[0], v[1], v[2])
                    };
                    u3("uFragX", frag_x);
                    u3("uFragY", frag_y);
                    u3("uCopyX", copy_x);
                    u3("uCopyY", copy_y);
                    u1("uUnit", unit as f32);
                    gl.Uniform2f(
                        uniform(gl, m, "uFlip"),
                        f.flip[0] as u8 as f32,
                        f.flip[1] as u8 as f32,
                    );
                    u1("uOld", if f.old { 1.0 } else { 0.0 });
                    gl.Uniform2f(uniform(gl, m, "uSize"), f.size[0], f.size[1]);
                    gl.Uniform2f(uniform(gl, m, "uPx"), native.w as f32, native.h as f32);
                    i1("uLive", true);
                    gl.Uniform1fv(uniform(gl, m, "uF"), 19, f.field.as_ptr());
                    i1("uContent", f.content);
                    i1("uRevealed", f.revealed);
                    i1("uLens", f.lens);
                    i1("uSame", f.same || p.screens[1].is_none());
                    i1("uRound", true);
                    u1("uFloor", 0.0);
                    u1("uRelease", f.release);
                    u1("uAmplitude", f.amplitude);
                    u1("uLensWidth", f.lens_width);
                    u1("uAberration", f.aberration);
                    u1("uBlur", f.blur);
                    u1("uBlurAhead", f.blur_ahead);
                    u1("uBlurBehind", f.blur_behind);
                    u1("uNear", sweep::params::NEAR as f32);
                    let mut pal = [0f32; 27];
                    for (i, c) in f.palette.iter().take(9).enumerate() {
                        pal[i * 3..i * 3 + 3].copy_from_slice(c);
                    }
                    gl.Uniform3fv(uniform(gl, m, "uPal"), 9, pal.as_ptr());
                    gl.Uniform1i(
                        uniform(gl, m, "uPalCount"),
                        f.palette.len().clamp(1, 9) as i32,
                    );
                    u3("uAhead", f.ahead);
                    u3("uBehind", f.behind);
                    u1("uLead", f.lead);
                    u1("uTail", f.tail);
                    u1("uStrength", f.strength);
                    u1("uRimWidth", f.rim_width);
                    u1("uRimSoftness", f.rim_softness);
                    u1("uCorner", f.corner);
                    u1("uUneven", f.uneven);
                    u1("uPulse", f.pulse);
                    u1("uHairW", f.hair_w);
                    u1("uHairO", f.hair_o);
                    u1("uHairWhite", f.hair_white);
                    u1("uLight", if f.light { 1.0 } else { 0.0 });
                    let mut lumps = [0f32; 21];
                    for (o, v) in lumps.iter_mut().zip(&f.lumps) {
                        *o = *v;
                    }
                    gl.Uniform3fv(uniform(gl, m, "uLumps"), 7, lumps.as_ptr());
                    gl.Enable(ffi::BLEND);
                    gl.BlendFunc(ffi::ONE, ffi::ONE_MINUS_SRC_ALPHA);
                    p.quad(gl, m);

                    if !f.dots.is_empty() {
                        let d = p.dot;
                        gl.UseProgram(d);
                        gl.Uniform2f(uniform(gl, d, "uSize"), f.size[0], f.size[1]);
                        gl.Uniform1f(uniform(gl, d, "uScale"), unit as f32);
                        gl.Uniform1f(uniform(gl, d, "uUnit"), unit as f32);
                        gl.Uniform1f(uniform(gl, d, "uLight"), if f.light { 1.0 } else { 0.0 });
                        gl.Uniform1f(
                            uniform(gl, d, "uPoint"),
                            ((f.particle_size as f64 + 1.0) * unit).ceil() as f32 + 2.0,
                        );
                        gl.Uniform2f(
                            uniform(gl, d, "uFlip"),
                            f.flip[0] as u8 as f32,
                            f.flip[1] as u8 as f32,
                        );
                        gl.Uniform3f(uniform(gl, d, "uToClipX"), clip_x[0], clip_x[1], clip_x[2]);
                        gl.Uniform3f(uniform(gl, d, "uToClipY"), clip_y[0], clip_y[1], clip_y[2]);
                        gl.BindBuffer(ffi::ARRAY_BUFFER, p.dots);
                        gl.BufferData(
                            ffi::ARRAY_BUFFER,
                            std::mem::size_of_val(f.dots.as_slice()) as isize,
                            f.dots.as_ptr() as *const _,
                            ffi::STREAM_DRAW,
                        );
                        gl.EnableVertexAttribArray(0);
                        gl.VertexAttribPointer(0, 3, ffi::FLOAT, ffi::FALSE, 0, std::ptr::null());
                        gl.DrawArrays(ffi::POINTS, 0, f.dots.len() as i32);
                    }
                }
                gl.DisableVertexAttribArray(0);
                for (i, d) in divisors.iter().enumerate() {
                    gl.VertexAttribDivisor(i as u32, *d as u32);
                }
                gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
                gl.BindVertexArray(vao as u32);
                gl.UseProgram(0);
                for i in 0..6 {
                    gl.ActiveTexture(ffi::TEXTURE0 + i);
                    gl.BindTexture(ffi::TEXTURE_2D, 0);
                }
                gl.ActiveTexture(ffi::TEXTURE0);
                gl.Enable(ffi::BLEND);
                gl.BlendFunc(ffi::ONE, ffi::ONE_MINUS_SRC_ALPHA);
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
