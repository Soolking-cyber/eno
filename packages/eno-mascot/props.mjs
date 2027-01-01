// A few pieces of lacquer, glass and biscuit, drawn in Én's 512-unit
// camera. These paths are supersampled once on the build machine.
const stops = colors => colors.split(' ').map((color, i, all) =>
  `<stop offset="${i / (all.length - 1)}" stop-color="#${color}"/>`).join('')
const silk = (id, colors, cx = '30%', cy = '12%', r = '87%') =>
  `<radialGradient id="${id}" cx="${cx}" cy="${cy}" r="${r}">${stops(colors)}</radialGradient>`
const edge = (id, colors) =>
  `<linearGradient id="${id}" x1=".2" x2=".7" y2="1">${stops(colors)}</linearGradient>`
const palette = [
  silk('gold', 'fffab8 ffd844 ffaf0e f87903'),
  edge('brass', 'fff078 ffb20f e65a05 c84913'),
  silk('guava', 'ffb7c4 ff667c ff304e d20b49'),
  silk('mint', 'adffe9 35ecc2 04cea5 009583'),
  silk('iris', 'e5ceff ba95ff 9059ff 5628d4'),
  edge('ice', 'ffffff eefaff bddffd 72adea'),
  edge('pool', '6df2ff 0baddb 0062ca 003caa'),
  edge('navy', '526dbb 244792 13296d 0a184b'),
  edge('cream', 'fffedd ffe9b8 ffb763'),
].join('')

const path = (d, color, extra = '') => `<path d="${d}" fill="${color}" ${extra}/>`
const line = (d, w, color, opacity = 1) =>
  `<path d="${d}" stroke="${color}" stroke-width="${w}" fill="none" opacity="${opacity}" stroke-linecap="round" stroke-linejoin="round"/>`
const dot = (cx, cy, r, color) => `<circle cx="${cx}" cy="${cy}" r="${r}" fill="${color}"/>`
const turn = (x, y, a, art) => `<g transform="translate(${x} ${y}) rotate(${a})">${art}</g>`
const shine = (x, y, r, color = 'url(#gold)') =>
  `<g transform="translate(${x} ${y}) scale(${r / 20})">${path('M-3 -19 Q0 -26 3 -19 C5 -8 7 -6 17 -3 Q24 0 17 3 C7 6 5 8 3 19 Q0 26 -3 19 C-5 8 -7 6 -17 3 Q-24 0 -17 -3 C-7 -6 -5 -8 -3 -19Z', color)}</g>`
const candy = (d, fill, side, depth = 5) => path(d, side, `transform="translate(0 ${depth})"`) + path(d, fill)

const heart = 'M0 -36 C-26 -72 -85 -59 -85 -14 C-85 18 -51 42 -12 67 Q0 75 12 67 C51 42 85 18 85 -14 C85 -59 26 -72 0 -36Z'
const wave =
  line('M400 79 Q423 84 438 106', 12, 'url(#gold)') +
  line('M426 56 Q452 66 464 88', 10, 'url(#mint)') +
  shine(83, 164, 21) + dot(112, 111, 7, 'url(#guava)')
const saved = turn(256, 331, -6,
  '<g transform="scale(.94)">' +
  candy(heart, 'url(#guava)', '#b80942', 6) +
  line('M-45 -37 Q-38 -40 -32 -37', 7, '#fff7ec', 0.84) +
  line('M18 -27 Q40 -53 63 -32', 5, '#ffbabb', 0.65) + '</g>') +
  turn(393, 111, 14, `<g transform="scale(.29)">${candy(heart, 'url(#guava)', '#d41c51')}</g>`) +
  shine(112, 153, 14)

// Four glazed coral bands on the rescue ring from the disputes panel.
const ring = (r, w, ink, extra = '') =>
  `<circle r="${r}" fill="none" stroke="${ink}" stroke-width="${w}" ${extra}/>`
const bands = 'stroke-dasharray="37.699 37.699" stroke-dashoffset="18.85"'
const help = turn(359, 340, 30,
  `<g transform="translate(0 6)">${ring(48, 39, '#4877ad')}${ring(48, 39, '#b21a3a', bands)}</g>` +
  ring(48, 40, 'url(#ice)') + ring(48, 40, 'url(#guava)', bands) +
  ring(33, 9, '#423275', 'opacity=".13"') +
  line('M-50 -19 Q-41 -46 -11 -52', 6, 'white', .77) +
  line('M-46 1 Q-45 11 -41 16', 4, 'white', .53)) +
  shine(120, 140, 18, 'url(#mint)') + shine(89, 184, 10)

