#version 300 es
// From github.com/bilalgursen/liquid-glass at ce60ac1 (MIT, see ../liquid/LICENSE):
// FRAGMENT of src/components/liquid-glass/controls/glass/runtime.ts, with its material (bend,
// face, rim and edge light) replaced by rust-glass's (github.com/MasterKPG/rust-glass at 92ca11a).
precision highp float;
precision highp int;
precision highp sampler2D;

layout( std140 ) uniform Lens {
  vec2 uSize;
  float uUnit;
  vec2 uCenter;
  vec2 uStretch;
  vec2 uHalf;
  float uRadius;
  float uBevel;
  float uRefract;
  vec2 uShift;
  float uMag;
  float uDisp;
  float uBlurC;
  float uBlurE;
  float uBlurShift;
  vec3 uSurface;
  float uTopRefl;
  vec3 uFrostCenter;
  vec3 uFrostEdge;
  float uFrost;
  float uInner;
  vec2 uLightDir;
  float uLightMix;
  float uDevicePx;
  float uRim;
  float uCaustic;
  vec4 uLight;
  float uLensOn;
  float uFgHide;
  float uShSoft;
  float uShOff;
  float uShOp;
};
uniform sampler2D uBack;
uniform sampler2D uFront;

in vec2 vUv;
out vec4 outColor;

