//! Screenshots and screen sharing for the user's programs: the list of the user's windows
//! (ext-foreign-toplevel-list) and copying a screen or a window into a client's buffer
//! (ext-image-copy-capture), as grim and xdg-desktop-portal-wlr use them. Only the user's
//! programs see these; agents' programs cannot capture the user's screens or list their
//! windows. Buffers are shared memory; frames are answered at most once per refresh.

use std::{collections::HashMap, time::Duration};

use smithay::{
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::protocol::wl_shm,
    },
    utils::{Buffer as BufferCoords, Size, Transform},
    wayland::{
        foreign_toplevel_list::{
            ForeignToplevelHandle, ForeignToplevelListHandler, ForeignToplevelListState,
        },
        image_capture_source::{
            ImageCaptureSource, ImageCaptureSourceHandler, OutputCaptureSourceHandler,
            OutputCaptureSourceState, ToplevelCaptureSourceHandler, ToplevelCaptureSourceState,
        },
        image_copy_capture::{
            BufferConstraints, CaptureFailureReason as FailureReason, Frame,
            ImageCopyCaptureHandler, ImageCopyCaptureState, Session, SessionRef,
        },
        shm::with_buffer_contents_mut,
    },
};

use agentwm_layout::WindowId;

use crate::state::State;

const FORMATS: [wl_shm::Format; 4] = [
    wl_shm::Format::Argb8888,
    wl_shm::Format::Xrgb8888,
    wl_shm::Format::Abgr8888,
    wl_shm::Format::Xbgr8888,
];

pub const FRAME_EVERY: Duration = Duration::from_millis(16);

/// A capture session lasting this long is screen sharing, not a screenshot.
const SHARING_AFTER: Duration = Duration::from_millis(1500);

pub struct Screencopy {
    pub list: ForeignToplevelListState,
    pub output_sources: OutputCaptureSourceState,
    pub toplevel_sources: ToplevelCaptureSourceState,
    pub capture: ImageCopyCaptureState,
    /// The user's windows as listed, with the title and app id last sent.
    toplevels: HashMap<WindowId, (ForeignToplevelHandle, String, String)>,
    /// Each with when it started: one that lasts is a screen being shared.
    sessions: Vec<(Session, std::time::Instant)>,
    /// The corner tag naming who shares, with the text it was drawn for.
    pub tag: Option<crate::notice::Notice>,
    /// Set while a picture for a program is drawn: it leaves the tag out.
    untagged: bool,
    pending: Vec<(SessionRef, Frame)>,
    timer: bool,
}

impl Screencopy {
    pub fn new(dh: &smithay::reexports::wayland_server::DisplayHandle) -> Screencopy {
        let user = crate::agents::for_user;
        Screencopy {
            list: ForeignToplevelListState::new_with_filter::<State>(dh, user),
            output_sources: OutputCaptureSourceState::new_with_filter::<State, _>(dh, user),
            toplevel_sources: ToplevelCaptureSourceState::new_with_filter::<State, _>(dh, user),
            capture: ImageCopyCaptureState::new_with_filter::<State, _>(dh, user),
            toplevels: HashMap::new(),
            sessions: Vec::new(),
            tag: None,
            untagged: false,
            pending: Vec::new(),
            timer: false,
        }
    }
}

/// What a capture source shows, kept in its user data.
#[derive(Clone)]
enum Shows {
    Screen(smithay::output::WeakOutput),
    Window(WindowId),
}

fn identifier(id: WindowId) -> String {
    format!("agentwm-{}", id.0)
}

impl ForeignToplevelListHandler for State {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.screencopy.list
    }
}

impl ImageCaptureSourceHandler for State {}

impl OutputCaptureSourceHandler for State {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.screencopy.output_sources
    }

    fn output_source_created(&mut self, source: ImageCaptureSource, output: &Output) {
        source
            .user_data()
            .insert_if_missing(|| Shows::Screen(output.downgrade()));
    }
}

impl ToplevelCaptureSourceHandler for State {
    fn toplevel_capture_source_state(&mut self) -> &mut ToplevelCaptureSourceState {
        &mut self.screencopy.toplevel_sources
    }

    fn toplevel_source_created(
        &mut self,
        source: ImageCaptureSource,
        toplevel: ForeignToplevelHandle,
    ) {
        let wanted = toplevel.identifier();
        if let Some(id) = self
            .screencopy
            .toplevels
            .keys()
            .copied()
            .find(|id| identifier(*id) == wanted)
        {
            source.user_data().insert_if_missing(|| Shows::Window(id));
        }
    }
}

