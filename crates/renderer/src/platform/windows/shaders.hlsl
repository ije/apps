// A hand port of gpu/shaders.wgsl. Keep the math, the layouts and the entry points in step with it. naga writes
// HLSL only for shader model 5.1 and later, with register spaces and a sampler heap, and Direct3D 11 at feature
// level 10 runs shader model 4. A test of gpu/mod.rs fails when the WGSL changes and this line keeps the old hash.
// WGSL 1222b8c520bfb288
//
// Registers, by the WGSL binding they stand for:
//   b0  globals      group 0 binding 0
//   s0  filtered     group 0 binding 1, linear and clamped
//   t0  t1  t2       group 1 bindings 0 to 2
//   b1  composite    group 2 binding 0
//   b2  blur         group 2 binding 1
// Instances arrive as 14 float4 attributes with the semantics I0 to I13, in the order of gpu.rs, one step per
// instance. Copies use CopySubresourceRegion, so the WGSL copy entry points have no port.

static const uint BOX = 0u;
static const uint SHADOW = 1u;
static const uint LINE = 2u;
static const uint GLYPH = 3u;
static const uint FILL = 5u;
static const uint GRADIENT = 6u;

static const uint DASHED = 1u;
static const uint DOTTED = 2u;
static const uint DOUBLE = 3u;
// A flag next to the border style: dashes of borders thinner than 3 CSS pixels.
static const uint THIN = 16u;

static const uint COMPOSITE_MATRIX = 1u;
static const uint COMPOSITE_CLIP = 2u;
static const uint COMPOSITE_MASK = 4u;
static const uint COMPOSITE_SHADOW = 8u;
static const uint COMPOSITE_BACKDROP = 16u;
static const uint COMPOSITE_BLEND = 32u;

static const float PI = 3.14159265;
static const float3 REC709 = float3(0.2126, 0.7152, 0.0722);
// Rows are the columns of the WGSL matrices, so `mul(c, M)` is the WGSL `M * c`.
static const float3x3 SRGB_TO_P3 = float3x3(
    float3(0.8224619687, 0.0331941989, 0.0170826307),
    float3(0.1775380313, 0.9668058011, 0.0723974407),
    float3(0.0, 0.0, 0.9105199293));
static const float3x3 P3_TO_SRGB = float3x3(
    float3(1.2249401763, -0.0420569547, -0.0196375546),
    float3(-0.2249401763, 1.0420569547, -0.0786360456),
    float3(0.0, 0.0, 1.0982736001));

struct Globals {
    float4 viewport;
    float text_contrast;
    float wide;
};

struct Composite {
    column_major float4x4 transform;
    column_major float4x4 color_matrix;
    float4 color_offset;
    float4 shadow_color;
    float4 bounds;
    float4 clip_box;
    float4 clip_rx;
    float4 clip_ry;
    float4 mask_rect;
    float4 mask_tile;
    float4 content_mask;
    float4 rounded_mask;
    float4 rounded_rx;
    float4 rounded_ry;
    float4 shadow;
    float4 source_rect;
    float4 backdrop_rect;
    float4 shapes;
    float opacity;
    float blur;
    uint flags;
    uint blend;
};

struct Blur {
    float4 region;
    float4 source_rect;
    float4 edge;
    float2 direction;
    float sigma;
    float scale;
};

cbuffer GlobalsBlock : register(b0) { Globals globals; };
cbuffer CompositeBlock : register(b1) { Composite composite; };
cbuffer BlurBlock : register(b2) { Blur blur; };
SamplerState filtered : register(s0);
Texture2D t0 : register(t0);
Texture2D t1 : register(t1);
Texture2D t2 : register(t2);

struct Instance {
    float4 rect : I0;
    float4 clip_box : I1;
    float4 rounded : I2;
    float4 rounded_rx : I3;
    float4 rounded_ry : I4;
    float4 rx : I5;
    float4 ry : I6;
    float4 color : I7;
    float4 border_color : I8;
    float4 aux : I9;
    float4 aux_rx : I10;
    float4 aux_ry : I11;
    float4 info : I12;
    float4 shape : I13;
};

struct Varyings {
    float4 position : SV_Position;
    float2 texel : TEXCOORD0;
    nointerpolation float4 rect : TEXCOORD1;
    nointerpolation float4 rx : TEXCOORD2;
    nointerpolation float4 ry : TEXCOORD3;
    nointerpolation float4 color : TEXCOORD4;
    nointerpolation float4 border_color : TEXCOORD5;
    nointerpolation float4 aux : TEXCOORD6;
    nointerpolation float4 aux_rx : TEXCOORD7;
    nointerpolation float4 aux_ry : TEXCOORD8;
    nointerpolation float4 info : TEXCOORD9;
    nointerpolation float4 rounded : TEXCOORD10;
    nointerpolation float4 rounded_rx : TEXCOORD11;
    nointerpolation float4 rounded_ry : TEXCOORD12;
    nointerpolation float4 shape : TEXCOORD13;
};

float2 strip_corner(uint index) {
    return float2(index & 1u, index >> 1u);
}

float4 to_clip_space(float2 at) {
    float2 uv = (at - globals.viewport.xy) / globals.viewport.zw;
    return float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}

float4 premultiply(float4 color) {
    return float4(color.rgb * color.a, color.a);
}

