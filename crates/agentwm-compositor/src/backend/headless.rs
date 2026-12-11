//! Backend without any display: windows are laid out and get frame callbacks, and are only
//! drawn (in software) when a screenshot is requested. Used by tests and CI. It can show
//! several screens, named HEADLESS-1, HEADLESS-2 and so on.

use std::time::Duration;

use anyhow::anyhow;
use smithay::{
    backend::renderer::pixman::PixmanRenderer,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::{
        EventLoop,
        timer::{TimeoutAction, Timer},
    },
};

use crate::{backend::Backend, state::State};

const FRAME: Duration = Duration::from_millis(16);

pub struct HeadlessData {
    pub renderer: PixmanRenderer,
}

pub fn init(
    event_loop: &mut EventLoop<'static, State>,
    state: &mut State,
    sizes: &[(i32, i32)],
) -> anyhow::Result<()> {
    let renderer = PixmanRenderer::new().map_err(|e| anyhow!("pixman: {e}"))?;
    for (i, (w, h)) in sizes.iter().enumerate() {
        let output = Output::new(
            format!("HEADLESS-{}", i + 1),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "agentwm".into(),
                model: "Headless".into(),
                serial_number: i.to_string(),
            },
        );
        let mode = Mode {
            size: (*w, *h).into(),
            refresh: 60_000,
        };
        let _global = output
            .create_global_with_filter::<State, _>(&state.display_handle, crate::agents::for_user);
        output.change_current_state(Some(mode), None, None, None);
        output.set_preferred(mode);
        state.add_output(&output);
    }
    state.backend = Backend::Headless(HeadlessData { renderer });
    state.needs_relayout = true;

    event_loop
        .handle()
        .insert_source(Timer::from_duration(FRAME), |_, _, state| {
            let time = state.start_time.elapsed();
            for window in state.space.elements() {
                let Some(output) = state.space.outputs_for_element(window).into_iter().next()
                else {
                    continue;
                };
                if state.is_agent_output(&output) {
                    continue;
                }
                window.send_frame(&output, time, Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            }
            for output in state.user_outputs() {
                state.send_layer_frames(&output, Some(Duration::ZERO));
                present(state, &output);
            }
            TimeoutAction::ToDuration(FRAME)
        })
        .map_err(|e| anyhow!("frame timer: {e}"))?;
    Ok(())
}

/// Tells the programs on `output` that what they committed reached the screen now, as a real
/// screen's vblank would.
fn present(state: &State, output: &Output) {
    use smithay::{
        desktop::utils::OutputPresentationFeedback,
        reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind,
        utils::{Clock, Monotonic},
        wayland::presentation::Refresh,
    };
    let mut feedback = OutputPresentationFeedback::new(output);
    for window in state.space.elements() {
        if state.space.outputs_for_element(window).contains(output) {
            window.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| Kind::empty(),
            );
        }
    }
    feedback.presented::<_, Monotonic>(
        Clock::<Monotonic>::new().now(),
        Refresh::Fixed(FRAME),
        0,
        Kind::Vsync,
    );
}
