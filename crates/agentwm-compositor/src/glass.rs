//! Glass islands: rounded shapes that bend and frost what is drawn under them and melt into one
//! another when they come close. The shapes and the glass come from `agentwm-gfx`, shared with
//! the shell. To see what is under it, an island copies that part of the screen at the moment
//! it is drawn, when everything below it is already there.
//!
//! Until the shell protocol exists, islands are set with `agentwm msg debug-glass`.

use std::{cell::RefCell, collections::HashMap, time::Duration};

use agentwm_anim::{AnimatedRect, Motion};
use agentwm_gfx::{Glass, Group, MAX_SHAPES, Rect, Shape};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Frame, Offscreen,
            element::{Element, Id, Kind, RenderElement, UnderlyingStorage},
            gles::{
                GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType, ffi,
            },
            utils::{CommitCounter, OpaqueRegions},
        },
    },
    utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
};

use agentwm_ipc::GlassSpec as Spec;

use crate::{effects::AsGles, state::State};

fn glass_of(spec: &Spec) -> Glass {
    if spec.clear {
        return Glass::CLEAR;
    }
    let mut glass = Glass::default();
    if let Some(r) = spec.refraction {
        glass.refraction = r as f32;
    }
    if let Some(f) = spec.frost {
        glass.frost = f as f32;
    }
    if let Some(h) = spec.highlight {
        glass.highlight = h as f32;
    }
    glass
}

/// A body of glass and where its shapes are on the way to.
struct Island {
    shapes: Vec<(AnimatedRect, f64)>,
    blend: f64,
    glass: Glass,
}

/// The islands of every screen, by screen name.
#[derive(Default)]
pub struct Islands(HashMap<String, Vec<Island>>);

/// A body of glass as it is drawn now: logical, from the screen's corner.
#[derive(Debug, Clone)]
pub struct View {
    pub group: Group,
    pub glass: Glass,
}

impl State {
    /// Puts `specs` on `output`, moving shapes that were there already to their new places.
    pub fn set_glass(&mut self, output: String, specs: Vec<Spec>, slow: f64) {
        let now = self.anim_now();
        let motion = self
            .motion(&self.config.animations.window_movement)
            .map(|m| slowed(m, slow));
        let resize = self
            .motion(&self.config.animations.window_resize)
            .map(|m| slowed(m, slow));
        let islands = self.glass.0.entry(output).or_default();
        islands.truncate(specs.len());
        for (i, spec) in specs.iter().enumerate() {
            let shapes: Vec<_> = spec.shapes.iter().take(MAX_SHAPES).collect();
            if i == islands.len() {
                islands.push(Island {
                    shapes: Vec::new(),
                    blend: spec.blend,
                    glass: glass_of(spec),
                });
            }
            let island = &mut islands[i];
            island.blend = spec.blend;
            island.glass = glass_of(spec);
            island.shapes.truncate(shapes.len());
            for (j, s) in shapes.iter().enumerate() {
                let rect = [s[0], s[1], s[2], s[3]];
                if j == island.shapes.len() {
                    island.shapes.push((AnimatedRect::new(rect), s[4]));
                    continue;
                }
                let (anim, radius) = &mut island.shapes[j];
                *radius = s[4];
                match (motion, resize) {
                    (Some(m), Some(r)) => anim.set_target(rect, now, m, r),
                    _ => anim.jump(rect),
                }
            }
        }
        self.redraw_requested = true;
    }

    /// The islands of `output` as they are now.
    pub fn glass_views(&self, output: &str) -> Vec<View> {
        let now = self.anim_now();
        self.glass
            .0
            .get(output)
            .into_iter()
            .flatten()
            .map(|island| {
                let remaining = island
                    .shapes
                    .iter()
                    .map(|(anim, _)| {
                        let (now, to) = (anim.value(now), anim.target());
                        (0..4).map(|k| (now[k] - to[k]).abs()).fold(0.0, f64::max)
                    })
                    .fold(0.0, f64::max);
                (
                    island,
                    agentwm_gfx::sdf::settling_blend(island.blend as f32, remaining as f32, SETTLE),
                )
            })
            .map(|(island, blend)| View {
                group: Group {
                    shapes: island
                        .shapes
                        .iter()
                        .map(|(anim, radius)| {
                            let [x, y, w, h] = anim.value(now);
                            Shape::new(
                                Rect::new(x as f32, y as f32, w as f32, h as f32),
                                *radius as f32,
                            )
                        })
                        .collect(),
                    blend,
                },
                glass: island.glass,
            })
            .collect()
    }

