// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
// PLAIN leaves out the live light, which the bar and the cards do not have. Every start waits for that part only.
tbuffer Scene : register(t3) {   // no cbuffer: Intel's driver builds the numbers of one into the shader, over and over while they change
    float2 light; float count; float scale;
    float4 box[MANY];    // centre x, y, half width, half height
    float4 look[MANY];   // corner radius, opacity, brightness (0 dark, 1 light), edge depth
    float4 fill[MANY];   // tint (0 clear water, 1 readable surface), frost radius, cos and sin of its angle
    float4 form[MANY];   // how much of it is an arrow, its size, whether it is the live light, and how much light runs in its edge
    float4 helmet;    // centre x, y, size, opacity
    float4 more;      // how much of its light is inside; where a fast light came from, and its strength
};
static const float3 TIP = float3(0.90, 1, 1), CYAN = float3(0, 0.89, 0.996), TAIL = float3(0, 0.62, 1);
static const float3 NIGHT = float3(0, 0.07, 0.22);
static const float2 ARROW[4] = {   // a pointer whose tip is up and to the left
    float2(-0.42, -0.42), float2(0.50, -0.05), float2(0.05, 0.05), float2(-0.05, 0.50)
};
Texture2D desk : register(t0);
Texture2D helmetLit : register(t1);
Texture2D helmetEmpty : register(t2);
SamplerState linearClamp : register(s0);

float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 p = float2((id << 1) & 2, id & 2);
    return float4(p * float2(2, -2) + float2(-1, 1), 0, 1);
}

float arrow(float2 p) {
    float d = dot(p - ARROW[0], p - ARROW[0]), side = 1;
    for (int i = 0, j = 3; i < 4; j = i, i++) {
        float2 e = ARROW[j] - ARROW[i], w = p - ARROW[i];
        float2 b = w - e * saturate(dot(w, e) / dot(e, e));
        d = min(d, dot(b, b));
        bool3 c = bool3(p.y >= ARROW[i].y, p.y < ARROW[j].y, e.x * w.y > e.y * w.x);
        if (all(c) || !any(c)) side = -side;
    }
    return side * sqrt(d);
}

float2 turned(float2 p, int i) {   // into the shape's own, unrotated space
    float2 q = p - box[i].xy; float c = fill[i].z, s = fill[i].w;
    return float2(q.x * c + q.y * s, q.y * c - q.x * s);
}

float rounded(float2 p, int i) {
    float r = look[i].x;
    float2 q = turned(p, i);
    float pointer = 0;
#ifndef PLAIN
    [branch] if (form[i].x > 0) pointer = (arrow(q / form[i].y) - 0.085) * form[i].y;
#endif
    q = abs(q) - (box[i].zw - r);
    float plain = length(max(q, 0)) + min(max(q.x, q.y), 0) - r;
    return lerp(plain, pointer, form[i].x);   // blending the two melts one into the other
}

// Distance to the glass, negative inside. Shapes that come close flow together.
float surface(float2 p) {
    float d = 1e5, k = 20 * scale;
    for (int i = 0; i < (int)count; i++) {
        float e = rounded(p, i);
        k = min(k, look[i].w * (form[i].z > 0 ? 0.7 : 1.2));   // small glass, thin necks
        float h = max(k - abs(d - e), 0) / k;
        d = min(d, e) - h * h * k * 0.25;
    }
    return d;
}

// The live light, as in the helmet: white at the tip, then cyan, held by a bright edge of glass.
float3 lit(float2 p, int i, float3 under) {
    float e = rounded(p, i), u = 1 - saturate(-e / look[i].w);
    float2 g = float2(rounded(p + float2(1, 0), i) - rounded(p - float2(1, 0), i),
                      rounded(p + float2(0, 1), i) - rounded(p - float2(0, 1), i));
    float facing = dot(normalize(g + 1e-6), light);
    float along = saturate(dot(turned(p, i) / form[i].y + 0.42, 0.7071) / 0.92);
    float3 c = lerp(lerp(TIP, CYAN, saturate(along / 0.5)), TAIL, saturate(along * 2 - 1));
    c = lerp(under, c, 0.95 - 0.30 * u * u) + 0.30 * pow(u, 3) * saturate(-facing);
    float edging = 1 - smoothstep(0.6 * scale, 1.7 * scale, abs(e + 1.0 * scale));
    return saturate(lerp(c, 1, edging * (0.70 + 0.30 * abs(facing))));
}

