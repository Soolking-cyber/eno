import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { EVERY_LANGUAGE_SELLERS } from './langs'
import { __resetSavedForTests, askSaved, mayHaveSavedRow, savedRow, SAVED_TEXTS_PER_CALL, subscribeSaved } from './mt-saved'

// The saved translation of a new listing's text, for the twelve new languages: one cached-only request, fire and forget (owner, 2026-12-02).
type Body = { texts: string[]; target: string; cachedOnly?: boolean }
const calls: Body[] = []
let answer: (b: Body) => Promise<Response>
const ok = (translations: unknown) => new Response(JSON.stringify({ translations }), { status: 200 })

beforeEach(() => {
  vi.useFakeTimers()
  __resetSavedForTests()
  calls.length = 0
  answer = async (b) => ok(b.texts.map((t) => (t.startsWith('new') ? `${b.target}:${t}` : null)))
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    const b = JSON.parse(String(init.body)) as Body
    calls.push(b)
    return answer(b)
  }))
})
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })

describe('mt-saved', () => {
  it('⛔ asks for saved rows only, every text of the page in ONE request, each once, and tells its readers once', async () => {
    const seen = vi.fn()
    subscribeSaved(seen)
    for (const t of ['new 1', 'old 1', 'new 2', 'new 1']) askSaved(t, 'de')
    await vi.advanceTimersByTimeAsync(100)
    expect(calls).toEqual([{ texts: ['new 1', 'old 1', 'new 2'], target: 'de', cachedOnly: true }])
    expect([savedRow('new 1', 'de'), savedRow('old 1', 'de'), savedRow('new 1', 'pl')]).toEqual(['de:new 1', undefined, undefined])
    expect(seen).toHaveBeenCalledTimes(1)
  })

  it.each([
    ['a miss', async () => ok([null])],
    ['a 500', async () => new Response('{}', { status: 500 })],
    ['an answer of another shape', async () => ok(['a', 'b'])],
    ['not JSON', async () => new Response('<html>', { status: 200 })],
    ['a network failure', async () => { throw new Error('offline') }],
    ['no answer ever', () => new Promise<Response>(() => {})],
  ] as [string, (b: Body) => Promise<Response>][])('%s changes nothing and is never asked again: no retry, no timer', async (_n, a) => {
    answer = a
    askSaved('new 1', 'de')
    await vi.advanceTimersByTimeAsync(100)
    for (let i = 0; i < 5; i++) { askSaved('new 1', 'de'); await vi.advanceTimersByTimeAsync(10 * 60_000) }
    expect(calls).toHaveLength(1)
    expect(savedRow('new 1', 'de')).toBeUndefined()
    expect(vi.getTimerCount()).toBe(0)
  })

  it('a request that hangs holds nothing up: another language, and later cards, have their own', async () => {
    answer = () => new Promise<Response>(() => {})
    askSaved('new 1', 'de')
    await vi.advanceTimersByTimeAsync(100)
    answer = async (b) => ok(b.texts.map((t) => `${b.target}:${t}`))
    askSaved('new 1', 'pl'); askSaved('new 2', 'de')
    await vi.advanceTimersByTimeAsync(100)
    expect([savedRow('new 1', 'pl'), savedRow('new 2', 'de')]).toEqual(['pl:new 1', 'de:new 2'])
  })

  it('never more texts in a call than the endpoint takes', async () => {
    for (let i = 0; i < SAVED_TEXTS_PER_CALL + 1; i++) askSaved(`new ${i}`, 'de')
    await vi.advanceTimersByTimeAsync(100)
    expect(calls.map((c) => c.texts.length)).toEqual([200, 1])
  })

  it('a listing posted before the new languages asks for nothing', () => {
    expect(['2026-12-01T16:59:59.000Z', '2026-12-01T17:00:00.000Z', ''].map((at) => mayHaveSavedRow(at, 'a-shop'))).toEqual([false, true, false])
  })

  it("a shop translated into every language asks, whenever its listing was posted; a listing with no shop does not", () => {
    for (const id of EVERY_LANGUAGE_SELLERS) expect(mayHaveSavedRow('2026-11-22T09:00:00.000Z', id)).toBe(true)
    for (const id of [null, undefined, '', 'a-shop']) expect(mayHaveSavedRow('2026-11-22T09:00:00.000Z', id)).toBe(false)
  })
})
