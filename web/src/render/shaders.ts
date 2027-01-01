// Ported from ios/App/Render/Shaders.metal. Coordinates handed to the fragment shaders are
// pixels from the top left, and every edge is anti-aliased analytically, so nothing depends on
// the resolution or on MSAA. The colour of a note is chosen in the vertex shader.

const COMMON = `#version 300 es
precision highp float;
precision highp int;
`

const VERTEX = `${COMMON}
uniform vec2 viewport;
vec2 corner() { return vec2(gl_VertexID & 1, gl_VertexID >> 1); }
vec4 clip(vec2 px) { return vec4(px.x / viewport.x * 2.0 - 1.0, 1.0 - px.y / viewport.y * 2.0, 0.0, 1.0); }
`

const FRAGMENT = `${COMMON}
uniform vec2 viewport;
uniform sampler2D atlas;
out vec4 result;
// How much of the pixel centred at p is inside [lo, hi].
float covered(float p, float lo, float hi) {
  return clamp(min(p + 0.5, hi) - max(p - 0.5, lo), 0.0, 1.0);
}
`

export const staffVertex = `${VERTEX}
layout(location = 0) in vec4 a;       // see the kinds in staveflow_core.h
layout(location = 1) in float a4;
layout(location = 2) in vec2 sounds;  // ticks: start, end
layout(location = 3) in uvec2 info;   // flags, index into the atlas
uniform vec2 origin;                  // pixel of (scroll, 0)
uniform float scroll, sp, tick;       // sp: pixels per staff space
uniform vec4 staffColor, ink, hands[2], done[2];
uniform highp sampler2D glyphs;       // two texels per glyph: box in staff spaces, uv
flat out uint kind;
flat out vec4 color, p;
flat out float t;
out vec2 uv;

float X(float v) { return (v - scroll) * sp + origin.x; }
float Y(float v) { return v * sp + origin.y; }

void main() {
  vec2 c = corner();
  uint flags = info.x;
  kind = flags & 3u;
  uv = vec2(0);
  t = 0.0;
  p = vec4(0);
  int hand = (flags & 8u) != 0u ? 1 : 0;
  if ((flags & 16u) != 0u) color = staffColor;
  else if ((flags & 4u) != 0u && tick >= sounds.x) color = tick < sounds.y ? hands[hand] : done[hand];
  else color = ink;
  vec2 lo, hi;
  if (kind == 0u) {
    int i = int(info.y) * 2;
    vec4 box = texelFetch(glyphs, ivec2(i, 0), 0), at = texelFetch(glyphs, ivec2(i + 1, 0), 0);
    vec2 o = vec2(X(a.x), Y(a.y));
    // Only the brace of the full screen score stretches upwards by a.w
    vec2 k = sp * a.z * vec2(1, a.w > 0.0 ? a.w : 1.0);
    uv = mix(at.xy, at.zw, c);
    gl_Position = clip(mix(o + box.xy * k, o + box.zw * k, c));
    return;
  } else if (kind == 1u) {
    t = max(a4 * sp, 1.0);
    float y0 = Y(min(a.y, a.w)), y1 = Y(max(a.y, a.w));
    if (a.x == a.z) {
      float x = X(a.x);
      p = vec4(x - t / 2.0, y0, x + t / 2.0, y1);
    } else { // horizontal lines sit on whole pixels, like the staff lines
      float y = floor(y0 - t / 2.0 + 0.5);
      p = vec4(X(a.x), y, X(a.z), y + floor(t + 0.5));
    }
    lo = p.xy;
    hi = p.zw;
  } else if (kind == 2u) {
    p = vec4(X(a.x), Y(a.y), X(a.z), Y(a.w));
    t = max(a4 * sp, 1.5);
    lo = vec2(p.x, min(p.y, p.w));
    hi = vec2(p.z, max(p.y, p.w) + t);
  } else {
    p = vec4(X(a.x), X(a.y), Y(a.z), a.w * sp);
    t = max(0.1 * sp, 0.8);
    uv = vec2(a4 * sp, 0.12 * sp); // fall, extra thickness in the middle
    float bend = p.w * 0.75; // furthest point of the curve
    float edge = t + uv.y;
    lo = vec2(p.x, p.z + min(bend, 0.0) + min(uv.x, 0.0) - edge);
    hi = vec2(p.y, p.z + max(bend, 0.0) + max(uv.x, 0.0) + edge);
  }
  gl_Position = clip(mix(lo - 1.0, hi + 1.0, c));
}`

