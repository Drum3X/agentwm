//! agentwm-glass-v1: a program (the shell) puts Liquid Glass UI's glass under its surfaces. The
//! lenses come with each commit, so glass and content move together; agentwm only draws them,
//! under the surface, with their rim light turned toward the pointer. Only the user's programs
//! see the global.

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use agentwm_gfx::liquid::{ControlSnapshot, Lens};
use agentwm_protocols::server::{
    agentwm_glass_manager_v1::{self, AgentwmGlassManagerV1},
    agentwm_glass_v1::{self, AgentwmGlassV1},
};
use smithay::{
    backend::renderer::{element::Id, utils::CommitCounter},
    reexports::wayland_server::{
        Client, DataInit, DisplayHandle, New, Resource, Weak, protocol::wl_surface::WlSurface,
    },
    wayland::{
        Dispatch2, GlobalDispatch2,
        compositor::{Cacheable, with_states},
    },
};

use crate::state::State;

/// The most lenses one surface may have.
pub const MOST: usize = 16;

pub struct ManagerGlobal;
pub struct ManagerData;
pub struct GlassData {
    surface: Weak<WlSurface>,
}

/// A surface's lenses, double-buffered: pending holds what the next commit applies (None: no
/// change), current what is drawn (None: no glass).
#[derive(Debug, Default, Clone)]
pub struct Lenses(Option<Vec<Lens>>);

impl Cacheable for Lenses {
    fn commit(&mut self, _dh: &DisplayHandle) -> Self {
        Lenses(self.0.take())
    }

    fn merge_into(self, into: &mut Self, _dh: &DisplayHandle) {
        if let Some(lenses) = self.0 {
            into.0 = Some(lenses);
        }
    }
}

/// A surface's controls (Switch, Checkbox, Slider), double-buffered alongside its lenses.
#[derive(Debug, Default, Clone)]
pub struct SurfaceControls(Option<Vec<ControlSnapshot>>);

impl Cacheable for SurfaceControls {
    fn commit(&mut self, _dh: &DisplayHandle) -> Self {
        SurfaceControls(self.0.take())
    }

    fn merge_into(self, into: &mut Self, _dh: &DisplayHandle) {
        if let Some(controls) = self.0 {
            into.0 = Some(controls);
        }
    }
}

/// A surface's Sweep frame: each commit brings its own, or none.
#[derive(Debug, Default, Clone)]
pub struct SurfaceSweep(Option<agentwm_gfx::liquid::sweep::SweepFrame>);

impl Cacheable for SurfaceSweep {
    fn commit(&mut self, _dh: &DisplayHandle) -> Self {
        SurfaceSweep(self.0.take())
    }

    fn merge_into(self, into: &mut Self, _dh: &DisplayHandle) {
        into.0 = self.0;
    }
}

/// The Sweep frame `surface` committed last, if any.
pub fn sweep_of(surface: &WlSurface) -> Option<agentwm_gfx::liquid::sweep::SweepFrame> {
    with_states(surface, |states| {
        states.data_map.get::<Taken>()?;
        states
            .cached_state
            .get::<SurfaceSweep>()
            .current()
            .0
            .clone()
    })
}

type ControlKey = (ControlSnapshot, [i32; 2], Option<[i32; 2]>, i32);

/// Cached GPU slot for one control on a surface.
pub struct ControlSlot {
    pub id: Id,
    pub commit: CommitCounter,
    pub last: Option<ControlKey>,
    pub view: Option<super::ControlView>,
}

/// A surface's glass object while it has one: the first of the slots its lenses copy into,
/// the object.
struct Taken(Mutex<Option<Held>>);

struct Held {
    slot: usize,
    glass: Option<Weak<AgentwmGlassV1>>,
    /// The lightness last told for each lens.
    lights: Vec<Option<f32>>,
    /// Stable render-element slots for this surface's controls.
    controls: Vec<ControlSlot>,
}

static NEXT_SLOT: AtomicUsize = AtomicUsize::new(1 << 16);
static THEME_SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// Tells `glass` the theme with `accent` (the wallpaper's or the user's): the theme event
/// from version 2, the old tone (the appearance's, never the page's) before it.
pub(crate) fn send_theme(glass: &AgentwmGlassV1, theme: &agentwm_config::Theme, accent: [f32; 3]) {
    let dark = theme.appearance == agentwm_config::Appearance::Dark;
    if glass.version() < 2 {
        glass.tone(if dark {
            agentwm_glass_v1::Tone::Dark
        } else {
            agentwm_glass_v1::Tone::Light
        });
        return;
    }
    let rgb = |c: agentwm_config::Color| agentwm_gfx::theme::pack([c.r, c.g, c.b]);
    glass.theme(
        THEME_SERIAL.fetch_add(1, Ordering::Relaxed),
        if dark {
            agentwm_glass_v1::Appearance::Dark
        } else {
            agentwm_glass_v1::Appearance::Light
        },
        agentwm_gfx::theme::pack(accent),
        rgb(theme.glass.color),
        theme.glass.amount as f64,
        theme.glass.background as f64,
    );
}

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<State, AgentwmGlassManagerV1, _>(2, ManagerGlobal);
}

