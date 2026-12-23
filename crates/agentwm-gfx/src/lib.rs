//! What agentwm and its shell draw alike: rounded shapes that melt into one another when they
//! come close, and the glass they are made of. The shapes are signed distance fields: a shader
//! asks how far a pixel is from the edge, which gives smooth edges at any size and lets two
//! shapes blend into one body with a neck between them, like drops of water.
//!
//! The Rust functions here are the same as the GLSL ones in `shaders/`, so tests and hit testing
//! see exactly what is drawn. Neither knows anything about Wayland or a renderer.
//!
//! The way the glass bends what is behind it follows the idea of bilalgursen/liquid-glass
//! (github.com/bilalgursen/liquid-glass, MIT), a WebGL kit; the code is this project's own.

pub mod accent;
pub mod design;
pub mod glass;
pub mod jelly;
pub mod liquid;
pub mod sdf;
pub mod theme;
pub mod tint;

pub use glass::Glass;
pub use sdf::{Group, MAX_SHAPES, Rect, Shape};

/// GLSL ES 1.00 functions for the shapes, to be put into a fragment shader.
pub const SDF_GLSL: &str = include_str!("shaders/sdf.glsl");
/// The glass fragment shader body; it needs [`SDF_GLSL`] before it and smithay's texture
/// shader head (`tex`, `v_coords`, `alpha`).
pub const GLASS_GLSL: &str = include_str!("shaders/glass.glsl");
