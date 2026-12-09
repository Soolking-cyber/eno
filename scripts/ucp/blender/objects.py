"""Object builders for the ucp.eno.vn clay set. Each returns an Empty (a group) standing on z = 0, front facing -Y."""
from lib import *
from lib import _mesh_obj, _new, _set, _coord, _M, _bevel, _link

TILE_TOP = 0.42

def tile(m, name='tile', size=2.0, parent=None, on=False, loc=(0, 0, 0)):
    g = group(name, loc=loc, parent=parent)
    # v3: two clean layers — a light brand-tint top on an eno-blue foot (the striped wood foot read as cheap at icon size).
    rrect_slab(name + '_base', size * 0.965, size * 0.965, 0.22, 0.42, 0.06, m['blue'], parent=g, bseg=6)
    rrect_slab(name + '_top', size, size, 0.25, 0.45, 0.1, m['tiletop'], loc=(0, 0, 0.175), parent=g, bseg=8)
    if on:
        pts = rr_pts(size - 0.16, size - 0.16, 0.38, 12)
        tube(name + '_glow', [(x, y, TILE_TOP + 0.005) for x, y in pts] + [(pts[0][0], pts[0][1], TILE_TOP + 0.005)], 0.022,
             mat_emit('glowring', '#5aa4ff', 5.0, '#cfe3ff'), parent=g, smooth_path=False)
    return g

def hat(m, name='hat', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, strap=False):
    g = group(name, loc, rot, scale, parent)
    H, R, th = 0.82, 1.0, 0.018
    outer = []
    for i in range(0, 25):
        t = i / 24
        r = R * t
        outer.append((r, H * (1 - t ** 0.93)))
    prof = [(0, H + 0.004)] + outer[1:] + [(R + 0.012, -0.004), (R - 0.006, -0.01)]
    inner = [(r * 0.985, z - th) for (r, z) in reversed(outer[2:])] + [(0, H - th - 0.02)]
    lathe(name + '_cone', prof + inner, m['straw'], seg=128, parent=g, subsurf=1)
    if strap:
        tube(name + '_strap', [(-0.62, 0.05, 0.22), (-0.35, -0.05, -0.32), (0.0, -0.08, -0.48), (0.35, -0.05, -0.32), (0.62, 0.05, 0.22)], 0.018,
             mat_clay('ribbon', BLUE, rough=0.3, sheen=0.6), parent=g)
    return g

def lantern(m, name='lantern', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, string=0.35):
    g = group(name, loc, rot, scale, parent)
    prof = [(0.1, 0.0), (0.2, 0.04), (0.32, 0.14), (0.4, 0.3), (0.43, 0.48), (0.4, 0.66), (0.32, 0.82), (0.2, 0.94), (0.1, 0.98)]
    ribs = 14
    lathe(name + '_body', prof, m['lantern'], seg=168, parent=g, subsurf=1,
          radial=lambda t, r, z: r * (1 - 0.045 * (0.5 - 0.5 * cos(ribs * t))))
    for z, nm in ((-0.03, 'bot'), (0.95, 'top')):
        cyl(name + '_' + nm, 0.13, 0.07, m['wood_dark'], loc=(0, 0, z), parent=g, bev=0.015)
        torus(name + '_' + nm + 'ring', 0.13, 0.012, m['brass'], loc=(0, 0, z + (0.07 if nm == 'top' else 0.0)), parent=g)
    cyl(name + '_fin', 0.035, 0.08, m['brass'], loc=(0, 0, 1.02), parent=g, bev=0.01)
    torus(name + '_hook', 0.045, 0.01, m['brass'], loc=(0, 0, 1.14), rot=(90, 0, 0), parent=g)
    if string:
        tube(name + '_str', [(0, 0, 1.18), (0, 0, 1.18 + string)], 0.008, m['dark'], parent=g)
    sphere(name + '_knot', 0.04, m['red'], loc=(0, 0, -0.08), parent=g)
    lathe(name + '_tassel', [(0, -0.07), (0.035, -0.09), (0.05, -0.16), (0.06, -0.32), (0.07, -0.42), (0, -0.43)], m['red'], seg=64, parent=g, subsurf=1,
          radial=lambda t, r, z: r * (1 - 0.12 * (0.5 - 0.5 * cos(28 * t))))
    torus(name + '_tband', 0.048, 0.012, m['yellow'], loc=(0, 0, -0.15), parent=g)
    return g

def phin_cup(m, name='phin', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, phin=True):
    g = group(name, loc, rot, scale, parent)
    prof = [(0, 0.0), (0.27, 0.0), (0.29, 0.015), (0.305, 0.3), (0.32, 0.62), (0.325, 0.66), (0.31, 0.665), (0.3, 0.64), (0.285, 0.3), (0.265, 0.055), (0, 0.055)]
    lathe(name + '_glass', prof, m['glass'], seg=96, parent=g, subsurf=1)
    cyl(name + '_milk', 0.262, 0.11, m['milk'], loc=(0, 0, 0.058), parent=g, bev=0.004)
    lathe(name + '_cof', [(0, 0.168), (0.264, 0.168), (0.28, 0.3), (0.29, 0.5), (0, 0.5)], m['coffee'], seg=96, parent=g, subsurf=0)
    if phin:
        cyl(name + '_plate', 0.37, 0.018, m['steel'], loc=(0, 0, 0.665), parent=g, bev=0.006)
        lathe(name + '_ch', [(0, 0.683), (0.22, 0.683), (0.235, 0.7), (0.25, 0.97), (0.262, 0.985), (0, 0.985)], m['steel'], seg=96, parent=g, subsurf=0)
        cyl(name + '_lid', 0.268, 0.04, m['steel'], loc=(0, 0, 0.985), parent=g, bev=0.012)
        cyl(name + '_knob', 0.05, 0.05, m['steel'], loc=(0, 0, 1.025), parent=g, bev=0.015)
    return g

def coffee_bag(m, name='bag', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, label='ROBUSTA'):
    g = group(name, loc, rot, scale, parent)
    W, D, Hh = 0.66, 0.34, 1.0
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    bmesh.ops.subdivide_edges(bm, edges=bm.edges[:], cuts=5, use_grid_fill=True)
    for v in bm.verts:
        t = v.co.z + 0.5
        v.co.x *= W * (1 + 0.05 * sin(pi * t))
        v.co.y *= D * (1 - 0.9 * t ** 1.7)
        v.co.z = t * Hh
    o = _mesh_obj(name + '_pouch', bm, m['kraft'])
    s = o.modifiers.new('sub', 'SUBSURF'); s.levels = 2; s.render_levels = 2
    o.parent = g
    rbox(name + '_seal', (W * 1.0, 0.05, 0.1), 0.02, m['kraft'], loc=(0, 0, Hh - 0.02), parent=g)
    tz = 0.42
    y_front = -(D / 2) * (1 - 0.9 * tz ** 1.7) - 0.004
    tilt = math.degrees(math.atan((D / 2) * 0.9 * 1.7 * tz ** 0.7 / Hh))
    lab = group(name + '_lab', loc=(0, y_front, tz * Hh), rot=(-tilt, 0, 0), parent=g)
    rrect_slab(name + '_label', 0.46, 0.34, 0.012, 0.05, 0.004, m['blue'], loc=(0, 0, 0), rot=(90, 0, 0), parent=lab, base=False)
    if label:
        text(name + '_txt', label, 0.075, m['white'], extrude=0.003, loc=(0, -0.008, 0.02), rot=(90, 0, 0), parent=lab)
        rbox(name + '_rule', (0.22, 0.004, 0.012), 0.004, m['white'], loc=(0, -0.008, -0.07), parent=lab)
    return g

