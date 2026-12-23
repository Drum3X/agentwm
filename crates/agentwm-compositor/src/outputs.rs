//! Screens: where they sit, their scale and rotation from the config, and which screen is
//! next to which. Backends create and remove the [`Output`]s; this keeps the rest in step.

use agentwm_config::OutputTransform;
use agentwm_layout::{Direction, Rect, WindowId};
use smithay::{
    desktop::PopupManager,
    output::{Output, Scale},
    utils::Transform,
    wayland::{
        compositor::{TraversalAction, send_surface_state, with_surface_tree_downward},
        fractional_scale::with_fractional_scale,
    },
};

use crate::{BackendKind, state::State};

fn transform(t: OutputTransform) -> Transform {
    match t {
        OutputTransform::Normal => Transform::Normal,
        OutputTransform::Rotate90 => Transform::_90,
        OutputTransform::Rotate180 => Transform::_180,
        OutputTransform::Rotate270 => Transform::_270,
        OutputTransform::Flipped => Transform::Flipped,
        OutputTransform::Flipped90 => Transform::Flipped90,
        OutputTransform::Flipped180 => Transform::Flipped180,
        OutputTransform::Flipped270 => Transform::Flipped270,
    }
}

fn to_rect(g: smithay::utils::Rectangle<i32, smithay::utils::Logical>) -> Rect {
    Rect::new(
        g.loc.x as f64,
        g.loc.y as f64,
        g.size.w as f64,
        g.size.h as f64,
    )
}

impl State {
    /// A screen's settings: what a screen setting program applied, else the config's.
    pub fn output_settings(&self, name: &str) -> Option<agentwm_config::Output> {
        self.output_overrides
            .get(name)
            .or_else(|| self.config.output(name))
            .cloned()
    }

    /// Starts showing a new screen with its settings from the config.
    pub fn add_output(&mut self, output: &Output) {
        self.space.map_output(output, (0, 0));
        self.configure_output(output);
        self.arrange_outputs();
    }

    pub fn remove_output(&mut self, output: &Output) {
        self.space.unmap_output(output);
        self.island.forget(&output.name());
        self.arrange_outputs();
        // Now, so that a question on it settles again also when it is back at once.
        self.settle_if_moved();
    }

    /// Scale and rotation from the config. The window in a session keeps its own rotation.
    fn configure_output(&self, output: &Output) {
        let config = self.output_settings(&output.name());
        let scale = config.as_ref().and_then(|c| c.scale).unwrap_or(1.0);
        let rotation = (self.backend_kind != BackendKind::Winit)
            .then(|| transform(config.as_ref().map(|c| c.transform).unwrap_or_default()));
        output.change_current_state(None, rotation, Some(Scale::Fractional(scale)), None);
    }

    /// Applies the screen settings of a reloaded config.
    pub fn reconfigure_outputs(&mut self) {
        let outputs = self.user_outputs();
        for output in &outputs {
            self.configure_output(output);
        }
        self.arrange_outputs();
    }

