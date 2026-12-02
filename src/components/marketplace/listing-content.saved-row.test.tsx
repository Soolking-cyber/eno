// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render, screen } from '@testing-library/react'

import { LanguageProvider, useLanguage } from '@/context/language-context'
import { __resetMtMissesForTests, trCache } from '@/lib/i18n/mt-client'
import { __resetSavedForTests } from '@/lib/i18n/mt-saved'
import { ListingDescription, LocalizedText, LocalizedTitle, LocalizedTitleHeading, useLocalized } from './listing-content'

/**
 * A reader of one of the twelve new languages sees the SAVED translation of a listing when there is one, and otherwise what they saw before
 * (owner, 2026-12-02: "also make sure translation picks up new languages for new listings").
 */
vi.mock('@/generated/ui-strings', () => ({ UI_STRINGS: [] }))
vi.mock('@/generated/ui-strings.services', () => ({ UI_STRINGS_SERVICES: [] }))

const NEW_VI = 'Cho thuê căn hộ 2 phòng ngủ tại Quận 7'
const NEW_EN = 'Two-bedroom apartment for rent in District 7'
const OLD_EN = 'Honda Vision for rent by the month'
const OLD_VI = 'Cho thuê xe Honda Vision theo tháng tại Quận 3'
const ROWS: Record<string, Record<string, string>> = {
  de: { [NEW_VI]: 'Zwei-Zimmer-Wohnung nahe Tây Thạnh, District 7', [NEW_EN]: 'Zwei-Zimmer-Wohnung in District 7 zu vermieten' },
  'zh-Hant': { [NEW_VI]: '第七郡兩房公寓出租' },
  ar: { [NEW_EN]: 'شقة بغرفتي نوم للإيجار في الحي 7' },
}
// Today's client translation: English for any of the twelve, Simplified Chinese for zh-Hant.
const LIVE: Record<string, Record<string, string>> = {
  en: { [NEW_VI]: NEW_EN, [OLD_VI]: 'Honda Vision for monthly rent in District 3' },
  'zh-Hans': { [NEW_VI]: '第七郡两房公寓出租', [OLD_VI]: '第三郡本田Vision按月出租', [OLD_EN]: '本田Vision按月出租' },
  ko: { [NEW_VI]: '7군 투룸 아파트 임대' },
}
type Body = { texts: string[]; target: string; cachedOnly?: boolean }
let calls: Body[] = []
let hold: Promise<void> | null = null
const saved = () => calls.filter((c) => c.cachedOnly)
const LISTING_TEXTS = new Set([NEW_VI, NEW_EN, OLD_EN, OLD_VI])
/** Requests that may translate a LISTING text (the note's own labels, "See original", are interface words and go their usual way). */
const live = () => calls.filter((c) => !c.cachedOnly && c.texts.some((t) => LISTING_TEXTS.has(t)))

let device = 'de-DE'
beforeEach(() => {
  calls = []
  hold = null
  trCache.clear()
  __resetSavedForTests()
  __resetMtMissesForTests()
  Object.defineProperty(navigator, 'languages', { configurable: true, get: () => [device] })
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {}, removeItem: () => {}, clear: () => {}, key: () => null, length: 0 })
  vi.stubGlobal('fetch', async (_u: string, init: RequestInit) => {
    const b = JSON.parse(String(init.body)) as Body
    calls.push(b)
    if (b.cachedOnly) {
      if (hold) await hold
      return new Response(JSON.stringify({ translations: b.texts.map((t) => ROWS[b.target]?.[t] ?? null) }), { status: 200 })
    }
    return new Response(JSON.stringify({ translations: b.texts.map((t) => LIVE[b.target]?.[t] ?? t) }), { status: 200 })
  })
})
afterEach(() => {
  cleanup()
  for (const c of document.cookie.split('; ')) document.cookie = `${c.split('=')[0]}=; max-age=0; path=/`
  Reflect.deleteProperty(navigator, 'languages')
  vi.unstubAllGlobals()
})
const settle = (ms = 250) => act(async () => { await new Promise((r) => setTimeout(r, ms)) })
async function show(lang: string, node: React.ReactNode) {
  device = lang
  const r = render(<LanguageProvider initialLang="en" initialViDict={{}}>{node}</LanguageProvider>)
  await settle()
  return r
}
function CardTitle({ text, i18n, fresh = true }: { text: string; i18n?: Record<string, string>; fresh?: boolean }) { return <h3>{useLocalized(text, null, i18n, 'title', fresh)}</h3> }
const h1 = () => screen.getByRole('heading', { level: 1 })
const line = () => document.querySelectorAll('[data-mt-reserve]').length
function heldRow() { let release = () => {}; hold = new Promise((r) => { release = r }); return () => release() }

