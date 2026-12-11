//! The last picture of a window, kept so it can be animated after the client has hidden or
//! closed it. It holds the textures the renderer already imported for the window's surfaces,
//! so taking one copies nothing.

use std::any::Any;

use smithay::{
    backend::renderer::{
        ContextId, Renderer, Texture,
        element::{Id, Kind, texture::TextureRenderElement},
        utils::RendererSurfaceStateUserData,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Physical, Point, Rectangle, Scale, Size, Transform},
    wayland::compositor::{TraversalAction, with_surface_tree_downward},
};

struct Part<T> {
    id: Id,
    texture: T,
    /// Where the surface sits relative to the window geometry's top-left corner.
    offset: Point<f64, Logical>,
    src: Rectangle<f64, Logical>,
    size: Size<i32, Logical>,
    buffer_scale: i32,
    transform: Transform,
}

pub struct Snapshot {
    /// `Vec<Part<T>>` for the renderer's texture type.
    parts: Box<dyn Any>,
    /// `ContextId<T>` of the renderer that owns the textures.
    context: Box<dyn Any>,
    /// Size of the window geometry when taken.
    pub size: Size<i32, Logical>,
}

/// Takes a snapshot of the surface tree under `root`, whose window geometry is `geometry`.
/// Returns None when nothing of it has been drawn by this renderer yet.
pub fn take<R>(
    renderer: &R,
    root: &WlSurface,
    geometry: Rectangle<i32, Logical>,
) -> Option<Snapshot>
where
    R: Renderer,
    R::TextureId: Clone + 'static,
{
    let context = renderer.context_id();
    let mut parts: Vec<Part<R::TextureId>> = Vec::new();
    let origin = geometry.loc.to_f64();
    with_surface_tree_downward(
        root,
        Point::<f64, Logical>::default(),
        |_, states, location| {
            let data = states.data_map.get::<RendererSurfaceStateUserData>();
            match data.and_then(|d| d.lock().unwrap().view()) {
                Some(view) => TraversalAction::DoChildren(*location + view.offset.to_f64()),
                None => TraversalAction::SkipChildren,
            }
        },
        |_, states, location| {
            let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                return;
            };
            let data = data.lock().unwrap();
            let (Some(view), Some(texture)) = (data.view(), data.texture(context.clone())) else {
                return;
            };
            parts.push(Part {
                id: Id::new(),
                texture: texture.clone(),
                offset: *location + view.offset.to_f64() - origin,
                src: view.src,
                size: view.dst,
                buffer_scale: data.buffer_scale(),
                transform: data.buffer_transform(),
            });
        },
        |_, _, _| true,
    );
    (!parts.is_empty()).then(|| Snapshot {
        parts: Box::new(parts),
        context: Box::new(context),
        size: geometry.size,
    })
}

/// One drawn surface of a snapshot, with what is needed to cut it to the window.
pub struct PartElement<T: Texture> {
    pub element: TextureRenderElement<T>,
    /// The buffer's size and the part of it shown, logical.
    pub buffer_size: Size<i32, Logical>,
    pub src: Rectangle<f64, Logical>,
    pub transform: Transform,
}

impl Snapshot {
    /// Render elements drawing the snapshot with its geometry's top-left corner at `at`
    /// (physical), front to back. Empty if it was taken with a different kind of renderer.
    pub fn elements<T>(
        &self,
        at: Point<f64, Physical>,
        scale: Scale<f64>,
        alpha: f32,
    ) -> Vec<TextureRenderElement<T>>
    where
        T: Texture + Clone + 'static,
    {
        self.parts(at, scale, alpha)
            .into_iter()
            .map(|p| p.element)
            .collect()
    }

    /// As [`Snapshot::elements`], with each surface's buffer and view.
    pub fn parts<T>(
        &self,
        at: Point<f64, Physical>,
        scale: Scale<f64>,
        alpha: f32,
    ) -> Vec<PartElement<T>>
    where
        T: Texture + Clone + 'static,
    {
        let (Some(parts), Some(context)) = (
            self.parts.downcast_ref::<Vec<Part<T>>>(),
            self.context.downcast_ref::<ContextId<T>>(),
        ) else {
            return Vec::new();
        };
        parts
            .iter()
            .rev()
            .map(|p| PartElement {
                element: TextureRenderElement::from_static_texture(
                    p.id.clone(),
                    context.clone(),
                    at + p.offset.to_physical(scale),
                    p.texture.clone(),
                    p.buffer_scale,
                    p.transform,
                    Some(alpha),
                    Some(p.src),
                    Some(p.size),
                    None,
                    Kind::Unspecified,
                ),
                buffer_size: p.texture.size().to_logical(p.buffer_scale, p.transform),
                src: p.src,
                transform: p.transform,
            })
            .collect()
    }
}

impl Snapshot {
    /// Replaces the textures of a snapshot taken with texture type `T` by copies of their
    /// handles that no longer share state with the surfaces. The multi-GPU renderer keeps one
    /// texture record per surface; when a hidden program destroys a surface or attaches a
    /// buffer of a new size, that record is emptied and a snapshot sharing it draws nothing.
    pub fn detach<T: 'static>(&mut self, copy: impl Fn(&T) -> Option<T>) {
        if let Some(parts) = self.parts.downcast_mut::<Vec<Part<T>>>() {
            for part in parts {
                if let Some(texture) = copy(&part.texture) {
                    part.texture = texture;
                }
            }
        }
    }
}
