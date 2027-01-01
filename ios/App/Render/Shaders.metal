#include <metal_stdlib>
using namespace metal;

// All coordinates handed to the fragment shaders are drawable pixels, and every edge is
// anti-aliased analytically, so nothing depends on the resolution or on MSAA.

// ---- Staff ----

struct Prim { // = SFPrim; `atlas` replaces the padding
    float x0, x1;
    float a[5];
    uint glyph;
    float start, end;
    uint flags;
    uint atlas;
};

struct GlyphEntry {
    float4 box; // in staff spaces, y down
    float4 uv;
};

struct StaffUniforms {
    float2 viewport;
    float2 origin; // pixel of (scroll, 0)
    float scroll;
    float sp; // pixels per staff space
    float tick;
    float pad;
    float4 staff, ink;
    float4 hands[2], done[2];
};

struct StaffOut {
    float4 position [[position]];
    float2 uv;
    float4 color [[flat]];
    float4 p [[flat]];
    float t [[flat]];
    uint kind [[flat]];
};

static float4 clip(float2 px, float2 viewport) {
    return float4(px.x / viewport.x * 2 - 1, 1 - px.y / viewport.y * 2, 0, 1);
}

vertex StaffOut staff_vertex(uint v [[vertex_id]], uint i [[instance_id]],
                             const device Prim *prims [[buffer(0)]],
                             constant StaffUniforms &u [[buffer(1)]],
                             const device GlyphEntry *glyphs [[buffer(2)]]) {
    const device Prim &p = prims[i];
    float2 c = float2(v & 1, v >> 1);
    StaffOut o;
    o.kind = p.flags & 3;
    o.uv = 0;
    o.t = 0;
    uint hand = (p.flags & 8) ? 1 : 0;
    if (p.flags & 16) {
        o.color = u.staff;
    } else if ((p.flags & 4) && u.tick >= p.start) {
        o.color = u.tick < p.end ? u.hands[hand] : u.done[hand];
    } else {
        o.color = u.ink;
    }
    float2 lo, hi;
#define X(v) (((v) - u.scroll) * u.sp + u.origin.x)
#define Y(v) ((v) * u.sp + u.origin.y)
    switch (o.kind) {
    case 0: {
        GlyphEntry g = glyphs[p.atlas];
        float2 at = float2(X(p.a[0]), Y(p.a[1]));
        // Only the brace of the reading view stretches upwards by a[3]
        float2 k = u.sp * p.a[2] * float2(1, p.a[3] > 0 ? p.a[3] : 1);
        lo = at + g.box.xy * k;
        hi = at + g.box.zw * k;
        o.uv = mix(g.uv.xy, g.uv.zw, c);
        o.position = clip(mix(lo, hi, c), u.viewport);
        o.p = 0;
        return o;
    }
    case 1: {
        float t = max(p.a[4] * u.sp, 1.0);
        float y0 = Y(min(p.a[1], p.a[3])), y1 = Y(max(p.a[1], p.a[3]));
        if (p.a[0] == p.a[2]) {
            float x = X(p.a[0]);
            o.p = float4(x - t / 2, y0, x + t / 2, y1);
        } else { // horizontal lines sit on whole pixels, like the staff lines
            float y = round(y0 - t / 2);
            o.p = float4(X(p.a[0]), y, X(p.a[2]), y + round(t));
        }
        lo = o.p.xy;
        hi = o.p.zw;
        break;
    }
    case 2: {
        o.p = float4(X(p.a[0]), Y(p.a[1]), X(p.a[2]), Y(p.a[3]));
        o.t = max(p.a[4] * u.sp, 1.5);
        lo = float2(o.p.x, min(o.p.y, o.p.w));
        hi = float2(o.p.z, max(o.p.y, o.p.w) + o.t);
        break;
    }
    default: {
        o.p = float4(X(p.a[0]), X(p.a[1]), Y(p.a[2]), p.a[3] * u.sp);
        o.t = max(0.1 * u.sp, 0.8);
        o.uv = float2(p.a[4] * u.sp, 0.12 * u.sp); // fall, extra thickness in the middle
        float bend = o.p.w * 0.75; // furthest point of the curve
        float edge = o.t + o.uv.y;
        lo = float2(o.p.x, o.p.z + min(bend, 0.0) + min(o.uv.x, 0.0) - edge);
        hi = float2(o.p.y, o.p.z + max(bend, 0.0) + max(o.uv.x, 0.0) + edge);
        break;
    }
    }
#undef X
#undef Y
    o.position = clip(mix(lo - 1, hi + 1, c), u.viewport);
    return o;
}

// How much of the pixel centred at p is inside [lo, hi].
static float covered(float p, float lo, float hi) {
    return saturate(min(p + 0.5, hi) - max(p - 0.5, lo));
}

