// @vitest-environment jsdom
/**
 * /c/jobs "By city" (rentals-11): one chip per province with its count, built from `Listing.city`, and a
 * tap that opens the jobs explorer already filtered to that province (the explorer's own consume-once
 * area hand-off — it has no `province` URL param).
 */
import React from 'react'
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

let LANG = 'en'
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: LANG, tr: (en: string, vi?: string) => (LANG === 'vi' && vi != null ? vi : en) }),
}))
vi.mock('next/link', () => ({
  default: ({ href, children, prefetch: _p, ...rest }: { href: string; children: React.ReactNode; prefetch?: boolean }) => <a href={href} {...rest}>{children}</a>,
}))
// vitest runs as the SERVICES edition, where the `/vi` pilot is off; put the marketplace's lists in front.
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const m = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...m, localizedHref: (href: string, variant: string) => m.localizedHref(href, variant, { live: m.VI_PREFIX_PATHS, retired: [] }) }
})

import vnUnits from '@/data/vn-units.json'
import { jobPlaceEn } from '@/lib/city-short'
import { JOB_CITY_CHIPS, jobCityChips, jobCityOf } from './job-cities'
import { JobCityChips } from './job-city-chips'
import { ListPayFilterContext } from '@/components/marketplace/list-pay-filter'

describe('jobCityChips — city groups to province chips', () => {
  it('merges the spellings of one place, keeps the filter\'s vn-units names, and orders by count', () => {
    const chips = jobCityChips([
      { city: 'Hà Nội', count: 4 },
      { city: 'Hồ Chí Minh', count: 9 },
      { city: 'Ha Noi', count: 2 }, // an English-typed row: the same province
      { city: 'Khánh Hòa', count: 1 }, // vn-units may spell it Hoà or Hòa — one place either way
      { city: 'Nowhere Town', count: 7 }, // not a province: dropped, never guessed
      { city: null, count: 3 },
    ])
    expect(chips.map((c) => [c.geo.code, c.count])).toEqual([['79', 9], ['01', 6], ['56', 1]])
    const hcm = chips[0]
    expect(hcm.geo).toEqual({ code: '79', name: 'Hồ Chí Minh', nameEn: 'Ho Chi Minh' })
    expect(hcm.label).toEqual({ en: 'Ho Chi Minh City', vi: 'Hồ Chí Minh' })
    expect(chips[1].label).toEqual({ en: 'Hanoi', vi: 'Hà Nội' })
  })

  it('caps the row', () => {
    const many = ['Hồ Chí Minh', 'Hà Nội', 'Đà Nẵng', 'Hải Phòng', 'Cần Thơ', 'Huế', 'Lâm Đồng', 'Gia Lai', 'Nghệ An', 'Đồng Nai']
    expect(jobCityChips(many.map((city, i) => ({ city, count: 20 - i })))).toHaveLength(JOB_CITY_CHIPS)
  })
})

describe('JobCityChips — "Theo tỉnh/thành / By city"', () => {
  const cities = jobCityChips([{ city: 'Hồ Chí Minh', count: 9 }, { city: 'Hà Nội', count: 6 }])

  beforeEach(() => { sessionStorage.clear(); LANG = 'en' })
  afterEach(cleanup)

  it('Vietnamese: the /vi jobs explorer, the label and the counts', () => {
    LANG = 'vi'
    render(<JobCityChips cities={cities} />)
    const group = screen.getByRole('group', { name: 'Theo tỉnh/thành:' })
    expect(within(group).getAllByRole('link')).toHaveLength(2)
    const hn = screen.getByRole('link', { name: /Hà Nội/ })
    expect(hn.className).toMatch(/\brounded-full\b/) // chipVariants on a <Link> — the canon's navigating chip
    expect(hn.getAttribute('href')).toBe('/vi?category=jobs')
    expect(hn.getAttribute('rel')).toBe('nofollow')
    expect(hn.textContent).toContain('6')
  })

  it('a tap leaves the province for the explorer to apply on mount — the shape header.tsx writes', () => {
    render(<JobCityChips cities={cities} />)
    const hcm = screen.getByRole('link', { name: /Ho Chi Minh City/ })
    expect(hcm.getAttribute('href')).toBe('/?category=jobs')
    fireEvent.click(hcm)
    expect(JSON.parse(sessionStorage.getItem('eno:pending-area')!)).toEqual({
      province: { code: '79', name: 'Hồ Chí Minh', nameEn: 'Ho Chi Minh' }, ward: null, nearby: null,
    })
  })

  it('a modified click (new tab) leaves nothing behind in this tab', () => {
    render(<JobCityChips cities={cities} />)
    fireEvent.click(screen.getByRole('link', { name: /Hanoi/ }), { metaKey: true })
    fireEvent.click(screen.getByRole('link', { name: /Hanoi/ }), { ctrlKey: true })
    expect(sessionStorage.getItem('eno:pending-area')).toBeNull()
  })

  it('with the page\'s count, the row opens on "All N": this page, in the applied look (the selected grey, owner 2026-11-17 "Grey everywhere"), not a link (2026-11-06 audit)', () => {
    render(<JobCityChips cities={cities} total={15} />)
    const group = screen.getByRole('group', { name: 'By city:' })
    expect(within(group).getAllByRole('link')).toHaveLength(2)
    const all = group.querySelector('[aria-current="page"]')!
    expect(all.tagName).toBe('SPAN')
    expect(all.textContent).toBe('All15')
    // The selected grey with an ink label, the applied look since 2026-11-17 (owner: "Grey everywhere" — the ink fill from 11-14).
    expect(all.className.split(' ')).toEqual(expect.arrayContaining(['pill-on', 'bg-line-strong', 'text-foreground']))
    expect(all.className).not.toMatch(/(^|\s)(hover:)?(bg-foreground|text-background)\b/)
    // Right after the label, ahead of every city.
    expect(group.children[1]).toBe(all)
  })

  it('without it, the cities alone (nothing in the applied look)', () => {
    render(<JobCityChips cities={cities} />)
    expect(screen.getByRole('group', { name: 'By city:' }).querySelector('[aria-current]')).toBeNull()
  })
})