impl ImageCopyCaptureHandler for State {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.screencopy.capture
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        let (w, h) = match source.user_data().get::<Shows>()?.clone() {
            Shows::Screen(output) => {
                let mode = output.upgrade()?.current_mode()?;
                (mode.size.w, mode.size.h)
            }
            Shows::Window(id) => {
                let (_, rect) = self.window_on_screen(id)?;
                (rect.size.w, rect.size.h)
            }
        };
        Some(BufferConstraints {
            size: Size::<i32, BufferCoords>::from((w, h)),
            shm: FORMATS.to_vec(),
            dma: None,
        })
    }

    fn new_session(&mut self, session: Session) {
        self.screencopy
            .sessions
            .push((session, std::time::Instant::now()));
        // The tag shows once the session has lasted, which only a redraw then can show.
        let _ =
            self.loop_handle
                .insert_source(Timer::from_duration(SHARING_AFTER), |_, _, state| {
                    state.redraw_requested = true;
                    TimeoutAction::Drop
                });
    }

    fn session_destroyed(&mut self, session: SessionRef) {
        self.screencopy.sessions.retain(|(s, _)| **s != session);
        self.redraw_requested = true;
        self.screencopy.pending.retain(|(s, _)| *s != session);
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        self.screencopy.pending.push((session.clone(), frame));
        if !self.screencopy.timer {
            self.screencopy.timer = true;
            let _ =
                self.loop_handle
                    .insert_source(Timer::from_duration(FRAME_EVERY), |_, _, state| {
                        state.screencopy.timer = false;
                        state.answer_frames();
                        TimeoutAction::Drop
                    });
        }
    }
}

impl State {
    /// Lists the user's windows to the programs that asked, and keeps the list current.
    pub fn refresh_toplevels(&mut self) {
        let mut seen = Vec::new();
        for (id, window) in &self.windows {
            if self.window_agent(*id).is_some() {
                continue;
            }
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let (app_id, title) = crate::state::toplevel_names(toplevel);
            let (app_id, title) = (app_id.unwrap_or_default(), title.unwrap_or_default());
            seen.push(*id);
            match self.screencopy.toplevels.get_mut(id) {
                Some((handle, t, a)) => {
                    if *t != title || *a != app_id {
                        handle.send_title(&title);
                        handle.send_app_id(&app_id);
                        handle.send_done();
                        (*t, *a) = (title, app_id);
                    }
                }
                None => {
                    let handle = self.screencopy.list.new_toplevel_with_identifier::<State>(
                        title.clone(),
                        app_id.clone(),
                        identifier(*id),
                    );
                    self.screencopy
                        .toplevels
                        .insert(*id, (handle, title, app_id));
                }
            }
        }
        let gone: Vec<WindowId> = self
            .screencopy
            .toplevels
            .keys()
            .copied()
            .filter(|id| !seen.contains(id))
            .collect();
        for id in gone {
            if let Some((handle, ..)) = self.screencopy.toplevels.remove(&id) {
                self.screencopy.list.remove_toplevel(&handle);
            }
        }
    }

    /// A shown window of the user's: its screen, and its rectangle on it in buffer pixels.
    fn window_on_screen(
        &self,
        id: WindowId,
    ) -> Option<(Output, smithay::utils::Rectangle<i32, BufferCoords>)> {
        let window = self.windows.get(&id)?;
        let rect = self.space.element_geometry(window)?;
        let output = self.space.outputs_for_element(window).into_iter().next()?;
        let screen = self.space.output_geometry(&output)?;
        let scale = output.current_scale().fractional_scale();
        let loc = (rect.loc - screen.loc).to_f64().to_physical(scale);
        let size = rect.size.to_f64().to_physical(scale);
        Some((
            output,
            smithay::utils::Rectangle::new(
                (loc.x.round() as i32, loc.y.round() as i32).into(),
                (size.w.round() as i32, size.h.round() as i32).into(),
            ),
        ))
    }

    fn answer_frames(&mut self) {
        let pending = std::mem::take(&mut self.screencopy.pending);
        let mut shots: HashMap<String, (u32, u32, Vec<u8>)> = HashMap::new();
        let started = self.start_time.elapsed();
        for (session, frame) in pending {
            let shows = session.source().user_data().get::<Shows>().cloned();
            let (output, crop) = match shows {
                Some(Shows::Screen(output)) => match output.upgrade() {
                    Some(o) => (o, None),
                    None => {
                        frame.fail(FailureReason::Stopped);
                        continue;
                    }
                },
                Some(Shows::Window(id)) => match self.window_on_screen(id) {
                    Some((o, rect)) => (o, Some(rect)),
                    None => {
                        frame.fail(FailureReason::Unknown);
                        continue;
                    }
                },
                None => {
                    frame.fail(FailureReason::Stopped);
                    continue;
                }
            };
            let name = output.name();
            if !shots.contains_key(&name) {
                match self.capture_for_programs(&output) {
                    Ok(shot) => {
                        shots.insert(name.clone(), shot);
                    }
                    Err(e) => {
                        tracing::warn!("screen copy: {e:#}");
                        frame.fail(FailureReason::Unknown);
                        continue;
                    }
                }
            }
            let (w, h, rgba) = &shots[&name];
            let crop = crop.unwrap_or_else(|| {
                smithay::utils::Rectangle::from_size((*w as i32, *h as i32).into())
            });
            if copy_into(&frame.buffer(), rgba, *w, *h, crop) {
                frame.success(Transform::Normal, None, started);
            } else {
                frame.fail(FailureReason::BufferConstraints);
            }
        }
    }
}