/// The lenses drawn under `surface` now, in its own coordinates, and the first slot of their
/// copies; None when it has none.
pub fn lenses_of(surface: &WlSurface) -> Option<(Vec<Lens>, usize)> {
    with_states(surface, |states| {
        let slot = states
            .data_map
            .get::<Taken>()?
            .0
            .lock()
            .ok()?
            .as_ref()?
            .slot;
        let lenses = states.cached_state.get::<Lenses>().current().0.clone()?;
        (!lenses.is_empty()).then_some((lenses, slot))
    })
}

/// Builds or reuses the `ControlView`s for `surface`'s controls at `at` (logical screen corner).
pub fn control_views_of(
    surface: &WlSurface,
    at: [f32; 2],
    pointer: Option<[f32; 2]>,
    scale: f32,
) -> Vec<super::ControlView> {
    with_states(surface, |states| {
        let Some(snaps) = states
            .cached_state
            .get::<SurfaceControls>()
            .current()
            .0
            .clone()
        else {
            return Vec::new();
        };
        if snaps.is_empty() {
            return Vec::new();
        }
        let Some(taken) = states.data_map.get::<Taken>() else {
            return Vec::new();
        };
        let Ok(mut taken) = taken.0.lock() else {
            return Vec::new();
        };
        let Some(held) = taken.as_mut() else {
            return Vec::new();
        };
        let at_key = [at[0].round() as i32, at[1].round() as i32];
        let ptr_key = pointer.map(|p| [p[0].round() as i32, p[1].round() as i32]);
        let scale_key = (scale * 100.0).round() as i32;
        while held.controls.len() < snaps.len() {
            held.controls.push(ControlSlot {
                id: Id::new(),
                commit: CommitCounter::default(),
                last: None,
                view: None,
            });
        }
        let mut out = Vec::with_capacity(snaps.len());
        for (slot, snap) in held.controls.iter_mut().zip(snaps) {
            let key = (snap.clone(), at_key, ptr_key, scale_key);
            if slot.last.as_ref() != Some(&key) || slot.view.is_none() {
                slot.commit.increment();
                slot.view = Some(super::controls::view_for_snapshot(
                    slot.id.clone(),
                    slot.commit,
                    &snap,
                    at,
                    pointer,
                    scale,
                ));
                slot.last = Some(key);
            }
            if let Some(v) = &slot.view {
                out.push(v.clone());
            }
        }
        out
    })
}

/// Tells the program how light the page under each lens (by its index) is, where that changed.
pub fn tell_lights(surface: &WlSurface, lights: &[(usize, f32)]) {
    with_states(surface, |states| {
        let Some(taken) = states.data_map.get::<Taken>() else {
            return;
        };
        let Ok(mut taken) = taken.0.lock() else {
            return;
        };
        let Some(held) = taken.as_mut() else {
            return;
        };
        let Some(glass) = held.glass.as_ref().and_then(|g| g.upgrade().ok()) else {
            return;
        };
        for &(index, light) in lights {
            if held.lights.len() <= index {
                held.lights.resize(index + 1, None);
            }
            // (Fixed-point carries 1/256; nearer than that is the same value.)
            if held.lights[index].is_some_and(|l| (l - light).abs() < 1.0 / 256.0) {
                continue;
            }
            held.lights[index] = Some(light);
            glass.lens_light(index as u32, light as f64);
        }
    });
}

impl State {
    /// Tells every glass object whether glass is drawn, after the settings changed.
    /// Tells every glass object the theme, after the config changed it.
    pub fn tell_theme(&mut self) {
        let accent = self.accent();
        self.glass.objects.retain(|g| g.upgrade().is_ok());
        for glass in &self.glass.objects {
            if let Ok(glass) = glass.upgrade() {
                send_theme(&glass, &self.config.theme, accent);
            }
        }
    }

    pub fn glass_state_changed(&mut self) {
        let on = self.config.glass.enabled;
        self.glass.objects.retain(|g| g.upgrade().is_ok());
        for glass in &self.glass.objects {
            if let Ok(glass) = glass.upgrade() {
                glass.state(state_of(on));
            }
        }
    }
}

fn state_of(on: bool) -> agentwm_glass_v1::State {
    if on {
        agentwm_glass_v1::State::Glass
    } else {
        agentwm_glass_v1::State::Plain
    }
}

impl GlobalDispatch2<AgentwmGlassManagerV1, State> for ManagerGlobal {
    fn bind(
        &self,
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<AgentwmGlassManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        data_init.init(resource, ManagerData);
    }