const handle = 'M-14 32 H14 V193 Q14 200 7 200 H-33 Q-39 200 -39 194 V180 H-20 V166 H-45 V146 Q-45 140 -39 140 H-14Z'
const key = turn(415, 190, 15,
  candy(handle, 'url(#gold)', '#c75705', 6) +
  line('M6 46 V185', 5, '#fffbbf', .81) +
  dot(0, 6, 53, '#cf5a09') + dot(0, 0, 53, 'url(#gold)') +
  line('M-40 -12 Q-30 -41 -4 -41', 6, '#fff', .86) +
  path('M-27 1 Q-29 -3 -23 -9 L-4 -24 Q0 -27 4 -24 L23 -9 Q29 -3 27 1 H21 V19 Q21 23 17 23 H7 V6 H-7 V23 H-17 Q-21 23 -21 19 V1Z', '#a94508')) +
  shine(381, 106, 18) + dot(429, 115, 7, 'url(#mint)')

// Camera centre of the right eye. The glass samples a magnified patch of the
// actual render. Only the reflection and the two rims are drawn here.
export const lens = { x: 316, y: 224, radius: 49 }
const search = turn(lens.x, lens.y, 0,
  turn(0, 0, -38,
    '<rect x="-10" y="50" width="20" height="45" rx="6" fill="url(#brass)"/>' +
    '<rect x="-16" y="79" width="32" height="128" rx="15" fill="url(#navy)"/>' +
    line('M-8 103 V186', 5, '#7cdcff', .51) +
    line('M-12 91 H12', 10, '#1cded4')) +
  '<circle cy="3" r="55" fill="none" stroke="#a8450a" stroke-width="14"/>' +
  '<circle r="55" fill="none" stroke="url(#gold)" stroke-width="13"/>' +
  '<circle r="48" fill="#59dfff" fill-opacity=".08" stroke="#922e04" stroke-opacity=".55" stroke-width="2"/>' +
  line('M-52 -17 Q-43 -47 -14 -53', 4.5, '#ffffea', .95) +
  line('M-36 -14 Q-29 -33 -12 -37', 7, 'white', .83) +
  line('M21 34 Q30 29 34 19', 4, 'white', .5)) +
  shine(412, 155, 15, 'url(#mint)') + shine(430, 193, 9)

const card = 'M-82 -51 H82 Q103 -51 103 -30 V26 Q103 47 82 47 H-82 Q-103 47 -103 26 V-30 Q-103 -51 -82 -51Z'
const profile = turn(256, 335, -5,
  candy(card, 'url(#ice)', '#445bd5') +
  path('M-82 -51 H82 Q103 -51 103 -30 V-21 H-103 V-30 Q-103 -51 -82 -51Z', 'url(#iris)') +
  line('M-13 -36 H13', 9, '#41258d') +
  dot(-41, 15, 33, '#f6feff') + dot(-41, 15, 29, 'url(#pool)') +
  dot(-41, 5, 11, 'white') +
  path('M-60 31 C-57 12 -25 12 -22 31 Q-40 48 -60 31', 'white') +
  line('M7 5 H51', 11, '#425fc3') + line('M7 26 H34', 9, '#839fe4')) +
  shine(410, 193, 19)

const balloon = 'M-46 -47 H46 C108 -47 108 40 46 40 H-22 Q-35 58 -60 62 Q-66 62 -62 53 Q-56 46 -56 39 C-108 30 -104 -47 -46 -47Z'
const chat = turn(390, 120, 7,
  candy(balloon, 'url(#mint)', '#00867f', 6) +
  line('M-75 -14 Q-71 -32 -49 -34 L-27 -34', 6, 'white', 0.66) +
  [-38, 0, 38].map(x => dot(x, 0, 11, '#04948b') + dot(x, -4, 11, 'white')).join('')) +
  shine(115, 125, 17) + dot(81, 167, 7, 'url(#guava)')

const tick = 'M-27 -1 L-7 17 L28 -21'
const success = turn(256, 343, -7,
  '<g transform="scale(.91)">' +
  dot(0, 4, 59, '#05816d') + dot(0, 0, 59, 'url(#mint)') +
  line('M-46 -14 Q-36 -44 -9 -47', 5, 'white', .75) +
  `<g transform="translate(0 4)">${line(tick, 17, '#029984')}</g>` + line(tick, 16, 'white') + '</g>') +
  shine(100, 116, 22) + shine(396, 126, 24) +
  line('M61 136 l7 18', 12, '#fa426c') + line('M435 153 l14 -11', 11, '#9860fe') +
  dot(360, 77, 9, 'url(#guava)') + dot(138, 79, 8, 'url(#mint)')

