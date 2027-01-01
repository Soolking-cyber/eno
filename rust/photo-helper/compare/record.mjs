// Makes pictures of every kind the site meets, and writes down what sharp does with each: `bun compare/record.mjs <folder> [more pictures…]`.
// crates/eno-photos/tests/as_sharp.rs then asks the photo process the same and compares byte for byte. Nothing here is a real photo.
// ⛔ The chains are those of src/, with their limits. When one changes there, change it here and in crates/eno-photos/src/lib.rs.
import { deflateRawSync } from 'node:zlib'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import sharp from 'sharp'

const [out, ...more] = process.argv.slice(2)
if (!out) throw new Error('usage: bun compare/record.mjs <folder> [more pictures…]')
mkdirSync(out, { recursive: true })

/** The same picture every time: slopes, a few hard edges, and noise, so that a decoder has something to do. */
function pixels(width, height, channels, seed = 1) {
  const data = Buffer.alloc(width * height * channels)
  let noise = seed * 2654435761 >>> 0
  for (let y = 0, i = 0; y < height; y++) for (let x = 0; x < width; x++) {
    noise ^= noise << 13; noise >>>= 0; noise ^= noise >>> 17; noise ^= noise << 5; noise >>>= 0
    const block = ((x * 7 / width | 0) + (y * 5 / height | 0)) % 3 * 40
    const grain = noise & 15
    const colour = [x * 170 / width + block + grain, y * 170 / height + block + grain, (x + y) * 100 / (width + height) + 90 - block + grain, (x * 4 / width | 0) * 85]
    for (let c = 0; c < channels; c++) data[i++] = channels === 2 && c === 1 ? colour[3] : colour[c]
  }
  return sharp(data, { raw: { width, height, channels } })
}
const scene = (width = 900, height = 620, channels = 3, seed = 1) => pixels(width, height, channels, seed)
const wide = async (channels) => {
  const { data } = await scene(700, 500, channels).raw().toBuffer({ resolveWithObject: true })
  const two = new Uint16Array(data.length)
  data.forEach((v, i) => { two[i] = v * 257 - (v ? i % 200 : 0) })
  return sharp(two, { raw: { width: 700, height: 500, channels } }).toColourspace('rgb16')
}

