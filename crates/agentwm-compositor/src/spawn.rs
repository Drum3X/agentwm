use std::{os::unix::process::CommandExt, process::Command};

use crate::state::State;

/// Starts a program in its own process group, so it survives the compositor's terminal, with
/// its environment set up by `configure`; a thread reaps it when it exits. Returns its pid.
pub fn spawn(argv: &[String], configure: impl FnOnce(&mut Command)) -> Result<u32, String> {
    let Some((program, args)) = argv.split_first() else {
        return Err("no program given".into());
    };
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .process_group(0);
    configure(&mut cmd);
    match cmd.spawn() {
        Ok(mut child) => {
            let pid = child.id();
            let name = program.clone();
            std::thread::spawn(move || match child.wait() {
                Ok(status) if !status.success() => {
                    tracing::debug!("{name} exited with {status}")
                }
                Err(e) => tracing::warn!("waiting for {name}: {e}"),
                _ => {}
            });
            Ok(pid)
        }
        Err(e) => Err(format!("cannot start {program}: {e}")),
    }
}

impl State {
    /// Starts a program as a client of this compositor, on the user's screens.
    pub fn spawn(&self, argv: &[String]) {
        let started = spawn(argv, |cmd| {
            cmd.env("WAYLAND_DISPLAY", &self.socket_name)
                .env(agentwm_ipc::SOCKET_ENV, &self.ipc_path)
                .envs(
                    self.satellite
                        .as_ref()
                        .map(|s| ("DISPLAY", s.display_name.as_str())),
                );
        });
        if let Err(e) = started {
            tracing::warn!("{e}");
        }
    }
}
