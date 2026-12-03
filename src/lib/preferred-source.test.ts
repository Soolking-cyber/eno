// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const track = vi.hoisted(() => vi.fn())
vi.mock('./analytics', () => ({ trackGoogleFavorite: track }))
const open = vi.hoisted(() => vi.fn(async (_o: { url: string }) => {}))
vi.mock('@capacitor/browser', () => ({ Browser: { open } }))

const mem = () => {
  const map = new Map<string, string>()
  return { map, getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => { map.set(k, String(v)) }, removeItem: (k: string) => { map.delete(k) } }
}
let local: ReturnType<typeof mem>, session: ReturnType<typeof mem>
let added: Array<[string, EventListenerOrEventListenerObject]>

beforeEach(() => {
  vi.resetModules()
  track.mockReset()
  open.mockClear()
  local = mem(); session = mem()
  vi.stubGlobal('localStorage', local)
  vi.stubGlobal('sessionStorage', session)
  delete window.PREFERRED_SOURCE
  document.head.querySelectorAll('script[src*="news.google.com"]').forEach((s) => s.remove())
  document.documentElement.classList.remove('no-ads')
  window.location.hash = ''
  added = []
  const real = window.addEventListener.bind(window)
  vi.spyOn(window, 'addEventListener').mockImplementation(((t: string, l: EventListenerOrEventListenerObject, o?: AddEventListenerOptions) => { added.push([t, l]); real(t, l, o) }) as typeof window.addEventListener)
})
afterEach(() => {
  vi.restoreAllMocks()
  for (const [t, l] of added) window.removeEventListener(t, l)
  vi.unstubAllGlobals()
})

type Api = { init: () => void; addPreferredSource: () => void }
/** Google's library "loads": it calls every queued callback with its api, as publisher.js does. */
const libraryLoads = (api: Api) => { for (const f of window.PREFERRED_SOURCE as unknown as Array<(a: Api) => void>) f(api) }
const result = (status: unknown, over: Record<string, unknown> = {}) => ({ sentinel: '__ACTIVITIES__', cmd: 'result', payload: { code: 'ok', data: ['AddPreferredSourceResponse', status, 'eno.vn'] }, ...over })
const says = (data: unknown, origin = 'https://news.google.com') => window.dispatchEvent(new MessageEvent('message', { origin, data }))
async function tapped() {
  const m = await import('./preferred-source')
  m.preloadPreferredSource()
  libraryLoads({ init: vi.fn(), addPreferredSource: vi.fn() })
  expect(m.askFavorite()).toBe(true)
  return m
}
const removed = () => local.getItem('eno:noads')

describe("Google's library", () => {
  it('loads once, in MANUAL mode (Google reads the attribute on the script tag), from news.google.com', async () => {
    const { preloadPreferredSource } = await import('./preferred-source')
    preloadPreferredSource()
    preloadPreferredSource()
    const tags = document.head.querySelectorAll<HTMLScriptElement>('script[src="https://news.google.com/swg/js/v1/publisher.js"]')
    expect(tags).toHaveLength(1)
    expect(tags[0].getAttribute('preferred-sources-control')).toBe('manual')
    expect(tags[0].async).toBe(true)
  })
  it('not ready: false, so the button opens /google-favorites; ready: Google\'s own confirmation, inside the tap', async () => {
    const { preloadPreferredSource, askFavorite } = await import('./preferred-source')
    expect(askFavorite()).toBe(false)
    preloadPreferredSource()
    expect(askFavorite()).toBe(false)
    const api = { init: vi.fn(), addPreferredSource: vi.fn() }
    libraryLoads(api)
    expect(api.init).not.toHaveBeenCalled() // nothing of Google's runs until the tap
    expect(askFavorite()).toBe(true)
    expect(api.addPreferredSource).toHaveBeenCalledTimes(1)
  })
  it('says when it is ready, at once if it already is', async () => {
    const { preloadPreferredSource, onFavoriteReady } = await import('./preferred-source')
    const early = vi.fn(), late = vi.fn()
    onFavoriteReady(early)
    preloadPreferredSource()
    expect(early).not.toHaveBeenCalled()
    libraryLoads({ init: vi.fn(), addPreferredSource: vi.fn() })
    onFavoriteReady(late)
    expect([early.mock.calls.length, late.mock.calls.length]).toEqual([1, 1])
  })
  it('a library that throws falls back (false), never breaks the tap', async () => {
    const { preloadPreferredSource, askFavorite } = await import('./preferred-source')
    preloadPreferredSource()
    libraryLoads({ init: () => {}, addPreferredSource: () => { throw new Error('blocked') } })
    expect(askFavorite()).toBe(false)
  })
})

