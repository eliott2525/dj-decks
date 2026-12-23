# Renders the still pictures in Blender (Cycles), from the files that scene.js writes.
#   blender -b --factory-startup -P scripts/render.py -- <scene folder> <out folder> <view,view,...> [samples] [scale in percent]
# 1 Blender unit = 100 mm.
import json, math, os, sys, time
import bpy
import numpy as np
from mathutils import Matrix, Vector

folder, out, views, *rest = sys.argv[sys.argv.index('--') + 1:]
samples, percent = int(rest[0]) if rest else 160, int(rest[1]) if len(rest) > 1 else 100
scene_file = json.load(open(os.path.join(folder, 'scene.json')))
blob = open(os.path.join(folder, 'scene.bin'), 'rb').read()
S = 0.01
started = time.time()

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
# three.js has y up and z towards you. Blender has z up and y away from you.
TURN = Matrix(((1, 0, 0, 0), (0, 0, -1, 0), (0, 1, 0, 0), (0, 0, 0, 1)))
place = lambda v: Vector((v[0] * S, -v[2] * S, v[1] * S))
linear = lambda c: c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
colour = lambda h: tuple(linear(int(h[i:i + 2], 16) / 255) for i in (1, 3, 5)) + (1.0,)


# ---- shapes
def shape(s, number):
    def read(at, count, kind):
        return np.frombuffer(blob, dtype=kind, count=count, offset=at)
    p = read(s['position'], s['points'] * 3, np.float32).reshape(-1, 3)
    n = read(s['normal'], s['points'] * 3, np.float32).reshape(-1, 3)
    tris = read(s['index'], s['corners'], np.uint32).astype(np.int32)
    to = lambda a, k: np.stack([a[:, 0] * k, -a[:, 2] * k, a[:, 1] * k], axis=1)
    mesh = bpy.data.meshes.new(f'shape{number}')
    mesh.vertices.add(len(p)); mesh.vertices.foreach_set('co', to(p, S).ravel())
    mesh.loops.add(len(tris)); mesh.loops.foreach_set('vertex_index', tris)
    count = len(tris) // 3
    mesh.polygons.add(count); mesh.polygons.foreach_set('loop_start', np.arange(count, dtype=np.int32) * 3)
    mesh.update(calc_edges=True)
    mesh.polygons.foreach_set('use_smooth', np.ones(count, dtype=bool))
    mesh.normals_split_custom_set_from_vertices(to(n, 1))
    return mesh


