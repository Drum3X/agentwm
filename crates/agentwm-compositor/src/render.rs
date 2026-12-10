use std::path::Path;

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture, TextureMapping,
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
    backend::{Backend, winit::CLEAR_COLOR},
    preview::PreviewView,
    state::State,
};

/// The frame drawn around an agent's screen; the same colour will mark the user's windows an
/// agent works in.
const AGENT_COLOR: [f32; 4] = [0.95, 0.55, 0.1, 1.0];

/// One id for every plain-colour fill, so the damage tracker sees the same element move.
fn fill_id() -> Id {
    static ID: std::sync::OnceLock<Id> = std::sync::OnceLock::new();
    ID.get_or_init(Id::new).clone()
}

/// A notice banner and its size in physical pixels.
pub type Banner = (MemoryRenderBuffer, (i32, i32));

render_elements! {
    pub OutputElement<R> where R: ImportAll + ImportMem;
    Notice=MemoryRenderBufferRenderElement<R>,
    Window=RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    Snapshot=RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>,
    Surface=WaylandSurfaceRenderElement<R>,
    Fill=SolidColorRenderElement,
    PreviewWindow=CropRenderElement<RescaleRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>>,
    PreviewSnapshot=CropRenderElement<RescaleRenderElement<RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>>>,
    PreviewSurface=CropRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>,
    PreviewFill=CropRenderElement<RescaleRenderElement<SolidColorRenderElement>>,
}

/// An id per plain-colour fill of the preview, which are drawn in the same frame.
fn preview_ids() -> &'static [Id; 3] {
    static IDS: std::sync::OnceLock<[Id; 3]> = std::sync::OnceLock::new();
    IDS.get_or_init(|| [Id::new(), Id::new(), Id::new()])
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
    notice: Option<&Banner>,
    output_width: i32,
    output: Option<&Output>,
    preview: Option<&PreviewView>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let mut out = Vec::new();
    if let Some((buffer, (w, _))) = notice {
        let top = (16.0 * output_scale).round();
        let at = Point::<f64, Physical>::from((((output_width - w) / 2) as f64, top));
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at,
            buffer,
            None,
            None,
            None,
            Kind::Unspecified,
        ) {
            Ok(e) => out.push(OutputElement::Notice(e)),
            Err(e) => tracing::warn!("cannot draw the notice: {e:?}"),
        }
    }
    if let Some(view) = preview {
        out.extend(preview_elements(renderer, items, view, output_scale));
    }
    out.extend(elements_at(
        renderer,
        items,
        output_loc,
        output_scale,
        output,
        Point::default(),
    ));
    out
}

/// An agent's screen drawn into the user's at the preview's place and size, cut to it, framed,
/// and over a dimmed screen while taken over.
fn preview_elements<R>(
    renderer: &mut R,
    items: &[RenderItem],
    view: &PreviewView,
    output_scale: f64,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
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
    )
    .into_iter()
    .filter_map(|e| match e {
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
        .map(OutputElement::PreviewSurface),
        OutputElement::Fill(e) => CropRenderElement::from_element(
            RescaleRenderElement::from_element(e, corner, shrink),
            scale,
            frame,
        )
        .map(OutputElement::PreviewFill),
        _ => None,
    })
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
    out.push(fill(background, frame, CLEAR_COLOR));
    let b = (2.0 * output_scale).round() as i32;
    let framed = Rectangle::new(
        corner - Point::from((b, b)),
        size + Size::from((2 * b, 2 * b)),
    );
    out.push(fill(border, framed, AGENT_COLOR));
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

/// The windows and layer surfaces of `output` (all windows when None) drawn with the output's
/// top-left corner at `output_loc`; layer surfaces are moved by `layer_offset`.
fn elements_at<R>(
    renderer: &mut R,
    items: &[RenderItem],
    output_loc: Point<i32, Logical>,
    output_scale: f64,
    output: Option<&Output>,
    layer_offset: Point<i32, Physical>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    use smithay::wayland::shell::wlr_layer::Layer;
    let output_name = output.map(Output::name);
    let output_name = output_name.as_deref();
    let scale = Scale::from(output_scale);
    let mut popups = Vec::new();
    let mut windows = Vec::new();
    for item in items.iter().rev() {
        if let (Some(only), Some(name)) = (&item.output, output_name)
            && only != name
        {
            continue;
        }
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
        windows.extend(
            render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                surface,
                location,
                scale,
                item.alpha,
                Kind::Unspecified,
            )
            .into_iter()
            .map(|e| OutputElement::Window(RescaleRenderElement::from_element(e, origin, resize))),
        );
    }
    if let Some(output) = output {
        popups.extend(layer_elements(
            renderer,
            output,
            &[Layer::Overlay, Layer::Top],
            scale,
            layer_offset,
        ));
    }
    popups.extend(windows);
    if let Some(output) = output {
        popups.extend(layer_elements(
            renderer,
            output,
            &[Layer::Bottom, Layer::Background],
            scale,
            layer_offset,
        ));
    }
    popups
}

