use std::path::Path;

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture,
            damage::OutputDamageTracker,
            element::{
                Id, Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                render_elements,
                solid::SolidColorRenderElement,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
                texture::TextureRenderElement,
                utils::{CropRenderElement, RescaleRenderElement},
            },
        },
    },
    desktop::PopupManager,
    output::Output,
    utils::{Logical, Physical, Point, Rectangle, Scale, Size},
};

use crate::{
    anim::{RenderItem, Source},
    backend::Backend,
    effects::{AsGles, Cache, Look, Rounded, ShaderElement, Shaders},
    preview::PreviewView,
    state::State,
};

/// One id for every plain-colour fill, so the damage tracker sees the same element move.
fn fill_id() -> Id {
    static ID: std::sync::OnceLock<Id> = std::sync::OnceLock::new();
    ID.get_or_init(Id::new).clone()
}

/// What see-through windows and panels show behind them.
#[derive(Clone, Copy)]
pub struct Backdrop<'a> {
    pub wallpaper: &'a crate::wallpaper::Shown,
    /// Namespaces of the layer surfaces that show it.
    pub layers: &'a [String],
}

/// A notice banner and its size in physical pixels.
pub type Banner = (MemoryRenderBuffer, (i32, i32));

/// What the compositor draws over an output: the notice or question, and frames around the
/// user's windows agents work in, each with a tag naming the agent.
#[derive(Default)]
pub struct Overlay {
    /// The Dynamic Island: a notice, a question, a step handed to the user, the share dot.
    pub island: Option<crate::island::IslandView>,
    /// Window rectangles in global logical coordinates.
    pub frames: Vec<(Rectangle<i32, Logical>, Banner)>,
    /// While the session is locked: the screen's lock surface, once there is one. Nothing
    /// else is drawn then.
    pub lock: Option<Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>>,
    /// A fullscreen window covers the screen: panels go under the windows.
    pub fullscreen: bool,
    /// The theme's background and agent colours, premultiplied.
    pub background: [f32; 4],
    pub agent: [f32; 4],
    pub wallpaper: Option<crate::wallpaper::Shown>,
    pub blur_layers: Vec<String>,
    /// The recent windows switcher, on the screen it is open on.
    pub switcher: Option<crate::switcher::SwitcherView>,
    /// Glass islands, logical from the screen's corner.
    pub glass: Vec<crate::glass::View>,
    /// The compositor's own panels (notices, the switcher) lie on glass.
    pub glass_ui: bool,
    /// Liquid glass, logical from the screen's corner.
    pub liquid: crate::glass::Lenses,
    /// Liquid Glass UI's controls, logical from the screen's corner.
    pub controls: Vec<crate::glass::ControlView>,
    /// The pointer on this screen, logical from its corner, for the rim light of glass.
    pub pointer: Option<[f32; 2]>,
    /// The user's own pointer on this screen, for the glint of the panels' edge, and the
    /// animation clock it eases by (None: animations are off).
    pub users_pointer: Option<[f32; 2]>,
    pub glint_clock: Option<std::time::Duration>,
    /// A picture for a program, taken between the screen's own frames.
    pub for_program: bool,
}

/// When glass is drawn: the pointer on the screen, the screen's size as drawn and whether it
/// is turned on its side, for the glass programs put under their surfaces.
type SurfaceGlass = Option<(Option<[f32; 2]>, Size<i32, Physical>, bool)>;

/// Ids for the four sides of each frame.
fn frame_ids() -> &'static [[Id; 4]; MAX_FRAMES] {
    static IDS: std::sync::OnceLock<[[Id; 4]; MAX_FRAMES]> = std::sync::OnceLock::new();
    IDS.get_or_init(|| std::array::from_fn(|_| std::array::from_fn(|_| Id::new())))
}

const MAX_FRAMES: usize = 8;

render_elements! {
    pub OutputElement<R> where R: ImportAll + ImportMem + AsGles;
    Notice=MemoryRenderBufferRenderElement<R>,
    Window=RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    Snapshot=RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>,
    Surface=WaylandSurfaceRenderElement<R>,
    Fill=SolidColorRenderElement,
    // The Preview kinds are also windows cut to their workspace while it slides.
    PreviewWindow=CropRenderElement<RescaleRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>>,
    PreviewSnapshot=CropRenderElement<RescaleRenderElement<RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>>>,
    // A window cut to its place, or a layer surface cut to the preview.
    Cropped=CropRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>,
    PreviewFill=CropRenderElement<RescaleRenderElement<SolidColorRenderElement>>,
    PreviewCropped=CropRenderElement<RescaleRenderElement<CropRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>>>,
    Rounded=Rounded<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>,
    Shader=ShaderElement,
    Glass=crate::glass::GlassElement,
    Liquid=crate::glass::LiquidElement,
    Control=crate::glass::ControlElement,
    Sweep=crate::glass::SweepElement,
    PreviewRounded=CropRenderElement<RescaleRenderElement<Rounded<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>>>,
    PreviewShader=CropRenderElement<RescaleRenderElement<ShaderElement>>,
    Blur=Rounded<MemoryRenderBufferRenderElement<R>>,
    RoundedSnapshot=Rounded<RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>>,
    PreviewRoundedSnapshot=CropRenderElement<RescaleRenderElement<Rounded<RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>>>>,
    PreviewBlur=CropRenderElement<RescaleRenderElement<Rounded<MemoryRenderBufferRenderElement<R>>>>,
}

/// An id per plain-colour fill of the preview, which are drawn in the same frame.
fn preview_ids() -> &'static [Id; 3] {
    static IDS: std::sync::OnceLock<[Id; 3]> = std::sync::OnceLock::new();
    IDS.get_or_init(|| [Id::new(), Id::new(), Id::new()])
}

/// The size of `output` in physical pixels as drawn, and whether it is turned on its side.
fn oriented(output: Option<&Output>) -> Option<(Size<i32, Physical>, bool)> {
    let output = output?;
    let turn = output.current_transform();
    let turned = turn.transform_size(Size::<i32, Physical>::from((1, 2))).w == 2;
    Some((turn.transform_size(output.current_mode()?.size), turned))
}

