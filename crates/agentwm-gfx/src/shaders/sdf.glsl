// The same functions as agentwm-gfx's sdf.rs.

float sd_round_rect(vec2 p, vec4 rect, float radius) {
    vec2 half_size = rect.zw * 0.5;
    float r = clamp(radius, 0.0, min(half_size.x, half_size.y));
    vec2 q = abs(p - (rect.xy + half_size)) - half_size + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float smooth_min(float a, float b, float k) {
    if (k <= 0.0) {
        return min(a, b);
    }
    float h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}