export const staffFragment = `${FRAGMENT}
flat in uint kind;
flat in vec4 color, p;
flat in float t;
in vec2 uv;
void main() {
  vec2 q = vec2(gl_FragCoord.x, viewport.y - gl_FragCoord.y);
  // Outside the branch, because the mip level needs derivatives
  float alpha = texture(atlas, uv).r;
  if (kind == 1u) {
    alpha = covered(q.x, p.x, p.z) * covered(q.y, p.y, p.w);
  } else if (kind == 2u) {
    float y = mix(p.y, p.w, (q.x - p.x) / max(p.z - p.x, 1e-3));
    alpha = covered(q.x, p.x, p.z) * covered(q.y, y, y + t);
  } else if (kind == 3u) {
    // Cubic with control points at 1/4 and 3/4: x(s) = .75s + .75s^2 - .5s^3, y(s) = 3h s(1-s)
    float w = max(p.y - p.x, 1e-3);
    float x = clamp((q.x - p.x) / w, 0.0, 1.0), s = x;
    for (int i = 0; i < 3; i++) {
      float f = s * (0.75 + s * (0.75 - 0.5 * s)) - x;
      s = clamp(s - f / (0.75 + s * (1.5 - 1.5 * s)), 0.0, 1.0);
    }
    float y = p.z + uv.x * x + 3.0 * p.w * s * (1.0 - s);
    float slope = uv.x / w + 3.0 * p.w * (1.0 - 2.0 * s) / (w * (0.75 + s * (1.5 - 1.5 * s)));
    float d = abs(q.y - y) / sqrt(1.0 + slope * slope);
    float thick = t + uv.y * 4.0 * s * (1.0 - s);
    alpha = clamp(thick / 2.0 + 0.5 - d, 0.0, 1.0) * covered(q.x, p.x, p.y);
  }
  result = vec4(color.rgb, color.a * alpha);
}`

// ---- Rounded boxes: waterfall notes, keys, lines, backgrounds, key labels ----

const BOX = `
out vec2 uv;
flat out vec4 color;
flat out vec4 box;      // centre, half size
flat out float radius;  // negative: textured
void rounded(vec4 r, float rad, vec4 col) {
  box = vec4((r.xy + r.zw) / 2.0, (r.zw - r.xy) / 2.0);
  radius = min(rad, min(box.z, box.w));
  color = col;
  uv = vec2(0);
  gl_Position = clip(mix(r.xy - 1.0, r.zw + 1.0, corner()));
}
`

export const blockVertex = `${VERTEX}${BOX}
layout(location = 0) in vec4 b;      // x, width, start, end
layout(location = 1) in float next;  // start of the next note on the same key
layout(location = 2) in uvec2 info;  // left hand, black key
uniform vec2 origin;                 // pixel of the left end of the keyboard and of the bottom edge
uniform float unit, height, now, span;
uniform bool rising;
uniform bvec2 mute;
uniform vec4 hands[2], background;
void main() {
  // Height above the bottom edge: falling notes land when they sound, rising ones leave
  float lo = rising ? b.w : b.z - now;
  float hi = rising ? b.z : b.w - now;
  float scale = height / span;
  float k = unit * 2.0;
  float gap = max(0.12 * k, 1.0);
  float full = (hi - lo) * scale;
  float room = rising ? 1e9 : (next - b.z) * scale;
  // Very short notes are made taller, but never into the next one on the same key
  float h = max(min(max(full, 0.5 * k), max(room, full)) - gap, 1.0);
  float bottom = origin.y - lo * scale;
  float x = origin.x + b.x * unit + gap / 2.0;
  vec4 r = vec4(x, max(bottom - h, origin.y - height - k), x + b.y * unit - gap, min(bottom, origin.y + k));
  int hand = int(info.x);
  vec3 c = hands[hand].rgb;
  if (info.y != 0u) c = mix(c, background.rgb, 0.3);
  if (hand == 1 ? mute.y : mute.x) c = mix(c, background.rgb, 0.6);
  else if (lo <= 0.0) c = mix(c, vec3(1), 0.35);
  rounded(r, 0.25 * (r.z - r.x), vec4(c, 1));
  if (r.w <= r.y || hi < 0.0) gl_Position = vec4(0, 0, 0, -1); // already past: nothing
}`

export const quadVertex = `${VERTEX}${BOX}
layout(location = 0) in vec4 rect;  // left, top, right, bottom
layout(location = 1) in vec4 tint;
layout(location = 2) in vec4 at;    // uv
layout(location = 3) in float rad;
void main() {
  rounded(rect, rad, tint);
  if (rad < 0.0) {
    vec2 c = corner();
    radius = -1.0;
    uv = mix(at.xy, at.zw, c);
    gl_Position = clip(mix(rect.xy, rect.zw, c));
  }
}`

export const boxFragment = `${FRAGMENT}
in vec2 uv;
flat in vec4 color, box;
flat in float radius;
void main() {
  vec2 p = vec2(gl_FragCoord.x, viewport.y - gl_FragCoord.y);
  float alpha = texture(atlas, uv).r;
  if (radius >= 0.5) {
    vec2 q = abs(p - box.xy) - box.zw + radius;
    alpha = clamp(0.5 - (length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius), 0.0, 1.0);
  } else if (radius >= 0.0) {
    vec2 lo = box.xy - box.zw, hi = box.xy + box.zw;
    alpha = covered(p.x, lo.x, hi.x) * covered(p.y, lo.y, hi.y);
  }
  result = vec4(color.rgb, color.a * alpha);
}`