fragment float4 staff_fragment(StaffOut in [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    constexpr sampler s(filter::linear, mip_filter::linear, address::clamp_to_edge);
    float2 p = in.position.xy;
    float a;
    switch (in.kind) {
    case 0:
        a = atlas.sample(s, in.uv).r;
        break;
    case 1:
        a = covered(p.x, in.p.x, in.p.z) * covered(p.y, in.p.y, in.p.w);
        break;
    case 2: {
        float y = mix(in.p.y, in.p.w, (p.x - in.p.x) / max(in.p.z - in.p.x, 1e-3));
        a = covered(p.x, in.p.x, in.p.z) * covered(p.y, y, y + in.t);
        break;
    }
    default: {
        // Cubic with control points at 1/4 and 3/4: x(t) = .75t + .75t^2 - .5t^3, y(t) = 3h t(1-t)
        float w = max(in.p.y - in.p.x, 1e-3);
        float x = saturate((p.x - in.p.x) / w), t = x;
        for (int i = 0; i < 3; i++) {
            float f = t * (0.75 + t * (0.75 - 0.5 * t)) - x;
            t = saturate(t - f / (0.75 + t * (1.5 - 1.5 * t)));
        }
        float y = in.p.z + in.uv.x * x + 3 * in.p.w * t * (1 - t);
        float slope = in.uv.x / w
            + 3 * in.p.w * (1 - 2 * t) / (w * (0.75 + t * (1.5 - 1.5 * t)));
        float d = abs(p.y - y) / sqrt(1 + slope * slope);
        float thick = in.t + in.uv.y * 4 * t * (1 - t);
        a = saturate(thick / 2 + 0.5 - d) * covered(p.x, in.p.x, in.p.y);
        break;
    }
    }
    return float4(in.color.rgb, in.color.a * a);
}

// ---- Rounded boxes: waterfall notes, keys, lines, backgrounds, key labels ----

struct BoxOut {
    float4 position [[position]];
    float2 uv;
    float4 color [[flat]];
    float4 rect [[flat]]; // centre, half size
    float radius [[flat]]; // negative: textured
};

struct Block { // = SFBlock
    float x, width;
    float start, end;
    float room;
    uint left, black, midi;
};

struct FallUniforms {
    float2 viewport;
    float2 origin; // pixel of the left end of the keyboard and of the bottom edge
    float unit;    // pixels per keyboard unit
    float height;
    float now;
    float window;
    uint rising;
    uint mute[2];
    uint pad;
    float4 hands[2];
    float4 background;
};

static BoxOut box(uint v, float4 r, float radius, float4 color, float2 viewport) {
    float2 c = float2(v & 1, v >> 1);
    BoxOut o;
    o.rect = float4((r.xy + r.zw) / 2, (r.zw - r.xy) / 2);
    o.radius = min(radius, min(o.rect.z, o.rect.w));
    o.color = color;
    o.uv = 0;
    o.position = clip(mix(r.xy - 1, r.zw + 1, c), viewport);
    return o;
}

vertex BoxOut block_vertex(uint v [[vertex_id]], uint i [[instance_id]],
                           const device Block *blocks [[buffer(0)]],
                           constant FallUniforms &u [[buffer(1)]]) {
    const device Block &b = blocks[i];
    // Height above the bottom edge: falling notes land when they sound, rising ones leave
    float lo = u.rising ? b.end : b.start - u.now;
    float hi = u.rising ? b.start : b.end - u.now;
    float scale = u.height / u.window;
    float k = u.unit * 2;
    float gap = max(0.12 * k, 1.0);
    float full = (hi - lo) * scale;
    float room = u.rising || isinf(b.room) ? 1e9 : (b.room - b.start) * scale;
    // Very short notes are made taller, but never into the next one on the same key
    float h = max(min(max(full, 0.5 * k), max(room, full)) - gap, 1.0);
    float bottom = u.origin.y - lo * scale;
    float x = u.origin.x + b.x * u.unit + gap / 2;
    float4 r = float4(x, max(bottom - h, u.origin.y - u.height - k),
                      x + b.width * u.unit - gap, min(bottom, u.origin.y + k));
    float3 c = u.hands[b.left].rgb;
    if (b.black) c = mix(c, u.background.rgb, 0.3);
    if (u.mute[b.left]) c = mix(c, u.background.rgb, 0.6);
    else if (lo <= 0) c = mix(c, float3(1), 0.35);
    BoxOut o = box(v, r, 0.25 * (r.z - r.x), float4(c, 1), u.viewport);
    if (r.w <= r.y || hi < 0) o.position = float4(0, 0, 0, -1); // already past: nothing
    return o;
}

struct Quad {
    float4 rect; // left, top, right, bottom
    float4 color;
    float4 uv;
    float radius; // negative: textured
    float pad[3];
};

vertex BoxOut quad_vertex(uint v [[vertex_id]], uint i [[instance_id]],
                          const device Quad *quads [[buffer(0)]],
                          constant float2 &viewport [[buffer(1)]]) {
    const device Quad &q = quads[i];
    BoxOut o = box(v, q.rect, q.radius, q.color, viewport);
    if (q.radius < 0) {
        float2 c = float2(v & 1, v >> 1);
        o.radius = -1;
        o.uv = mix(q.uv.xy, q.uv.zw, c);
        o.position = clip(mix(q.rect.xy, q.rect.zw, c), viewport);
    }
    return o;
}

fragment float4 box_fragment(BoxOut in [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    constexpr sampler s(filter::linear, mip_filter::linear, address::clamp_to_edge);
    float a;
    if (in.radius < 0) {
        a = atlas.sample(s, in.uv).r;
    } else {
        float2 d = abs(in.position.xy - in.rect.xy);
        if (in.radius < 0.5) {
            float2 p = in.position.xy, lo = in.rect.xy - in.rect.zw, hi = in.rect.xy + in.rect.zw;
            a = covered(p.x, lo.x, hi.x) * covered(p.y, lo.y, hi.y);
        } else {
            float2 q = d - in.rect.zw + in.radius;
            a = saturate(0.5 - (length(max(q, 0)) + min(max(q.x, q.y), 0.0) - in.radius));
        }
    }
    return float4(in.color.rgb, in.color.a * a);
}
