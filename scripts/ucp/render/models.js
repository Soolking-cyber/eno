// ucp.eno.vn's 3D models for the path tracer (pt.html). Built from rounded primitives: every edge is bevelled, because a
// razor edge is what makes a render read as a toy. Physical materials only (the tracer's rule). eno's tokens written out.
import * as THREE from 'three/webgpu'
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js'

export const C = {
  brand: 0x0060df, brandDeep: 0x1b4b76, brandDeeper: 0x0d2a47, brandLight: 0x8fbfe8, brand100: 0xcfe3f5, brand50: 0xe8f1fb,
  ink: 0x141414, white: 0xffffff, paper: 0xf6f4ef, field: 0xf3f3f3, grey: 0xc9ced6, steel: 0x9aa3ae,
  straw: 0xe7cf95, lantern: 0xc8261b, gold: 0xe2b54a, coffee: 0x4a2f1f, cream: 0xf1e6d2, leaf: 0x4f9e5b, terracotta: 0xc8643c,
}

// ── materials ──
export const M = {
  plastic: (color, o = {}) => new THREE.MeshPhysicalMaterial({ color, roughness: 0.32, clearcoat: 0.8, clearcoatRoughness: 0.12, ...o }),
  matte: (color, o = {}) => new THREE.MeshPhysicalMaterial({ color, roughness: 0.7, ...o }),
  metal: (color, o = {}) => new THREE.MeshPhysicalMaterial({ color, metalness: 1, roughness: 0.22, ...o }),
  glass: (color = 0xffffff, o = {}) => new THREE.MeshPhysicalMaterial({ color, transmission: 1, roughness: 0.04, ior: 1.5, thickness: 0.6, ...o }),
  frosted: (color = 0xffffff, o = {}) => new THREE.MeshPhysicalMaterial({ color, transmission: 1, roughness: 0.32, ior: 1.45, thickness: 0.8, ...o }),
  glow: (color, intensity = 6) => new THREE.MeshPhysicalMaterial({ color: 0x000000, emissive: color, emissiveIntensity: intensity, roughness: 1 }),
  shadowCatcher: () => { const m = new THREE.MeshPhysicalMaterial({ color: 0xffffff, roughness: 1 }); m.matte = true; return m },
}

// ── geometry helpers ──
export const rbox = (w, h, d, r = 0.06, seg = 5) => new RoundedBoxGeometry(w, h, d, seg, Math.min(r, w / 2 - 1e-3, h / 2 - 1e-3, d / 2 - 1e-3))
export const mesh = (g, m, p = [0, 0, 0], r = [0, 0, 0], s = 1) => { const x = new THREE.Mesh(g, m); x.position.set(...p); x.rotation.set(...r); if (s !== 1) x.scale.setScalar(s); return x }
export const group = (...kids) => { const g = new THREE.Group(); kids.flat().forEach((k) => k && g.add(k)); return g }
/** A lathe from a 2D profile [[radius, y], …], smoothed. */
export const lathe = (pts, seg = 96) => new THREE.LatheGeometry(pts.map(([x, y]) => new THREE.Vector2(x, y)), seg)
/** A flat rounded-rectangle slab: a rounded shape extruded with a bevel, lying on XZ. */
export function slab(w, d, h, r = 0.2, bevel = 0.04) {
  const s = new THREE.Shape(), x = -w / 2, z = -d / 2
  s.moveTo(x + r, z); s.lineTo(x + w - r, z); s.quadraticCurveTo(x + w, z, x + w, z + r); s.lineTo(x + w, z + d - r)
  s.quadraticCurveTo(x + w, z + d, x + w - r, z + d); s.lineTo(x + r, z + d); s.quadraticCurveTo(x, z + d, x, z + d - r)
  s.lineTo(x, z + r); s.quadraticCurveTo(x, z, x + r, z)
  const g = new THREE.ExtrudeGeometry(s, { depth: Math.max(1e-3, h - 2 * bevel), bevelEnabled: true, bevelThickness: bevel, bevelSize: bevel, bevelSegments: 6, curveSegments: 32 })
  g.rotateX(Math.PI / 2); g.translate(0, h - bevel, 0)
  return g
}
export function areaLight(color, intensity, w, h, pos, target = [0, 0, 0]) {
  const l = new THREE.RectAreaLight(color, intensity, w, h); l.position.set(...pos); l.lookAt(...target); return l
}

/** Frame `root` from a 3/4 angle: the camera backs off until the bounding sphere fits, with `pad` of air. */
export function frame(root, aspect, { dir = [1, 0.8, 1.15], fov = 28, pad = 1.08, lookOffset = [0, 0, 0] } = {}) {
  // Box3.setFromObject counts invisible meshes too, so the shadow catcher's floor is skipped by hand.
  const box = new THREE.Box3(); root.updateWorldMatrix(true, true)
  root.traverse((o) => { if (o.isMesh && !o.material?.matte && !o.userData.noFrame) box.union(new THREE.Box3().setFromObject(o)) })
  const center = box.getCenter(new THREE.Vector3()), sphere = box.getBoundingSphere(new THREE.Sphere())
  const cam = new THREE.PerspectiveCamera(fov, aspect, 0.1, 200)
  const fit = Math.min(fov, 2 * Math.atan(Math.tan((fov * Math.PI) / 360) * aspect) * (180 / Math.PI))
  const dist = (sphere.radius * pad) / Math.sin((fit * Math.PI) / 360)
  const d = new THREE.Vector3(...dir).normalize()
  cam.position.copy(center).addScaledVector(d, dist)
  cam.lookAt(center.clone().add(new THREE.Vector3(...lookOffset)))
  cam.updateProjectionMatrix()
  return cam
}

