//! Window decorations drawn with GLES shaders: rounded corners, the ring around windows and
//! their shadows.
//!
//! The rounded-corner shader, and setting it on the texture of a surface while it is drawn, come
//! from niri (github.com/YaLTeR/niri, 57fceb5, src/render_helpers/clipped_surface.rs and
//! renderer.rs). The ring and shadow shaders are this project's own.

use std::rc::Rc;

use glam::{Mat3, Vec2};
use smithay::{
    backend::renderer::{
        ImportAll, Renderer, buffer_y_inverted,
        element::{
            Element, Id, Kind, RenderElement, UnderlyingStorage,
            surface::WaylandSurfaceRenderElement, utils::RescaleRenderElement,
        },
        gles::{
            GlesError, GlesFrame, GlesPixelProgram, GlesRenderer, GlesTexProgram, Uniform,
            UniformName, UniformType, UniformValue, element::PixelShaderElement,
        },
        utils::{CommitCounter, DamageSet, OpaqueRegions},
    },
    utils::{
        Buffer, Logical, Physical, Point, Rectangle, Scale, Transform, user_data::UserDataMap,
    },
};

use crate::backend::tty::TtyRenderer;

/// A renderer that draws with a [`GlesRenderer`] underneath, so shaders can be used.
pub trait AsGles: Renderer + Sized {
    fn gles(&mut self) -> &mut GlesRenderer;
    fn gles_frame<'a, 'frame, 'buffer>(
        frame: &'a mut Self::Frame<'frame, 'buffer>,
    ) -> &'a mut GlesFrame<'frame, 'buffer>
    where
        'buffer: 'frame,
        Self: 'frame;
    fn from_gles(error: GlesError) -> Self::Error;
}

impl AsGles for GlesRenderer {
    fn gles(&mut self) -> &mut GlesRenderer {
        self
    }

    fn gles_frame<'a, 'frame, 'buffer>(
        frame: &'a mut GlesFrame<'frame, 'buffer>,
    ) -> &'a mut GlesFrame<'frame, 'buffer>
    where
        'buffer: 'frame,
    {
        frame
    }

    fn from_gles(error: GlesError) -> GlesError {
        error
    }
}

impl<'render> AsGles for TtyRenderer<'render> {
    fn gles(&mut self) -> &mut GlesRenderer {
        self.as_mut()
    }

    fn gles_frame<'a, 'frame, 'buffer>(
        frame: &'a mut Self::Frame<'frame, 'buffer>,
    ) -> &'a mut GlesFrame<'frame, 'buffer>
    where
        'buffer: 'frame,
        Self: 'frame,
    {
        frame.as_mut()
    }

    fn from_gles(error: GlesError) -> Self::Error {
        error.into()
    }
}

/// The compiled shaders of one GL context.
pub struct Shaders {
    border: GlesPixelProgram,
    shadow: GlesPixelProgram,
    rounded: GlesTexProgram,
}

/// What the context's user data holds: the shaders, or None when they did not compile.
struct Compiled(Option<Rc<Shaders>>);

impl Shaders {
    /// The shaders of the renderer's context, compiled the first time they are asked for.
    pub fn get(renderer: &mut GlesRenderer) -> Option<Rc<Shaders>> {
        if let Some(c) = renderer.egl_context().user_data().get::<Compiled>() {
            return c.0.clone();
        }
        let compiled = match Shaders::compile(renderer) {
            Ok(s) => Some(Rc::new(s)),
            Err(e) => {
                tracing::warn!("window decorations are off, their shaders did not compile: {e:?}");
                None
            }
        };
        let keep = compiled.clone();
        renderer
            .egl_context()
            .user_data()
            .insert_if_missing(|| Compiled(keep));
        compiled
    }