// Between sRGB and Display P3, which have the same transfer curve. Channels keep their sign.
float3 gamut(float3 c, float3x3 to) {
    float3 a = abs(c);
    float3 linear_rgb = mul(sign(c) * (a <= 0.04045 ? a / 12.92 : pow((a + 0.055) / 1.055, (float3)2.4)), to);
    float3 b = abs(linear_rgb);
    float3 curve = 1.055 * pow(max(b, (float3)1e-6), (float3)(1.0 / 2.4)) - 0.055;
    return saturate(sign(linear_rgb) * (b <= 0.0031308 ? b * 12.92 : curve));
}

float3 to_p3(float3 c) {
    return gamut(c, SRGB_TO_P3);
}

float4 target_color(float4 color) {
    if (globals.wide != 0.0) {
        return float4(to_p3(color.rgb), saturate(color.a));
    }
    return saturate(color);
}

float2 texture_size(Texture2D source) {
    uint width, height;
    source.GetDimensions(width, height);
    return float2(width, height);
}

uint pick(float2 from_center, float2 hs, float4 rx, float4 ry) {
    bool west = from_center.x < 0.0;
    uint corner = from_center.y < 0.0 ? (west ? 0u : 1u) : (west ? 3u : 2u);
    bool4 in_x = from_center.x * float4(-1.0, 1.0, 1.0, -1.0) > hs.x - rx;
    bool4 in_y = from_center.y * float4(-1.0, -1.0, 1.0, 1.0) > hs.y - ry;
    bool4 inside = in_x && in_y;
    if (inside.w) { corner = 3u; }
    if (inside.z) { corner = 2u; }
    if (inside.y) { corner = 1u; }
    if (inside.x) { corner = 0u; }
    return corner;
}

float2 mirror(uint corner) {
    return float2(corner == 0u || corner == 3u ? -1.0 : 1.0, corner < 2u ? -1.0 : 1.0);
}

float2 radius_of(uint corner, float4 rx, float4 ry) {
    float2 radius = float2(rx[corner], ry[corner]);
    return all(radius > 0.0) ? radius : float2(0.0, 0.0);
}

uint shape_code(uint corner, float2 shape) {
    return ((uint)shape[corner >> 1u] >> ((corner & 1u) * 12u)) & 4095u;
}

float exponent(uint code) {
    return exp2(min(abs(float(code) - 2048.0) / 128.0, 9.97));
}

float corner_curve(float2 curve, float2 radius, uint code) {
    if (code == 2048u) {
        return (dot(curve / radius, (float2)1.0) - 1.0) / length(1.0 / radius);
    }
    float n = exponent(code);
    bool concave = code < 2048u;
    float2 u = max((concave ? radius - curve : curve) / radius, (float2)0.0);
    float m = max(max(u.x, u.y), 1e-6);
    float g = m * pow(dot(pow(max(u / m, (float2)1e-6), (float2)n), (float2)1.0), 1.0 / n);
    float2 slope = pow(max(u / g, (float2)1e-6), (float2)(n - 1.0)) / radius;
    float d = (g - 1.0) / length(slope);
    return concave ? -d : d;
}

float box_distance(float2 p, float4 box, float4 rx, float4 ry, float2 shape) {
    float2 hs = box.zw * 0.5;
    float2 from_center = p - box.xy - hs;
    uint corner = pick(from_center, hs, rx, ry);
    float2 radius = radius_of(corner, rx, ry);
    float2 edge = from_center * mirror(corner) - hs;
    float2 curve = edge + radius;
    uint code = shape_code(corner, shape);
    if (code != 0u && all(radius > 0.0)) {
        return max(max(edge.x, edge.y), corner_curve(curve, radius, code));
    }
    if (all(radius > 0.0) && all(curve > 0.0)) {
        float scaled = length(curve / radius);
        return scaled * (scaled - 1.0) / length(curve / (radius * radius));
    }
    return max(edge.x, edge.y);
}

float rounded_clip(float2 p, float4 box, float4 rx, float4 ry, float2 shape) {
    if (all(rx == 0.0)) {
        return 1.0;
    }
    return saturate(0.5 - box_distance(p, box, rx, ry, shape));
}

float either_speed(float a, float b) {
    if (a == 0.0) {
        return b;
    }
    if (b == 0.0) {
        return a;
    }
    return min(a, b);
}