/** Studio light: a big soft key from upper left-front, a cool fill, a warm rim from behind. */
export function studio(target = [0, 0.5, 0], k = 1) {
  return [
    areaLight(0xffffff, 14 * k, 6, 6, [-4, 7, 5], target),
    areaLight(0xdfeaff, 4 * k, 6, 4, [6, 3, 3], target),
    areaLight(0xffe6c8, 8 * k, 4, 3, [1, 4, -6], target),
  ]
}

// ── canvas textures (the tracer reads maps and emissive maps) ──
function canvasTex(w, h, draw) {
  const c = document.createElement('canvas'); c.width = w; c.height = h; draw(c.getContext('2d'), w, h)
  const t = new THREE.CanvasTexture(c); t.colorSpace = THREE.SRGBColorSpace; t.anisotropy = 8; return t
}
function rr(x, a, b, w, h, r) { x.beginPath(); x.moveTo(a + r, b); x.arcTo(a + w, b, a + w, b + h, r); x.arcTo(a + w, b + h, a, b + h, r); x.arcTo(a, b + h, a, b, r); x.arcTo(a, b, a + w, b, r); x.closePath() }
/** eno's listing UI, drawn: header, cards with a photo block, title and price bars. */
export function uiTexture(w = 512, h = 1024, rows = 3) {
  return canvasTex(w, h, (x) => {
    x.fillStyle = '#f5f8fc'; x.fillRect(0, 0, w, h)
    x.fillStyle = '#0060df'; x.fillRect(0, 0, w, h * 0.1)
    x.fillStyle = '#fff'; x.font = `800 ${Math.round(w * 0.085)}px Helvetica, Arial, sans-serif`; x.fillText('eno', w * 0.07, h * 0.068)
    x.fillStyle = '#ffffff'; rr(x, w * 0.06, h * 0.12, w * 0.88, h * 0.05, h * 0.025); x.fill()
    const photo = ['#e7cf95', '#8fbfe8', '#c8643c', '#4f9e5b', '#c8261b']
    for (let i = 0; i < rows; i++) {
      const y = h * 0.2 + i * (h * 0.78 / rows), ph = h * 0.78 / rows - h * 0.03
      x.fillStyle = '#ffffff'; rr(x, w * 0.06, y, w * 0.88, ph, 22); x.fill()
      x.fillStyle = photo[i % photo.length]; rr(x, w * 0.09, y + ph * 0.1, w * 0.34, ph * 0.8, 16); x.fill()
      x.fillStyle = '#141414'; rr(x, w * 0.48, y + ph * 0.18, w * 0.4, ph * 0.11, 8); x.fill()
      x.fillStyle = '#9aa3ae'; rr(x, w * 0.48, y + ph * 0.38, w * 0.3, ph * 0.09, 8); x.fill()
      x.fillStyle = '#0060df'; rr(x, w * 0.48, y + ph * 0.62, w * 0.24, ph * 0.14, 8); x.fill()
    }
  })
}
/** A screen: the UI as both colour and light, so it reads lit in any scene. */
export const screen = (tex, glow = 0.9) => new THREE.MeshPhysicalMaterial({ color: 0xffffff, map: tex, emissive: 0xffffff, emissiveMap: tex, emissiveIntensity: glow, roughness: 0.25, clearcoat: 1, clearcoatRoughness: 0.05 })

