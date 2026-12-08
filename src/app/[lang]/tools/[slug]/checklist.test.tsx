// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import vectors from '@/lib/tools/test-vectors.json'

/**
 * A GENERATED CHECKLIST, TICKED AS A READER TICKS IT: one tick a click (on the box or on its words), the count line and its
 * reset, a link that never ticks, the ticks kept in this browser by the tool's slug and each item's English, and a page that
 * works the same with storage blocked or holding junk.
 */
const lang = vi.hoisted(() => ({ value: 'en' as 'en' | 'vi' }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: lang.value, tr: (en: string, viText?: string) => (lang.value === 'vi' && viText ? viText : en) }),
}))
const { GeneratedToolChecklist, checklistStorageKey } = await import('./checklist')

const LIST = vectors.checklist.spec
const KEY = checklistStorageKey(LIST.slug)
const sections = LIST.sections.map((s) => ({ title: s.title, items: s.items.map((it) => ({ text: it.text, why: it.why, ...(it.link ? { href: it.link, linkLabel: { en: 'Matching listings', vi: 'Tin đăng phù hợp' } } : {}) })) }))
const ITEMS = LIST.sections.flatMap((s) => s.items)
const view = () => render(<GeneratedToolChecklist slug={LIST.slug} title={LIST.title} sections={sections} />)
// By its accessible name: a screen reader hears each box as its item's words.
const box = (name: string) => screen.getByRole('checkbox', { name })
const countLine = (c: HTMLElement) => c.querySelector('[aria-live="polite"]')!.textContent

// jsdom's own localStorage is not usable under this runner (adsense-slot.test.tsx): a plain in-memory one, per test.
const memory = () => {
  const map = new Map<string, string>()
  return { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => { map.set(k, String(v)) }, removeItem: (k: string) => { map.delete(k) } } as unknown as Storage
}
beforeEach(() => { lang.value = 'en'; vi.stubGlobal('localStorage', memory()) })
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

describe('a generated checklist', () => {
  it('one tick a click, on the box or on its words; the count follows, and Reset shows only once something is ticked', () => {
    const { container } = view()
    expect(countLine(container)).toBe(`0 of ${ITEMS.length} done`)
    expect(screen.queryByRole('button', { name: 'Reset' })).toBeNull()
    fireEvent.click(box(ITEMS[0].text.en))
    expect(box(ITEMS[0].text.en).getAttribute('aria-checked')).toBe('true')
    expect(countLine(container)).toBe(`1 of ${ITEMS.length} done`)
    fireEvent.click(screen.getByText(ITEMS[1].text.en))
    expect(box(ITEMS[1].text.en).getAttribute('aria-checked')).toBe('true')
    expect(countLine(container)).toBe(`2 of ${ITEMS.length} done`)
    fireEvent.click(box(ITEMS[0].text.en))
    expect(box(ITEMS[0].text.en).getAttribute('aria-checked')).toBe('false')
    expect(countLine(container)).toBe(`1 of ${ITEMS.length} done`)
    expect(screen.getByRole('button', { name: 'Reset' })).toBeTruthy()
  })

  it('each box is named by its item’s words and described by its why', () => {
    view()
    for (const it of ITEMS) expect(screen.getByRole('checkbox', { name: it.text.en, description: new RegExp(it.why.en.slice(0, 30)) })).toBeTruthy()
  })

  it('following an item’s link never ticks it', () => {
    const { container } = view()
    const linked = ITEMS.find((it) => it.link)!
    const a = screen.getByRole('link', { name: 'Matching listings' })
    expect(a.getAttribute('href')).toBe(linked.link)
    a.addEventListener('click', (e) => e.preventDefault())
    fireEvent.click(a)
    expect(box(linked.text.en).getAttribute('aria-checked')).toBe('false')
    expect(countLine(container)).toBe(`0 of ${ITEMS.length} done`)
  })

  it('keeps the ticks in this browser by slug and English, reads them back, and Reset clears them', async () => {
    const first = view()
    fireEvent.click(box(ITEMS[2].text.en))
    expect(JSON.parse(localStorage.getItem(KEY)!)).toEqual([ITEMS[2].text.en])
    first.unmount()
    // An item a rewrite removed is dropped on the way in.
    localStorage.setItem(KEY, JSON.stringify([ITEMS[2].text.en, 'An item no longer on the list', 7]))
    const { container } = view()
    await act(async () => {})
    expect(box(ITEMS[2].text.en).getAttribute('aria-checked')).toBe('true')
    expect(countLine(container)).toBe(`1 of ${ITEMS.length} done`)
    fireEvent.click(screen.getByRole('button', { name: 'Reset' }))
    expect(countLine(container)).toBe(`0 of ${ITEMS.length} done`)
    expect(localStorage.getItem(KEY)).toBeNull()
  })

  it('with storage blocked, or holding junk, it renders and ticks for the visit', async () => {
    localStorage.setItem(KEY, '{not json')
    const junk = view()
    await act(async () => {})
    expect(countLine(junk.container)).toBe(`0 of ${ITEMS.length} done`)
    junk.unmount()
    const blocked = () => { throw new Error('SecurityError') }
    vi.stubGlobal('localStorage', { getItem: blocked, setItem: blocked, removeItem: blocked })
    const { container } = view()
    await act(async () => {})
    fireEvent.click(box(ITEMS[0].text.en))
    expect(countLine(container)).toBe(`1 of ${ITEMS.length} done`)
  })

  it('speaks the page’s language', () => {
    lang.value = 'vi'
    const { container } = view()
    expect(countLine(container)).toBe(`Đã xong 0/${ITEMS.length}`)
    expect(screen.getByText(ITEMS[0].text.vi)).toBeTruthy()
    fireEvent.click(box(ITEMS[0].text.vi))
    expect(screen.getByRole('button', { name: 'Đặt lại' })).toBeTruthy()
  })
})