float dash_coverage(float2 p, float4 rect, float4 rx, float4 ry, float4 widths, bool dotted, bool thin, float depth, float inner) {
    float period_widths = thin && !dotted ? 5.0 : dotted ? 2.0 : 3.0;
    float dash = (thin && !dotted ? 3.0 : dotted ? 1.0 : 2.0) / period_widths;
    float2 local = p - rect.xy;
    float2 hs = rect.zw * 0.5;
    float2 from_center = local - hs;
    uint corner = pick(from_center, hs, rx, ry);
    float2 radius = radius_of(corner, rx, ry);
    float2 curve = from_center * mirror(corner) - hs + radius;
    bool across = curve.x < curve.y;
    float t = 0.0;
    float speed = 0.0;
    float total = 0.0;
    bool closed = false;
    bool centered = false;
    // A dot is as wide as its side and centered in it.
    float dot_depth = depth;
    float dot_width = depth + inner;
    if (all(rx == 0.0)) {
        // Each side dashes by its own width. Like Chromium, the wider of two sides takes their corner, and sides of
        // equal width split it on the diagonal.
        float level = corner < 2u ? widths.x : widths.z;
        float upright = corner == 0u || corner == 3u ? widths.w : widths.y;
        bool in_level = local.y < widths.x || local.y > rect.w - widths.z;
        bool in_upright = local.x < widths.w || local.x > rect.z - widths.y;
        bool along = level == upright ? across : in_level && !(in_upright && upright > level);
        float width = along ? level : upright;
        float far = corner == 1u || corner == 2u ? rect.z - local.x : local.x;
        dot_depth = along ? (corner < 2u ? local.y : rect.w - local.y) : far;
        dot_width = width;
        speed = 1.0 / (period_widths * width);
        t = (along ? local.x : local.y) * speed;
        total = (along ? rect.z : rect.w) * speed - dash;
    } else {
        float4 side_speed = widths > 0.0 ? 1.0 / (period_widths * widths) : (float4)0.0;
        float4 corner_speed = float4(
            either_speed(side_speed.x, side_speed.y),
            either_speed(side_speed.z, side_speed.y),
            either_speed(side_speed.z, side_speed.w),
            either_speed(side_speed.x, side_speed.w));
        // Corners measure along the middle of the border.
        float middle = 0.5;
        float4 round_sweep = max((float4)0.0, (rx.yzwx + ry.yzwx) * 0.5 - middle * max(widths.xzzx, widths.yyww)) * (PI * 0.5) * corner_speed;
        // A square corner meets its sides at the middle of the border, half a width in from each edge.
        float4 square_sweep = -(widths.yzwx * side_speed.xyzw + widths.xyzw * side_speed.yzwx) * 0.5;
        float4 sweep = rx.yzwx * ry.yzwx == 0.0 ? square_sweep : round_sweep;
        float top_end = (rect.z - rx.x - rx.y) * side_speed.x;
        float right_start = top_end + sweep.x;
        float right_end = right_start + (rect.w - ry.y - ry.z) * side_speed.y;
        float bottom_start = right_end + sweep.y;
        float bottom_end = bottom_start + (rect.z - rx.z - rx.w) * side_speed.z;
        float left_start = bottom_end + sweep.z;
        float left_end = left_start + (rect.w - ry.w - ry.x) * side_speed.w;
        total = left_end + sweep.w;
        if (all(curve >= 0.0) && all(radius > 0.0)) {
            float2 flip = mirror(corner);
            float2 nearby = float2(flip.x < 0.0 ? widths.w : widths.y, flip.y < 0.0 ? widths.x : widths.z);
            float along = atan2(curve.y / radius.y, curve.x / radius.x) * max(0.0, (radius.x + radius.y) * 0.5 - middle * max(nearby.x, nearby.y));
            if (corner == 1u) {
                speed = corner_speed.x;
                t = right_start - along * speed;
            } else if (corner == 2u) {
                speed = corner_speed.y;
                t = right_end + along * speed;
            } else if (corner == 3u) {
                speed = corner_speed.z;
                t = left_start - along * speed;
            } else {
                speed = corner_speed.w;
                t = left_end + along * speed;
            }
        } else if (across) {
            if (corner < 2u) {
                speed = side_speed.x;
                t = (local.x - rx.x) * speed;
            } else {
                speed = side_speed.z;
                t = bottom_end - (local.x - rx.w) * speed;
            }
        } else if (corner == 0u || corner == 3u) {
            speed = side_speed.w;
            t = left_end - (local.y - ry.x) * speed;
        } else {
            speed = side_speed.y;
            t = right_start + (local.y - ry.y) * speed;
        }
        closed = all(rx * ry > 0.0);
        if (!closed) {
            // With a square corner, each side runs from the middle of one corner to the middle of the next, with a
            // dash centered in each corner, which keeps square corners solid.
            float4 ends = float4(right_start - sweep.x * 0.5, right_end + sweep.y * 0.5, left_start - sweep.z * 0.5, left_end + sweep.w * 0.5);
            if (t >= ends.w) {
                t -= total;
            }
            float start = ends.z;
            float end = ends.w;
            if (t < ends.x) {
                start = ends.w - total;
                end = ends.x;
            } else if (t < ends.y) {
                start = ends.x;
                end = ends.y;
            } else if (t < ends.z) {
                start = ends.y;
                end = ends.z;
            }
            t -= start;
            total = end - start;
            centered = true;
        }
    }
    if (closed) {
        // Like Chromium, a rounded border dashes its middle line as one closed path from the end of the top left
        // corner, clockwise. A whole number of dashes fits, with the gaps nearest to their length, and a short path
        // is solid.
        if (total <= dash * 2.0) {
            return 1.0;
        }
        float fewer = max(floor(total), 1.0);
        float more = fewer + 1.0;
        float period = total / (total / more > dash && abs(total / more - 1.0) <= abs(total / fewer - 1.0) ? more : fewer);
        // Dashes start at the start, and round dots are centered on it.
        bool round_dot = dotted && !thin;
        float from_start = t - (round_dot ? 0.0 : dash * 0.5);
        float from_dash = from_start - floor(from_start / period + 0.5) * period;
        if (round_dot) {
            return saturate(0.5 - (length(float2(from_dash / speed, dot_depth - dot_width * 0.5)) - dot_width * 0.5));
        }
        return saturate(0.5 - (abs(from_dash) - dash * 0.5) / speed);
    }
    if (total >= 1.0 || (centered && total > 0.0)) {
        float fewer = max(floor(total), 1.0);
        float count = (fewer + 1.0 - total) * fewer < (total - fewer) * (fewer + 1.0) ? fewer + 1.0 : fewer;
        float period = total / count;
        float from_dash = fmod(t + (centered ? period * 0.5 : (period - dash) * 0.5), period) - period * 0.5;
        if (dotted) {
            return saturate(0.5 - (length(float2(from_dash / speed, dot_depth - dot_width * 0.5)) - dot_width * 0.5));
        }
        return saturate(0.5 - (abs(from_dash) - dash * 0.5) / speed);
    }
    if (all(rx == 0.0) && total > dash) {
        float from_dash = fmod(t + (total - dash) * 0.5, total) - total * 0.5;
        return saturate(0.5 - (abs(from_dash) - dash * 0.5) / speed);
    }
    return 1.0;
}