/// Draws `items` (bottom to top) on an output whose top-left corner is `output_loc`, returning
/// render elements front to back. Each window is scaled from the size of its buffer to the
/// rectangle its animation is at. Popups come first so that a menu reaching past its own
/// window is drawn over the neighbouring windows instead of under them.
#[allow(clippy::too_many_arguments)]
pub fn output_elements<R>(
    renderer: &mut R,
    items: &[RenderItem],
    output_loc: Point<i32, Logical>,
    output_scale: f64,
    overlay: &Overlay,
    output_width: i32,
    output: Option<&Output>,
    preview: Option<&PreviewView>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    if let Some(lock) = &overlay.lock {
        return lock_elements(renderer, lock.as_ref(), output_scale, output);
    }
    Cache::of(renderer.gles()).borrow_mut().next_frame();
    if overlay.glass_ui {
        // Made before the first panel needs it, so opening one does not wait for a compile.
        crate::glass::warm_liquid(renderer.gles());
    }
    let (screen, turned) =
        oriented(output).unwrap_or((Size::from((output_width, output_width)), false));
    let mut out = Vec::new();
    // The island lies in front of everything, agents' windows and programs' glass included.
    if let Some(view) = &overlay.island {
        out.extend(island_elements(
            renderer,
            view,
            output_scale,
            screen,
            output
                .is_some()
                .then_some(turned)
                .filter(|_| overlay.glass_ui),
        ));
    }
    if let Some(view) = &overlay.switcher {
        out.extend(switcher_elements(
            renderer,
            view,
            output_scale,
            overlay.glass_ui.then_some((screen, turned)),
        ));
    }
    out.extend(frame_elements(renderer, overlay, output_loc, output_scale));
    if !overlay.liquid.is_empty() && output.is_some() {
        out.extend(
            crate::glass::liquid_elements(renderer, &overlay.liquid, output_scale, screen, turned)
                .into_iter()
                .map(OutputElement::Liquid),
        );
    }
    if !overlay.controls.is_empty() && output.is_some() {
        out.extend(
            crate::glass::ControlElement::of(renderer, &overlay.controls, output_scale, screen)
                .into_iter()
                .map(OutputElement::Control),
        );
    }
    if !overlay.glass.is_empty() && output.is_some() {
        out.extend(
            crate::glass::GlassElement::of(
                renderer,
                &overlay.glass,
                output_scale,
                screen,
                0,
                turned,
            )
            .into_iter()
            .map(OutputElement::Glass),
        );
    }
    if let Some(view) = preview {
        out.extend(preview_elements(
            renderer,
            items,
            view,
            output_scale,
            overlay,
        ));
    }
    out.extend(elements_at(
        renderer,
        items,
        output_loc,
        output_scale,
        output,
        Point::default(),
        overlay.fullscreen,
        overlay.wallpaper.as_ref().map(|wallpaper| Backdrop {
            wallpaper,
            layers: &overlay.blur_layers,
        }),
        overlay
            .glass_ui
            .then_some((overlay.pointer, screen, turned)),
    ));
    if let (Some(wallpaper), true) = (&overlay.wallpaper, output.is_some()) {
        let size = screen.to_f64().to_logical(output_scale).to_i32_round();
        // While a new picture fades in, the one before stays under it.
        let fading = wallpaper
            .fading
            .as_ref()
            .map(|f| (f.image.clone(), f.progress()))
            .filter(|(_, p)| *p < 1.0);
        let mut layers = vec![(&wallpaper.image, fading.as_ref().map(|(_, p)| *p))];
        if let Some((before, _)) = &fading {
            layers.push((before, None));
        }
        for (image, alpha) in layers {
            match MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (0.0, 0.0),
                image,
                alpha,
                None,
                Some(size),
                Kind::Unspecified,
            ) {
                Ok(e) => out.push(OutputElement::Notice(e)),
                Err(e) => tracing::warn!("cannot draw the wallpaper: {e:?}"),
            }
        }
    }
    // A page a program turns behind a wave lies over everything on the screen.
    if let (Some(output), true) = (output, overlay.glass_ui)
        && let Some(sweep) = crate::glass::sweep_on(renderer, output, output_scale, screen)
    {
        out.insert(0, OutputElement::Sweep(sweep));
    }
    let screen_key = output.map_or(0, |o| {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        o.name().hash(&mut h);
        h.finish()
    });
    // Each panel's glint lies right over its glass, so that it moves without the glass or what is
    // behind it changing.
    let mut whole = Vec::with_capacity(out.len() + 4);
    let mut glints =
        crate::glass::Glints::new(screen_key, overlay.glint_clock, overlay.for_program);
    for mut e in out {
        if let OutputElement::Liquid(glass) = &mut e {
            glass.settle(screen_key);
            let glint = glints.of(glass, overlay.users_pointer);
            whole.extend(glint.map(OutputElement::Liquid));
        }
        whole.push(e);
    }
    glints.done();
    whole
}

/// An agent's screen drawn into the user's at the preview's place and size, cut to it, framed,
/// and over a dimmed screen while taken over.
fn preview_elements<R>(
    renderer: &mut R,
    items: &[RenderItem],
    view: &PreviewView,
    output_scale: f64,
    overlay: &Overlay,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let scale = Scale::from(output_scale);
    let [x, y, w, h] = view.rect;
    let corner = Point::<f64, Logical>::from((x, y)).to_physical_precise_round(scale);
    let size = Size::<f64, Logical>::from((w, h)).to_physical_precise_round(scale);
    let frame = Rectangle::new(corner, size);
    // Drawn as if the agent's screen began at the preview's corner, then shrunk around it.
    let loc = view.agent_loc - Point::from((x as i32, y as i32));
    let shrink = view.scale;
    let mut out: Vec<OutputElement<R>> = elements_at(
        renderer,
        items,
        loc,
        output_scale,
        Some(&view.agent_output),
        corner,
        false,
        None,
        None,
    )
    .into_iter()
    .filter_map(|e| cropped(e, corner, shrink, scale, frame))
    .collect();
    let [background, border, dim] = preview_ids().clone();
    let fill = |id, rect, color| {
        OutputElement::Fill(SolidColorRenderElement::new(
            id,
            rect,
            0,
            color,
            Kind::Unspecified,
        ))
    };
    out.push(fill(background, frame, overlay.background));
    let b = (2.0 * output_scale).round() as i32;
    let framed = Rectangle::new(
        corner - Point::from((b, b)),
        size + Size::from((2 * b, 2 * b)),
    );
    out.push(fill(border, framed, overlay.agent));
    if view.taken_over {
        let screen = Size::<f64, Logical>::from((view.screen[0], view.screen[1]))
            .to_physical_precise_round(scale);
        out.push(fill(
            dim,
            Rectangle::new(Point::default(), screen),
            [0.0, 0.0, 0.0, 0.8],
        ));
    }
    out
}