    pub fn glass_animating(&self, now: Duration) -> bool {
        self.glass
            .0
            .values()
            .flatten()
            .flat_map(|i| &i.shapes)
            .any(|(anim, _)| !anim.is_done(now))
    }
}

const MAX_ISLANDS: usize = 8;
/// Over the last this many pixels of their way, shapes let go of each other.
const SETTLE: f32 = 48.0;

fn ids() -> &'static [Id; MAX_ISLANDS] {
    static IDS: std::sync::OnceLock<[Id; MAX_ISLANDS]> = std::sync::OnceLock::new();
    IDS.get_or_init(|| std::array::from_fn(|_| Id::new()))
}

/// The glass program of a GL context, compiled the first time it is asked for; None when it
/// did not compile or the context cannot copy what is on screen.
struct Program(Option<GlesTexProgram>);

fn program(renderer: &mut GlesRenderer) -> Option<GlesTexProgram> {
    if let Some(p) = renderer.egl_context().user_data().get::<Program>() {
        return p.0.clone();
    }
    let blit = renderer
        .with_context(|gl| gl.BlitFramebuffer.is_loaded())
        .unwrap_or(false);
    let compiled = if !blit {
        tracing::warn!("glass is off: this GL context cannot copy what is on screen");
        None
    } else {
        let f1 = |name| UniformName::new(name, UniformType::_1f);
        let f2 = |name| UniformName::new(name, UniformType::_2f);
        let f4 = |name| UniformName::new(name, UniformType::_4f);
        renderer
            .compile_custom_texture_shader(
                [
                    include_str!("effects/shaders/glass_head.frag"),
                    agentwm_gfx::SDF_GLSL,
                    agentwm_gfx::GLASS_GLSL,
                ]
                .concat(),
                &[
                    f2("size"),
                    f1("scale"),
                    f4("shape0"),
                    f4("shape1"),
                    f4("shape2"),
                    f4("shape3"),
                    f4("radii"),
                    f1("count"),
                    f1("blend"),
                    f1("refraction"),
                    f1("bezel"),
                    f1("frost"),
                    f4("glass_tint"),
                    f1("highlight"),
                ],
            )
            .map_err(|e| tracing::warn!("glass is off, its shader did not compile: {e:?}"))
            .ok()
    };
    renderer
        .egl_context()
        .user_data()
        .insert_if_missing(|| Program(compiled.clone()));
    compiled
}

/// Textures that hold the screen under each island, kept between frames.
#[derive(Default)]
struct Copies(RefCell<HashMap<usize, GlesTexture>>);

fn copy_texture(
    renderer: &mut GlesRenderer,
    index: usize,
    size: Size<i32, Physical>,
) -> Option<GlesTexture> {
    let data = renderer.egl_context().user_data();
    data.insert_if_missing(Copies::default);
    let wanted = Size::<i32, Buffer>::from((size.w, size.h));
    if let Some(t) = data
        .get::<Copies>()
        .and_then(|c| c.0.borrow().get(&index).cloned())
        .filter(|t| smithay::backend::renderer::Texture::size(t) == wanted)
    {
        return Some(t);
    }
    let texture: GlesTexture = renderer
        .create_buffer(Fourcc::Abgr8888, wanted)
        .map_err(|e| tracing::warn!("cannot make a texture for glass: {e:?}"))
        .ok()?;
    if let Some(c) = renderer.egl_context().user_data().get::<Copies>() {
        c.0.borrow_mut().insert(index, texture.clone());
    }
    Some(texture)
}

#[derive(Debug, Clone)]
pub struct GlassElement {
    id: Id,
    commit: CommitCounter,
    area: Rectangle<i32, Physical>,
    texture: GlesTexture,
    program: GlesTexProgram,
    uniforms: Vec<Uniform<'static>>,
}

