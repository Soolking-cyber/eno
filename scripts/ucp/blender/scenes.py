"""Scenes for ucp.eno.vn. Usage: blender -b --factory-startup -P scenes.py -- <job> <out.png> [samples] [scale%]"""
import sys, os, json
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import importlib
import lib; importlib.reload(lib)
import objects; importlib.reload(objects)
from lib import *
from objects import *

TEX = os.environ.get('UCP_TEX', '')
DESK = os.path.join(TEX, 'eno-desktop.png')
MOBILE = os.path.join(TEX, 'eno-mobile.png')

argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
JOB, OUT = argv[0], argv[1]
SAMPLES = int(argv[2]) if len(argv) > 2 else 128
PCT = int(argv[3]) if len(argv) > 3 else 100

JOBS = {}
def job(fn):
    JOBS[fn.__name__.replace('_', '-')] = fn
    return fn

def finish(w, h, transparent=True, **kw):
    setup_render(w, h, SAMPLES, transparent, **kw)
    bpy.context.scene.render.resolution_percentage = PCT

@job
def test():
    reset(); m = M()
    world('#eef2f8', 0.5); studio(0.8, (0, 0, 0.8))
    shadow_catcher()
    tile(m)
    lantern(m, loc=(-0.45, 0.35, TILE_TOP + 0.55), string=0.2)
    hat(m, loc=(0.4, 0.45, TILE_TOP + 0.02), rot=(0, 0, 0), scale=0.45)
    phin_cup(m, loc=(0.45, -0.4, TILE_TOP), scale=0.7)
    coffee_bag(m, loc=(-0.35, -0.45, TILE_TOP), scale=0.75)
    iso_camera(4.6, (0, 0, 1.32))
    finish(640, 600)

def hero_scene(layer):
    m = M()
    world('#eef2f8', 0.45)
    studio(2.4, (0, 0, -0.6))
    persp_camera((0, -24, 0.4), (0, 0, 0.4), lens=50)
    F = collection('front')
    hat(m, 'hat', loc=(-7.7, 1.4, 0.55), rot=(14, -26, 8), scale=2.1)
    parcel(m, 'parcel', loc=(-8.2, 0.6, -4.1), rot=(14, -18, 28), scale=2.0)
    laptop(m, 'laptop', loc=(-4.05, 0.4, -3.55), rot=(16, -4, 22), scale=3.0, screen=DESK)
    coffee_bag(m, 'bag', loc=(-0.75, 1.0, -3.95), rot=(10, 16, -20), scale=2.4)
    phin_cup(m, 'phin', loc=(1.65, -0.6, -4.0), rot=(12, -10, 24), scale=2.4)
    helmet(m, 'helmet', loc=(4.6, 0.4, -2.65), rot=(30, -20, -30), scale=2.3)
    lantern(m, 'lantern', loc=(7.05, 1.2, 0.25), rot=(0, 10, 0), scale=2.2, string=4.0)
    B = collection('back')
    vase(m, 'vase', loc=(-2.95, 9.0, -1.8), rot=(8, 16, -6), scale=1.6)
    stool(m, 'stool', loc=(0.9, 9.0, -1.9), rot=(26, -24, 40), scale=2.3)
    phone(m, 'phone', loc=(10.3, 9.0, -3.3), rot=(66, 18, -30), scale=3.0, screen=MOBILE)
    if layer == 'front':
        B.hide_render = True
    elif layer == 'back':
        F.hide_render = True

@job
def hero_front():
    reset(); hero_scene('front'); finish(2400, 1050)

@job
def hero_back():
    reset(); hero_scene('back'); finish(2400, 1050)

@job
def hero_all():
    reset(); hero_scene('all'); finish(2400, 1050)

# ---------- plaza: one orthographic camera, each tile alone on the same canvas ----------
PZ_W, PZ_H, PZ_SCALE, PZ_TARGET, PZ_STEP = 640, 600, 4.6, (0, 0, 1.32), 2.35
T0 = TILE_TOP

def pz_base(on=False, with_tile=True):
    m = M()
    world('#eef2f8', 0.55)
    studio(0.8, (0, 0, 0.8), key=1.15)
    shadow_catcher()
    if with_tile:
        tile(m, on=on)
    iso_camera(PZ_SCALE, PZ_TARGET)
    finish(PZ_W, PZ_H, exposure=-0.15)
    return m