impl State {
    /// The notice banner, shown on the focused screen.
    pub fn banner(&mut self, output: &Output) -> Option<Banner> {
        if self.user_outputs().len() > 1 && output.name() != self.workspaces.focused_screen() {
            return None;
        }
        let width = output.current_mode()?.size.w;
        self.notice_picture(width, output.current_scale().integer_scale())
    }

    /// Saves screen `output` (the first one by default) as a PNG file.
    pub fn screenshot(&mut self, path: &Path, output: Option<&str>) -> anyhow::Result<()> {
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
        let items = self.render_items();
        let banner = self.banner(&output);
        let preview = self.preview_view(&output);
        let (width, height, rgba) = match &mut self.backend {
            Backend::Headless(data) => {
                capture::<_, smithay::reexports::pixman::Image<'static, 'static>>(
                    &mut data.renderer,
                    &output,
                    &self.space,
                    &items,
                    banner.as_ref(),
                    preview.as_ref(),
                )?
            }
            Backend::Winit(data) => {
                capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    data.backend.renderer(),
                    &output,
                    &self.space,
                    &items,
                    banner.as_ref(),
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
                    banner.as_ref(),
                    preview.as_ref(),
                )?
            }
            Backend::None => bail!("no output yet"),
        };
        self.refresh_snapshots();
        write_png(path, width, height, &rgba)
    }
}

fn capture<R, T>(
    renderer: &mut R,
    output: &Output,
    space: &smithay::desktop::Space<smithay::desktop::Window>,
    items: &[RenderItem],
    banner: Option<&Banner>,
    preview: Option<&PreviewView>,
) -> anyhow::Result<(u32, u32, Vec<u8>)>
where
    R: Renderer + ImportAll + ImportMem + Offscreen<T> + Bind<T> + ExportMem,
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
    let mut tracker = OutputDamageTracker::new(
        mode.size,
        output.current_scale().fractional_scale(),
        smithay::utils::Transform::Normal,
    );
    tracker
        .render_output(renderer, &mut framebuffer, 0, &elements, CLEAR_COLOR)
        .map_err(|e| anyhow!("rendering: {e:?}"))?;
    let mapping = renderer
        .copy_framebuffer(&framebuffer, Rectangle::from_size(size), Fourcc::Abgr8888)
        .context("reading the buffer")?;
    let flipped =
        mapping.flipped() ^ (output.current_transform() == smithay::utils::Transform::Flipped180);
    let bytes = renderer
        .map_texture(&mapping)
        .context("mapping the buffer")?;
    let (w, h) = (size.w as usize, size.h as usize);
    let mut rgba = bytes.to_vec();
    if flipped {
        let row = w * 4;
        rgba = (0..h)
            .rev()
            .flat_map(|y| bytes[y * row..(y + 1) * row].iter().copied())
            .collect();
    }
    Ok((w as u32, h as u32, rgba))
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> anyhow::Result<()> {
    let file =
        std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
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
    R: Renderer + ImportAll + ImportMem,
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
fn layer_elements<R>(
    renderer: &mut R,
    output: &Output,
    layers: &[smithay::wayland::shell::wlr_layer::Layer],
    scale: Scale<f64>,
    offset: Point<i32, Physical>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let map = smithay::desktop::layer_map_for_output(output);
    let mut out = Vec::new();
    for layer in layers {
        for surface in map.layers_on(*layer).rev() {
            let Some(geo) = map.layer_geometry(surface) else {
                continue;
            };
            let at = geo.loc.to_physical_precise_round(scale) + offset;
            let wl = surface.wl_surface();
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
            out.extend(
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                    renderer,
                    wl,
                    at,
                    scale,
                    1.0,
                    Kind::Unspecified,
                )
                .into_iter()
                .map(OutputElement::Surface),
            );
        }
    }
    out
}
