# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The Lightsuit helmet: a quiet white body, dark glass, and one live light inside it.

Blender runs this file. build.py calls it once for every picture it needs.
"""

import math
import sys

import bpy
import numpy as np
from mathutils import Matrix, Vector

given = dict(a.split("=", 1) for a in sys.argv[sys.argv.index("--") + 1 :])


def setting(name, default):
    return type(default)(given.get(name, default))


CYAN = "#00E3FE"  # the only live colour
WIDE, TALL = setting("wide", 1.0), setting("tall", 0.76)  # the visor, as angles from its middle
DEEP = 0.34  # how far the inside lies behind the glass

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
root = bpy.data.objects.new("helmet", None)
scene.collection.objects.link(root)


def linear(color):
    parts = (int(color[i : i + 2], 16) / 255 for i in (1, 3, 5))
    return (*(v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in parts), 1)


def ease(x, start, end):
    t = np.clip((x - start) / (end - start), 0, 1)
    return t * t * (3 - 2 * t)


# --- materials -------------------------------------------------------------------------


def surface(name, color, **inputs):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    shader = material.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = linear(color)
    for key, value in inputs.items():
        shader.inputs[key.replace("_", " ")].default_value = value
    return material


def nodes_of(owner, *kinds):
    tree = owner.node_tree
    return tree.links, [tree.nodes.new("ShaderNode" + kind) for kind in kinds]


def visor_glass():
    """Coated glass: clear from the front, and enough of a mirror to show the dawn."""
    material = bpy.data.materials.new("glass")
    material.use_nodes = True
    material.node_tree.nodes.clear()
    links, (out, mix, clear, mirror, fresnel, least) = nodes_of(
        material, "OutputMaterial", "MixShader", "BsdfTransparent", "BsdfGlossy", "Fresnel", "Math"
    )
    clear.inputs["Color"].default_value = (0.84, 0.91, 1, 1)
    mirror.inputs["Roughness"].default_value = 0.015
    fresnel.inputs["IOR"].default_value = 1.75
    least.operation, least.inputs[1].default_value = "MAXIMUM", 0.16
    links.new(fresnel.outputs[0], least.inputs[0])
    links.new(least.outputs[0], mix.inputs[0])
    links.new(clear.outputs[0], mix.inputs[1])
    links.new(mirror.outputs[0], mix.inputs[2])
    links.new(mix.outputs[0], out.inputs[0])
    return material


def live_light():
    """White at the tip, then cyan. A calm colour to the eye, a strong lamp to the inside."""
    material = bpy.data.materials.new("light")
    material.use_nodes = True
    material.node_tree.nodes.clear()
    links, (out, glow, ramp, place, split, path, power) = nodes_of(
        material, "OutputMaterial", "Emission", "ValToRGB", "TexCoord", "SeparateXYZ", "LightPath", "MapRange"
    )
    ends = ramp.color_ramp.elements
    ends[0].color, ends[1].color = (0, 0.60, 1, 1), (0.62, 1, 1, 1)
    ends.new(0.40).color = linear(CYAN)
    power.inputs[3].default_value, power.inputs[4].default_value = setting("lamp", 2.4), 1.25
    links.new(place.outputs["Generated"], split.inputs[0])
    links.new(split.outputs["Y"], ramp.inputs[0])
    links.new(ramp.outputs[0], glow.inputs[0])
    links.new(path.outputs["Is Camera Ray"], power.inputs[0])
    links.new(power.outputs[0], glow.inputs["Strength"])
    links.new(glow.outputs[0], out.inputs[0])
    return material


WHITE = surface(
    "shell", "#F4F7FB", Roughness=0.22, Coat_Weight=1.0, Coat_Roughness=0.04,
    Subsurface_Weight=0.12, Subsurface_Scale=0.12,
)  # fmt: skip
INK = surface("inside", "#060B24", Roughness=0.6)

# --- shapes ----------------------------------------------------------------------------


def add(name, data, *materials):
    item = bpy.data.objects.new(name, data)
    scene.collection.objects.link(item)
    item.parent = root
    for material in materials:
        data.materials.append(material)
    return item


def skin(name, rows, *materials, which=None):
    """A smooth surface through rows of points. Every row closes on itself."""
    rows = np.array(rows)
    count, around = rows.shape[:2]
    index = np.arange(count * around).reshape(count, around)
    here, there = index[:-1], index[1:]
    faces = np.stack([here, there, np.roll(there, -1, 1), np.roll(here, -1, 1)], -1)
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(rows.reshape(-1, 3).tolist(), [], faces.reshape(-1, 4).tolist())
    mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    item = add(name, mesh, *materials)
    if which is not None:
        mesh.polygons.foreach_set("material_index", np.repeat(which[:-1], around).astype(np.int32))
    mesh.update()
    return item


turn = np.linspace(0, 2 * np.pi, 900, endpoint=False)
across, up = np.cos(turn), np.sin(turn)
edge = (np.abs(across / WIDE) ** 2.4 + np.abs(up / TALL) ** 2.4) ** (-1 / 2.4)  # of the visor


def body(angle):
    """Directions this far from the middle of the visor, and how far out the body lies there."""
    u, v = angle * across, angle * up - 0.02
    t = np.hypot(u, v)
    k = np.where(t > 1e-9, np.sin(t) / np.maximum(t, 1e-9), 1)
    d = np.stack([u * k, -np.cos(t), v * k], -1)
    size, n = np.array([1.02, 1.02, 0.985]), 2.12
    return d, (np.abs(d / size) ** n).sum(-1)[:, None] ** (-1 / n)


rows, inside = [], []
for f in np.linspace(0, 0.9, 40):  # the dark floor behind the glass
    d, r = body(edge * f)
    rows.append(d * (r - DEEP))
    inside.append(1)
for s in [*np.linspace(-0.06, 0.20, 90), *np.linspace(0.21, 1.19, 60)]:  # its wall, and the lip
    d, r = body(np.minimum(edge + s, 3.0))
    lip = 0.030 * math.exp(-(((s - 0.045) / 0.036) ** 2)) - 0.012 * math.exp(-(((s - 0.125) / 0.012) ** 2))
    rows.append(d * (r + lip - DEEP * (1 - ease(s, -0.045, 0))))
    inside.append(int(s < -0.012))
for f in np.linspace(0.02, 1, 60):  # round to the back
    start = edge + 1.19
    d, r = body(start + (math.pi - 0.002 - start) * f)
    rows.append(d * r)
    inside.append(0)
skin("body", rows, WHITE, INK, which=np.array(inside))

rows = []
for f in np.linspace(0, 1.01, 120):
    d, r = body(edge * f)
    rows.append(d * (r - 0.030 + 0.055 * (1 - f * f)))
skin("visor", rows, visor_glass())


def button(radius, height, soft, place):
    quarter = np.linspace(0, math.pi / 2, 14)
    profile = [(1e-4, height)]
    profile += [(radius - soft + soft * math.sin(q), height - soft + soft * math.cos(q)) for q in quarter]
    profile += [(radius, -0.3)]
    round_ = np.linspace(0, 2 * np.pi, 256, endpoint=False)
    rows = [[(r * math.cos(a), r * math.sin(a), h) for a in round_] for r, h in profile]
    skin("ear", rows, WHITE).matrix_local = place


if setting("ears", 1):
    for side in (-1, 1):
        place = Matrix.Translation((side * 0.97, 0.10, -0.03)) @ Matrix.Rotation(side * math.pi / 2, 4, "Y")
        button(0.25, 0.115, 0.06, place)
        button(0.135, 0.130, 0.02, place)


def rounded(corners, radius, steps=14):
    points = []
    for i, corner in enumerate(corners):
        p, before, after = (np.array(c, float) for c in (corner, corners[i - 1], corners[(i + 1) % len(corners)]))
        a, b = (before - p) / np.linalg.norm(before - p), (after - p) / np.linalg.norm(after - p)
        reach = radius / math.tan(math.acos(np.clip(a @ b, -1, 1)) / 2)
        for t in np.linspace(0, 1, steps):
            points.append((1 - t) ** 2 * (p + a * reach) + 2 * t * (1 - t) * p + t * t * (p + b * reach))
    return points


if setting("lit", 1):
    curve = bpy.data.curves.new("cursor", "CURVE")
    curve.dimensions, curve.fill_mode = "2D", "BOTH"
    curve.bevel_depth, curve.extrude, curve.bevel_resolution = 13, 6, 8
    outline = rounded([(0, 0), (100, -214), (0, -162), (-100, -214)], 13)
    line = curve.splines.new("POLY")
    line.points.add(len(outline) - 1)
    line.use_cyclic_u = True
    for point, (x, y) in zip(line.points, outline):
        point.co = (x, y + 118, 0, 1)
    add("cursor", curve, live_light()).matrix_local = (
        Matrix.Translation((setting("cursor_x", -0.02), -0.80, setting("cursor_z", 0.012)))
        @ Matrix.Rotation(math.pi / 2, 4, "X")
        @ Matrix.Rotation(math.radians(38), 4, "Z")
        @ Matrix.Scale(setting("cursor", 0.00375), 4)
    )
root.rotation_euler = (math.radians(setting("pitch", -7.0)), 0, math.radians(setting("yaw", -17.0)))

# --- light: a dawn seen from orbit, and softboxes -----------------------------------------

only_light = setting("only_light", 0)  # a second picture, used to let the light bloom
world = bpy.data.worlds.new("dawn")
scene.world = world
world.use_nodes = True
sky = world.node_tree.nodes["Background"]
if only_light:
    sky.inputs[1].default_value = 0
else:
    links, (place, split, level, ramp, path, power) = nodes_of(
        world, "TexCoord", "SeparateXYZ", "MapRange", "ValToRGB", "LightPath", "MapRange"
    )
    level.inputs[1].default_value = -1
    colors, h = ramp.color_ramp.elements, setting("horizon", 0.27)
    colors[0].color, colors[1].color = (0.004, 0.010, 0.07, 1), (0.012, 0.016, 0.03, 1)
    for at, color in (
        (h - 0.10, (0.004, 0.02, 0.20)), (h - 0.012, (0.01, 0.10, 0.75)),
        (h, (1.6, 2.6, 2.8)), (h + 0.012, (0.02, 0.85, 1.25)), (h + 0.06, (0.01, 0.18, 1.0)),
        (h + 0.17, (0.012, 0.03, 0.26)), (h + 0.32, (0.004, 0.006, 0.02)),
    ):  # fmt: skip
        colors.new(at).color = (*color, 1)
    power.inputs[3].default_value, power.inputs[4].default_value = setting("sky", 1.0), 2.2  # brighter in mirrors
    links.new(place.outputs["Generated"], split.inputs[0])
    links.new(split.outputs["Z"], level.inputs[0])
    links.new(level.outputs[0], ramp.inputs[0])
    links.new(ramp.outputs[0], sky.inputs[0])
    links.new(path.outputs["Is Glossy Ray"], power.inputs[0])
    links.new(power.outputs[0], sky.inputs[1])


def softbox(place, wide, power, color="#FFFFFF", tall=None, mirrored=True):
    if only_light:
        return
    lamp = bpy.data.lights.new("softbox", "AREA")
    lamp.energy, lamp.color, lamp.shape = power, linear(color)[:3], "ELLIPSE"
    lamp.size, lamp.size_y = wide, tall or wide
    item = bpy.data.objects.new("softbox", lamp)
    scene.collection.objects.link(item)
    item.location, item.visible_glossy = place, mirrored
    item.rotation_euler = (-Vector(place)).to_track_quat("-Z", "Y").to_euler()


softbox((-2.6, -5.2, 4.4), 3.0, 330, mirrored=False)
softbox((0.4, 0.8, 5.4), 3.2, 210, mirrored=False)
softbox((3.6, -3.4, -1.6), 2.4, 60, "#5AA8FF", mirrored=False)
softbox((-0.6, -5.4, -3.2), 3.0, setting("fill", 0.0), mirrored=False)
softbox((-1.2, -1.1, 5.2), 4.6, 150, tall=0.75)  # these four are seen in the glass
softbox((-5.0, -1.1, 1.9), 0.7, 60, "#E6F4FF", tall=2.6)
softbox((4.9, -0.7, 1.2), 0.5, 60, "#BFE6FF", tall=3.2)
softbox((2.4, 4.6, 2.6), 3.0, 300, "#BFE9FF")

# --- picture ---------------------------------------------------------------------------

lens = bpy.data.cameras.new("camera")
lens.lens = 110
camera = bpy.data.objects.new("camera", lens)
scene.collection.objects.link(camera)
camera.location, camera.rotation_euler = (0, -7.9, 0), (math.pi / 2, 0, 0)
scene.camera = camera

render, cycles = scene.render, scene.cycles
render.engine, render.film_transparent = "CYCLES", True
render.resolution_x = render.resolution_y = setting("pixels", 900)
render.image_settings.file_format, render.image_settings.color_mode = "PNG", "RGBA"
render.filepath = setting("out", "helmet.png")
scene.view_settings.view_transform = "Khronos PBR Neutral"
cycles.samples, cycles.use_denoising = setting("samples", 200), True
cycles.max_bounces, cycles.transparent_max_bounces = 10, 16
devices = bpy.context.preferences.addons["cycles"].preferences
for kind in ("OPTIX", "CUDA", "HIP", "METAL", "ONEAPI"):
    try:
        devices.compute_device_type = kind
    except TypeError:
        continue
    devices.get_devices()
    if any(d.type == kind for d in devices.devices):
        for d in devices.devices:
            d.use = d.type == kind
        cycles.device = "GPU"
        break
bpy.ops.render.render(write_still=True)