def pz_meta():
    c = to_px((0, 0, T0))
    i = to_px((PZ_STEP, 0, T0)); j = to_px((0, PZ_STEP, T0))
    lib.META = {
        'canvas': [PZ_W, PZ_H],
        'tileCenter': [round(c[0], 1), round(c[1], 1)],
        'stepI': [round(i[0] - c[0], 1), round(i[1] - c[1], 1)],
        'stepJ': [round(j[0] - c[0], 1), round(j[1] - c[1], 1)],
        'note': 'Every pz-* picture uses this canvas, untrimmed. Put tile (i, j) at tileCenter + i*stepI + j*stepJ (in px of the 640-wide canvas; scale with the rendered width). Paint back to front: larger (j - i) first. pz-shop-bubble shares pz-shop\'s position.',
    }

@job
def pz_shop():
    m = pz_base()
    shophouse(m, 'shop', loc=(0.08, 0.15, T0), H=2.0, W=1.1, D=1.1)
    parcel(m, 'p1', size=(0.36, 0.3, 0.26), loc=(0.62, -0.62, T0), rot=(0, 0, 18))
    parcel(m, 'p2', size=(0.28, 0.24, 0.2), loc=(0.6, -0.6, T0 + 0.26), rot=(0, 0, -8))
    pz_meta()

@job
def pz_shop_bubble():
    m = pz_base(with_tile=False)
    bpy.data.objects['catcher'].hide_render = True
    bubble(m, 'bub', loc=(-0.95, -0.2, T0 + 2.2), rot=(0, 0, 45), scale=0.75)

@job
def pz_tile_on():
    pz_base(on=True)

@job
def pz_cafe():
    m = pz_base()
    low_table(m, 'tbl', loc=(0.1, 0.16, T0), rot=(0, 0, 45), scale=1.15)
    phin_cup(m, 'ph', loc=(0.0, 0.08, T0 + 0.67 * 1.15), scale=0.5)
    phin_cup(m, 'ph2', loc=(0.32, 0.34, T0 + 0.67 * 1.15), scale=0.42, phin=False)
    stool(m, 's1', loc=(-0.52, -0.4, T0), rot=(0, 0, 12), scale=1.25)
    stool(m, 's2', loc=(0.62, -0.5, T0), rot=(0, 0, -10), scale=1.25)
    stool(m, 's3', loc=(-0.6, 0.58, T0), rot=(0, 0, 30), scale=1.25)
    coffee_bag(m, 'bag', loc=(0.66, 0.6, T0), rot=(0, 0, 40), scale=0.6)

@job
def pz_moto():
    m = pz_base()
    scooter(m, 'sc', loc=(0.0, 0.05, T0), rot=(0, 0, 28), scale=0.95)
    helmet(m, 'hm', loc=(0.6, -0.62, T0 + 0.02), rot=(0, 0, 60), scale=0.42)

@job
def pz_phone():
    m = pz_base()
    phone_stand(m, 'st', loc=(-0.12, 0.12, T0), rot=(0, 0, 40), scale=1.75, screen=MOBILE)
    earbuds(m, 'eb', loc=(0.6, -0.52, T0), rot=(0, 0, 30), scale=1.1)

@job
def pz_lantern():
    m = pz_base()
    lantern_frame(m, 'lf', loc=(0.0, 0.0, T0), rot=(0, 0, 45), scale=1.2)

@job
def pz_teach():
    m = pz_base()
    laptop(m, 'lt', loc=(-0.1, 0.15, T0), rot=(0, 0, 38), scale=0.8, screen=DESK)
    books(m, 'bk', loc=(0.6, -0.45, T0), rot=(0, 0, 50), scale=0.75)
    globe(m, 'gl', loc=(-0.6, -0.55, T0), rot=(0, 0, 30), scale=1.0)

@job
def pz_home():
    m = pz_base()
    rug(m, 'rug', loc=(0.0, -0.02, T0), rot=(0, 0, 45), w=1.5, d=1.1)
    sofa(m, 'sofa', loc=(-0.18, 0.18, T0 + 0.014), rot=(0, 0, 45), scale=1.0)
    floor_lamp(m, 'lamp', loc=(0.55, 0.66, T0), scale=0.85)
    pampas(m, 'pm', loc=(-0.7, 0.62, T0), scale=0.8)

@job
def pz_van():
    m = pz_base()
    van(m, 'van', loc=(-0.02, 0.1, T0), rot=(0, 0, -30), scale=1.05)
    parcel(m, 'p1', size=(0.34, 0.3, 0.26), loc=(-0.66, -0.55, T0), rot=(0, 0, 14))
    parcel(m, 'p2', size=(0.26, 0.22, 0.2), loc=(-0.66, -0.55, T0 + 0.26), rot=(0, 0, -6))