const biscuit = 'M18 -65 C-25 -80 -70 -48 -69 -4 C-74 37 -41 69 -3 69 C40 72 73 41 69 -6 Q66 -18 61 -25 Q45 -20 40 -37 Q23 -34 24 -49 Q12 -54 18 -65Z'
const chips = [[-36,-29,9],[0,-43,8],[13,-7,12],[-19,15,9],[29,34,9],[47,4,5],[-5,47,6],[-44,-2,5]]
const cookie = turn(256, 347, -7,
  '<g transform="scale(.93)">' +
  `<defs>${silk('bake', 'ffedab ffcb63 ffa235 d9710b')}${silk('cacao', 'b76442 7c351d 562211 45140a')}</defs>` +
  candy(biscuit, 'url(#bake)', '#b14b06', 5) +
  line('M-57 -12 Q-51 -42 -27 -51', 5, '#fff4cb', .87) +
  chips.map(([x, y, r]) => dot(x, y + 2, r + 1.6, '#ef9b3e') + dot(x, y, r, 'url(#cacao)')).join('') +
  dot(50, -59, 7, 'url(#bake)') + dot(72, -42, 4, 'url(#cacao)') + '</g>') +
  shine(123, 127, 17) + shine(401, 181, 12)

export const scenes = { wave, saved, help, key, search, profile, chat, success, cookie }
export function svg(art, size) {
  return Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 512 512"><defs>${palette}</defs>${art}</svg>`)
}

// Cached HTML uses the old /mascots/*.svg paths as alpha masks. Keep a small
// outline of the same bird at those addresses. Full color pages never request it.
const badge = {
  wave: '<path d="M-39 4 Q-13 10 -8 39 M-27 -25 Q14 -15 24 25"/>',
  saved: `<path transform="scale(.5)" d="${heart}"/>`,
  help: '<circle r="38"/><circle r="16"/><path d="M-27 -27L-12 -12 M12 12L27 27 M-27 27L-12 12 M12 -12L27 -27"/>',
  key: '<circle cx="-12" cy="-13" r="24"/><path d="M6 5L38 37H18 M20 19V34"/>',
  search: '<circle cx="-9" cy="-9" r="29"/><path d="M12 12L38 39"/>',
  profile: '<rect x="-43" y="-32" width="86" height="64" rx="10"/><circle cx="-17" cy="-7" r="8"/><path d="M-31 17Q-16 -2 -4 17 M8 -9H29 M8 10H22"/>',
  chat: '<path d="M-15 -32H17A27 27 0 0 1 17 22H3L-22 38V21C-52 14 -49 -32 -15 -32Z M-18 -5H17"/>',
  success: '<circle r="40"/><path d="M-20 0L-5 15L21 -13"/>',
  cookie: '<path d="M6 -40A40 40 0 1 0 40 -5Q26 -5 24 -21Q6 -21 6 -40Z M-13 -14V-12 M-7 15V17 M15 4V6"/>',
}

export function legacyMask(name) {
  if (!badge[name]) throw new Error(`Missing mask for ${name}`)
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">
<g fill="none" stroke="#0665ce" stroke-width="12" stroke-linecap="round" stroke-linejoin="round">
  <path d="M190 109C117 43 197 39 247 101M234 85C239 46 277 63 277 107"/>
  <path d="M84 260C78 179 142 102 230 102C318 102 382 179 376 260 M94 304C105 358 163 393 230 393C297 393 355 358 366 304"/>
  <path d="M230 176C127 109 62 330 230 330C398 330 333 109 230 176Z"/>
  <path d="M98 260C61 221 30 348 69 347Q106 346 98 260Z M362 260C399 221 430 348 391 347Q354 346 362 260Z"/>
  <path stroke="#ff9814" d="M158 395Q164 422 206 410 M302 395Q296 422 254 410 M207 257Q230 235 253 257Q230 279 207 257Z"/>
  <path stroke-width="27" d="M179 226V236 M281 226V236"/>
  <g transform="translate(408 120)" stroke-width="10">${badge[name]}</g>
</g>
</svg>
`
}