const jpeg = await scene(1900, 1270).jpeg({ quality: 88 }).toBuffer()
const png = await scene().png().toBuffer()
const clear = await scene(900, 620, 4).png().toBuffer()
const webp = await scene().webp().toBuffer()
/** As many phones make them: a second picture inside, which says how bright each part may shine. */
const gainMap = async () => {
  const { data, info: { width, height } } = await scene(1800, 1200).toColourspace('scrgb').raw({ depth: 'float' }).toBuffer({ resolveWithObject: true })
  return sharp(data, { raw: { width, height, channels: 3, depth: 'float' } }).pipelineColourspace('scrgb').withGainMap().jpeg().toBuffer()
}
const pictures = {
  'jpeg.jpg': jpeg,
  'jpeg-gain-map.jpg': await gainMap(),
  'jpeg-444.jpg': await scene().jpeg({ chromaSubsampling: '4:4:4', quality: 95 }).toBuffer(),
  'jpeg-progressive.jpg': await scene(2400, 1801).jpeg({ progressive: true }).toBuffer(),
  'jpeg-grey.jpg': await scene().greyscale().toColourspace('b-w').jpeg().toBuffer(),
  'jpeg-cmyk.jpg': await scene().toColourspace('cmyk').jpeg().toBuffer(),
  'jpeg-cmyk-profile.jpg': await scene().toColourspace('cmyk').withIccProfile('cmyk').jpeg().toBuffer(),
  'jpeg-p3.jpg': await scene().withIccProfile('p3').jpeg().toBuffer(),
  'jpeg-named-png.png': jpeg,
  'jpeg-12mp.jpg': await scene(4032, 3024).withMetadata({ orientation: 6 }).jpeg({ quality: 85 }).toBuffer(),
  'jpeg-thin.jpg': await scene(5000, 9).jpeg().toBuffer(),
  'jpeg-one-pixel.jpg': await scene(1, 1).jpeg().toBuffer(),
  'png.png': png,
  'png-clear.png': clear,
  'png-hidden.png': await sharp({ create: { width: 300, height: 200, channels: 4, background: { r: 255, g: 255, b: 255, alpha: 0 } } }).png().toBuffer(),
  'png-grey-clear.png': await pixels(500, 400, 2).toColourspace('b-w').png().toBuffer(),
  'png-grey.png': await scene().greyscale().toColourspace('b-w').png().toBuffer(),
  'png-palette.png': await scene(900, 620, 4).png({ palette: true }).toBuffer(),
  'png-two-colours.png': await scene().threshold(120).toColourspace('b-w').png({ palette: true, colours: 2 }).toBuffer(),
  'png-interlaced.png': await scene().png({ progressive: true }).toBuffer(),
  'png-16.png': await (await wide(3)).png().toBuffer(),
  'png-16-clear.png': await (await wide(4)).png().toBuffer(),
  'png-p3.png': await scene().withIccProfile('p3').png().toBuffer(),
  'png-small.png': await scene(40, 27, 4).png().toBuffer(),
  'webp.webp': webp,
  'webp-large.webp': await scene(2600, 1900).webp({ quality: 70 }).toBuffer(),
  'webp-clear.webp': await scene(1700, 1300, 4).webp({ lossless: true }).toBuffer(),
  'gif.gif': await scene(300, 220).gif().toBuffer(),
  'tiff.tif': await scene().tiff({ compression: 'lzw' }).toBuffer(),
  'tiff-cmyk.tif': await scene().toColourspace('cmyk').tiff({ compression: 'lzw' }).toBuffer(),
  'tiff-16.tif': await (await wide(3)).tiff({ compression: 'deflate' }).toBuffer(),
  'tiff-lab.tif': await scene().toColourspace('lab').tiff({ compression: 'lzw' }).toBuffer(),
  'avif.avif': await scene(1000, 700).avif({ effort: 1 }).toBuffer(),
  'avif-clear.avif': await scene(500, 300, 4).avif({ effort: 1 }).toBuffer(),
}
for (let orientation = 1; orientation <= 8; orientation++) {
  pictures[`turned-${orientation}.jpg`] = await scene(1700, 1130, 3, orientation).withMetadata({ orientation }).jpeg().toBuffer()
}
pictures['turned-6.png'] = await scene(800, 300, 4).withMetadata({ orientation: 6 }).png().toBuffer()
pictures['turned-8.webp'] = await scene(1800, 700, 4).withMetadata({ orientation: 8 }).webp().toBuffer()
pictures['turned-5.tif'] = await scene(800, 300).withMetadata({ orientation: 5 }).tiff().toBuffer()
const frames = await Promise.all([1, 2, 3].map((seed) => scene(320, 240, 3, seed).png().toBuffer()))
const film = () => sharp(frames, { join: { animated: true } })
pictures['film.webp'] = await film().webp({ loop: 0, delay: [80, 80, 80] }).toBuffer()
pictures['film.gif'] = await film().gif({ loop: 0, delay: [80, 80, 80] }).toBuffer()

// At the limits. Two colours, so the files stay small.
const blank = (width, height) => sharp({ create: { width, height, channels: 3, background: '#ddeeff' }, limitInputPixels: false }).png({ palette: true, colours: 2 }).toBuffer()
pictures['pixels-25m.png'] = await blank(5000, 5000)
pictures['pixels-25m-and-more.png'] = await blank(5001, 5000)
pictures['pixels-40m.png'] = await blank(8000, 5000)
pictures['pixels-50m-and-more.png'] = await blank(10_000, 5001)

