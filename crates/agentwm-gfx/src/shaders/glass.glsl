// Glass over what is already drawn: `tex` holds a copy of the screen under the group, exactly
// covering `size` (logical pixels). The same model as agentwm-gfx's glass.rs.

uniform vec2 size;
uniform float scale;
uniform vec4 shape0;
uniform vec4 shape1;
uniform vec4 shape2;
uniform vec4 shape3;
uniform vec4 radii;
uniform float count;
uniform float blend;
uniform float refraction;
uniform float bezel;
uniform float frost;
uniform vec4 glass_tint;
uniform float highlight;

float group_sdf(vec2 p) {
    float d = sd_round_rect(p, shape0, radii.x);
    if (count > 1.5) d = smooth_min(d, sd_round_rect(p, shape1, radii.y), blend);
    if (count > 2.5) d = smooth_min(d, sd_round_rect(p, shape2, radii.z), blend);
    if (count > 3.5) d = smooth_min(d, sd_round_rect(p, shape3, radii.w), blend);
    return d;
}

vec2 group_normal(vec2 p) {
    float e = 0.5;
    vec2 g = vec2(
        group_sdf(p + vec2(e, 0.0)) - group_sdf(p - vec2(e, 0.0)),
        group_sdf(p + vec2(0.0, e)) - group_sdf(p - vec2(0.0, e))
    );
    float len = length(g);
    return len < 1e-6 ? vec2(0.0) : g / len;
}

vec4 behind(vec2 p) {
    vec2 at = clamp(p, vec2(0.5 / scale), size - vec2(0.5 / scale));
    return texture2D(tex, at / size);
}

vec4 frosted(vec2 p) {
    if (frost <= 0.0) {
        return behind(p);
    }
    vec4 sum = behind(p) * 2.0;
    sum += behind(p + vec2(frost, 0.0));
    sum += behind(p - vec2(frost, 0.0));
    sum += behind(p + vec2(0.0, frost));
    sum += behind(p - vec2(0.0, frost));
    float f = frost * 0.7071;
    sum += behind(p + vec2(f, f));
    sum += behind(p + vec2(-f, f));
    sum += behind(p + vec2(f, -f));
    sum += behind(p + vec2(-f, -f));
    return sum / 10.0;
}

void main() {
    vec2 p = v_coords * size;
    float d = group_sdf(p);
    float pixel = 1.0 / scale;
    float cover = clamp(0.5 - d / pixel, 0.0, 1.0);
    if (cover <= 0.0) {
        gl_FragColor = vec4(0.0);
        return;
    }
    vec2 n = group_normal(p);
    float t = clamp(1.0 + d / max(bezel, 0.001), 0.0, 1.0);
    float rim = t * t;
    vec2 pull = n * refraction * rim;
    vec2 source = p - pull;

    vec4 color = frosted(source);
    // A little colour fringing where the rim bends most, as real glass does.
    vec2 fringe = pull * 0.06;
    color.r = frosted(source + fringe).r;
    color.b = frosted(source - fringe).b;

    color = color * (1.0 - glass_tint.a) + glass_tint;

    vec2 light = normalize(vec2(-0.45, -1.0));
    float lit = max(dot(n, light), 0.0) + 0.35 * max(dot(n, -light), 0.0);
    float edge = 1.0 - smoothstep(0.0, 1.5 * pixel, -d);
    float shine = highlight * (rim * rim * lit * 0.6 + edge * (0.25 + 0.75 * lit));
    color.rgb += vec3(shine) * color.a;

    gl_FragColor = color * cover * alpha;
}
