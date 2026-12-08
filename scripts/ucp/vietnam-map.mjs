#!/usr/bin/env node
// ucp.eno.vn's footer map: Vietnam as a field of dots, generated ONCE into public/ucp/vietnam-dots.svg (decorative; the page
// overlays pulsing cities in CSS at the positions this prints). A stylised outline from hand-placed coastline and border
// points (lon, lat), not survey data.
// ⛔ HOÀNG SA AND TRƯỜNG SA ARE DRAWN. A map of Vietnam published without them breaks Decree 18/2020/NĐ-CP (maps must show
// national sovereignty in full) — they are part of the picture, labelled with their Vietnamese names.
//   node scripts/ucp/vietnam-map.mjs
import { writeFileSync, mkdirSync } from 'node:fs'
import path from 'node:path'

const OUTLINE = [
  [102.14, 22.4], [102.48, 22.77], [103.03, 22.44], [103.5, 22.6], [103.96, 22.5], [104.38, 22.7], [104.8, 22.82], [105.33, 23.36],
  [105.85, 22.95], [106.3, 22.85], [106.7, 22.86], [106.55, 22.45], [106.75, 22.0], [107.35, 21.75], [107.97, 21.54],
  [107.4, 21.25], [106.8, 20.75], [106.6, 20.3], [106.1, 19.95], [105.95, 19.5], [105.78, 18.95], [106.1, 18.35], [106.62, 17.47],
  [107.1, 16.85], [107.6, 16.55], [108.25, 16.05], [108.85, 15.2], [109.05, 14.4], [109.25, 13.77], [109.32, 13.08], [109.2, 12.25],
  [109.2, 11.9], [109.0, 11.55], [108.6, 11.2], [108.1, 10.93], [107.08, 10.35], [106.75, 10.1], [106.4, 9.6], [105.95, 9.25],
  [105.5, 8.9], [104.75, 8.58], [104.85, 9.2], [105.0, 9.8], [105.08, 10.0], [104.48, 10.38],
  [105.1, 10.95], [105.8, 11.0], [106.0, 11.55], [106.4, 11.95], [106.9, 12.1], [107.55, 12.4], [107.55, 13.4], [107.5, 14.4],
  [107.55, 14.7], [107.4, 15.2], [107.2, 15.75], [106.95, 16.05], [106.6, 16.6], [106.2, 17.3], [105.6, 18.0], [105.1, 18.7],
  [104.5, 19.1], [104.0, 19.25], [104.0, 19.65], [104.4, 20.2], [104.6, 20.5], [104.2, 20.8], [103.6, 20.7], [103.2, 20.9],
  [102.9, 21.3], [102.7, 21.9],
]
// Island groups: a few dots each, at their real positions.
const HOANG_SA = [[111.6, 16.53], [111.75, 16.45], [112.0, 16.67], [112.33, 16.83], [112.2, 16.97], [111.2, 15.78], [112.55, 16.35]]
const TRUONG_SA = [[114.33, 11.43], [114.0, 11.06], [114.29, 10.72], [113.85, 10.38], [114.4, 10.38], [115.0, 9.9], [112.9, 9.72], [113.4, 8.85], [111.92, 8.65], [114.1, 9.0]]
// The coastal islands the outline's 0.2° grid is too coarse to catch, so a reader never sees a Vietnam without Phú Quốc
// (gate review, 2026-12-09): Phú Quốc, Nam Du, Thổ Chu, Hòn Khoai, Côn Đảo, Phú Quý, Lý Sơn, Cù Lao Chàm, Cát Bà, Cô Tô,
// Bạch Long Vĩ.
const COASTAL = [[103.93, 10.38], [103.97, 10.22], [104.02, 10.06], [104.35, 9.68], [103.47, 9.3], [104.83, 8.43], [106.6, 8.69],
  [106.63, 8.75], [108.94, 10.52], [109.12, 15.38], [108.52, 15.95], [107.05, 20.78], [107.77, 20.98], [107.73, 20.13]]
const CITIES = { hanoi: [105.85, 21.03], daNang: [108.22, 16.05], hcmc: [106.7, 10.78] }

const LON0 = 101.9, LON1 = 115.4, LAT0 = 7.9, LAT1 = 23.6
const KX = Math.cos((16 * Math.PI) / 180)
const SCALE = 48 // px per degree of latitude
const W = Math.round((LON1 - LON0) * KX * SCALE), H = Math.round((LAT1 - LAT0) * SCALE)
const px = ([lon, lat]) => [(lon - LON0) * KX * SCALE, (LAT1 - lat) * SCALE]

function inside([x, y], poly) {
  let c = false
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i], [xj, yj] = poly[j]
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) c = !c
  }
  return c
}

const STEP = 0.2
const dots = []
for (let lat = LAT0; lat <= LAT1; lat += STEP * KX) {
  for (let lon = LON0; lon <= 110; lon += STEP) if (inside([lon, lat], OUTLINE)) dots.push(px([lon, lat]))
}
const r = 2.6
const circles = dots.map(([x, y]) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r}"/>`).join('')
const islands = [...COASTAL, ...HOANG_SA, ...TRUONG_SA].map((p) => { const [x, y] = px(p); return `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r}"/>` }).join('')
const label = (p, text) => { const [x, y] = px(p); return `<text x="${x.toFixed(0)}" y="${y.toFixed(0)}">${text}</text>` }
const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}">` +
  `<g fill="#9db8d6">${circles}</g><g fill="#9db8d6">${islands}</g>` +
  `<g fill="#b9cde3" font-family="system-ui,sans-serif" font-size="19" text-anchor="middle">${label([111.95, 17.55], 'Hoàng Sa')}${label([113.6, 12.15], 'Trường Sa')}</g></svg>\n`
const out = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../../public/ucp/vietnam-dots.svg')
mkdirSync(path.dirname(out), { recursive: true })
writeFileSync(out, svg)
const pct = Object.fromEntries(Object.entries(CITIES).map(([k, p]) => { const [x, y] = px(p); return [k, { left: +(100 * x / W).toFixed(2), top: +(100 * y / H).toFixed(2) }] }))
console.log(JSON.stringify({ w: W, h: H, dots: dots.length, bytes: svg.length, cities: pct }))
