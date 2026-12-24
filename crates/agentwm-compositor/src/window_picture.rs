//! A picture of one window of the user's for an agent that may see only that app: the window's
//! own surfaces and popups, drawn alone, so nothing over or behind it can be in it.

use std::path::Path;

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture,
            damage::OutputDamageTracker, gles::GlesRenderbuffer,
        },
    },
    utils::{Buffer, Logical, Physical, Point, Rectangle, Size, Transform},
};

use crate::{
    anim::{RenderItem, Source},
    backend::Backend,
    effects::AsGles,
    render::{elements_at, write_png},
    state::State,
};

impl State {
    /// Saves window `id` as a PNG file that does not exist yet, at its screen's scale. Without
    /// what the compositor adds: border, rounded corners, glass, transparency.
    pub fn window_picture(
        &mut self,
        path: &Path,
        id: agentwm_layout::WindowId,
    ) -> anyhow::Result<()> {
        let window = self.windows.get(&id).context("no such window")?.clone();
        let scale = self
            .workspaces
            .screen_of(id)
            .and_then(|name| self.output_named(name))
            .context("the window is on no screen")?
            .current_scale()
            .fractional_scale();
        let size = window.geometry().size;
        let item = RenderItem {
            source: Source::Window(window),
            rect: [0.0, 0.0, size.w as f64, size.h as f64],
            alpha: 1.0,
            output: None,
            clip: None,
            cut: None,
            deco: None,
            effect: None,
        };
        let background = self.config.theme.background.premultiplied();
        let (width, height, rgba) = match &mut self.backend {
            Backend::Headless(data) => {
                draw::<_, GlesRenderbuffer>(&mut data.renderer, item, size, scale, background)?
            }
            Backend::Winit(data) => {
                draw::<_, GlesRenderbuffer>(data.backend.renderer(), item, size, scale, background)?
            }
            Backend::Tty(tty) => {
                let primary = tty.primary;
                let mut renderer = tty
                    .gpus
                    .single_renderer(&primary)
                    .map_err(|e| anyhow!("renderer: {e}"))?;
                draw::<_, GlesRenderbuffer>(&mut renderer, item, size, scale, background)?
            }
            Backend::None => bail!("no output yet"),
        };
        let compression = png::Compression::default();
        write_png(path, width, height, &rgba, true, compression)
    }
}

fn draw<R, T>(
    renderer: &mut R,
    item: RenderItem,
    size: Size<i32, Logical>,
    scale: f64,
    background: [f32; 4],
) -> anyhow::Result<(u32, u32, Vec<u8>)>
where
    R: Renderer + ImportAll + ImportMem + Offscreen<T> + Bind<T> + ExportMem + AsGles,
    R::TextureId: Clone + Texture + Send + 'static,
    R::Error: Send + Sync + 'static,
{
    let pixels = |v: i32| ((v as f64 * scale).round() as i32).max(1);
    let (w, h) = (pixels(size.w), pixels(size.h));
    let mut buffer = renderer
        .create_buffer(Fourcc::Abgr8888, Size::<i32, Buffer>::from((w, h)))
        .context("creating the offscreen buffer")?;
    let elements = elements_at(
        renderer,
        &[item],
        Point::default(),
        scale,
        None,
        Point::default(),
        false,
        None,
        None,
    );
    let mut framebuffer = renderer.bind(&mut buffer).context("binding the buffer")?;
    OutputDamageTracker::new(
        Size::<i32, Physical>::from((w, h)),
        scale,
        Transform::Normal,
    )
    .render_output(renderer, &mut framebuffer, 0, &elements, background)
    .map_err(|e| anyhow!("rendering: {e:?}"))?;
    let mapping = renderer
        .copy_framebuffer(
            &framebuffer,
            Rectangle::from_size((w, h).into()),
            Fourcc::Abgr8888,
        )
        .context("reading the buffer")?;
    let bytes = renderer
        .map_texture(&mapping)
        .context("mapping the buffer")?;
    Ok((w as u32, h as u32, bytes.to_vec()))
}
