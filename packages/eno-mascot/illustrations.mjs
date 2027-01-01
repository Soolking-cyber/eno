// bun illustrations.mjs. Rebuild the marketplace art without touching the
// walk, voice, header portrait or motion controller.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import sharp from 'sharp'
import { bleed } from './pixels.mjs'
import { legacyMask, lens, scenes, svg } from './props.mjs'

process.chdir(fileURLToPath(new URL('.', import.meta.url)))
mkdirSync('target', { recursive: true })
execFileSync('blood', ['run', 'enoguide.art.main'], { stdio: 'inherit' })

const raw = { width: 1024, height: 1024, channels: 4 }
const stride = raw.width * raw.height * 4
const poses = readFileSync('target/illustrations.rgba')
const names = Object.keys(scenes)
if (poses.length !== names.length * 2 * stride) throw new Error('Expected two plates per illustration')
const plate = i => poses.subarray(i * stride, (i + 1) * stride)

// The glass enlarges the real eye by 30%, with the rim covering the seam.
async function magnify(data) {
  const { x, y, radius } = lens
  const diameter = 4 * radius
  const crop = 2 * Math.round(diameter / 2.6)
  const eye = await sharp(data, { raw })
    .extract({ left: 2 * x - crop / 2, top: 2 * y - crop / 2, width: crop, height: crop })
    .resize(diameter, diameter).raw().toBuffer()
  for (let row = 0; row < diameter; row++) {
    const dy = row - diameter / 2
    const half = Math.floor(Math.sqrt((diameter / 2) ** 2 - dy ** 2))
    const start = (row * diameter + diameter / 2 - half) * 4
    const dest = ((2 * y + dy) * raw.width + 2 * x - half) * 4
    eye.copy(data, dest, start, start + 8 * half)
  }
}

// Cast a soft contact shadow onto the object below. Preserve alpha so a
// surrounding dark halo never appears on a light or a dark page.
async function shade(under, over, blur, strength) {
  const alpha = await sharp(over, { raw }).extractChannel('alpha').blur(blur).raw().toBuffer()
  for (let i = 0; i < alpha.length; i++) {
    const opacity = alpha[i - raw.width * 8 - 2] || 0
    const blocked = strength * opacity / 255
    under[4 * i] *= 1 - blocked
    under[4 * i + 1] *= 1 - blocked * 0.94
    under[4 * i + 2] *= 1 - blocked * 0.70
  }
}

async function compose(name, index) {
  const bird = plate(2 * index)
  const wings = plate(2 * index + 1)
  const prop = await sharp(svg(scenes[name], raw.width)).ensureAlpha().raw().toBuffer()
  if (name === 'search') await magnify(bird)
  await shade(bird, prop, 10, .36)
  await shade(prop, wings, 8, .40)
  return sharp(bird, { raw }).composite([{ input: prop, raw }, { input: wings, raw }]).raw().toBuffer()
}

// Downsample each scene once. The cookie only ever appears at 80 CSS px,
// the wave at 128 px and chat at 160 px. Every size keeps the same framing.
const dir = '../../public/mascots'
const files = new Map()
for (const [index, name] of names.entries()) {
  const size = ({ cookie: 240, wave: 384, chat: 416 })[name] ?? 512
  const full = await compose(name, index)
  const rgba = await sharp(full, { raw }).resize(size, size).raw().toBuffer()
  const image = sharp(bleed(rgba, size), { raw: { width: size, height: size, channels: 4 } })
  const avif = await image.clone().avif({ quality: 50, chromaSubsampling: '4:4:4', effort: 6 }).toBuffer()
  const webp = await image.clone().webp({ quality: 81, effort: 6, smartSubsample: true }).toBuffer()
  files.set(`${name}.avif`, avif)
  files.set(`${name}.webp`, webp)
  console.log(name, size, avif.length, webp.length)
}

for (const name of names) writeFileSync(`${dir}/${name}.svg`, legacyMask(name))
const hash = createHash('sha256')
for (const filename of [...files.keys()].sort()) {
  hash.update(files.get(filename))
  writeFileSync(`${dir}/${filename}`, files.get(filename))
}
const version = hash.digest('hex').slice(0, 8)
const component = '../../src/components/marketplace/mascot.tsx'
const source = readFileSync(component, 'utf8')
const stamp = /const MASCOTS_V = '[0-9a-f]{8}'/
if (!stamp.test(source)) throw new Error('Cannot update MASCOTS_V')
writeFileSync(component, source.replace(stamp, `const MASCOTS_V = '${version}'`))
console.log('MASCOTS_V', version)