/// An element of [`elements_at`] shrunk around `corner` and cut to `frame`; None when nothing of
/// it is left.
fn cropped<R>(
    e: OutputElement<R>,
    corner: Point<i32, Physical>,
    shrink: f64,
    scale: Scale<f64>,
    frame: Rectangle<i32, Physical>,
) -> Option<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    match e {
        OutputElement::Window(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewWindow),
        OutputElement::Snapshot(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewSnapshot),
        OutputElement::Surface(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::Cropped),
        OutputElement::Fill(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewFill),
        OutputElement::Cropped(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewCropped),
        OutputElement::Rounded(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewRounded),
        OutputElement::Shader(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewShader),
        OutputElement::Blur(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewBlur),
        OutputElement::RoundedSnapshot(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewRoundedSnapshot),
        _ => None,
    }
}

/// Cuts the elements each item added to `list`: `cuts` has, item by item, where its elements
/// begin and what they are cut to.
fn cut_items<R>(
    list: Vec<OutputElement<R>>,
    cuts: impl Iterator<Item = (usize, Option<Rectangle<i32, Physical>>)>,
    scale: Scale<f64>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let mut cuts = cuts.peekable();
    let mut cut = None;
    list.into_iter()
        .enumerate()
        .filter_map(|(i, e)| {
            while let Some((_, next)) = cuts.next_if(|(start, _)| *start <= i) {
                cut = next;
            }
            match cut {
                Some(frame) => cropped(e, Point::default(), 1.0, scale, frame),
                None => Some(e),
            }
        })
        .collect()
}