def phone(m, name='phone', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, screen=None):
    """Lies flat (screen up, +Z), long side along Y."""
    g = group(name, loc, rot, scale, parent)
    W, L, T = 0.5, 1.03, 0.055
    rrect_slab(name + '_body', W, L, T, 0.075, 0.02, mat_metal('graphite', '#3b4048', 0.3), parent=g)
    rrect_slab(name + '_glassf', W - 0.012, L - 0.012, 0.004, 0.07, 0.0015, m['black'], loc=(0, 0, T - 0.001), parent=g)
    if screen:
        plane(name + '_scr', W - 0.06, (W - 0.06) * 1688 / 780, mat_image('scr_' + name, screen, 1.1), loc=(0, 0, T + 0.0045), parent=g)
    cam = group(name + '_camg', loc=(-0.1, 0.36, 0), parent=g)
    rrect_slab(name + '_bump', 0.2, 0.2, 0.02, 0.05, 0.008, mat_metal('graphite', '#3b4048', 0.3), loc=(0, 0, -0.02), parent=cam)
    for dx, dy in ((-0.045, 0.045), (0.045, -0.045)):
        cyl(name + '_lens', 0.035, 0.025, m['smoke'], loc=(dx, dy, -0.04), parent=cam, bev=0.006)
    return g

def laptop(m, name='laptop', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, screen=None, angle=108, body='space'):
    g = group(name, loc, rot, scale, parent)
    W, D, T = 1.6, 1.08, 0.05
    alu = m[body]
    rrect_slab(name + '_base', W, D, T, 0.06, 0.018, alu, parent=g)
    plane(name + '_keys', 1.36, 0.46, mat_brick_keys(), loc=(0, 0.17, T + 0.0015), parent=g)
    rrect_slab(name + '_pad', 0.56, 0.32, 0.002, 0.03, 0.0, mat_metal('space2', '#6c7683', 0.42), loc=(0, -0.27, T), parent=g)
    lid = group(name + '_lidg', loc=(0, D / 2 - 0.01, T), rot=(-angle, 0, 0), parent=g)
    rrect_slab(name + '_lid', W, D - 0.02, 0.03, 0.06, 0.012, alu, loc=(0, -(D - 0.02) / 2, 0), parent=lid)
    rrect_slab(name + '_bez', W - 0.03, D - 0.05, 0.003, 0.05, 0.0, m['black'], loc=(0, -(D - 0.02) / 2, -0.002), parent=lid)
    if screen:
        sw = W - 0.12
        plane(name + '_scr', sw, sw * 900 / 1440, mat_image('scr_' + name, screen, 1.15), loc=(0, -(D - 0.02) / 2 - 0.02, -0.0035), rot=(180, 0, 0), parent=lid)
    return g