// Light that runs in the edge of clear glass, or fills it when it is thin.
float3 threaded(float2 p, int i, float3 under) {
    float e = rounded(p, i), full = saturate(fill[i].x);
    float band = exp(-pow((e + 1.9 * scale) / (1.1 * scale), 2)), wash = exp(e / (9 * scale));
    float3 cyan = lerp(CYAN, lerp(CYAN, TAIL, 0.55), look[i].z);   // deeper where it has to show on white
    float3 c = lerp(under, cyan, max(0.20 * wash, full));
    c = lerp(c, cyan, saturate(band * 1.25));
    float edging = 1 - smoothstep(0.35 * scale, 1.0 * scale, abs(e + 0.5 * scale));
    return saturate(lerp(c, 1, 0.80 * edging * (1 - 0.6 * full)));
}

float3 behind(float2 p, float2 bend, float blur, float split) {
    uint w, h, n; desk.GetDimensions(0, w, h, n);
    float2 size = float2(w, h);
    float lod = max(0, log2(max(blur, 1) * 0.55));
    float3 sum = 0;
    [branch] if (split <= 0) {   // the flat middle does not split colours
        for (int j = 0; j < 12; j++) {
            float a = j * 2.39996, r = blur * sqrt((j + 0.5) / 12);
            sum += desk.SampleLevel(linearClamp, (p + float2(cos(a), sin(a)) * r) / size, lod).rgb;
        }
        return sum / 12;
    }
    for (int i = 0; i < 12; i++) {
        float a = i * 2.39996, r = blur * sqrt((i + 0.5) / 12);
        float2 o = p + float2(cos(a), sin(a)) * r;
        sum.r += desk.SampleLevel(linearClamp, (o + bend * (1 + split)) / size, lod).r;
        sum.g += desk.SampleLevel(linearClamp, (o + bend) / size, lod).g;
        sum.b += desk.SampleLevel(linearClamp, (o + bend * (1 - split)) / size, lod).b;
    }
    return sum / 12;
}

// What the eye keeps of a light that moves fast: a streak that thins out behind it.
float streak(float2 p) {
    if (more.w <= 0) return 0;
    for (int i = 0; i < (int)count; i++) {
        if (form[i].z <= 0) continue;
        float2 head = box[i].xy, back = more.yz;
        float t = saturate(dot(p - head, back) / dot(back, back));
        float away = length(p - head - back * t) / (lerp(8, 1.5, t) * scale);
        return more.w * (1 - t) * (1 - t) * exp(-away * away);
    }
    return 0;
}

static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// Text has to stay readable where a card lies half over something bright, or half over something
// dark. How much to turn that part down: nothing up to the knee, then ever more.
float held(float luma, float thick) {
    float knee = lerp(0.30, 0.22, thick), room = lerp(0.14, 0.11, thick);
    float over = max(luma - knee, 0);
    return (min(luma, knee) + room * (1 - exp(-over / room))) / max(luma, 1e-3);
}

