// Everything the dock draws. Compiled by build.rs, so nothing is compiled when
// the app starts. Colours are premultiplied by alpha.

cbuffer Quad : register(b0) {
    float4 rect;  // where it is drawn: x, y, width, height in pixels
    float4 uv;    // the part of the picture: left, top, right, bottom
    float4 color;
    float4 shape; // centre and half size of a rounded box
    float4 a;     // meaning depends on the shader
    float4 b;
    float4 scene; // where the surface lies on the wallpaper strip, 1 / its size
    float4 view;  // 2 / surface size, pixels per unit
};

Texture2D pic : register(t0);
Texture2D soft : register(t1);
SamplerState edge : register(s0);  // repeats the last pixel
SamplerState clear : register(s1); // transparent outside

struct Out {
    float4 at : SV_Position;
    float2 uv : TEXCOORD0;
};

Out place(float2 at, float2 t) {
    Out o;
    o.at = float4(at.x * view.x - 1, 1 - at.y * view.y, 0, 1);
    o.uv = t;
    return o;
}

Out quad(uint i : SV_VertexID) {
    float2 c = float2(i & 1, i >> 1);
    return place(rect.xy + c * rect.zw, lerp(uv.xy, uv.zw, c));
}

// ---------------------------------------------------------------------------
// Rounded boxes. Corners use a power a little above 2, so they flow into the
// sides instead of starting suddenly. Boxes that are round all the way are real
// circles.

float power(float2 half_size, float r) {
    return lerp(2.5, 2.0, saturate((r / min(half_size.x, half_size.y) - 0.8) * 5));
}

float box(float2 p, float2 half_size, float r) {
    float2 q = abs(p) - half_size + r;
    float2 m = max(q, 0);
    float k = power(half_size, r);
    float corner = pow(pow(m.x, k) + pow(m.y, k), 1 / k);
    return corner + min(max(q.x, q.y), 0) - r;
}

// Points straight out of the box.
float2 outward(float2 p, float2 half_size, float r) {
    float2 q = abs(p) - half_size + r;
    float2 m = q.x > 0 && q.y > 0 ? pow(q, power(half_size, r) - 1) : (q.x > q.y ? float2(1, 0) : float2(0, 1));
    return normalize(m) * float2(p.x < 0 ? -1 : 1, p.y < 0 ? -1 : 1);
}

float luma(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }

// ---------------------------------------------------------------------------
// Glass. color = tint and how strong it is.
// a = corner radius, opacity, light of the rim, shadow
// b = cursor x, y, its glow, unused

float4 glass(Out i) : SV_Target {
    float unit = view.z;
    float2 p = i.at.xy - shape.xy;
    float r = a.x;
    float d = box(p, shape.zw, r);

    // Shadow: falls a little below the glass.
    float ds = box(p - float2(0, 5 * unit), shape.zw, r);
    float shadow = a.w * pow(saturate(1 - max(ds, 0) / (24 * unit)), 3);
    if (d > 1) return float4(0, 0, 0, shadow * a.y);

    // The rim is a round edge. The nearer to it, the more it bends the light
    // towards the middle, and each colour a little differently.
    float bezel = min(17 * unit, shape.w);
    float t = 1 - saturate(-d / bezel);
    float bend = 1 - sqrt(saturate(1 - t * t));
    float2 n = outward(p, shape.zw, r);
    float2 shift = -n * bend * 34 * unit;
    float3 clean, frost;
    [unroll] for (int c = 0; c < 3; c++) {
        float2 s = (i.at.xy + shift * (0.90 + 0.10 * c) - scene.xy) * scene.zw;
        clean[c] = pic.SampleLevel(edge, s, 0)[c];
        frost[c] = soft.SampleLevel(edge, s, 0)[c];
    }
    float3 col = lerp(frost, clean, 0.75 * smoothstep(0.0, 0.8, bend));
    col = lerp(luma(col).xxx, col, 1.3);
    col = lerp(col, color.rgb, color.a);

    // Light from the upper left, and what passes through to the lower right.
    float y = p.y / shape.w * 0.5 + 0.5;
    float facing = dot(n, normalize(float2(-0.55, -0.85)));
    float line_ = saturate(1 - abs(d + 0.8 * unit) / (1.0 * unit));
    float spec = 0.16 + 0.70 * pow(saturate(facing), 2) + 0.42 * pow(saturate(-facing), 3);
    col += a.z * line_ * spec;
    col += a.z * 0.13 * exp(d / (5 * unit)) * (0.35 + saturate(facing));
    col += a.z * 0.05 * (1 - y);
    col *= 1 - 0.10 * exp(d / (3.5 * unit)) * saturate(-facing);

    // A soft light that follows the cursor.
    float2 g = i.at.xy - b.xy;
    col += b.z * exp(-dot(g, g) / pow(78 * unit, 2)) * (0.10 + 0.35 * line_);

    // A trace of noise hides colour steps.
    col += (frac(52.9829189 * frac(dot(i.at.xy, float2(0.06711056, 0.00583715)))) - 0.5) / 255;

    float cover = saturate(0.5 - d);
    return lerp(float4(0, 0, 0, shadow), float4(saturate(col), 1), cover) * a.y;
}

