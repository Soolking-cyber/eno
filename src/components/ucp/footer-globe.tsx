'use client'

import { useRef } from 'react'
import { useSceneCanvas } from './use-scene-canvas'

type Coords = [longitude: number, latitude: number]
type Vector = [number, number, number]
const RAD = Math.PI / 180

// Coarse coastlines only distinguish land from water in a decorative halftone.
const LAND: Coords[][] = [
  [[-17,37],[11,37],[34,30],[43,12],[51,11],[40,-7],[33,-26],[19,-35],[12,-17],[9,4],[-6,5],[-17,15]],
  [[-10,36],[-9,44],[3,49],[7,55],[5,59],[22,71],[36,68],[58,70],[89,77],[129,73],[178,65],[170,55],[143,52],[137,44],[129,42],[128,36],[122,39],[122,29],[114,22],[107,21],[109,12],[105,9],[101,15],[103,2],[100,6],[98,16],[94,17],[91,22],[87,22],[80,8],[76,9],[70,21],[62,25],[55,25],[52,16],[44,12],[35,29],[29,36],[23,36],[20,39],[14,37],[10,44],[5,43]],
  [[95,6],[103,1],[106,-5],[103,-6],[98,0]], [[105,-6],[115,-8],[114,-9],[106,-8]],
  [[109,2],[117,7],[119,2],[115,-4],[110,-3]], [[130,-1],[141,-3],[151,-6],[146,-10],[132,-5]],
  [[114,-22],[123,-15],[132,-12],[138,-16],[143,-11],[153,-25],[150,-37],[140,-39],[131,-32],[116,-35]],
  [[130,32],[136,35],[142,44],[145,44],[141,36],[133,31]], [[119,19],[123,18],[126,6],[122,8]],
  [[-168,67],[-141,70],[-108,74],[-75,69],[-54,51],[-82,24],[-96,18],[-80,9],[-86,10],[-105,19],[-123,39],[-132,55],[-163,60]],
  [[-81,12],[-60,9],[-35,-6],[-49,-29],[-66,-55],[-75,-43],[-72,-19],[-81,-5]],
]

function onLand(lon: number, lat: number) {
  return LAND.some(polygon => {
    let inside = false
    for (let i = 0, j = polygon.length - 1; i < polygon.length; j = i++) {
      const [x, y] = polygon[i], [px, py] = polygon[j]
      if ((y > lat) !== (py > lat) && lon < (px - x) * (lat - y) / (py - y) + x) inside = !inside
    }
    return inside
  })
}

function vector([lon, lat]: Coords): Vector {
  const cos = Math.cos(lat * RAD)
  return [cos * Math.sin(lon * RAD), Math.sin(lat * RAD), cos * Math.cos(lon * RAD)]
}

function surfaceDots() {
  const dots: { point: Vector; land: boolean }[] = []
  for (let lat = -86; lat < 89; lat += 2.8) {
    const step = 2.8 / Math.cos(lat * RAD)
    for (let lon = -180; lon < 180; lon += step) {
      dots.push({ point: vector([lon, lat]), land: onLand(lon, lat) })
    }
  }
  return dots
}

// East and south of Vietnam only (Tokyo, Sydney, Seoul, Singapore, Manila): arcs that head west would cross the footer's text.
const DESTINATIONS: Coords[] = [[139.7,35.7],[151.2,-33.9],[126.9,37.6],[103.8,1.35],[121,14.6]]

export function FooterGlobe({ cities }: { cities: Coords[] }) {
  const dots = useRef<ReturnType<typeof surfaceDots> | null>(null)
  const clock = useRef({ last: 0, elapsed: 0 })
  const { ref } = useSceneCanvas(({ ctx, width, height, brand, now, moving }) => {
    dots.current ??= surfaceDots()
    const time = clock.current
    if (moving && time.last) time.elapsed += Math.min(64, now - time.last)
    time.last = now
    const seconds = time.elapsed / 1000
    const longitude = (106 + 20 * Math.sin(seconds / 31)) * RAD
    const cos = Math.cos(longitude), sin = Math.sin(longitude)
    const wide = width >= 768
    // Wide: Vietnam sits in the empty lower right, under the Legal column, so the arcs stay off the links.
    const r = wide ? Math.min(width * 0.34, height * 1.45) : Math.min(width * 0.62, height * 1.1)
    const cx = width * (wide ? 0.8 : 0.6), cy = height * (wide ? 1.35 : 1.18)
    const project = ([x, y, z]: Vector, scale = 1) => {
      const depth = z * cos + x * sin
      return [cx + (x * cos - z * sin) * r * scale, cy - (y * 0.98 + depth * 0.2) * r * scale, depth * 0.98 - y * 0.2]
    }
    ctx.fillStyle = ctx.strokeStyle = brand
    for (const { point, land } of dots.current) {
      const [x, y, depth] = project(point)
      if (depth <= 0 || y > height) continue
      ctx.globalAlpha = (land ? 0.62 : 0.13) * Math.min(1, depth * 4)
      const size = land ? 1.8 : 1.1
      ctx.fillRect(x, y, size, size)
    }
    const cityPoints = cities.map(vector)
    DESTINATIONS.forEach((destination, i) => {
      const start = cityPoints[i % cityPoints.length], end = vector(destination)
      const phase = (seconds / 8 + i * 0.37) % 1
      const reach = moving ? Math.min(1, phase / 0.65) : 1
      ctx.globalAlpha = moving ? Math.min(0.7, (1 - phase) * 3) : 0.5
      ctx.lineWidth = 1
      ctx.beginPath()
      let pen = false
      for (let j = 0; j <= 36; j++) {
        const t = j / 36 * reach
        const p: Vector = [start[0] * (1-t) + end[0]*t, start[1] * (1-t) + end[1]*t, start[2] * (1-t) + end[2]*t]
        const lift = 1 + 0.12 * Math.sin(t * Math.PI)
        const [x, y, depth] = project(p, lift / Math.hypot(...p))
        if (depth < 0) { pen = false; continue }
        if (pen) ctx.lineTo(x, y)
        else ctx.moveTo(x, y)
        pen = true
      }
      ctx.stroke()
    })
    for (const point of cityPoints) {
      const [x, y] = project(point)
      ctx.globalAlpha = 0.95
      ctx.beginPath(); ctx.arc(x, y, 2.4, 0, 2*Math.PI); ctx.fill()
      const phase = moving ? (seconds / 3.6) % 1 : 0.4
      ctx.globalAlpha = 0.6 * (1-phase)
      ctx.beginPath(); ctx.arc(x, y, 3+6*phase, 0, 2*Math.PI); ctx.stroke()
    }
    ctx.canvas.dataset.painted = ''
    return moving
  })
  return <canvas ref={ref} aria-hidden className="ucp-globe ucp-loop pointer-events-none absolute inset-0 size-full" />
}
