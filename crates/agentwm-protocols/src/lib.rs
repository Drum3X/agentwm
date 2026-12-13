//! agentwm's own Wayland protocols: `agentwm-glass-v1`, glass under a program's surface.
//! `server` gives the compositor's side, `client` a program's.

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    unused_imports,
    missing_docs
)]
#![allow(clippy::all)]

#[cfg(feature = "server")]
pub mod server {
    use wayland_server;
    use wayland_server::protocol::*;

    pub mod __interfaces {
        use wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/agentwm-glass-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("protocols/agentwm-glass-v1.xml");
}

#[cfg(feature = "client")]
pub mod client {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/agentwm-glass-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocols/agentwm-glass-v1.xml");
}