vec2 px;
vec2 p;
vec2 st;
vec2 stBack;
vec4 baseTexel;
vec4 base;
vec2 local;
vec2 q;
float dist;
vec2 qH;
float h;
vec2 qHx;
vec2 qHy;
vec3 normal;
float depth;
float edge;
vec2 qDx;
vec2 qDy;
vec2 sdfSlope;
vec2 sdfDir;
vec2 refr;
vec2 origin;
vec2 magnified;
vec2 atG;
vec2 uvG;
float disp;
vec2 atR;
vec2 uvR;
vec2 stR;
float lod;
vec4 texelR;
vec2 uvGreen;
vec2 stG;
vec4 texelG;
vec2 atB;
vec2 uvB;
vec2 stB;
vec4 texelB;
vec3 glass;
float nx;
float up;
float left;
float right;
float down;
float lightCos;
float facing;
vec3 rimCol;
float away;
float lean;
float rimW;
float aa;
float mask;
vec2 stFg;
vec2 stFront;
vec4 fgTexel;
vec4 fg;
vec2 qNear;
vec2 qFar;
float keep;
vec4 col;
// The glass material of rust-glass (github.com/MasterKPG/rust-glass at 92ca11a, MIT OR Apache-2.0:
// `shade` in crates/rust-glass/src/gpu/glass.wgsl, the numbers of Material::CLEAR and
// Material::REGULAR in material.rs). Lengths that are pixels there are design units here.
float rgFrosted;
float rgDark;
float rgInnerH, rgOuterA, rgOuterH;
void rgMaterial(float frosted, float halfMin, vec3 surface) {
  rgFrosted = clamp(frosted, 0.0, 1.0);
  rgDark = 1.0 - smoothstep(0.22, 0.62, dot(surface, vec3(0.299, 0.587, 0.114)));
  float depth = mix(18.0, 13.0, rgFrosted);
  float k = min(max(halfMin, 0.5) * 0.98 / depth, 1.0);
  rgInnerH = depth * k;
  rgOuterA = mix(4.0, 3.0, rgFrosted) * k;
  rgOuterH = 4.0 * k;
}
float rgBevel(float t) {
  float u = 1.0 - clamp(t, 0.0, 1.0);
  return 1.0 - sqrt(max(1.0 - u * u, 0.0));
}
// Displacement along the outward normal at `depth` below the outline; `amount` is the inward bend.
float rgLens(float depth, float amount) {
  return rgOuterA * step(1e-4, amount) * rgBevel(depth / max(rgOuterH, 0.5))
    - amount * rgBevel(depth / max(rgInnerH, 0.5));
}
float rgDispersion() { return mix(0.20, 0.10, rgFrosted); }
float rgLuma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
vec3 rgVibrance(vec3 c, float s) { return max(mix(vec3(rgLuma(c)), c, s), vec3(0.0)); }
float rgGauss(float x) { return exp(-x * x); }
// Face: vibrancy and the backdrop's range remapped for light or dark glass.
vec3 rgFace(vec3 c) {
  c = rgVibrance(c, mix(1.25, 1.45, rgFrosted));
  float lo = mix(mix(0.10, 0.62, rgFrosted), mix(0.04, 0.06, rgFrosted), rgDark);
  float hi = mix(1.0, mix(0.92, 0.52, rgFrosted), rgDark);
  return vec3(lo) + c * (hi - lo);
}
// Light on the glass: inner shade and glow, the dark line just inside the outline, the band where
// the surface curves away, and the specular rim, which starts right on the outline. `sd`: design
// units inside the outline; `n`: outward normal; `light`: towards the light; `bodyC`: the colour
// of the whole body behind (for the dark line); `rimK`, `innerK`: the widget's strengths, 1 =
// rust-glass's; `px`: one device pixel. Returns the colour and, in .w, the rim's profile.
vec4 rgLight(vec3 c, float sd, vec2 n, vec2 light, float halfMin, vec3 bodyC, float rimK, float innerK, float px, float op) {
  float depth = max(sd, 0.0);
  float facing = dot(n, light);
  float near = max(facing, 0.0);
  float far = max(-facing, 0.0);
  float innerGlow = mix(0.12, 0.16, rgFrosted) * mix(1.0, 0.6, rgDark) * innerK;
  float innerShadow = mix(0.07, 0.05, rgFrosted) * innerK;
  float darkEdge = 0.22;
  float rimBase = 0.34;
  float rim = min(mix(0.85, 0.75, rgFrosted) * mix(1.0, 0.72, rgDark), 1.0) * rimK;

  float body = max(min(halfMin * 0.95, 34.0), 1.0);
  float e = 1.0 - smoothstep(0.0, body, depth);
  c = c * (1.0 - innerShadow * e * e * near * op);
  c = mix(c, vec3(1.0), clamp(innerGlow * e * e * far * op, 0.0, 1.0));

  float edge = rgGauss(max(sd - 0.18, 0.0) / max(0.40, 0.7 * px));
  float k = darkEdge * edge * op * (1.0 - 0.92 * smoothstep(0.1, 0.8, far)) * min(rimK, 1.0);
  c = mix(c, bodyC * 0.5, k);

  float bandW = max(min(rgInnerH * 0.55, halfMin * 0.5), 2.0);
  float band = 1.0 - smoothstep(0.0, bandW, depth);
  c = mix(c, vec3(rgDark), band * band * mix(0.05, 0.0, rgDark) * op);

  float rw = max(0.8, 0.9 * px);
  float line = rgGauss((sd - rw * 0.55) / (rw * 0.68));
  float soft = exp(-depth / (rw * 3.2));
  float profile = 0.55 * line + 0.45 * soft * (1.0 - 0.5 * rgDark);
  float halo = exp(-depth / 2.0) * min(innerGlow * 2.4, 0.6) * smoothstep(0.0, 0.5, far);
  float dir = (1.0 - 0.9 * darkEdge) * pow(near, 1.6) + pow(far, 1.2);
  float key = rimBase + (1.0 - rimBase) * min(dir, 1.0);
  vec3 rimRgb = mix(vec3(1.0), min(rgVibrance(c, 1.4) * 1.5 + 0.15, vec3(1.0)), 0.25);
  float rimA = clamp(rim * (key * profile + dir * halo), 0.0, 1.0) * op;
  return vec4(mix(c, rimRgb, rimA), profile);
}