float side_coverage(float2 local, float2 size, float4 widths, uint sides) {
    float4 depths = float4(local.y, size.x - local.x, size.y - local.y, local.x);
    float coverage = 0.0;
    [unroll] for (uint drawn = 0u; drawn < 4u; drawn++) {
        if ((sides & (1u << drawn)) == 0u || widths[drawn] <= 0.0) {
            continue;
        }
        float nearest = 1e6;
        [unroll] for (uint other = 0u; other < 4u; other++) {
            if ((sides & (1u << other)) != 0u || widths[other] <= 0.0) {
                continue;
            }
            float2 pair = float2(widths[drawn], widths[other]);
            float norm = ((drawn + other) & 1u) == 1u ? length(pair) : pair.x + pair.y;
            nearest = min(nearest, (depths[other] * pair.x - depths[drawn] * pair.y) / norm);
        }
        coverage = max(coverage, saturate(0.5 + nearest));
    }
    return coverage;
}

float4 box_color(float2 p, float4 rect, float4 rx, float4 ry, float2 shape, float4 fill, float4 border, float4 widths, uint flags) {
    float outer = box_distance(p, rect, rx, ry, shape);
    float4 base = premultiply(fill) * saturate(0.5 - outer);
    if (all(widths == 0.0)) {
        return base;
    }
    float4 w = widths == 0.0 ? (float4)-0.5 : widths;
    float4 padding = float4(rect.xy + w.wx, rect.zw - w.wx - w.yz);
    float4 inner_rx = max(rx - w.wyyw, (float4)0.0);
    float4 inner_ry = max(ry - w.xxzz, (float4)0.0);
    bool concave = false;
    if (any(shape != 0.0)) {
        float4 side = max(w.wyyw, (float4)0.0);
        float4 edge = max(w.xxzz, (float4)0.0);
        float4 reach = sqrt(1.0 / (rx * rx) + 1.0 / (ry * ry));
        float4 bevel_rx = max(rx * (1.0 + edge * reach - edge / ry) - side, (float4)0.0);
        float4 bevel_ry = max(ry * (1.0 + side * reach - side / rx) - edge, (float4)0.0);
        [unroll] for (uint corner = 0u; corner < 4u; corner++) {
            uint code = shape_code(corner, shape);
            if (code == 2048u && rx[corner] > 0.0 && ry[corner] > 0.0) {
                inner_rx[corner] = bevel_rx[corner];
                inner_ry[corner] = bevel_ry[corner];
            }
            concave = concave || (code != 0u && code < 2048u);
        }
    }
    float inner = box_distance(p, padding, inner_rx, inner_ry, shape);
    if (concave) {
        float2 hs = rect.zw * 0.5;
        float2 from_center = p - rect.xy - hs;
        uint corner = pick(from_center, hs, rx, ry);
        uint code = shape_code(corner, shape);
        float2 radius = radius_of(corner, rx, ry);
        if (code != 0u && code < 2048u && all(radius > 0.0)) {
            float2 flip = mirror(corner);
            float2 near = max(float2(flip.x < 0.0 ? w.w : w.y, flip.y < 0.0 ? w.x : w.z), (float2)0.0);
            float sides = box_distance(p, padding, (float4)0.0, (float4)0.0, (float2)0.0);
            inner = max(sides, corner_curve(from_center * flip - hs + radius, radius, code) + (near.x + near.y) * 0.5);
        }
    }
    float ring = saturate(0.5 + inner);
    if (ring <= 0.0) {
        return base;
    }
    float alpha = border.a;
    uint sides = (flags >> 8u) & 15u;
    if (sides != 0u) {
        alpha *= side_coverage(p - rect.xy, rect.zw, widths, sides);
    }
    uint style = flags & 15u;
    if (style == DOUBLE) {
        // Both lines take a whole number of pixels, like in Chromium.
        float width = inner - outer;
        float stroke = max(round(width / 3.0), 1.0);
        alpha *= saturate(0.5 - min(-outer - stroke, width - stroke + outer));
    } else if (style == DASHED || style == DOTTED) {
        alpha *= dash_coverage(p, rect, rx, ry, widths, style == DOTTED, (flags & THIN) != 0u, -outer, inner);
    }
    float4 fill_color = premultiply(fill);
    float4 over = float4(border.rgb * alpha, alpha) + fill_color * (1.0 - alpha);
    return lerp(fill_color, over, ring) * saturate(0.5 - outer);
}