/// Copies the `crop` part of an RGBA picture `w` pixels wide into a shared memory buffer of
/// the crop's size. False when the buffer does not fit.
pub fn copy_into(
    buffer: &smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer,
    rgba: &[u8],
    w: u32,
    h: u32,
    crop: smithay::utils::Rectangle<i32, BufferCoords>,
) -> bool {
    with_buffer_contents_mut(buffer, |ptr, len, data| {
        let swap = match data.format {
            wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888 => true,
            wl_shm::Format::Abgr8888 | wl_shm::Format::Xbgr8888 => false,
            _ => return false,
        };
        if data.width != crop.size.w || data.height != crop.size.h {
            return false;
        }
        let stride = data.stride as usize;
        let offset = data.offset as usize;
        if offset + stride * data.height as usize > len {
            return false;
        }
        // SAFETY: the range was checked against the pool's length just above.
        let out = unsafe {
            std::slice::from_raw_parts_mut(ptr.add(offset), stride * data.height as usize)
        };
        for row in 0..crop.size.h {
            let sy = crop.loc.y + row;
            if sy < 0 || sy >= h as i32 {
                continue;
            }
            for col in 0..crop.size.w {
                let sx = crop.loc.x + col;
                if sx < 0 || sx >= w as i32 {
                    continue;
                }
                let s = (sy as usize * w as usize + sx as usize) * 4;
                let d = row as usize * stride + col as usize * 4;
                let px = &rgba[s..s + 4];
                let px = if swap {
                    [px[2], px[1], px[0], px[3]]
                } else {
                    [px[0], px[1], px[2], px[3]]
                };
                out[d..d + 4].copy_from_slice(&px);
            }
        }
        true
    })
    .unwrap_or(false)
}

impl State {
    /// The programs sharing a screen or a window now, and what each shares.
    pub fn casts(&self) -> Vec<(String, String)> {
        self.screencopy
            .sessions
            .iter()
            .filter(|(_, since)| since.elapsed() >= SHARING_AFTER)
            .map(|(session, _)| {
                let program = session
                    .client()
                    .and_then(|c| c.get_credentials(&self.display_handle).ok())
                    .and_then(|c| std::fs::read_to_string(format!("/proc/{}/comm", c.pid)).ok())
                    .map_or_else(
                        || "?".to_string(),
                        |name| match name.trim() {
                            // Browsers and Discord share through the portal, which is all we see.
                            portal if portal.starts_with("xdg-desktop-por") => {
                                "portal üzerinden bir program".to_string()
                            }
                            name => name.to_string(),
                        },
                    );
                let what = match session.source().user_data().get::<Shows>() {
                    Some(Shows::Screen(output)) => output
                        .upgrade()
                        .map_or_else(|| "a screen".into(), |o| o.name()),
                    Some(Shows::Window(id)) => self
                        .windows
                        .get(id)
                        .and_then(|w| w.toplevel())
                        .and_then(|t| crate::state::toplevel_names(t).0)
                        .unwrap_or_else(|| "a window".into()),
                    None => "?".into(),
                };
                (program, what)
            })
            .collect()
    }

    /// Ends every screen copy session; the programs see their capture stop.
    pub fn stop_casts(&mut self) -> usize {
        let sessions = std::mem::take(&mut self.screencopy.sessions);
        let count = sessions.len();
        for (session, _) in sessions {
            session.stop();
        }
        self.screencopy.pending.clear();
        self.redraw_requested = true;
        count
    }

    /// The corner tag while a program shares the screen.
    pub fn sharing_picture(&mut self, scale: i32) -> Option<crate::render::Banner> {
        if self.screencopy.untagged {
            return None;
        }
        let casts = self.casts();
        if casts.is_empty() {
            self.screencopy.tag = None;
            return None;
        }
        let mut programs: Vec<&str> = casts.iter().map(|(p, _)| p.as_str()).collect();
        programs.dedup();
        let text = format!("Ekran paylaşılıyor: {}", programs.join(", "));
        if self.screencopy.tag.as_ref().is_none_or(|t| t.text != text) {
            self.screencopy.tag = Some(crate::notice::Notice::new(
                crate::notice::NoticeKind::Sharing,
                text,
            ));
        }
        let tag = self.screencopy.tag.as_mut()?;
        let (buffer, size) = tag.picture(&mut self.fonts, 500, scale);
        Some((buffer.clone(), size))
    }
}

impl State {
    /// Screen `output` as programs get it: without the sharing tag, which is for the user.
    pub fn capture_for_programs(&mut self, output: &Output) -> anyhow::Result<(u32, u32, Vec<u8>)> {
        self.screencopy.untagged = true;
        let shot = self.capture_output(output);
        self.screencopy.untagged = false;
        shot
    }
}
