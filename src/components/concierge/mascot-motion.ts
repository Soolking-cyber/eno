import { GUIDE_MOTION, GUIDE_WALK, GUIDE_VOICE } from '@/lib/concierge/mascot-assets'

export type Mood = 'roam' | 'hello' | 'rest' | 'listen' | 'think' | 'talk'
type Engine = {
  __wasm_call_ctors?: () => void
  roam: (ms: number, room: number, leftward: number) => number
  sample: (state: number, ms: number) => number
  speech: (ms: number, rms: number) => number
}
const phases = { rest: 0, hello: 1, listen: 4, think: 5, talk: 6 }
let ready: Promise<Engine> | undefined
async function loadEngine() {
  const response = await fetch(GUIDE_MOTION, { credentials: 'omit', cache: 'force-cache' })
  if (!response.ok) throw new Error('Guide motion unavailable')
  // A few app WebViews serve .wasm as application/octet-stream.
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {})
  const engine = instance.exports as unknown as Engine
  engine.__wasm_call_ctors?.()
  return engine
}

// One decode per sheet per document. A failed request may retry on a
// later visit. The larger sheet only lives as long as the voice iframe.
const sheets = new Map<string, Promise<HTMLImageElement>>()
async function loadSheet(url: string) {
  const cached = sheets.get(url)
  if (cached) return cached
  const image = new Image()
  image.alt = ''
  image.draggable = false
  image.decoding = 'async'
  // The stationary button is already usable. Leave bandwidth for listings.
  image.fetchPriority = 'low'
  image.src = url
  const decoded = image.decode().then(() => image, (error) => {
    sheets.delete(url)
    throw error
  })
  sheets.set(url, decoded)
  return decoded
}

type MotionAssets = { engine: Engine; image: HTMLImageElement }

export async function loadMotion(walking: boolean): Promise<MotionAssets> {
  ready ??= loadEngine().catch((error) => { ready = undefined; throw error })
  const [engine, image] = await Promise.all([ready, loadSheet(walking ? GUIDE_WALK : GUIDE_VOICE)])
  return { engine, image }
}

/** Blood controls the poses, pace and stops. Only the element moves, never
 * its layout box. One timeout per pose, no render loop while at rest. */
export function animateGuide(
  node: HTMLElement, assets: MotionAssets,
  mood: Mood, room: number, meter: AnalyserNode | null,
): () => void {
  // Use the decoded image itself. Assigning its URL again as a CSS
  // background causes a second download in WebViews without an HTTP cache.
  // Two overlapping mounts must never move the same element between them.
  const { engine, image } = assets
  const fallback = node.style.backgroundImage
  const promote = mood === 'roam' || mood === 'hello' || mood === 'talk'
  // `roam` walks IN: from `room` px right of its place to the place itself (mascot-helper-body.tsx), then waves.
  const walker = node.closest<HTMLElement>('[data-mascot-walk]')
  let lastImage: HTMLImageElement | undefined
  let lastFrame = -1
  let lastX = -1
  let timer: ReturnType<typeof setTimeout> | undefined
  const origin = performance.now()
  const audio = mood === 'talk' && typeof meter?.getFloatTimeDomainData === 'function' ? new Float32Array(meter.fftSize) : null
  const release = () => { lastImage?.style.removeProperty('will-change') }
  const draw = (frame: number) => {
    if (frame === lastFrame) return
    lastFrame = frame
    // Both atlases start with the shared slots 0–11. The voice sheet follows them with 36–47.
    const slot = frame < 24 ? frame : frame - 24
    if (!lastImage) {
      const sheet = image.parentNode ? image.cloneNode(false) as HTMLImageElement : image
      lastImage = sheet
      sheet.className = 'pointer-events-none absolute left-0 top-0 max-h-none max-w-none select-none'
      sheet.style.width = '600%'
      sheet.style.height = '400%'
      if (promote) sheet.style.willChange = 'transform'
      node.replaceChildren(sheet)
      node.style.backgroundImage = 'none'
    }
    // Slide the decoded sheet under a one-cell clip. During the walk the
    // compositor can reuse its pixels without repainting every background.
    lastImage.style.transform = `translate(${-100 * (slot % 6) / 6}%, ${-100 * Math.floor(slot / 6) / 4}%)`
  }
  const tick = () => {
    const ms = Math.floor(performance.now() - origin)
    let code: number
    if (mood === 'roam') {
      code = engine.roam(ms, room, 1)
      const x = code >>> 24
      if (x !== lastX) {
        lastX = x
        walker?.style.setProperty('--guide-x', `${room - x}px`)
      }
    } else if (audio && meter) {
      // This node only receives the guide's outgoing voice. Never probe the mic.
      meter.getFloatTimeDomainData(audio)
      let power = 0
      for (const value of audio) power += value * value
      code = engine.speech(ms, Math.round(1000 * Math.sqrt(power / audio.length)))
    } else {
      code = engine.sample(phases[mood], ms)
    }
    draw(code & 255)
    const delay = (code >>> 8) & 65535
    if (delay) timer = setTimeout(tick, delay)
    if (!delay || delay > 500) release()
  }
  tick()
  return () => {
    clearTimeout(timer)
    release()
    lastImage?.remove()
    node.style.backgroundImage = fallback
    walker?.style.removeProperty('--guide-x')
  }
}
