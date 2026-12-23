//! Run the real compositor on the headless backend with real Wayland clients, drives it over
//! IPC and checks window geometry and the rendered pixels.
//!
//! Taken from kwm-compositor (github.com/Drum3X/kwm, 645c13d).

mod agents;
mod alt_tab;
mod benches;
mod config;
mod glass;
mod input;
mod island;
mod layouts;
mod measure;
mod permissions;
mod protocols;
mod shell;
mod support;
mod theme;
mod windows;
mod workspaces;
