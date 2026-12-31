// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

type On = { utterance: (t: string, ms: number) => void; failed: () => void; words?: (t: string) => void }
const h = vi.hoisted(() => ({ on: null as unknown, source: null as unknown, live: null as unknown, open: 'yes' as 'yes' | 'no' | 'never' }))
const live = () => h.live as { begin: ReturnType<typeof vi.fn>; push: ReturnType<typeof vi.fn>; finalize: ReturnType<typeof vi.fn>; close: ReturnType<typeof vi.fn> }
const on = () => h.on as On
vi.mock('@/components/classroom/session/live-stt', async (orig) => ({
  ...(await orig<typeof import('@/components/classroom/session/live-stt')>()),
  openLiveStt: async (source: unknown, o: unknown) => { h.source = source; h.on = o; if (h.open === 'never') return new Promise(() => {}); return h.open === 'yes' ? h.live : null },
}))
const { hearOnce, ONE_ANSWER_MS } = await import('./guest-ears')

let track: { stop: ReturnType<typeof vi.fn>; addEventListener: (n: string, f: () => void) => void; ended?: () => void }
let node: { port: { onmessage: ((e: { data: unknown }) => void) | null; postMessage: () => void } }
const closed = vi.fn(async () => {})
const mic = vi.fn()
const turn = async () => { for (let i = 0; i < 12; i++) await Promise.resolve() }
const sound = (n = 1) => { for (let i = 0; i < n; i++) node.port.onmessage?.({ data: new Float32Array(4_800) }) }

beforeEach(() => {
  vi.useFakeTimers()
  h.open = 'yes'
  h.live = { begin: vi.fn(), push: vi.fn(), finalize: vi.fn(), close: vi.fn(), pause: vi.fn(), cancel: vi.fn(), maxDelayMs: 2_000 }
  track = { stop: vi.fn(), addEventListener: (_n, f) => { track.ended = f } }
  mic.mockReset().mockImplementation(async () => ({ getTracks: () => [track], getAudioTracks: () => [track] }))
  vi.stubGlobal('navigator', { ...navigator, userAgent: 'x', mediaDevices: { getUserMedia: mic } })
  vi.stubGlobal('AudioContext', class { sampleRate = 48_000; destination = {}; audioWorklet = { addModule: async () => {} }; resume = async () => {}; close = closed; createMediaStreamSource = () => ({ connect() {} }) })
  vi.stubGlobal('AudioWorkletNode', class { port = { onmessage: null, postMessage: () => {} }; connect() {} constructor() { node = this as never } })
  vi.stubGlobal('WebSocket', class {})
  closed.mockClear()
})
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })
const listen = () => { const said = { listening: vi.fn(), words: vi.fn() }; return { said, ...hearOnce('en', said) } }

