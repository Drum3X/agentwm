// The window comes out of large blocks that get finer.
vec4 effect(vec4 color, vec2 coords, vec2 size, float progress) {
    float cells = mix(6.0, max(size.x, size.y), progress * progress * progress);
    vec2 grid = size / max(size.x, size.y) * cells;
    vec2 at = (floor(coords * grid) + 0.5) / grid;
    return sample_at(at) * smoothstep(0.0, 0.3, progress);
}