describe('a new listing in one of the twelve new languages', () => {
  it('a German reader sees the saved German title and description, asked in one cached-only request', async () => {
    await show('de-DE', <><LocalizedTitleHeading title={NEW_VI} titleVi={null} fresh /><ListingDescription text={NEW_EN} vi={null} fresh /><CardTitle text={NEW_VI} /><LocalizedText text={OLD_EN} fresh /></>)
    expect(h1().textContent).toBe(ROWS.de[NEW_VI])
    expect(screen.getByRole('heading', { level: 3 }).textContent).toBe(ROWS.de[NEW_VI])
    expect(document.querySelector('.allow-select')!.textContent).toBe(ROWS.de[NEW_EN])
    expect(document.body.textContent).toContain(OLD_EN) // no row: the listing's own words
    expect(saved()).toEqual([{ texts: expect.arrayContaining([NEW_VI, NEW_EN, OLD_EN]), target: 'de', cachedOnly: true }])
    expect(saved()[0].texts).toHaveLength(3) // each text once
  })

  it('⛔ no listing text is ever sent to be translated INTO one of the twelve', async () => {
    for (const lang of ['de-DE', 'zh-TW', 'ar', 'fil', 'lo', 'my']) {
      await show(lang, <><LocalizedTitle title={OLD_VI} titleVi={null} fresh /><ListingDescription text={OLD_EN} vi={null} /></>)
      cleanup()
    }
    expect(live().map((c) => c.target).filter((t) => t !== 'en' && t !== 'zh-Hans')).toEqual([])
    expect(saved().length).toBeGreaterThan(5)
  })

  it('⛔ what the reader sees today is drawn at once and never waits for the row, which takes its place', async () => {
    const release = heldRow()
    await show('de-DE', <><LocalizedTitleHeading title={NEW_VI} titleVi={null} fresh /><p><LocalizedTitle title={NEW_EN} titleVi={null} fresh /></p></>)
    expect(h1().textContent).toBe(NEW_EN) // the live English of a Vietnamese title, as today
    expect(document.querySelector('p:not([class])')!.textContent).toBe(NEW_EN)
    release()
    await settle()
    expect(h1().textContent).toBe(ROWS.de[NEW_VI])
    expect(document.querySelector('p:not([class])')!.textContent).toBe(ROWS.de[NEW_EN])
  })

  it('a Traditional Chinese reader sees Simplified at once, then their own row where there is one', async () => {
    const release = heldRow()
    await show('zh-TW', <><LocalizedTitleHeading title={NEW_VI} titleVi={null} fresh /><h3><LocalizedTitle title={OLD_VI} titleVi={null} /></h3></>)
    expect(h1().textContent).toBe(LIVE['zh-Hans'][NEW_VI])
    expect(screen.getByRole('heading', { level: 3 }).textContent).toBe(LIVE['zh-Hans'][OLD_VI])
    release()
    await settle()
    expect(h1().textContent).toBe(ROWS['zh-Hant'][NEW_VI])
    expect(saved()).toEqual([{ texts: [NEW_VI], target: 'zh-Hant', cachedOnly: true }])
    expect(new Set(live().map((c) => c.target))).toEqual(new Set(['en', 'zh-Hans'])) // 'en': the first paint's, as today
  })

  it.each([
    ['a row comes', NEW_EN, 0],
    ['no row comes: the line stays, blank', OLD_EN, 2],
  ])('the "machine translated" line is held from the first render in the reader\'s language — %s', async (_n, text, left) => {
    const release = heldRow()
    await show('de-DE', <><LocalizedTitleHeading title={text} titleVi={null} fresh /><ListingDescription text={text} vi={null} fresh /></>)
    expect(line()).toBe(2)
    release()
    await settle()
    expect(line()).toBe(left)
    expect(screen.queryAllByRole('button')).toHaveLength(2 - left)
  })

  it('"See original" shows the author\'s text, marked with its own language, under the title and the description', async () => {
    await show('de-DE', <><LocalizedTitleHeading title={NEW_EN} titleVi={null} fresh /><ListingDescription text={NEW_EN} vi={null} fresh /></>)
    const body = document.querySelector('.allow-select')!
    expect([h1().querySelector('[lang]'), body.getAttribute('lang')]).toEqual([null, null]) // the saved row: the page's language
    for (const b of screen.getAllByRole('button')) await act(async () => { b.click() })
    expect([h1().textContent, body.textContent]).toEqual([NEW_EN, NEW_EN])
    expect([h1().querySelector('[lang]')!.getAttribute('lang'), body.getAttribute('lang')]).toEqual(['en', 'en'])
  })

  it('a saved German title with a Vietnamese name in it is not marked Vietnamese', async () => {
    const { container } = await show('de-DE', <LocalizedTitle title={NEW_VI} titleVi={null} fresh />)
    expect(container.textContent).toContain('Tây Thạnh')
    expect(container.querySelector('[lang="vi"]')).toBeNull()
  })

  it('a card the server sent the row with shows it and asks nothing; the same title elsewhere on the page agrees with it', async () => {
    await show('de-DE', <CardTitle text={NEW_EN} i18n={{ de: 'Vom Server' }} />)
    expect(screen.getByRole('heading', { level: 3 }).textContent).toBe('Vom Server')
    expect(calls).toEqual([])
    cleanup()
    await show('de-DE', <><LocalizedTitleHeading title={NEW_EN} titleVi={null} fresh /><CardTitle text={NEW_EN} fresh={false} /></>)
    expect(screen.getByRole('heading', { level: 3 }).textContent).toBe(ROWS.de[NEW_EN])
  })
})

