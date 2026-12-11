// A soft shadow of a rounded rectangle, left out under the window itself.
precision highp float;

varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

uniform float scale;
uniform vec4 color;
uniform float sigma;
// x, y, width, height in logical pixels from the area's top-left corner.
uniform vec4 box;
uniform float radius;
uniform vec4 window;
uniform float window_radius;

float rounded_box(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - half_size + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

// Abramowitz and Stegun 7.1.27.
float erf(float x) {
    float s = sign(x);
    float a = abs(x);
    float d = 1.0 + (0.278393 + (0.230389 + 0.078108 * a * a) * a) * a;
    d *= d;
    return s - s / (d * d);
}

void main() {
    vec2 p = v_coords * size / scale;
    float d = rounded_box(p - box.xy - box.zw * 0.5, box.zw * 0.5, radius);
    float a = sigma > 0.0 ? 0.5 - 0.5 * erf(d / (sigma * 1.41421356)) : clamp(0.5 - d * scale, 0.0, 1.0);
    float dw = rounded_box(p - window.xy - window.zw * 0.5, window.zw * 0.5, window_radius);
    a *= clamp(0.5 + dw * scale, 0.0, 1.0);
    vec4 c = color * a * alpha;
#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        c = vec4(0.0, 0.3, 0.0, 0.2) + c * 0.8;
#endif
    gl_FragColor = c;
}
