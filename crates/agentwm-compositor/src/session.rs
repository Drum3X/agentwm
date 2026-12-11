//! agentwm as a login session (`agentwm --session`, started by `agentwm-session` through
//! the agentwm.service user unit): tells D-Bus and systemd where the display is, so portals
//! and other activated programs find it, says it is ready, starts the session's programs,
//! and takes the display back out of systemd's environment when it ends.
//!
//! `announce` is adapted from kwm-compositor's session.rs (github.com/Drum3X/kwm, 645c13d).

use std::collections::HashMap;

/// Tells programs started from now on by D-Bus and systemd where the display is.
pub fn announce(vars: &[(&str, String)]) -> zbus::Result<()> {
    let conn = zbus::blocking::Connection::session()?;
    let map: HashMap<&str, &str> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "UpdateActivationEnvironment",
        &(map,),
    )?;
    let list: Vec<String> = vars.iter().map(|(k, v)| format!("{k}={v}")).collect();
    conn.call_method(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        Some("org.freedesktop.systemd1.Manager"),
        "SetEnvironment",
        &(list,),
    )?;
    Ok(())
}

/// Takes the display back out of systemd's environment, so programs started after the
/// session ended do not look for it.
pub fn withdraw(names: &[&str]) {
    let run = || -> zbus::Result<()> {
        let conn = zbus::blocking::Connection::session()?;
        conn.call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "UnsetEnvironment",
            &(names,),
        )?;
        Ok(())
    };
    if let Err(e) = run() {
        tracing::warn!("cannot take the display out of systemd's environment: {e}");
    }
}

/// Tells systemd the unit is ready (sd_notify READY=1), when it runs as a notify unit.
pub fn notify_ready() {
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return;
    };
    let send = || -> std::io::Result<()> {
        use std::os::{linux::net::SocketAddrExt, unix::net::SocketAddr};
        let socket = std::os::unix::net::UnixDatagram::unbound()?;
        let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str());
        let addr = match bytes.strip_prefix(b"@") {
            Some(name) => SocketAddr::from_abstract_name(name)?,
            None => SocketAddr::from_pathname(&path)?,
        };
        socket.send_to_addr(b"READY=1", &addr)?;
        Ok(())
    };
    if let Err(e) = send() {
        tracing::warn!("cannot tell systemd agentwm is ready: {e}");
    }
}

/// The variables a session announces.
pub fn variables(
    socket_name: &std::ffi::OsStr,
    ipc: &std::path::Path,
) -> Vec<(&'static str, String)> {
    let mut vars = vec![
        (
            "WAYLAND_DISPLAY",
            socket_name.to_string_lossy().into_owned(),
        ),
        ("XDG_SESSION_TYPE", "wayland".to_string()),
        (
            "XDG_CURRENT_DESKTOP",
            std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "agentwm".into()),
        ),
        (agentwm_ipc::SOCKET_ENV, ipc.display().to_string()),
    ];
    vars.retain(|(_, v)| !v.is_empty());
    vars
}
