"""
ucp.eno.vn clay 3D library (Blender 4.5, Cycles). Materials, a studio, cameras and the object builders the scenes compose.
Run through scripts/ucp/blender-render.mjs, never by hand: `blender -b --factory-startup -P scenes.py -- <job> <out.png>`.

Style (owner, 2026-12-09: "copy siml … colors instead of green our blue … vietnamese authenticity red flag"): soft white
matte clay, rounded bevels everywhere, warm wood under the tiles, accents in eno blue ONLY; Vietnamese red #da251d only on
the flag, the Hội An lanterns, the lacquer and a lì xì-style heart. Units: 1 = ~10 cm.
"""
import bpy, bmesh, math, random, os
from math import radians, pi, sin, cos, sqrt
from mathutils import Vector, Matrix, Euler

# ---------- colour ----------
def lin(h, a=1.0):
    h = h.lstrip('#')
    def c(v):
        v = v / 255
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    return (c(int(h[0:2], 16)), c(int(h[2:4], 16)), c(int(h[4:6], 16)), a)

BLUE, BLUE_DARK, BLUE_LIGHT = '#0060df', '#004bb0', '#8fbfe8'
WHITE, OFFWHITE, RED, YELLOW = '#f3f4f6', '#e9ebef', '#da251d', '#ffcd00'
# Quiet accents (owner 12-09: "some coloring but subtle … not a grey mess"): every object that used to be white on the white
# tile now carries one of these, and the tile top is a cool tint, so a pale object never sits on a ground of its own colour.
TILE, OCHRE, SAND, CREAM, NAVY, SPACE = '#e0eafb', '#ebc46e', '#ead9b9', '#f3ead8', '#22345a', '#7c8794'
# v3 look (owner 12-09 "renderings are still ass"): Khronos PBR Neutral renders a base colour as authored — AgX had turned the
# brand blue periwinkle and every pale surface grey. It wants no look, and exposure 0 is its neutral point.
VIEW = 'Khronos PBR Neutral'
# v4 (owner 12-09: "all renderings in style of siml, puffed, toyish, appealing, not flat"): every rounded primitive's radius
# is at least PUFF × its smallest dimension, with smooth many-segment profiles — siml's inflated, soft-cornered clay forms.
# Thin parts (a lid, a screen bezel) stay thin because the floor follows the smallest dimension.
PUFF = 0.3
EXPOSURE = -0.15

# ---------- scene ----------
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.unit_settings.system = 'METRIC'
    return s

def setup_render(w, h, samples=128, transparent=True, look='AgX - Medium High Contrast', exposure=-0.3):
    s = bpy.context.scene
    s.render.engine = 'CYCLES'
    s.cycles.device = 'CPU'
    s.cycles.samples = samples
    s.cycles.use_adaptive_sampling = True
    s.cycles.adaptive_threshold = 0.015
    s.cycles.use_denoising = True
    s.cycles.denoiser = 'OPENIMAGEDENOISE'
    s.cycles.denoising_input_passes = 'RGB_ALBEDO_NORMAL'
    s.cycles.max_bounces = 8
    s.cycles.diffuse_bounces = 4
    s.cycles.glossy_bounces = 4
    s.cycles.transmission_bounces = 8
    s.cycles.transparent_max_bounces = 8
    s.cycles.caustics_reflective = False
    s.cycles.caustics_refractive = False
    s.cycles.blur_glossy = 1.0
    s.cycles.sample_clamp_indirect = 6
    s.render.threads_mode = 'AUTO'
    s.render.resolution_x, s.render.resolution_y = w, h
    s.render.resolution_percentage = 100
    s.render.film_transparent = transparent
    s.cycles.film_transparent_glass = True
    s.render.filter_size = 1.2
    s.render.image_settings.file_format = 'PNG'
    s.render.image_settings.color_mode = 'RGBA' if transparent else 'RGB'
    s.render.image_settings.color_depth = '8'
    s.view_settings.view_transform = VIEW
    s.view_settings.look = look if VIEW == 'AgX' else 'None'
    # Scene offsets were tuned for AgX's −0.3 baseline; under Khronos they apply around EXPOSURE.
    s.view_settings.exposure = (exposure + 0.3 + EXPOSURE) if VIEW != 'AgX' else exposure
    return s

def world(color='#eef2f8', strength=0.55):
    w = bpy.data.worlds.new('W')
    bpy.context.scene.world = w
    w.use_nodes = True
    bg = w.node_tree.nodes['Background']
    bg.inputs[0].default_value = lin(color)
    bg.inputs[1].default_value = strength
    return w