@job
def pz_rent():
    m = pz_base()
    house_model(m, 'hs', loc=(-0.12, 0.25, T0), rot=(0, 0, 35), scale=1.6)
    keys_ring(m, 'ky', loc=(0.3, -0.55, T0 + 0.004), rot=(0, 0, 40), scale=1.25)
    rent_sign(m, 'sg', loc=(-0.55, -0.62, T0), rot=(0, 0, 45), scale=1.1)

# ---------- pricing / api: one object group on a tile, trimmed ----------
def tile_scene(w=900, h=860, scale=4.6, target=(0, 0, 1.25), on=False):
    m = M()
    world('#eef2f8', 0.5)
    studio(0.8, (0, 0, 0.8))
    shadow_catcher()
    tile(m, on=on)
    iso_camera(scale, target)
    finish(w, h)
    return m

@job
def price_pay():
    m = tile_scene()
    cash_register(m, 'reg', loc=(0.1, 0.3, T0), rot=(0, 0, 0), scale=1.0)
    qr_stand(m, 'qr', loc=(-0.62, -0.38, T0), rot=(0, 0, 40), scale=0.95)
    banknote(m, 'n1', loc=(0.55, -0.62, T0 + 0.02), rot=(0, 0, 20), scale=0.62, bend=0.02)
    banknote(m, 'n2', loc=(0.5, -0.58, T0 + 0.05), rot=(0, 0, 38), scale=0.62, bend=0.03)
    coin(m, 'c1', loc=(0.02, -0.78, T0), scale=0.9)

@job
def price_steps():
    m = tile_scene()
    push_button(m, 'btn', loc=(0.1, 0.05, T0), scale=1.15)
    bubble(m, 'bub', loc=(-0.55, 0.5, T0 + 0.95), rot=(0, 0, 45), scale=0.72)
    parcel(m, 'pc', size=(0.5, 0.42, 0.38), loc=(0.6, -0.58, T0), rot=(0, 0, 30))

@job
def price_yours():
    m = tile_scene(target=(0, 0, 1.45))
    shophouse(m, 'shop', loc=(0.0, 0.1, T0), H=2.0, W=1.0, D=1.1, heart=True)
    parcel(m, 'pc', size=(0.34, 0.3, 0.26), loc=(-0.6, -0.62, T0), rot=(0, 0, 14))

@job
def api_search():
    m = tile_scene(target=(0, 0, 1.35))
    lantern(m, 'ln', loc=(-0.5, 0.45, T0 + 0.24), scale=0.62, string=0)
    cyl('lnstand', 0.11, 0.2, m['wood_dark'], loc=(-0.5, 0.45, T0), bev=0.03)
    phin_cup(m, 'ph', loc=(0.55, 0.3, T0), scale=0.7)
    coffee_bag(m, 'bag', loc=(-0.05, -0.55, T0), rot=(0, 0, 40), scale=0.75)
    magnifier(m, 'mg', loc=(0.25, -0.35, T0 + 1.45), rot=(-14, 0, 45), scale=1.35)

@job
def api_listing():
    m = tile_scene(target=(0, 0, 1.35))
    phone_stand(m, 'st', loc=(-0.25, 0.3, T0), rot=(0, 0, 45), scale=1.9, screen=MOBILE)
    price_tag(m, 'tg', loc=(0.45, -0.45, T0 + 0.95), rot=(0, -14, 45), scale=1.25, mat=m['blue'], label_mat=m['white'])

@job
def api_contact():
    m = tile_scene(target=(0, 0, 1.4))
    bubble(m, 'b1', loc=(-0.3, 0.35, T0 + 1.45), rot=(0, 0, 45), scale=0.95)
    bubble(m, 'b2', loc=(0.4, -0.4, T0 + 0.7), rot=(0, 0, 45), scale=0.8, mat=m['awnl'], dot_mat=m['blue'], tail='right')

@job
def api_offer():
    m = tile_scene(target=(0, 0, 1.35))
    price_tag(m, 'tg', loc=(-0.35, 0.3, T0 + 1.15), rot=(0, -12, 45), scale=1.2, mat=m['blue'], label_mat=m['white'])
    arrow(m, 'ar', loc=(0.55, -0.05, T0 + 1.0), rot=(0, 0, 45), scale=1.2)
    for i in range(5):
        coin(m, 'c%d' % i, loc=(0.45, -0.55, T0 + i * 0.05), rot=(0, 0, i * 17), scale=1.3)
    coin(m, 'c9', loc=(-0.5, -0.5, T0), scale=1.3)
    coin(m, 'c8', loc=(-0.15, -0.75, T0), rot=(0, 0, 40), scale=1.3)