    /// Places screens at the positions from the config, and the others in a row to the
    /// right of them in the order they were connected.
    pub fn arrange_outputs(&mut self) {
        let outputs = self.user_outputs();
        let mut placed: Vec<(Output, (i32, i32))> = Vec::new();
        let size = |o: &Output| {
            let mode = o.current_mode().map(|m| m.size).unwrap_or_default();
            o.current_transform()
                .transform_size(mode)
                .to_f64()
                .to_logical(o.current_scale().fractional_scale())
                .to_i32_round::<i32>()
        };
        for o in &outputs {
            if let Some(pos) = self.output_settings(&o.name()).and_then(|c| c.position) {
                placed.push((o.clone(), pos));
            }
        }
        for o in &outputs {
            if placed.iter().any(|(p, _)| p == o) {
                continue;
            }
            let x = placed
                .iter()
                .map(|(p, (x, _))| x + size(p).w)
                .max()
                .unwrap_or(0);
            placed.push((o.clone(), (x, 0)));
        }
        for (o, pos) in placed {
            o.change_current_state(None, None, None, Some(pos.into()));
            self.space.map_output(&o, pos);
        }
        let names: Vec<String> = outputs.iter().map(|o| o.name()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        self.workspaces.set_screens(&names);
        self.needs_relayout = true;
        self.arrange_layers();
    }

    /// The screens shown on monitors, in the order they were connected; not agent screens.
    pub fn user_outputs(&self) -> Vec<Output> {
        self.space
            .outputs()
            .filter(|o| !self.is_agent_output(o))
            .cloned()
            .collect()
    }

    /// Each screen's name and logical area, in the order they were connected; not agent
    /// screens, which the user's pointer and windows never reach.
    pub fn output_areas(&self) -> Vec<(String, Rect)> {
        self.space
            .outputs()
            .filter(|o| !self.is_agent_output(o))
            .filter_map(|o| Some((o.name(), to_rect(self.space.output_geometry(o)?))))
            .collect()
    }

    pub fn output_named(&self, name: &str) -> Option<&Output> {
        self.space.outputs().find(|o| o.name() == name)
    }

    pub fn screen_area(&self, name: &str) -> Option<Rect> {
        let output = self.output_named(name)?;
        self.space.output_geometry(output).map(to_rect)
    }

    /// The area of the focused screen.
    pub fn output_area(&self) -> Option<Rect> {
        self.screen_area(self.workspaces.focused_screen())
            .or_else(|| self.output_areas().first().map(|(_, r)| *r))
    }

    /// The area of the screen a window belongs to.
    pub fn window_area(&self, id: WindowId) -> Option<Rect> {
        self.workspaces
            .screen_of(id)
            .and_then(|s| self.screen_area(s))
            .or_else(|| self.output_area())
    }

    /// The screen whose area holds `pos`.
    pub fn output_at(&self, x: f64, y: f64) -> Option<String> {
        self.output_areas()
            .into_iter()
            .find(|(_, r)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
            .map(|(n, _)| n)
    }

    /// The nearest screen beyond the focused one in `dir`.
    pub fn output_towards(&self, dir: Direction) -> Option<String> {
        let from = self.output_area()?;
        let (cx, cy) = (from.x + from.w / 2.0, from.y + from.h / 2.0);
        self.output_areas()
            .into_iter()
            .filter(|(_, r)| match dir {
                Direction::Left => r.right() <= from.x,
                Direction::Right => r.x >= from.right(),
                Direction::Up => r.bottom() <= from.y,
                Direction::Down => r.y >= from.bottom(),
            })
            .min_by(|(_, a), (_, b)| {
                let d = |r: &Rect| {
                    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                    (x - cx).powi(2) + (y - cy).powi(2)
                };
                d(a).total_cmp(&d(b))
            })
            .map(|(n, _)| n)
    }

    /// Keeps the pointer on a screen: a point between screens goes to the nearest edge of the
    /// screen the pointer came from.
    pub fn clamp_to_outputs(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        if self.output_at(to.0, to.1).is_some() {
            return to;
        }
        let area = self
            .output_at(from.0, from.1)
            .and_then(|n| self.screen_area(&n))
            .or_else(|| self.output_area());
        match area {
            Some(r) => (
                to.0.clamp(r.x, r.right() - 1.0),
                to.1.clamp(r.y, r.bottom() - 1.0),
            ),
            None => to,
        }
    }

    /// Tells each window, and its popups, the scale and rotation of the screen it is on, so it
    /// draws its buffers sharp at that scale.
    pub fn send_scales(&self) {
        for (id, window) in &self.windows {
            let Some(output) = self
                .workspaces
                .screen_of(*id)
                .and_then(|s| self.output_named(s))
                .or_else(|| self.space.outputs().next())
            else {
                continue;
            };
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let scale = output.current_scale();
            let transform = output.current_transform();
            let send =
                |surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface| {
                    with_surface_tree_downward(
                        surface,
                        (),
                        |_, _, _| TraversalAction::DoChildren(()),
                        |surface, data, _| {
                            send_surface_state(surface, data, scale.integer_scale(), transform);
                            with_fractional_scale(data, |fs| {
                                fs.set_preferred_scale(scale.fractional_scale())
                            });
                        },
                        |_, _, _| true,
                    );
                };
            send(toplevel.wl_surface());
            for (popup, _) in PopupManager::popups_for_surface(toplevel.wl_surface()) {
                send(popup.wl_surface());
            }
        }
        for output in self.space.outputs() {
            let (scale, transform) = (output.current_scale(), output.current_transform());
            for layer in smithay::desktop::layer_map_for_output(output).layers() {
                send_scale(layer.wl_surface(), scale, transform);
                for (popup, _) in PopupManager::popups_for_surface(layer.wl_surface()) {
                    send_scale(popup.wl_surface(), scale, transform);
                }
            }
        }
    }
}

fn send_scale(
    surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    scale: Scale,
    transform: Transform,
) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, _| TraversalAction::DoChildren(()),
        |surface, data, _| {
            send_surface_state(surface, data, scale.integer_scale(), transform);
            with_fractional_scale(data, |fs| fs.set_preferred_scale(scale.fractional_scale()));
        },
        |_, _, _| true,
    );
}

impl State {
    /// Frame callbacks for the layer surfaces of `output`, after drawing it.
    pub fn send_layer_frames(&self, output: &Output, throttle: Option<std::time::Duration>) {
        let time = self.start_time.elapsed();
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.send_frame(output, time, throttle, |_, _| Some(output.clone()));
        }
    }
}

/// The screen and refresh cycle a surface last got a frame callback in.
#[derive(Default)]
struct FrameSent(std::cell::RefCell<Option<(Output, u32)>>);

/// Surfaces not shown anywhere still get a frame callback this often, so a program that waits
/// for one (a game, a video player) does not stop altogether. As in niri.
pub const HIDDEN_FRAME_EVERY: std::time::Duration = std::time::Duration::from_millis(995);