def area_light(name, loc, target, size, power, color=(1, 1, 1), shape='DISK'):
    d = bpy.data.lights.new(name, 'AREA')
    d.shape = shape
    d.size = size
    d.energy = power
    d.color = color
    o = bpy.data.objects.new(name, d)
    bpy.context.scene.collection.objects.link(o)
    o.location = Vector(loc)
    look_at(o, Vector(target))
    return o

def look_at(o, target):
    d = Vector(target) - o.location
    o.rotation_euler = d.to_track_quat('-Z', 'Y').to_euler()

def studio(scale=1.0, target=(0, 0, 0.6), warm=True, key=1.0):
    """Product-shot rig, v3. ONE dominant key (smaller and nearer than before, high front-left), so every object has a lit top, a
    mid left face and a darker right face — the value steps that make a shape read; the old four big soft boxes lit every face
    the same and flattened it to grey. A weak cool fill and a back rim (both shadowless) keep the dark side and the edges from
    dying, and the world is kept low."""
    t = Vector(target)
    k = scale
    area_light('key', t + Vector((-3.0, -3.8, 10.0)) * k, t, 3.6 * k, 980 * k * k * key, (1.0, 0.97, 0.93) if warm else (1, 1, 1))
    fill = area_light('fill', t + Vector((7.5, -5.5, 3.5)) * k, t, 6 * k, 170 * k * k * key, (0.86, 0.92, 1.0))
    fill.data.use_shadow = False
    rim = area_light('rim', t + Vector((3.0, 8.5, 5.5)) * k, t, 3.0 * k, 520 * k * k * key, (0.92, 0.95, 1.0))
    rim.data.use_shadow = False

def shadow_catcher(size=60, z=0.0):
    bpy.ops.mesh.primitive_plane_add(size=size, location=(0, 0, z))
    p = bpy.context.active_object
    p.name = 'catcher'
    p.is_shadow_catcher = True
    p.data.materials.append(mat_clay('catcher', '#ffffff'))
    return p

def iso_camera(ortho_scale, target=(0, 0, 0), elev=30, azim=45, dist=40):
    """Orthographic dimetric camera: elevation 30° makes a ground square a 2:1 rhombus (siml's plaza)."""
    cd = bpy.data.cameras.new('cam')
    cd.type = 'ORTHO'
    cd.ortho_scale = ortho_scale
    cd.clip_start, cd.clip_end = 0.1, 400
    cam = bpy.data.objects.new('cam', cd)
    bpy.context.scene.collection.objects.link(cam)
    rx, rz = radians(90 - elev), radians(azim)
    dirv = Vector((sin(rx) * sin(rz), -sin(rx) * cos(rz), cos(rx)))
    cam.location = Vector(target) + dirv * dist
    cam.rotation_euler = Euler((rx, 0, rz))
    bpy.context.scene.camera = cam
    return cam

def persp_camera(loc, target, lens=50, shift=(0, 0)):
    cd = bpy.data.cameras.new('cam')
    cd.lens = lens
    cd.clip_start, cd.clip_end = 0.1, 500
    cd.shift_x, cd.shift_y = shift
    cam = bpy.data.objects.new('cam', cd)
    bpy.context.scene.collection.objects.link(cam)
    cam.location = Vector(loc)
    look_at(cam, Vector(target))
    bpy.context.scene.camera = cam
    return cam

def to_px(co):
    from bpy_extras.object_utils import world_to_camera_view
    s = bpy.context.scene
    bpy.context.view_layer.update()
    v = world_to_camera_view(s, s.camera, Vector(co))
    return (v.x * s.render.resolution_x, (1 - v.y) * s.render.resolution_y)

def render(path):
    s = bpy.context.scene
    s.render.filepath = path
    bpy.ops.render.render(write_still=True)

