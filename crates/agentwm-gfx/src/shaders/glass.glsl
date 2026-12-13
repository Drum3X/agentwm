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
uniform float curve;
uniform float lobe;
uniform float lobe_width;
uniform float dispersion;
uniform float frost;
uniform float saturation;
uniform vec4 glass_tint;
uniform float highlight;
uniform float sheen;
uniform float rim;
uniform vec2 light;
// Which way light leaves the glass: down, turned as far as the light has turned from its own angle.
uniform vec2 down;
uniform float shadow;
uniform float shadow_radius;
uniform float glow;
uniform float fixed_tint;
// The eased colour under each shape, read back by the compositor; w is 0 until there is one.
uniform vec4 backdrop0;
uniform vec4 backdrop1;
uniform vec4 backdrop2;
uniform vec4 backdrop3;
// Where a point of the glass, 0 to 1 across it, lies in the copy (turned on a rotated screen).
uniform vec3 tex_x;
uniform vec3 tex_y;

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

// How far inward light comes from (see Glass::shift); `k` scales it, for the colours. `upright`
// is how much the edge faces up or down: a lens bends back only along its long sides.
float shift(float d, float k, float upright, float bend) {
    float depth = -d;
    if (depth < 0.0) {
        return 0.0;
    }
    float x = depth / max(bezel, 0.001);
    float s = x < 1.0 ? bend * thickness * pow(1.0 - x, curve) : 0.0;
    if (lobe > 0.0 && lobe_width > 0.0) {
        float u = (depth - 0.6 * bezel) / lobe_width;
        if (u > 0.0 && u < 1.0) {
            s -= lobe * upright * sin(3.14159265 * u);
        }
    }
    return s * k;
}

vec4 behind(vec2 p) {
    vec2 at = clamp(p, vec2(0.5 / scale), size - vec2(0.5 / scale));
    vec3 q = vec3(at / size, 1.0);
    return texture2D(tex, vec2(dot(tex_x, q), dot(tex_y, q)));
}

// How light what is behind the first shape is on the whole. The points follow a sequence that
// never repeats (R2), so they do not fall into step with lines of text under moving glass and make
// it flicker between light and dark.
vec3 colour_behind() {
    vec4 r = shape0;
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 64; i++) {
        vec2 k = fract(0.5 + float(i) * vec2(0.7548777, 0.5698403));
        vec2 at = r.xy + r.zw * vec2(0.15 + 0.7 * k.x, 0.1 + 0.8 * k.y);
        sum += behind(at).rgb;
    }
    return sum / 64.0;
}