# ---- materials
def material(role, spec, on=True, picture=None, across=None):
    m = bpy.data.materials.new(role)
    t = m.node_tree; nodes, link = t.nodes, t.links.new
    b = nodes.get('Principled BSDF')
    put = lambda name, value: b.inputs[name].__setattr__('default_value', value)
    base = colour(spec['color'])
    put('Base Color', base); put('Metallic', spec.get('metal', 0)); put('Roughness', spec.get('rough', 0.5))
    if spec.get('coat'):
        put('Coat Weight', spec['coat']); put('Coat Roughness', spec.get('coatRough', 0.03))
    where = nodes.new('ShaderNodeTexCoord')
    grain = spec.get('grain', 'none')

    def bump(height, strength, distance):
        n = nodes.new('ShaderNodeBump'); n.inputs['Strength'].default_value = strength; n.inputs['Distance'].default_value = distance
        link(height, n.inputs['Height']); link(n.outputs['Normal'], b.inputs['Normal'])

    def noise(scale, vector, detail=2.0):
        n = nodes.new('ShaderNodeTexNoise'); n.inputs['Scale'].default_value = scale; n.inputs['Detail'].default_value = detail
        link(vector, n.inputs['Vector']); return n.outputs['Fac']

    if grain in ('blast', 'soft', 'rubber'):
        size, strength = {'blast': (0.28, 0.16), 'soft': (0.35, 0.07), 'rubber': (0.6, 0.3)}[grain]  # mm between bumps
        bump(noise(1 / (size * S), where.outputs['Object']), strength, 0.02 * S * 3)
    if grain in ('lathe', 'brush'):
        split = nodes.new('ShaderNodeSeparateXYZ'); link(where.outputs['Object'], split.inputs['Vector'])
        if grain == 'lathe':  # Rings: the height depends only on the distance to the axis.
            flat = nodes.new('ShaderNodeCombineXYZ'); link(split.outputs['X'], flat.inputs['X']); link(split.outputs['Y'], flat.inputs['Y'])
            far = nodes.new('ShaderNodeVectorMath'); far.operation = 'LENGTH'; link(flat.outputs['Vector'], far.inputs['Vector'])
            line = nodes.new('ShaderNodeCombineXYZ'); link(far.outputs['Value'], line.inputs['X'])
        else:
            line = nodes.new('ShaderNodeCombineXYZ'); link(split.outputs['Y'], line.inputs['X'])
        rings = noise(1 / (0.22 * S), line.outputs['Vector'], 3.0)
        bump(rings, 0.10, 0.02 * S * 3)
        shift = nodes.new('ShaderNodeMapRange'); link(rings, shift.inputs['Value'])
        r = spec.get('rough', 0.3) * (1.35 if spec.get('aniso') else 1); shift.inputs['To Min'].default_value = r * 0.82; shift.inputs['To Max'].default_value = r * 1.18
        link(shift.outputs['Result'], b.inputs['Roughness'])
    if spec.get('aniso'):
        # Grooves run around the axis. They blur a reflection a lot across, and hardly along: that makes the bright fans on turned metal.
        put('Anisotropic', min(1, spec['aniso'] * 1.35)); put('Anisotropic Rotation', 0.25)
        around = nodes.new('ShaderNodeTangent'); around.direction_type = 'RADIAL'; around.axis = 'Z'
        link(around.outputs['Tangent'], b.inputs['Tangent'])
    if picture:
        image = nodes.new('ShaderNodeTexImage'); image.image = bpy.data.images.load(os.path.join(folder, picture)); image.extension = 'CLIP'
        split = nodes.new('ShaderNodeSeparateXYZ'); link(where.outputs['Object'], split.inputs['Vector'])
        uv = nodes.new('ShaderNodeCombineXYZ')
        for axis, size in zip(('X', 'Y'), across):
            k = nodes.new('ShaderNodeMath'); k.operation = 'MULTIPLY_ADD'; k.inputs[1].default_value = 1 / (size * S); k.inputs[2].default_value = 0.5
            link(split.outputs[axis], k.inputs[0]); link(k.outputs['Value'], uv.inputs[axis])
        link(uv.outputs['Vector'], image.inputs['Vector']); link(image.outputs['Color'], b.inputs['Emission Color']); put('Emission Strength', 1.0)
    if spec.get('glow'):
        shine, power = spec['glow']
        put('Emission Color', colour(shine)); put('Emission Strength', 2.2 * power if on else 0)
        if not on:
            put('Base Color', tuple(c * 0.6 for c in base[:3]) + (1,))
    return m


meshes, materials = {}, {}
for part in scene_file['parts']:
    role, on = part['role'], part.get('on', True)
    look = (role, on, part.get('picture'))
    if look not in materials:
        materials[look] = material(role, scene_file['materials'][role], on, part.get('picture'), part.get('across'))
    key = (part['shape'], look)
    if key not in meshes:
        meshes[key] = shape(scene_file['shapes'][part['shape']], part['shape']); meshes[key].materials.append(materials[look])
    o = bpy.data.objects.new(role, meshes[key])
    m = part['matrix']; m = Matrix([[m[c * 4 + r] for c in range(4)] for r in range(4)])
    for r in range(3): m[r][3] *= S
    o.matrix_world = TURN @ m @ TURN.inverted()
    scene.collection.objects.link(o)