describe('⛔ the ads go only when Google says eno.vn is in the favorites (owner, 2026-12-03)', () => {
  it('the tap alone, and a closed popup, remove nothing', async () => {
    await tapped()
    says({ sentinel: '__ACTIVITIES__', cmd: 'connect' })
    says({ sentinel: '__ACTIVITIES__', cmd: 'ready' })
    expect(removed()).toBeNull()
    expect(document.documentElement.classList.contains('no-ads')).toBe(false)
    expect(track).not.toHaveBeenCalled()
  })
  it.each([[3, 'added'], [1, 'already']])('status %s (%s): the ads go, on this page and the next', async (status, name) => {
    await tapped()
    says(result(status))
    expect(removed()).toBe('2')
    expect(document.documentElement.classList.contains('no-ads')).toBe(true)
    expect(track).toHaveBeenCalledWith(name)
  })
  it('status 2 (not possible for this account): they stay, and the page can say so', async () => {
    const m = await tapped()
    const heard = vi.fn()
    m.onFavoriteAnswer(heard)
    says(result(2))
    expect(removed()).toBeNull()
    expect(heard).toHaveBeenCalledWith('ineligible')
  })
  it('only Google\'s own answer, and only after a tap on this page', async () => {
    const m = await import('./preferred-source')
    m.preloadPreferredSource()
    libraryLoads({ init: vi.fn(), addPreferredSource: vi.fn() })
    says(result(3)) // no tap
    expect(removed()).toBeNull()
    m.askFavorite()
    says(result(3), 'https://evil.example')
    says(result(3, { cmd: 'msg' }))
    says(result(3, { payload: { code: 'failed', data: ['AddPreferredSourceResponse', 3] } }))
    says(result(3, { payload: { code: 'ok', data: ['OtherResponse', 3] } }))
    for (const s of [0, 4, '3', null]) says(result(s))
    says('result')
    says(null)
    expect(removed()).toBeNull()
    says(result(3))
    expect(removed()).toBe('2')
  })
  it('a "1" of before 2026-12-03, which nobody confirmed, no longer counts', async () => {
    local.setItem('eno:noads', '1')
    document.documentElement.classList.add('no-ads') // a page cached with the old head script
    const { adsRemoved } = await import('./adsense')
    expect(adsRemoved()).toBe(false)
    expect(document.documentElement.classList.contains('no-ads')).toBe(false)
  })
})

describe('a blocked popup: the whole tab goes to Google and comes back with the answer in the hash', () => {
  const hash = (status: number, over: Record<string, unknown> = {}) => `#__WA_RES__=${encodeURIComponent(JSON.stringify({ requestId: 'addPreferredSource', code: 'ok', data: ['AddPreferredSourceResponse', status, 'eno.vn'], ...over }))}`
  const from = (referrer: string) => vi.spyOn(document, 'referrer', 'get').mockReturnValue(referrer)
  it('taken once, after a tap in this tab, from Google', async () => {
    session.setItem('eno:fav-asked', String(Date.now() - 60_000))
    from('https://news.google.com/')
    window.location.hash = hash(3)
    ;(await import('./preferred-source')).takeRedirectAnswer()
    expect(removed()).toBe('2')
    expect(session.getItem('eno:fav-asked')).toBeNull()
  })
  it.each([
    ['no tap in this tab', 'https://news.google.com/', 0, hash(3)],
    ['an old tap', 'https://news.google.com/', 31 * 60_000, hash(3)],
    ['a link from somewhere else', 'https://google.com.evil.example/', 60_000, hash(3)],
    ['no referrer', '', 60_000, hash(3)],
    ['not possible for this account', 'https://news.google.com/', 60_000, hash(2)],
    ['another request', 'https://news.google.com/', 60_000, hash(3, { requestId: 'other' })],
    ['not JSON', 'https://news.google.com/', 60_000, '#__WA_RES__=x'],
  ])('%s: the ads stay', async (_n, referrer, age, h) => {
    if (age) session.setItem('eno:fav-asked', String(Date.now() - age))
    from(referrer)
    window.location.hash = h
    ;(await import('./preferred-source')).takeRedirectAnswer()
    expect(removed()).toBeNull()
  })
})

describe('the apps: the page in the in-app browser, and a one-time code to come back with', () => {
  it('opens /google-favorites in the in-app browser, the code in the fragment only', async () => {
    const m = await import('./preferred-source')
    await m.askFavoriteInApp()
    const url = new URL(open.mock.calls[0][0].url)
    expect(url.pathname + url.search).toBe('/google-favorites')
    expect(url.hash).toBe(`#app=${session.getItem('eno:fav-code')}`)
    expect(removed()).toBeNull()
  })
  it('its own code coming back removes the ads, once', async () => {
    const m = await import('./preferred-source')
    await m.askFavoriteInApp()
    const link = m.favoriteAppLink(session.getItem('eno:fav-code')!)
    expect(m.favoriteFromDeepLink(link)).toBe(true)
    expect(removed()).toBe('2')
    expect(session.getItem('eno:fav-code')).toBeNull()
  })
  it('⛔ any other code, or none asked for, changes nothing; another link is not ours', async () => {
    const m = await import('./preferred-source')
    expect(m.favoriteFromDeepLink('enovn://favorite-added?code=null')).toBe(true)
    await m.askFavoriteInApp()
    expect(m.favoriteFromDeepLink('enovn://favorite-added?code=x')).toBe(true)
    expect(m.favoriteFromDeepLink('enovn://favorite-added')).toBe(true)
    expect(m.favoriteFromDeepLink('https://eno.vn/google-favorites')).toBe(false)
    expect(m.favoriteFromDeepLink('enovn://open?path=/')).toBe(false)
    expect(removed()).toBeNull()
  })
  it('the page takes the code out of its address at once, and keeps it for a reload', async () => {
    const code = '0b6f7a1e3c5d4e8f9a101b2c3d4e5f60'
    window.location.hash = `#app=${code}`
    const m = await import('./preferred-source')
    expect(m.takeAppCode()).toBe(code)
    expect(location.hash).toBe('')
    expect(m.takeAppCode()).toBe(code)
  })
})

describe('another tab\'s yes (the favorites page) reaches this one', () => {
  it('on a storage event, and not for anything else', async () => {
    const { adsRemoved, watchNoAds } = await import('./adsense')
    expect(adsRemoved()).toBe(false)
    const off = watchNoAds()
    window.dispatchEvent(new Event('storage'))
    expect(document.documentElement.classList.contains('no-ads')).toBe(false)
    local.setItem('eno:noads', '2')
    window.dispatchEvent(new Event('storage'))
    expect(adsRemoved()).toBe(true)
    expect(document.documentElement.classList.contains('no-ads')).toBe(true)
    off()
  })
})