// Abramowitz and Stegun 7.1.27.
float2 erf(float2 x) {
    float2 a = abs(x);
    float2 q = 1.0 + a * (0.278393 + a * (0.230389 + a * (0.000972 + a * 0.078108)));
    float2 q2 = q * q;
    return sign(x) * (1.0 - 1.0 / (q2 * q2));
}

// How far the box reaches out from its center on one side, at a row `row_y` below the center. The
// corners of the side are `top` and `bottom`, and a row between their curves reaches the straight edge.
float row_extent(uint top, uint bottom, float row_y, float2 hs, float4 rx, float4 ry, float2 shape) {
    uint corner = top;
    float edge = hs.y + row_y;
    if (edge >= ry[top]) {
        corner = bottom;
        edge = hs.y - row_y;
    }
    float2 radius = radius_of(corner, rx, ry);
    if (radius.y <= 0.0) {
        return hs.x;
    }
    float into = min(edge - radius.y, 0.0);
    uint code = shape_code(corner, shape);
    float bulge = radius.x * sqrt(max(0.0, 1.0 - into * into / (radius.y * radius.y)));
    if (code != 0u) {
        float n = exponent(code);
        float t = min(-into / radius.y, 1.0);
        bool concave = code < 2048u;
        float rest = 1.0 - pow(max(concave ? 1.0 - t : t, 1e-6), n);
        float reach = 0.0;
        if (rest > 0.0) {
            reach = pow(rest, 1.0 / n);
        }
        bulge = radius.x * (concave ? 1.0 - reach : reach);
    }
    return hs.x - radius.x + bulge;
}

float blurred_box(float2 p, float4 box, float4 rx, float4 ry, float2 shape, float sigma) {
    float2 hs = box.zw * 0.5;
    float2 from_center = p - box.xy - hs;
    float low = clamp(-3.0 * sigma, from_center.y - hs.y, from_center.y + hs.y);
    float high = clamp(3.0 * sigma, from_center.y - hs.y, from_center.y + hs.y);
    uint rows = any(shape != 0.0) ? 16u : 4u;
    float stride = (high - low) / float(rows);
    uint4 codes = uint4(shape_code(0u, shape), shape_code(1u, shape), shape_code(2u, shape), shape_code(3u, shape));
    bool mirrored = rx.x == rx.y && ry.x == ry.y && rx.w == rx.z && ry.w == ry.z && codes.x == codes.y && codes.w == codes.z;
    float sum = 0.0;
    [loop] for (uint row = 0u; row < rows; row++) {
        float y = low + (float(row) + 0.5) * stride;
        float row_y = from_center.y - y;
        float west = row_extent(0u, 3u, row_y, hs, rx, ry, shape);
        float east = mirrored ? west : row_extent(1u, 2u, row_y, hs, rx, ry, shape);
        float2 span = erf((from_center.x + float2(-east, west)) * (0.70710678 / sigma));
        sum += (span.y - span.x) * exp(-0.5 * y * y / (sigma * sigma));
    }
    return 0.5 * sum * stride / (sqrt(2.0 * PI) * sigma);
}

float wave_coverage(float2 p, float4 rect, float thickness) {
    float x = p.x - rect.x;
    float frequency = 2.0 * PI / (1.0 + 2.0 * floor(2.0 * thickness + 1.0));
    float amplitude = 0.2887 * (0.5 + floor(3.0 * thickness + 1.0));
    float slope = amplitude * frequency * cos(x * frequency);
    float gap = (p.y - rect.y - rect.w * 0.5 - amplitude * sin(x * frequency)) / sqrt(1.0 + slope * slope);
    return saturate(0.5 - (abs(gap) - thickness * 0.5));
}

Varyings draw_vertex(uint index : SV_VertexID, Instance instance) {
    uint kind = (uint)instance.info.x;
    float4 area = instance.rect;
    if (kind == SHADOW) {
        if (((uint)instance.info.y & 1u) != 0u) {
            area = instance.aux;
        } else {
            float spread = instance.info.z * 3.0;
            area = float4(instance.rect.xy - spread, instance.rect.zw + spread * 2.0);
        }
    }
    float2 low = max(area.xy, instance.clip_box.xy);
    float2 high = max(low, min(area.xy + area.zw, instance.clip_box.xy + instance.clip_box.zw));
    float2 at = lerp(low, high, strip_corner(index));
    Varyings o;
    o.position = to_clip_space(at);
    o.texel = instance.aux.xy + (at - instance.rect.xy) / instance.rect.zw * instance.aux.zw;
    o.rect = instance.rect;
    o.rx = instance.rx;
    o.ry = instance.ry;
    // A gradient keeps its shape and ramp in the color slots.
    o.color = kind == GRADIENT ? instance.color : target_color(instance.color);
    o.border_color = kind == GRADIENT ? instance.border_color : target_color(instance.border_color);
    o.aux = instance.aux;
    o.aux_rx = instance.aux_rx;
    o.aux_ry = instance.aux_ry;
    o.info = instance.info;
    o.rounded = instance.rounded;
    o.rounded_rx = instance.rounded_rx;
    o.rounded_ry = instance.rounded_ry;
    o.shape = instance.shape;
    if (kind == BOX && all(instance.rx == 0.0) && all(instance.aux == 0.0) && all(instance.rounded_rx == 0.0)) {
        o.info.x = float(FILL);
    }
    return o;
}

