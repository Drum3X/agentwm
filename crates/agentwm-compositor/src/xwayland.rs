//! X11 programs through xwayland-satellite, started on demand: agentwm opens the X11 display
//! sockets itself and sets DISPLAY; when the first X11 program connects, it starts
//! xwayland-satellite with those sockets, and starts it again the next time if it exits.
//!
//! Adapted from niri's src/utils/xwayland (https://github.com/YaLTeR/niri, commit 531038d,
//! GPL-3.0-or-later), which in turn follows Mutter.

use std::{
    os::{
        fd::{AsRawFd, BorrowedFd, OwnedFd},
        unix::{net::UnixListener, process::CommandExt},
    },
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use anyhow::{Context, anyhow, ensure};
use smithay::reexports::{
    calloop::{Interest, Mode, PostAction, RegistrationToken, channel, generic::Generic},
    rustix::{
        self,
        fs::{OFlags, lstat, mkdir, unlink},
        io::{Errno, FdFlags, fcntl_setfd},
        process::{getpid, getuid},
    },
};

use crate::state::State;

const X11_DIR: &str = "/tmp/.X11-unix";

pub struct Satellite {
    pub display_name: String,
    path: PathBuf,
    /// The Wayland socket it connects through: the user's, or an agent's.
    wayland_socket: std::ffi::OsString,
    abstract_fd: OwnedFd,
    unix_fd: OwnedFd,
    tokens: Vec<RegistrationToken>,
    exited: channel::Sender<()>,
    /// Process id of the running xwayland-satellite, 0 when none runs.
    pid: Arc<AtomicU32>,
    _guards: [Unlink; 2],
}

impl Satellite {
    /// Whether a process is the running xwayland-satellite, whose windows belong to X11
    /// programs.
    pub fn is(&self, pid: i32) -> bool {
        pid > 0 && self.pid.load(Ordering::Relaxed) == pid as u32
    }
}

struct Unlink(String);

impl Drop for Unlink {
    fn drop(&mut self) {
        let _ = unlink(&self.0);
    }
}

/// The xwayland-satellite to run: from the config, then $AGENTWM_XWAYLAND_SATELLITE, then the one
/// the Nix package was built with, then whatever is on PATH.
pub fn satellite_path(config: Option<&str>) -> PathBuf {
    config
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("AGENTWM_XWAYLAND_SATELLITE").map(PathBuf::from))
        .or_else(|| option_env!("AGENTWM_XWAYLAND_SATELLITE").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("xwayland-satellite"))
}