def helmet(m, name='helmet', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    shell = group(name + '_s', scale=1.0, parent=g)
    shell.scale = (1.0, 1.16, 1.0)
    prof = [(0, 0.44), (0.16, 0.425), (0.3, 0.37), (0.41, 0.27), (0.48, 0.14), (0.505, 0.04), (0.51, 0.0), (0.49, -0.005), (0.475, 0.04), (0.46, 0.13), (0.39, 0.26), (0.28, 0.35), (0.15, 0.4), (0, 0.41)]
    lathe(name + '_shell', prof, mat_clay('helmetblue', '#0656c8', rough=0.16, sheen=0.0, coat=1.0, spec=0.6), seg=128, parent=shell, subsurf=1)
    torus(name + '_rim', 0.5, 0.022, m['rubber'], loc=(0, 0, 0.005), parent=shell)
    pts = []
    for i in range(0, 41):
        a = radians(205 + 130 * i / 40)
        pts.append((0.7 * cos(a), 0.62 * sin(a)))
    for i in range(40, -1, -1):
        a = radians(205 + 130 * i / 40)
        pts.append((0.49 * cos(a), 0.49 * sin(a)))
    vis = shape_slab(name + '_visor', pts, 0.012, 0.004, mat_glass('visor', '#b9c3d3', 0.08), loc=(0, 0, 0.06), rot=(-10, 0, 0), parent=shell)
    tube(name + '_strap', [(-0.5, 0.05, 0.02), (-0.4, -0.06, -0.22), (0.0, -0.14, -0.32), (0.4, -0.06, -0.22), (0.5, 0.05, 0.02)], 0.01, mat_clay('strapnavy', '#1d2a44', 0.6), parent=g)
    rbox(name + '_buckle', (0.07, 0.025, 0.045), 0.01, m['dark'], loc=(0.0, -0.14, -0.32), parent=g)
    return g

def vase(m, name='vase', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    prof = [(0, 0), (0.2, 0), (0.235, 0.02), (0.25, 0.09), (0.33, 0.24), (0.43, 0.45), (0.465, 0.62), (0.44, 0.82), (0.35, 1.0), (0.22, 1.16),
            (0.15, 1.3), (0.15, 1.44), (0.21, 1.6), (0.25, 1.69), (0.235, 1.715), (0.205, 1.69), (0.13, 1.5), (0, 1.48)]
    lathe(name + '_body', prof, mat_vase(), seg=128, parent=g, subsurf=1)
    return g

def parcel(m, name='parcel', size=(0.9, 0.7, 0.6), loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, tape='blue', label=True):
    g = group(name, loc, rot, scale, parent)
    w, d, h = size
    rbox(name + '_box', size, 0.03, m['card'], base=True, parent=g)
    tm = m[tape]
    rbox(name + '_tapeT', (w + 0.006, 0.16, 0.006), 0.003, tm, loc=(0, 0, h), parent=g)
    for sx in (-1, 1):
        rbox(name + '_tapeS%d' % sx, (0.006, 0.16, h * 0.35), 0.003, tm, loc=(sx * (w / 2 + 0.002), 0, h - h * 0.175), parent=g)
    if label:
        lab = group(name + '_lab', loc=(w * 0.18, -d / 2 - 0.004, h * 0.45), parent=g)
        rbox(name + '_label', (0.3, 0.006, 0.2), 0.008, m['white'], parent=lab)
        for i in range(7):
            ww = 0.012 if i % 3 else 0.02
            rbox(name + '_bar%d' % i, (ww, 0.004, 0.07), 0.0, m['dark'], loc=(-0.1 + i * 0.033, -0.004, -0.04), parent=lab)
        rbox(name + '_ln', (0.18, 0.004, 0.018), 0.0, m['blue'], loc=(-0.02, -0.004, 0.05), parent=lab)
    return g

def stool(m, name='stool', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, mat=None, H=0.5, S=0.48):
    g = group(name, loc, rot, scale, parent)
    mm = mat or m['bluep']
    rrect_slab(name + '_seat', S, S, 0.05, 0.1, 0.02, mm, loc=(0, 0, H - 0.05), parent=g)
    k = S / 2 - 0.05
    for sx, sy in ((1, 1), (1, -1), (-1, 1), (-1, -1)):
        rbox(name + '_leg', (0.07, 0.07, H - 0.02), 0.02, mm, loc=(sx * (k + 0.015), sy * (k + 0.015), (H - 0.02) / 2), rot=(sy * 4, -sx * 4, 0), parent=g)
    for i, (dx, dy, w_, d_) in enumerate(((0, k, 2 * k, 0.03), (0, -k, 2 * k, 0.03), (k, 0, 0.03, 2 * k), (-k, 0, 0.03, 2 * k))):
        rbox(name + '_sk%d' % i, (w_, d_, 0.08), 0.012, mm, loc=(dx, dy, H - 0.09), parent=g)
    return g

def low_table(m, name='table', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    rrect_slab(name + '_top', 0.9, 0.62, 0.05, 0.08, 0.02, m['wood'], loc=(0, 0, 0.62), parent=g)
    for sx, sy in ((1, 1), (1, -1), (-1, 1), (-1, -1)):
        rbox(name + '_leg', (0.06, 0.06, 0.62), 0.02, m['alu'], loc=(sx * 0.36, sy * 0.23, 0.31), parent=g)
    return g

def scooter(m, name='scooter', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, body=None):
    """Front toward +X."""
    g = group(name, loc, rot, scale, parent)
    bm_ = body or mat_plastic('scooterblue', BLUE, 0.25, 0.8)
    # v3: a chunky toy Vespa. The rear cowl is one wide, heavily rounded body that covers the top of the rear wheel (it was an
    # egg floating over it), the leg shield is wide, and the steering column is body-coloured and thick (a thin white stick read
    # as broken). Fat little wheels; nothing thinner than a mirror stem.
    for x, nm in ((0.8, 'f'), (-0.66, 'r')):
        torus(name + '_tire' + nm, 0.2, 0.1, m['rubber'], loc=(x, 0, 0.3), rot=(90, 0, 0), parent=g)
        cyl(name + '_hub' + nm, 0.13, 0.15, m['white'], loc=(x, 0.075, 0.3), rot=(90, 0, 0), parent=g, bev=0.035)
    rbox(name + '_rear', (1.0, 0.58, 0.52), 0.24, bm_, loc=(-0.45, 0, 0.63), parent=g, segs=8)
    rbox(name + '_floor', (0.74, 0.46, 0.1), 0.045, bm_, loc=(0.13, 0, 0.38), parent=g)
    rbox(name + '_mat', (0.6, 0.36, 0.012), 0.005, m['rubber'], loc=(0.12, 0, 0.435), parent=g)
    rbox(name + '_shield', (0.18, 0.62, 0.92), 0.08, bm_, loc=(0.57, 0, 0.82), rot=(0, -12, 0), parent=g, segs=8)
    sphere(name + '_fender', 0.31, bm_, loc=(0.81, 0, 0.55), scale=(1.05, 0.66, 0.5), parent=g)
    rbox(name + '_col', (0.15, 0.17, 0.4), 0.065, bm_, loc=(0.68, 0, 1.25), rot=(0, -12, 0), parent=g)
    rbox(name + '_head', (0.32, 0.64, 0.17), 0.075, bm_, loc=(0.71, 0, 1.46), parent=g, segs=8)
    cyl(name + '_lamp', 0.1, 0.06, m['steel'], loc=(0.86, 0, 1.46), rot=(0, 90, 0), parent=g, bev=0.02)
    sphere(name + '_lens', 0.08, mat_emit('lampglow', '#fff6e0', 1.5), loc=(0.915, 0, 1.46), scale=(0.45, 1, 1), parent=g)
    for sy in (-1, 1):
        cyl(name + '_grip%d' % sy, 0.045, 0.14, m['rubber'], loc=(0.7, sy * 0.38, 1.46), rot=(90, 0, 0), parent=g, bev=0.015)
        tube(name + '_mstem%d' % sy, [(0.7, sy * 0.24, 1.53), (0.66, sy * 0.3, 1.66)], 0.018, m['steel'], parent=g)
        cyl(name + '_mir%d' % sy, 0.075, 0.03, m['steel'], loc=(0.66, sy * 0.31, 1.7), rot=(0, 90, 0), parent=g, bev=0.012)
    rbox(name + '_seat', (0.72, 0.44, 0.15), 0.07, m['dark'], loc=(-0.4, 0, 0.95), parent=g, segs=8)
    rbox(name + '_tail', (0.07, 0.2, 0.08), 0.03, m['red'], loc=(-0.96, 0, 0.72), parent=g)
    return g

def shophouse(m, name='shop', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, flag=True, heart=False, tank=True, W=1.05, D=1.15, H=2.2):
    """A narrow Vietnamese tube house: shop on the ground floor, blue shutters, a balcony, the flag on the roof."""
    g = group(name, loc, rot, scale, parent)
    wm = m['white']
    rbox(name + '_body', (W, D, H), 0.04, m['ochre'], base=True, parent=g)
    fy = -D / 2
    # ground floor: a lit shop behind glass, two mullions
    plane(name + '_shopin', W - 0.22, 0.72, m['warm'], loc=(0, fy - 0.003, 0.42), rot=(90, 0, 0), parent=g)
    for x in (-(W - 0.22) / 2, 0.0, (W - 0.22) / 2):
        rbox(name + '_mul', (0.035, 0.03, 0.74), 0.01, wm, loc=(x, fy - 0.01, 0.43), parent=g)
    for i, (sx, h_) in enumerate(((-0.22, 0.18), (0.2, 0.24))):
        rbox(name + '_goods%d' % i, (0.2, 0.02, h_), 0.02, m['card'] if i else m['bluel'], loc=(sx, fy - 0.006, 0.1 + h_ / 2), parent=g)
    rbox(name + '_sill', (W - 0.16, 0.06, 0.05), 0.015, wm, loc=(0, fy - 0.03, 0.055), parent=g)
    # awning: alternating blue / white slats sloping out, scalloped edge
    aw = group(name + '_aw', loc=(0, fy, 0.95), rot=(-26, 0, 0), parent=g)
    n = 7
    sw = (W + 0.06) / n
    for i in range(n):
        x = -(W + 0.06) / 2 + sw * (i + 0.5)
        mt = m['blue'] if i % 2 == 0 else m['awnl']
        rbox(name + '_sl%d' % i, (sw + 0.002, 0.56, 0.045), 0.014, mt, loc=(x, -0.28, 0), parent=aw)
        cyl(name + '_sc%d' % i, sw / 2, 0.045, mt, loc=(x, -0.56, -0.0225), parent=aw, bev=0.012, seg=48)
    # first floor: blue shutters behind a balcony
    for sx in (-1, 1):
        rbox(name + '_sh%d' % sx, (0.25, 0.03, 0.5), 0.02, m['blue'], loc=(sx * 0.14, fy - 0.005, 1.42), parent=g)
        for k in range(5):
            rbox(name + '_lv%d%d' % (sx, k), (0.2, 0.012, 0.012), 0.004, m['blued'], loc=(sx * 0.14, fy - 0.022, 1.25 + k * 0.08), parent=g)
    rbox(name + '_bal', (W + 0.02, 0.28, 0.05), 0.02, wm, loc=(0, fy - 0.12, 1.13), parent=g)
    rbox(name + '_rail', (W + 0.02, 0.035, 0.035), 0.012, wm, loc=(0, fy - 0.245, 1.42), parent=g)
    for k in range(9):
        x = -W / 2 + 0.02 + k * (W - 0.04) / 8
        cyl(name + '_bar%d' % k, 0.012, 0.25, wm, loc=(x, fy - 0.245, 1.155), parent=g, bev=0.004, seg=16)
    # second floor: a small arched window
    rbox(name + '_win', (0.36, 0.03, 0.32), 0.04, m['blue'], loc=(0, fy - 0.005, 1.86), parent=g)
    rbox(name + '_winf', (0.42, 0.04, 0.04), 0.012, wm, loc=(0, fy - 0.015, 1.69), parent=g)
    # roof: a parapet cap, the steel water tank
    rbox(name + '_cap', (W + 0.06, D + 0.06, 0.08), 0.03, wm, loc=(0, 0, H + 0.03), parent=g)
    if tank:
        cyl(name + '_tank', 0.14, 0.46, m['steel'], loc=(-0.2, 0.18, H + 0.2), rot=(0, 90, 0), parent=g, bev=0.04)
        for sx in (-0.1, 0.1):
            rbox(name + '_tleg', (0.04, 0.2, 0.08), 0.01, m['steel'], loc=(-0.2 + sx * 1.8, 0.18, H + 0.1), parent=g)
    if flag:
        vn_flag(m, name + '_flag', loc=(W / 2 - 0.12, fy + 0.14, H + 0.07), parent=g, pole=0.72, fw=0.62)
    if heart:
        hb = group(name + '_hb', loc=(W / 2 + 0.03, fy + 0.14, 1.66), parent=g)
        rbox(name + '_arm', (0.28, 0.025, 0.025), 0.01, m['dark'], loc=(0.14, 0, 0.12), parent=hb)
        shape_slab(name + '_heart', heart_pts(0.13), 0.05, 0.02, m['red'], loc=(0.22, 0, -0.04), rot=(90, 0, 90), parent=hb, base=False)
    return g

def vn_flag(m, name='flag', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, pole=0.75, fw=0.5):
    """The Vietnam flag (red, five-pointed yellow star), 3:2, a gentle ripple, on a steel pole."""
    g = group(name, loc, rot, scale, parent)
    cyl(name + '_pole', 0.016, pole, m['steel'], parent=g, bev=0.005, seg=24)
    sphere(name + '_ball', 0.03, m['steel'], loc=(0, 0, pole + 0.02), parent=g)
    fh = fw * 2 / 3
    bm = bmesh.new()
    nx, nz = 24, 12
    vs = [[bm.verts.new((fw * i / nx, 0, -fh * j / nz)) for i in range(nx + 1)] for j in range(nz + 1)]
    for j in range(nz):
        for i in range(nx):
            bm.faces.new((vs[j][i], vs[j][i + 1], vs[j + 1][i + 1], vs[j + 1][i]))
    xc = fw / 2
    A, k = 0.028, 11.0
    for v in bm.verts:
        v.co.y = A * sin(k * (v.co.x - xc)) * (v.co.x / fw)
    fo = _mesh_obj(name + '_cloth', bm, mat_clay('flagred', RED, rough=0.5, sheen=0.5))
    so = fo.modifiers.new('sol', 'SOLIDIFY'); so.thickness = 0.006
    fo.location = (0.018, 0, pole - 0.01)
    fo.parent = g
    slope = A * k * (xc / fw)
    shape_slab(name + '_star', star_pts(fh * 0.3, fh * 0.12), 0.026, 0.0, mat_clay('staryellow', YELLOW, rough=0.4), loc=(0.018 + xc, 0, pole - 0.01 - fh / 2), rot=(90, 0, math.degrees(math.atan(slope))), parent=g, base=False)
    return g

def bubble(m, name='bubble', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, mat=None, dots=True, w=1.0, h=0.74, d=0.26, tail='left', dot_mat=None):
    """A chat bubble standing up, face toward -Y; three dots."""
    g = group(name, loc, rot, scale, parent)
    mt = mat or m['blue']
    body = group(name + '_b', rot=(90, 0, 0), parent=g)
    rrect_slab(name + '_body', w, h, d, 0.3, 0.09, mt, parent=body, base=False, bseg=8)
    sx = -1 if tail == 'left' else 1
    tp = [(sx * (w / 2 - 0.36), -h / 2 + 0.12), (sx * (w / 2 - 0.12), -h / 2 + 0.12), (sx * (w / 2 - 0.08), -h / 2 - 0.2)]
    if sx > 0: tp = list(reversed(tp))
    shape_slab(name + '_tail', tp, d * 0.8, 0.05, mt, parent=body, base=False)
    if dots:
        for i in (-1, 0, 1):
            sphere(name + '_dot%d' % i, 0.075 * w, dot_mat or m['white'], loc=(i * 0.24 * w, -d / 2 - 0.015, 0), scale=(1, 0.55, 1), parent=g)
    return g

def coin(m, name='coin', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    cyl(name + '_c', 0.17, 0.04, m['brass'], parent=g, bev=0.012)
    torus(name + '_r', 0.13, 0.008, m['brass'], loc=(0, 0, 0.04), parent=g)
    return g

def banknote(m, name='note', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, bend=0.05, mat=None):
    g = group(name, loc, rot, scale, parent)
    bm = bmesh.new()
    bmesh.ops.create_grid(bm, x_segments=20, y_segments=4, size=0.5)
    W, D = 0.9, 0.44
    for v in bm.verts:
        v.co.x *= W; v.co.y *= D
        v.co.z = bend * sin(pi * (v.co.x / W + 0.5))
    o = _mesh_obj(name + '_n', bm, mat or m['note'])
    s = o.modifiers.new('sol', 'SOLIDIFY'); s.thickness = 0.006
    o.parent = g
    rrect_slab(name + '_o', 0.2, 0.2, 0.002, 0.1, 0.0, mat_clay('notel', '#d9e9f7', 0.5), loc=(0.22, 0, bend * sin(pi * 0.74) + 0.003), parent=g)
    return g

def qr_stand(m, name='qr', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    rrect_slab(name + '_base', 0.62, 0.3, 0.07, 0.08, 0.025, m['wood'], parent=g)
    pl = group(name + '_pl', loc=(0, 0.02, 0.07), rot=(84, 0, 0), parent=g)
    rrect_slab(name + '_plate', 0.52, 0.72, 0.035, 0.06, 0.012, m['white'], loc=(0, 0.36, 0), parent=pl, base=False)
    rrect_slab(name + '_hdr', 0.52, 0.12, 0.036, 0.06, 0.012, m['blue'], loc=(0, 0.66, 0.002), parent=pl, base=False)
    plane(name + '_code', 0.4, 0.4, mat_image('qrimg', qr_image(), 0.25, 0.5, closest=True), loc=(0, 0.33, -0.0185), rot=(180, 0, 0), parent=pl)
    return g

def magnifier(m, name='mag', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    """Lens in the XZ plane facing -Y, handle out at 45° down-right IN THE LENS PLANE — the standard 3D magnifier icon (owner
    12-09: "still off … handle and circle part"; the handle group was turned +45° about Y, so the handle left the rim at the
    lower right but ran back down-left and read as a loose stick). Proportions of the common icon: a thick ring; a short neck in
    the ring's colour; a steel ferrule; a chunky rounded handle about one ring diameter long."""
    g = group(name, loc, rot, scale, parent)
    R, T = 0.36, 0.085                       # ring radius (to the tube centre) and tube radius
    torus(name + '_rim', R, T, m['bluep'], rot=(90, 0, 0), parent=g, seg=128)
    cyl(name + '_lens', R - 0.02, 0.035, mat_glass('lensglass', '#cfe1ff', 0.02, 1.35), rot=(90, 0, 0), parent=g, bev=0.012, base=False)
    gl = group(name + '_glint', loc=(0, -0.03, 0), rot=(0, -125, 0), parent=g)
    torus(name + '_glintarc', 0.22, 0.02, mat_emit('glint', '#ffffff', 1.2), rot=(90, 0, 0), parent=gl, seg=48, arc=70)
    # The handle assembly runs along its local −Z; turned −45° about Y, −Z points down-right in the lens plane.
    e = R + T * 0.6                          # starts inside the tube, so the neck grows out of the ring with no seam
    h = group(name + '_h', loc=(e * 0.7071, 0, -e * 0.7071), rot=(0, -45, 0), parent=g)
    cyl(name + '_neck', 0.07, 0.16, m['bluep'], loc=(0, 0, -0.16), parent=h, bev=0.02)
    cyl(name + '_ferrule', 0.095, 0.08, m['steel'], loc=(0, 0, -0.22), parent=h, bev=0.02)
    cyl(name + '_han', 0.1, 0.62, m['navy'], loc=(0, 0, -0.82), parent=h, bev=0.09)
    return g

def price_tag(m, name='tag', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, label='₫', mat=None, label_mat=None, string=True):
    """Face toward -Y, the hole at the left point."""
    g = group(name, loc, rot, scale, parent)
    W, Hh = 0.8, 0.46
    r = 0.07
    pts = [(-W / 2, 0)]
    for i in range(7):
        a = radians(-90 + 90 * i / 6)
        pts.append((W / 2 - r + r * cos(a), -Hh / 2 + r + r * sin(a)))
    for i in range(7):
        a = radians(0 + 90 * i / 6)
        pts.append((W / 2 - r + r * cos(a), Hh / 2 - r + r * sin(a)))
    pts.append((-W / 2 + 0.22, Hh / 2)); pts.insert(1, (-W / 2 + 0.22, -Hh / 2))
    body = group(name + '_b', rot=(90, 0, 0), parent=g)
    shape_slab(name + '_body', pts, 0.05, 0.018, mat or m['white'], parent=body, base=False)
    torus(name + '_eye', 0.045, 0.014, m['brass'], loc=(-W / 2 + 0.13, -0.03, 0), rot=(90, 0, 0), parent=g)
    if label:
        text(name + '_t', label, 0.26, label_mat or m['blue'], extrude=0.008, loc=(0.1, -0.035, -0.0), rot=(90, 0, 0), parent=g)
    # A tag resting on something has no string: standing up it read as an antenna (owner 12-09, "alignment issues").
    if string: tube(name + '_str', [(-W / 2 + 0.13, 0, 0.03), (-W / 2 - 0.05, -0.02, 0.2), (-W / 2 - 0.12, 0.0, 0.42)], 0.008, m['dark'], parent=g)
    return g

def bell(m, name='bell', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    cyl(name + '_base', 0.36, 0.08, m['wood_dark'], parent=g, bev=0.025)
    lathe(name + '_dome', [(0, 0.38), (0.12, 0.37), (0.22, 0.32), (0.29, 0.22), (0.32, 0.12), (0.33, 0.085), (0, 0.085)], m['steel'], seg=96, parent=g, subsurf=1)
    cyl(name + '_pin', 0.025, 0.1, m['steel'], loc=(0, 0, 0.37), parent=g, bev=0.008)
    sphere(name + '_knob', 0.045, m['blue'], loc=(0, 0, 0.48), parent=g)
    return g

def globe(m, name='globe', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    cyl(name + '_base', 0.2, 0.05, m['wood_dark'], parent=g, bev=0.02)
    cyl(name + '_stem', 0.03, 0.12, m['steel'], loc=(0, 0, 0.05), parent=g, bev=0.0)
    gm = mat_globe()
    sphere(name + '_ball', 0.32, gm, loc=(0, 0, 0.52), rot=(0, 23, 0), parent=g)
    torus(name + '_arc', 0.37, 0.014, m['steel'], loc=(0, 0, 0.52), rot=(90, 23, 0), parent=g, arc=200)
    return g

def mat_globe():
    key = ('globe',)
    if key in _M: return _M[key]
    mm, n, l, p = _new('globe')
    co = _coord(n)
    noise = n.new('ShaderNodeTexNoise'); noise.inputs['Scale'].default_value = 2.2; noise.inputs['Detail'].default_value = 6; noise.inputs['Roughness'].default_value = 0.55
    l.new(co, noise.inputs['Vector'])
    ramp = n.new('ShaderNodeValToRGB')
    ramp.color_ramp.interpolation = 'CONSTANT'
    ramp.color_ramp.elements[0].color = lin('#3f86e0'); ramp.color_ramp.elements[1].position = 0.56; ramp.color_ramp.elements[1].color = lin('#efe2c2')
    l.new(noise.outputs['Fac'], ramp.inputs['Fac'])
    l.new(ramp.outputs['Color'], p.inputs['Base Color'])
    _set(p, rough=0.35, coat=0.4)
    _M[key] = mm
    return mm

def books(m, name='books', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, n=3):
    g = group(name, loc, rot, scale, parent)
    z = 0
    covers = [m['blue'], m['white'], m['blued'], m['bluel']]
    for i in range(n):
        th = 0.09 + 0.02 * (i % 2)
        bk = group(name + '_%d' % i, loc=(0.02 * ((i * 7) % 3 - 1), 0.02 * ((i * 5) % 3 - 1), z), rot=(0, 0, (i * 13) % 17 - 8), parent=g)
        rbox(name + '_c%d' % i, (0.62, 0.44, th), 0.02, covers[i % 4], base=True, parent=bk)
        rbox(name + '_p%d' % i, (0.58, 0.43, th - 0.025), 0.01, m['cream'], loc=(0.025, -0.008, 0.0125), base=True, parent=bk)
        z += th
    return g

def earbuds(m, name='buds', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    gl = mat_plastic('budnavy', NAVY, 0.25, 0.6)
    rbox(name + '_case', (0.44, 0.22, 0.34), 0.1, gl, base=True, parent=g)
    rbox(name + '_seam', (0.445, 0.225, 0.006), 0.003, mat_clay('seam', '#152238'), loc=(0, 0, 0.25), parent=g)
    sphere(name + '_led', 0.012, mat_emit('led', '#6fd36f', 2.0) if False else mat_emit('ledb', '#5aa4ff', 3.0), loc=(0, -0.112, 0.16), parent=g)
    for sx in (-1, 1):
        b = group(name + '_b%d' % sx, loc=(sx * 0.42, -0.05, 0.08), rot=(0, sx * 20, sx * 30), parent=g)
        sphere(name + '_bh%d' % sx, 0.08, gl, loc=(0, 0, 0.12), parent=b)
        cyl(name + '_bs%d' % sx, 0.028, 0.18, gl, loc=(0, 0, -0.06), parent=b, bev=0.012)
    return g

def sofa(m, name='sofa', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    fab = mat_clay('fabric', BLUE, rough=0.8, sheen=0.6)
    rbox(name + '_base', (1.4, 0.62, 0.22), 0.06, fab, loc=(0, 0, 0.2), parent=g)
    for sx in (-1, 1):
        rbox(name + '_arm%d' % sx, (0.16, 0.66, 0.42), 0.07, fab, loc=(sx * 0.68, 0.0, 0.32), parent=g)
        rbox(name + '_cu%d' % sx, (0.58, 0.54, 0.12), 0.06, fab, loc=(sx * 0.29, -0.03, 0.36), parent=g)
        rbox(name + '_pil%d' % sx, (0.34, 0.12, 0.3), 0.08, m['white'], loc=(sx * 0.36, 0.17, 0.56), rot=(-12, 0, sx * 6), parent=g)
    rbox(name + '_back', (1.36, 0.18, 0.46), 0.07, fab, loc=(0, 0.25, 0.52), parent=g)
    for sx, sy in ((1, 1), (1, -1), (-1, 1), (-1, -1)):
        cone(name + '_leg', 0.03, 0.022, 0.1, m['wood_dark'], loc=(sx * 0.62, sy * 0.24, 0.0), parent=g)
    return g

def floor_lamp(m, name='lamp', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    cyl(name + '_base', 0.16, 0.04, m['dark'], parent=g, bev=0.015)
    cyl(name + '_pole', 0.015, 1.3, m['brass'], loc=(0, 0, 0.04), parent=g, bev=0.0, seg=24)
    lathe(name + '_shade', [(0.14, 1.52), (0.24, 1.26), (0.23, 1.255), (0.13, 1.515)], mat_clay('shade', '#f6f1e6', 0.6, sss=0.2), seg=96, parent=g, subsurf=0)
    sphere(name + '_bulb', 0.06, mat_emit('bulb', '#fff0d0', 6.0), loc=(0, 0, 1.33), parent=g)
    return g

def pampas(m, name='pampas', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    lathe(name + '_pot', [(0, 0), (0.12, 0), (0.15, 0.06), (0.16, 0.3), (0.12, 0.42), (0.08, 0.46), (0.09, 0.5), (0.07, 0.5), (0, 0.42)], m['white'], seg=64, parent=g)
    plume = mat_clay('plume', '#eadfc8', 0.9, sheen=1.0)
    for i, (a, l_) in enumerate(((-18, 0.95), (-6, 1.1), (8, 1.02), (20, 0.88), (2, 0.8))):
        x, y = sin(radians(a)) * l_, cos(radians(a * 2.3)) * 0.05
        tube(name + '_st%d' % i, [(0, 0, 0.45), (x * 0.5, y, 0.45 + l_ * 0.55), (x, y, 0.45 + l_)], 0.006, mat_clay('stem', '#c9b89a'), parent=g)
        sphere(name + '_pl%d' % i, 0.07, plume, loc=(x * 0.98, y, 0.45 + l_ - 0.05), rot=(0, a, 0), scale=(0.75, 0.75, 2.6), parent=g)
    return g

def van(m, name='van', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    """A small butter-yellow delivery van with an eno-blue stripe; front toward +X."""
    g = group(name, loc, rot, scale, parent)
    body = mat_plastic('vanbutter', '#f2dfa6', 0.32, 0.6)
    rbox(name + '_box', (1.25, 0.78, 0.82), 0.1, body, loc=(-0.2, 0, 0.68), parent=g)
    rbox(name + '_cab', (0.55, 0.76, 0.6), 0.12, body, loc=(0.6, 0, 0.56), parent=g)
    rbox(name + '_hood', (0.3, 0.74, 0.3), 0.1, body, loc=(0.78, 0, 0.42), parent=g)
    rbox(name + '_ws', (0.02, 0.62, 0.3), 0.03, m['smoke'], loc=(0.82, 0, 0.72), rot=(0, -22, 0), parent=g)
    for sy in (-1, 1):
        rbox(name + '_sw%d' % sy, (0.3, 0.02, 0.24), 0.03, m['smoke'], loc=(0.6, sy * 0.385, 0.72), parent=g)
        rbox(name + '_stripe%d' % sy, (1.78, 0.02, 0.1), 0.01, m['blue'], loc=(0.04, sy * 0.392, 0.46), parent=g)
    text(name + '_logo', 'eno', 0.26, m['blue'], extrude=0.008, loc=(-0.22, -0.396, 0.78), rot=(90, 0, 0), parent=g)
    for x, nm in ((0.62, 'f'), (-0.55, 'r')):
        for sy in (-1, 1):
            torus(name + '_t%s%d' % (nm, sy), 0.15, 0.07, m['rubber'], loc=(x, sy * 0.33, 0.22), rot=(90, 0, 0), parent=g)
            cyl(name + '_h%s%d' % (nm, sy), 0.09, 0.05, m['alu'], loc=(x, sy * 0.395, 0.22), rot=(90, 0, 0), parent=g, bev=0.015, base=False)
    for sy in (-1, 1):
        sphere(name + '_hl%d' % sy, 0.05, mat_emit('lampglow', '#fff6e0', 1.5), loc=(0.93, sy * 0.27, 0.48), scale=(0.4, 1, 0.8), parent=g)
    rbox(name + '_bump', (0.08, 0.8, 0.1), 0.04, m['alu'], loc=(0.92, 0, 0.27), parent=g)
    return g

def keys_ring(m, name='keys', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    """Lies flat."""
    g = group(name, loc, rot, scale, parent)
    torus(name + '_ring', 0.16, 0.016, m['steel'], parent=g)
    for i, (a, mt) in enumerate(((-30, m['brass']), (25, m['steel']))):
        k = group(name + '_k%d' % i, rot=(0, 0, a), parent=g)
        cyl(name + '_head%d' % i, 0.12, 0.03, mt, loc=(0.27, 0, 0), parent=k, bev=0.01)
        cyl(name + '_hole%d' % i, 0.03, 0.032, m['white'] if False else m['dark'], loc=(0.22, 0, -0.001), parent=k, bev=0.0)
        rbox(name + '_blade%d' % i, (0.42, 0.06, 0.025), 0.008, mt, loc=(0.58, 0, 0.0125), parent=k)
        for j in range(4):
            rbox(name + '_tooth%d%d' % (i, j), (0.04, 0.04, 0.024), 0.006, mt, loc=(0.46 + j * 0.08, -0.04 - 0.01 * (j % 2), 0.012), parent=k)
    fob = group(name + '_fob', rot=(0, 0, 150), parent=g)
    rrect_slab(name + '_fobb', 0.34, 0.2, 0.05, 0.1, 0.02, m['blue'], loc=(0.33, 0, 0), parent=fob)
    text(name + '_fobt', 'eno', 0.11, m['white'], extrude=0.004, loc=(0.35, 0, 0.055), rot=(0, 0, 180), parent=fob)
    return g

def house_model(m, name='house', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    rbox(name + '_body', (0.7, 0.6, 0.48), 0.04, m['creamy'], base=True, parent=g)
    roof = group(name + '_roof', loc=(0, 0, 0.48), parent=g)
    shape_slab(name + '_rf', [(-0.42, -0.02), (0.42, -0.02), (0.0, 0.36)], 0.7, 0.025, m['blue'], rot=(90, 0, 0), loc=(0, 0.35, 0), parent=roof, base=True)
    rbox(name + '_door', (0.16, 0.02, 0.26), 0.03, m['blued'], loc=(0.12, -0.305, 0.13), parent=g)
    rbox(name + '_win', (0.16, 0.02, 0.14), 0.02, m['warm'], loc=(-0.16, -0.305, 0.28), parent=g)
    rbox(name + '_chim', (0.1, 0.1, 0.2), 0.02, m['creamy'], loc=(0.18, 0.1, 0.72), parent=g)
    return g

def cash_register(m, name='reg', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    w = m['creamy']
    rbox(name + '_base', (1.1, 0.95, 0.36), 0.06, w, base=True, parent=g)
    kp = group(name + '_kp', loc=(0, -0.08, 0.36), rot=(16, 0, 0), parent=g)
    rbox(name + '_kpb', (1.04, 0.62, 0.16), 0.06, w, base=True, parent=kp)
    for r_ in range(3):
        for c_ in range(4):
            blue = (r_, c_) in ((0, 3), (1, 3), (2, 0))
            rbox(name + '_k%d%d' % (r_, c_), (0.15, 0.13, 0.06), 0.03, m['blue'] if blue else w, loc=(-0.3 + c_ * 0.2, -0.16 + r_ * 0.16, 0.17), parent=kp)
    rbox(name + '_disp', (0.52, 0.16, 0.28), 0.05, w, base=True, loc=(0.14, 0.28, 0.56), rot=(-8, 0, 0), parent=g)
    plane(name + '_scr', 0.42, 0.14, mat_emit('lcd', '#8fbfe8', 1.0, '#cfe3f5'), loc=(0.14, 0.19, 0.74), rot=(82, 0, 0), parent=g)
    dr = group(name + '_dr', loc=(0, -0.62, 0.04), parent=g)
    rbox(name + '_drw', (0.96, 0.5, 0.18), 0.03, w, base=True, parent=dr)
    rbox(name + '_drin', (0.88, 0.44, 0.02), 0.01, mat_clay('drin', '#e3e6ea'), loc=(0, 0, 0.16), parent=dr)
    for i in range(3):
        rbox(name + '_nb%d' % i, (0.22, 0.38, 0.06 + 0.02 * i), 0.012, m['note'], base=True, loc=(-0.3 + i * 0.25, 0, 0.17), parent=dr)
    coin(m, name + '_c1', loc=(0.36, -0.05, 0.17), parent=dr)
    coin(m, name + '_c2', loc=(0.36, -0.05, 0.21), parent=dr, rot=(0, 0, 20))
    tube(name + '_lever', [(0.56, 0.1, 0.3), (0.72, 0.1, 0.42), (0.78, 0.1, 0.62)], 0.025, m['steel'], parent=g)
    sphere(name + '_lk', 0.07, m['blue'], loc=(0.79, 0.1, 0.66), parent=g)
    return g

def push_button(m, name='btn', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    rrect_slab(name + '_base', 0.9, 0.9, 0.2, 0.24, 0.07, m['creamy'], parent=g)
    cyl(name + '_ring', 0.36, 0.08, m['alu'], loc=(0, 0, 0.18), parent=g, bev=0.03)
    lathe(name + '_cap', [(0, 0.38), (0.15, 0.375), (0.25, 0.35), (0.3, 0.3), (0.31, 0.24), (0.3, 0.2), (0, 0.2)], mat_plastic('btnblue', BLUE, 0.2, 0.9), seg=96, parent=g)
    return g

def lacquer_box(m, name='lacq', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    blk = mat_clay('lacqblack', '#17110f', 0.12, coat=1.0, spec=0.6)
    redl = mat_clay('lacqred', '#a3161a', 0.12, coat=1.0, spec=0.6)
    rrect_slab(name + '_box', 0.7, 0.5, 0.2, 0.08, 0.02, blk, parent=g)
    rrect_slab(name + '_lid', 0.72, 0.52, 0.08, 0.09, 0.025, redl, loc=(0, 0, 0.2), parent=g)
    pts = rr_pts(0.6, 0.4, 0.06, 8)
    tube(name + '_gold', [(x, y, 0.281) for x, y in pts] + [(pts[0][0], pts[0][1], 0.281)], 0.006, m['brass'], parent=g, smooth_path=False)
    return g

def ao_dai(m, name='aodai', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    """A folded áo dài: blue silk panels over white trousers, a mandarin collar."""
    g = group(name, loc, rot, scale, parent)
    silk = mat_clay('silk', BLUE, rough=0.25, sheen=1.0, coat=0.2)
    rbox(name + '_pants', (0.92, 0.62, 0.07), 0.03, m['white'], base=True, loc=(0.03, 0.02, 0), parent=g)
    rbox(name + '_p1', (0.9, 0.6, 0.08), 0.035, silk, base=True, loc=(0, 0, 0.06), parent=g)
    rbox(name + '_p2', (0.86, 0.56, 0.07), 0.035, silk, base=True, loc=(0, -0.01, 0.13), parent=g)
    torus(name + '_collar', 0.11, 0.03, silk, loc=(0, 0.16, 0.22), parent=g)
    rbox(name + '_btn', (0.03, 0.03, 0.02), 0.01, m['white'], loc=(0.12, 0.08, 0.21), parent=g)
    return g

def sandal(m, name='sandal', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    pts = []
    for i in range(48):
        a = 2 * pi * i / 48
        r = 0.5 + 0.08 * cos(a)
        pts.append((0.15 * cos(a) * (1.1 if sin(a) > 0 else 0.92), 0.5 * sin(a)))
    shape_slab(name + '_sole', pts, 0.05, 0.02, m['wood'], parent=g)
    tube(name + '_strap', [(-0.13, 0.05, 0.05), (-0.06, 0.12, 0.14), (0.06, 0.12, 0.14), (0.13, 0.05, 0.05)], 0.03, m['blue'], parent=g)
    return g

def arrow(m, name='arrow', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, mat=None, down=True):
    g = group(name, loc, rot, scale, parent)
    pts = [(-0.1, 0.3), (0.1, 0.3), (0.1, 0.0), (0.24, 0.0), (0.0, -0.28), (-0.24, 0.0), (-0.1, 0.0)]
    if not down:
        pts = [(x, -y) for (x, y) in reversed(pts)]
    shape_slab(name + '_a', pts, 0.1, 0.03, mat or m['blue'], rot=(90, 0, 0), parent=g, base=False)
    return g

def stall(m, name='stall', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    g = group(name, loc, rot, scale, parent)
    rbox(name + '_counter', (1.2, 0.6, 0.55), 0.05, m['wood'], base=True, parent=g)
    rbox(name + '_front', (1.22, 0.02, 0.3), 0.02, m['blue'], loc=(0, -0.31, 0.32), parent=g)
    # Posts start INSIDE the counter and stop inside the awning: the puffy counter's rounded top edge left a gap under them
    # (owner 12-09: alignment issues, "realistic compositions").
    for sx in (-1, 1):
        cyl(name + '_post%d' % sx, 0.045, 1.0, m['wood'], loc=(sx * 0.52, 0.16, 0.32), parent=g, bev=0.012)
    aw = group(name + '_aw', loc=(0, 0.25, 1.28), rot=(-22, 0, 0), parent=g)
    n = 7
    for i in range(n):
        sw = 1.3 / n
        mt = m['blue'] if i % 2 == 0 else m['awnl']
        rbox(name + '_sl%d' % i, (sw + 0.002, 0.7, 0.035), 0.012, mt, loc=(-0.65 + sw * (i + 0.5), -0.35, 0), parent=aw)
        cyl(name + '_sc%d' % i, sw / 2, 0.035, mt, loc=(-0.65 + sw * (i + 0.5), -0.7, -0.0175), parent=aw, bev=0.01, seg=48)
    return g

def lantern_frame(m, name='lframe', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, H=1.35, W=1.55):
    """Hội An: three red lanterns under a wooden arch (v3: the square frame read as a gallows)."""
    g = group(name, loc, rot, scale, parent)
    A = 0.32  # how far the arch rises above the post tops
    for sx in (-1, 1):
        cyl(name + '_post%d' % sx, 0.06, H, m['wood_dark'], loc=(sx * W / 2, 0, 0.06), parent=g, bev=0.025, seg=32)
        cyl(name + '_foot%d' % sx, 0.15, 0.07, m['wood_dark'], loc=(sx * W / 2, 0, 0), parent=g, bev=0.025, seg=48)
    arch = [(x, 0, H + A * (1 - (2 * x / W) ** 2)) for x in [(-W / 2) + W * i / 24 for i in range(25)]]
    tube(name + '_arch', arch, 0.055, m['wood_dark'], parent=g)
    for i, (x, drop, s) in enumerate(((-0.42, 0.18, 0.5), (0.0, 0.1, 0.6), (0.42, 0.22, 0.48))):
        top = H + A * (1 - (2 * x / W) ** 2) - 0.05
        z = top - drop - 1.18 * s
        lantern(m, name + '_l%d' % i, loc=(x, 0, z), scale=s, string=drop / s)
    return g

def phone_stand(m, name='pstand', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, screen=None, tilt=72):
    g = group(name, loc, rot, scale, parent)
    # Wood, so the stand reads against the tile; the back plate stays below the phone's top edge (it used to poke out above).
    rrect_slab(name + '_base', 0.62, 0.5, 0.05, 0.1, 0.02, m['wood'], parent=g)
    rbox(name + '_back', (0.34, 0.05, 0.42), 0.02, m['wood'], loc=(0, 0.1, 0.25), rot=(-(90 - tilt), 0, 0), parent=g)
    rbox(name + '_lip', (0.5, 0.08, 0.06), 0.02, m['wood'], loc=(0, -0.13, 0.08), parent=g)
    phone(m, name + '_ph', loc=(0, -0.08, 0.06), rot=(tilt, 0, 0), parent=g, screen=screen)
    return g

def rent_sign(m, name='sign', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, words='CHO THUÊ'):
    """A Vietnamese 'for rent' board on a post, face toward -Y."""
    g = group(name, loc, rot, scale, parent)
    cyl(name + '_post', 0.025, 0.75, m['wood_dark'], parent=g, bev=0.008, seg=24)
    rrect_slab(name + '_board', 0.8, 0.3, 0.04, 0.05, 0.015, m['blue'], loc=(0, 0, 0.72), rot=(90, 0, 0), parent=g, base=False)
    text(name + '_t', words, 0.1, m['white'], extrude=0.006, loc=(0, -0.024, 0.705), rot=(90, 0, 0), parent=g)
    return g

def rug(m, name='rug', loc=(0, 0, 0), rot=(0, 0, 0), w=1.3, d=0.9, parent=None, mat=None):
    return rrect_slab(name, w, d, 0.014, 0.12, 0.006, mat or m['bluel'], loc=loc, rot=rot, parent=parent)

def bubble_shop(m, name='bshop', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None, w=2.2, h=1.9, d=0.9, t=0.16, awning=True, tail='left'):
    """A chat-bubble-shaped shop window: a white frame, a warm-lit niche, an awning on top. Face toward -Y; centre at loc."""
    g = group(name, loc, rot, scale, parent)
    body = group(name + '_b', rot=(90, 0, 0), parent=g)
    cr = min(w, h) * 0.24
    outer = rrect_slab(name + '_outer', w, h, d, cr, 0.0, m['white'], parent=body, base=False)
    back = 0.12
    cut = rrect_slab(name + '_cut', w - 2 * t, h - 2 * t, d, cr - t * 0.6, 0.0, None, loc=(0, 0, back), parent=body, base=False)
    cut.hide_render = True
    cut.display_type = 'WIRE'
    bo = outer.modifiers.new('cut', 'BOOLEAN'); bo.operation = 'DIFFERENCE'; bo.object = cut; bo.solver = 'EXACT'
    _bevel(outer, 0.05, 6, angle=50)
    sx = -1 if tail == 'left' else 1
    tp = [(sx * (w / 2 - cr - 0.2), -h / 2 + 0.2), (sx * (w / 2 - cr + 0.1), -h / 2 + 0.2), (sx * (w / 2 - cr * 0.4), -h / 2 - 0.42)]
    if sx > 0: tp = list(reversed(tp))
    shape_slab(name + '_tail', tp, d * 0.7, 0.06, m['white'], parent=body, base=False)
    inner_w, inner_h = w - 2 * t, h - 2 * t
    # warm back wall
    wall = plane(name + '_wall', inner_w - 0.04, inner_h - 0.04, mat_emit('nichewall', '#ffe9c9', 0.28, '#f7efe2'), loc=(0, (d / 2 - back) - 0.002, 0), rot=(90, 0, 0), parent=g)
    # a soft warm light in the niche
    ld = bpy.data.lights.new(name + '_nl', 'AREA'); ld.shape = 'RECTANGLE'; ld.size = inner_w * 0.8; ld.size_y = 0.12; ld.energy = 40 * scale * scale; ld.color = (1.0, 0.85, 0.65)
    lo = bpy.data.objects.new(name + '_nl', ld); _link(lo); lo.parent = g
    lo.location = (0, 0.0, inner_h / 2 - 0.06); lo.rotation_euler = (0, 0, 0)
    if awning:
        aw = group(name + '_aw', loc=(0, -d / 2 + 0.02, h / 2 - cr * 0.35), rot=(-28, 0, 0), parent=g)
        n = 9
        aw_w = w * 0.82
        sw = aw_w / n
        for i in range(n):
            mt = m['blue'] if i % 2 == 0 else m['awnl']
            x = -aw_w / 2 + sw * (i + 0.5)
            rbox(name + '_sl%d' % i, (sw + 0.002, 0.5, 0.05), 0.016, mt, loc=(x, -0.25, 0), parent=aw)
            cyl(name + '_sc%d' % i, sw / 2, 0.05, mt, loc=(x, -0.5, -0.025), parent=aw, bev=0.012, seg=48)
    return g, (inner_w, inner_h, d - back)

def coffee_beans(m, name='beans', n=14, spread=0.8, loc=(0, 0, 0), parent=None, seed=3, size=0.06):
    g = group(name, loc, parent=parent)
    random.seed(seed)
    bean = mat_clay('bean', '#4a2c1a', rough=0.3, coat=0.4)
    for i in range(n):
        x, y, z = (random.random() - 0.5) * spread, (random.random() - 0.5) * spread * 0.6, (random.random() - 0.5) * spread * 0.5
        sphere(name + '_%d' % i, size, bean, loc=(x, y, z), rot=(random.random() * 360, random.random() * 360, 0), scale=(1.0, 0.72, 0.55), parent=g, seg=24)
    return g

def cyclorama(m, name='cyc', color='#e8ecf1', z=0.0, size=60, R=6.0):
    """A seamless backdrop: a floor curving up into a back wall (the product-photo look). A large R hides the bend: a small one
    showed in the stills as a horizon line."""
    bm = bmesh.new()
    pts = [(-size, 0.0), (8.0, 0.0)]
    for i in range(1, 25):
        a = radians(90 * i / 24)
        pts.append((8.0 + R * sin(a), R - R * cos(a)))
    pts.append((8.0 + R, 40.0))
    rows = []
    for (yy, zz) in pts:
        rows.append([bm.verts.new((x, yy, zz + z)) for x in (-size, size)])
    for a, b in zip(rows, rows[1:]):
        bm.faces.new((a[0], a[1], b[1], b[0]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    o = _mesh_obj(name, bm, mat_clay('cyc', color, rough=0.8, sheen=0.0, spec=0.2))
    for f in o.data.polygons:
        f.use_smooth = True
    return o

def ao_dai_hanger(m, name='aodai', loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0, parent=None):
    """An áo dài on a wooden hanger, front view (face toward -Y): mandarin collar, long sleeves, the two long panels, white trousers."""
    g = group(name, loc, rot, scale, parent)
    silk = mat_clay('silk', BLUE, rough=0.22, sheen=1.0, coat=0.25)
    # bodice + sleeves + the front panel down to the knee (a closed outline, x to the right, y up; z = 0 at the hem)
    # v4: sleeves hang close to the body (outstretched arms read as a paper doll) and the panel flares a little to the hem.
    body = [(0.0, 2.62), (0.11, 2.6), (0.2, 2.52), (0.44, 2.42), (0.62, 2.02), (0.7, 1.5), (0.55, 1.46), (0.47, 1.94), (0.35, 1.96),
            (0.31, 1.62), (0.29, 1.34), (0.34, 1.2), (0.4, 0.4), (0.38, 0.0)]
    pts = body + [(-x, y) for (x, y) in reversed(body)]
    # Puffy like the rest of the clay set (a thin slab read as a paper cut-out): 0.15 thick, rims rounded 0.065.
    shape_slab(name + '_dress', pts, 0.3, 0.13, silk, rot=(90, 0, 0), loc=(0, 0.0, 0.0), parent=g, base=False, bseg=10)
    # the side slit: white trousers showing below the waist
    for sx in (-1, 1):
        shape_slab(name + '_pant%d' % sx, [(sx * 0.03, 1.18), (sx * 0.32, 1.18), (sx * 0.36, -0.35), (sx * 0.06, -0.35)] if sx > 0 else [(sx * 0.06, -0.35), (sx * 0.36, -0.35), (sx * 0.32, 1.18), (sx * 0.03, 1.18)],
                   0.18, 0.07, m['creamy'], rot=(90, 0, 0), loc=(0, 0.1, 0.0), parent=g, base=False)
    torus(name + '_collar', 0.1, 0.045, silk, loc=(0, -0.12, 2.6), rot=(90, 0, 0), parent=g)
    for k in range(4):
        sphere(name + '_btn%d' % k, 0.03, m['white'], loc=(0.12 + k * 0.05, -0.155, 2.5 - k * 0.07), parent=g)
    # hanger
    tube(name + '_hgr', [(-0.62, 0.0, 2.45), (0.0, 0.0, 2.72), (0.62, 0.0, 2.45)], 0.03, m['wood'], parent=g, smooth_path=False)
    tube(name + '_hook', [(0.0, 0.0, 2.72), (0.0, 0.0, 2.9), (0.07, 0.0, 2.98), (0.12, 0.0, 2.92)], 0.012, m['steel'], parent=g)
    return g


PODIUM_TOP = 0.335

def podium(m, name='podium', r=1.2, loc=(0, 0, 0), parent=None):
    """A round display plinth in the plaza tiles' layers (an eno-blue foot, a tinted top): the carousel stills stand
    their main object on it, centred, the way a product shot does. Its top is PODIUM_TOP above loc."""
    g = group(name, loc=loc, parent=parent)
    cyl(name + '_base', r * 0.965, 0.16, m['blue'], parent=g, bev=0.04, seg=128)
    cyl(name + '_top', r, 0.2, m['tiletop'], loc=(0, 0, 0.135), parent=g, bev=0.06, seg=128)
    return g

def garment_rail(m, name='rail', W=2.0, H=3.45, loc=(0, 0, 0), rot=(0, 0, 0), parent=None):
    """A wooden clothes rail: two posts on feet and a steel bar at height H."""
    g = group(name, loc, rot, 1.0, parent)
    for sx in (-1, 1):
        cyl(name + '_post%d' % sx, 0.065, H, m['wood'], loc=(sx * W / 2, 0, 0.05), parent=g, bev=0.03, seg=48)
        rbox(name + '_foot%d' % sx, (0.16, 0.8, 0.11), 0.05, m['wood'], loc=(sx * W / 2, 0, 0.055), parent=g)
    cyl(name + '_bar', 0.05, W + 0.12, m['steel'], loc=(-(W + 0.12) / 2, 0, H), rot=(0, 90, 0), parent=g, bev=0.012, seg=32)
    return g
