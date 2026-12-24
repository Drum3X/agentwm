//! Liquid Glass UI's glass, carried over from github.com/bilalgursen/liquid-glass at ce60ac1
//! (MIT; its licence is in `LICENSE` here): the shader as it is, the springs and numbers the look
//! lives in, and the glass shapes its components make.
//!
//! On the web the kit paints a picture of the page under each glass itself; here the compositor
//! copies what is really on screen. So the shader is compiled with three of its reads put in
//! terms of that copy: where a pixel lies in the glass's canvas, the picture of what is behind,
//! and the picture of what surrounds the glass (the same copy).

pub mod action;
pub mod button;
pub mod controls;
pub mod counter;
pub mod date_reel;
pub mod edge;
pub mod field;
pub mod lens;
pub mod overlay;
pub mod popup;
pub mod slide;
pub mod sweep;
pub mod tabs;
pub mod tokens;
pub mod wave;

pub use action::{ActionButton, DropletMode};
pub use button::{Button, Pointer};
pub use controls::ControlSnapshot;
pub use counter::Counter;
pub use date_reel::{
    DateReel, DateReelConfig, DateReelKey, DateReelLocale, DateReelMode, DateTimeParts, HourCycle,
    MinuteStep, ReelMotion, SegmentKind, VisibleRow,
};
pub use field::{BudPlacement, Field};
pub use lens::{Blob, BlobMaterial, Frame, Kind, Lens, Refraction, Rgb, Tune, Value, cohere};
pub use overlay::{
    AccordionMotion, AccordionTile, DialogFeel, DialogMotion, SurfaceLight, SwipeDir, SwipeOutcome,
    ToastFrame, ToasterMotion,
};
pub use popup::{ContentView, Opening, Popup};
pub use slide::{SlideInput, SlideKey, SlideLayout, SlideState, SlideStep, SlideToConfirm};
pub use tabs::Tabs;
pub use tokens::{Motion, Spring};

/// The kit's fragment shader, with rust-glass's glass material in place of its own.
pub const FRAGMENT: &str = include_str!("../shaders/liquid_glass.frag");

/// A vertex shader for one quad whose corners come in as `a`, in clip space.
pub const VERTEX: &str = "#version 300 es
in vec2 a;
void main() { gl_Position = vec4(a, 0.0, 1.0); }
";

/// The shader as agentwm compiles it. Its new uniforms map a pixel of the target to a device
/// pixel of the glass's canvas (`uFragX`, `uFragY`: rows of an affine map, as WebGL's
/// `gl_FragCoord` would be on the canvas, y up) and the kit's texture coordinates (top row at
/// v = 1) of the canvas and of the picture of what surrounds it to the copy's (`uBackX`, `uBackY`,
/// `uAroundX`, `uAroundY`).
pub fn fragment() -> String {
    let added = "uniform vec3 uFragX, uFragY, uBackX, uBackY, uAroundX, uAroundY;
vec2 fragCoord() {
  vec3 p = vec3(gl_FragCoord.xy, 1.0);
  return vec2(dot(uFragX, p), dot(uFragY, p));
}
vec2 backUv(vec2 st) {
  vec3 p = vec3(st, 1.0);
  return vec2(dot(uBackX, p), dot(uBackY, p));
}
vec2 aroundUv(vec2 st) {
  vec3 p = vec3(st, 1.0);
  return vec2(dot(uAroundX, p), dot(uAroundY, p));
}
out vec4 outColor;";
    let swaps = [
        ("out vec4 outColor;", added),
        (
            "vec4 c = textureLod(uBack, st, max(lod - uBackSkip, 0.0));",
            "vec4 c = textureLod(uBack, backUv(st), max(lod - uBackSkip, 0.0));",
        ),
        (
            "vec4 c = textureLod(uAround, vec2(st.x, 1.0 - st.y), log2(max(spread * uAroundScale, 1.0)));",
            "vec4 c = textureLod(uAround, aroundUv(vec2(st.x, 1.0 - st.y)), log2(max(spread * uAroundScale, 1.0)));",
        ),
        (
            "vec2 fc = pre ? gl_FragCoord.xy * uFrostPass.y : gl_FragCoord.xy;",
            "vec2 fc = pre ? fragCoord() * uFrostPass.y : fragCoord();",
        ),
        (
            "texture(uFront, gl_FragCoord.xy / uSize)",
            "texture(uFront, fragCoord() / uSize)",
        ),
    ];
    use crate::theme::{CALM_DARK_MOST, CALM_EASE, CALM_LIGHT_LEAST};
    let calm = format!("vec3({CALM_DARK_MOST:?}, {CALM_LIGHT_LEAST:?}, {CALM_EASE:?})");
    let mut source = FRAGMENT.replacen("vec3(CALM_NUMBERS)", &calm, 1).replacen(
        "// EDGE_NUMBERS",
        &edge::numbers(),
        1,
    );
    for (from, to) in swaps {
        assert_eq!(
            source.matches(from).count(),
            1,
            "the kit's shader changed: {from}"
        );
        source = source.replacen(from, to, 1);
    }
    source
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_shader_is_the_kits_with_its_reads_put_in_terms_of_the_copy() {
        let source = super::fragment();
        assert!(source.starts_with("// Liquid Glass UI"));
        assert!(source.contains("#version 300 es"));
        assert_eq!(
            source.matches("gl_FragCoord").count(),
            2,
            "only fragCoord() and the frost picture read it"
        );
        assert!(source.contains("textureLod(uBack, backUv(st)"));
        assert!(source.contains("const float EDGE_LINE = 0.15, EDGE_PEAK = 0.34,"));
        assert!(source.contains("const vec3 CALM = vec3(0.32, 0.77, 0.03);"));
    }
}
