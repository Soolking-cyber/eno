// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render, screen } from '@testing-library/react'

/**
 * ⛔ THE `/vi` PILOT, PROVIDER HALF (SEO wave B, V3a — dormant until V5). With the pilot ON (the lists are
 * switched on here by a mock; the merged constants are empty), a piloted plain path is pinned to `en`
 * and its `/vi` twin to `vi`: the mount never reloads across them, whatever the visitor stored, and a
 * switch goes to the twin with `location.assign`. With the lists OFF (the merged state) nothing changes.
 */
const pilot = vi.hoisted(() => ({ on: true }))
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-pinned')>()
  // ON = what eno.vn ships: the pilot (`/`, `/c/furniture-appliances`) and the phase-1 families (2026-11-19).
  const lists = () => (pilot.on ? real.VI_PILOT_MARKETPLACE : { live: [], retired: [] })
  return {
    ...real,
    pinnedVariant: (p: string) => real.pinnedVariant(p, lists()),
    pinnedPair: (p: string) => real.pinnedPair(p, lists()),
    hasViTwin: (p: string) => real.hasViTwin(p, lists()),
    liveFolderOf: (l: string) => real.liveFolderOf(l, lists()),
    pathInLanguage: (p: string, l: string) => real.pathInLanguage(p, l, lists()),
  }
})
const { LanguageProvider, useLanguage } = await import('@/context/language-context')
type Language = import('@/context/language-context').Language

let setLangRef: ((l: Language) => void) | null = null
function Probe() {
  const { lang, setLang } = useLanguage()
  React.useEffect(() => { setLangRef = setLang })
  return <p data-testid="probe">{lang}</p>
}
const reload = vi.fn()
const assign = vi.fn()
const at = (pathname: string, search = '') =>
  Object.defineProperty(window, 'location', { configurable: true, value: { pathname, hostname: 'eno.vn', search, hash: '', reload, assign } })
const fake = (m: Record<string, string>) => ({ getItem: (k: string) => m[k] ?? null, setItem: (k: string, v: string) => { m[k] = v }, removeItem: (k: string) => { delete m[k] }, clear: () => { for (const k of Object.keys(m)) delete m[k] } })
let store: Record<string, string>

beforeEach(() => {
  pilot.on = true
  reload.mockReset(); assign.mockReset()
  store = {}
  Object.defineProperty(window, 'localStorage', { configurable: true, value: fake(store) })
  Object.defineProperty(window, 'sessionStorage', { configurable: true, value: fake({}) })
  Reflect.deleteProperty(document, 'cookie')
  document.cookie = 'lang=; path=/; max-age=0'
  document.cookie = 'lang-choice=; path=/; max-age=0'
  Object.defineProperty(navigator, 'languages', { configurable: true, get: () => ['en-US'] })
})
afterEach(() => { cleanup(); setLangRef = null })
const shown = () => screen.getByTestId('probe').textContent