    fn compile(renderer: &mut GlesRenderer) -> Result<Shaders, GlesError> {
        let f1 = |name| UniformName::new(name, UniformType::_1f);
        let f2 = |name| UniformName::new(name, UniformType::_2f);
        let f4 = |name| UniformName::new(name, UniformType::_4f);
        let border = renderer.compile_custom_pixel_shader(
            include_str!("shaders/border.frag"),
            &[
                f1("scale"),
                f1("width"),
                f1("radius"),
                f4("color_from"),
                f4("color_to"),
                f2("direction"),
            ],
        )?;
        let shadow = renderer.compile_custom_pixel_shader(
            include_str!("shaders/shadow.frag"),
            &[
                f1("scale"),
                f4("color"),
                f1("sigma"),
                f4("box"),
                f1("radius"),
                f4("window"),
                f1("window_radius"),
            ],
        )?;
        let rounded = renderer.compile_custom_texture_shader(
            concat!(
                include_str!("shaders/rounded.frag"),
                include_str!("shaders/rounding_alpha.frag")
            ),
            &[
                f1("scale"),
                f1("dim"),
                f2("geo_size"),
                f4("corner_radius"),
                UniformName::new("input_to_geo", UniformType::Matrix3x3),
            ],
        )?;
        Ok(Shaders {
            border,
            shadow,
            rounded,
        })
    }
}

/// The effect programs of a context, by their source; None for one that did not compile.
#[derive(Default)]
struct Effects(std::cell::RefCell<std::collections::HashMap<String, Option<GlesTexProgram>>>);

impl Shaders {
    /// The program drawing a window through an opening or closing effect, compiled the first
    /// time it is asked for.
    pub fn effect(
        renderer: &mut GlesRenderer,
        shader: &agentwm_config::EffectShader,
    ) -> Option<GlesTexProgram> {
        use agentwm_config::EffectShader;
        let (key, body) = match shader {
            EffectShader::Builtin(name) => (name.to_string(), builtin_effect(name).to_string()),
            EffectShader::Custom(source) => (format!("custom:{source}"), source.to_string()),
        };
        let data = renderer.egl_context().user_data();
        data.insert_if_missing(Effects::default);
        if let Some(known) = data
            .get::<Effects>()
            .and_then(|e| e.0.borrow().get(&key).cloned())
        {
            return known;
        }
        let source = include_str!("shaders/rounded.frag")
            .replace(
                "//_EFFECT_DECL_",
                &format!("{}\n{body}", include_str!("shaders/effect_head.frag")),
            )
            .replace(
                "//_EFFECT_CALL_",
                "color = effect(color, coords_geo.xy, geo_size, progress);",
            )
            + include_str!("shaders/rounding_alpha.frag");
        let f1 = |name| UniformName::new(name, UniformType::_1f);
        let compiled = renderer
            .compile_custom_texture_shader(
                source,
                &[
                    f1("scale"),
                    f1("dim"),
                    UniformName::new("geo_size", UniformType::_2f),
                    UniformName::new("corner_radius", UniformType::_4f),
                    UniformName::new("input_to_geo", UniformType::Matrix3x3),
                    f1("progress"),
                    UniformName::new("geo_to_input", UniformType::Matrix3x3),
                ],
            )
            .map_err(|e| tracing::warn!("the window effect shader did not compile: {e:?}"))
            .ok();
        if let Some(effects) = renderer.egl_context().user_data().get::<Effects>() {
            effects.0.borrow_mut().insert(key, compiled.clone());
        }
        compiled
    }
}

fn builtin_effect(name: &str) -> &'static str {
    match name {
        "dissolve" => include_str!("shaders/effects/dissolve.frag"),
        "wipe" => include_str!("shaders/effects/wipe.frag"),
        "pixelate" => include_str!("shaders/effects/pixelate.frag"),
        _ => {
            "vec4 effect(vec4 color, vec2 coords, vec2 size, float progress) { return color * progress; }"
        }
    }
}

/// A shader drawing in an area, usable with any renderer that has GLES underneath.
#[derive(Debug, Clone)]
pub struct ShaderElement(PixelShaderElement);