describe('everything else for a reader of the twelve', () => {
  it('an older listing: today\'s text, no request, nothing held', async () => {
    await show('de-DE', <><LocalizedTitleHeading title={OLD_EN} titleVi={null} /><ListingDescription text={OLD_EN} vi={null} /><h3><LocalizedTitle title={OLD_VI} titleVi={null} /></h3></>)
    expect([h1().textContent, screen.getByRole('heading', { level: 3 }).textContent]).toEqual([OLD_EN, LIVE.en[OLD_VI]])
    expect([line(), saved().length]).toEqual([0, 0])
  })

  it('a teacher\'s card, whose name is never translated (it hands the hook nothing), asks for nothing', async () => {
    await show('de-DE', <CardTitle text="" />)
    expect(calls).toEqual([])
  })

  it('help posts and ads: no row is asked, nor one the page carries shown', async () => {
    function Ad() { return <p>{useLocalized(NEW_EN, null, { de: 'unchecked' })}</p> }
    function Help() { return <p>{useLocalized(NEW_EN, null, { de: 'unchecked' }, 'english')}</p> }
    await show('de-DE', <><Ad /><Help /></>)
    expect([...document.querySelectorAll('p')].map((p) => p.textContent)).toEqual([NEW_EN, NEW_EN])
    expect(saved()).toEqual([])
  })

  it('a change of language never shows the last one\'s text', async () => {
    const seen: string[] = []
    function Probe() {
      const { lang, setLang } = useLanguage()
      const out = useLocalized(OLD_VI)
      seen.push(`${lang}: ${out}`)
      return <><p>{out}</p>{(['de', 'zh-Hant'] as const).map((l) => <i key={l} id={l} onClick={() => setLang(l)} />)}</>
    }
    const pick = async (l: string) => { await act(async () => { document.getElementById(l)!.click() }); await settle() }
    await show('zh-TW', <Probe />)
    expect(document.querySelector('p')!.textContent).toBe(LIVE['zh-Hans'][OLD_VI])
    await pick('de')
    expect(document.querySelector('p')!.textContent).toBe(LIVE.en[OLD_VI])
    await pick('zh-Hant')
    expect(seen).not.toContain(`de: ${LIVE['zh-Hans'][OLD_VI]}`)
    expect(seen).not.toContain(`zh-Hant: ${LIVE.en[OLD_VI]}`)
  })
})

describe('⛔ every other reader: the same requests and the same text as before', () => {
  it.each([
    ['en-US', NEW_EN, [{ texts: [NEW_VI], target: 'en' }]],
    // …and the English variant's first paint, before the device language is read.
    ['ko-KR', LIVE.ko[NEW_VI], [{ texts: [NEW_VI], target: 'en' }, { texts: [NEW_VI], target: 'ko' }]],
  ])('%s', async (lang, text, expected) => {
    await show(lang, <><LocalizedTitle title={NEW_VI} titleVi={null} fresh /></>)
    expect(document.body.textContent).toBe(text)
    expect(calls.filter((c) => c.texts.includes(NEW_VI))).toEqual(expected)
    expect(saved()).toEqual([])
  })
  it('vi-VN: the titleVi, no request', async () => {
    Object.defineProperty(navigator, 'languages', { configurable: true, get: () => ['vi-VN'] })
    render(<LanguageProvider initialLang="vi" initialViDict={{}}><LocalizedTitle title={NEW_EN} titleVi={NEW_VI} fresh /></LanguageProvider>)
    await settle()
    expect(document.body.textContent).toBe(NEW_VI)
    expect(calls).toEqual([])
  })
})