describe('LanguageProvider under the /vi pilot (lists on)', () => {
  it('a stored Vietnamese choice on the plain piloted `/`: no reload, the state stays en, no cookie written', () => {
    at('/')
    store.lang = 'vi'
    render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
    expect(reload).not.toHaveBeenCalled()
    expect(assign).not.toHaveBeenCalled()
    expect(shown()).toBe('en')
    expect(document.cookie).not.toContain('lang=vi')
  })

  it('a Vietnamese device on /c/furniture-appliances: no reload, stays en', () => {
    at('/c/furniture-appliances')
    Object.defineProperty(navigator, 'languages', { configurable: true, get: () => ['vi-VN', 'vi'] })
    render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
    expect(reload).not.toHaveBeenCalled()
    expect(shown()).toBe('en')
  })

  it('an English choice on `/vi`: no reload, stays vi', () => {
    at('/vi')
    store.lang = 'en'
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider>)
    expect(reload).not.toHaveBeenCalled()
    expect(shown()).toBe('vi')
  })

  it('setLang round trip: vi on `/` goes to `/vi`, en on `/vi` comes back to `/`, query kept, choice stored', () => {
    at('/', '?utm_source=x')
    render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
    act(() => setLangRef!('vi'))
    expect(assign).toHaveBeenLastCalledWith('/vi?utm_source=x')
    expect(store.lang).toBe('vi')
    expect(document.cookie).toContain('lang=vi')
    expect(reload).not.toHaveBeenCalled()
    cleanup()
    at('/vi', '?utm_source=x')
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider>)
    act(() => setLangRef!('en'))
    expect(assign).toHaveBeenLastCalledWith('/?utm_source=x')
    expect(store.lang).toBe('en')
  })

  it("⛔ on a shop's own host, setLang('vi') on `/` reloads in place — never `/vi`, which the proxy 308s to the apex (gate 2026-10-18)", () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    try {
      Object.defineProperty(window, 'location', { configurable: true, value: { pathname: '/', hostname: 'apple.eno.vn', search: '', hash: '', reload, assign } })
      render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
      act(() => setLangRef!('vi'))
      expect(assign).not.toHaveBeenCalled()
      expect(reload).toHaveBeenCalledTimes(1)
      expect(store.lang).toBe('vi')
      expect(document.cookie).toContain('lang=vi')
    } finally {
      vi.unstubAllEnvs()
    }
  })

  it("…and with cookies blocked there it switches IN PLACE — never a dead tap (codex, gate 2026-10-18)", () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    Object.defineProperty(document, 'cookie', { configurable: true, get: () => '', set: () => {} })
    try {
      Object.defineProperty(window, 'location', { configurable: true, value: { pathname: '/', hostname: 'apple.eno.vn', search: '', hash: '', reload, assign } })
      render(<LanguageProvider initialLang="en" initialViDict={{}}><Probe /></LanguageProvider>)
      act(() => setLangRef!('vi'))
      expect(assign).not.toHaveBeenCalled()
      expect(reload).not.toHaveBeenCalled()
      expect(shown()).toBe('vi')
    } finally {
      vi.unstubAllEnvs()
      Reflect.deleteProperty(document, 'cookie')
    }
  })

  it('…while on the apex, with the app URL set, the same tap still goes to the twin', () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    try {
      at('/')
      render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
      act(() => setLangRef!('vi'))
      expect(assign).toHaveBeenCalledWith('/vi')
      expect(reload).not.toHaveBeenCalled()
    } finally {
      vi.unstubAllEnvs()
    }
  })

  it('setLang on `/vi/c/furniture-appliances` goes to the plain category', () => {
    at('/vi/c/furniture-appliances')
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider>)
    act(() => setLangRef!('en'))
    expect(assign).toHaveBeenCalledWith('/c/furniture-appliances')
  })

  it('a non-piloted page keeps reloading across variants as before — a family\'s plain path too (it negotiates, not V-a)', () => {
    at('/c/rentals')
    store.lang = 'vi'
    render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
    expect(reload).toHaveBeenCalledTimes(1)
    expect(assign).not.toHaveBeenCalled()
  })
})

/**
 * ⛔ D2 (owner, 2026-11-19): on a phase-1 family's plain page, choosing Tiếng Việt goes to its `/vi` address; on that
 * address choosing English (or a machine-translated language) goes back to the plain URL. The mount never crosses on
 * `/vi…` (pinned), and a page without a twin keeps the reload.
 */
describe('LanguageProvider on the phase-1 /vi families (D2)', () => {
  it('Tiếng Việt on plain /c/rentals → /vi/c/rentals, query kept, choice stored, no reload — from either rendered variant', () => {
    at('/c/rentals', '?sort=newest')
    render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
    act(() => setLangRef!('vi'))
    expect(assign).toHaveBeenLastCalledWith('/vi/c/rentals?sort=newest')
    expect(reload).not.toHaveBeenCalled()
    expect(store.lang).toBe('vi')
    expect(document.cookie).toContain('lang=vi')
    cleanup()
    at('/schools/awards/2026')
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider>)
    act(() => setLangRef!('vi'))
    expect(assign).toHaveBeenLastCalledWith('/vi/schools/awards/2026')
  })

  it('English on /vi/c/rentals/binh-thanh → the plain URL; Korean → its folder', () => {
    at('/vi/c/rentals/binh-thanh', '?x=1')
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider>)
    act(() => setLangRef!('en'))
    expect(assign).toHaveBeenLastCalledWith('/c/rentals/binh-thanh?x=1')
    act(() => setLangRef!('ko'))
    expect(assign).toHaveBeenLastCalledWith('/ko/c/rentals/binh-thanh?x=1')
    expect(reload).not.toHaveBeenCalled()
  })

  it('a stored English choice on /vi/help: no reload, stays vi (the twin is pinned)', () => {
    at('/vi/help')
    store.lang = 'en'
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider>)
    expect(reload).not.toHaveBeenCalled()
    expect(assign).not.toHaveBeenCalled()
    expect(shown()).toBe('vi')
  })

  it('a page without a twin (an app or form page) keeps the reload: /schools/suggest, /about', () => {
    for (const p of ['/schools/suggest', '/about']) {
      // a fresh visitor each time: the first choice is stored, and a stored vi would reload the second mount
      reload.mockReset()
      for (const k of Object.keys(store)) delete store[k]
      document.cookie = 'lang=; path=/; max-age=0'
      at(p)
      render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
      act(() => setLangRef!('vi'))
      expect(assign, p).not.toHaveBeenCalled()
      expect(reload, p).toHaveBeenCalledTimes(1)
      cleanup()
    }
  })

  it("on a shop's own host the family choice reloads in place — never a `/vi…` the proxy would bounce to the apex", () => {
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
    try {
      Object.defineProperty(window, 'location', { configurable: true, value: { pathname: '/c/rentals', hostname: 'apple.eno.vn', search: '', hash: '', reload, assign } })
      render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
      act(() => setLangRef!('vi'))
      expect(assign).not.toHaveBeenCalled()
      expect(reload).toHaveBeenCalledTimes(1)
    } finally {
      vi.unstubAllEnvs()
    }
  })
})