/// The windows and layer surfaces of `output` (all windows when None) drawn with the output's
/// top-left corner at `output_loc`; layer surfaces are moved by `layer_offset`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn elements_at<R>(
    renderer: &mut R,
    items: &[RenderItem],
    output_loc: Point<i32, Logical>,
    output_scale: f64,
    output: Option<&Output>,
    layer_offset: Point<i32, Physical>,
    covered: bool,
    backdrop: Option<Backdrop<'_>>,
    glass: SurfaceGlass,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    use smithay::wayland::shell::wlr_layer::Layer;
    let output_name = output.map(Output::name);
    let output_name = output_name.as_deref();
    let scale = Scale::from(output_scale);
    let mut popups = Vec::new();
    let mut windows = Vec::new();
    let mut shadows = Vec::new();
    let on_output = |[x, y, w, h]: [f64; 4]| {
        let at = Point::<f64, Logical>::from((x - output_loc.x as f64, y - output_loc.y as f64));
        Rectangle::<i32, Physical>::new(
            at.to_physical_precise_round(scale),
            Size::<f64, Logical>::from((w, h)).to_physical_precise_round(scale),
        )
    };
    let mut cuts = Vec::new();
    for item in items.iter().rev() {
        if let (Some(only), Some(name)) = (&item.output, output_name)
            && only != name
        {
            continue;
        }
        cuts.push((
            [popups.len(), windows.len(), shadows.len()],
            item.cut.map(on_output),
        ));
        let [x, y, w, h] = item.rect;
        let at: Point<f64, Logical> = (x - output_loc.x as f64, y - output_loc.y as f64).into();
        let origin = at.to_physical_precise_round(scale);
        let window = match &item.source {
            Source::Window(window) => window,
            Source::Fill([r, g, b, a]) => {
                let size = Size::<f64, Logical>::from((w, h)).to_physical_precise_round(scale);
                let alpha = item.alpha;
                windows.push(OutputElement::Fill(SolidColorRenderElement::new(
                    fill_id(),
                    Rectangle::new(origin, size),
                    0,
                    [r * alpha, g * alpha, b * alpha, a * alpha],
                    Kind::Unspecified,
                )));
                continue;
            }
            Source::Snapshot(snap) => {
                let resize = Scale {
                    x: w / snap.size.w.max(1) as f64,
                    y: h / snap.size.h.max(1) as f64,
                };
                let shaped = (item.deco.is_some() || item.effect.is_some())
                    .then(|| Shaders::get(renderer.gles()))
                    .flatten();
                if let Some(shaders) = shaped {
                    let look = Look {
                        clip: Rectangle::new(at, (w, h).into()),
                        radius: item.deco.map_or(0.0, |d| d.radius),
                        dim: 0.0,
                        scale: output_scale,
                        effect: effect_of(renderer, item),
                    };
                    windows.extend(
                        snap.parts(origin.to_f64(), scale, item.alpha)
                            .into_iter()
                            .map(|p| {
                                OutputElement::RoundedSnapshot(Rounded::snapshot(
                                    &shaders, p, origin, resize, &look,
                                ))
                            }),
                    );
                    continue;
                }
                windows.extend(
                    snap.elements(origin.to_f64(), scale, item.alpha)
                        .into_iter()
                        .map(|e| {
                            OutputElement::Snapshot(RescaleRenderElement::from_element(
                                e, origin, resize,
                            ))
                        }),
                );
                continue;
            }
        };
        let Some(toplevel) = window.toplevel() else {
            continue;
        };
        let geo = window.geometry();
        let resize = Scale {
            x: if geo.size.w > 0 {
                w / geo.size.w as f64
            } else {
                1.0
            },
            y: if geo.size.h > 0 {
                h / geo.size.h as f64
            } else {
                1.0
            },
        };
        let location = origin - geo.loc.to_physical_precise_round(scale);
        let surface = toplevel.wl_surface();
        for (popup, offset) in PopupManager::popups_for_surface(surface) {
            let offset = (geo.loc + offset - popup.geometry().loc).to_physical_precise_round(scale);
            popups.extend(
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                    renderer,
                    popup.wl_surface(),
                    location + offset,
                    scale,
                    item.alpha,
                    Kind::Unspecified,
                )
                .into_iter()
                .map(|e| {
                    OutputElement::Window(RescaleRenderElement::from_element(e, origin, resize))
                }),
            );
        }
        let clip = item.clip.map(on_output);
        let deco = item
            .deco
            .or_else(|| item.effect.as_ref().map(|_| crate::effects::Deco::plain()))
            .and_then(|d| Some((d, Shaders::get(renderer.gles())?)));
        let opacity = deco.as_ref().map_or(1.0, |(d, _)| d.opacity);
        let surfaces = render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
            renderer,
            surface,
            location,
            scale,
            item.alpha * opacity,
            Kind::Unspecified,
        );
        let Some((deco, shaders)) = deco else {
            windows.extend(surfaces.into_iter().filter_map(|e| {
                let e = RescaleRenderElement::from_element(e, origin, resize);
                match clip {
                    Some(clip) => {
                        CropRenderElement::from_element(e, scale, clip).map(OutputElement::Cropped)
                    }
                    None => Some(OutputElement::Window(e)),
                }
            }));
            continue;
        };
        // The window's place: where the layout put it, or its own size when it keeps that.
        let [px, py, pw, ph] = item.clip.unwrap_or(item.rect);
        let place = Rectangle::<f64, Logical>::new(
            (px - output_loc.x as f64, py - output_loc.y as f64).into(),
            (pw, ph).into(),
        );
        let cache = Cache::of(renderer.gles());
        let mut cache = cache.borrow_mut();
        let common = [
            place.loc.x,
            place.loc.y,
            pw,
            ph,
            deco.radius,
            output_scale,
            f64::from(item.alpha),
        ];
        if let Some((width, paint)) = deco.border {
            let [f, t] = [paint.from, paint.to];
            let params = [
                &common[..],
                &[width, paint.angle],
                &[f.r, f.g, f.b, f.a, t.r, t.g, t.b, t.a].map(f64::from),
            ]
            .concat();
            windows.push(OutputElement::Shader(cache.get(
                (deco.key, 0),
                &params,
                || {
                    ShaderElement::border(
                        &shaders,
                        place,
                        width,
                        deco.radius,
                        &paint,
                        output_scale,
                        item.alpha,
                    )
                },
            )));
        }
        let look = Look {
            clip: place,
            radius: deco.radius,
            dim: deco.dim,
            scale: output_scale,
            effect: effect_of(renderer, item),
        };
        windows.extend(
            surfaces
                .into_iter()
                .map(|e| OutputElement::Rounded(Rounded::new(&shaders, e, origin, resize, &look))),
        );
        // A see-through window shows the wallpaper behind it blurred.
        if deco.opacity < 1.0
            && let Some(e) = backdrop.and_then(|b| {
                blur_behind(
                    renderer,
                    &shaders,
                    b,
                    place,
                    deco.radius,
                    item.alpha,
                    output_scale,
                )
            })
        {
            windows.push(e);
        }
        if let Some(shadow) = deco.shadow {
            let c = shadow.color;
            let params = [
                &common[..],
                &[
                    shadow.softness,
                    shadow.spread,
                    shadow.offset.0,
                    shadow.offset.1,
                ],
                &[c.r, c.g, c.b, c.a].map(f64::from),
            ]
            .concat();
            let under = if deco.floating {
                &mut windows
            } else {
                &mut shadows
            };
            under.push(OutputElement::Shader(cache.get(
                (deco.key, 1),
                &params,
                || {
                    ShaderElement::shadow(
                        &shaders,
                        place,
                        deco.radius,
                        &shadow,
                        output_scale,
                        item.alpha,
                    )
                },
            )));
        }
    }
    if cuts.iter().any(|(_, cut)| cut.is_some()) {
        let of = |list: usize| cuts.iter().map(move |(starts, cut)| (starts[list], *cut));
        popups = cut_items(popups, of(0), scale);
        windows = cut_items(windows, of(1), scale);
        shadows = cut_items(shadows, of(2), scale);
    }
    if let Some(output) = output {
        popups.extend(layer_elements(
            renderer,
            output,
            if covered {
                &[Layer::Overlay]
            } else {
                &[Layer::Overlay, Layer::Top]
            },
            scale,
            layer_offset,
            backdrop,
            glass,
        ));
    }
    popups.extend(windows);
    popups.extend(shadows);
    if let Some(output) = output {
        popups.extend(layer_elements(
            renderer,
            output,
            if covered {
                &[Layer::Top, Layer::Bottom, Layer::Background]
            } else {
                &[Layer::Bottom, Layer::Background]
            },
            scale,
            layer_offset,
            backdrop,
            glass,
        ));
    }
    popups
}

