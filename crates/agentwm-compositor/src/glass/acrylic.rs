//! Windows 11's Acrylic material for the compositor's own panels (Alt-Tab now): what is behind
//! is blurred, its lightness replaced by the material's while its hue and saturation stay, then
//! tinted, with a little noise over it, so the page shows through as soft colour.
//!
//! The recipe and its values are microsoft-ui-xaml's AcrylicBrush
//! (github.com/microsoft/microsoft-ui-xaml, 9acd38c, MIT):
//! `controls/dev/Materials/Acrylic/AcrylicBrush.cpp` (the luminosity recipe, BlurAmount 30,
//! noise opacity 0.02; the effects there have Color and Luminosity named the wrong way round,
//! as its comments say, so its "Color" step is the W3C luminosity blend and its "Luminosity"
//! step the color blend) and `AcrylicBrush_themeresources.xaml`
//! (`AcrylicBackgroundFillColorDefaultBrush`, the flyout material, light and dark).
//! The blur's 32-tap spiral over mipmaps is the kit's `frosted()` in agentwm-gfx's
//! liquid_glass.frag. Microsoft's noise is a 256 px picture; here it is a hash of the pixel.

use std::{cell::RefCell, rc::Rc};

use smithay::{
    backend::renderer::{
        Frame as _,
        element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
        gles::{GlesRenderer, ffi},
        utils::{CommitCounter, OpaqueRegions},
    },
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size},
};

use super::liquid::{affine, apply, compile, invert, rows};
use crate::effects::AsGles;
use crate::own_ui::acrylic::{Acrylic, BLUR, NOISE, Recipe};

/// How far out the blur reads, in deviations (the spiral's reach).
const REACH: f32 = 2.5;

const FRAGMENT: &str = "#version 300 es
precision highp float;
uniform sampler2D uBack;
uniform vec3 uFragX, uFragY, uBackX, uBackY;
uniform vec4 uBody;
uniform float uRadius, uSigma, uLod, uAlpha, uPx;
uniform vec3 uTint, uTintShift;
uniform float uTintOpacity, uLumOpacity, uNoise;
out vec4 outColor;
float lum(vec3 c) { return dot(c, vec3(0.3, 0.59, 0.11)); }
vec3 clipColor(vec3 c) {
  float l = lum(c);
  float n = min(min(c.r, c.g), c.b);
  float x = max(max(c.r, c.g), c.b);
  if (n < 0.0) c = l + (c - l) * l / (l - n);
  if (x > 1.0) c = l + (c - l) * (1.0 - l) / (x - l);
  return c;
}
vec3 setLum(vec3 c, float l) { return clipColor(c + (l - lum(c))); }
vec3 back(vec2 p) {
  vec3 q = vec3(p, 1.0);
  return textureLod(uBack, vec2(dot(uBackX, q), dot(uBackY, q)), uLod).rgb;
}
float hash(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * 0.1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
void main() {
  vec3 f = vec3(gl_FragCoord.xy, 1.0);
  vec2 p = vec2(dot(uFragX, f), dot(uFragY, f));
  vec2 h = uBody.zw * 0.5;
  vec2 c = uBody.xy + h;
  float r = min(uRadius, min(h.x, h.y));
  vec2 q = abs(p - c) - h + r;
  float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
  float cover = clamp(0.5 - d, 0.0, 1.0);
  if (cover <= 0.0) {
    outColor = vec4(0.0);
    return;
  }
  vec3 sum = vec3(0.0);
  float total = 0.0;
  for (int i = 0; i < 32; i++) {
    float k = float(i) + 0.5;
    float rr = sqrt(k / 32.0) * 2.5 * uSigma;
    float a = k * 2.39996323;
    float w = exp(-0.5 * rr * rr / (uSigma * uSigma));
    sum += back(p + rr * vec2(cos(a), sin(a))) * w;
    total += w;
  }
  vec3 b = sum / total;
  vec3 lit = mix(b, setLum(b, lum(uTint)), uLumOpacity);
  vec3 col = mix(lit, setLum(uTint, lum(lit)), uTintOpacity);
  col = mix(clamp(col + uTintShift, 0.0, 1.0), vec3(hash(floor(p / uPx))), uNoise);
  outColor = vec4(clamp(col, 0.0, 1.0), 1.0) * (cover * uAlpha);
}
";

#[derive(Debug)]
struct Program {
    id: u32,
    places: std::collections::HashMap<&'static str, i32>,
    quad: u32,
    /// Each panel's copy of what is behind, with its mipmaps: by slot, its size.
    copies: std::collections::HashMap<usize, (u32, i32, i32)>,
}

type Made = Rc<RefCell<Option<Program>>>;

/// Compiles this program and the liquid glass one (the selection's) on this GL context if they
/// are not yet.
pub fn warm<R: AsGles>(renderer: &mut R) {
    let _ = ready(renderer.gles());
    super::liquid::warm(renderer.gles());
}

fn ready(renderer: &mut GlesRenderer) -> Option<Made> {
    struct Held(Made);
    let data = renderer.egl_context().user_data();
    if let Some(Held(made)) = data.get::<Held>() {
        return made.borrow().is_some().then(|| made.clone());
    }
    let made = renderer
        .with_context(|gl| unsafe {
            let vertex = compile(gl, ffi::VERTEX_SHADER, agentwm_gfx::liquid::VERTEX)?;
            let fragment = compile(gl, ffi::FRAGMENT_SHADER, FRAGMENT)?;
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
                return Err("the acrylic program did not link".to_string());
            }
            let mut quad = 0;
            gl.GenBuffers(1, &mut quad);
            Ok(Program {
                id,
                places: Default::default(),
                quad,
                copies: Default::default(),
            })
        })
        .map_err(|e| e.to_string())
        .and_then(|r| r)
        .map_err(|e| tracing::warn!("acrylic is off: {e}"))
        .ok();
    let ok = made.is_some();
    let made: Made = Rc::new(RefCell::new(made));
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| Held(made.clone()));
    ok.then_some(made)
}