// ---------------------------------------------------------------------------
// A picture. color tints it. a = opacity, brightness, shadow, blur of the shadow
// b.x = 1 if it is drawn smaller or larger than it is, b.y = corner radius

float4 sprite(Out i) : SV_Target {
    // Four samples inside each pixel: sharp, but edges stay smooth in motion.
    float2 dx = ddx(i.uv) * b.x, dy = ddy(i.uv) * b.x;
    float4 t = pic.SampleBias(clear, i.uv + 0.125 * dx + 0.375 * dy, -0.9 * b.x)
             + pic.SampleBias(clear, i.uv - 0.125 * dx - 0.375 * dy, -0.9 * b.x)
             + pic.SampleBias(clear, i.uv + 0.375 * dx - 0.125 * dy, -0.9 * b.x)
             + pic.SampleBias(clear, i.uv - 0.375 * dx + 0.125 * dy, -0.9 * b.x);
    t *= 0.25;
    t.rgb *= a.y;
    t *= float4(color.rgb * color.a, color.a);
    if (b.y > 0) t *= saturate(0.5 - box(i.at.xy - shape.xy, shape.zw, b.y));
    if (a.z > 0) {
        float s = pic.SampleLevel(clear, i.uv - float2(0, 0.035), a.w).a * a.z;
        t.a += s * (1 - t.a);
    }
    return t * a.x;
}

// ---------------------------------------------------------------------------
// A plain rounded box. a = corner radius, opacity, brightness of a thin rim, and
// the thickness if only the outline is drawn

float4 plain(Out i) : SV_Target {
    float d = box(i.at.xy - shape.xy, shape.zw, a.x);
    float4 col = float4(color.rgb * color.a, color.a);
    float rim = saturate(1 - abs(d + 0.5 * view.z) / view.z) * a.z;
    col = col * (1 - rim) + rim;
    float hollow = a.w > 0 ? saturate(d + a.w + 0.5) : 1;
    return col * saturate(0.5 - d) * hollow * a.y;
}

// ---------------------------------------------------------------------------
// A window being poured into the dock, drawn as rows that slide along two
// curves. rect = the window, shape = left, right and top of the icon, where it
// ends. a = opacity, how far it is bent, how far it has slid

static const uint ROWS = 96;

Out pour(uint i : SV_VertexID) {
    float v = (i >> 1) / (float)ROWS;
    float side = i & 1;
    float top = rect.y, end = shape.z;
    float y = min(top + v * rect.w + a.z * (end - top), end);
    float s = smoothstep(0, 1, saturate((y - top) / max(end - top, 1)));
    float left = lerp(rect.x, shape.x, s * a.y);
    float right = lerp(rect.x + rect.z, shape.y, s * a.y);
    return place(float2(lerp(left, right, side), y), float2(side, v));
}

float4 poured(Out i) : SV_Target {
    return float4(pic.Sample(edge, i.uv).rgb, 1) * a.x;
}