@job
def api_sell():
    m = tile_scene(target=(0, 0, 1.45))
    stall(m, 'st', loc=(0.0, 0.2, T0), rot=(0, 0, 45), scale=1.1)
    parcel(m, 'pc', size=(0.46, 0.38, 0.38), loc=(-0.05, -0.15, T0 + 1.95), rot=(10, -8, 30))
    arrow(m, 'ar', loc=(0.62, -0.5, T0 + 1.05), rot=(0, 0, 45), scale=0.95, down=False)

@job
def api_webhook():
    m = tile_scene(target=(0, 0, 1.3))
    bell(m, 'bl', loc=(-0.3, 0.3, T0), scale=1.55)
    parcel(m, 'pc', size=(0.62, 0.52, 0.44), loc=(0.5, -0.5, T0), rot=(0, 0, 30))

# ---------- mission: bubble-shaped shop windows ----------
def mission_scene(w, h, cam_loc, target, lens=50):
    m = M()
    world('#eef2f8', 0.5)
    studio(1.4, target)
    persp_camera(cam_loc, target, lens=lens)
    finish(w, h)
    return m

@job
def mission_shop():
    m = mission_scene(1500, 1500, (-2.17, -7.92, 1.67), (0, 0, 0.1), lens=72)
    g, (iw, ih, idp) = bubble_shop(m, 'bs', loc=(0, 0, 0), w=2.4, h=2.1, d=1.0)
    yb = 0.5 - 0.12 - idp / 2
    for z in (-0.38, 0.32):
        rbox('shelf%.2f' % z, (iw - 0.06, idp * 0.8, 0.05), 0.015, m['wood'], loc=(0, yb + 0.06, z))
    s1, s2 = -0.38 + 0.025, 0.32 + 0.025
    hat(m, 'hat', loc=(-0.6, yb + 0.02, s1 + 0.005), rot=(0, 0, 0), scale=0.36, strap=False)
    coffee_bag(m, 'bag', loc=(-0.02, yb + 0.06, s1), rot=(0, 0, 12), scale=0.55)
    vase(m, 'vs', loc=(0.62, yb + 0.06, s1), scale=0.36)
    lantern(m, 'ln', loc=(-0.6, yb + 0.06, s2 + 0.15), scale=0.36, string=0.89 - (s2 + 0.15 + 1.18 * 0.36))
    parcel(m, 'pk', size=(0.34, 0.28, 0.24), loc=(0.02, yb + 0.08, s2), rot=(0, 0, 8))
    phin_cup(m, 'pc', loc=(0.6, yb + 0.06, s2), scale=0.4)

def small_bubble(make):
    m = mission_scene(800, 820, (-1.27, -5.15, 0.95), (0, 0, -0.12), lens=84)
    g, (iw, ih, idp) = bubble_shop(m, 'bs', loc=(0, 0, 0), w=1.3, h=1.15, d=0.62, t=0.12, awning=False)
    yb = 0.31 - 0.12 - idp / 2
    rbox('shelf', (iw - 0.04, idp * 0.85, 0.04), 0.012, m['wood'], loc=(0, yb + 0.04, -0.25))
    make(m, yb + 0.04, -0.25 + 0.02)

@job
def mission_b1():
    small_bubble(lambda m, y, z: scooter(m, 'sc', loc=(0.02, y, z), rot=(0, 0, -24), scale=0.42))

@job
def mission_b2():
    small_bubble(lambda m, y, z: phin_cup(m, 'pc', loc=(0, y, z), rot=(0, 0, 10), scale=0.6))

@job
def mission_b3():
    def mk(m, y, z):
        lantern(m, 'ln', loc=(0, y, -0.04), scale=0.42, string=0.455 - (-0.04 + 1.18 * 0.42))
    small_bubble(mk)

# ---------- "what people ask for": opaque product photos on a pale seamless backdrop ----------
def buy_scene(target=(0, 0, 1.6)):
    m = M()
    world('#f1f4f8', 0.9)
    cyclorama(m, z=0.0, color='#eef1f5')
    studio(1.8, target)
    persp_camera((0, -11, 2.2), target, lens=50)
    finish(2000, 1000, transparent=False, exposure=0.05)
    return m