void main() {
  px = ( vec2( vUv.x, ( 1.0 - vUv.y ) ) * uSize );
  p = ( px / vec2( uUnit ) );
  st = vec2( vUv.x, vUv.y );
  stBack = st;
  baseTexel = texture( uBack, stBack );
  base = baseTexel;

  // The lens: this pixel from its centre, and how far outside its edge (negative inside)
  local = ( ( p - uCenter ) / uStretch );
  q = ( ( abs( local ) - uHalf ) + vec2( uRadius ) );
  dist = ( ( length( max( q, 0.0 ) ) + min( max( q.x, q.y ), 0.0 ) ) - uRadius );

  // Surface normal from the bevel height field (0 at the rim, 1 across the flat middle)
  qH = ( ( abs( local ) - uHalf ) + vec2( uRadius ) );
  h = sqrt( ( 1.0 - pow( ( 1.0 - pow( clamp( ( ( - ( ( length( max( qH, 0.0 ) ) + min( max( qH.x, qH.y ), 0.0 ) ) - uRadius ) ) / uBevel ), 0.0, 1.0 ), 0.7142857142857143 ) ), 2.0 ) ) );
  qHx = ( ( abs( ( local + vec2( 1.25, 0.0 ) ) ) - uHalf ) + vec2( uRadius ) );
  qHy = ( ( abs( ( local + vec2( 0.0, 1.25 ) ) ) - uHalf ) + vec2( uRadius ) );
  normal = normalize( vec3( ( - ( ( vec2( ( sqrt( ( 1.0 - pow( ( 1.0 - pow( clamp( ( ( - ( ( length( max( qHx, 0.0 ) ) + min( max( qHx.x, qHx.y ), 0.0 ) ) - uRadius ) ) / uBevel ), 0.0, 1.0 ), 0.7142857142857143 ) ), 2.0 ) ) ) - h ), ( sqrt( ( 1.0 - pow( ( 1.0 - pow( clamp( ( ( - ( ( length( max( qHy, 0.0 ) ) + min( max( qHy.x, qHy.y ), 0.0 ) ) - uRadius ) ) / uBevel ), 0.0, 1.0 ), 0.7142857142857143 ) ), 2.0 ) ) ) - h ) ) / vec2( 1.25 ) ) * vec2( 42.0 ) ) ), 1.0 ) );
  depth = clamp( ( 1.0 - h ), 0.0, 1.0 );
  edge = smoothstep( ( uBevel * 0.35 ), 0.0, ( - dist ) );
  qDx = ( ( abs( ( local + vec2( 1.25, 0.0 ) ) ) - uHalf ) + vec2( uRadius ) );
  qDy = ( ( abs( ( local + vec2( 0.0, 1.25 ) ) ) - uHalf ) + vec2( uRadius ) );
  // On the diagonal of a box's flat middle a step to either side leaves the distance as it was:
  // the slope is ( 0, 0 ), and normalize() of that is not a number, which some GPUs draw as a
  // stray pixel. There the glass is flat, so it faces nowhere. Every other pixel is as it was.
  sdfSlope = vec2( ( ( ( length( max( qDx, 0.0 ) ) + min( max( qDx.x, qDx.y ), 0.0 ) ) - uRadius ) - dist ), ( ( ( length( max( qDy, 0.0 ) ) + min( max( qDy.x, qDy.y ), 0.0 ) ) - uRadius ) - dist ) );
  sdfDir = ( dot( sdfSlope, sdfSlope ) > 0.0 ) ? normalize( sdfSlope ) : vec2( 0.0 );

  // Refraction (rust-glass's lens) with chromatic dispersion; the layers are read where nothing
  // was drawn as the surface the control sits on
  rgMaterial( uFrost, min( uHalf.x, uHalf.y ), uSurface );
  float shift = rgLens( max( - dist, 0.0 ), uRefract );
  float steep = abs( shift - rgLens( max( - dist, 0.0 ) + uDevicePx, uRefract ) ) / uDevicePx;
  refr = sdfDir * shift;
  origin = ( uCenter + uShift );
  magnified = ( local * vec2( ( 1.0 / ( ( uMag * h ) + 1.0 ) ) ) );
  disp = uDisp > 0.0 ? rgDispersion() : 0.0;
  lod = max( ( mix( uBlurC, uBlurE, pow( edge, 1.3 ) ) + uBlurShift ), 0.0 ) + clamp( log2( max( steep, 1.0 ) ), 0.0, 3.0 );
  atR = ( origin + magnified + refr * ( 1.0 + disp ) ) * uUnit;
  atG = ( origin + magnified + refr ) * uUnit;
  atB = ( origin + magnified + refr * ( 1.0 - disp ) ) * uUnit;
  uvR = clamp( vec2( atR.x / uSize.x, 1.0 - atR.y / uSize.y ), vec2( 0.0005 ), vec2( 0.9995 ) );
  uvG = clamp( vec2( atG.x / uSize.x, 1.0 - atG.y / uSize.y ), vec2( 0.0005 ), vec2( 0.9995 ) );
  uvB = clamp( vec2( atB.x / uSize.x, 1.0 - atB.y / uSize.y ), vec2( 0.0005 ), vec2( 0.9995 ) );
  texelR = textureLod( uBack, uvR, lod );
  texelG = textureLod( uBack, uvG, lod );
  texelB = textureLod( uBack, uvB, lod );
  glass = vec3( ( texelR.xyz + ( 1.0 - texelR.w ) * uSurface ).x, ( texelG.xyz + ( 1.0 - texelG.w ) * uSurface ).y, ( texelB.xyz + ( 1.0 - texelB.w ) * uSurface ).z );
  glass = rgFace( glass );

  // Frosted resting state
  glass = mix( glass, mix( uFrostCenter, uFrostEdge, pow( depth, 1.6 ) ), uFrost );

  // Light (rust-glass). Its brightest rim is the side away from the light; with a cursor that side
  // turns towards the cursor
  vec2 lightV = normalize( mix( vec2( 0.0, -1.0 ), - uLightDir, uLightMix * 0.6 ) + vec2( 0.0, -1e-4 ) );
  float halfMin = min( uHalf.x, uHalf.y );
  vec2 bodyAt = origin + mix( local - sdfDir * halfMin, vec2( 0.0 ), 0.8 );
  vec4 bodyT = textureLod( uBack, clamp( vec2( bodyAt.x * uUnit / uSize.x, 1.0 - bodyAt.y * uUnit / uSize.y ), vec2( 0.0005 ), vec2( 0.9995 ) ), log2( 1.0 + max( halfMin * 0.85, 6.0 ) * 0.75 * uUnit ) );
  vec3 bodyC = rgVibrance( bodyT.xyz + ( 1.0 - bodyT.w ) * uSurface, 10.0 );
  glass = rgLight( glass, - dist, sdfDir, lightV, halfMin, bodyC, uRim / 0.55, uInner / 0.1, uDevicePx, 1.0 ).rgb;

  // Pointer light (LIGHT in engine.ts): white laid over the glass, strongest under the
  // pointer and falling off evenly to nothing at its radius.
  glass = mix( glass, vec3( 1.0, 1.0, 1.0 ), ( uLight.w * max( ( 1.0 - ( length( ( ( p - uCenter ) - uLight.xy ) ) / max( uLight.z, 0.001 ) ) ), 0.0 ) ) );

  // The edge of the lens, one pixel soft
  aa = max( fwidth( dist ), 0.0001 );
  mask = ( smoothstep( aa, ( - aa ), dist ) * uLensOn );

  // Foreground layer on top (optionally hidden inside the clear lens)
  stFg = vec2( vUv.x, vUv.y );
  stFront = stFg;
  fgTexel = texture( uFront, stFront );
  fg = ( fgTexel * vec4( ( 1.0 - ( ( mask * ( 1.0 - uFrost ) ) * uFgHide ) ) ) );

  // Glass drop shadow (tight + ambient), kept close to the glass and faded at the canvas border
  qNear = ( ( abs( ( local - vec2( 0.0, uShOff ) ) ) - uHalf ) + vec2( uRadius ) );
  qFar = ( ( abs( ( local - vec2( 0.0, ( uShOff * 1.6 ) ) ) ) - uHalf ) + vec2( uRadius ) );
  keep = pow( clamp( ( 1.0 - ( ( clamp( ( ( ( ( ( 1.0 - smoothstep( -6.0, uShSoft, ( ( length( max( qNear, 0.0 ) ) + min( max( qNear.x, qNear.y ), 0.0 ) ) - uRadius ) ) ) * uShOp ) + ( ( 1.0 - smoothstep( -10.0, ( uShSoft * 1.5 ), ( ( length( max( qFar, 0.0 ) ) + min( max( qFar.x, qFar.y ), 0.0 ) ) - uRadius ) ) ) * uShOp ) ) * ( ( smoothstep( -0.1, 0.9, ( local.y / uHalf.y ) ) * 0.92 ) + 0.08 ) ) * smoothstep( -4.0, 14.0, dist ) ), 0.0, 0.85 ) * smoothstep( 0.0, 14.0, min( min( px.x, px.y ), min( ( uSize.x - px.x ), ( uSize.y - px.y ) ) ) ) ) * uLensOn ) ), 0.0, 1.0 ), 0.45454545454545453 );

  // Outside the lens the backdrop under its shadow, inside it the glass, and the foreground over both
  col = ( fg + ( mix( vec4( ( base.xyz * vec3( keep ) ), ( base.w + ( ( 1.0 - base.w ) * ( 1.0 - keep ) ) ) ), vec4( clamp( glass, vec3( 0.0 ), vec3( 1.0 ) ), 1.0 ), mask ) * vec4( ( 1.0 - fg.w ) ) ) );
  outColor = max( vec4( col.xyz, col.w ), 0.0 );
}
