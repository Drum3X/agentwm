use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
};

use crate::state::State;

/// Starts a program in a session of its own, away from the compositor's terminal, with its
/// environment set up by `configure` and in the home folder, as a login session starts
/// programs; a thread reaps it when it exits. Returns its pid.
///
/// Without the new session some programs (Kate, for one) see the terminal, start themselves
/// again detached and exit, so the pid returned here would never own a window.
pub fn spawn(argv: &[String], configure: impl FnOnce(&mut Command)) -> Result<u32, String> {
    let Some((program, args)) = argv.split_first() else {
        return Err("no program given".into());
    };
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .stdin(Stdio::null());
    if let Some(home) = std::env::var_os("HOME").filter(|h| std::path::Path::new(h).is_dir()) {
        cmd.current_dir(home);
    }
    // SAFETY: setsid is async-signal-safe and touches no memory.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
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
            let (cursor_theme, cursor_size) = crate::cursor::theme_and_size(&self.config.cursor);
            cmd.env("WAYLAND_DISPLAY", &self.socket_name)
                .env("XCURSOR_THEME", cursor_theme)
                .env("XCURSOR_SIZE", cursor_size.to_string())
                .env(agentwm_ipc::SOCKET_ENV, &self.ipc_path)
                .envs(
                    self.satellite
                        .as_ref()
                        .map(|s| ("DISPLAY", s.display_name.as_str())),
                );
            // NixOS turns accessibility off for every program unless at-spi is enabled
            // system-wide; agents reading the user's windows need it on.
            if self.config.agents.user_accessibility {
                for var in agentwm_agent::access::ENV_REMOVED {
                    cmd.env_remove(var);
                }
                cmd.envs(agentwm_agent::access::ENV.iter().copied());
            }
        });
        if let Err(e) = started {
            tracing::warn!("{e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_start_in_their_own_session_without_a_terminal() {
        let out = std::env::temp_dir().join(format!("agentwm-spawn-test-{}", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let pid = spawn(
            &[
                "sh".into(),
                "-c".into(),
                format!(
                    "(cat /proc/self/stat; pwd) > {}.tmp; mv {0}.tmp {0}",
                    out.display()
                ),
            ],
            |_| {},
        )
        .unwrap();
        let start = std::time::Instant::now();
        while !out.exists() {
            assert!(start.elapsed().as_secs() < 10, "the program never ran");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let stat = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        let (stat, cwd) = stat.split_once('\n').unwrap();
        assert_eq!(
            std::path::Path::new(cwd.trim()).canonicalize().unwrap(),
            std::path::Path::new(&std::env::var("HOME").unwrap())
                .canonicalize()
                .unwrap(),
            "not started in the home folder"
        );
        let fields: Vec<&str> = stat.rsplit_once(") ").unwrap().1.split(' ').collect();
        let (pgid, session, tty) = (fields[2], fields[3], fields[4]);
        assert_eq!(session, pid.to_string(), "not a session leader");
        assert_eq!(pgid, pid.to_string(), "not a process group leader");
        assert_eq!(tty, "0", "still has a controlling terminal");
    }
}