impl State {
    /// What to draw over `output`: the notice banner on the focused screen, and frames around
    /// the user's windows agents touched lately.
    pub fn overlay(&mut self, output: &Output) -> Overlay {
        let background = self.config.theme.background.premultiplied();
        let agent = self.config.theme.agent.premultiplied();
        let wallpaper = self.wallpaper(output);
        if self.locked() {
            self.island.pause(&output.name());
            return Overlay {
                island: None,
                frames: Vec::new(),
                lock: Some(self.lock_surface(output)),
                fullscreen: false,
                background,
                agent,
                wallpaper: None,
                blur_layers: Vec::new(),
                switcher: None,
                glass: Vec::new(),
                glass_ui: false,
                liquid: Vec::new(),
                controls: Vec::new(),
                pointer: None,
                users_pointer: None,
                glint_clock: None,
                for_program: self.screencopy.untagged,
            };
        }
        let glass_ui = cfg!(feature = "glass") && self.config.glass.enabled;
        let focused =
            self.user_outputs().len() <= 1 || output.name() == self.workspaces.focused_screen();
        let scale = output.current_scale().integer_scale();
        // Agents' screens have no island, and a picture for a program leaves it out (and does
        // not move it on).
        let island = if self.is_agent_output(output)
            || self.screencopy.untagged
            || crate::island::hidden_for_tests(self.backend_kind)
        {
            None
        } else {
            self.island_view(output, scale, focused && output.current_mode().is_some())
        };
        let fullscreen = self.fullscreen_screens.contains(&output.name());
        let switcher = self.switcher_view(output, scale);
        self.step_glass();
        let liquid = self.glass_lenses(&output.name());
        let now = self.anim_now();
        let pointer = self.pointer_on(&output.name());
        let pointer = pointer.filter(|_| !self.island.covering);
        let for_program = self.screencopy.untagged;
        let users_pointer = self.users_pointer_on(&output.name());
        let glint_clock = self.config.animations.enabled.then_some(now);
        let controls = self.controls_views(
            &output.name(),
            now,
            output.current_scale().fractional_scale() as f32,
        );
        let glass = Vec::new();
        self.touched
            .retain(|_, t| t.at.elapsed() < crate::touch::FRAME_FOR);
        let Some(area) = self.space.output_geometry(output) else {
            return Overlay {
                island,
                frames: Vec::new(),
                lock: None,
                fullscreen,
                background,
                agent,
                wallpaper,
                blur_layers: self.config.background.blur_layers.clone(),
                switcher,
                glass,
                glass_ui,
                liquid,
                controls,
                pointer,
                users_pointer,
                glint_clock,
                for_program,
            };
        };
        let mut frames = Vec::new();
        for (id, touched) in self.touched.iter_mut() {
            let Some(rect) = self
                .windows
                .get(id)
                .and_then(|w| self.space.element_geometry(w))
                .filter(|r| r.overlaps(area))
            else {
                continue;
            };
            let (buffer, size) = touched.tag.picture(&mut self.fonts, 400, scale);
            frames.push((rect, (buffer.clone(), size)));
        }
        frames.truncate(MAX_FRAMES);
        Overlay {
            island,
            frames,
            lock: None,
            fullscreen,
            background,
            agent,
            wallpaper,
            blur_layers: self.config.background.blur_layers.clone(),
            switcher,
            glass,
            glass_ui,
            liquid,
            controls,
            pointer,
            users_pointer,
            glint_clock,
            for_program,
        }
    }

    /// Saves screen `output` (the first one by default) as a PNG file.
    /// With `fresh`, only into a file that does not exist yet: agents pick the path, and must not
    /// be able to write over the user's files with it.
    pub fn screenshot(
        &mut self,
        path: &Path,
        output: Option<&str>,
        fresh: bool,
    ) -> anyhow::Result<()> {
        let output = match output {
            Some(name) => self
                .output_named(name)
                .cloned()
                .ok_or_else(|| anyhow!("no screen named {name}"))?,
            None => self
                .user_outputs()
                .into_iter()
                .next()
                .ok_or_else(|| anyhow!("no screen"))?,
        };
        let (width, height, rgba) = self.capture_output(&output)?;
        // Tests take thousands of these: speed counts there, not size.
        let compression = match self.backend {
            Backend::Headless(_) => png::Compression::NoCompression,
            _ => png::Compression::default(),
        };
        write_png(path, width, height, &rgba, fresh, compression)
    }

    /// Screen `output` as it is shown now, as RGBA rows.
    pub fn capture_output(&mut self, output: &Output) -> anyhow::Result<(u32, u32, Vec<u8>)> {
        let output = output.clone();
        let items = self.render_items();
        let banner = self.overlay(&output);
        let preview = self.preview_view(&output);
        let (width, height, rgba) = match &mut self.backend {
            Backend::Headless(data) => match data.drawn(&output) {
                Some(drawn) => drawn,
                None => capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    &mut data.renderer,
                    &output,
                    &self.space,
                    &items,
                    &banner,
                    preview.as_ref(),
                )?,
            },
            Backend::Winit(data) => {
                capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    data.backend.renderer(),
                    &output,
                    &self.space,
                    &items,
                    &banner,
                    preview.as_ref(),
                )?
            }
            Backend::Tty(tty) => {
                let primary = tty.primary;
                let mut renderer = tty
                    .gpus
                    .single_renderer(&primary)
                    .map_err(|e| anyhow!("renderer: {e}"))?;
                capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    &mut renderer,
                    &output,
                    &self.space,
                    &items,
                    &banner,
                    preview.as_ref(),
                )?
            }
            Backend::None => bail!("no output yet"),
        };
        self.refresh_snapshots();
        Ok((width, height, rgba))
    }
}