impl ShaderElement {
    /// The ring around a window at `rect` (logical, on the output), `width` wide, its outer
    /// corners rounded by `radius + width`.
    pub fn border(
        shaders: &Shaders,
        rect: Rectangle<f64, Logical>,
        width: f64,
        radius: f64,
        paint: &agentwm_config::Paint,
        scale: f64,
        alpha: f32,
    ) -> ShaderElement {
        let area = Rectangle::new(
            Point::from((rect.loc.x - width, rect.loc.y - width)),
            (rect.size.w + 2.0 * width, rect.size.h + 2.0 * width).into(),
        )
        .to_i32_round();
        let angle = paint.angle.to_radians();
        let uniforms = vec![
            Uniform::new("scale", scale as f32),
            Uniform::new("width", width as f32),
            Uniform::new("radius", (radius + width) as f32),
            Uniform::new("color_from", paint.from.premultiplied()),
            Uniform::new("color_to", paint.to.premultiplied()),
            Uniform::new("direction", [angle.cos() as f32, angle.sin() as f32]),
        ];
        ShaderElement(PixelShaderElement::new(
            shaders.border.clone(),
            area,
            None,
            alpha,
            uniforms,
            Kind::Unspecified,
        ))
    }

    /// The shadow of a window at `rect` (logical, on the output).
    pub fn shadow(
        shaders: &Shaders,
        rect: Rectangle<f64, Logical>,
        radius: f64,
        shadow: &agentwm_config::Shadow,
        scale: f64,
        alpha: f32,
    ) -> ShaderElement {
        let sigma = shadow.softness / 2.0;
        let (dx, dy) = shadow.offset;
        let reach = shadow.spread.max(0.0) + 3.0 * sigma;
        let area = Rectangle::new(
            Point::from((
                rect.loc.x + dx.min(0.0) - reach,
                rect.loc.y + dy.min(0.0) - reach,
            )),
            (
                rect.size.w + dx.abs() + 2.0 * reach,
                rect.size.h + dy.abs() + 2.0 * reach,
            )
                .into(),
        )
        .to_i32_round();
        let local = |x: f64, y: f64| {
            [
                (x - area.loc.x as f64) as f32,
                (y - area.loc.y as f64) as f32,
            ]
        };
        let spread = shadow.spread;
        let [bx, by] = local(rect.loc.x + dx - spread, rect.loc.y + dy - spread);
        let [wx, wy] = local(rect.loc.x, rect.loc.y);
        let uniforms = vec![
            Uniform::new("scale", scale as f32),
            Uniform::new("color", shadow.color.premultiplied()),
            Uniform::new("sigma", sigma as f32),
            Uniform::new(
                "box",
                [
                    bx,
                    by,
                    (rect.size.w + 2.0 * spread) as f32,
                    (rect.size.h + 2.0 * spread) as f32,
                ],
            ),
            Uniform::new("radius", (radius + spread).max(0.0) as f32),
            Uniform::new("window", [wx, wy, rect.size.w as f32, rect.size.h as f32]),
            Uniform::new("window_radius", radius as f32),
        ];
        ShaderElement(PixelShaderElement::new(
            shaders.shadow.clone(),
            area,
            None,
            alpha,
            uniforms,
            Kind::Unspecified,
        ))
    }
}

impl Element for ShaderElement {
    fn id(&self) -> &Id {
        self.0.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.0.current_commit()
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.0.src()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.0.geometry(scale)
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.0.opaque_regions(scale)
    }
    fn alpha(&self) -> f32 {
        self.0.alpha()
    }
    fn kind(&self) -> Kind {
        self.0.kind()
    }
}

