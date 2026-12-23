use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime, KeyState},
    input::{keyboard::Keycode, pointer::AxisFrame},
};
use std::{
    ffi::OsStr,
    io::{ErrorKind, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
};

use agentwm_config::Action;
use agentwm_ipc::{OutputInfo, Reply, Request, UserOp};
use anyhow::Context;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic};

use crate::state::State;

const MAX_REQUEST: usize = 64 * 1024;

pub fn init(
    handle: &LoopHandle<'static, State>,
    wayland_socket: &OsStr,
) -> anyhow::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .context("XDG_RUNTIME_DIR is not set")?;
    let path = dir.join(format!(
        "agentwm.{}.{}.sock",
        wayland_socket.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let listener =
        UnixListener::bind(&path).with_context(|| format!("binding {}", path.display()))?;
    listener.set_nonblocking(true)?;

    handle
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, listener, state| {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => state.add_ipc_client(stream),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => {
                            tracing::warn!("IPC accept failed: {e}");
                            break;
                        }
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| anyhow::anyhow!("IPC source: {e}"))?;
    Ok(path)
}

impl State {
    fn add_ipc_client(&mut self, stream: UnixStream) {
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let peer = crate::caller::peer_pid(&stream);
        let mut buf = Vec::new();
        let res = self.loop_handle.insert_source(
            Generic::new(stream, Interest::READ, Mode::Level),
            move |_, stream, state| {
                let mut chunk = [0u8; 4096];
                loop {
                    // SAFETY: the stream is not dropped or closed while we hold this reference.
                    let stream = unsafe { stream.get_mut() };
                    match stream.read(&mut chunk) {
                        Ok(0) => return Ok(PostAction::Remove),
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(end) = buf.iter().position(|b| *b == b'\n') {
                                let reply = match serde_json::from_slice::<Request>(&buf[..end]) {
                                    Ok(Request::Events) => {
                                        let agent = peer.and_then(|pid| state.caller_agent(pid));
                                        if let Ok(kept) = stream.try_clone() {
                                            state.subscribe(kept, agent.as_deref());
                                        }
                                        return Ok(PostAction::Remove);
                                    }
                                    Ok(req) => {
                                        // Answering may do a layout that was waiting.
                                        state.redraw_requested |=
                                            draws(&req) || state.needs_relayout;
                                        // Looked up per request: the agent may have said hello since.
                                        let agent = peer.and_then(|pid| state.caller_agent(pid));
                                        state.handle_ipc_from(peer, agent.as_deref(), req)
                                    }
                                    Err(e) => Reply::Error {
                                        message: format!("bad request: {e}"),
                                    },
                                };
                                let _ = stream.set_nonblocking(false);
                                let _ = stream.write_all(&agentwm_ipc::encode(&reply));
                                return Ok(PostAction::Remove);
                            }
                            if buf.len() > MAX_REQUEST {
                                return Ok(PostAction::Remove);
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            return Ok(PostAction::Continue);
                        }
                        Err(_) => return Ok(PostAction::Remove),
                    }
                }
            },
        );
        if let Err(e) = res {
            tracing::warn!("IPC client source: {e}");
        }
    }

    /// A request from process `peer`, which acts for `agent` if it is one of an agent's: an
    /// agent gets only what is about itself, and of lists only its own screen.
    pub fn handle_ipc_from(
        &mut self,
        peer: Option<u32>,
        agent: Option<&str>,
        request: Request,
    ) -> Reply {
        if let Request::AgentHello { agent: named } = &request {
            let Some(pid) = peer else {
                return Reply::Error {
                    message: "cannot see the calling process".into(),
                };
            };
            return self
                .agent_hello(named, pid)
                .map_or_else(|message| Reply::Error { message }, |()| Reply::Ok);
        }
        let Some(name) = agent else {
            return self.handle_ipc(request);
        };
        let own = self
            .agents
            .iter()
            .find(|a| &*a.name == name)
            .map(|a| a.output.name());
        if let Err(message) = agent_may(name, own.as_deref(), &request) {
            return Reply::Error { message };
        }
        if let Request::Screenshot { path, output } = &request {
            if self.needs_relayout {
                self.relayout();
            }
            return match self.screenshot(path, output.as_deref(), true) {
                Ok(()) => Reply::Ok,
                Err(e) => Reply::Error {
                    message: format!("{e:#}"),
                },
            };
        }
        match self.handle_ipc(request) {
            Reply::Windows { windows } => Reply::Windows {
                windows: windows
                    .into_iter()
                    .filter(|w| Some(&w.output) == own.as_ref())
                    .collect(),
            },
            Reply::Workspaces { workspaces } => Reply::Workspaces {
                workspaces: workspaces
                    .into_iter()
                    .filter(|w| Some(&w.output) == own.as_ref())
                    .collect(),
            },
            Reply::Permissions { grants } => Reply::Permissions {
                grants: grants.into_iter().filter(|g| g.agent == name).collect(),
            },
            reply => reply,
        }
    }

    pub fn handle_ipc(&mut self, request: Request) -> Reply {
        match request {
            Request::UserDesktop {
                agent,
                op,
                reason,
                ticket,
            } => self.user_desktop(&agent, op, &reason, ticket),
            Request::AgentReplay { agent } => match self.agent_replay(&agent) {
                Ok(page) => Reply::AgentReplay { page },
                Err(message) => Reply::Error { message },
            },
            Request::Casts => Reply::Casts {
                casts: self
                    .casts()
                    .into_iter()
                    .map(|(program, shares)| agentwm_ipc::CastInfo { program, shares })
                    .collect(),
            },
            Request::Events => Reply::Error {
                message: "events need a connection of their own".into(),
            },
            Request::Permissions => Reply::Permissions {
                grants: self.grant_info(None),
            },
            Request::Revoke { agent, target } => Reply::Revoked {
                count: self.revoke_grants(agent.as_deref(), target.as_deref()),
            },
            Request::AgentHello { .. } => Reply::Error {
                message: "hello needs the calling process".into(),
            },
            Request::Version => Reply::Version {
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
            Request::Windows => {
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Windows {
                    windows: self.window_info(),
                }
            }
            Request::Workspaces => Reply::Workspaces {
                workspaces: self.workspace_info(),
            },
            Request::Outputs => Reply::Outputs {
                outputs: self
                    .space
                    .outputs()
                    .filter_map(|o| {
                        let geo = self.space.output_geometry(o)?;
                        Some(OutputInfo {
                            name: o.name(),
                            x: geo.loc.x,
                            y: geo.loc.y,
                            width: geo.size.w,
                            height: geo.size.h,
                            scale: o.current_scale().fractional_scale(),
                            refresh: o.current_mode().map_or(0.0, |m| m.refresh as f64 / 1000.0),
                            focused: o.name() == self.workspaces.focused_screen(),
                            agent: self
                                .agents
                                .iter()
                                .find(|a| &a.output == o)
                                .map(|a| a.name.to_string()),
                        })
                    })
                    .collect(),
            },
            Request::Action { action } => match action.parse::<Action>() {
                // Over IPC the stop key only stops and the takeover key only takes over: an
                // agent can reach this socket too, and must not be able to let itself go on.
                Ok(Action::StopAgents) => {
                    self.set_agents_stopped(true);
                    Reply::Ok
                }
                Ok(Action::TakeOverAgent) => {
                    self.toggle_takeover(false);
                    Reply::Ok
                }
                Ok(action) => {
                    self.run_action(action);
                    if self.needs_relayout {
                        self.relayout();
                    }
                    Reply::Ok
                }
                Err(message) => Reply::Error { message },
            },
            Request::Swipe {
                phase,
                fingers,
                dx,
                dy,
                time_us,
            } => {
                use agentwm_ipc::SwipePhase;
                match phase {
                    SwipePhase::Begin => self.swipe_begin(fingers),
                    SwipePhase::Update => self.swipe_update(dx, dy, time_us),
                    SwipePhase::End => self.swipe_end(false, time_us),
                    SwipePhase::Cancel => self.swipe_end(true, time_us),
                }
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::Key { code, pressed } => {
                self.user_active();
                self.input_spent = pressed && self.wake_monitors();
                let state = if pressed {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                self.synthetic_input = true;
                self.handle_key(Keycode::new(code + 8), state, InputTime::now());
                self.synthetic_input = false;
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::PointerMotion { x, y } => {
                self.user_active();
                if self.wake_monitors() {
                    return Reply::Ok;
                }
                self.synthetic_input = true;
                self.pointer_motion((x, y).into(), InputTime::now());
                self.synthetic_input = false;
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::PointerMove { dx, dy } => {
                self.user_active();
                if self.wake_monitors() {
                    return Reply::Ok;
                }
                let d = (dx, dy).into();
                self.synthetic_input = true;
                self.relative_pointer_motion(d, d, InputTime::now());
                self.synthetic_input = false;
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::PointerWheel { dx, dy } => {
                self.user_active();
                if self.wake_monitors() {
                    return Reply::Ok;
                }
                let mut frame = AxisFrame::new(InputTime::now()).source(AxisSource::Wheel);
                for (axis, notches) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                    if notches != 0.0 {
                        frame = frame
                            .value(axis, notches * 15.0)
                            .v120(axis, (notches * 120.0) as i32);
                    }
                }
                self.synthetic_input = true;
                self.pointer_axis(frame, (dx * 15.0, dy * 15.0));
                self.synthetic_input = false;
                Reply::Ok
            }
            Request::PointerButton { button, pressed } => {
                self.user_active();
                self.input_spent = pressed && self.wake_monitors();
                let state = if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                self.synthetic_input = true;
                self.pointer_button(button, state, InputTime::now());
                self.synthetic_input = false;
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::Agents => Reply::Agents {
                agents: self.agent_info(),
            },
            Request::AgentBus { agent } => self.agent_bus(&agent).map_or_else(
                |message| Reply::Error { message },
                |address| Reply::AgentBus { address },
            ),
            Request::Launch { agent, command } => match self.launch(&agent, &command) {
                Ok(pid) => Reply::Launched { pid },
                Err(message) => Reply::Error { message },
            },
            Request::AgentAction { agent, action } => {
                let done = self.agent_action(&agent, &action);
                if self.needs_relayout {
                    self.relayout();
                }
                done.map_or_else(|message| Reply::Error { message }, |()| Reply::Ok)
            }
            Request::AgentClose { agent, window } => self
                .agent_close(&agent, window)
                .map_or_else(|message| Reply::Error { message }, |()| Reply::Ok),
            Request::AgentNotify { agent, text } => self
                .agent_notify(&agent, &text)
                .map_or_else(|message| Reply::Error { message }, |()| Reply::Ok),
            Request::FrameStats { start: true } => {
                self.frames.start();
                Reply::Ok
            }
            Request::FrameStats { start: false } => Reply::FrameStats {
                screens: self.frames.stop(),
            },
            Request::DebugControls { output, dark, off } => {
                let output = output.unwrap_or_else(|| self.workspaces.focused_screen().to_string());
                if !cfg!(feature = "glass") || !self.config.glass.enabled {
                    Reply::Error {
                        message: "glass is off".into(),
                    }
                } else if self.space.outputs().any(|o| o.name() == output) {
                    self.show_controls((!off).then_some(output), dark);
                    Reply::Ok
                } else {
                    Reply::Error {
                        message: format!("no screen {output}"),
                    }
                }
            }
            Request::DebugGlass {
                output,
                groups,
                slow,
            } => {
                let output = output.unwrap_or_else(|| self.workspaces.focused_screen().to_string());
                if !cfg!(feature = "glass") || !self.config.glass.enabled {
                    Reply::Error {
                        message: "glass is off".into(),
                    }
                } else if self.space.outputs().any(|o| o.name() == output) {
                    self.set_glass(output, groups, slow.unwrap_or(1.0));
                    Reply::Ok
                } else {
                    Reply::Error {
                        message: format!("no screen {output}"),
                    }
                }
            }
            Request::AgentClipboard { agent, text } => {
                let seat = match self.acting(&agent) {
                    Ok(a) => a.seat.clone(),
                    Err(message) => return Reply::Error { message },
                };
                match text {
                    Some(text) => {
                        self.write_clipboard(&seat, text);
                        Reply::Clipboard {
                            text: String::new(),
                        }
                    }
                    None => self.read_clipboard(&seat).map_or_else(
                        |message| Reply::Error { message },
                        |text| Reply::Clipboard { text },
                    ),
                }
            }
            Request::AgentNotification {
                agent,
                summary,
                body,
            } => match self.acting(&agent) {
                Ok(_) => {
                    let summary: String = summary.chars().take(200).collect();
                    let body: String = body.chars().take(1000).collect();
                    self.send_agent_notification(&agent, summary, body);
                    Reply::Ok
                }
                Err(message) => Reply::Error { message },
            },
            Request::RecordAgentAction { agent, entry } => self
                .record_agent_action(&agent, entry)
                .map_or_else(|message| Reply::Error { message }, |()| Reply::Ok),
            Request::AgentLog { agent, limit } => self.agent_log(&agent, limit).map_or_else(
                |message| Reply::Error { message },
                |entries| Reply::AgentLog { entries },
            ),
            Request::AgentInput { agent, event } => {
                let done = self.agent_input(&agent, event);
                if self.needs_relayout {
                    self.relayout();
                }
                match done {
                    Ok(()) => Reply::Ok,
                    Err(message) => Reply::Error { message },
                }
            }
            Request::Screenshot { path, output } => {
                if self.needs_relayout {
                    self.relayout();
                }
                match self.screenshot(&path, output.as_deref(), false) {
                    Ok(()) => Reply::Ok,
                    Err(e) => Reply::Error {
                        message: format!("{e:#}"),
                    },
                }
            }
        }
    }
}

/// Whether `request` asks for a frame of the user's screens: those that only read do not, so
/// that an agent asking again and again leaves a resting screen at rest. In doubt, it does.
fn draws(request: &Request) -> bool {
    match request {
        Request::Version
        | Request::Windows
        | Request::Outputs
        | Request::Workspaces
        | Request::Agents
        | Request::AgentBus { .. }
        | Request::AgentLog { .. }
        | Request::AgentReplay { .. }
        | Request::AgentClipboard { text: None, .. }
        | Request::RecordAgentAction { .. }
        | Request::FrameStats { .. }
        | Request::Events
        | Request::Casts
        | Request::Permissions => false,
        // Mostly an agent asking for the answer again. A question or a step that comes or goes
        // asks for the frame itself, and so does what the user allowed (`op_draws`).
        Request::UserDesktop { .. } => false,
        // A picture moves the island's motion on and drops a notice whose time is over.
        Request::Screenshot { .. }
        | Request::Action { .. }
        | Request::Key { .. }
        | Request::Swipe { .. }
        | Request::PointerMotion { .. }
        | Request::PointerMove { .. }
        | Request::PointerWheel { .. }
        | Request::PointerButton { .. }
        | Request::AgentHello { .. }
        | Request::Launch { .. }
        | Request::AgentInput { .. }
        | Request::AgentAction { .. }
        | Request::AgentClose { .. }
        | Request::AgentClipboard { text: Some(_), .. }
        | Request::DebugGlass { .. }
        | Request::DebugControls { .. }
        | Request::AgentNotification { .. }
        | Request::AgentNotify { .. }
        | Request::Revoke { .. } => true,
    }
}

/// The same for what an agent does on the user's desktop once it is allowed.
pub fn op_draws(op: &UserOp) -> bool {
    match op {
        UserOp::Desktop
        | UserOp::Notifications { .. }
        | UserOp::Clipboard { text: None }
        | UserOp::A11y { touch: false, .. } => false,
        UserOp::Screenshot { .. }
        | UserOp::Action { .. }
        | UserOp::Focus { .. }
        | UserOp::Close { .. }
        | UserOp::HandOver { .. }
        | UserOp::Launch { .. }
        | UserOp::A11y { touch: true, .. }
        | UserOp::Input { .. }
        | UserOp::Clipboard { text: Some(_) } => true,
    }
}

/// Whether a process acting for agent `name`, whose screen is `own`, may make `request`.
fn agent_may(name: &str, own: Option<&str>, request: &Request) -> Result<(), String> {
    let refused = || {
        Err(format!(
            "this process acts for agent {name:?}, which cannot reach the user's desktop or \
             other agents through this socket; the agentwm MCP tools ask the user first"
        ))
    };
    match request {
        Request::Version
        | Request::Agents
        | Request::Outputs
        | Request::Windows
        | Request::Workspaces
        | Request::Permissions
        | Request::Events => Ok(()),
        // An agent may give up its own grants, never touch another's.
        Request::Revoke {
            agent: Some(agent), ..
        } if agent == name => Ok(()),
        Request::AgentHello { agent }
        | Request::AgentBus { agent }
        | Request::Launch { agent, .. }
        | Request::AgentAction { agent, .. }
        | Request::AgentClose { agent, .. }
        | Request::AgentNotify { agent, .. }
        | Request::AgentNotification { agent, .. }
        | Request::AgentClipboard { agent, .. }
        | Request::RecordAgentAction { agent, .. }
        | Request::AgentLog { agent, .. }
        | Request::AgentInput { agent, .. }
        | Request::UserDesktop { agent, .. } => {
            if agent == name {
                Ok(())
            } else {
                refused()
            }
        }
        Request::Screenshot {
            output: Some(output),
            ..
        } if Some(output.as_str()) == own => Ok(()),
        // Stopping every agent is always fine; going on again needs the user's own key.
        Request::Action { action } if action.parse::<Action>() == Ok(Action::StopAgents) => Ok(()),
        Request::Screenshot { .. }
        | Request::Action { .. }
        | Request::Swipe { .. }
        | Request::Key { .. }
        | Request::PointerMotion { .. }
        | Request::PointerMove { .. }
        | Request::PointerWheel { .. }
        | Request::PointerButton { .. }
        | Request::Revoke { .. }
        | Request::AgentReplay { .. }
        | Request::DebugGlass { .. }
        | Request::DebugControls { .. }
        | Request::FrameStats { .. }
        | Request::Casts => refused(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_sees_and_gives_up_only_its_own_grants() {
        let revoke = |agent: Option<&str>, target: Option<&str>| Request::Revoke {
            agent: agent.map(str::to_string),
            target: target.map(str::to_string),
        };
        assert!(agent_may("claude", None, &Request::Permissions).is_ok());
        assert!(agent_may("claude", None, &revoke(Some("claude"), None)).is_ok());
        assert!(agent_may("claude", None, &revoke(Some("claude"), Some("desktop"))).is_ok());
        assert!(agent_may("claude", None, &revoke(Some("codex"), None)).is_err());
        assert!(agent_may("claude", None, &revoke(None, None)).is_err());
        let replay = Request::AgentReplay {
            agent: "claude".into(),
        };
        assert!(
            agent_may("claude", None, &replay).is_err(),
            "only the user watches"
        );
        for action in ["revoke-permissions", "stop-casts"] {
            let request = Request::Action {
                action: action.into(),
            };
            assert!(agent_may("claude", None, &request).is_err(), "{action}");
        }
    }
}