float4 draw_fragment(Varyings v) : SV_Target {
    uint kind = (uint)v.info.x;
    if (kind == FILL) {
        return premultiply(v.color);
    }
    float2 p = v.position.xy + globals.viewport.xy;
    uint flags = (uint)v.info.y;
    float4 color;
    if (kind == BOX) {
        color = box_color(p, v.rect, v.rx, v.ry, v.shape.xy, v.color, v.border_color, v.aux, flags);
    } else if (kind == SHADOW) {
        float caster = saturate(0.5 - box_distance(p, v.aux, v.aux_rx, v.aux_ry, v.shape.xy));
        bool inset = (flags & 1u) != 0u;
        // An outer shadow is hidden under its box, which most of its quad covers.
        if (!inset && caster >= 1.0) {
            return float4(0.0, 0.0, 0.0, 0.0);
        }
        float shape;
        if (v.info.z < 0.25) {
            shape = saturate(0.5 - box_distance(p, v.rect, v.rx, v.ry, v.shape.xy));
        } else {
            shape = blurred_box(p, v.rect, v.rx, v.ry, v.shape.xy, v.info.z);
        }
        color = premultiply(v.color) * (inset ? (1.0 - shape) * caster : shape * (1.0 - caster));
    } else if (kind == LINE) {
        color = premultiply(v.color);
        if ((flags & 1u) != 0u) {
            color *= wave_coverage(p, v.rect, v.info.z);
        } else if ((flags & 6u) != 0u) {
            float x = p.x - v.rect.x - v.aux.x * 0.5;
            float2 spot = float2(x - round(x / v.aux.y) * v.aux.y, p.y - v.rect.y - v.rect.w * 0.5);
            color *= saturate(0.5 + v.aux.x * 0.5 - ((flags & 4u) != 0u ? length(spot) : abs(spot.x)));
        }
    } else if (kind == GLYPH) {
        float coverage = t0.SampleLevel(filtered, v.texel / texture_size(t0), 0.0).r;
        float ink = dot(v.color.rgb, REC709) * 2.0 - 1.0;
        coverage = saturate(coverage + coverage * (1.0 - coverage) * ink * globals.text_contrast);
        color = premultiply(v.color) * coverage;
    } else if (kind == GRADIENT) {
        // The place in the tile. Gaps of `space` and the outside of a tile that doesn't repeat draw nothing.
        // Tiles without gaps cover all, also where float error puts a pixel past the tile.
        float2 size = v.aux_rx.zw;
        float2 step = v.aux_ry.xy;
        bool2 repeats = step > 0.0;
        float2 q = p - v.rect.xy - v.aux_rx.xy;
        q = repeats ? q - floor(q / max(step, 1e-6)) * step : q;
        bool2 open = repeats && step <= size + 0.01;
        if (any(!open && (q < 0.0 || q >= size))) {
            return float4(0.0, 0.0, 0.0, 0.0);
        }
        float2 d = q - v.color.xy;
        float s;
        uint shape = flags & 3u;
        if (shape == 0u) {
            s = dot(d, v.color.zw);
        } else if (shape == 1u) {
            s = length(float2(d.x, d.y * v.color.z));
        } else {
            s = frac((atan2(d.x, -d.y) - v.color.z) / (2.0 * PI)) * 360.0;
        }
        float t = s * v.border_color.x + v.border_color.y;
        t = (flags & 4u) != 0u ? frac(t) : saturate(t);
        // Two texels of the ramp, which wraps into rows, mixed by hand. Each has 16 bits: the high bytes, and
        // the low bytes in as many rows below them.
        float last = v.aux_ry.z - 1.0;
        float at = t * last;
        float low = min(floor(at), last - 1.0);
        uint width = (uint)v.aux_ry.w;
        uint rows = ((uint)v.aux_ry.z + width - 1u) / width;
        uint a = (uint)low;
        uint b = a + 1u;
        int2 base = (int2)v.aux.xy;
        int2 ta = base + int2(a % width, a / width);
        int2 tb = base + int2(b % width, b / width);
        int2 below = int2(0, (int)rows);
        float4 pa = t1.Load(int3(ta, 0)) * 256.0 + t1.Load(int3(ta + below, 0));
        float4 pb = t1.Load(int3(tb, 0)) * 256.0 + t1.Load(int3(tb + below, 0));
        float4 pixel = lerp(pa, pb, at - low) / 257.0;
        bool wide = globals.wide != 0.0;
        if (wide != ((flags & 8u) != 0u) && pixel.a > 0.0) {
            float3 c = pixel.rgb / pixel.a;
            pixel.rgb = (wide ? to_p3(c) : gamut(c, P3_TO_SRGB)) * pixel.a;
        }
        float alpha = v.info.z;
        if (any(v.rx != 0.0)) {
            alpha *= saturate(0.5 - box_distance(p, v.rect, v.rx, v.ry, v.shape.xy));
        }
        color = pixel * alpha;
        // Like Chrome, gradients dither with Skia's 8x8 ordered pattern, by less than half a level.
        uint x = (uint)p.x;
        uint y = (uint)p.y ^ x;
        uint m = ((y & 1u) << 5u) | ((x & 1u) << 4u) | ((y & 2u) << 2u) | ((x & 2u) << 1u) | ((y & 4u) >> 1u) | ((x & 4u) >> 2u);
        float dither = ((float)m * (2.0 / 128.0) - 63.0 / 128.0) / 255.0;
        color = float4(clamp(color.rgb + dither, 0.0, color.a), color.a);
    } else {
        // A pixelated image samples the center of its nearest texel. Edges sample only their own
        // image, not the atlas around it, so a scaled image keeps solid edges.
        float2 texel = clamp((flags & 4u) != 0u ? floor(v.texel) + 0.5 : v.texel, v.aux.xy + 0.5, max(v.aux.xy + 0.5, v.aux.xy + v.aux.zw - 0.5));
        float4 pixel = t1.SampleLevel(filtered, texel / texture_size(t1), 0.0);
        if ((flags & 2u) != 0u && pixel.a > 0.0) {
            pixel = float4(pixel.rgb / pixel.a, pixel.a);
        }
        bool p3 = (flags & 8u) != 0u;
        if (globals.wide != 0.0 && !p3) {
            pixel = float4(to_p3(pixel.rgb), pixel.a);
        } else if (globals.wide == 0.0 && p3) {
            pixel = float4(gamut(pixel.rgb, P3_TO_SRGB), pixel.a);
        }
        float alpha = pixel.a * v.info.z;
        if (any(v.rx != 0.0)) {
            alpha *= saturate(0.5 - box_distance(p, v.rect, v.rx, v.ry, v.shape.xy));
        }
        color = float4(pixel.rgb * alpha, alpha);
    }
    return color * rounded_clip(p, v.rounded, v.rounded_rx, v.rounded_ry, v.shape.zw);
}