# ---------- materials ----------
_M = {}
def _new(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    return m, m.node_tree.nodes, m.node_tree.links, m.node_tree.nodes['Principled BSDF']

def _set(p, **kw):
    names = {'base': 'Base Color', 'rough': 'Roughness', 'metal': 'Metallic', 'sss': 'Subsurface Weight', 'coat': 'Coat Weight',
             'coat_rough': 'Coat Roughness', 'sheen': 'Sheen Weight', 'spec': 'Specular IOR Level', 'trans': 'Transmission Weight',
             'ior': 'IOR', 'emit': 'Emission Color', 'emit_s': 'Emission Strength', 'alpha': 'Alpha'}
    for k, v in kw.items():
        p.inputs[names[k]].default_value = v

def mat_clay(name, hexc, rough=0.55, sss=0.0, sheen=0.15, coat=0.0, spec=0.35):
    key = ('clay', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    _set(p, base=lin(hexc), rough=rough, sss=sss, sheen=sheen, coat=coat, spec=spec)
    if sss:
        p.inputs['Subsurface Radius'].default_value = (0.6, 0.4, 0.3)
        p.inputs['Subsurface Scale'].default_value = 0.05
    _M[key] = m
    return m

def mat_plastic(name, hexc, rough=0.32, coat=0.25):
    return mat_clay(name, hexc, rough=rough, sheen=0.0, coat=coat, spec=0.5)

def mat_metal(name, hexc='#d9dde3', rough=0.22):
    key = ('metal', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    _set(p, base=lin(hexc), metal=1.0, rough=rough)
    _M[key] = m
    return m

def mat_glass(name='glass', hexc='#ffffff', rough=0.03, ior=1.45):
    key = ('glass', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    _set(p, base=lin(hexc), trans=1.0, rough=rough, ior=ior, spec=0.5)
    _M[key] = m
    return m

def mat_emit(name, hexc, strength=1.0, base=None):
    key = ('emit', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    _set(p, base=lin(base or hexc), emit=lin(hexc), emit_s=strength, rough=0.4)
    _M[key] = m
    return m

def mat_image(name, path, strength=1.0, rough=0.08, closest=False):
    """A screen: the image as both emission and base, glossy glass on top."""
    key = ('img', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    img = bpy.data.images.load(path) if isinstance(path, str) else path
    t = n.new('ShaderNodeTexImage')
    t.image = img
    t.interpolation = 'Closest' if closest else 'Cubic'
    t.extension = 'CLIP'
    l.new(t.outputs['Color'], p.inputs['Base Color'])
    l.new(t.outputs['Color'], p.inputs['Emission Color'])
    _set(p, emit_s=strength, rough=rough, spec=0.5)
    _M[key] = m
    return m

def _coord(n, kind='Object'):
    tc = n.new('ShaderNodeTexCoord')
    return tc.outputs[kind]

def _bump(n, l, p, height_socket, strength=0.3, distance=0.02):
    b = n.new('ShaderNodeBump')
    b.inputs['Strength'].default_value = strength
    b.inputs['Distance'].default_value = distance
    l.new(height_socket, b.inputs['Height'])
    l.new(b.outputs['Normal'], p.inputs['Normal'])
    return b

def mat_wood(name='wood', light='#d7ad7c', dark='#b98552', scale=6.0):
    key = ('wood', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    co = _coord(n)
    mp = n.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value = (1, 1, 14)
    l.new(co, mp.inputs['Vector'])
    # A fine straight grain with little contrast: the old distorted bands read as zebra stripes at icon size.
    w = n.new('ShaderNodeTexWave'); w.wave_type = 'BANDS'; w.bands_direction = 'X'
    w.inputs['Scale'].default_value = scale * 0.6; w.inputs['Distortion'].default_value = 1.2; w.inputs['Detail'].default_value = 1
    l.new(mp.outputs['Vector'], w.inputs['Vector'])
    ramp = n.new('ShaderNodeValToRGB')
    ramp.color_ramp.elements[0].color = lin(dark); ramp.color_ramp.elements[1].color = lin(light)
    ramp.color_ramp.elements[0].position = 0.1; ramp.color_ramp.elements[1].position = 0.95
    l.new(w.outputs['Fac'], ramp.inputs['Fac'])
    l.new(ramp.outputs['Color'], p.inputs['Base Color'])
    _set(p, rough=0.48, spec=0.4, coat=0.15)
    _M[key] = m
    return m

def mat_straw(name='straw', base='#e6d3a3', dark='#cdb47e', rings=140.0):
    """Nón lá leaves: concentric ribs (radius from the axis) + fine vertical grain."""
    key = ('straw', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    co = _coord(n)
    sep = n.new('ShaderNodeSeparateXYZ'); l.new(co, sep.inputs[0])
    vm = n.new('ShaderNodeVectorMath'); vm.operation = 'LENGTH'
    comb = n.new('ShaderNodeCombineXYZ'); l.new(sep.outputs[0], comb.inputs[0]); l.new(sep.outputs[1], comb.inputs[1])
    l.new(comb.outputs[0], vm.inputs[0])
    mul = n.new('ShaderNodeMath'); mul.operation = 'MULTIPLY'; mul.inputs[1].default_value = rings
    l.new(vm.outputs['Value'], mul.inputs[0])
    sn = n.new('ShaderNodeMath'); sn.operation = 'SINE'; l.new(mul.outputs[0], sn.inputs[0])
    mr = n.new('ShaderNodeMapRange'); mr.inputs['From Min'].default_value = -1; mr.inputs['From Max'].default_value = 1
    l.new(sn.outputs[0], mr.inputs['Value'])
    noise = n.new('ShaderNodeTexNoise'); noise.inputs['Scale'].default_value = 40; noise.inputs['Detail'].default_value = 4
    l.new(co, noise.inputs['Vector'])
    mix = n.new('ShaderNodeMix'); mix.data_type = 'RGBA'
    mix.inputs[6].default_value = lin(dark); mix.inputs[7].default_value = lin(base)
    l.new(noise.outputs['Fac'], mix.inputs[0])
    l.new(mix.outputs[2], p.inputs['Base Color'])
    _bump(n, l, p, mr.outputs['Result'], 0.35, 0.01)
    _set(p, rough=0.62, sheen=0.3, spec=0.3)
    _M[key] = m
    return m

def mat_kraft(name='kraft', base='#c9a273'):
    key = ('kraft', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    co = _coord(n)
    noise = n.new('ShaderNodeTexNoise'); noise.inputs['Scale'].default_value = 90; noise.inputs['Detail'].default_value = 8
    l.new(co, noise.inputs['Vector'])
    mix = n.new('ShaderNodeMix'); mix.data_type = 'RGBA'
    mix.inputs[6].default_value = lin('#b88e5e'); mix.inputs[7].default_value = lin(base)
    l.new(noise.outputs['Fac'], mix.inputs[0])
    l.new(mix.outputs[2], p.inputs['Base Color'])
    _bump(n, l, p, noise.outputs['Fac'], 0.12, 0.004)
    _set(p, rough=0.72, sheen=0.2, spec=0.25)
    _M[key] = m
    return m

def mat_lantern(name='lantern'):
    """Red silk lit from inside: warm emission under a red sheen."""
    key = ('lantern', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    _set(p, base=lin('#c81a14'), rough=0.42, sheen=0.5, emit=lin('#ff3a14'), emit_s=0.22, spec=0.35)
    _M[key] = m
    return m

def mat_bands(name, base_hex, band_hex, bands, axis=2, coat=0.6, rough=0.18):
    """Ceramic with painted rings: `bands` = [(z0, z1), …] in object space, painted band_hex."""
    key = ('bands', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    co = _coord(n)
    sep = n.new('ShaderNodeSeparateXYZ'); l.new(co, sep.inputs[0])
    acc = None
    for z0, z1 in bands:
        a = n.new('ShaderNodeMath'); a.operation = 'GREATER_THAN'; a.inputs[1].default_value = z0
        b = n.new('ShaderNodeMath'); b.operation = 'LESS_THAN'; b.inputs[1].default_value = z1
        l.new(sep.outputs[axis], a.inputs[0]); l.new(sep.outputs[axis], b.inputs[0])
        ab = n.new('ShaderNodeMath'); ab.operation = 'MULTIPLY'; l.new(a.outputs[0], ab.inputs[0]); l.new(b.outputs[0], ab.inputs[1])
        if acc is None:
            acc = ab
        else:
            mx = n.new('ShaderNodeMath'); mx.operation = 'MAXIMUM'; l.new(acc.outputs[0], mx.inputs[0]); l.new(ab.outputs[0], mx.inputs[1]); acc = mx
    mix = n.new('ShaderNodeMix'); mix.data_type = 'RGBA'
    mix.inputs[6].default_value = lin(base_hex); mix.inputs[7].default_value = lin(band_hex)
    l.new(acc.outputs[0], mix.inputs[0])
    l.new(mix.outputs[2], p.inputs['Base Color'])
    _set(p, rough=rough, coat=coat, spec=0.5)
    _M[key] = m
    return m

def mat_vase(name='vase'):
    """Bát Tràng blue-and-white: cobalt rings at the foot, shoulder and lip; a loose painted scroll on the belly."""
    key = ('vase', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    co = _coord(n)
    sep = n.new('ShaderNodeSeparateXYZ'); l.new(co, sep.inputs[0])
    def band(z0, z1):
        a = n.new('ShaderNodeMath'); a.operation = 'GREATER_THAN'; a.inputs[1].default_value = z0
        b = n.new('ShaderNodeMath'); b.operation = 'LESS_THAN'; b.inputs[1].default_value = z1
        l.new(sep.outputs[2], a.inputs[0]); l.new(sep.outputs[2], b.inputs[0])
        ab = n.new('ShaderNodeMath'); ab.operation = 'MULTIPLY'; l.new(a.outputs[0], ab.inputs[0]); l.new(b.outputs[0], ab.inputs[1])
        return ab.outputs[0]
    # belly scroll: wave texture distorted, thresholded, only inside the belly band
    wv = n.new('ShaderNodeTexWave'); wv.wave_type = 'RINGS'; wv.inputs['Scale'].default_value = 3.2
    wv.inputs['Distortion'].default_value = 9; wv.inputs['Detail'].default_value = 2; wv.inputs['Detail Scale'].default_value = 2.5
    l.new(co, wv.inputs['Vector'])
    th = n.new('ShaderNodeMath'); th.operation = 'GREATER_THAN'; th.inputs[1].default_value = 0.72
    l.new(wv.outputs['Fac'], th.inputs[0])
    belly = band(0.32, 0.95)
    mb = n.new('ShaderNodeMath'); mb.operation = 'MULTIPLY'; l.new(th.outputs[0], mb.inputs[0]); l.new(belly, mb.inputs[1])
    acc = mb.outputs[0]
    for z0, z1 in [(0.06, 0.12), (0.2, 0.235), (1.03, 1.07), (1.38, 1.47), (1.6, 1.7)]:
        mx = n.new('ShaderNodeMath'); mx.operation = 'MAXIMUM'; l.new(acc, mx.inputs[0]); l.new(band(z0, z1), mx.inputs[1]); acc = mx.outputs[0]
    mix = n.new('ShaderNodeMix'); mix.data_type = 'RGBA'
    mix.inputs[6].default_value = lin('#f6f4ee'); mix.inputs[7].default_value = lin('#1f4aa8')
    l.new(acc, mix.inputs[0])
    l.new(mix.outputs[2], p.inputs['Base Color'])
    _set(p, rough=0.14, coat=0.7, spec=0.5)
    _M[key] = m
    return m

def mat_brick_keys(name='keys', key_hex='#2a2d33', gap_hex='#c9ccd2', scale=(26, 9)):
    """A laptop keyboard: dark keys on aluminium, from a brick texture."""
    key = ('keys', name)
    if key in _M: return _M[key]
    m, n, l, p = _new(name)
    tc = n.new('ShaderNodeTexCoord')
    mp = n.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value = (scale[0], scale[1], 1)
    l.new(tc.outputs['UV'], mp.inputs['Vector'])
    br = n.new('ShaderNodeTexBrick'); br.offset = 0.0
    br.inputs['Scale'].default_value = 1.0; br.inputs['Mortar Size'].default_value = 0.08
    br.inputs['Color1'].default_value = lin(key_hex); br.inputs['Color2'].default_value = lin(key_hex)
    br.inputs['Mortar'].default_value = lin(gap_hex)
    br.inputs['Brick Width'].default_value = 1.0; br.inputs['Row Height'].default_value = 1.0
    l.new(mp.outputs['Vector'], br.inputs['Vector'])
    l.new(br.outputs['Color'], p.inputs['Base Color'])
    _set(p, rough=0.45, spec=0.3)
    _M[key] = m
    return m

def qr_image(name='qr', n_mod=29, seed=7):
    """A plain QR-like pattern (finder squares + random modules); not a real code, no brand."""
    random.seed(seed)
    px = 8
    size = (n_mod + 8) * px
    img = bpy.data.images.new(name, size, size, alpha=False)
    grid = [[0] * n_mod for _ in range(n_mod)]
    for y in range(n_mod):
        for x in range(n_mod):
            grid[y][x] = 1 if random.random() < 0.48 else 0
    def finder(ox, oy):
        for y in range(-1, 8):
            for x in range(-1, 8):
                X, Y = ox + x, oy + y
                if 0 <= X < n_mod and 0 <= Y < n_mod:
                    on = (0 <= x <= 6 and 0 <= y <= 6) and (x in (0, 6) or y in (0, 6) or (2 <= x <= 4 and 2 <= y <= 4))
                    grid[Y][X] = 1 if on else 0
    finder(0, 0); finder(n_mod - 7, 0); finder(0, n_mod - 7)
    ink = lin('#12233d')
    pix = [1.0] * (size * size * 4)
    for y in range(n_mod):
        for x in range(n_mod):
            if grid[y][x]:
                for yy in range(px):
                    for xx in range(px):
                        X = (x + 4) * px + xx
                        Y = size - 1 - ((y + 4) * px + yy)
                        i = (Y * size + X) * 4
                        pix[i:i + 3] = ink[:3]
    img.pixels = pix
    return img

# ---------- geometry ----------
COLL = None
def collection(name):
    global COLL
    c = bpy.data.collections.new(name)
    bpy.context.scene.collection.children.link(c)
    COLL = c
    return c

def _link(o):
    (COLL or bpy.context.scene.collection).objects.link(o)
    return o

def _mesh_obj(name, bm, mat, smooth=True):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    o = bpy.data.objects.new(name, me)
    _link(o)
    if mat: me.materials.append(mat)
    if smooth: me.shade_smooth()
    return o

def place(o, loc=(0, 0, 0), rot=(0, 0, 0), scale=None, parent=None):
    o.location = Vector(loc)
    o.rotation_euler = Euler([radians(a) for a in rot])
    if scale is not None:
        o.scale = (scale, scale, scale) if isinstance(scale, (int, float)) else scale
    if parent is not None:
        o.parent = parent
    return o

def group(name, loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    e = bpy.data.objects.new(name, None)
    _link(e)
    place(e, loc, rot, scale, parent)
    return e

def _bevel(o, width, segs=6, angle=40, weighted=True, clamp=True):
    b = o.modifiers.new('bev', 'BEVEL')
    b.width = width
    b.segments = segs
    b.limit_method = 'ANGLE'
    b.angle_limit = radians(angle)
    b.use_clamp_overlap = clamp
    b.profile = 0.5
    if weighted:
        w = o.modifiers.new('wn', 'WEIGHTED_NORMAL')
        w.keep_sharp = True
        w.weight = 100
    return o

def rbox(name, size, r=0.06, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, segs=6, base=False):
    """Rounded box. `base` puts its bottom at loc.z."""
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co.x *= size[0]; v.co.y *= size[1]; v.co.z *= size[2]
        if base: v.co.z += size[2] / 2
    o = _mesh_obj(name, bm, mat)
    _bevel(o, min(max(r, PUFF * min(size)), min(size) * 0.49), max(segs, 10))
    return place(o, loc, rot, None, parent)

def rrect_slab(name, w, d, h, cr, bev, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, cseg=12, bseg=6, base=True):
    """A rounded-rectangle footprint (corner radius cr) extruded h, rims bevelled `bev` — tiles, bubbles, tags."""
    bm = bmesh.new()
    cr = min(cr, w / 2 - 1e-4, d / 2 - 1e-4)
    pts = []
    for cx, cy, a0 in ((w / 2 - cr, d / 2 - cr, 0), (-w / 2 + cr, d / 2 - cr, 90), (-w / 2 + cr, -d / 2 + cr, 180), (w / 2 - cr, -d / 2 + cr, 270)):
        for i in range(cseg + 1):
            a = radians(a0 + 90 * i / cseg)
            pts.append((cx + cr * cos(a), cy + cr * sin(a)))
    z0 = 0 if base else -h / 2
    bot = [bm.verts.new((x, y, z0)) for x, y in pts]
    top = [bm.verts.new((x, y, z0 + h)) for x, y in pts]
    bm.faces.new(list(reversed(bot)))
    bm.faces.new(top)
    nn = len(pts)
    for i in range(nn):
        j = (i + 1) % nn
        bm.faces.new((bot[i], bot[j], top[j], top[i]))
    o = _mesh_obj(name, bm, mat)
    if bev > 0:
        _bevel(o, min(max(bev, PUFF * h), h * 0.49), max(bseg, 10), angle=60)
    return place(o, loc, rot, None, parent)

def shape_slab(name, pts, h, bev, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, bseg=5, base=True):
    """Any closed 2D outline (counter-clockwise) extruded h, rims bevelled."""
    bm = bmesh.new()
    z0 = 0 if base else -h / 2
    bot = [bm.verts.new((x, y, z0)) for x, y in pts]
    top = [bm.verts.new((x, y, z0 + h)) for x, y in pts]
    bm.faces.new(list(reversed(bot)))
    bm.faces.new(top)
    nn = len(pts)
    for i in range(nn):
        j = (i + 1) % nn
        bm.faces.new((bot[i], bot[j], top[j], top[i]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    o = _mesh_obj(name, bm, mat)
    if bev > 0:
        _bevel(o, min(max(bev, PUFF * 1.3 * h), h * 0.49), max(bseg, 10), angle=50)
    return place(o, loc, rot, None, parent)

def lathe(name, profile, mat=None, seg=96, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, subsurf=1, radial=None, smooth=True):
    """Revolve [(r, z), …] around Z. r == 0 at an end closes it. `radial(theta, r, z) -> r` shapes ribs."""
    bm = bmesh.new()
    rings = []
    for (r, z) in profile:
        if r <= 1e-6:
            rings.append([bm.verts.new((0, 0, z))])
        else:
            ring = []
            for i in range(seg):
                t = 2 * pi * i / seg
                rr = radial(t, r, z) if radial else r
                ring.append(bm.verts.new((rr * cos(t), rr * sin(t), z)))
            rings.append(ring)
    for a, b in zip(rings, rings[1:]):
        if len(a) == 1 and len(b) == 1:
            continue
        if len(a) == 1:
            for i in range(seg):
                bm.faces.new((a[0], b[i], b[(i + 1) % seg]))
        elif len(b) == 1:
            for i in range(seg):
                bm.faces.new((a[i], b[0], a[(i + 1) % seg]))
        else:
            for i in range(seg):
                j = (i + 1) % seg
                bm.faces.new((a[i], a[j], b[j], b[i]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    o = _mesh_obj(name, bm, mat, smooth)
    if subsurf:
        s = o.modifiers.new('sub', 'SUBSURF'); s.levels = subsurf; s.render_levels = subsurf
    return place(o, loc, rot, None, parent)

def cyl(name, r, h, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, bev=0.02, seg=64, base=True):
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=seg, radius1=r, radius2=r, depth=h)
    if base:
        for v in bm.verts: v.co.z += h / 2
    o = _mesh_obj(name, bm, mat)
    if bev > 0:
        _bevel(o, min(max(bev, PUFF * 0.5 * min(h, 2 * r)), h * 0.49, r * 0.49), 8, angle=50)
    return place(o, loc, rot, None, parent)

def cone(name, r1, r2, h, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, bev=0.01, seg=64, base=True):
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=seg, radius1=r1, radius2=r2, depth=h)
    if base:
        for v in bm.verts: v.co.z += h / 2
    o = _mesh_obj(name, bm, mat)
    if bev > 0:
        _bevel(o, min(bev, h * 0.49), 4, angle=50)
    return place(o, loc, rot, None, parent)

def sphere(name, r, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, scale=None, seg=64):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=seg, v_segments=seg // 2, radius=r)
    o = _mesh_obj(name, bm, mat)
    return place(o, loc, rot, scale, parent)

def torus(name, R, r, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, seg=96, rseg=24, arc=360):
    bm = bmesh.new()
    rings = []
    steps = seg if arc >= 360 else seg + 1
    for i in range(steps):
        a = radians(arc) * i / seg
        c = Vector((R * cos(a), R * sin(a), 0))
        out = Vector((cos(a), sin(a), 0))
        ring = []
        for j in range(rseg):
            b = 2 * pi * j / rseg
            ring.append(bm.verts.new(c + out * (r * cos(b)) + Vector((0, 0, r * sin(b)))))
        rings.append(ring)
    pairs = list(zip(rings, rings[1:]))
    if arc >= 360: pairs.append((rings[-1], rings[0]))
    for a_, b_ in pairs:
        for j in range(rseg):
            k = (j + 1) % rseg
            bm.faces.new((a_[j], b_[j], b_[k], a_[k]))
    if arc < 360:
        bm.faces.new(list(reversed(rings[0]))); bm.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    o = _mesh_obj(name, bm, mat)
    return place(o, loc, rot, None, parent)

def tube(name, pts, radius, mat=None, parent=None, res=12, smooth_path=True, cap=True):
    """A rope/handle/pole along points (a smooth Bézier through them)."""
    cu = bpy.data.curves.new(name, 'CURVE')
    cu.dimensions = '3D'
    cu.bevel_depth = radius
    cu.bevel_resolution = 6
    cu.resolution_u = res
    cu.use_fill_caps = cap
    sp = cu.splines.new('BEZIER')
    sp.bezier_points.add(len(pts) - 1)
    for bp, p in zip(sp.bezier_points, pts):
        bp.co = Vector(p)
        bp.handle_left_type = bp.handle_right_type = 'AUTO' if smooth_path else 'VECTOR'
    o = bpy.data.objects.new(name, cu)
    _link(o)
    if mat: cu.materials.append(mat)
    if parent is not None: o.parent = parent
    return o

_FONT = []
def font():
    """eno's own face (Open Runde Bold, converted to TTF by the runner: UCP_FONT), else Arial Bold; both cover Vietnamese."""
    if not _FONT:
        for p in (os.environ.get('UCP_FONT', ''), '/System/Library/Fonts/Supplemental/Arial Bold.ttf'):
            if p and os.path.exists(p):
                _FONT.append(bpy.data.fonts.load(p))
                break
        else:
            _FONT.append(None)
    return _FONT[0]

def text(name, body, size, mat=None, extrude=0.01, loc=(0, 0, 0), rot=(90, 0, 0), parent=None, align='CENTER', bold=True):
    cu = bpy.data.curves.new(name, 'FONT')
    if font(): cu.font = font()
    cu.body = body
    cu.size = size
    cu.extrude = extrude
    cu.bevel_depth = extrude * 0.3
    cu.align_x = align
    cu.align_y = 'CENTER'
    o = bpy.data.objects.new(name, cu)
    _link(o)
    if mat: cu.materials.append(mat)
    return place(o, loc, rot, None, parent)

def plane(name, w, h, mat=None, loc=(0, 0, 0), rot=(0, 0, 0), parent=None, subdiv=0):
    bm = bmesh.new()
    bmesh.ops.create_grid(bm, x_segments=subdiv + 1, y_segments=subdiv + 1, size=0.5)
    for v in bm.verts:
        v.co.x *= w; v.co.y *= h
    uv = bm.loops.layers.uv.new('UVMap')
    for f in bm.faces:
        for lp in f.loops:
            lp[uv].uv = (lp.vert.co.x / w + 0.5, lp.vert.co.y / h + 0.5)
    o = _mesh_obj(name, bm, mat, smooth=True)
    return place(o, loc, rot, None, parent)

def star_pts(ro, ri, n=5, rot=90):
    pts = []
    for i in range(n * 2):
        r = ro if i % 2 == 0 else ri
        a = radians(rot + 180 * i / n)
        pts.append((r * cos(a), r * sin(a)))
    return pts

def rr_pts(w, d, cr, cseg=10):
    pts = []
    for cx, cy, a0 in ((w / 2 - cr, d / 2 - cr, 0), (-w / 2 + cr, d / 2 - cr, 90), (-w / 2 + cr, -d / 2 + cr, 180), (w / 2 - cr, -d / 2 + cr, 270)):
        for i in range(cseg + 1):
            a = radians(a0 + 90 * i / cseg)
            pts.append((cx + cr * cos(a), cy + cr * sin(a)))
    return pts

def heart_pts(s=1.0, n=60):
    pts = []
    for i in range(n):
        t = 2 * pi * i / n
        x = 16 * sin(t) ** 3
        y = 13 * cos(t) - 5 * cos(2 * t) - 2 * cos(3 * t) - cos(4 * t)
        pts.append((x * s / 16, y * s / 16))
    return pts

def all_children(e):
    out = []
    for c in e.children:
        out.append(c); out += all_children(c)
    return out

def hide_tree(e, hidden=True):
    for o in [e] + all_children(e):
        o.hide_render = hidden

# ---------- shared materials ----------
def M():
    return {
        'white': mat_clay('white', WHITE, rough=0.55, sheen=0.2),
        'off': mat_clay('off', OFFWHITE, rough=0.6),
        'blue': mat_clay('blue', BLUE, rough=0.34, coat=0.35, spec=0.5),
        'bluep': mat_plastic('bluep', '#1c6fe0'),
        'blued': mat_clay('blued', BLUE_DARK, rough=0.45),
        'bluel': mat_clay('bluel', BLUE_LIGHT, rough=0.5),
        'red': mat_clay('red', RED, rough=0.34, coat=0.35, spec=0.5),
        'yellow': mat_clay('yellow', YELLOW, rough=0.45),
        'wood': mat_wood('wood', '#dcb383', '#c99b65'),
        'wood_dark': mat_wood('wood_dark', '#9a6a3f', '#7a4f2c', 8),
        'steel': mat_metal('steel', '#dfe3e8', 0.2),
        'alu': mat_metal('alu', '#c9ced6', 0.32),
        'brass': mat_metal('brass', '#d9b46a', 0.25),
        'glass': mat_glass(),
        'smoke': mat_glass('smoke', '#3b4250', 0.05),
        'dark': mat_clay('dark', '#24272d', rough=0.35, coat=0.3, spec=0.5),
        'rubber': mat_clay('rubber', '#2b2d31', rough=0.7, sheen=0.0),
        'kraft': mat_kraft(),
        'card': mat_kraft('card', '#cfa06a'),
        'straw': mat_straw(),
        'lantern': mat_lantern(),
        'coffee': mat_clay('coffee', '#3a2416', rough=0.12, coat=0.6),
        'milk': mat_clay('milk', '#efe3c8', rough=0.3, sss=0.2),
        'cream': mat_clay('cream', '#efe6d2', rough=0.55),
        'warm': mat_emit('warm', '#ffd9a0', 2.2, '#ffe9c8'),
        'mango': mat_clay('mango', '#f2b84a', rough=0.4, coat=0.2),
        'note': mat_clay('note', '#9cc6ea', rough=0.5, sheen=0.1),
        'black': mat_clay('black', '#15171b', rough=0.25, coat=0.5),
        'awnl': mat_clay('awnl', '#cfe3f5', rough=0.5),
        'tiletop': mat_clay('tiletop', TILE, rough=0.5, sheen=0.05, coat=0.1),
        'ochre': mat_clay('ochre', OCHRE, rough=0.62, sheen=0.1),
        'sand': mat_clay('sand', SAND, rough=0.55),
        'creamy': mat_clay('creamy', CREAM, rough=0.55, sheen=0.15),
        'navy': mat_clay('navy', NAVY, rough=0.38, coat=0.25),
        'space': mat_metal('space', SPACE, 0.34),
    }
