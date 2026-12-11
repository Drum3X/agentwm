// The window appears in small squares, in random order.
float effect_noise(vec2 cell) {
    return fract(sin(dot(cell, vec2(12.9898, 78.233))) * 43758.5453);
}

vec4 effect(vec4 color, vec2 coords, vec2 size, float progress) {
    float n = effect_noise(floor(coords * size / 6.0));
    float edge = smoothstep(n - 0.08, n, progress * 1.08);
    return color * edge;
}