impl<R: AsGles> RenderElement<R> for ShaderElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), R::Error> {
        RenderElement::<GlesRenderer>::draw(
            &self.0,
            R::gles_frame(frame),
            src,
            dst,
            damage,
            opaque_regions,
            cache,
        )
        .map_err(R::from_gles)
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

/// How a window part is drawn: cut to `clip` (logical, on the output) with rounded corners,
/// darkened by `dim`, and, while the window opens or closes with a shader effect, through that
/// effect at the given progress.
#[derive(Debug, Clone)]
pub struct Look {
    pub clip: Rectangle<f64, Logical>,
    pub radius: f64,
    pub dim: f32,
    pub scale: f64,
    pub effect: Option<(GlesTexProgram, f32)>,
}

/// A part of a window drawn with its corners rounded and cut to the window's place.
#[derive(Debug)]
pub struct Rounded<E> {
    inner: E,
    program: GlesTexProgram,
    uniforms: Vec<Uniform<'static>>,
}

fn mat3(m: Mat3) -> UniformValue {
    UniformValue::Matrix3x3 {
        matrices: vec![m.to_cols_array()],
        transpose: false,
    }
}

/// The matrix taking texture coordinates of a surface to coordinates in the window's place
/// (0 to 1 across it). The surface's buffer is `buf_size` with `src` shown of it (both
/// logical), and it is drawn at `elem_geo`. As in niri's clipped surface.
fn surface_matrix(
    elem_geo: Rectangle<i32, Physical>,
    look: &Look,
    buf_size: Vec2,
    src: Rectangle<f64, Logical>,
    transform: Transform,
    y_inverted: bool,
) -> Mat3 {
    let elem_loc = Vec2::new(elem_geo.loc.x as f32, elem_geo.loc.y as f32);
    let elem_size = Vec2::new(elem_geo.size.w as f32, elem_geo.size.h as f32);
    let geo = look.clip.to_physical_precise_round(look.scale);
    let geo_loc = Vec2::new(geo.loc.x, geo.loc.y);
    let geo_size = Vec2::new(geo.size.w, geo.size.h);
    let src_loc = Vec2::new(src.loc.x as f32, src.loc.y as f32);
    let src_size = Vec2::new(src.size.w as f32, src.size.h as f32);
    // As in niri: 90 and 270 need swapping here, the flipped ones do not.
    let transform = match transform {
        Transform::_90 => Transform::_270,
        Transform::_270 => Transform::_90,
        t => t,
    };
    let transform = Mat3::from_translation(Vec2::new(0.5, 0.5))
        * Mat3::from(transform.matrix())
        * Mat3::from_translation(-Vec2::new(0.5, 0.5));
    let y_invert = if y_inverted {
        Mat3::from_translation(Vec2::new(0.0, 1.0)) * Mat3::from_scale(Vec2::new(1.0, -1.0))
    } else {
        Mat3::IDENTITY
    };
    transform
        * Mat3::from_scale(elem_size / geo_size)
        * Mat3::from_translation((elem_loc - geo_loc) / elem_size)
        * Mat3::from_scale(buf_size / src_size)
        * Mat3::from_translation(-src_loc / buf_size)
        * y_invert
}

/// Where a part stretched by `resize` around `origin` ends up, as [`RescaleRenderElement`]
/// computes it.
fn rescaled(
    mut g: Rectangle<i32, Physical>,
    origin: Point<i32, Physical>,
    resize: Scale<f64>,
) -> Rectangle<i32, Physical> {
    g.loc -= origin;
    g = g.to_f64().upscale(resize).to_i32_round();
    g.loc += origin;
    g
}

impl<E> Rounded<E> {
    fn build(inner: E, input_to_geo: Mat3, shaders: &Shaders, look: &Look) -> Self {
        let r = look.radius as f32;
        let mut uniforms = vec![
            Uniform::new("scale", look.scale as f32),
            Uniform::new("dim", look.dim),
            Uniform::new(
                "geo_size",
                [look.clip.size.w as f32, look.clip.size.h as f32],
            ),
            Uniform::new("corner_radius", [r, r, r, r]),
            Uniform::new("input_to_geo", mat3(input_to_geo)),
        ];
        let program = match &look.effect {
            Some((program, progress)) => {
                uniforms.push(Uniform::new("progress", *progress));
                uniforms.push(Uniform::new("geo_to_input", mat3(input_to_geo.inverse())));
                program.clone()
            }
            None => shaders.rounded.clone(),
        };
        Rounded {
            inner,
            program,
            uniforms,
        }
    }
}

impl<R: Renderer + ImportAll> Rounded<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>
where
    R::TextureId: Clone + 'static,
{
    /// A surface of a window, stretched by `resize` around `origin` as
    /// [`RescaleRenderElement`] does.
    pub fn new(
        shaders: &Shaders,
        surface: WaylandSurfaceRenderElement<R>,
        origin: Point<i32, Physical>,
        resize: Scale<f64>,
        look: &Look,
    ) -> Self {
        let elem_geo = rescaled(surface.geometry(Scale::from(look.scale)), origin, resize);
        let buf = surface.buffer_size();
        let matrix = surface_matrix(
            elem_geo,
            look,
            Vec2::new(buf.w as f32, buf.h as f32),
            surface.view().src,
            surface.transform(),
            buffer_y_inverted(surface.buffer()).unwrap_or(false),
        );
        Self::build(
            RescaleRenderElement::from_element(surface, origin, resize),
            matrix,
            shaders,
            look,
        )
    }
}

impl<T: smithay::backend::renderer::Texture + Clone + 'static>
    Rounded<
        RescaleRenderElement<smithay::backend::renderer::element::texture::TextureRenderElement<T>>,
    >
{
    /// A part of a window's snapshot, stretched by `resize` around `origin`.
    pub fn snapshot(
        shaders: &Shaders,
        part: crate::snapshot::PartElement<T>,
        origin: Point<i32, Physical>,
        resize: Scale<f64>,
        look: &Look,
    ) -> Self {
        let elem_geo = rescaled(
            part.element.geometry(Scale::from(look.scale)),
            origin,
            resize,
        );
        let matrix = surface_matrix(
            elem_geo,
            look,
            Vec2::new(part.buffer_size.w as f32, part.buffer_size.h as f32),
            part.src,
            part.transform,
            false,
        );
        Self::build(
            RescaleRenderElement::from_element(part.element, origin, resize),
            matrix,
            shaders,
            look,
        )
    }
}

impl<E: Element> Element for Rounded<E> {
    fn id(&self) -> &Id {
        self.inner.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }
    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }
    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.inner.location(scale)
    }
    fn transform(&self) -> Transform {
        self.inner.transform()
    }
    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        self.inner.damage_since(scale, commit)
    }
    // The cut-away corners are not opaque; leaving the regions out keeps what lies under them
    // drawn.
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl<R: AsGles, E: RenderElement<R>> RenderElement<R> for Rounded<E> {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), R::Error> {
        R::gles_frame(frame)
            .override_default_tex_program(self.program.clone(), self.uniforms.clone());
        let result = self
            .inner
            .draw(frame, src, dst, damage, opaque_regions, cache);
        R::gles_frame(frame).clear_tex_program_override();
        result
    }

    fn underlying_storage(&self, _renderer: &mut R) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