// ── the hero: Vietnamese shops → the eno layer → AI assistants ──
const FACADES = [
  { wall: 0xf0c552, awning: C.brand, h: 2.35 },     // Hội An yellow, eno blue awning
  { wall: 0x93d3b6, awning: 0x1f7a52, h: 2.0 },     // mint
  { wall: 0xf3a27f, awning: C.lantern, h: 2.6 },    // salmon
  { wall: 0xf8f5ee, awning: 0xe0a93a, h: 2.15 },    // white, yellow awning
  { wall: 0x9cc6f0, awning: C.brandDeep, h: 2.45 }, // sky
]
function shophouse({ wall, awning, h }, w = 1.0, d = 1.25) {
  const wallM = M.plastic(wall, { roughness: 0.55, clearcoat: 0.25 })
  const trim = M.plastic(0xffffff, { roughness: 0.4 })
  const dark = M.plastic(0x1d2a38, { roughness: 0.08, clearcoat: 1 })
  const win = M.plastic(0x9fc4e6, { roughness: 0.05, clearcoat: 1, metalness: 0.1 })
  const g = group(mesh(rbox(w, h, d, 0.05), wallM, [0, h / 2, 0]))
  const front = d / 2
  // shop front: a dark glass recess, lit inside, an awning, a sign
  g.add(mesh(rbox(w * 0.78, 0.62, 0.05, 0.03), dark, [0, 0.38, front + 0.005]))
  g.add(mesh(rbox(w * 0.7, 0.42, 0.02, 0.02), M.glow(0xffd9a0, 1.6), [0, 0.42, front + 0.012]))
  const aw = mesh(rbox(w * 0.96, 0.05, 0.42, 0.025), M.plastic(awning, { roughness: 0.4 }), [0, 0.84, front + 0.18], [0.38, 0, 0])
  g.add(aw)
  g.add(mesh(rbox(w * 0.72, 0.16, 0.05, 0.03), M.plastic(0xffffff, { roughness: 0.3 }), [0, 1.04, front + 0.03]))
  g.add(mesh(rbox(w * 0.44, 0.06, 0.02, 0.02), M.plastic(awning, { roughness: 0.3 }), [0, 1.04, front + 0.06]))
  // upper floors: a balcony with a rail, a tall window, a plant
  for (let y = 1.32; y + 0.6 < h; y += 0.72) {
    g.add(mesh(rbox(w * 0.5, 0.5, 0.04, 0.02), win, [0, y + 0.3, front + 0.004]))
    g.add(mesh(rbox(w * 1.02, 0.05, 0.32, 0.02), trim, [0, y, front + 0.14]))
    g.add(mesh(rbox(w * 1.02, 0.035, 0.03, 0.015), trim, [0, y + 0.26, front + 0.29]))
    for (let i = 0; i <= 5; i++) g.add(mesh(new THREE.CylinderGeometry(0.009, 0.009, 0.24, 8), trim, [-w * 0.48 + (i * w * 0.96) / 5, y + 0.13, front + 0.29]))
    g.add(group(mesh(lathe([[0, 0], [0.06, 0], [0.075, 0.1], [0, 0.1]], 32), M.matte(C.terracotta)), mesh(new THREE.SphereGeometry(0.09, 24, 16), M.matte(C.leaf, { roughness: 0.6 }), [0, 0.16, 0])).translateX(w * 0.34).translateY(y + 0.03).translateZ(front + 0.2))
  }
  g.add(mesh(rbox(w * 1.04, 0.08, d * 1.02, 0.03), trim, [0, h + 0.03, 0]))
  return g
}
function bubble(color, dots = true, star = false) { // an assistant's chat bubble: rounded, a tail, three typing dots
  const body = color === C.white ? M.plastic(C.white, { roughness: 0.18 }) : M.plastic(color, { roughness: 0.15 })
  const g = group(mesh(rbox(1.3, 0.82, 0.3, 0.26, 8), body))
  const tail = mesh(new THREE.ConeGeometry(0.16, 0.34, 32), body, [-0.38, -0.5, 0], [0, 0, -0.55]); tail.scale.set(1, 1, 0.55); g.add(tail)
  if (star) { g.add(mesh(sparkle(0.27, 0.06), M.plastic(C.white, { roughness: 0.15 }), [0, 0, 0.18])); g.add(mesh(sparkle(0.1, 0.04), M.plastic(C.white, { roughness: 0.15 }), [0.33, 0.2, 0.17])) }
  else if (dots) for (let i = -1; i <= 1; i++) g.add(mesh(new THREE.SphereGeometry(0.075, 32, 16), color === C.white ? M.plastic(C.brand, { roughness: 0.2 }) : M.plastic(C.white, { roughness: 0.2 }), [i * 0.25, 0, 0.16]))
  return g
}
/** The AI sparkle: a four-point star, extruded with a soft bevel. */
export function sparkle(size = 0.5, depth = 0.08) {
  const s = new THREE.Shape(), k = 0.2
  s.moveTo(0, size); s.quadraticCurveTo(size * k, size * k, size, 0); s.quadraticCurveTo(size * k, -size * k, 0, -size)
  s.quadraticCurveTo(-size * k, -size * k, -size, 0); s.quadraticCurveTo(-size * k, size * k, 0, size)
  const g = new THREE.ExtrudeGeometry(s, { depth, bevelEnabled: true, bevelThickness: depth * 0.45, bevelSize: size * 0.05, bevelSegments: 8, curveSegments: 48 }); g.center(); return g
}
function card(photo) { // a product card riding on the layer
  return group(
    mesh(rbox(0.78, 0.05, 0.98, 0.07, 6), M.plastic(C.white, { roughness: 0.22 }), [0, 0.025, 0]),
    mesh(rbox(0.66, 0.02, 0.5, 0.05), M.plastic(photo, { roughness: 0.35 }), [0, 0.06, -0.17]),
    mesh(rbox(0.46, 0.015, 0.07, 0.03), M.plastic(0x2a2f36, { roughness: 0.5 }), [-0.08, 0.055, 0.18]),
    mesh(rbox(0.26, 0.015, 0.07, 0.03), M.plastic(C.brand, { roughness: 0.4 }), [-0.18, 0.055, 0.32]),
  )
}
function beam(x, z, y0, y1, r = 0.034, color = 0x4aa3ff, k = 12) { // a light line with a soft halo around it
  const core = mesh(new THREE.CylinderGeometry(r, r, y1 - y0, 24, 1, true), M.glow(color, k), [x, (y0 + y1) / 2, z])
  const haloM = new THREE.MeshPhysicalMaterial({ color: 0x000000, emissive: color, emissiveIntensity: 3, transparent: true, opacity: 0.3, roughness: 1, depthWrite: false })
  const halo = mesh(new THREE.CylinderGeometry(r * 3.2, r * 3.2, y1 - y0, 24, 1, true), haloM, [x, (y0 + y1) / 2, z])
  halo.visibleToShadowRays = false; core.visibleToShadowRays = false
  return group(core, halo)
}
function tree(s = 1) {
  const leaf = M.matte(0x4e9f62, { roughness: 0.55, clearcoat: 0.2 }), leaf2 = M.matte(0x6db877, { roughness: 0.55, clearcoat: 0.2 })
  return group(mesh(new THREE.CylinderGeometry(0.045 * s, 0.06 * s, 0.7 * s, 16), M.matte(0x7a5a43), [0, 0.35 * s, 0]),
    mesh(new THREE.SphereGeometry(0.34 * s, 48, 32), leaf, [0, 0.9 * s, 0]), mesh(new THREE.SphereGeometry(0.25 * s, 48, 32), leaf2, [0.2 * s, 1.12 * s, 0.08 * s]), mesh(new THREE.SphereGeometry(0.22 * s, 48, 32), leaf, [-0.18 * s, 1.08 * s, -0.1 * s]))
}
function ringStrip(w, d, r, t = 0.05, h = 0.03) { // a glowing rounded-rectangle outline
  const outer = new THREE.Shape(), inner = new THREE.Path()
  const shape = (p, W, D, R) => { const x = -W / 2, z = -D / 2; p.moveTo(x + R, z); p.lineTo(x + W - R, z); p.quadraticCurveTo(x + W, z, x + W, z + R); p.lineTo(x + W, z + D - R); p.quadraticCurveTo(x + W, z + D, x + W - R, z + D); p.lineTo(x + R, z + D); p.quadraticCurveTo(x, z + D, x, z + D - R); p.lineTo(x, z + R); p.quadraticCurveTo(x, z, x + R, z) }
  shape(outer, w, d, r); shape(inner, w - 2 * t, d - 2 * t, Math.max(0.01, r - t)); outer.holes.push(inner)
  const g = new THREE.ExtrudeGeometry(outer, { depth: h, bevelEnabled: false, curveSegments: 32 }); g.rotateX(Math.PI / 2); g.translate(0, h, 0); return g
}