fn capture<R, T>(
    renderer: &mut R,
    output: &Output,
    space: &smithay::desktop::Space<smithay::desktop::Window>,
    items: &[RenderItem],
    banner: &Overlay,
    preview: Option<&PreviewView>,
) -> anyhow::Result<(u32, u32, Vec<u8>)>
where
    R: Renderer + ImportAll + ImportMem + Offscreen<T> + Bind<T> + ExportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
    R::Error: Send + Sync + 'static,
{
    let mode = output
        .current_mode()
        .ok_or_else(|| anyhow!("output has no mode"))?;
    let size: Size<i32, smithay::utils::Buffer> = (mode.size.w, mode.size.h).into();
    let mut buffer = renderer
        .create_buffer(Fourcc::Abgr8888, size)
        .context("creating the offscreen buffer")?;
    let output_loc = space
        .output_geometry(output)
        .map(|g| g.loc)
        .unwrap_or_default();
    let elements = output_elements(
        renderer,
        items,
        output_loc,
        output.current_scale().fractional_scale(),
        banner,
        mode.size.w,
        Some(output),
        preview,
    );
    let mut framebuffer = renderer.bind(&mut buffer).context("binding the buffer")?;
    // Drawn as on the screen itself, turned as it is, then turned back upright below.
    let turn = output.current_transform();
    // A tracker of its own per screen, kept between pictures: each picture is drawn whole, but
    // glass copies what is behind it again only when that changed since the last picture.
    thread_local! {
        static TRACKERS: std::cell::RefCell<std::collections::HashMap<String, OutputDamageTracker>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    let scale = output.current_scale().fractional_scale();
    let key = format!("{} {:?} {scale} {turn:?}", output.name(), mode.size);
    let mut tracker = TRACKERS
        .with(|t| t.borrow_mut().remove(&key))
        .unwrap_or_else(|| OutputDamageTracker::new(mode.size, scale, turn));
    let drawn = tracker
        .render_output(renderer, &mut framebuffer, 0, &elements, banner.background)
        .map(|_| ())
        .map_err(|e| anyhow!("rendering: {e:?}"));
    TRACKERS.with(|t| {
        let mut t = t.borrow_mut();
        t.retain(|k, _| !k.starts_with(&format!("{} ", output.name())));
        t.insert(key, tracker);
    });
    drawn?;
    let mapping = renderer
        .copy_framebuffer(&framebuffer, Rectangle::from_size(size), Fourcc::Abgr8888)
        .context("reading the buffer")?;
    // No row flip, whatever `mapping.flipped()` says: GL is true there, but its renderer has
    // already drawn an offscreen buffer top row first, as pixman does.
    let bytes = renderer
        .map_texture(&mapping)
        .context("mapping the buffer")?;
    if turn == smithay::utils::Transform::Normal {
        return Ok((size.w as u32, size.h as u32, bytes.to_vec()));
    }
    let upright = turn.transform_size(mode.size);
    let mut out = vec![0u8; bytes.len()];
    for y in 0..upright.h {
        for x in 0..upright.w {
            let centre = Point::<f64, Physical>::from((x as f64 + 0.5, y as f64 + 0.5));
            let p = turn.invert().transform_point_in(centre, &upright.to_f64());
            let from = ((p.y.floor() as i32 * size.w + p.x.floor() as i32) * 4) as usize;
            let to = ((y * upright.w + x) * 4) as usize;
            if let Some(px) = bytes.get(from..from + 4) {
                out[to..to + 4].copy_from_slice(px);
            }
        }
    }
    Ok((upright.w as u32, upright.h as u32, out))
}

pub(crate) fn write_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    fresh: bool,
    compression: png::Compression,
) -> anyhow::Result<()> {
    let file = if fresh {
        std::fs::File::create_new(path)
    } else {
        std::fs::File::create(path)
    }
    .with_context(|| format!("creating {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(compression);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

/// The pointer at `pos` (logical, relative to the screen's top-left corner), as niri draws
/// it: a client's cursor surface, or a named cursor whose image was picked for the screen's
/// integer scale and is drawn at its buffer scale, so it has the theme size at any scale.
pub fn cursor_elements<R>(
    renderer: &mut R,
    cursor: crate::cursor::RenderCursor,
    pos: Point<f64, Logical>,
    scale: Scale<f64>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    use crate::cursor::RenderCursor;
    match cursor {
        RenderCursor::Hidden => Vec::new(),
        RenderCursor::Surface { hotspot, surface } => {
            let at = (pos - hotspot.to_f64()).to_physical_precise_round(scale);
            render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                &surface,
                at,
                scale,
                1.0,
                Kind::Cursor,
            )
            .into_iter()
            .map(OutputElement::Surface)
            .collect()
        }
        RenderCursor::Named {
            scale: image_scale,
            buffer,
            hotspot,
            ..
        } => {
            let hotspot = hotspot.to_logical(image_scale);
            let at: Point<f64, smithay::utils::Physical> =
                (pos - hotspot.to_f64()).to_physical_precise_round(scale);
            match MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                at,
                &buffer,
                None,
                None,
                None,
                Kind::Cursor,
            ) {
                Ok(e) => vec![OutputElement::Notice(e)],
                Err(e) => {
                    tracing::warn!("cannot draw the cursor: {e:?}");
                    Vec::new()
                }
            }
        }
    }
}

/// The layer surfaces of `output` on `layers`, and their popups, front to back.
/// The compiled shader effect an item opens or closes through, and how far it is.
fn effect_of<R: AsGles>(
    renderer: &mut R,
    item: &RenderItem,
) -> Option<(smithay::backend::renderer::gles::GlesTexProgram, f32)> {
    let (shader, progress) = item.effect.as_ref()?;
    Some((Shaders::effect(renderer.gles(), shader)?, *progress))
}

/// The blurred wallpaper behind a see-through window or panel at `place` (logical, on the
/// output), cut to its rounded shape.
fn blur_behind<R>(
    renderer: &mut R,
    shaders: &Shaders,
    backdrop: Backdrop<'_>,
    place: Rectangle<f64, Logical>,
    radius: f64,
    alpha: f32,
    output_scale: f64,
) -> Option<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let blurred = backdrop.wallpaper.blurred.as_ref()?;
    let k = crate::wallpaper::Shown::BLUR_SHRINK;
    let src = Rectangle::<f64, Logical>::new(
        (
            place.loc.x * output_scale / k,
            place.loc.y * output_scale / k,
        )
            .into(),
        (
            place.size.w * output_scale / k,
            place.size.h * output_scale / k,
        )
            .into(),
    );
    let at: Point<i32, Physical> = place.loc.to_physical_precise_round(output_scale);
    let e = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        at.to_f64(),
        blurred,
        Some(alpha),
        Some(src),
        Some(place.size.to_i32_round()),
        Kind::Unspecified,
    )
    .ok()?;
    Some(OutputElement::Blur(Rounded::texture(
        shaders,
        e,
        backdrop.wallpaper.blurred_size,
        src,
        place,
        radius,
        output_scale,
    )))
}