float4 glass(float2 p) {
    float4 mix = 0; float2 filling = 0; float dark = 0, total = 1e-6, halo = 0, wash = 0;
    float d = 1e5, k = 20 * scale;
    for (int i = 0; i < (int)count; i++) {
        float e = rounded(p, i);
        k = min(k, look[i].w * (form[i].z > 0 ? 0.7 : 1.2));   // small glass, thin necks
        float h = max(k - abs(d - e), 0) / k;
        d = min(d, e) - h * h * k * 0.25;
        float w = exp(-max(e, -6 * scale) / (4 * scale));
        mix += look[i] * w; filling += fill[i].xy * w; dark += form[i].z * w; total += w;
        halo = max(halo, max(form[i].z, 0.85 * form[i].w) * look[i].y * exp(-max(e, 0) / (7 * scale)));
        if (e < 0) wash = max(wash, 0.20 * form[i].w * look[i].y * exp(e / (9 * scale)));
    }
    if (d > 48 * scale) return 0;
    mix /= total; filling /= total; dark /= total;
    float opacity = mix.y, bright = mix.z, depth = mix.w, tint = filling.x, frost = filling.y;
    float cover = saturate(0.5 - d), u = 1 - saturate(-d / depth);

    // Clear water is truly clear in the middle: what is there is the desktop itself.
    [branch] if (u <= 0 && tint < 0.03) return float4(CYAN * wash, wash);

    float4 around = 0;
    [branch] if (cover < 1 || opacity < 0.996) {
        // Small glass sits close to the desktop, so its shadow is short.
        float lift = saturate(depth / (17 * scale)); lift *= lift;
        float below = max(surface(p - float2(0, 7 * lift * scale)), 0) / ((3 + 17 * lift) * scale);
        float shadow = (0.15 + 0.17 * dark) * exp(-below * below) * lerp(0.6, 1, saturate(tint));
        float outline = 0.07 + 0.30 * saturate(1 - tint) + 0.40 * dark;
        shadow = saturate(shadow + outline * exp(-max(d, 0) / ((dark > 0.5 ? 0.8 : 1.2) * scale))) * opacity;
        shadow *= 1 - cover;   // glass that is still appearing shows the desktop, not its own shadow
        halo *= 0.38;
        around = float4(CYAN * halo + NIGHT * dark * shadow * (1 - halo), halo + shadow * (1 - halo));
        if (cover <= 0) return around;
    }

    float2 g = 0, bend = 0; float facing = 0;
    [branch] if (u > 0) {
        g = float2(surface(p + float2(1, 0)) - surface(p - float2(1, 0)),
                   surface(p + float2(0, 1)) - surface(p - float2(0, 1)));
        g = normalize(g + 1e-6);
        facing = dot(g, light);
        // A convex edge: steep at the rim, flat towards the middle. Snell's law does the rest.
        float n = 2.5, dome = max(1 - pow(u, n), 1e-3);
        float height = pow(dome, 1 / n), slope = min(pow(u, n - 1) / pow(dome, 1 - 1 / n), 6);
        float3 ray = refract(float3(0, 0, -1), normalize(float3(g * slope, 1)), 1 / 1.5);
        bend = ray.xy / -ray.z * (height + 1.1) * depth;
    }

    float3 c = behind(p, bend, frost * lerp(1, 0.2, u) * scale + 0.6 * saturate(frost), 0.12 * u);
    float luma = dot(c, LUMA);
    c = lerp(luma.xxx, c, 1 + 0.25 * saturate(tint));
    float thick = saturate((tint - 1) * 2);   // a card with small text lets less of the desktop through
    float3 night = c * lerp(0.60, 0.36, thick) + 0.065, day = c * lerp(0.58, 0.34, thick) + lerp(0.38, 0.63, thick);
    night *= held(dot(night, LUMA), thick);
    day = 1 - (1 - day) * held(1 - dot(day, LUMA), thick);
    c = lerp(c, lerp(night, day, bright), saturate(tint));

    // Light enters on one side and focuses on the other, as it does in a drop of water.
    float edge = u * u;
    c += edge * saturate(facing) * lerp(0.10, 0.20, bright);
    c += pow(u, 3) * (1 - u * 0.6) * saturate(-facing) * lerp(0.55, 0.16, saturate(tint));
    float rim = 1 - saturate(abs(d + 1.0 * scale) / (1.0 * scale));
    c += rim * (0.10 + 0.80 * pow(abs(facing), 2.4));

    // Clear water needs a dark rim to be seen on white, as real drops have.
    c -= saturate(1 - tint) * luma * (0.34 * rim + 0.16 * pow(u, 3) * saturate(facing + 0.4));
    c = saturate(c);

    float2 q = (p - helmet.xy) / max(helmet.z, 1) + 0.5;
    if (helmet.w > 0 && all(q == saturate(q))) {
        float4 h = lerp(helmetEmpty.SampleLevel(linearClamp, q, 0), helmetLit.SampleLevel(linearClamp, q, 0), more.x);
        c = c * (1 - h.a * helmet.w) + h.rgb * helmet.w;
    }
#ifndef PLAIN
    for (int m = 0; m < (int)count; m++) {
        if (form[m].z > 0) c = lerp(c, lit(p, m, c), saturate(0.5 - rounded(p, m)) * look[m].y);
        else if (form[m].w > 0) c = lerp(c, threaded(p, m, c), saturate(0.5 - rounded(p, m)) * look[m].y * form[m].w);
    }
#endif

    float alpha = cover * opacity;
    return float4(c * alpha + around.rgb * (1 - alpha), alpha + around.a * (1 - alpha));
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float4 c = glass(pos.xy);
#ifdef PLAIN
    return c;
#else
    float s = streak(pos.xy), lit = 0;
    if (s < 0.004) return c;
    for (int i = 0; i < (int)count; i++)
        if (form[i].z > 0) lit = max(lit, saturate(0.5 - rounded(pos.xy, i)));
    s *= 1 - lit;   // the light itself stays in front of its streak
    return float4(c.rgb * (1 - s) + lerp(CYAN, TIP, s * 0.6) * s, c.a * (1 - s) + s);
#endif
}