vec4 frosted(vec2 p) {
    if (frost <= 0.0) {
        return behind(p);
    }
    // A disc of samples, closer ones weighing more.
    vec4 sum = behind(p) * 2.0;
    float total = 2.0;
    for (int i = 0; i < 24; i++) {
        float a = float(i) * 2.39996;
        float r = sqrt((float(i) + 0.5) / 24.0);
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
    float lift = shadow_radius * 0.4;
    float ds = group_sdf(p - vec2(0.0, lift));
    float shade = shadow * exp(-max(ds, 0.0) * max(ds, 0.0) / max(shadow_radius * shadow_radius * 0.5, 1e-3));
    vec4 under = vec4(0.0, 0.0, 0.0, shade * (1.0 - cover));
    if (cover <= 0.0) {
        gl_FragColor = under * alpha;
        return;
    }

    vec2 n = group_normal(p);
    float upright = n.y * n.y;
    // Seen from a little above, the glass bends more along its upper edge than its lower one.
    float bend = 1.0 - 0.6 * max(n.y, 0.0);
    vec4 color = frosted(p - n * shift(d, 1.0, upright, bend));
    if (dispersion > 0.0) {
        color.r = frosted(p - n * shift(d, 1.0 - dispersion, upright, bend)).r;
        color.b = frosted(p - n * shift(d, 1.0 + dispersion, upright, bend)).b;
    }

    float luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
    color.rgb = clamp(mix(vec3(luma), color.rgb, saturation), 0.0, 1.0) * color.a;
    // Over dark things the glass tints darker, over light things lighter.
    vec3 around;
    if (backdrop0.w > 0.5) {
        // Each part of the glass follows what is behind its own shape; where shapes meet the
        // colours blend.
        float d0 = sd_round_rect(p, shape0, radii.x);
        float d1 = count > 1.5 ? sd_round_rect(p, shape1, radii.y) : 1e6;
        float d2 = count > 2.5 ? sd_round_rect(p, shape2, radii.z) : 1e6;
        float d3 = count > 3.5 ? sd_round_rect(p, shape3, radii.w) : 1e6;
        float lo = min(min(d0, d1), min(d2, d3));
        float k = max(blend * 0.35, 4.0);
        vec4 w = exp(-(vec4(d0, d1, d2, d3) - lo) / k);
        around = (backdrop0.rgb * w.x + backdrop1.rgb * w.y + backdrop2.rgb * w.z + backdrop3.rgb * w.w)
            / (w.x + w.y + w.z + w.w);
    } else {
        around = colour_behind();
    }
    float bg = dot(around, vec3(0.2126, 0.7152, 0.0722));
    vec3 tint_colour = glass_tint.a > 0.0 ? glass_tint.rgb / glass_tint.a : vec3(1.0);
    float light_behind = smoothstep(0.22, 0.5, bg);
    if (fixed_tint < 0.5) {
        // Over dark things it takes a deeper shade of their colour, and covers them more.
        vec3 dark = around * 0.85 + vec3(0.02);
        tint_colour = mix(dark, tint_colour, light_behind);
    }
    // The rim shows more of what it bends and less of the tint, which gives the glass its depth.
    float bent = thickness > 0.0 ? clamp(shift(d, 1.0, 1.0, 1.0) / thickness, 0.0, 1.0) : 0.0;
    float tint_amount = glass_tint.a * (1.0 - 0.6 * bent);
    if (fixed_tint < 0.5) {
        tint_amount = min(tint_amount * mix(1.6, 1.0, light_behind), 1.0);
    }
    if (fixed_tint > 0.5 && fixed_tint < 1.5) {
        // Dark glass like Siri's orb: dark above, clear below, where it shows what it bends.
        tint_amount = mix(0.94, glass_tint.a * 0.15, smoothstep(0.38, 0.66, (p.y - shape0.y) / max(shape0.w, 1.0)));
    }
    color.rgb = color.rgb * (1.0 - tint_amount) + tint_colour * tint_amount * color.a;
    // Light from above: the upper part is a little brighter, or on a lens a little darker.
    float top = clamp(1.0 - (p.y - shape0.y) / max(shape0.w, 1.0), 0.0, 1.0);
    color.rgb += vec3(sheen * top) * color.a;
    // Lit from within.
    color.rgb = mix(color.rgb, vec3(color.a), glow * 0.85);

    // A thin line of light along the edge, brightest where it faces the light and again,
    // weaker, on the opposite side where the light leaves the glass.
    float depth = -d;
    float facing = dot(n, light);
    float low = dot(n, down);
    float lit = pow(max(facing, 0.0), 2.0) + 0.5 * pow(max(-facing, 0.0), 2.0);
    float line = 1.0 - smoothstep(0.4 * pixel, 1.6 * pixel, depth);
    // The edge itself stands out against what is behind: a dark line over light things, a light
    // one over dark things.
    float shine = highlight * line * (0.05 + lit) * (1.0 - light_behind);
    color.rgb += vec3(shine) * color.a;
    color.rgb *= 1.0 - highlight * line * 0.22 * light_behind * (1.0 - max(n.y, 0.0));
    // Where light leaves the glass, along its lower edge, the edge itself is bright.
    color.rgb = mix(color.rgb, vec3(color.a), clamp(highlight * line * 0.9 * pow(max(low, 0.0), 1.5) * step(0.001, rim), 0.0, 1.0));

    if (rim > 0.0 && depth < rim) {
        // Light comes out along the lower side in a broad band; the upper side has a narrow dark
        // one, as on Apple's switch.
        float band = 1.0 - depth / rim;
        // It mixes toward white, so it shows on colour and hardly on white.
        float up = highlight * 1.05 * band * pow(max(low, 0.0), 1.5);
        color.rgb = mix(color.rgb, vec3(color.a), clamp(up, 0.0, 1.0));
        float top = max(1.0 - depth / (rim * 0.35), 0.0);
        color.rgb *= 1.0 - 0.4 * top * pow(max(-low, 0.0), 1.5);
    }
    // A soft gleam inside the edge that faces the light.
    float gleam_width = rim > 0.0 ? rim * 1.2 : 0.0;
    if (gleam_width > 0.0 && depth < gleam_width) {
        float g = 1.0 - depth / gleam_width;
        color.rgb = mix(color.rgb, vec3(color.a), clamp(highlight * 0.3 * g * g * pow(max(facing, 0.0), 1.5), 0.0, 1.0));
    }

    gl_FragColor = (color * cover + under) * alpha;
}
