//! `events` subscribers: connections that stay open and get a line for every change on the
//! desktop, an agent's only for its own screen. Changes are found by comparing the desktop with
//! how it was a moment before.

use std::{io::Write, os::unix::net::UnixStream, time::Duration};

use agentwm_agent::events::{Snapshot, changes};
use agentwm_ipc::{EventLine, Reply};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use crate::state::State;

/// How often the desktop is compared while someone listens.
const EVERY: Duration = Duration::from_millis(100);

pub struct Subscriber {
    stream: UnixStream,
    /// For an agent, the screen whose events it gets.
    output: Option<String>,
}

#[derive(Default)]
pub struct Events {
    subscribers: Vec<Subscriber>,
    last: Snapshot,
    /// Events not found by comparing, such as notifications, sent with the next ones.
    queued: Vec<agentwm_ipc::Event>,
}

impl State {
    /// Keeps `stream` to send events to; `agent` is the agent the connection acts for.
    pub fn subscribe(&mut self, mut stream: UnixStream, agent: Option<&str>) {
        let output = match agent {
            Some(name) => match self.agents.iter().find(|a| &*a.name == name) {
                Some(a) => Some(a.output.name()),
                None => return,
            },
            None => None,
        };
        let _ = stream.set_nonblocking(false);
        if stream.write_all(&agentwm_ipc::encode(&Reply::Ok)).is_err() {
            return;
        }
        let _ = stream.set_nonblocking(true);
        if self.events.subscribers.is_empty() {
            self.events.last = self.snapshot();
            let timer =
                self.loop_handle
                    .insert_source(Timer::from_duration(EVERY), |_, _, state| {
                        state.publish_events();
                        if state.events.subscribers.is_empty() {
                            TimeoutAction::Drop
                        } else {
                            TimeoutAction::ToDuration(EVERY)
                        }
                    });
            if let Err(e) = timer {
                tracing::warn!("cannot watch for events: {e}");
                return;
            }
        }
        self.events.subscribers.push(Subscriber { stream, output });
    }

    fn snapshot(&mut self) -> Snapshot {
        if self.needs_relayout {
            self.relayout();
        }
        let shown = self
            .workspace_info()
            .into_iter()
            .filter(|w| w.active)
            .map(|w| (w.output, w.number))
            .collect();
        Snapshot {
            windows: self.window_info(),
            shown,
        }
    }

    /// Sends what changed since the last look; a subscriber that cannot take a line is dropped.
    fn publish_events(&mut self) {
        let now = self.snapshot();
        let mut found = std::mem::take(&mut self.events.queued);
        found.extend(changes(&self.events.last, &now));
        self.events.last = now;
        if found.is_empty() {
            return;
        }
        let time_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        self.events.subscribers.retain_mut(|s| {
            found
                .iter()
                .filter(|e| s.output.as_deref().is_none_or(|o| o == e.output()))
                .all(|event| {
                    let line = EventLine {
                        time_ms,
                        event: event.clone(),
                    };
                    s.stream.write_all(&agentwm_ipc::encode(&line)).is_ok()
                })
        });
    }
}

impl State {
    /// Sends `event` to the subscribers with the next changes.
    pub fn queue_event(&mut self, event: agentwm_ipc::Event) {
        if !self.events.subscribers.is_empty() {
            self.events.queued.push(event);
        }
    }
}
