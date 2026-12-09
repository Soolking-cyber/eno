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
    # ⛔ src/components/ucp/hero-scene.tsx CROPS each object out of these two layers by hand-measured boxes (quarter-size px) so each
    # can float on its own (Codex pass 12-09): after ANY change here, re-measure its OBJECTS crops against the new renders.
    # v5 "zen" composition (owner 12-09: "the background composition is not good enough make it super zen", siml for ideas).
    # siml floats ~10 small objects on one calm smile-shaped arc under the copy, each whole, none touching, a muted palette.
    # Measured copy box (1280–1920 wide, art bottom-anchored at 24:10.5): the copy holds |x| < 4.6 down to z ≈ −0.3 (form
    # |x| < 4.5, subtitle up to |x| < 5.2 at z 2.4–3.7). So: the centre trio sits low (z ≈ −2.5), the arc rises at the sides
    # and only the far-side pieces (|x| > 6) come up beside the subtitle. ~1 object-width of air between neighbours.
    # Back layer (y = 9) appears ×0.727 smaller and nearer the centre: its positions are written as apparent ones.
    def back(x, z, s):                       # apparent (x, z, scale) at y = 0 → the real ones at y = 9
        k = 24 / 33
        return (x / k, 9.0, 0.4 + (z - 0.4) / k), s / k
    # Three groups of three — left column, low centre trio, right column — so nothing crowds and the eye rests on the copy.
    # With the hero's bottom pad at 14vw (one 1440×900 screen) the copy reaches z ≈ −1.0 (counts, |x| < 2.6) and −0.55 (form,
    # |x| < 4.0): the trio's tops stay under −1.6, the inner pieces of the columns under −0.9.
    hat(m, 'hat', loc=(-6.8, 0.6, 1.55), rot=(24, -16, 14), scale=1.12)
    laptop(m, 'laptop', loc=(-5.35, 0.6, -2.15), rot=(16, -4, 22), scale=1.42, screen=DESK, body='alu')
    coffee_bag(m, 'bag', loc=(-2.3, 0.8, -2.45), rot=(10, 16, -14), scale=1.22)
    phin_cup(m, 'phin', loc=(0.1, -0.2, -2.5), rot=(12, -10, 20), scale=1.26)
    stool(m, 'stool', loc=(2.5, 0.4, -2.3), rot=(22, -20, 34), scale=1.26)
    helmet(m, 'helmet', loc=(5.3, 0.4, -1.95), rot=(26, -20, -30), scale=1.18)
    lantern(m, 'lantern', loc=(6.9, 1.0, 1.5), rot=(0, 10, 0), scale=1.12)
    B = collection('back')
    (bl, bs) = back(-7.4, -0.45, 0.98)
    parcel(m, 'parcel', loc=bl, rot=(14, -18, 28), scale=bs)
    (pl, ps) = back(7.5, -0.5, 1.62)
    phone(m, 'phone', loc=pl, rot=(66, 18, -30), scale=ps, screen=MOBILE)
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
# PZ_STEP 3.05 (was 2.35): owner 12-09 "too close to each other … crowded, make a bit of space" — about half a tile between tiles.
PZ_W, PZ_H, PZ_SCALE, PZ_TARGET, PZ_STEP = 640, 600, 4.6, (0, 0, 1.32), 3.05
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
    scooter(m, 'sc', loc=(-0.02, 0.08, T0), rot=(0, 0, 30), scale=1.02)
    helmet(m, 'hm', loc=(0.62, -0.6, T0 + 0.02), rot=(0, 0, 60), scale=0.5)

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
    van(m, 'van', loc=(0.04, 0.12, T0), rot=(0, 0, -30), scale=1.15)
    parcel(m, 'p1', size=(0.34, 0.3, 0.26), loc=(-0.66, -0.55, T0), rot=(0, 0, 14))
    parcel(m, 'p2', size=(0.26, 0.22, 0.2), loc=(-0.66, -0.55, T0 + 0.26), rot=(0, 0, -6))

@job
def pz_rent():
    m = pz_base()
    house_model(m, 'hs', loc=(-0.12, 0.25, T0), rot=(0, 0, 35), scale=1.6)
    keys_ring(m, 'ky', loc=(0.3, -0.55, T0 + 0.004), rot=(0, 0, 40), scale=1.25)
    rent_sign(m, 'sg', loc=(-0.55, -0.62, T0), rot=(0, 0, 45), scale=1.1)