#[allow(clippy::too_many_arguments)]
fn layer_elements<R>(
    renderer: &mut R,
    output: &Output,
    layers: &[smithay::wayland::shell::wlr_layer::Layer],
    scale: Scale<f64>,
    offset: Point<i32, Physical>,
    backdrop: Option<Backdrop<'_>>,
    glass: SurfaceGlass,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let map = smithay::desktop::layer_map_for_output(output);
    let output_scale = scale.x;
    let mut out = Vec::new();
    for layer in layers {
        for surface in map.layers_on(*layer).rev() {
            let Some(geo) = map.layer_geometry(surface) else {
                continue;
            };
            let at = geo.loc.to_physical_precise_round(scale) + offset;
            let wl = surface.wl_surface();
            // Glass the program asked for (agentwm-glass-v1): what lies over its content comes
            // first, what lies under it after.
            let (over, under, surface_controls) = match glass {
                Some((pointer, screen, turned)) => {
                    let corner = geo.loc.to_f64() + offset.to_f64().to_logical(output_scale);
                    crate::glass::surface_elements(
                        renderer,
                        wl,
                        [corner.x as f32, corner.y as f32],
                        pointer,
                        output_scale,
                        screen,
                        turned,
                    )
                }
                None => (Vec::new(), Vec::new(), Vec::new()),
            };
            // A program's subsurfaces above its surface lie in front of the glass it lays over its
            // content (the shell draws there what a lens carries on its frost); the rest of its
            // tree lies under that glass.
            let tree = render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                wl,
                at,
                scale,
                1.0,
                Kind::Unspecified,
            );
            let own = smithay::backend::renderer::element::Id::from_wayland_resource(wl);
            let split = tree
                .iter()
                .position(|e| smithay::backend::renderer::element::Element::id(e) == &own)
                .unwrap_or(0);
            let mut tree = tree.into_iter();
            out.extend(tree.by_ref().take(split).map(OutputElement::Surface));
            out.extend(over.into_iter().map(OutputElement::Liquid));
            out.extend(surface_controls.into_iter().map(OutputElement::Control));
            for (popup, offset) in PopupManager::popups_for_surface(wl) {
                let offset = (offset - popup.geometry().loc).to_physical_precise_round(scale);
                out.extend(
                    render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                        renderer,
                        popup.wl_surface(),
                        at + offset,
                        scale,
                        1.0,
                        Kind::Unspecified,
                    )
                    .into_iter()
                    .map(OutputElement::Surface),
                );
            }
            out.extend(tree.map(OutputElement::Surface));
            out.extend(under.into_iter().map(OutputElement::Liquid));
            let blurred = backdrop
                .filter(|b| b.layers.iter().any(|n| *n == surface.namespace()))
                .and_then(|b| {
                    let shaders = Shaders::get(renderer.gles())?;
                    let place = Rectangle::<f64, Logical>::new(
                        geo.loc.to_f64() + offset.to_f64().to_logical(output_scale),
                        geo.size.to_f64(),
                    );
                    blur_behind(renderer, &shaders, b, place, 0.0, 1.0, output_scale)
                });
            out.extend(blurred);
        }
    }
    out
}

/// The frames around windows agents work in, and their tags, for an output at `output_loc`.
fn frame_elements<R>(
    renderer: &mut R,
    overlay: &Overlay,
    output_loc: Point<i32, Logical>,
    scale: f64,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let mut out = Vec::new();
    let b = (3.0 * scale).round() as i32;
    for ((rect, (tag, _)), ids) in overlay.frames.iter().zip(frame_ids()) {
        let r = Rectangle::new(rect.loc - output_loc, rect.size).to_physical_precise_round(scale);
        let (x, y, w, h) = (r.loc.x, r.loc.y, r.size.w, r.size.h);
        if let Ok(e) = MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            Point::<f64, Physical>::from((x as f64, y as f64)),
            tag,
            None,
            None,
            None,
            Kind::Unspecified,
        ) {
            out.push(OutputElement::Notice(e));
        }
        let sides = [
            Rectangle::new((x - b, y - b).into(), (w + 2 * b, b).into()),
            Rectangle::new((x - b, y + h).into(), (w + 2 * b, b).into()),
            Rectangle::new((x - b, y).into(), (b, h).into()),
            Rectangle::new((x + w, y).into(), (b, h).into()),
        ];
        for (side, id) in sides.into_iter().zip(ids) {
            out.push(OutputElement::Fill(SolidColorRenderElement::new(
                id.clone(),
                side,
                0,
                overlay.agent,
                Kind::Unspecified,
            )));
        }
    }
    out
}

/// A locked screen: its lock surface over black, or only black until the locker draws.
fn lock_elements<R>(
    renderer: &mut R,
    surface: Option<&smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
    scale: f64,
    output: Option<&Output>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    static BLACK: std::sync::OnceLock<Id> = std::sync::OnceLock::new();
    let mut out: Vec<OutputElement<R>> = surface
        .map(|s| {
            render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                s,
                (0, 0),
                Scale::from(scale),
                1.0,
                Kind::Unspecified,
            )
            .into_iter()
            .map(OutputElement::Surface)
            .collect()
        })
        .unwrap_or_default();
    let size = oriented(output).map_or((16384, 16384).into(), |(s, _)| s);
    out.push(OutputElement::Fill(SolidColorRenderElement::new(
        BLACK.get_or_init(Id::new).clone(),
        Rectangle::new((0, 0).into(), size),
        0,
        [0.0, 0.0, 0.0, 1.0],
        Kind::Unspecified,
    )));
    out
}

/// The Dynamic Island, front to back: its pictures (content, highlight, the "!" and the share
/// dot), then its glass when `turned` says glass is on, else its plain panels.
fn island_elements<R>(
    renderer: &mut R,
    view: &crate::island::IslandView,
    output_scale: f64,
    screen: Size<i32, Physical>,
    turned: Option<bool>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let px = |v: f32| (v as f64 * output_scale).round();
    let mut out = Vec::new();
    let pictures = view.pictures.iter().map(|(b, r, a, c)| (b, *r, *a, *c));
    let plain = view.plain.iter().map(|(b, r)| (b, *r, 1.0, None));
    for (buffer, rect, alpha, clip) in pictures.chain(plain) {
        if alpha <= 0.001 {
            continue;
        }
        // The part of the picture inside its clip, and that part of the picture itself.
        let (shown, src) = match clip {
            Some([cx, cy, cw, ch]) => {
                let x0 = rect[0].max(cx).round();
                let y0 = rect[1].max(cy).round();
                let x1 = (rect[0] + rect[2]).min(cx + cw).round();
                let y1 = (rect[1] + rect[3]).min(cy + ch).round();
                if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
                    continue;
                }
                let src = Rectangle::<f64, Logical>::new(
                    Point::from(((x0 - rect[0]) as f64, (y0 - rect[1]) as f64)),
                    Size::from(((x1 - x0) as f64, (y1 - y0) as f64)),
                );
                ([x0, y0, x1 - x0, y1 - y0], Some(src))
            }
            None => (rect, None),
        };
        let size = Size::<i32, Logical>::from((
            shown[2].round().max(1.0) as i32,
            shown[3].round().max(1.0) as i32,
        ));
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            Point::<f64, Physical>::from((px(shown[0]), px(shown[1]))),
            buffer,
            (alpha < 0.999).then_some(alpha),
            src,
            Some(size),
            Kind::Unspecified,
        ) {
            Ok(e) => out.push(OutputElement::Notice(e)),
            Err(e) => tracing::warn!("cannot draw the island: {e:?}"),
        }
    }
    if let Some(turned) = turned {
        for (lens, slot) in &view.glass {
            let (made, _) = crate::glass::own_elements(
                renderer,
                lens,
                1.0,
                *slot,
                output_scale,
                screen,
                turned,
            );
            out.extend(made.into_iter().map(OutputElement::Liquid));
        }
    }
    out
}

