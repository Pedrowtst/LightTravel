# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Liquid glass: shapes that bend the live desktop behind them, drawn on the GPU.

Lightsuit's windows are hidden from screen capture, so the captured desktop is exactly what lies
behind them. Each shape is a lens over that image. Its flat middle stays clear, its curved
edge bends light, and shapes that come close flow together like drops.
"""

from __future__ import annotations

import contextlib
import ctypes as C
import hashlib
import math
import os
from dataclasses import dataclass
from pathlib import Path

from .com import OUT, PTR, U32, method, release

MAX_SHAPES = 24

SHADER = """
cbuffer Scene : register(b0) {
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
    [branch] if (form[i].x > 0) pointer = (arrow(q / form[i].y) - 0.085) * form[i].y;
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
    for (int m = 0; m < (int)count; m++) {
        if (form[m].z > 0) c = lerp(c, lit(p, m, c), saturate(0.5 - rounded(p, m)) * look[m].y);
        else if (form[m].w > 0) c = lerp(c, threaded(p, m, c), saturate(0.5 - rounded(p, m)) * look[m].y * form[m].w);
    }

    float alpha = cover * opacity;
    return float4(c * alpha + around.rgb * (1 - alpha), alpha + around.a * (1 - alpha));
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float4 c = glass(pos.xy);
    float s = streak(pos.xy), lit = 0;
    if (s < 0.004) return c;
    for (int i = 0; i < (int)count; i++)
        if (form[i].z > 0) lit = max(lit, saturate(0.5 - rounded(pos.xy, i)));
    s *= 1 - lit;   // the light itself stays in front of its streak
    return float4(c.rgb * (1 - s) + lerp(CYAN, TIP, s * 0.6) * s, c.a * (1 - s) + s);
}
""".replace("MANY", str(MAX_SHAPES))


@dataclass(slots=True)
class Shape:
    """A rounded rectangle of glass, in physical pixels."""

    x: float
    y: float
    w: float
    h: float
    radius: float = 1e6  # clamped to a capsule
    opacity: float = 1.0
    bright: float = 1.0  # 1 for light glass with dark text, 0 for the opposite
    depth: float = 18.0  # width of the curved edge
    tint: float = 1.0  # 0 is clear water, 1 a bar, more for a card with small text
    frost: float = 6.0
    angle: float = 0.0
    arrow: float = 0.0  # 1 is a pointer of this size, in between it is melting
    arrow_size: float = 1.0
    pointer: float = 0.0  # 1 is the live light of a cursor
    glow: float = 0.0  # 1 when that light runs in its edge
    trail: tuple[float, float] = (0.0, 0.0)  # back to where a fast light came from


class _TextureDesc(C.Structure):
    _fields_ = [
        (n, U32)
        for n in "w h mips layers format samples quality usage bind cpu misc".split()
    ]


class _BufferDesc(C.Structure):
    _fields_ = [(n, U32) for n in "size usage bind cpu misc stride".split()]


class _SamplerDesc(C.Structure):
    _fields_ = [
        ("filter", U32),
        ("address", U32 * 3),
        ("bias", C.c_float),
        ("anisotropy", U32),
        ("compare", U32),
        ("border", C.c_float * 4),
        ("min_lod", C.c_float),
        ("max_lod", C.c_float),
    ]


class _BlendDesc(C.Structure):
    _fields_ = [("coverage", U32), ("independent", U32), ("target", U32 * 8 * 8)]


class _Mapped(C.Structure):
    _fields_ = [("data", PTR), ("row", U32), ("depth", U32)]


class _Scene(C.Structure):
    _fields_ = [
        ("light", C.c_float * 2),
        ("count", C.c_float),
        ("scale", C.c_float),
        ("box", C.c_float * 4 * MAX_SHAPES),
        ("look", C.c_float * 4 * MAX_SHAPES),
        ("fill", C.c_float * 4 * MAX_SHAPES),
        ("form", C.c_float * 4 * MAX_SHAPES),
        ("helmet", C.c_float * 4),
        ("more", C.c_float * 4),
    ]


_VOID = None
# Slots from d3d11.h and d3dcommon.h.
_create_buffer = method(3, C.POINTER(_BufferDesc), PTR, OUT)
_create_texture = method(5, C.POINTER(_TextureDesc), PTR, OUT)
_create_view = method(7, PTR, PTR, OUT)
_create_target = method(9, PTR, PTR, OUT)
_create_vertex_shader = method(12, PTR, C.c_size_t, PTR, OUT)
_create_pixel_shader = method(15, PTR, C.c_size_t, PTR, OUT)
_create_blend = method(20, C.POINTER(_BlendDesc), OUT)
_set_blend = method(35, PTR, PTR, U32, returns=_VOID)
_create_sampler = method(23, C.POINTER(_SamplerDesc), OUT)
_set_textures = method(8, U32, U32, OUT, returns=_VOID)
_set_pixel_shader = method(9, PTR, PTR, U32, returns=_VOID)
_set_samplers = method(10, U32, U32, OUT, returns=_VOID)
_set_vertex_shader = method(11, PTR, PTR, U32, returns=_VOID)
_draw = method(13, U32, U32, returns=_VOID)
_map = method(14, PTR, U32, U32, U32, C.POINTER(_Mapped), returns=C.c_long)
_unmap = method(15, PTR, U32, returns=_VOID)
_set_constants = method(16, U32, U32, OUT, returns=_VOID)
_set_topology = method(24, U32, returns=_VOID)
_set_targets = method(33, U32, OUT, PTR, returns=_VOID)
_create_rasterizer = method(22, C.POINTER(C.c_uint32 * 10), OUT)
_set_rasterizer = method(43, PTR, returns=_VOID)
_set_scissors = method(45, U32, C.POINTER(C.c_int32 * 4), returns=_VOID)
_set_viewports = method(44, U32, C.POINTER(C.c_float * 6), returns=_VOID)
_copy_region = method(46, PTR, U32, U32, U32, U32, PTR, U32, PTR, returns=_VOID)
_copy = method(47, PTR, PTR, returns=_VOID)
_update = method(48, PTR, U32, PTR, PTR, U32, U32, returns=_VOID)
_clear_target = method(50, PTR, C.POINTER(C.c_float * 4), returns=_VOID)
_generate_mips = method(54, PTR, returns=_VOID)
_blob_data = method(3, returns=PTR)
_blob_size = method(4, returns=C.c_size_t)

_BGRA, _RENDER, _SHADER, _MIPS = 87, 0x20, 0x8, 0x1
_COARSE = 6  # a mip where one texel averages 64 by 64 pixels
_DO_NOT_WAIT = 0x100000


def _compile(entry: str, target: str) -> C.c_void_p:
    """Building the shader takes half a second, so the result is kept beside the compiled code."""
    text = SHADER.encode()
    library = C.WinDLL("d3dcompiler_47")
    kept = Path(__file__).with_name("__pycache__") / f"glass-{entry}-{hashlib.sha256(text).hexdigest()[:16]}.bin"
    if kept.is_file():
        data, code = kept.read_bytes(), PTR()
        library.D3DCreateBlob(C.c_size_t(len(data)), C.byref(code))
        C.memmove(_blob_data(code), data, len(data))
        return code
    code = _build(library, text, entry, target)
    with contextlib.suppress(OSError):
        kept.parent.mkdir(exist_ok=True)
        part = kept.with_suffix(f".{os.getpid()}")
        part.write_bytes(C.string_at(_blob_data(code), _blob_size(code)))
        part.replace(kept)
    return code


def _build(library, text: bytes, entry: str, target: str) -> C.c_void_p:
    code, errors = PTR(), PTR()
    hr = library.D3DCompile(
        text, C.c_size_t(len(text)), b"glass", None, None, entry.encode(),
        target.encode(), 0x8000, 0, C.byref(code), C.byref(errors),
    )  # fmt: skip
    if hr < 0:
        raise OSError(C.string_at(_blob_data(errors)).decode(errors="replace"))
    return code


class Glass:
    """Draws glass over a desktop image into any BGRA render target of its size."""

    def __init__(self, device, context, width: int, height: int, scale: float) -> None:
        self.device, self.context = device, context
        self.width, self.height, self.scale = width, height, scale
        code = _compile("vs", "vs_4_0")
        self._vs = PTR()
        _create_vertex_shader(
            device, _blob_data(code), _blob_size(code), None, C.byref(self._vs)
        )
        release(code)
        code = _compile("ps", "ps_4_0")
        self._ps = PTR()
        _create_pixel_shader(
            device, _blob_data(code), _blob_size(code), None, C.byref(self._ps)
        )
        release(code)
        self._scene = PTR()
        desc = _BufferDesc(C.sizeof(_Scene), 0, 0x4, 0, 0, 0)
        _create_buffer(device, C.byref(desc), None, C.byref(self._scene))
        self._sampler = PTR()
        sampler = _SamplerDesc(0x15, (3, 3, 3), 0, 1, 1, (0, 0, 0, 0), 0, 99)
        _create_sampler(device, C.byref(sampler), C.byref(self._sampler))
        self.desk = self.texture(width, height, mips=7, bind=_RENDER | _SHADER)
        self._desk_view = self.view(self.desk)
        self._pictures = (PTR * 3)(self._desk_view)
        self._small = (max(width >> _COARSE, 1), max(height >> _COARSE, 1))
        self._probe = self.texture(*self._small, bind=0, usage=3, cpu=0x20000)
        self._scissor = PTR()
        solid, no_cull = 3, 1
        state = (C.c_uint32 * 10)(solid, no_cull, 0, 0, 0, 0, 1, 1, 0, 0)
        _create_rasterizer(device, C.byref(state), C.byref(self._scissor))
        self._over = PTR()  # glass drawn later lies over glass drawn before
        blend, one, rest, add, all_channels = _BlendDesc(), 2, 6, 1, 15
        blend.target[0][:] = (1, one, rest, add, one, rest, add, all_channels)
        _create_blend(device, C.byref(blend), C.byref(self._over))

    def texture(self, w, h, mips=1, bind=_SHADER, usage=0, cpu=0) -> C.c_void_p:
        out = PTR()
        misc = _MIPS if mips != 1 else 0
        desc = _TextureDesc(w, h, mips, 1, _BGRA, 1, 0, usage, bind, cpu, misc)
        _create_texture(self.device, C.byref(desc), None, C.byref(out))
        return out

    def view(self, texture) -> C.c_void_p:
        out = PTR()
        _create_view(self.device, texture, None, C.byref(out))
        return out

    def target(self, texture) -> C.c_void_p:
        out = PTR()
        _create_target(self.device, texture, None, C.byref(out))
        return out

    def set_desk(self, texture=None, pixels: bytes | None = None) -> None:
        """The desktop behind the glass, from a GPU texture or from BGRA bytes."""
        if texture:
            _copy_region(self.context, self.desk, 0, 0, 0, 0, texture, 0, None)
        else:
            _update(self.context, self.desk, 0, None, pixels, self.width * 4, 0)
        _generate_mips(self.context, self._desk_view)

    def set_helmet(self, lit: bytes, empty: bytes, side: int) -> None:
        """The logo with and without its light, as premultiplied BGRA at its exact size."""
        for slot, pixels in ((1, lit), (2, empty)):
            picture = self.texture(side, side)
            _update(self.context, picture, 0, None, pixels, side * 4, 0)
            self._pictures[slot] = self.view(picture)

    def ask_brightness(self) -> None:
        """Start reading a tiny copy of the desktop. brightness() collects it later."""
        _copy_region(self.context, self._probe, 0, 0, 0, 0, self.desk, _COARSE, None)

    def brightness(self, s: Shape) -> float | None:
        """Average brightness behind a shape, 0 to 1. None while the GPU is still busy."""
        view, (w, h) = _Mapped(), self._small
        if _map(self.context, self._probe, 0, 1, _DO_NOT_WAIT, C.byref(view)) < 0:
            return None
        cell = 1 << _COARSE
        columns = range(max(0, int(s.x) // cell), min(w, int(s.x + s.w) // cell + 1))
        rows = range(max(0, int(s.y) // cell), min(h, int(s.y + s.h) // cell + 1))
        total = count = 0
        for y in rows:
            line = C.string_at(view.data + y * view.row, w * 4)
            for x in columns:
                b, g, r = line[x * 4 : x * 4 + 3]
                total += 0.2126 * r + 0.7152 * g + 0.0722 * b
                count += 1
        _unmap(self.context, self._probe, 0)
        return total / count / 255 if count else None

    def draw(self, target, shapes: list[Shape], light=(-0.5, -0.866), helmet=None) -> None:
        """helmet: its centre x and y, size, opacity, and how much of its light is home."""
        ctx = self.context
        _clear_target(ctx, target, C.byref((C.c_float * 4)()))
        _set_targets(ctx, 1, C.byref(target), None)
        port = (C.c_float * 6)(0, 0, self.width, self.height, 0, 1)
        _set_viewports(ctx, 1, C.byref(port))
        _set_rasterizer(ctx, self._scissor)
        _set_blend(ctx, self._over, None, 0xFFFFFFFF)
        _set_topology(ctx, 4)
        _set_vertex_shader(ctx, self._vs, None, 0)
        _set_pixel_shader(ctx, self._ps, None, 0)
        _set_constants(ctx, 0, 1, C.byref(self._scene))
        _set_samplers(ctx, 0, 1, C.byref(self._sampler))
        _set_textures(ctx, 0, 3, self._pictures)
        for (left, top, right, bottom), group in self._groups(shapes):
            box = (C.c_int32 * 4)(left, top, right, bottom)
            _set_scissors(ctx, 1, C.byref(box))
            scene = self._describe(group, light)
            if helmet:
                scene.helmet[:], scene.more[0] = helmet[:4], helmet[4]
            _update(ctx, self._scene, 0, None, C.byref(scene), 0, 0)
            _draw(ctx, 3, 0)
        _set_textures(ctx, 0, 3, (PTR * 3)())

    def _groups(self, shapes: list[Shape]):
        """Shapes near enough to flow together are drawn together, and nothing else is drawn."""
        margin, near, groups = 50 * self.scale, 12 * self.scale, []
        for s in shapes:
            reach = max(s.w, s.h) / 2 if s.angle else 0
            reach = max(reach, s.arrow * s.arrow_size)
            cx, cy = s.x + s.w / 2, s.y + s.h / 2
            hw, hh = max(s.w / 2, reach), max(s.h / 2, reach)
            box, tail, members = (cx - hw, cy - hh, cx + hw, cy + hh), s.trail, [s]
            apart = []
            for other, trail, theirs in groups:
                if (
                    other[0] - near < box[2] + near and box[0] - near < other[2] + near
                    and other[1] - near < box[3] + near and box[1] - near < other[3] + near
                ):  # fmt: skip
                    box = (min(box[0], other[0]), min(box[1], other[1]),
                           max(box[2], other[2]), max(box[3], other[3]))  # fmt: skip
                    tail = max(tail, trail, key=lambda t: math.hypot(*t))
                    members = theirs + members
                else:
                    apart.append((other, trail, theirs))
            groups = [*apart, (box, tail, members)]
        for box, (tx, ty), members in groups:
            left = max(0, int(box[0] - margin + min(tx, 0)))
            top = max(0, int(box[1] - margin + min(ty, 0)))
            right = min(self.width, int(box[2] + margin + max(tx, 0)) + 1)
            bottom = min(self.height, int(box[3] + margin + max(ty, 0)) + 1)
            if left < right and top < bottom:
                yield (left, top, right, bottom), members[:MAX_SHAPES]

    def _describe(self, shapes: list[Shape], light) -> _Scene:
        scene = _Scene()
        scene.light[:] = light
        scene.count, scene.scale = len(shapes), self.scale
        for i, s in enumerate(shapes):
            hw, hh = max(s.w / 2, 0.5), max(s.h / 2, 0.5)
            scene.box[i][:] = (s.x + s.w / 2, s.y + s.h / 2, hw, hh)
            radius, depth = min(s.radius, hw, hh), max(min(s.depth, hw, hh), 1)
            scene.look[i][:] = (radius, s.opacity, s.bright, depth)
            turn = (math.cos(s.angle), math.sin(s.angle))
            scene.fill[i][:] = (s.tint, s.frost, *turn)
            scene.form[i][:] = (s.arrow, max(s.arrow_size, 1), s.pointer, s.glow)
            if (length := math.hypot(*s.trail)) > 6 * self.scale:
                strength = min(length / (90 * self.scale), 1) * 0.62 * s.opacity
                scene.more[1:] = (*s.trail, strength)
        return scene

    def read(self, texture) -> bytes:
        """A rendered image as BGRA bytes, for tests and design review."""
        staging = self.texture(self.width, self.height, bind=0, usage=3, cpu=0x20000)
        _copy(self.context, staging, texture)
        view, row = _Mapped(), self.width * 4
        if _map(self.context, staging, 0, 1, 0, C.byref(view)) < 0:
            raise OSError("The rendered image could not be read")
        data = b"".join(
            C.string_at(view.data + y * view.row, row) for y in range(self.height)
        )
        _unmap(self.context, staging, 0)
        release(staging)
        return data