/**
 * ⛔ THE PHONE COPY (owner-approved 2026-11-14, cook r06 jobs — `variant="phone"`, under /c/jobs' heading line): the browse
 * chips in one swipe row that bleeds to the screen edges (the chip the edge clips is the cue); "By city:" is the group's name only (sr-only); the tap is
 * the row's hand-off, unchanged.
 */
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} }

it('a job card spells every province as its button does (hub question 73)', () => {
  for (const u of vnUnits as { name: string; nameEn: string }[]) for (const stored of [u.name, u.nameEn]) expect(jobPlaceEn(stored)).toBe(jobCityOf(stored)!.label.en)
})

describe('JobCityChips variant="phone"', () => {
  const cities = jobCityChips([{ city: 'Hồ Chí Minh', count: 9 }, { city: 'Hà Nội', count: 6 }])
  beforeEach(() => { sessionStorage.clear(); LANG = 'en' })
  afterEach(cleanup)

  it('the label names the group for a screen reader and prints nothing', () => {
    render(<JobCityChips cities={cities} total={54} variant="phone" />)
    const group = screen.getByRole('group', { name: 'By city:' })
    const label = document.getElementById(group.getAttribute('aria-labelledby')!)!
    expect(label.className).toBe('sr-only')
  })

  it('the browse chips: white with a line-strong ring, "All N" in the selected grey (owner 2026-11-17, "Grey everywhere"), the counts regular', () => {
    render(<JobCityChips cities={cities} total={54} variant="phone" />)
    const group = screen.getByRole('group')
    const all = group.querySelector('[aria-current="page"]')!
    expect(all.className.split(' ')).toEqual(expect.arrayContaining(['pill-on', 'bg-line-strong', 'text-foreground', 'min-h-9', 'rounded-full', 'text-sm', 'font-bold']))
    expect(all.className).not.toMatch(/(^|\s)(hover:)?(bg-foreground|text-background)\b/)
    for (const a of within(group).getAllByRole('link')) {
      expect(a.className.split(' ')).toEqual(expect.arrayContaining(['border', 'border-line-strong', 'bg-background', 'text-foreground', 'tap-44', 'shrink-0']))
      expect(a.className).not.toMatch(/\btext-xs\b/)
      expect(a.querySelector('span')!.className.split(' ')).toEqual(expect.arrayContaining(['font-normal', 'text-muted-foreground']))
    }
  })

  it('one swipe row that bleeds to the screen edges: one axis, the hit areas inside its clip, no touch-action, no fade', () => {
    render(<JobCityChips cities={cities} total={54} variant="phone" />)
    const cls = screen.getByRole('group').className.split(' ')
    // No `relative` on the row: it was the offsetParent of the whole-chip fit (useWholeChipRow), dropped in commit review —
    // the clipped chip at the edge stays the swipe cue (explorer-toolbar.tsx). Each chip carries its own (PILL_BOX's tap-44).
    expect(cls).toEqual(expect.arrayContaining(['-mx-3', 'px-3', 'scroll-px-3', 'py-1', 'flex-nowrap', 'overflow-x-auto', 'overflow-y-hidden', 'overscroll-x-contain', 'mt-3']))
    expect(cls.join(' ')).not.toMatch(/touch-|mask|fade|sm:/)
    for (const a of within(screen.getByRole('group')).getAllByRole('link')) expect(a.className.split(' ')).toContain('relative')
  })

  it('a tap still hands the province to the explorer', () => {
    render(<JobCityChips cities={cities} variant="phone" />)
    fireEvent.click(screen.getByRole('link', { name: /Hanoi/ }), { button: 0 })
    expect(JSON.parse(sessionStorage.getItem('eno:pending-area')!)).toMatchObject({ province: { code: '01' } })
  })

  // ⛔ The strip's copy (owner-approved 2026-12-24, hub question 70): the same browse chips on one line that scrolls, never wraps.
  it('variant="strip": the label is the name only, the browse chips, one line', () => {
    render(<JobCityChips cities={cities} total={54} variant="strip" />)
    const group = screen.getByRole('group', { name: 'By city:' })
    expect(document.getElementById(group.getAttribute('aria-labelledby')!)!.className).toBe('sr-only')
    expect(group.className.split(' ')).toEqual(expect.arrayContaining(['min-w-0', 'flex-nowrap', 'overflow-x-auto', 'overflow-y-hidden']))
    expect(group.className).not.toMatch(/wrap-|sm:|-mx-/)
    for (const a of within(group).getAllByRole('link')) expect(a.className.split(' ')).toEqual(expect.arrayContaining(['min-h-9', 'rounded-full', 'pill-rest', 'shrink-0']))
  })

  it('variant="strip": a mouse gets ‹ › when the cities outgrow the row, beside it and never without need', async () => {
    const wide = vi.spyOn(HTMLElement.prototype, 'scrollWidth', 'get').mockReturnValue(900)
    const view = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(400)
    render(<JobCityChips cities={cities} total={54} variant="strip" />)
    const next = await screen.findByRole('button', { name: 'Scroll right' })
    expect(next.className).toContain('pointer-fine:inline-flex')
    expect(screen.getByRole('group').contains(next)).toBe(false)
    expect(screen.queryByRole('button', { name: 'Scroll left' })).toBeNull()
    cleanup()
    view.mockReturnValue(900)
    render(<JobCityChips cities={cities} total={54} variant="strip" />)
    await new Promise((r) => setTimeout(r, 60))
    expect(screen.queryByRole('button', { name: 'Scroll right' })).toBeNull()
    wide.mockRestore(); view.mockRestore()
  })

  // Owner-approved 2026-12-25, hub question 80.
  it('"Shows pay N" after All: a toggle inside a list, absent outside one or where it narrows nothing', () => {
    const set = vi.fn()
    const chips = (on: boolean, paid = 11) => <ListPayFilterContext value={{ on, set }}><JobCityChips cities={cities} total={54} paid={paid} variant="phone" /></ListPayFilterContext>
    const { rerender } = render(chips(false))
    const chip = screen.getByRole('button', { name: /Shows pay/ })
    expect(chip.textContent).toBe('Shows pay11')
    expect(chip.getAttribute('aria-pressed')).toBe('false')
    const all = screen.getByRole('button', { name: /^All/ })
    expect(chip.previousElementSibling).toBe(all)
    expect(all.getAttribute('aria-pressed')).toBe('true')
    all.focus()
    fireEvent.click(chip)
    expect(set).toHaveBeenLastCalledWith(true)
    rerender(chips(true))
    expect(screen.getByRole('button', { name: /Shows pay/ }).getAttribute('aria-pressed')).toBe('true')
    // The same button in both states, so a keyboard keeps its place.
    expect(document.activeElement).toBe(all)
    expect(all.getAttribute('aria-pressed')).toBe('false')
    fireEvent.click(all)
    expect(set).toHaveBeenLastCalledWith(false)
    for (const none of [0, 54]) { rerender(chips(false, none)); expect(screen.queryByRole('button', { name: /Shows pay/ })).toBeNull() }
    cleanup()
    render(<JobCityChips cities={cities} total={54} paid={11} variant="phone" />)
    expect(screen.queryByRole('button', { name: /Shows pay/ })).toBeNull()
  })

  it('the row copy takes the page\'s class (its `max-sm:hidden`) and keeps its look', () => {
    render(<JobCityChips cities={cities} total={54} className="max-sm:hidden" />)
    const cls = screen.getByRole('group').className.split(' ')
    expect(cls).toEqual(expect.arrayContaining(['max-sm:hidden', 'sm:flex-wrap', 'sm:mt-6']))
    expect(document.getElementById(screen.getByRole('group').getAttribute('aria-labelledby')!)!.className).not.toContain('sr-only')
  })
})