/// How one window is decorated when drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Deco {
    /// Tells apart the elements of different windows in [`Cache`].
    pub key: u64,
    pub radius: f64,
    /// Width and colour of the ring.
    pub border: Option<(f64, agentwm_config::Paint)>,
    /// The shadow, its colour already picked for the focus.
    pub shadow: Option<agentwm_config::Shadow>,
    /// A floating window casts its shadow on the windows under it; tiled ones only on the
    /// background.
    pub floating: bool,
    /// Multiplies the window's opacity.
    pub opacity: f32,
    /// Share by which the window is drawn darker.
    pub dim: f32,
}

/// The ring and shadow elements of each window from the frames before, one cache per GL
/// context. Handing out the same element while nothing about it changed keeps its id, so the
/// damage tracker does not redraw it every frame.
#[derive(Default)]
pub struct Cache {
    elements: std::collections::HashMap<(u64, u8), (Vec<u64>, ShaderElement, u64)>,
    frame: u64,
}

/// Frames an element of a window no longer drawn (closed, or on a hidden workspace) is kept.
const KEEP_FRAMES: u64 = 600;

impl Cache {
    pub fn of(renderer: &mut GlesRenderer) -> Rc<std::cell::RefCell<Cache>> {
        let data = renderer.egl_context().user_data();
        data.insert_if_missing(|| Rc::new(std::cell::RefCell::new(Cache::default())));
        data.get::<Rc<std::cell::RefCell<Cache>>>()
            .expect("inserted above")
            .clone()
    }