// Damage.
const cut = (bytes, part) => bytes.subarray(0, Math.floor(bytes.length * part))
const spoil = (bytes, from, count) => { const b = Buffer.from(bytes); for (let i = 0; i < count; i++) b[from + i * 97] ^= 0x5a; return b }
Object.assign(pictures, {
  'cut-1.jpg': cut(jpeg, 0.01), 'cut-half.jpg': cut(jpeg, 0.5), 'cut-end.jpg': cut(jpeg, 0.995), 'cut-two-bytes.jpg': jpeg.subarray(0, jpeg.length - 2),
  'cut-half-progressive.jpg': cut(pictures['jpeg-progressive.jpg'], 0.5),
  'cut-half.png': cut(png, 0.5), 'cut-end.png': cut(png, 0.99), 'cut-half.webp': cut(webp, 0.5), 'cut-half.gif': cut(pictures['gif.gif'], 0.5),
  'cut-half.avif': cut(pictures['avif.avif'], 0.5), 'cut-half.tif': cut(pictures['tiff.tif'], 0.5),
  'spoilt.jpg': spoil(jpeg, 4000, 40), 'spoilt.png': spoil(png, 4000, 5), 'spoilt.webp': spoil(webp, 2000, 5),
  'more-behind.jpg': Buffer.concat([jpeg, Buffer.from('PK\x03\x04 and more')]),
  'loose-bytes.jpg': Buffer.concat([jpeg.subarray(0, 2), Buffer.from([0, 0, 0, 7]), jpeg.subarray(2)]),
  'only-a-mark.jpg': Buffer.from([0xff, 0xd8, 0xff, 0xe0]), 'only-a-mark.png': png.subarray(0, 8),
  'only-a-mark.webp': Buffer.from('RIFF\x10\0\0\0WEBPVP8 '),
  'empty.jpg': Buffer.alloc(0), 'text.jpg': Buffer.from('not a photo at all, only a line of text'),
  'heic-name-only.heic': Buffer.concat([Buffer.from([0, 0, 0, 24]), Buffer.from('ftypheic\0\0\0\0mif1heic'), Buffer.alloc(400)]),
})
const name = Buffer.from('photo.jpg'), packed = deflateRawSync(jpeg)
const zip = Buffer.alloc(30)
zip.writeUInt32LE(0x04034b50, 0); zip.writeUInt16LE(20, 4); zip.writeUInt16LE(8, 8); zip.writeUInt32LE(packed.length, 18); zip.writeUInt32LE(jpeg.length, 22); zip.writeUInt16LE(name.length, 26)
pictures['zip.jpg'] = Buffer.concat([zip, name, packed])
// A header that promises 60,000 by 60,000 pixels.
const bomb = Buffer.from(png); bomb.writeUInt32BE(60_000, 16); bomb.writeUInt32BE(60_000, 20)
pictures['promises-too-much.png'] = bomb

// Drawings, also under the name of a photo.
const svg = (inside, attributes = 'width="120" height="80"') => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" ${attributes}>${inside}</svg>`)
const shape = '<rect x="10" y="10" width="60" height="50" fill="#c03" /><circle cx="80" cy="40" r="25" fill="#06c" fill-opacity=".5"/>'
Object.assign(pictures, {
  'drawing.svg': svg(shape), 'drawing.jpg': svg(shape), 'logo.svg': svg('<path fill="#111827" d="M12 2 22 20H2z"/>', 'viewBox="0 0 24 24"'),
  'logo-tall.svg': svg('<path fill="#111827" d="M2 2h8v28H2z"/>', 'viewBox="0 0 12 32"'),
  'reads-a-file.svg': svg(`${shape}<image xlink:href="file:///etc/hosts" width="50" height="50"/><image href="http://127.0.0.1:9/x.png" width="20" height="20"/>`),
  'draws-nothing.svg': svg('', 'width="0" height="0"'), 'not-closed.svg': Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><rect'),
  'huge.svg': svg(shape, 'width="90000" height="90000" viewBox="0 0 90 90"'),
})
for (const path of more) pictures[`more-${basename(path)}`] = readFileSync(path)

