//! Who is on the other end of an IPC connection: the user, or one of the agents.
//!
//! Every process of the user can reach the socket, so a request alone says nothing about who
//! sent it. A connection counts as an agent's when its process, or one of its parents, is a
//! program that agent started, that agent's D-Bus daemon, or the MCP client the agent's
//! `agentwm mcp` runs under (so the shell commands of that client count too), or when it
//! carries `AGENTWM_AGENT` in its environment. This holds against an agent that errs or is
//! talked into something; a program written to escape it is outside what agentwm guards
//! against (docs/ROADMAP.md 3.3).

use std::os::unix::{io::AsRawFd, net::UnixStream};

/// A process, told apart from a later one that reuses its pid by when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Proc {
    pub pid: u32,
    start: u64,
}

impl Proc {
    pub fn of(pid: u32) -> Option<Proc> {
        let (_, start) = stat(pid)?;
        Some(Proc { pid, start })
    }

    pub fn alive(&self) -> bool {
        Proc::of(self.pid) == Some(*self)
    }

    pub fn parent(&self) -> Option<Proc> {
        let (ppid, _) = stat(self.pid)?;
        Proc::of(ppid)
    }
}

/// The parent pid and start time from /proc/<pid>/stat.
fn stat(pid: u32) -> Option<(u32, u64)> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name may hold spaces and parentheses; the fields after it do not.
    let rest = &text[text.rfind(')')? + 2..];
    let fields: Vec<&str> = rest.split(' ').collect();
    // Fields 4 and 22 of stat(5), counted after pid and comm.
    Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
}

pub fn peer_pid(stream: &UnixStream) -> Option<u32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: cred and len are valid for writes of the sizes given.
    let ok = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &mut len,
        )
    } == 0;
    (ok && cred.pid > 0).then_some(cred.pid as u32)
}

/// The agent named in a process's environment.
fn agent_in_environment(pid: u32) -> Option<String> {
    let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    env.split(|b| *b == 0).find_map(|var| {
        let value = var.strip_prefix(b"AGENTWM_AGENT=")?;
        Some(String::from_utf8_lossy(value).into_owned())
    })
}

/// The agent a process belongs to, given the processes each agent owns.
pub fn agent_of<'a>(
    pid: u32,
    owned: impl Fn(&Proc) -> Option<&'a str>,
    names: &[&'a str],
) -> Option<String> {
    if let Some(name) = agent_in_environment(pid) {
        // A name that is no agent still marks the caller as one: it gets nothing of the user's.
        return Some(
            names
                .iter()
                .find(|n| **n == name)
                .map_or(name, |n| n.to_string()),
        );
    }
    let mut next = Proc::of(pid);
    // Process trees are shallow; the bound only stops a loop on a racing pid reuse.
    for _ in 0..64 {
        let proc = next?;
        if let Some(name) = owned(&proc) {
            return Some(name.to_string());
        }
        if proc.pid <= 1 {
            return None;
        }
        next = proc.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_has_a_parent_and_a_stable_identity() {
        let me = Proc::of(std::process::id()).unwrap();
        assert!(me.alive());
        assert_eq!(Proc::of(me.pid), Some(me));
        assert_eq!(
            me.parent().unwrap().pid,
            std::os::unix::process::parent_id()
        );
    }

    #[test]
    fn a_child_belongs_to_whoever_owns_a_parent() {
        let child = std::process::Command::new("sleep")
            .arg("5")
            .env_remove("AGENTWM_AGENT")
            .spawn()
            .unwrap();
        let me = Proc::of(std::process::id()).unwrap();
        let found = agent_of(child.id(), |p| (*p == me).then_some("claude"), &["claude"]);
        let nobody = agent_of(child.id(), |_| None, &["claude"]);
        let mut child = child;
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(found.as_deref(), Some("claude"));
        assert_eq!(nobody, None);
    }

    #[test]
    fn the_environment_marks_an_agent_program() {
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .env("AGENTWM_AGENT", "codex")
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let found = agent_of(child.id(), |_| None, &["claude"]);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(found.as_deref(), Some("codex"));
    }

    #[test]
    fn peers_of_a_socket_pair_are_this_process() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_pid(&a), Some(std::process::id()));
    }
}