@job
def buy_coffee():
    m = buy_scene()
    coffee_bag(m, 'bag', loc=(-1.7, 0.6, 0.5), rot=(6, 10, -14), scale=2.0)
    phin_cup(m, 'pc', loc=(1.0, 0.0, 0.55), rot=(8, -6, 16), scale=1.7)
    coffee_beans(m, 'beans', n=24, spread=2.8, loc=(-0.2, -0.9, 1.9), size=0.08)
    coffee_bag(m, 'bag2', loc=(3.0, 1.8, 0.75), rot=(-6, -12, 22), scale=1.45, label='ARABICA')

@job
def buy_crafts():
    m = buy_scene()
    vase(m, 'vs', loc=(-1.3, 0.6, 0.4), rot=(6, 8, 0), scale=1.45)
    lantern(m, 'ln', loc=(1.15, 0.0, 1.25), rot=(4, 10, 0), scale=1.35, string=0)
    lacquer_box(m, 'lq', loc=(3.0, 0.4, 0.7), rot=(16, -10, 24), scale=1.6)
    hat(m, 'hat', loc=(-3.4, 1.4, 1.7), rot=(14, -26, 8), scale=1.15)

@job
def buy_moto():
    m = buy_scene()
    scooter(m, 'sc', loc=(-0.7, 0.6, 0.45), rot=(4, -6, -28), scale=1.7)
    helmet(m, 'hm', loc=(2.6, -0.4, 1.35), rot=(22, -18, -30), scale=1.3)

@job
def buy_phones():
    m = buy_scene()
    phone(m, 'p1', loc=(-0.8, 0.4, 1.25), rot=(72, 12, -18), scale=2.3, screen=MOBILE)
    phone(m, 'p2', loc=(1.3, 1.0, 1.05), rot=(78, -16, 20), scale=2.2)
    earbuds(m, 'eb', loc=(3.0, -0.5, 0.8), rot=(14, 10, -24), scale=1.5)
    laptop(m, 'lt', loc=(-3.4, 1.8, 0.55), rot=(10, 0, 26), scale=1.4, screen=DESK)

@job
def buy_home():
    m = buy_scene()
    house_model(m, 'hs', loc=(-1.2, 0.6, 0.55), rot=(8, 6, -16), scale=2.2)
    keys_ring(m, 'ky', loc=(0.9, -0.7, 1.75), rot=(58, 8, 18), scale=1.8)
    floor_lamp(m, 'lp', loc=(3.4, 1.8, 0.0), scale=1.6)
    pampas(m, 'pm', loc=(-3.5, 1.4, 0.0), scale=1.5)

@job
def buy_fashion():
    m = buy_scene()
    ao_dai_hanger(m, 'ad', loc=(-0.7, 0.6, 0.25), rot=(4, 6, -10), scale=1.05)
    hat(m, 'hat', loc=(1.15, 0.8, 1.65), rot=(14, 22, -8), scale=1.15)
    sandal(m, 's1', loc=(2.45, -0.6, 0.5), rot=(30, 10, -30), scale=1.3)
    sandal(m, 's2', loc=(2.95, -0.2, 0.75), rot=(36, -6, -14), scale=1.3)

@job
def hero_phone():
    reset()
    m = M()
    world('#eef2f8', 0.45)
    studio(1.6, (0, 0, -2.0))
    persp_camera((0, -15, 0.0), (0, 0, 0.0), lens=50)
    hat(m, 'hat', loc=(-3.7, 1.2, -0.6), rot=(14, -26, 8), scale=1.55)
    lantern(m, 'lantern', loc=(3.9, 1.2, -1.3), rot=(0, 10, 0), scale=1.55, string=4.0)
    parcel(m, 'parcel', loc=(-4.4, 1.4, -2.6), rot=(16, 22, -32), scale=1.5)
    laptop(m, 'laptop', loc=(-0.9, 0.6, -5.05), rot=(16, -4, 18), scale=2.3, screen=DESK)
    coffee_bag(m, 'bag', loc=(-4.1, 1.0, -5.0), rot=(10, 16, -20), scale=1.9)
    phin_cup(m, 'phin', loc=(2.7, -0.4, -5.3), rot=(12, -10, 24), scale=1.9)
    helmet(m, 'helmet', loc=(3.9, 0.4, -2.9), rot=(30, -20, -30), scale=1.7)
    finish(1200, 1100)

if __name__ == '__main__':
    reset()
    JOBS[JOB]()
    meta = {}
    if bpy.context.scene.get('meta'):
        meta = dict(bpy.context.scene['meta'])
    render(OUT)
    side = os.path.splitext(OUT)[0] + '.json'
    extra = getattr(lib, 'META', None)
    if extra:
        json.dump(extra, open(side, 'w'))