    /// Called once per frame drawn; drops what has not been asked for in a while.
    pub fn next_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.elements
            .retain(|_, (_, _, used)| *used + KEEP_FRAMES > frame);
    }

    pub fn get(
        &mut self,
        key: (u64, u8),
        params: &[f64],
        make: impl FnOnce() -> ShaderElement,
    ) -> ShaderElement {
        let params: Vec<u64> = params.iter().map(|p| p.to_bits()).collect();
        let frame = self.frame;
        match self.elements.get_mut(&key) {
            Some((p, e, used)) if *p == params => {
                *used = frame;
                e.clone()
            }
            _ => {
                let e = make();
                self.elements.insert(key, (params, e.clone(), frame));
                e
            }
        }
    }
}

impl crate::state::State {
    /// How window `id` is decorated now, by the config and its rules; None for a fullscreen
    /// window, or when every decoration is off.
    pub fn deco_of(
        &self,
        id: agentwm_layout::WindowId,
        window: &smithay::desktop::Window,
    ) -> Option<Deco> {
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
        if self.fullscreen.contains(&id) {
            return None;
        }
        let toplevel = window.toplevel()?;
        let d = &self.config.decoration;
        let (app_id, title) = crate::state::toplevel_names(toplevel);
        let rule = agentwm_config::settings_for(
            &self.config.rules,
            app_id.as_deref().unwrap_or(""),
            title.as_deref().unwrap_or(""),
        );
        let active =
            toplevel.with_pending_state(|s| s.states.contains(xdg_toplevel::State::Activated));
        let radius = rule.corner_radius.unwrap_or(d.corner_radius);
        let paint = if active {
            d.border.active
        } else {
            d.border.inactive
        };
        let border = (rule.border != Some(false) && d.border.width > 0.0 && !paint.is_clear())
            .then_some((d.border.width, paint));
        let color = if active {
            d.shadow.color
        } else {
            d.shadow.inactive_color
        };
        let shadow = (d.shadow.on && rule.shadow != Some(false) && color.a > 0.0)
            .then_some(agentwm_config::Shadow { color, ..d.shadow });
        let any = radius > 0.0
            || d.border.width > 0.0
            || d.shadow.on
            || d.dim_inactive > 0.0
            || d.active_opacity < 1.0
            || d.inactive_opacity < 1.0
            || rule.opacity.is_some();
        any.then_some(Deco {
            key: id.0,
            radius,
            border,
            shadow,
            floating: self.workspaces.is_floating(id),
            opacity: rule.opacity.unwrap_or(if active {
                d.active_opacity
            } else {
                d.inactive_opacity
            }) as f32,
            dim: if active { 0.0 } else { d.dim_inactive as f32 },
        })
    }
}

impl<E: Element> Rounded<E> {
    /// A part of a plain texture: `src` (in the texture's pixels) of a texture `buffer` pixels
    /// in size, drawn exactly at `clip` and cut to it with rounded corners.
    pub fn texture(
        shaders: &Shaders,
        inner: E,
        buffer: (f64, f64),
        src: Rectangle<f64, Logical>,
        clip: Rectangle<f64, Logical>,
        radius: f64,
        scale: f64,
    ) -> Self {
        let buf = Vec2::new(buffer.0 as f32, buffer.1 as f32);
        let src_loc = Vec2::new(src.loc.x as f32, src.loc.y as f32);
        let src_size = Vec2::new(src.size.w as f32, src.size.h as f32);
        let input_to_geo =
            Mat3::from_scale(buf / src_size) * Mat3::from_translation(-src_loc / buf);
        let look = Look {
            clip,
            radius,
            dim: 0.0,
            scale,
            effect: None,
        };
        Self::build(inner, input_to_geo, shaders, &look)
    }
}

impl Deco {
    /// No decoration: for a window that only opens or closes through a shader effect.
    pub fn plain() -> Deco {
        Deco {
            key: 0,
            radius: 0.0,
            border: None,
            shadow: None,
            floating: false,
            opacity: 1.0,
            dim: 0.0,
        }
    }
}
