// The window is uncovered from the top down, along a soft edge.
vec4 effect(vec4 color, vec2 coords, vec2 size, float progress) {
    float soft = 24.0 / size.y;
    float edge = 1.0 - smoothstep(progress * (1.0 + soft) - soft, progress * (1.0 + soft), coords.y);
    return color * edge;
}