struct Placed {
    float4 position : SV_Position;
    float2 local : TEXCOORD0;
    // The premultiplied shadow color of the target.
    nointerpolation float4 shadow : TEXCOORD1;
};

Placed composite_vertex(uint index : SV_VertexID) {
    float2 local = composite.bounds.xy + strip_corner(index) * composite.bounds.zw;
    float4 q = mul(composite.transform, float4(local, 0.0, 1.0));
    float2 at = q.xy - globals.viewport.xy * q.w;
    Placed o;
    o.position = float4(at.x / globals.viewport.z * 2.0 - q.w, q.w - at.y / globals.viewport.w * 2.0, 0.0, q.w);
    o.local = local;
    float4 shadow = composite.shadow_color;
    o.shadow = shadow;
    if (globals.wide != 0.0 && shadow.a > 0.0) {
        o.shadow = premultiply(float4(to_p3(shadow.rgb / shadow.a), shadow.a));
    }
    return o;
}

float4 layer_pixel(Texture2D source, float2 at, float4 rect) {
    float2 uv = (at - rect.xy) / rect.zw;
    if (any(uv < 0.0) || any(uv > 1.0)) {
        return (float4)0.0;
    }
    return source.SampleLevel(filtered, uv, 0.0);
}

// Reflects `at` into `edge`, the backdrop-filter edge mode. An empty `edge` keeps `at`.
float2 edge_mirror(float2 at, float4 edge) {
    if (edge.z <= 0.0) {
        return at;
    }
    float2 span = max(edge.zw - 1.0, 0.0);
    return edge.xy + 0.5 + clamp(span - abs(span - abs(at - edge.xy - 0.5)), 0.0, span);
}

float4 gaussian(Texture2D source, float2 at, float2 direction, float sigma, float texel, float4 rect, float4 edge) {
    if (sigma < 0.25) {
        return layer_pixel(source, at, rect);
    }
    float reach = ceil(3.0 * sigma / texel);
    float taps = min(reach, 32.0);
    float stride = reach / taps * texel;
    float4 sum = layer_pixel(source, at, rect);
    float total = 1.0;
    [loop] for (float tap = 1.0; tap <= taps; tap += 1.0) {
        float offset = tap * stride;
        float weight = exp(-0.5 * offset * offset / (sigma * sigma));
        sum += (layer_pixel(source, edge_mirror(at + direction * offset, edge), rect) + layer_pixel(source, edge_mirror(at - direction * offset, edge), rect)) * weight;
        total += 2.0 * weight;
    }
    return sum / total;
}

float luminosity(float3 c) {
    return dot(c, float3(0.3, 0.59, 0.11));
}

float3 with_luminosity(float3 c, float l) {
    float3 result = c + (l - luminosity(c));
    float center = luminosity(result);
    float low = min(min(result.r, result.g), result.b);
    float high = max(max(result.r, result.g), result.b);
    if (low < 0.0) {
        result = center + (result - center) * center / (center - low);
    }
    if (high > 1.0) {
        result = center + (result - center) * (1.0 - center) / (high - center);
    }
    return result;
}

float chroma(float3 c) {
    return max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b);
}