const SCENES = {
  test() {
    const root = group(
      mesh(rbox(1.6, 0.9, 1.6, 0.14), M.plastic(C.white), [0, 0.45, 0]),
      mesh(slab(3.2, 3.2, 0.16, 0.36), M.glass(C.brand50), [0, 1.3, 0]),
      mesh(new THREE.SphereGeometry(0.35, 64, 48), M.plastic(C.brand), [0.9, 1.85, 0.4]),
      mesh(new THREE.PlaneGeometry(14, 14), M.shadowCatcher(), [0, 0, 0], [-Math.PI / 2, 0, 0]),
    )
    return { root, lights: studio([0, 0.8, 0]) }
  },
  shopfront() { // one shop on its own plinth (how it works, step 1)
    const hse = shophouse(FACADES[0], 1.1, 1.3)
    const root = group(mesh(slab(2.0, 2.0, 0.22, 0.32, 0.05), M.plastic(0xffffff, { roughness: 0.45, clearcoat: 0.3 }), [0, -0.22, 0]), hse, (() => { const t = tree(0.8); t.position.set(-0.75, 0, 0.6); return t })(), (() => { const sc = OBJECTS.scooter(); sc.scale.setScalar(0.36); sc.position.set(0.45, 0, 0.8); sc.rotation.y = 0.4; return sc })())
    return { root, lights: studio([0, 1, 0], 1.2), view: { dir: [1, 0.7, 1.4], fov: 28, pad: 1.05 }, environmentIntensity: 0.45 }
  },
  slab() { // the eno layer on its own (step 2)
    const parts = [mesh(slab(2.6, 2.0, 0.12, 0.36, 0.04), M.glass(0xbcd9ff, { roughness: 0.06, thickness: 0.12 }), [0, 0, 0]), mesh(ringStrip(2.64, 2.04, 0.38, 0.06, 0.03), M.glow(0x4aa3ff, 14), [0, 0.045, 0])]
    ;[[-0.62, -0.35, 0xe7cf95], [0.55, -0.4, 0x8fbfe8], [-0.05, 0.45, 0xc8643c]].forEach(([x, z, c], i) => { const k = card(c); k.scale.setScalar(1.05); k.position.set(x, 0.17, z); k.rotation.y = (i % 2 ? -1 : 1) * 0.15; parts.push(k) })
    return { root: group(parts), lights: studio([0, 0, 0], 1.2), view: { dir: [1, 0.85, 1.3], fov: 28, pad: 1.0 }, environmentIntensity: 0.45 }
  },
  agents() { // assistants (step 3)
    const a = bubble(C.brand, true, true); a.scale.setScalar(1.15)
    const b = bubble(C.white); b.position.set(-1.0, -0.7, -0.3)
    const c = bubble(C.white); c.position.set(1.05, -0.55, -0.5); c.scale.setScalar(0.85)
    const root = group(a, b, c); root.rotation.y = -0.3
    return { root, lights: studio([0, 0, 0], 1.2), view: { dir: [0.5, 0.25, 1.4], fov: 26, pad: 1.0 }, environmentIntensity: 0.5 }
  },
  layer() {
    const parts = []
    // the street: a plinth, five shophouses, a scooter and a coffee cart in front
    parts.push(mesh(slab(6.6, 3.4, 0.34, 0.42, 0.06), M.plastic(0xffffff, { roughness: 0.45, clearcoat: 0.3 }), [0, -0.34, 0]))
    parts.push(mesh(slab(6.3, 1.0, 0.012, 0.3, 0.004), M.matte(0x3a4250, { roughness: 0.75 }), [0, 0.0, 1.0]))
    for (let i = 0; i < 7; i++) parts.push(mesh(rbox(0.42, 0.01, 0.06, 0.02), M.matte(0xffffff, { roughness: 0.6 }), [-2.7 + i * 0.9, 0.016, 1.0]))
    parts.push(mesh(rbox(6.3, 0.06, 0.34, 0.03), M.plastic(0xeceae4, { roughness: 0.6 }), [0, 0.03, 0.33]))
    const t1 = tree(0.9); t1.position.set(-2.9, 0.06, 0.33); parts.push(t1)
    const t2 = tree(1.05); t2.position.set(2.95, 0.06, 0.3); parts.push(t2)
    FACADES.forEach((f, i) => { const hse = shophouse(f); hse.position.set(-2.4 + i * 1.2, 0, -0.75); parts.push(hse) })
    const scooter = OBJECTS.scooter(); scooter.scale.setScalar(0.42); scooter.position.set(-1.3, 0, 0.95); scooter.rotation.y = 0.5; parts.push(scooter)
    const red = OBJECTS.scooter(); red.traverse((o) => { if (o.material?.color?.getHex() === C.brand) { o.material = M.plastic(C.lantern, { roughness: 0.18 }) } }); red.scale.setScalar(0.42); red.position.set(1.4, 0, 1.05); red.rotation.y = -2.6; parts.push(red)
    const lantern = OBJECTS.lantern(); lantern.scale.setScalar(0.2); lantern.position.set(0.0, 1.35, 0.2); parts.push(lantern)
    // the eno layer: frosted glass, a glowing edge, product cards riding on it
    const LY = 3.7
    parts.push(mesh(slab(7.0, 3.9, 0.12, 0.5, 0.04), M.glass(0xbcd9ff, { roughness: 0.06, thickness: 0.12, ior: 1.45 }), [0, LY, 0]))
    parts.push(mesh(ringStrip(7.06, 3.96, 0.53, 0.07, 0.03), M.glow(0x4aa3ff, 14), [0, LY + 0.045, 0]))
    const photos = [0xe7cf95, 0x8fbfe8, 0xc8643c, 0x4f9e5b, 0xc8261b, 0x1b4b76]
    ;[[-2.4, -0.7], [-1.3, 0.55], [-0.1, -0.6], [1.05, 0.6], [2.2, -0.55], [0.0, 0.95]].slice(0, 5).forEach(([x, z], i) => { const c = card(photos[i]); c.scale.setScalar(1.3); c.position.set(x, LY + 0.17, z); c.rotation.y = (i % 2 ? -1 : 1) * 0.12; parts.push(c) })
    // light rising: each shop's roof to the layer, the layer to the assistants
    FACADES.forEach((f, i) => parts.push(beam(-2.4 + i * 1.2, -0.75, f.h + 0.08, LY - 0.02)))
    // the assistants: chat bubbles above
    const AY = LY + 1.55
    const bubbles = [[-2.0, AY + 0.15, -0.2, C.white], [0.1, AY + 0.55, -0.6, C.brand], [2.1, AY + 0.1, -0.1, C.white]]
    bubbles.forEach(([x, y, z, col], i) => { const b = bubble(col, true, i === 1); if (i === 1) b.scale.setScalar(1.15); b.position.set(x, y, z); b.rotation.y = -0.35; parts.push(b); parts.push(beam(x - 0.1, z, LY + 0.18, y - 0.55, 0.016, 0x8fc5ff, 6)) })
    const root = group(parts)
    return { root, lights: studio([0, 2.2, 0], 1.25), view: { dir: [1.0, 0.62, 1.45], fov: 30, pad: 1.02 }, environmentIntensity: 0.45 }
  },
}