/// An acrylic panel on screen. Its geometry is all it copies (the body and as far around it
/// as the blur reads), so all of that is drawn fresh beneath it before it copies: it never
/// blurs a picture of itself or of what lies over it.
#[derive(Debug, Clone)]
pub struct AcrylicElement {
    id: Id,
    commit: CommitCounter,
    panel: Acrylic,
    scale: f64,
    copy: Rectangle<i32, Physical>,
    slot: usize,
    program: Made,
    probe: super::probe::Shared,
    light: Option<f32>,
    /// Added to its colour: the theme tint and the hint of what is behind it.
    tint: [f32; 3],
}

impl AcrylicElement {
    /// The panel on a screen of `screen` physical size (as drawn) at `scale`, copying into
    /// `slot`; None when it is off screen or the program could not be made.
    pub fn of<R: AsGles>(
        renderer: &mut R,
        panel: Acrylic,
        slot: usize,
        scale: f64,
        screen: Size<i32, Physical>,
    ) -> Option<AcrylicElement> {
        static FRAME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let program = ready(renderer.gles())?;
        let [x, y, w, h] = panel.room;
        let [bx, by, bw, bh] = panel.body;
        let (x0, y0) = (x.min(bx), y.min(by));
        let (x1, y1) = ((x + w).max(bx + bw), (y + h).max(by + bh));
        let reach = BLUR * REACH + 2.0;
        let s = scale as f32;
        let px = |v: f32| (v * s).floor() as i32;
        let pxc = |v: f32| (v * s).ceil() as i32;
        let copy = Rectangle::<i32, Physical>::from_extremities(
            (px(x0 - reach), px(y0 - reach)),
            (pxc(x1 + reach), pxc(y1 + reach)),
        )
        .intersection(Rectangle::from_size(screen))?;
        let probe = super::probe_for(renderer.gles(), slot);
        let (light, tint) = {
            let mut p = probe.borrow_mut();
            let seen = p.update(renderer.gles()).map(|s| s[0]);
            (p.light(), super::tint().shift(seen))
        };
        Some(AcrylicElement {
            id: super::slot_id(slot),
            commit: CommitCounter::from(FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
            panel,
            scale,
            copy,
            slot,
            program,
            probe,
            light,
            tint,
        })
    }

    /// How light the page behind it came out (eased), once read.
    pub fn light(&self) -> Option<f32> {
        self.light
    }
}

impl Element for AcrylicElement {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((self.copy.size.w as f64, self.copy.size.h as f64).into())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.copy
    }
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: AsGles> RenderElement<R> for AcrylicElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        _src: Rectangle<f64, Buffer>,
        _dst: Rectangle<i32, Physical>,
        _damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        if self.panel.alpha <= 0.0 {
            return Ok(());
        }
        let frame_gl = R::gles_frame(frame);
        let turn = frame_gl.transformation();
        let screen = frame_gl.output_size();
        let native = turn.transform_size(screen);
        let fbc = turn.transform_rect_in(self.copy, &screen);
        let to_fb = |p: [f64; 2]| {
            let q = turn
                .transform_point_in(Point::<f64, Physical>::from((p[0], p[1])), &screen.to_f64());
            [q.x, q.y]
        };
        // Screen pixels (as drawn) to the framebuffer, and back.
        let screen_to_fb = affine(to_fb([0.0, 0.0]), to_fb([1.0, 0.0]), to_fb([0.0, 1.0]));
        let fb_to_screen = invert(screen_to_fb);
        // Screen pixels to the copy's texture coordinates.
        let screen_to_copy = {
            let at = |p: [f64; 2]| {
                let q = apply(screen_to_fb, p);
                [
                    (q[0] - fbc.loc.x as f64) / fbc.size.w as f64,
                    (q[1] - fbc.loc.y as f64) / fbc.size.h as f64,
                ]
            };
            affine(at([0.0, 0.0]), at([1.0, 0.0]), at([0.0, 1.0]))
        };
        let (frag_x, frag_y) = rows(fb_to_screen);
        let (back_x, back_y) = rows(screen_to_copy);
        let s = self.scale as f32;
        let [bx, by, bw, bh] = self.panel.body.map(|v| v * s);
        let sigma = BLUR * s;
        let recipe = Recipe::at(self.panel.dark);
        let quad_fb = {
            let a = to_fb([bx as f64 - 1.0, by as f64 - 1.0]);
            let b = to_fb([(bx + bw) as f64 + 1.0, (by + bh) as f64 + 1.0]);
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ]
        };
        let probe = self.probe.clone();
        let size = [
            (fbc.size.w as f64 / self.scale) as f32,
            (fbc.size.h as f64 / self.scale) as f32,
        ];
        let body_in_copy = {
            let a = to_fb([bx as f64, by as f64]);
            let b = to_fb([(bx + bw) as f64, (by + bh) as f64]);
            [
                ((a[0].min(b[0]) - fbc.loc.x as f64) / self.scale) as f32,
                ((a[1].min(b[1]) - fbc.loc.y as f64) / self.scale) as f32,
                ((a[0] - b[0]).abs() / self.scale) as f32,
                ((a[1] - b[1]).abs() / self.scale) as f32,
            ]
        };
        let (slot, alpha, radius) = (self.slot, self.panel.alpha, self.panel.radius * s);
        let made = self.program.clone();
        frame_gl
            .with_context(|gl| unsafe {
                let mut made = made.borrow_mut();
                let Some(program) = made.as_mut() else {
                    return;
                };
                let (w, h) = (fbc.size.w, fbc.size.h);
                let tex = match program.copies.get(&slot) {
                    Some(&(tex, cw, ch)) if (cw, ch) == (w, h) => tex,
                    had => {
                        if let Some(&(old, _, _)) = had {
                            gl.DeleteTextures(1, &old);
                        }
                        let levels = (w.max(h).max(1) as f32).log2().floor() as i32 + 1;
                        let mut tex = 0;
                        gl.GenTextures(1, &mut tex);
                        gl.BindTexture(ffi::TEXTURE_2D, tex);
                        gl.TexStorage2D(ffi::TEXTURE_2D, levels, ffi::RGBA8, w, h);
                        gl.BindTexture(ffi::TEXTURE_2D, 0);
                        program.copies.insert(slot, (tex, w, h));
                        tex
                    }
                };
                let (mut read, mut draw) = (0, 0);
                gl.GetIntegerv(ffi::READ_FRAMEBUFFER_BINDING, &mut read);
                gl.GetIntegerv(ffi::DRAW_FRAMEBUFFER_BINDING, &mut draw);
                let scissor = gl.IsEnabled(ffi::SCISSOR_TEST) == ffi::TRUE;
                gl.Disable(ffi::SCISSOR_TEST);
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
                    fbc.loc.x + w,
                    fbc.loc.y + h,
                    0,
                    0,
                    w,
                    h,
                    ffi::COLOR_BUFFER_BIT,
                    ffi::NEAREST,
                );
                gl.BindFramebuffer(ffi::READ_FRAMEBUFFER, read as u32);
                gl.BindFramebuffer(ffi::DRAW_FRAMEBUFFER, draw as u32);
                gl.DeleteFramebuffers(1, &fbo);
                probe
                    .borrow_mut()
                    .read(gl, tex, w, h, size, &[(body_in_copy, radius / s)]);
                gl.BindTexture(ffi::TEXTURE_2D, tex);
                gl.GenerateMipmap(ffi::TEXTURE_2D);
                for (k, v) in [
                    (ffi::TEXTURE_MIN_FILTER, ffi::LINEAR_MIPMAP_LINEAR),
                    (ffi::TEXTURE_MAG_FILTER, ffi::LINEAR),
                    (ffi::TEXTURE_WRAP_S, ffi::CLAMP_TO_EDGE),
                    (ffi::TEXTURE_WRAP_T, ffi::CLAMP_TO_EDGE),
                ] {
                    gl.TexParameteri(ffi::TEXTURE_2D, k, v as i32);
                }
                gl.UseProgram(program.id);
                let mut place = |name: &'static str| {
                    *program.places.entry(name).or_insert_with(|| {
                        let text = std::ffi::CString::new(name).expect("no nul");
                        gl.GetUniformLocation(program.id, text.as_ptr())
                    })
                };
                gl.Uniform1i(place("uBack"), 0);
                gl.Uniform3f(place("uFragX"), frag_x[0], frag_x[1], frag_x[2]);
                gl.Uniform3f(place("uFragY"), frag_y[0], frag_y[1], frag_y[2]);
                gl.Uniform3f(place("uBackX"), back_x[0], back_x[1], back_x[2]);
                gl.Uniform3f(place("uBackY"), back_y[0], back_y[1], back_y[2]);
                gl.Uniform4f(place("uBody"), bx, by, bw, bh);
                gl.Uniform1f(place("uRadius"), radius);
                gl.Uniform1f(place("uSigma"), sigma);
                // Each tap reads a mip about as wide as the gap between taps.
                gl.Uniform1f(place("uLod"), ((sigma * 0.8).log2() - 0.5).max(0.0));
                gl.Uniform1f(place("uAlpha"), alpha);
                gl.Uniform1f(place("uPx"), s.max(1.0));
                let t = recipe.tint;
                gl.Uniform3f(place("uTint"), t[0], t[1], t[2]);
                gl.Uniform1f(place("uTintOpacity"), recipe.tint_opacity);
                let [r, g, b] = self.tint;
                gl.Uniform3f(place("uTintShift"), r, g, b);
                gl.Uniform1f(place("uLumOpacity"), recipe.luminosity_opacity);
                gl.Uniform1f(place("uNoise"), NOISE);
                gl.ActiveTexture(ffi::TEXTURE0);
                let ndc = |x: f64, y: f64| {
                    [
                        (2.0 * x / native.w as f64 - 1.0) as f32,
                        (2.0 * y / native.h as f64 - 1.0) as f32,
                    ]
                };
                let [x0, y0, x1, y1] = quad_fb;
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
                gl.DrawArrays(ffi::TRIANGLE_STRIP, 0, 4);
                gl.DisableVertexAttribArray(0);
                gl.BindBuffer(ffi::ARRAY_BUFFER, 0);
                gl.BindVertexArray(vao as u32);
                gl.UseProgram(0);
                gl.BindTexture(ffi::TEXTURE_2D, 0);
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