it('one answer: words as they come, over at the first pause, the microphone given back', async () => {
  const { said, heard } = listen()
  await turn()
  expect(mic).toHaveBeenCalledTimes(1)
  expect(said.listening).toHaveBeenCalledTimes(1)
  sound(2)
  expect(live().begin).toHaveBeenCalled()
  expect(live().push).toHaveBeenCalled()
  on().words!(' cheap apart')
  expect(said.words).toHaveBeenLastCalledWith('cheap apart')
  on().utterance('Um.', 200) // a hesitation is no answer
  on().utterance('cheap apartment in district one', 2_000)
  await expect(heard).resolves.toEqual({ words: 'cheap apartment in district one' })
  expect(track.stop).toHaveBeenCalled()
  expect(closed).toHaveBeenCalled()
  expect(live().close).toHaveBeenCalled()
})
it('what is said before the ears are there is not lost', async () => {
  let there: (l: unknown) => void = () => {}
  h.live = { then: undefined, ...(h.live as object) }
  const real = h.live
  h.open = 'yes'
  h.live = new Promise((r) => { there = r })
  listen()
  await turn()
  sound(3)
  there(real)
  h.live = real
  await turn()
  expect(live().push.mock.calls.length).toBe(3)
})
it('⛔ ten seconds at most, then the last words, then over', async () => {
  const { heard } = listen()
  await turn()
  await vi.advanceTimersByTimeAsync(ONE_ANSWER_MS)
  expect(track.stop).toHaveBeenCalled()
  expect(live().finalize).toHaveBeenCalledTimes(1)
  on().words!('a sofa')
  await vi.advanceTimersByTimeAsync(3_000)
  await expect(heard).resolves.toEqual({ words: 'a sofa' })
})
it('stopped before the ears are there: what was said still goes to them', async () => {
  const real = h.live
  let there: (l: unknown) => void = () => {}
  h.live = new Promise((r) => { there = r })
  const { heard, stop } = listen()
  await turn()
  sound(2)
  stop()
  expect(track.stop).toHaveBeenCalled()
  there(real)
  h.live = real
  await turn()
  expect(live().push).toHaveBeenCalledTimes(2)
  expect(live().finalize).toHaveBeenCalledTimes(1)
  on().utterance('a sofa', 500)
  await expect(heard).resolves.toEqual({ words: 'a sofa' })
})
it('⛔ a part of the page that never loads does not keep the microphone open', async () => {
  vi.stubGlobal('AudioContext', class { audioWorklet = { addModule: () => new Promise(() => {}) }; resume = async () => {}; close = closed })
  const { heard } = listen()
  await turn()
  await vi.advanceTimersByTimeAsync(ONE_ANSWER_MS)
  await expect(heard).resolves.toEqual({ why: 'busy' })
  expect(track.stop).toHaveBeenCalled()
})
it('refused, no microphone, busy ears, silence, a cancel, the page out of sight', async () => {
  mic.mockImplementationOnce(async () => { throw Object.assign(new Error('x'), { name: 'NotAllowedError' }) })
  await expect(listen().heard).resolves.toEqual({ why: 'denied' })
  mic.mockImplementationOnce(async () => { throw Object.assign(new Error('x'), { name: 'NotFoundError' }) })
  await expect(listen().heard).resolves.toEqual({ why: 'unsupported' })
  h.open = 'no'
  await expect(listen().heard).resolves.toEqual({ why: 'busy' })
  h.open = 'never'
  const slow = listen()
  await turn()
  await vi.advanceTimersByTimeAsync(5_000)
  await expect(slow.heard).resolves.toEqual({ why: 'busy' })
  h.open = 'yes'
  const quiet = listen()
  await turn()
  on().utterance('', 0)
  await expect(quiet.heard).resolves.toEqual({ why: 'unheard' })
  const gone = listen()
  await turn()
  gone.cancel()
  await expect(gone.heard).resolves.toBeNull()
  const away = listen()
  await turn()
  Object.defineProperty(document, 'hidden', { configurable: true, value: true })
  document.dispatchEvent(new Event('visibilitychange'))
  await expect(away.heard).resolves.toBeNull()
  Object.defineProperty(document, 'hidden', { configurable: true, value: false })
})
it('⛔ closed while the browser was still asking: the microphone it then gives is let go at once', async () => {
  let give: (s: unknown) => void = () => {}
  mic.mockImplementationOnce(() => new Promise((r) => { give = r }))
  const one = listen()
  one.cancel()
  give({ getTracks: () => [track], getAudioTracks: () => [track] })
  await turn()
  expect(track.stop).toHaveBeenCalled()
  expect(one.said.listening).not.toHaveBeenCalled()
})
it('⛔ the key is asked of the guests\' own address, and never where there is no microphone to use', async () => {
  const f = vi.fn(async () => new Response())
  vi.stubGlobal('fetch', f)
  listen()
  await turn()
  await (h.source as { grant: (s: AbortSignal) => Promise<Response> }).grant(new AbortController().signal)
  expect(f).toHaveBeenCalledWith('/api/concierge/guest-ears', expect.objectContaining({ method: 'POST', body: '{"lang":"en"}' }))
  mic.mockClear()
  vi.stubGlobal('AudioWorkletNode', undefined)
  await expect(listen().heard).resolves.toEqual({ why: 'unsupported' })
  vi.stubGlobal('AudioWorkletNode', class {})
  vi.stubGlobal('navigator', { userAgent: 'EnoNativeApp/1', mediaDevices: { getUserMedia: mic } }) // an app build without the permission
  await expect(listen().heard).resolves.toEqual({ why: 'unsupported' })
  expect(mic).not.toHaveBeenCalled()
})