# ---- room
studio = scene_file['studio']
floor = bpy.data.materials.new('floor')
f = floor.node_tree.nodes.get('Principled BSDF'); f.inputs['Base Color'].default_value = colour(studio['floor']['color']); f.inputs['Roughness'].default_value = studio['floor']['rough']; f.inputs['Specular IOR Level'].default_value = 0.25
# The table runs up into a wall far behind, in one soft curve, so there is no horizon line.
rows = [(-60, 0), (30, 0)] + [(30 + 40 * math.sin(a), 40 - 40 * math.cos(a)) for a in [math.pi / 2 * i / 24 for i in range(1, 25)]] + [(70, 120)]
points = [(x, y, z) for y, z in rows for x in (-120, 120)]
ground = bpy.data.meshes.new('ground'); ground.from_pydata(points, [], [(i * 2, i * 2 + 1, i * 2 + 3, i * 2 + 2) for i in range(len(rows) - 1)]); ground.polygons.foreach_set('use_smooth', [True] * len(ground.polygons)); ground.materials.append(floor)
scene.collection.objects.link(bpy.data.objects.new('ground', ground))

rig = bpy.data.objects.new('rig', None); scene.collection.objects.link(rig)  # The lights turn with the camera, like in a photo studio.
for l in studio.get('still', studio['lights']):
    light = bpy.data.lights.new(l['name'], 'AREA'); light.shape = 'RECTANGLE'
    light.size, light.size_y = l['size'][0] * S, l['size'][1] * S
    light.energy = l['power'] * studio.get('watts', 5.2) * light.size * light.size_y * math.pi; light.color = colour(l['color'])[:3]
    if 'spread' in l: light.spread = math.radians(l['spread'])
    o = bpy.data.objects.new(l['name'], light); at, to = place(l['at']), place(l['to'])
    o.location = at; o.rotation_euler = (to - at).to_track_quat('-Z', 'Y').to_euler(); o.visible_camera = False; o.parent = rig
    scene.collection.objects.link(o)

world = bpy.data.worlds.new('room'); scene.world = world
w = world.node_tree; sky = w.nodes.new('ShaderNodeTexCoord'); split = w.nodes.new('ShaderNodeSeparateXYZ'); ramp = w.nodes.new('ShaderNodeValToRGB')
w.links.new(sky.outputs['Generated'], split.inputs['Vector']); w.links.new(split.outputs['Z'], ramp.inputs['Fac']); w.links.new(ramp.outputs['Color'], w.nodes['Background'].inputs['Color'])
ramp.color_ramp.elements[0].position, ramp.color_ramp.elements[0].color = 0.0, (0.62, 0.62, 0.63, 1)
ramp.color_ramp.elements[1].position, ramp.color_ramp.elements[1].color = 0.9, (0.16, 0.165, 0.175, 1)
w.nodes['Background'].inputs['Strength'].default_value = studio.get('air', 0.75)

# ---- picture
r = scene.render; r.engine = 'CYCLES'
r.resolution_x, r.resolution_y, r.resolution_percentage = scene_file['width'], scene_file['height'], percent
c = scene.cycles; c.samples = samples; c.use_adaptive_sampling = True; c.adaptive_threshold = 0.012; c.use_denoising = True; c.denoiser = 'OPENIMAGEDENOISE'; c.max_bounces = 7; c.diffuse_bounces = 3; c.glossy_bounces = 5; c.sample_clamp_indirect = 6; c.device = 'CPU'
r.use_persistent_data = True; r.image_settings.file_format = 'PNG'
scene.view_settings.view_transform = 'Khronos PBR Neutral'; scene.view_settings.exposure = studio.get('exposure', 0)

eye = bpy.data.cameras.new('eye'); camera = bpy.data.objects.new('eye', eye); scene.collection.objects.link(camera); scene.camera = camera
eye.sensor_fit = 'VERTICAL'; eye.clip_start = 0.1; eye.clip_end = 1000
os.makedirs(out, exist_ok=True)
for name in views.split(','):
    v = scene_file['cameras'][name]; at, to = place(v['from']), place(v['target'])
    camera.location = at; camera.rotation_euler = (to - at).to_track_quat('-Z', 'Y').to_euler()
    eye.angle = math.radians(v['fov']); rig.rotation_euler.z = math.radians(v['turn'] + 24)
    eye.dof.use_dof = v['close']; eye.dof.focus_distance = (to - at).length; eye.dof.aperture_fstop = 1.6
    r.filepath = os.path.join(out, f"{scene_file['design']}-{name}.png"); t = time.time()
    bpy.ops.render.render(write_still=True)
    print(f'STILL {r.filepath} {time.time() - t:.1f} s, {time.time() - started:.1f} s since the start', flush=True)