# ---------- pricing / api: one object group on a tile, trimmed ----------
# ⛔ ONE FRAME FOR EVERY TILE PICTURE (owner 12-09: "alignment issues … symmetrical"): pricing and API tiles are NOT trimmed and
# all share this canvas, camera and target, so the tile is the same size in the same place in each and the text under a row of
# them lines up. Keep everything on a tile within the frame rather than moving the camera for one scene.
TILE_TARGET = (0, 0, 1.3)

def tile_scene(w=900, h=860, scale=4.6, target=TILE_TARGET, on=False):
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
    m = tile_scene()
    shophouse(m, 'shop', loc=(0.0, 0.1, T0), H=2.0, W=1.0, D=1.1, heart=True)
    parcel(m, 'pc', size=(0.34, 0.3, 0.26), loc=(-0.6, -0.62, T0), rot=(0, 0, 14))

@job
def api_search():
    m = tile_scene()
    # The search the caption names (a scooter in Da Nang, 3.5 million a month): the scooter, found under the magnifier.
    scooter(m, 'sc', loc=(-0.1, 0.25, T0), rot=(0, 0, 30), scale=0.66)
    magnifier(m, 'mg', loc=(0.15, -0.45, T0 + 1.35), rot=(-18, 0, 45), scale=1.15)

# Every API picture is grounded (owner 12-09: "alignment issues … realistic compositions"): things rest on the tile or on each
# other, parts connect, and the group sits centred on the tile. Two things hover on purpose, as siml's icons do: the search
# magnifier and the arriving chat bubble.
@job
def api_listing():
    m = tile_scene()
    phone_stand(m, 'st', loc=(-0.12, 0.22, T0), rot=(0, 0, 45), scale=1.9, screen=MOBILE)
    # The price tag stands propped in front of the stand, on the tile (no string: standing up it read as an antenna).
    price_tag(m, 'tg', loc=(0.5, -0.32, T0 + 0.24), rot=(-22, 0, 45), scale=1.05, mat=m['blue'], label_mat=m['white'], string=False)

@job
def api_contact():
    m = tile_scene()
    # Message the seller: the seller's shop, and the buyer's message arriving at its door.
    shophouse(m, 'sh', loc=(-0.25, 0.3, T0), rot=(0, 0, 0), scale=0.62, flag=False, tank=False)
    bubble(m, 'b1', loc=(0.62, 0.22, T0 + 1.3), rot=(0, 0, 45), scale=0.78, tail='left')

@job
def api_offer():
    m = tile_scene()
    # A price offer: two coin stacks, the price tag standing propped in front of them.
    for i in range(10):
        coin(m, 'a%d' % i, loc=(-0.32, 0.3, T0 + i * 0.065), rot=(0, 0, i * 17), scale=1.7)
    for i in range(6):
        coin(m, 'b%d' % i, loc=(0.3, 0.52, T0 + i * 0.065), rot=(0, 0, i * 23), scale=1.7)
    price_tag(m, 'tg', loc=(0.15, -0.38, T0 + 0.27), rot=(-22, 0, 45), scale=1.2, mat=m['blue'], label_mat=m['white'], string=False)

@job
def api_sell():
    m = tile_scene()
    # List a product: the stall, with the goods ON its counter (nothing floats).
    stall(m, 'st', loc=(0.0, 0.15, T0), rot=(0, 0, 45), scale=1.1)
    parcel(m, 'pc', size=(0.34, 0.3, 0.26), loc=(-0.12, 0.2, T0 + 0.6), rot=(0, 0, 38))
    coffee_bag(m, 'bag', loc=(0.2, 0.42, T0 + 0.6), rot=(0, 0, 30), scale=0.42)
    parcel(m, 'p2', size=(0.4, 0.34, 0.3), loc=(0.62, -0.55, T0), rot=(0, 0, 22))

