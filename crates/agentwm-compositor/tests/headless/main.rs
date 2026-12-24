//! Run the real compositor on the headless backend with real Wayland clients, drives it over
//! IPC and checks window geometry and the rendered pixels.
//!
//! Taken from kwm-compositor (github.com/Drum3X/kwm, 645c13d).

mod agent_keys;
mod agents;
mod alt_tab;
#[cfg(feature = "glass")]
mod benches;
mod config;
#[cfg(feature = "glass")]
mod glass;
#[cfg(feature = "glass")]
mod glass_edge;
#[cfg(feature = "glass")]
mod glass_support;
mod input;
#[cfg(feature = "glass")]
mod island;
#[cfg(feature = "glass")]
mod island_input;
mod layouts;
mod measure;
mod permissions;
mod protocols;
mod question_keys;
mod refusals;
#[cfg(feature = "glass")]
mod secondary;
#[cfg(feature = "glass")]
mod share;
#[cfg(feature = "glass")]
mod shell;
mod support;
#[cfg(feature = "glass")]
mod theme;
mod tickets;
mod window_only;
mod windows;
mod workspaces;