// A single object's resting pose on the page (radians: x, y, z) and its light.
const TILT = { phone: [-0.1, -0.5, 0.16], coffee: [0.18, 0.4, 0], lantern: [0.08, 0.3, 0.1], hat: [-0.08, 0.2, 0.14], scooter: [0.12, -0.55, 0], helmet: [0.25, -0.6, 0.05],
  bag: [0.1, 0.5, -0.05], laptop: [0.42, -0.55, 0], qr: [0.12, -0.5, 0], truck: [0.15, -0.6, 0], parcel: [0.2, 0.55, 0] }
function asScene(name, obj) {
  obj.rotation.set(...(TILT[name] || [0.2, -0.5, 0]))
  const root = group(obj)
  const c = new THREE.Box3().setFromObject(root).getCenter(new THREE.Vector3())
  return { root, lights: studio([c.x, c.y, c.z], 1.1), view: { dir: [0.35, 0.3, 1.25], fov: 24, pad: 1.06 }, environmentIntensity: 0.5 }
}

export function build(q, aspect) {
  const name = q.get('scene') || q.get('obj') || 'test'
  const made = SCENES[name] ? SCENES[name]() : OBJECTS[name] ? asScene(name, OBJECTS[name]()) : null
  if (!made) throw new Error('unknown model ' + name)
  const { root, lights = [], view = {}, environmentIntensity } = made
  const camera = frame(root, aspect, view)
  return { root, camera, lights, environmentIntensity }
}

