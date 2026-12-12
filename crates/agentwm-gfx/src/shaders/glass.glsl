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
uniform float thickness;
uniform float bezel;
uniform float ior;
uniform float dispersion;
uniform float frost;
uniform float saturation;
uniform vec4 glass_tint;
uniform float highlight;
uniform vec2 light;
uniform float shadow;
uniform float shadow_radius;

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

float rim_height(float x) {
    x = clamp(x, 0.0, 1.0);
    return pow(max(1.0 - pow(1.0 - x, 4.0), 0.0), 0.25);
}

// How far inward light under the rim comes from (see Glass::shift).
float shift(float d, float n) {
    float b = max(bezel, 0.001);
    float x = -d / b;
    if (x <= 0.0 || x >= 1.0 || thickness <= 0.0) {
        return 0.0;
    }
    float e = 0.001;
    float slope = thickness * (rim_height(x + e) - rim_height(x - e)) / (2.0 * e) / b;
    float incidence = atan(slope);
    float refracted = asin(sin(incidence) / n);
    return thickness * rim_height(x) * tan(incidence - refracted);
}

vec4 behind(vec2 p) {
    vec2 at = clamp(p, vec2(0.5 / scale), size - vec2(0.5 / scale));
    return texture2D(tex, at / size);
}

vec4 frosted(vec2 p) {
    if (frost <= 0.0) {
        return behind(p);
    }
    // A disc of samples, closer ones weighing more.
    vec4 sum = behind(p) * 2.0;
    float total = 2.0;
    for (int i = 0; i < 12; i++) {
        float a = float(i) * 2.39996;
        float r = sqrt((float(i) + 0.5) / 12.0);
        vec2 o = vec2(cos(a), sin(a)) * r * frost;
        float w = 1.0 - 0.5 * r;
        sum += behind(p + o) * w;
        total += w;
    }
    return sum / total;
}

void main() {
    vec2 p = v_coords * size;
    float d = group_sdf(p);
    float pixel = 1.0 / scale;
    float cover = clamp(0.5 - d / pixel, 0.0, 1.0);

    // Outside the glass: its shadow, lower than it, as from light above.
    float lift = shadow_radius * 0.35;
    float ds = group_sdf(p - vec2(0.0, lift));
    float shade = shadow * exp(-max(ds, 0.0) * max(ds, 0.0) / max(shadow_radius * shadow_radius * 0.5, 1e-3));
    vec4 under = vec4(0.0, 0.0, 0.0, shade * (1.0 - cover));
    if (cover <= 0.0) {
        gl_FragColor = under * alpha;
        return;
    }

    vec2 n = group_normal(p);
    vec2 src_g = p - n * shift(d, ior);
    vec4 color = frosted(src_g);
    if (dispersion > 0.0) {
        color.r = frosted(p - n * shift(d, ior - dispersion)).r;
        color.b = frosted(p - n * shift(d, ior + dispersion)).b;
    }

    float luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
    color.rgb = clamp(mix(vec3(luma), color.rgb, saturation), 0.0, 1.0) * color.a;
    color = color * (1.0 - glass_tint.a) + glass_tint;

    // Light on the rim: brightest where the edge faces the light, and on the opposite edge
    // where it leaves the glass; a thin line along the very edge.
    float depth = -d;
    float facing = dot(n, light);
    float lit = pow(max(facing, 0.0), 1.5) + 0.45 * pow(max(-facing, 0.0), 1.5);
    float band = exp(-depth / max(1.2 * pixel + bezel * 0.18, 1e-3));
    float line = 1.0 - smoothstep(0.0, 1.25 * pixel, depth);
    float shine = highlight * (band * lit * 0.85 + line * (0.18 + 0.6 * lit));
    color.rgb += vec3(shine) * color.a;

    gl_FragColor = (color * cover + under) * alpha;
}