describe('LanguageProvider with the lists off (the merged state)', () => {
  it('`/` negotiates exactly as before: a stored vi reloads into the vi variant', () => {
    pilot.on = false
    at('/')
    store.lang = 'vi'
    render(<LanguageProvider initialLang="en"><Probe /></LanguageProvider>)
    expect(reload).toHaveBeenCalledTimes(1)
    expect(assign).not.toHaveBeenCalled()
  })
})

describe('a pick goes to the address of this page in that language (owner, 2026-12-28)', () => {
  const ORIGIN = 'https://eno.vn'
  const head = (set: Record<string, string>) => {
    for (const [hreflang, path] of Object.entries(set)) {
      const link = document.createElement('link')
      link.rel = 'alternate'; link.setAttribute('hreflang', hreflang); link.href = ORIGIN + path
      document.head.append(link)
    }
  }
  afterEach(() => { for (const l of document.head.querySelectorAll('link[rel="alternate"]')) l.remove() })
  const pick = (from: string, page: Language, to: Language, search = '') => {
    at(from, search)
    render(<LanguageProvider initialLang={page} initialViDict={{}}><Probe /></LanguageProvider>)
    act(() => setLangRef!(to))
    expect(store.lang).toBe(to)
    return assign.mock.calls.at(-1)?.[0]
  }

  it.each([
    ['/listings/cmx1', 'en', 'vi', '/vi/listings/cmx1'],
    ['/listings/cmx1', 'en', 'ko', '/ko/listings/cmx1'],
    ['/listings/cmx1', 'en', 'zh-Hans', '/zh-hans/listings/cmx1'],
    ['/listings/cmx1', 'vi', 'ko', '/ko/listings/cmx1'],
    ['/vi/listings/cmx1', 'vi', 'ko', '/ko/listings/cmx1'],
    ['/vi/listings/cmx1', 'vi', 'en', '/listings/cmx1'],
    ['/ko/listings/cmx1', 'ko', 'vi', '/vi/listings/cmx1'],
    ['/ko/listings/cmx1', 'ko', 'en', '/listings/cmx1'],
    ['/ko/listings/cmx1', 'ko', 'ar', '/ar/listings/cmx1'],
  ] as const)('a listing: %s (%s) to %s', (from, page, to, want) => {
    expect(pick(from, page, to, '?a=1')).toBe(`${want}?a=1`)
  })

  const GUIDE = { vi: '/huong-dan/mau', en: '/guides/colors', ko: '/ko/guides/colors', tl: '/fil/guides/colors', 'x-default': '/guides/colors' }
  it.each([
    ['/guides/colors', 'en', 'vi', '/huong-dan/mau'],
    ['/ko/guides/colors', 'ko', 'vi', '/huong-dan/mau'],
    ['/huong-dan/mau', 'vi', 'en', '/guides/colors'],
    ['/huong-dan/mau', 'vi', 'ko', '/ko/guides/colors'],
    ['/huong-dan/mau', 'vi', 'fil', '/fil/guides/colors'],
  ] as const)("a guide goes where its head says: %s (%s) to %s", (from, page, to, want) => {
    head(GUIDE)
    expect(pick(from, page, to)).toBe(want)
  })

  it("⛔ a head that does not name this page is the previous page's, and is not followed", () => {
    head(GUIDE)
    expect(pick('/listings/cmx1', 'en', 'vi')).toBe('/vi/listings/cmx1')
  })

  it('a page with no address in the language stays where it is', () => {
    expect(pick('/sellers/x', 'en', 'vi')).toBeUndefined()
    expect(reload).toHaveBeenCalledTimes(1)
  })
})
