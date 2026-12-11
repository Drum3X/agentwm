//! An accessibility bus in the user's own D-Bus session, so agents can read the trees of the
//! user's windows (with permission). Only a bus agentwm started itself is switched on: one the
//! user's desktop already runs is left alone, and so is its "accessibility on" setting, which
//! lives in the user's settings there. Ours keeps that setting in memory and ends with agentwm.

use std::{
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const BUS: &str = "org.a11y.Bus";

#[derive(Default)]
pub struct UserA11y {
    child: Option<Child>,
    dir: Option<PathBuf>,
}

impl Drop for UserA11y {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn owner_pid(conn: &zbus::blocking::Connection) -> zbus::Result<Option<u32>> {
    let dbus = zbus::blocking::fdo::DBusProxy::new(conn)?;
    let name: zbus::names::BusName = BUS.try_into()?;
    if !dbus.name_has_owner(BUS.try_into()?)? {
        return Ok(None);
    }
    Ok(Some(dbus.get_connection_unix_process_id(name)?))
}

fn enable(conn: &zbus::blocking::Connection) -> zbus::Result<()> {
    let proxy = zbus::blocking::Proxy::new(
        conn,
        BUS,
        "/org/a11y/bus",
        "org.freedesktop.DBus.Properties",
    )?;
    proxy.call::<_, _, ()>(
        "Set",
        &(
            "org.a11y.Status",
            "IsEnabled",
            zbus::zvariant::Value::from(true),
        ),
    )
}

/// Starts a bus launcher, which gives up by itself when the session has a bus already, and
/// switches accessibility on in the background once the bus is ours.
pub fn start() -> UserA11y {
    let mut out = UserA11y::default();
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return out;
    }
    let Some(launcher) = crate::agents::a11y_launcher() else {
        tracing::warn!("no at-spi-bus-launcher: agents cannot read your windows' trees");
        return out;
    };
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) else {
        return out;
    };
    let dir = runtime.join(format!("agentwm-{}-a11y", std::process::id()));
    if std::fs::create_dir_all(&dir).is_err() {
        return out;
    }
    let mut cmd = Command::new(&launcher);
    cmd.env("GSETTINGS_BACKEND", "memory")
        .env("ATSPI_DBUS_IMPLEMENTATION", "dbus-daemon")
        .env("XDG_RUNTIME_DIR", &dir)
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null());
    // SAFETY: prctl is async-signal-safe. It ends the launcher with agentwm, even a killed one,
    // so no bus of ours outlives it in the user's session.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            tracing::warn!("cannot start {}: {e}", launcher.display());
            return out;
        }
    };
    let pid = child.id();
    out.child = Some(child);
    out.dir = Some(dir);
    std::thread::spawn(move || {
        let run = || -> anyhow::Result<()> {
            let conn = zbus::blocking::Connection::session()?;
            let start = Instant::now();
            loop {
                match owner_pid(&conn)? {
                    Some(owner) if owner == pid => break,
                    Some(_) if start.elapsed() > Duration::from_secs(1) => {
                        tracing::info!("your session runs its own accessibility bus; left alone");
                        return Ok(());
                    }
                    _ if start.elapsed() > Duration::from_secs(5) => {
                        anyhow::bail!("the accessibility bus did not come up")
                    }
                    _ => std::thread::sleep(Duration::from_millis(50)),
                }
            }
            enable(&conn)?;
            tracing::info!("accessibility is on in your session while agentwm runs");
            Ok(())
        };
        if let Err(e) = run() {
            tracing::warn!("accessibility for your windows: {e:#}");
        }
    });
    out
}
