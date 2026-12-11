// A ring around a rounded rectangle, filled with one colour or a gradient.
precision highp float;

varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

uniform float scale;
uniform float width;
uniform float radius;
uniform vec4 color_from;
uniform vec4 color_to;
uniform vec2 direction;

float rounded_box(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - half_size + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 half_size = size * 0.5;
    vec2 p = v_coords * size - half_size;
    float r = radius * scale;
    float w = width * scale;
    float outer = rounded_box(p, half_size, r);
    float inner = rounded_box(p, half_size - w, max(r - w, 0.0));
    float coverage = clamp(0.5 - outer, 0.0, 1.0) * clamp(0.5 + inner, 0.0, 1.0);

    float t = clamp(dot(v_coords - 0.5, direction) + 0.5, 0.0, 1.0);
    vec4 color = mix(color_from, color_to, t) * coverage * alpha;
#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.3, 0.0, 0.2) + color * 0.8;
#endif
    gl_FragColor = color;
}