fn supports_on_demand(path: &PathBuf) -> bool {
    let status = Command::new(path)
        .args([":0", "--test-listenfd-support"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("DISPLAY")
        .status();
    match status {
        Ok(s) if s.success() => true,
        Ok(_) => {
            tracing::warn!(
                ?path,
                "xwayland-satellite is too old (0.6 or later is needed)"
            );
            false
        }
        Err(e) => {
            tracing::warn!(
                ?path,
                "X11 programs will not open: cannot run xwayland-satellite: {e}"
            );
            false
        }
    }
}

fn ensure_x11_dir() -> anyhow::Result<()> {
    match mkdir(X11_DIR, 0o1777.into()) {
        Ok(()) => Ok(()),
        Err(Errno::EXIST) => {
            let dir = lstat(X11_DIR).context("checking /tmp/.X11-unix")?;
            let tmp = lstat("/tmp").context("checking /tmp")?;
            ensure!(
                dir.st_uid == tmp.st_uid || dir.st_uid == getuid().as_raw(),
                "/tmp/.X11-unix has the wrong owner"
            );
            ensure!(
                dir.st_mode & 0o1022 == 0o1022,
                "/tmp/.X11-unix is not writable or lacks the sticky bit"
            );
            Ok(())
        }
        Err(e) => Err(e).context("creating /tmp/.X11-unix"),
    }
}

/// Takes the first free X11 display number and binds its sockets.
fn open_display() -> anyhow::Result<(u32, OwnedFd, OwnedFd, [Unlink; 2])> {
    use std::os::{linux::net::SocketAddrExt, unix::net::SocketAddr};
    ensure_x11_dir()?;
    for n in 0..50u32 {
        let lock = format!("/tmp/.X{n}-lock");
        let flags = OFlags::WRONLY | OFlags::CLOEXEC | OFlags::CREATE | OFlags::EXCL;
        let Ok(fd) = rustix::fs::open(&lock, flags, 0o444.into()) else {
            continue;
        };
        let lock_guard = Unlink(lock);
        rustix::io::write(
            &fd,
            format!("{:>10}\n", getpid().as_raw_nonzero()).as_bytes(),
        )
        .context("writing the X11 lock file")?;
        drop(fd);
        let name = format!("{X11_DIR}/X{n}");
        let Ok(abstract_listener) =
            UnixListener::bind_addr(&SocketAddr::from_abstract_name(&name).expect("short name"))
        else {
            continue;
        };
        let _ = unlink(&name);
        let Ok(unix_listener) = UnixListener::bind(&name) else {
            continue;
        };
        return Ok((
            n,
            OwnedFd::from(abstract_listener),
            OwnedFd::from(unix_listener),
            [lock_guard, Unlink(name)],
        ));
    }
    Err(anyhow!("no free X11 display among :0 to :49"))
}

/// Drops connections xwayland-satellite could not take, so a failed start does not make the
/// socket wake agentwm in a loop.
fn clear_pending(fd: OwnedFd) -> OwnedFd {
    let listener = UnixListener::from(fd);
    if listener.set_nonblocking(true).is_ok() {
        while listener.accept().is_ok() {}
        let _ = listener.set_nonblocking(false);
    }
    OwnedFd::from(listener)
}

impl State {
    /// Opens the user's X11 display and sets DISPLAY, if xwayland-satellite can run.
    pub fn setup_xwayland(&mut self) {
        if self.config.xwayland.off {
            return;
        }
        let path = satellite_path(self.config.xwayland.path.as_deref());
        if !supports_on_demand(&path) {
            return;
        }
        self.xwayland_path = Some(path);
        self.satellite = self.open_satellite(None, self.socket_name.clone());
        self.watch_x11_sockets(None);
    }

    /// Opens an X11 display of an agent's own, if the user's could be opened.
    pub fn setup_agent_xwayland(&mut self, agent: usize) {
        let socket = self.agents[agent].socket_name.clone();
        self.agents[agent].satellite = self.open_satellite(Some(agent), socket);
        self.watch_x11_sockets(Some(agent));
    }

    /// `owner` is the agent the display is for, `None` for the user's.
    fn open_satellite(
        &mut self,
        owner: Option<usize>,
        wayland_socket: std::ffi::OsString,
    ) -> Option<Satellite> {
        let path = self.xwayland_path.clone()?;
        let (n, abstract_fd, unix_fd, guards) = match open_display() {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("X11 programs will not open: {e:#}");
                return None;
            }
        };
        let (exited, rx) = channel::channel();
        if let Err(e) = self.loop_handle.insert_source(rx, move |event, _, state| {
            if let channel::Event::Msg(()) = event {
                state.watch_x11_sockets(owner);
            }
        }) {
            tracing::warn!("X11 programs will not open: {e}");
            return None;
        }
        let display_name = format!(":{n}");
        tracing::info!(
            display = display_name,
            ?path,
            ?wayland_socket,
            "X11 programs start xwayland-satellite"
        );
        Some(Satellite {
            display_name,
            path,
            wayland_socket,
            abstract_fd,
            unix_fd,
            tokens: Vec::new(),
            exited,
            pid: Arc::default(),
            _guards: guards,
        })
    }

    fn satellite_mut(&mut self, owner: Option<usize>) -> Option<&mut Satellite> {
        match owner {
            None => self.satellite.as_mut(),
            Some(i) => self.agents.get_mut(i)?.satellite.as_mut(),
        }
    }

    /// Whether a process is one of the running xwayland-satellites.
    pub fn is_satellite(&self, pid: i32) -> bool {
        self.satellite.iter().any(|s| s.is(pid))
            || self
                .agents
                .iter()
                .any(|a| a.satellite.as_ref().is_some_and(|s| s.is(pid)))
    }

    /// Waits for an X11 program to connect, then starts xwayland-satellite.
    fn watch_x11_sockets(&mut self, owner: Option<usize>) {
        let handle = self.loop_handle.clone();
        let Some(sat) = self.satellite_mut(owner) else {
            return;
        };
        for token in sat.tokens.drain(..) {
            handle.remove(token);
        }
        let fds = [&sat.abstract_fd, &sat.unix_fd]
            .map(|fd| clear_pending(fd.try_clone().expect("duplicating the X11 socket")));
        for fd in fds {
            let source = Generic::new(fd, Interest::READ, Mode::Level);
            match handle.insert_source(source, move |_, _, state| {
                state.start_satellite(owner);
                Ok(PostAction::Remove)
            }) {
                Ok(token) => sat.tokens.push(token),
                Err(e) => tracing::warn!("cannot watch the X11 socket: {e}"),
            }
        }
    }

    fn start_satellite(&mut self, owner: Option<usize>) {
        let handle = self.loop_handle.clone();
        let Some(sat) = self.satellite_mut(owner) else {
            return;
        };
        for token in sat.tokens.drain(..) {
            handle.remove(token);
        }
        tracing::debug!("an X11 program connected; starting xwayland-satellite");
        let fds = [&sat.unix_fd, &sat.abstract_fd]
            .map(|fd| fd.try_clone().expect("duplicating the X11 socket"));
        let raw = fds.each_ref().map(|fd| fd.as_raw_fd());
        let mut cmd = Command::new(&sat.path);
        cmd.arg(&sat.display_name)
            .args([
                "-listenfd",
                &raw[0].to_string(),
                "-listenfd",
                &raw[1].to_string(),
            ])
            .env("WAYLAND_DISPLAY", &sat.wayland_socket)
            .env_remove("DISPLAY")
            .env_remove("RUST_BACKTRACE")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: only clears close-on-exec on descriptors that stay open until spawn returns.
        unsafe {
            cmd.pre_exec(move || {
                for fd in raw {
                    fcntl_setfd(BorrowedFd::borrow_raw(fd), FdFlags::empty())?;
                }
                Ok(())
            });
        }
        let exited = sat.exited.clone();
        let path = sat.path.clone();
        let pid = sat.pid.clone();
        // Spawning and waiting take a while, so a thread does it.
        let spawned = std::thread::Builder::new()
            .name("xwayland-satellite".into())
            .spawn(move || {
                match cmd.spawn() {
                    Ok(mut child) => {
                        drop(fds);
                        pid.store(child.id(), Ordering::Relaxed);
                        let status = child.wait();
                        pid.store(0, Ordering::Relaxed);
                        match status {
                            Ok(status) => {
                                tracing::warn!("xwayland-satellite exited: {status}")
                            }
                            Err(e) => tracing::warn!("waiting for xwayland-satellite: {e}"),
                        }
                    }
                    Err(e) => tracing::warn!(?path, "cannot start xwayland-satellite: {e}"),
                }
                let _ = exited.send(());
            });
        if let Err(e) = spawned {
            tracing::warn!("cannot start xwayland-satellite: {e}");
            let _ = sat.exited.send(());
        }
    }
}