export const OBJECTS = {
  phone() {
    const body = mesh(rbox(1, 2.05, 0.11, 0.14, 8), M.metal(0x2b2f36, { roughness: 0.3 }))
    const glass = mesh(rbox(0.94, 1.99, 0.02, 0.12, 6), screen(uiTexture(), 0.85), [0, 0, 0.055])
    const island = mesh(rbox(0.22, 0.06, 0.01, 0.03), M.plastic(0x0b0d10, { roughness: 0.1 }), [0, 0.88, 0.066])
    const cam = group(mesh(rbox(0.36, 0.36, 0.03, 0.08), M.metal(0x34383f, { roughness: 0.25 }), [-0.24, 0.74, -0.07]), mesh(new THREE.CylinderGeometry(0.07, 0.07, 0.03, 48), M.plastic(0x0b0d10, { roughness: 0.05 }), [-0.3, 0.8, -0.09], [Math.PI / 2, 0, 0]))
    return group(body, glass, island, cam)
  },
  coffee() { // cà phê phin on a glass of iced coffee
    const glassM = M.glass(0xffffff, { roughness: 0.02, thickness: 0.15 })
    const cup = mesh(lathe([[0, 0], [0.36, 0], [0.4, 0.02], [0.44, 0.9], [0.4, 0.9], [0.36, 0.06], [0, 0.06]], 96), glassM)
    const drink = mesh(lathe([[0, 0.06], [0.355, 0.06], [0.39, 0.6], [0, 0.6]], 96), M.matte(C.coffee, { roughness: 0.25, clearcoat: 1 }))
    const milk = mesh(lathe([[0, 0.06], [0.355, 0.06], [0.365, 0.22], [0, 0.22]], 96), M.matte(C.cream, { roughness: 0.3 }))
    const steel = M.metal(0xd9dde3, { roughness: 0.18 })
    const phin = group(mesh(lathe([[0.26, 0], [0.3, 0.32], [0.29, 0.32], [0.25, 0.02]], 96), steel), mesh(lathe([[0, 0], [0.5, 0], [0.5, 0.03], [0, 0.03]], 96), steel, [0, -0.02, 0]), mesh(lathe([[0, 0.32], [0.31, 0.32], [0.31, 0.36], [0.12, 0.38], [0.1, 0.44], [0, 0.44]], 96), steel))
    phin.position.y = 0.92
    return group(cup, drink, milk, phin)
  },
  lantern() { // Hội An silk lantern
    const prof = []; for (let i = 0; i <= 40; i++) { const t = i / 40; prof.push([0.14 + 0.72 * Math.sin(Math.PI * t) ** 0.75, t * 1.5 - 0.75]) }
    const silk = mesh(lathe(prof, 128), new THREE.MeshPhysicalMaterial({ color: C.lantern, roughness: 0.5, sheen: 1, sheenColor: 0xff9a7a, sheenRoughness: 0.4, emissive: 0xff4a1a, emissiveIntensity: 0.55 }))
    const gold = M.metal(C.gold, { roughness: 0.3 })
    const ribs = []; for (let i = 0; i < 14; i++) { const a = (i / 14) * Math.PI * 2; const curve = new THREE.CatmullRomCurve3(prof.map(([x, y]) => new THREE.Vector3(Math.cos(a) * (x + 0.008), y, Math.sin(a) * (x + 0.008)))); ribs.push(mesh(new THREE.TubeGeometry(curve, 64, 0.012, 8), gold)) }
    return group(silk, mesh(lathe([[0, 0.75], [0.26, 0.75], [0.22, 0.9], [0, 0.9]], 64), gold), mesh(lathe([[0, -0.9], [0.22, -0.9], [0.26, -0.75], [0, -0.75]], 64), gold), mesh(new THREE.TorusGeometry(0.1, 0.022, 16, 48), gold, [0, 1.0, 0]), mesh(lathe([[0, -0.9], [0.04, -0.9], [0.1, -1.45], [0, -1.45]], 48), M.matte(C.gold, { roughness: 0.8 })), ...ribs)
  },
  hat() { // nón lá: a cone of palm-leaf rings with a ribbon
    const prof = []; for (let i = 0; i <= 60; i++) { const t = i / 60; prof.push([1.25 * t, 1.0 * (1 - t) + 0.012 * Math.sin(t * Math.PI * 22)]) }
    const cone = mesh(lathe(prof, 160), M.matte(C.straw, { roughness: 0.75, sheen: 0.6, sheenColor: 0xfff1c9, side: THREE.DoubleSide }))
    return group(cone, mesh(new THREE.TorusGeometry(1.25, 0.025, 16, 160), M.matte(0xc9a964), [0, 0, 0], [Math.PI / 2, 0, 0]), mesh(new THREE.TorusGeometry(0.62, 0.03, 16, 128), M.plastic(C.brand, { roughness: 0.3 }), [0, 0.5, 0], [Math.PI / 2, 0, 0]))
  },
  helmet() {
    const shell = mesh(new THREE.SphereGeometry(1, 128, 64, 0, Math.PI * 2, 0, Math.PI / 2), M.plastic(C.brand, { roughness: 0.12 }))
    const rim = mesh(new THREE.TorusGeometry(1, 0.07, 24, 128), M.plastic(C.brandDeep, { roughness: 0.3 }), [0, 0, 0], [Math.PI / 2, 0, 0])
    const stripe = mesh(new THREE.SphereGeometry(1.004, 128, 64, -0.13, 0.26, 0, Math.PI / 2), M.plastic(C.white, { roughness: 0.15 }))
    const visor = mesh(new THREE.SphereGeometry(1.035, 96, 48, -Math.PI * 0.32, Math.PI * 0.64, Math.PI * 0.2, Math.PI * 0.28), M.glass(0x5b6f87, { roughness: 0.04, thickness: 0.05 }))
    return group(shell, rim, stripe, visor)
  },
  bag() { // a shopping bag with the eno blue band
    const paper = M.matte(C.white, { roughness: 0.55, sheen: 0.4 })
    return group(mesh(rbox(1.2, 1.35, 0.55, 0.05), paper, [0, 0.675, 0]), mesh(rbox(1.21, 0.26, 0.56, 0.03), M.plastic(C.brand, { roughness: 0.4 }), [0, 1.0, 0]),
      ...[-0.13, 0.13].map((z) => mesh(new THREE.TorusGeometry(0.27, 0.03, 16, 64, Math.PI), M.matte(C.brandDeep, { roughness: 0.5 }), [0, 1.35, z])))
  },
  laptop() {
    const alu = M.metal(0xc9ced6, { roughness: 0.3 })
    const lid = group(mesh(rbox(2.2, 1.45, 0.05, 0.06), alu), mesh(rbox(2.06, 1.3, 0.01, 0.03), screen(uiTexture(1024, 640, 2), 0.8), [0, 0.02, 0.03]))
    lid.position.set(0, 0.74, -0.72); lid.rotation.x = -0.22
    return group(mesh(rbox(2.2, 0.07, 1.5, 0.06), alu), lid, mesh(rbox(0.7, 0.008, 0.42, 0.02), M.metal(0xb7bdc6, { roughness: 0.4 }), [0, 0.04, 0.42]), mesh(rbox(1.9, 0.008, 0.62, 0.02), M.plastic(0x2b2f36, { roughness: 0.6 }), [0, 0.04, -0.2]))
  },
  qr() { // a QR transfer stand on a counter
    const code = canvasTex(512, 512, (x, w) => { x.fillStyle = '#fff'; x.fillRect(0, 0, w, w); x.fillStyle = '#141414'; let r = 7; for (let i = 0; i < 25; i++) for (let j = 0; j < 25; j++) { r = (r * 1103515245 + 12345) & 0x7fffffff; if (r % 3 === 0) x.fillRect(40 + i * 17.3, 40 + j * 17.3, 17.3, 17.3) }
      for (const [a, b] of [[40, 40], [40 + 18 * 17.3, 40], [40, 40 + 18 * 17.3]]) { x.fillStyle = '#141414'; x.fillRect(a, b, 121, 121); x.fillStyle = '#fff'; x.fillRect(a + 17, b + 17, 87, 87); x.fillStyle = '#0060df'; x.fillRect(a + 34, b + 34, 53, 53) } })
    return group(mesh(rbox(1.2, 1.6, 0.08, 0.08), M.plastic(C.white, { roughness: 0.25 }), [0, 0.85, 0], [-0.12, 0, 0]), mesh(new THREE.PlaneGeometry(0.95, 0.95), new THREE.MeshPhysicalMaterial({ map: code, roughness: 0.4 }), [0, 0.95, 0.05], [-0.12, 0, 0]), mesh(rbox(1.2, 0.2, 0.08, 0.04), M.plastic(C.brand, { roughness: 0.3 }), [0, 0.22, 0.02], [-0.12, 0, 0]), mesh(rbox(0.9, 0.06, 0.6, 0.03), M.plastic(C.brandDeep, { roughness: 0.3 }), [0, 0.03, -0.1]))
  },
  truck() { // a small delivery van
    const paint = M.plastic(C.white, { roughness: 0.2 }), blue = M.plastic(C.brand, { roughness: 0.2 })
    const tyre = M.matte(0x1c1e22, { roughness: 0.85 }), hub = M.metal(0xd9dde3, { roughness: 0.2 })
    const wheel = (x, z) => group(mesh(new THREE.CylinderGeometry(0.32, 0.32, 0.22, 48), tyre, [x, 0.32, z], [Math.PI / 2, 0, 0]), mesh(new THREE.CylinderGeometry(0.16, 0.16, 0.24, 32), hub, [x, 0.32, z], [Math.PI / 2, 0, 0]))
    return group(mesh(rbox(2.2, 1.4, 1.3, 0.14), paint, [-0.35, 1.0, 0]), mesh(rbox(1.0, 1.0, 1.25, 0.2), blue, [1.2, 0.8, 0]), mesh(rbox(0.45, 0.45, 1.2, 0.08), M.glass(0x2b3a4c, { roughness: 0.05, thickness: 0.05 }), [1.48, 1.05, 0]),
      mesh(rbox(2.21, 0.22, 1.31, 0.06), blue, [-0.35, 0.55, 0]), wheel(-1.0, 0.6), wheel(-1.0, -0.6), wheel(1.15, 0.6), wheel(1.15, -0.6), mesh(new THREE.SphereGeometry(0.07, 24, 16), M.glow(0xfff3cf, 3), [1.7, 0.75, 0.45]))
  },
  parcel() { // a taped box with a shipping label
    const label = canvasTex(512, 320, (x, w, h) => { x.fillStyle = '#fff'; x.fillRect(0, 0, w, h); x.fillStyle = '#0060df'; x.fillRect(0, 0, w, h * 0.22); x.fillStyle = '#fff'; x.font = '800 54px Helvetica, Arial'; x.fillText('eno', 22, 54); x.fillStyle = '#141414'; for (let i = 0; i < 4; i++) { rr(x, 24, 100 + i * 50, w * (0.8 - i * 0.12), 20, 8); x.fill() } })
    return group(mesh(rbox(1.5, 1.0, 1.15, 0.05), M.matte(0xd5a86d, { roughness: 0.9 }), [0, 0.5, 0]), mesh(rbox(0.34, 0.012, 1.17, 0.005), M.matte(0xc3965d, { roughness: 0.5, clearcoat: 0.6 }), [0, 1.002, 0]), mesh(new THREE.PlaneGeometry(0.62, 0.38), new THREE.MeshPhysicalMaterial({ map: label, roughness: 0.6 }), [0.32, 0.5, 0.578]))
  },
  scooter() {
    const paint = M.plastic(C.brand, { roughness: 0.18 })
    const chrome = M.metal(0xe6e9ee, { roughness: 0.12 })
    const tyre = M.matte(0x1c1e22, { roughness: 0.85 })
    const wheel = (x) => group(mesh(new THREE.TorusGeometry(0.31, 0.11, 32, 64), tyre, [x, 0.42, 0]), mesh(new THREE.CylinderGeometry(0.17, 0.17, 0.18, 48), chrome, [x, 0.42, 0], [Math.PI / 2, 0, 0]))
    return group(
      wheel(-0.78), wheel(0.82),
      mesh(rbox(0.95, 0.14, 0.46, 0.06), M.plastic(0x2a2f36, { roughness: 0.5 }), [0.05, 0.62, 0]),
      mesh(rbox(0.95, 0.52, 0.56, 0.22, 8), paint, [-0.58, 0.88, 0]),
      mesh(rbox(0.8, 0.13, 0.42, 0.06, 6), M.plastic(0x5b3a2a, { roughness: 0.55 }), [-0.58, 1.2, 0]),
      mesh(rbox(0.24, 1.0, 0.52, 0.11, 8), paint, [0.58, 1.02, 0], [0, 0, -0.24]),
      mesh(rbox(0.5, 0.16, 0.5, 0.07), paint, [0.84, 0.66, 0], [0, 0, 0.1]),
      mesh(new THREE.CylinderGeometry(0.035, 0.035, 0.5, 24), chrome, [0.74, 1.55, 0], [0, 0, -0.24]),
      mesh(new THREE.CylinderGeometry(0.032, 0.032, 0.86, 24), chrome, [0.8, 1.78, 0], [Math.PI / 2, 0, 0]),
      mesh(new THREE.SphereGeometry(0.11, 32, 24), M.glow(0xfff3cf, 3), [0.88, 1.7, 0]),
      mesh(rbox(0.22, 0.16, 0.3, 0.05), M.plastic(0xffffff, { roughness: 0.2 }), [-1.08, 0.92, 0]),
    )
  },
}
