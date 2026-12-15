// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render, screen } from '@testing-library/react'
import { PathnameContext } from 'next/dist/shared/lib/hooks-client-context.shared-runtime'

/** P04 (2026-12-15): a Vietnamese list, then an item — the item stays Vietnamese on a phone set to English (src/lib/lang-journey.ts). */
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-pinned')>()
  const on = real.VI_PILOT_MARKETPLACE
  return { ...real, liveFolderOf: (x: string) => real.liveFolderOf(x, on), pinnedVariant: (p: string) => real.pinnedVariant(p, on), pinnedPair: (p: string) => real.pinnedPair(p, on), hasViTwin: (p: string) => real.hasViTwin(p, on) }
})
const { LanguageProvider, useLanguage } = await import('@/context/language-context')
const { journeyAt } = await import('@/lib/lang-journey')
type Language = import('@/context/language-context').Language

let setLangRef: (l: Language) => void = () => {}
function Probe() { const { lang, setLang } = useLanguage(); React.useEffect(() => { setLangRef = setLang }); return <p data-testid="probe">{lang}</p> }
const reload = vi.fn()
const at = (pathname: string) => Object.defineProperty(window, 'location', { configurable: true, value: { pathname, hostname: 'eno.vn', search: '', hash: '', reload, assign: vi.fn() } })
let store: Record<string, string>
const fake = (m: Record<string, string>) => ({ getItem: (k: string) => m[k] ?? null, setItem: (k: string, v: string) => { m[k] = v }, removeItem: (k: string) => { delete m[k] }, clear: () => {}, key: () => null, length: 0 })
const cookies = () => Object.fromEntries(document.cookie.split('; ').filter(Boolean).map((c) => c.split('=')))
/** One hard page load: what the server rendered, at that address. */
const load = async (path: string, initialLang: Language) => { cleanup(); at(path); let r!: ReturnType<typeof render>; await act(async () => { r = render(<PathnameContext.Provider value={path}><LanguageProvider initialLang={initialLang} initialViDict={{}}><Probe /></LanguageProvider></PathnameContext.Provider>) }); return r }

beforeEach(() => {
  reload.mockReset(); store = {}
  Object.defineProperty(window, 'localStorage', { configurable: true, value: fake(store) })
  Object.defineProperty(window, 'sessionStorage', { configurable: true, value: fake({}) })
  for (const c of ['lang', 'lang-choice', 'lang-journey']) document.cookie = `${c}=; path=/; max-age=0`
  Object.defineProperty(navigator, 'languages', { configurable: true, get: () => ['en-US'] })
})
afterEach(() => cleanup())

describe('journeyAt — what an address says about its language', () => {
  it.each([['/vi', 'vi'], ['/vi/c/rentals/ho-chi-minh-city', 'vi'], ['/huong-dan/dien-thoai-gia-re-nhat-viet-nam', 'vi'], ['/gia/apple-iphone-13', 'vi'], ['/ko', 'ko'], ['/ru/guides/x', 'ru'], ['/', 'end'], ['/guides/x', 'end'], ['/listings/abc', null], ['/messages', null]])('%s → %s', (p, want) => { expect(journeyAt(p)).toBe(want) })
})

describe('a reader with no chosen language, on a phone set to English', () => {
  it('a Vietnamese list makes the next listing Vietnamese, without a reload', async () => {
    await load('/vi', 'vi')
    expect(cookies()).toMatchObject({ lang: 'vi', 'lang-journey': 'vi' })
    await load('/listings/abc', 'vi') // the server read the cookie
    expect(screen.getByTestId('probe').textContent).toBe('vi')
    expect(reload).not.toHaveBeenCalled()
    expect(cookies().lang).toBe('vi')
  })
  it('a soft navigation from a guide to the list carries it too', async () => {
    const r = await load('/guides/x', 'en')
    expect(cookies()['lang-journey']).toBeUndefined()
    at('/vi/c/electronics')
    await act(async () => r.rerender(<PathnameContext.Provider value="/vi/c/electronics"><LanguageProvider initialLang="vi" initialViDict={{}}><Probe /></LanguageProvider></PathnameContext.Provider>))
    expect(cookies()).toMatchObject({ lang: 'vi', 'lang-journey': 'vi' })
  })
  it('a card tapped in a language folder opens in that language at once (review, 2026-12-15: it was English until a reload)', async () => {
    const r = await load('/ko/c/rentals', 'ko')
    expect(cookies()).toMatchObject({ lang: 'ko', 'lang-journey': 'ko' })
    at('/listings/abc')
    await act(async () => r.rerender(<PathnameContext.Provider value="/listings/abc"><LanguageProvider initialLang="en" initialViDict={{}}><Probe /></LanguageProvider></PathnameContext.Provider>))
    expect(screen.getByTestId('probe').textContent).toBe('ko')
  })
  it('…but a tap from there to a page pinned to English is English', async () => {
    const r = await load('/ko/c/rentals', 'ko')
    at('/guides/x')
    await act(async () => r.rerender(<PathnameContext.Provider value="/guides/x"><LanguageProvider initialLang="en" initialViDict={{}}><Probe /></LanguageProvider></PathnameContext.Provider>))
    expect(screen.getByTestId('probe').textContent).toBe('en')
    expect(cookies()['lang-journey']).toBeUndefined()
  })
  it('…and from that listing to an English page, English at once too (second review: it stayed Korean until a reload)', async () => {
    const r = await load('/ko/c/rentals', 'ko')
    const go = async (path: string) => { at(path); await act(async () => r.rerender(<PathnameContext.Provider value={path}><LanguageProvider initialLang="en" initialViDict={{}}><Probe /></LanguageProvider></PathnameContext.Provider>)) }
    await go('/listings/abc')
    expect(screen.getByTestId('probe').textContent).toBe('ko')
    await go('/price/apple-iphone-13')
    expect(screen.getByTestId('probe').textContent).toBe('en')
    expect(cookies().lang).toBe('en'); expect(cookies()['lang-journey']).toBeUndefined()
  })
  it('an English address ends it, and the listing after it is English again', async () => {
    await load('/vi', 'vi'); await load('/guides/x', 'en')
    expect(cookies().lang).toBe('en'); expect(cookies()['lang-journey']).toBeUndefined()
    await load('/listings/abc', 'en')
    expect(screen.getByTestId('probe').textContent).toBe('en'); expect(reload).not.toHaveBeenCalled()
  })
  it('a listing opened on its own is in the device\'s language, as before', async () => {
    await load('/listings/abc', 'en')
    expect(cookies().lang).toBe('en'); expect(cookies()['lang-journey']).toBeUndefined()
  })
})

describe('a choice always wins', () => {
  it('English picked before: a Vietnamese list writes nothing', async () => {
    store.lang = 'en'
    await load('/vi', 'vi')
    expect(cookies().lang).toBeUndefined(); expect(cookies()['lang-journey']).toBeUndefined()
  })
  it('picking a language on the listing ends the journey', async () => {
    await load('/vi', 'vi'); await load('/listings/abc', 'vi')
    act(() => setLangRef('en'))
    expect(cookies()['lang-journey']).toBeUndefined(); expect(cookies().lang).toBe('en')
  })
})

it('a Vietnamese phone on a Vietnamese list needs no journey', async () => {
  Object.defineProperty(navigator, 'languages', { configurable: true, get: () => ['vi-VN'] })
  await load('/vi', 'vi')
  expect(cookies()['lang-journey']).toBeUndefined(); expect(cookies().lang).toBe('vi')
})