impl GlassElement {
    /// The islands of a screen of `screen` physical size, top one first.
    pub fn of<R: AsGles>(
        renderer: &mut R,
        views: &[View],
        scale: f64,
        screen: Size<i32, Physical>,
    ) -> Vec<GlassElement> {
        static FRAME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let Some(program) = program(renderer.gles()) else {
            return Vec::new();
        };
        // What is under the glass may change without the glass itself changing: draw it anew
        // with every frame.
        let commit = CommitCounter::from(FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let whole = Rectangle::from_size(screen);
        let mut out = Vec::new();
        for (i, view) in views.iter().enumerate().take(MAX_ISLANDS) {
            let Some(bounds) = view.group.bounds() else {
                continue;
            };
            let logical = Rectangle::<f64, Logical>::new(
                Point::from((bounds.x as f64, bounds.y as f64)),
                Size::from((bounds.w as f64, bounds.h as f64)),
            );
            let Some(area) = logical.to_physical_precise_round(scale).intersection(whole) else {
                continue;
            };
            let Some(texture) = copy_texture(renderer.gles(), i, area.size) else {
                continue;
            };
            let origin = area.loc.to_f64().to_logical(scale);
            let size = area.size.to_f64().to_logical(scale);
            let mut shapes = [[0.0f32; 4]; MAX_SHAPES];
            let mut radii = [0.0f32; 4];
            for (j, s) in view.group.shapes.iter().take(MAX_SHAPES).enumerate() {
                shapes[j] = [
                    s.rect.x - origin.x as f32,
                    s.rect.y - origin.y as f32,
                    s.rect.w,
                    s.rect.h,
                ];
                radii[j] = s.radius;
            }
            let g = view.glass;
            let uniforms = vec![
                Uniform::new("size", [size.w as f32, size.h as f32]),
                Uniform::new("scale", scale as f32),
                Uniform::new("shape0", shapes[0]),
                Uniform::new("shape1", shapes[1]),
                Uniform::new("shape2", shapes[2]),
                Uniform::new("shape3", shapes[3]),
                Uniform::new("radii", radii),
                Uniform::new("count", view.group.shapes.len().min(MAX_SHAPES) as f32),
                Uniform::new("blend", view.group.blend),
                Uniform::new("refraction", g.refraction),
                Uniform::new("bezel", g.bezel),
                Uniform::new("frost", g.frost),
                Uniform::new("glass_tint", g.tint),
                Uniform::new("highlight", g.highlight),
            ];
            out.push(GlassElement {
                id: ids()[i].clone(),
                commit,
                area,
                texture,
                program: program.clone(),
                uniforms,
            });
        }
        out
    }
}

impl Element for GlassElement {
    fn id(&self) -> &Id {
        &self.id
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

impl<R: AsGles> RenderElement<R> for GlassElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), R::Error> {
        let frame = R::gles_frame(frame);
        // Rotated screens are not handled yet: the copy would come out turned.
        if frame.transformation() != Transform::Normal {
            return Ok(());
        }
        let tex = self.texture.tex_id();
        let (x, y, w, h) = (dst.loc.x, dst.loc.y, dst.size.w, dst.size.h);
        frame
            .with_context(|gl| unsafe {
                // smithay draws with y flipped: row 0 of the target is the top of the screen.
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
                    x,
                    y,
                    x + w,
                    y + h,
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
                if scissor {
                    gl.Enable(ffi::SCISSOR_TEST);
                }
            })
            .map_err(R::from_gles)?;
        frame
            .render_texture_from_to(
                &self.texture,
                src,
                dst,
                damage,
                &[],
                Transform::Normal,
                1.0,
                Some(&self.program),
                &self.uniforms,
            )
            .map_err(R::from_gles)
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

/// `motion` taking `by` times as long.
fn slowed(motion: Motion, by: f64) -> Motion {
    let by = by.clamp(0.1, 20.0);
    match motion {
        Motion::Spring(mut p) => {
            p.stiffness /= by * by;
            Motion::Spring(p)
        }
        Motion::Easing { duration, curve } => Motion::Easing {
            duration: duration.mul_f64(by),
            curve,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentwm_anim::{Animated, SpringParams};

    #[test]
    fn a_slowed_move_takes_that_many_times_longer() {
        let normal = Motion::Spring(SpringParams::default());
        let slow = slowed(normal, 4.0);
        let at = |motion: Motion, t: Duration| {
            let mut a = Animated::new(0.0);
            a.set_target(100.0, Duration::ZERO, motion);
            a.value(t)
        };
        for ms in [20, 60, 120, 250] {
            let t = Duration::from_millis(ms);
            let (n, s) = (at(normal, t), at(slow, t * 4));
            assert!(
                (n - s).abs() < 0.01,
                "at {ms} ms: {n} vs {s} at four times that"
            );
            assert!(at(slow, t) < n, "the slow one is not behind at {ms} ms");
        }
    }
}