const LISTING = { limitInputPixels: 50_000_000 }
const CHECKED = { failOn: 'error', limitInputPixels: 40_000_000 }
const FILE = { failOn: 'error', limitInputPixels: 25_000_000 }
const inside = (width, height = width) => ({ width, height, fit: 'inside', withoutEnlargement: true })
const fine = (quality) => ({ quality, mozjpeg: true, chromaSubsampling: '4:4:4' })
const sized = (chain) => chain.toBuffer({ resolveWithObject: true }).then(({ data, info }) => ({ bytes: data, size: [info.width, info.height, info.channels] }))
const header = (m) => ({ value: { format: m.format, width: m.width, height: m.height, pages: m.pages ?? null, orientation: m.orientation ?? null } })
/** What stands on the left is the name of the method of `Photos`. */
const steps = {
  probe: async (b) => header(await sharp(b, LISTING).metadata()),
  probe_document: async (b) => header(await sharp(b, CHECKED).metadata()),
  entropy: async (b) => ({ value: String((await sharp(b, LISTING).stats()).entropy) }),
  grey_9_by_8: (b) => sized(sharp(b, LISTING).greyscale().resize(9, 8, { fit: 'fill' }).raw()),
  thumbnail_64: (b) => sized(sharp(b, LISTING).resize(64, 64, { fit: 'fill' }).removeAlpha().raw()),
  on_white: (b) => sized(sharp(b, LISTING).rotate().resize(inside(1600)).flatten({ background: '#ffffff' }).png()),
  small_webp: (b) => sized(sharp(b, LISTING).rotate().resize(inside(2000)).webp({ quality: 85 })),
  small_jpeg_512: (b) => sized(sharp(b, LISTING).rotate().resize(inside(512)).jpeg({ quality: 80 })),
  small_jpeg_640: (b) => sized(sharp(b, LISTING).rotate().resize(inside(640)).jpeg({ quality: 80 })),
  for_check: (b) => sized(sharp(b, CHECKED).rotate().resize(768, 768, { fit: 'inside', withoutEnlargement: true }).flatten({ background: '#ffffff' }).jpeg({ quality: 82 })),
  cut_to: (b) => sized(sharp(b, CHECKED).rotate().resize(1080, 1920, { fit: 'cover', position: 'attention' }).flatten({ background: '#ffffff' }).png()),
  cut_wide: (b) => sized(sharp(b, CHECKED).rotate().resize(700, 200, { fit: 'cover', position: 'attention' }).flatten({ background: '#ffffff' }).png()),
  for_import: (b) => sized(sharp(b, FILE).rotate().resize(inside(2000)).flatten({ background: '#ffffff' }).jpeg({ quality: 85 })),
  document: (b) => sized(sharp(b, CHECKED).rotate().flatten({ background: '#fff' }).resize({ ...inside(2400), background: '#fff' }).jpeg(fine(90))),
  document_framed: (b) => sized(sharp(b, CHECKED).rotate().flatten({ background: '#fff' }).resize({ width: 800, height: 1200, fit: 'contain', background: '#fff', withoutEnlargement: false }).jpeg(fine(90))),
  logo_96: (b) => sized(sharp(b, { density: 384 }).resize(96, 96, { fit: 'contain', background: { r: 0, g: 0, b: 0, alpha: 0 } }).png()),
  logo_7: (b) => sized(sharp(b, { density: 384 }).resize(7, 7, { fit: 'contain', background: { r: 0, g: 0, b: 0, alpha: 0 } }).png()),
}
/** Of a picture made a moment ago. The region is the one at the bottom right where the site's mark is drawn, a fifth of the picture. */
const later = {
  grey: (b, w, h) => sized(sharp(b).extract({ left: w - Math.ceil(w / 5), top: h - Math.ceil(h / 5), width: Math.ceil(w / 5), height: Math.ceil(h / 5) }).greyscale().raw()),
  grey_outside: (b, w, h) => sized(sharp(b).extract({ left: w, top: h, width: 5, height: 5 }).greyscale().raw()),
  webp: (b) => sized(sharp(b).webp({ quality: 82 })),
  grey_9_by_8: steps.grey_9_by_8,
}
/** The room behind a tutor, as src/lib/classroom/backgrounds-upload.ts makes it from its own crop. */
const laterOfARoom = {
  webp_within: (b) => sized(sharp(b).webp({ quality: 80 })),
  webp_within_720: (b) => sized(sharp(b).resize(720, 1280).webp({ quality: 35 })),
  webp_within_288: (b) => sized(sharp(b).resize(288, 512).webp({ quality: 72 })),
  jpeg_within: (b) => sized(sharp(b).resize(768, 768, { fit: 'inside' }).jpeg({ quality: 82 })),
}
const laterOfADocument = {
  document_again: (b) => sized(sharp(b).jpeg(fine(84))),
  document_again_smaller: (b) => sized(sharp(b).resize(inside(500)).jpeg(fine(72))),
}

const cases = []
let files = 0
const keep = (bytes) => { const file = `${files++}.bin`; writeFileSync(join(out, file), bytes); return file }
async function record(picture, file, step, call) {
  let made
  try { made = await call() } catch (error) { made = { error: error.message } }
  const { bytes, ...rest } = made
  cases.push({ picture, file, step, ...rest, ...(bytes && { made: keep(bytes) }) })
  return made
}
for (const [picture, bytes] of Object.entries(pictures)) {
  const file = keep(bytes)
  for (const [step, run] of Object.entries(steps)) {
    // Only drawings are logos.
    if (step.startsWith('logo') && !/svg|drawing/.test(picture) && !picture.startsWith('png-')) continue
    const made = await record(picture, file, step, () => run(bytes))
    const then = { on_white: later, document: laterOfADocument, cut_to: laterOfARoom }[step]
    if (!then || !made.bytes) continue
    const own = cases.at(-1).made, [w, h] = made.size
    for (const [name, next] of Object.entries(then)) await record(`${step} of ${picture}`, own, name, () => next(made.bytes, w, h))
  }
}
writeFileSync(join(out, 'cases.json'), JSON.stringify(cases))
console.log(`${Object.keys(pictures).length} pictures, ${cases.length} steps, ${cases.filter((c) => c.error).length} refused by sharp ${sharp.versions.sharp} with libvips ${sharp.versions.vips}`)