impl State {
    /// The user's windows: those agents' programs opened get frame callbacks from their own
    /// screens.
    fn user_windows(&self) -> Vec<smithay::desktop::Window> {
        self.windows
            .iter()
            .filter(|(id, _)| self.window_agent(**id).is_none())
            .map(|(_, w)| w.clone())
            .collect()
    }

    /// Records, for every surface that could be on `output`, whether the frame just drawn
    /// showed it there: frame callbacks and buffer format hints go to the screen a surface is
    /// shown on, and surfaces shown nowhere are slowed down.
    pub fn update_primary_scanout(
        &self,
        output: &Output,
        states: &smithay::backend::renderer::element::RenderElementStates,
    ) {
        use smithay::{
            backend::renderer::element::default_primary_scanout_output_compare,
            desktop::utils::update_surface_primary_scanout_output,
            input::pointer::CursorImageStatus,
        };
        let update = |surface: &_, data: &_| {
            update_surface_primary_scanout_output(
                surface,
                output,
                data,
                None,
                states,
                default_primary_scanout_output_compare,
            );
        };
        for window in self.user_windows() {
            window.with_surfaces(update);
        }
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.with_surfaces(update);
        }
        let mut others = Vec::new();
        others.extend(self.lock_surface(output));
        if let CursorImageStatus::Surface(surface) = &self.cursor_status {
            others.push(surface.clone());
        }
        for surface in others {
            with_surface_tree_downward(
                &surface,
                (),
                |_, _, _| TraversalAction::DoChildren(()),
                |surface, data, _| update(surface, data),
                |_, _, _| true,
            );
        }
    }

    /// Frame callbacks for the surfaces shown on `output`, at most once per refresh cycle
    /// `cycle`: a program that answers a callback with a commit that changes nothing would
    /// otherwise be woken again at once, many times per refresh.
    pub fn send_frames_once(&self, output: &Output, cycle: u32) {
        use smithay::{
            desktop::utils::{send_frames_surface_tree, surface_primary_scanout_output},
            input::pointer::CursorImageStatus,
            reexports::wayland_server::protocol::wl_surface::WlSurface,
            wayland::compositor::SurfaceData,
        };
        let time = self.start_time.elapsed();
        let off = self.monitors_off;
        let once = |surface: &WlSurface, states: &SurfaceData| {
            if off || surface_primary_scanout_output(surface, states).as_ref() != Some(output) {
                return None;
            }
            states.data_map.insert_if_missing(FrameSent::default);
            let mut sent = states.data_map.get::<FrameSent>()?.0.borrow_mut();
            if sent
                .as_ref()
                .is_some_and(|(o, c)| o == output && *c == cycle)
            {
                return None;
            }
            *sent = Some((output.clone(), cycle));
            Some(output.clone())
        };
        let throttle = Some(HIDDEN_FRAME_EVERY);
        for window in self.user_windows() {
            window.send_frame(output, time, throttle, once);
        }
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.send_frame(output, time, throttle, once);
        }
        if let Some(surface) = self.lock_surface(output) {
            send_frames_surface_tree(&surface, output, time, throttle, once);
        }
        if let CursorImageStatus::Surface(surface) = &self.cursor_status {
            send_frames_surface_tree(surface, output, time, throttle, once);
        }
    }

    /// The presentation feedback of every surface drawn in a frame of `output`, to be told
    /// when the frame reaches the screen.
    pub fn presentation_feedback(
        &self,
        output: &Output,
        states: &smithay::backend::renderer::element::RenderElementStates,
    ) -> smithay::desktop::utils::OutputPresentationFeedback {
        use smithay::{
            backend::renderer::element::Id,
            desktop::utils::{
                OutputPresentationFeedback, surface_presentation_feedback_flags_from_states,
                take_presentation_feedback_surface_tree,
            },
            input::pointer::CursorImageStatus,
            reexports::wayland_server::protocol::wl_surface::WlSurface,
            wayland::compositor::SurfaceData,
        };
        let mut feedback = OutputPresentationFeedback::new(output);
        let drawn = |surface: &WlSurface, _: &SurfaceData| {
            states
                .element_render_state(Id::from(surface))
                .map(|_| output.clone())
        };
        let flags = |surface: &WlSurface, _: &SurfaceData| {
            surface_presentation_feedback_flags_from_states(surface, None, states)
        };
        for window in self.space.elements() {
            window.take_presentation_feedback(&mut feedback, drawn, flags);
        }
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.take_presentation_feedback(&mut feedback, drawn, flags);
        }
        if let Some(surface) = self.lock_surface(output) {
            take_presentation_feedback_surface_tree(&surface, &mut feedback, drawn, flags);
        }
        if let CursorImageStatus::Surface(surface) = &self.cursor_status {
            take_presentation_feedback_surface_tree(surface, &mut feedback, drawn, flags);
        }
        feedback
    }
}