@job
def api_webhook():
    m = tile_scene()
    # A notification: the reception bell, and the parcel the event is about, apart on the tile.
    bell(m, 'bl', loc=(-0.38, -0.22, T0), scale=1.4)
    parcel(m, 'pc', size=(0.5, 0.42, 0.36), loc=(0.42, 0.42, T0), rot=(0, 0, 26))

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
def buy_scene(target=(0, 0, 1.1)):
    """A product still (owner 12-09: "professionally center … like a 100k agency"): the main object CENTRED on a podium, the
    supporting objects grounded on the floor either side, all inside the middle of the frame (x within ±2.7 at lens 68, where
    the frame edge is ±3.4). Transparent, with soft contact shadows: the carousel card's own tint is the backdrop, so there is
    no floor-to-wall line and the stills match the page."""
    m = M()
    world('#eef3fa', 0.75)
    shadow_catcher()
    studio(1.6, target)
    persp_camera((0, -12.5, 3.2), target, lens=68)
    finish(2000, 1000, exposure=-0.2, look='AgX - Punchy')
    return m

@job
def buy_coffee():
    m = buy_scene()
    podium(m, 'pd', r=1.1, loc=(0, 0.2, 0))
    phin_cup(m, 'pc', loc=(0, 0.2, PODIUM_TOP), rot=(0, 0, 18), scale=1.55)
    coffee_bag(m, 'bag', loc=(-2.25, 0.55, 0), rot=(0, 0, 24), scale=1.5)
    coffee_bag(m, 'bag2', loc=(2.25, 0.6, 0), rot=(0, 0, -24), scale=1.3, label='ARABICA')

@job
def buy_crafts():
    m = buy_scene()
    podium(m, 'pd', r=1.0, loc=(0, 0.2, 0))
    vase(m, 'vs', loc=(0, 0.2, PODIUM_TOP), rot=(0, 0, 10), scale=1.2)
    cyl('lnstand', 0.17, 0.36, m['wood_dark'], loc=(2.2, 0.55, 0), bev=0.04)
    lantern(m, 'ln', loc=(2.2, 0.55, 0.36), rot=(0, 0, 10), scale=1.05, string=0)
    lacquer_box(m, 'lq', loc=(-2.1, 0.25, 0), rot=(0, 0, 22), scale=1.55)

@job
def buy_moto():
    m = buy_scene()
    podium(m, 'pd', r=1.95, loc=(-0.35, 0.5, 0))
    scooter(m, 'sc', loc=(-0.35, 0.5, PODIUM_TOP), rot=(0, 0, -30), scale=1.35)
    helmet(m, 'hm', loc=(2.2, -1.0, 0), rot=(0, 0, -36), scale=0.9)

@job
def buy_phones():
    m = buy_scene()
    podium(m, 'pd', r=1.05, loc=(0, 0.2, 0))
    phone_stand(m, 'st', loc=(0, 0.25, PODIUM_TOP), rot=(0, 0, 0), scale=2.5, screen=MOBILE)
    laptop(m, 'lt', loc=(-2.25, 0.8, 0), rot=(0, 0, 24), scale=1.0, screen=DESK)
    earbuds(m, 'eb', loc=(2.2, -0.1, 0), rot=(0, 0, -22), scale=1.2)

@job
def buy_home():
    m = buy_scene()
    podium(m, 'pd', r=1.1, loc=(0, 0.2, 0))
    house_model(m, 'hs', loc=(0, 0.2, PODIUM_TOP), rot=(0, 0, -18), scale=1.95)
    keys_ring(m, 'ky', loc=(1.45, -1.15, 0.03), rot=(0, 0, 28), scale=1.5)
    floor_lamp(m, 'lp', loc=(2.45, 1.2, 0), scale=1.45)
    pampas(m, 'pm', loc=(-2.35, 0.8, 0), scale=1.5)

@job
def buy_fashion():
    m = buy_scene()
    RH, S = 2.45, 0.72
    # Turned a little so the puffy dress shows its depth and shading (square-on it read as a flat cut-out).
    garment_rail(m, 'rail', W=1.9, H=RH, loc=(0, 0.6, 0), rot=(0, 0, -16))
    ao_dai_hanger(m, 'ad', loc=(0, 0.6, RH - 2.92 * S), rot=(0, 0, -24), scale=S)
    # The nón lá stands cone-up on its own small podium (lying on its side it read as a blur of straw).
    podium(m, 'hp', r=1.0, loc=(-2.25, 0.35, 0))
    hat(m, 'hat', loc=(-2.25, 0.35, PODIUM_TOP), rot=(0, 0, 0), scale=0.86)
    sandal(m, 's1', loc=(1.6, -0.95, 0), rot=(0, 0, -22), scale=1.2)
    sandal(m, 's2', loc=(2.15, -0.7, 0), rot=(0, 0, -8), scale=1.2)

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