    fn can_view(&self, client: &Client) -> bool {
        crate::agents::for_user(client)
    }
}

impl Dispatch2<AgentwmGlassManagerV1, State> for ManagerData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        manager: &AgentwmGlassManagerV1,
        request: agentwm_glass_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        match request {
            agentwm_glass_manager_v1::Request::GetGlass { id, surface } => {
                let taken = with_states(&surface, |states| {
                    states
                        .data_map
                        .insert_if_missing_threadsafe(|| Taken(Mutex::new(None)));
                    let mut taken = states
                        .data_map
                        .get::<Taken>()
                        .expect("inserted")
                        .0
                        .lock()
                        .unwrap();
                    if taken.is_some() {
                        return true;
                    }
                    *taken = Some(Held {
                        slot: NEXT_SLOT.fetch_add(MOST, Ordering::Relaxed),
                        glass: None,
                        lights: Vec::new(),
                        controls: Vec::new(),
                    });
                    false
                });
                if taken {
                    manager.post_error(
                        agentwm_glass_manager_v1::Error::AlreadyHasGlass,
                        "the surface has glass already",
                    );
                    return;
                }
                let glass = data_init.init(
                    id,
                    GlassData {
                        surface: surface.downgrade(),
                    },
                );
                glass.state(state_of(state.config.glass.enabled));
                send_theme(&glass, &state.config.theme, state.accent());
                with_states(&surface, |states| {
                    if let Some(held) = states
                        .data_map
                        .get::<Taken>()
                        .and_then(|t| t.0.lock().ok())
                        .as_deref_mut()
                        .and_then(Option::as_mut)
                    {
                        held.glass = Some(glass.downgrade());
                    }
                });
                state.glass.objects.push(glass.downgrade());
            }
            agentwm_glass_manager_v1::Request::Destroy => {}
            _ => {}
        }
    }
}

impl Dispatch2<AgentwmGlassV1, State> for GlassData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        glass: &AgentwmGlassV1,
        request: agentwm_glass_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let Ok(surface) = self.surface.upgrade() else {
            return;
        };
        match request {
            agentwm_glass_v1::Request::Reset => with_states(&surface, |states| {
                states.cached_state.get::<Lenses>().pending().0 = Some(Vec::new());
                states.cached_state.get::<SurfaceControls>().pending().0 = Some(Vec::new());
            }),
            agentwm_glass_v1::Request::AddLens { lens } => {
                let Ok(lens) = serde_json::from_slice::<Lens>(&lens) else {
                    glass.post_error(agentwm_glass_v1::Error::BadLens, "a lens could not be read");
                    return;
                };
                let full = with_states(&surface, |states| {
                    let mut cache = states.cached_state.get::<Lenses>();
                    let current = cache.current().0.clone().unwrap_or_default();
                    let pending = cache.pending().0.get_or_insert(current);
                    if pending.len() >= MOST {
                        return true;
                    }
                    pending.push(lens);
                    false
                });
                if full {
                    glass.post_error(agentwm_glass_v1::Error::TooMany, "more than 16 lenses");
                }
            }
            agentwm_glass_v1::Request::AddControl { control } => {
                let Ok(snap) = serde_json::from_slice::<ControlSnapshot>(&control) else {
                    glass.post_error(
                        agentwm_glass_v1::Error::BadLens,
                        "a control could not be read",
                    );
                    return;
                };
                let full = with_states(&surface, |states| {
                    let mut cache = states.cached_state.get::<SurfaceControls>();
                    let current = cache.current().0.clone().unwrap_or_default();
                    let pending = cache.pending().0.get_or_insert(current);
                    if pending.len() >= MOST {
                        return true;
                    }
                    pending.push(snap);
                    false
                });
                if full {
                    glass.post_error(agentwm_glass_v1::Error::TooMany, "more than 16 controls");
                }
            }
            agentwm_glass_v1::Request::SetSweep { frame } => {
                let Ok(frame) = serde_json::from_slice(&frame) else {
                    glass.post_error(
                        agentwm_glass_v1::Error::BadLens,
                        "a sweep could not be read",
                    );
                    return;
                };
                with_states(&surface, |states| {
                    states.cached_state.get::<SurfaceSweep>().pending().0 = Some(frame);
                });
            }
            agentwm_glass_v1::Request::Destroy => {
                with_states(&surface, |states| {
                    let mut cache = states.cached_state.get::<Lenses>();
                    cache.pending().0 = None;
                    cache.current().0 = None;
                    let mut ccache = states.cached_state.get::<SurfaceControls>();
                    ccache.pending().0 = None;
                    ccache.current().0 = None;
                    states.cached_state.get::<SurfaceSweep>().current().0 = None;
                    if let Some(taken) = states.data_map.get::<Taken>() {
                        *taken.0.lock().unwrap() = None;
                    }
                });
                state.redraw_requested = true;
            }
            _ => {}
        }
    }
}
