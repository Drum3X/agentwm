//! The user's desktop notifications: the ones programs send, read off the session bus as a
//! monitor so any notification server works, kept for agents allowed to read them; and the
//! ones agents send, which go to the user's notification server.

use std::collections::{HashMap, VecDeque};

use agentwm_ipc::{Event, NotificationInfo};
use smithay::reexports::calloop::channel::{Event as ChannelEvent, channel};
use zbus::zvariant::OwnedValue;

use crate::state::State;

/// Notifications kept for agents.
const KEEP: usize = 50;

const MATCH: &str = "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";

type Notify = (
    String,
    u32,
    String,
    String,
    String,
    Vec<String>,
    HashMap<String, OwnedValue>,
    i32,
);

#[derive(Default)]
pub struct Notifications {
    pub kept: VecDeque<NotificationInfo>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl State {
    /// Starts listening for notifications on the session bus, when there is one.
    pub fn watch_notifications(&mut self) {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            return;
        }
        let (tx, rx) = channel::<NotificationInfo>();
        let inserted = self.loop_handle.insert_source(rx, |event, _, state| {
            if let ChannelEvent::Msg(n) = event {
                state.notification_seen(n);
            }
        });
        if let Err(e) = inserted {
            tracing::warn!("cannot listen for notifications: {e}");
            return;
        }
        std::thread::spawn(move || {
            if let Err(e) = monitor(tx) {
                tracing::warn!("cannot listen for notifications: {e}");
            }
        });
    }

    fn notification_seen(&mut self, n: NotificationInfo) {
        let kept = &mut self.notifications.kept;
        kept.push_back(n.clone());
        while kept.len() > KEEP {
            kept.pop_front();
        }
        self.queue_event(Event::Notification { notification: n });
    }

    /// The latest `limit` notifications, oldest first.
    pub fn latest_notifications(&self, limit: usize) -> Vec<NotificationInfo> {
        let kept = &self.notifications.kept;
        kept.iter()
            .skip(kept.len().saturating_sub(limit))
            .cloned()
            .collect()
    }

    /// Sends a notification from `agent` to the user's notification server, without waiting.
    pub fn send_agent_notification(&self, agent: &str, summary: String, body: String) {
        let app = format!("agentwm: {agent}");
        std::thread::spawn(move || {
            let sent = zbus::blocking::Connection::session().and_then(|conn| {
                conn.call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        app.as_str(),
                        0u32,
                        "",
                        summary.as_str(),
                        body.as_str(),
                        Vec::<String>::new(),
                        HashMap::<String, zbus::zvariant::Value>::new(),
                        -1i32,
                    ),
                )
            });
            if let Err(e) = sent {
                tracing::warn!("cannot send an agent's notification: {e}");
            }
        });
    }
}

/// Watches the session bus for notifications until it goes away.
fn monitor(tx: smithay::reexports::calloop::channel::Sender<NotificationInfo>) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::session()?;
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus.Monitoring"),
        "BecomeMonitor",
        &(vec![MATCH], 0u32),
    )?;
    for message in zbus::blocking::MessageIterator::from(&conn) {
        let message = message?;
        let header = message.header();
        if header.member().map(|m| m.as_str()) != Some("Notify") {
            continue;
        }
        let Ok((app, _, _, summary, body, ..)) = message.body().deserialize::<Notify>() else {
            continue;
        };
        let n = NotificationInfo {
            time_ms: now_ms(),
            app,
            summary,
            body,
        };
        if tx.send(n).is_err() {
            break;
        }
    }
    Ok(())
}