/// The recent windows switcher, front to back, drawn by the compositor's own interface: the
/// label on its panel and that panel's frosted glass, the selection's glass, the app icons,
/// the panel's shadow and its frosted liquid glass (which also reads the page's tone). Without
/// glass the panels are solid in the glass's average colour and the selection is a flat square.
fn switcher_elements<R>(
    renderer: &mut R,
    view: &crate::switcher::SwitcherView,
    output_scale: f64,
    glass: Option<(Size<i32, Physical>, bool)>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let frame = &view.frame;
    let px = |v: f32| (v as f64 * output_scale).round() as i32;
    let glass = glass.filter(|_| view.glass);
    let mut out = Vec::new();
    let texture = |renderer: &mut R,
                   out: &mut Vec<OutputElement<R>>,
                   buffer: &MemoryRenderBuffer,
                   rect: [f32; 4],
                   alpha: f32| {
        let size = Size::<i32, Logical>::from((
            rect[2].round().max(1.0) as i32,
            rect[3].round().max(1.0) as i32,
        ));
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            Point::<f64, Physical>::from((px(rect[0]) as f64, px(rect[1]) as f64)),
            buffer,
            (alpha < 0.999).then_some(alpha),
            None,
            Some(size),
            Kind::Unspecified,
        ) {
            Ok(e) => out.push(OutputElement::Notice(e)),
            Err(e) => tracing::warn!("cannot draw the switcher: {e:?}"),
        }
    };
    if glass.is_some() && frame.fresh {
        for slot in crate::glass::OWN_UI..crate::glass::OWN_UI + 3 {
            crate::glass::forget_reads(renderer, slot);
        }
    }
    let resting = (frame.icon / frame.scale.max(0.01) as f64 * output_scale).round() as i32;
    if let Some((buffer, rect)) = &view.label {
        texture(renderer, &mut out, buffer, *rect, frame.alpha);
    }
    if let Some((buffer, rect)) = &view.label_panel {
        texture(renderer, &mut out, buffer, *rect, frame.alpha);
    }
    if let (Some((screen, turned)), Some(lens)) = (glass, &view.label_frost) {
        let (made, _) = crate::glass::own_elements(
            renderer,
            lens,
            frame.alpha,
            crate::glass::OWN_UI + 2,
            output_scale,
            screen,
            turned,
        );
        out.extend(made.into_iter().map(OutputElement::Liquid));
    }
    let mut light = None;
    let mut lensed = false;
    if let (Some((screen, turned)), Some(lens)) = (glass, &view.selector) {
        let (made, _) = crate::glass::own_elements(
            renderer,
            lens,
            frame.alpha,
            crate::glass::OWN_UI + 1,
            output_scale,
            screen,
            turned,
        );
        lensed = !made.is_empty();
        out.extend(made.into_iter().map(OutputElement::Liquid));
    }
    for (rect, image) in &frame.icons {
        let r = [rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32];
        match image {
            Some(image) => texture(renderer, &mut out, image, r, frame.alpha),
            None => texture(
                renderer,
                &mut out,
                &rounded(resting, Square::Placeholder),
                r,
                frame.alpha,
            ),
        }
    }
    if !lensed && let Some((rect, _, alpha)) = frame.highlight {
        let size = (rect[3] / frame.scale.max(0.01) * output_scale as f32).round() as i32;
        let kind = Square::Highlight {
            dark: frame.dark > 0.5,
        };
        texture(renderer, &mut out, &rounded(size, kind), rect, alpha);
    }
    let (buffer, rect) = &view.panel;
    texture(renderer, &mut out, buffer, *rect, frame.alpha);
    if let Some((screen, turned)) = glass {
        let (made, seen) = crate::glass::own_elements(
            renderer,
            &view.frost,
            frame.alpha,
            crate::glass::OWN_UI,
            output_scale,
            screen,
            turned,
        );
        light = light.or(seen);
        out.extend(made.into_iter().map(OutputElement::Liquid));
    }
    if let Some(l) = light {
        view.light
            .store(l.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    out
}

/// What a rounded square of the switcher is: the resting selection behind an icon (white on
/// light glass, dark grey on dark, as the kit's Tabs), or the stand-in for an icon not found
/// (yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Square {
    Highlight { dark: bool },
    Placeholder,
}

/// A rounded square `size` pixels across, drawn once per size.
fn rounded(size: i32, kind: Square) -> MemoryRenderBuffer {
    thread_local! {
        static MADE: std::cell::RefCell<std::collections::HashMap<(i32, Square), MemoryRenderBuffer>> =
            Default::default();
    }
    MADE.with_borrow_mut(|made| {
        made.entry((size, kind))
            .or_insert_with(|| {
                let n = size.max(1);
                let r = n as f32 * 0.24;
                // Premultiplied BGRA... as Argb8888 is laid out in memory.
                let colour: [f32; 4] = match kind {
                    Square::Highlight { dark: false } => [1.0, 1.0, 1.0, 1.0],
                    Square::Highlight { dark: true } => [0.251, 0.251, 0.251, 1.0],
                    Square::Placeholder => [0.55, 0.56, 0.6, 0.9],
                };
                let mut pixels = vec![0u8; (n * n * 4) as usize];
                for y in 0..n {
                    for x in 0..n {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let cx = px.clamp(r, n as f32 - r);
                        let cy = py.clamp(r, n as f32 - r);
                        let cover = (r + 0.5 - (px - cx).hypot(py - cy)).clamp(0.0, 1.0);
                        let a = colour[3] * cover;
                        let i = ((y * n + x) * 4) as usize;
                        pixels[i] = (colour[2] * a * 255.0).round() as u8;
                        pixels[i + 1] = (colour[1] * a * 255.0).round() as u8;
                        pixels[i + 2] = (colour[0] * a * 255.0).round() as u8;
                        pixels[i + 3] = (a * 255.0).round() as u8;
                    }
                }
                MemoryRenderBuffer::from_slice(
                    &pixels,
                    Fourcc::Argb8888,
                    (n, n),
                    1,
                    smithay::utils::Transform::Normal,
                    None,
                )
            })
            .clone()
    })
}