float3 with_chroma(float3 c, float s) {
    float low = min(min(c.r, c.g), c.b);
    float span = max(max(c.r, c.g), c.b) - low;
    if (span <= 0.0) {
        return (float3)0.0;
    }
    return (c - low) * s / span;
}

float3 hard_light(float3 b, float3 s) {
    float3 doubled = 2.0 * s;
    return s <= 0.5 ? b * doubled : b + doubled - 1.0 - b * (doubled - 1.0);
}

float3 soft_light(float3 b, float3 s) {
    float3 d = b <= 0.25 ? ((16.0 * b - 12.0) * b + 4.0) * b : sqrt(b);
    return s <= 0.5 ? b - (1.0 - 2.0 * s) * b * (1.0 - b) : b + (2.0 * s - 1.0) * (d - b);
}

float3 blend_colors(float3 b, float3 s, uint mode) {
    float3 one = (float3)1.0;
    float3 zero = (float3)0.0;
    switch (mode) {
        case 1u: return b * s;
        case 2u: return b + s - b * s;
        case 3u: return hard_light(s, b);
        case 4u: return min(b, s);
        case 5u: return max(b, s);
        case 6u: return b <= zero ? zero : (s >= one ? one : min(one, b / max(one - s, (float3)1e-6)));
        case 7u: return b >= one ? one : (s <= zero ? zero : one - min(one, (one - b) / max(s, (float3)1e-6)));
        case 8u: return hard_light(b, s);
        case 9u: return soft_light(b, s);
        case 10u: return abs(b - s);
        case 11u: return b + s - 2.0 * b * s;
        case 12u: return with_luminosity(with_chroma(s, chroma(b)), luminosity(b));
        case 13u: return with_luminosity(with_chroma(b, chroma(s)), luminosity(b));
        case 14u: return with_luminosity(s, luminosity(b));
        case 15u: return with_luminosity(b, luminosity(s));
        default: return s;
    }
}

float4 composite_fragment(Placed v) : SV_Target {
    Composite c = composite;
    float2 p = v.position.xy + globals.viewport.xy;
    if (any(p < c.content_mask.xy) || any(p > c.content_mask.xy + c.content_mask.zw)) {
        return (float4)0.0;
    }
    float4 color;
    if ((c.flags & COMPOSITE_BACKDROP) != 0u) {
        color = gaussian(t0, p, float2(0.0, 1.0), c.blur, 1.0, c.source_rect, c.shadow);
    } else if ((c.flags & COMPOSITE_SHADOW) != 0u) {
        color = v.shadow * gaussian(t0, v.local - c.shadow.xy, float2(0.0, 1.0), c.blur, 1.0, c.source_rect, (float4)0.0).a;
    } else {
        color = gaussian(t0, v.local, float2(0.0, 1.0), c.blur, 1.0, c.source_rect, (float4)0.0);
    }
    if ((c.flags & COMPOSITE_MATRIX) != 0u && color.a > 0.0) {
        float4 mapped = saturate(mul(c.color_matrix, float4(color.rgb / color.a, color.a)) + c.color_offset);
        color = premultiply(mapped);
    }
    float coverage = c.opacity * rounded_clip(p, c.rounded_mask, c.rounded_rx, c.rounded_ry, c.shapes.zw);
    if ((c.flags & COMPOSITE_CLIP) != 0u) {
        coverage *= saturate(0.5 - box_distance(v.local, c.clip_box, c.clip_rx, c.clip_ry, c.shapes.xy));
    }
    if ((c.flags & COMPOSITE_MASK) != 0u) {
        float2 at = (v.local - c.mask_rect.xy) / c.mask_rect.zw;
        if (any(at < 0.0) || any(at > 1.0)) {
            coverage = 0.0;
        } else {
            float2 uv = (c.mask_tile.xy + at * c.mask_tile.zw) / texture_size(t1);
            coverage *= t1.SampleLevel(filtered, uv, 0.0).a;
        }
    }
    color *= coverage;
    if ((c.flags & COMPOSITE_BLEND) != 0u && color.a > 0.0) {
        float4 below = t2.SampleLevel(filtered, (p - c.backdrop_rect.xy) / c.backdrop_rect.zw, 0.0);
        if (c.blend == 16u) {
            // The source-over blend of the result gives the sums of the colors and of the alphas.
            float kept = below.a < 1.0 ? max(1.0 - color.a - below.a, 0.0) / (1.0 - below.a) : 1.0 - color.a;
            return float4(min(color.rgb + below.rgb, (float3)1.0) - below.rgb * kept, 1.0 - kept);
        }
        float3 b = below.a > 0.0 ? below.rgb / below.a : (float3)0.0;
        float3 s = color.rgb / color.a;
        float3 mixed = (1.0 - below.a) * s + below.a * saturate(blend_colors(b, s, c.blend));
        color = float4(mixed * color.a, color.a);
    }
    return color;
}

float4 blur_vertex(uint index : SV_VertexID) : SV_Position {
    return to_clip_space(blur.region.xy + strip_corner(index) * blur.region.zw);
}

float4 blur_fragment(float4 position : SV_Position) : SV_Target {
    float2 at = globals.viewport.xy + position.xy * blur.scale;
    return gaussian(t0, at, blur.direction, blur.sigma, blur.scale, blur.source_rect, blur.edge);
}
