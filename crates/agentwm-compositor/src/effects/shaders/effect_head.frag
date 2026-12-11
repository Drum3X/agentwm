// Given to every effect: how far the animation is (0 hidden, 1 fully shown; a closing window
// goes from 1 to 0), and a way to read the window at another point.
uniform float progress;
uniform mat3 geo_to_input;

vec4 sample_at(vec2 coords) {
    vec3 at = geo_to_input * vec3(coords, 1.0);
    return texture2D(tex, at.xy);
}

