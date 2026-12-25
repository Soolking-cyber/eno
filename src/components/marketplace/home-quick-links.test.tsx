// @vitest-environment jsdom
/** ⛔ THE HOME PAGE'S QUICK LINKS ON A COMPUTER (owner-approved 2026-12-25, hub question 85; home-quick-links.tsx has the record). */
import type { AnchorHTMLAttributes } from 'react'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { cleanup, createEvent, fireEvent, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

const state = vi.hoisted(() => ({ lang: 'en' }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<object>()), IS_SERVICES: false, IS_MARKETPLACE: true }))
vi.mock('next/link', () => ({
  default: ({ prefetch, ...rest }: AnchorHTMLAttributes<HTMLAnchorElement> & { prefetch?: boolean }) => <a data-prefetch={String(prefetch)} {...rest} />,
}))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: state.lang, tr: (en: string, viText: string) => (state.lang === 'vi' ? viText : en) }) }))

import { HomeQuickLinks, hasQuickLinks } from './home-quick-links'

afterEach(() => { cleanup(); state.lang = 'en' })
const links = (slug: string) => [...render(<HomeQuickLinks slug={slug} />).container.querySelectorAll('a')]

describe('HomeQuickLinks', () => {
  it('rentals: the three cities, then the two prices; electronics: four kinds; no other row has any', () => {
    expect(links('rentals').map((a) => [a.textContent, a.getAttribute('href')])).toEqual([
      ['Ho Chi Minh City', '/c/rentals/ho-chi-minh-city'], ['Hanoi', '/c/rentals/hanoi'], ['Da Nang', '/c/rentals/da-nang'],
      ['Under 5M đ', '/?category=rentals&homes=1&priceMax=5000000'],
      ['5–10M đ', '/?category=rentals&homes=1&priceMin=5000000&priceMax=10000000'],
    ])
    cleanup()
    expect(links('electronics').map((a) => a.getAttribute('href'))).toEqual(['phones-tablets', 'laptops-pcs', 'audio', 'tv-monitors'].map((s) => `/?category=electronics&subcategory=${s}`))
    expect(['furniture-appliances', 'services', 'jobs'].some(hasQuickLinks)).toBe(false)
  })
  it('Vietnamese keeps its own words and address', () => {
    state.lang = 'vi'
    const as = links('rentals')
    expect(as.map((a) => a.textContent)).toEqual(['TP. Hồ Chí Minh', 'Hà Nội', 'Đà Nẵng', 'Dưới 5 tr', '5–10 tr'])
    expect(as.map((a) => a.getAttribute('href')!.replace(/\?.*/, ''))).toEqual(['/vi/c/rentals/ho-chi-minh-city', '/vi/c/rentals/hanoi', '/vi/c/rentals/da-nang', '/vi', '/vi'])
  })
  it('a plain click on a price applies it in place; a new-tab click and a city follow the link', () => {
    const got: string[] = []
    const on = (e: Event) => got.push((e as CustomEvent<{ url: string }>).detail.url)
    window.addEventListener('eno:apply-url', on)
    const [city, , , price] = links('rentals')
    const click = (el: Element, init = {}) => { const e = createEvent.click(el, { button: 0, ...init }); fireEvent(el, e); return e.defaultPrevented }
    expect(click(price)).toBe(true)
    expect(got).toEqual(['/?category=rentals&homes=1&priceMax=5000000'])
    expect(click(price, { metaKey: true })).toBe(false)
    expect(click(price, { ctrlKey: true })).toBe(false)
    expect(click(city)).toBe(false)
    expect(got).toHaveLength(1)
    window.removeEventListener('eno:apply-url', on)
  })
  it('is drawn from lg only, adds no height, and asks for nothing ahead of a click', () => {
    const { container } = render(<HomeQuickLinks slug="rentals" />)
    expect(container.firstElementChild!.className).toMatch(/(^| )hidden( |$)/)
    expect(container.firstElementChild!.className).toContain('lg:flex')
    expect(container.firstElementChild!.className).toContain('-my-0.5')
    expect([...container.querySelectorAll('a')].every((a) => a.dataset.prefetch === 'false')).toBe(true)
  })
  it('the explorer hands them to the rows above a computer’s feed only', () => {
    const src = readFileSync(join(process.cwd(), 'src/components/marketplace/listings-explorer.tsx'), 'utf8')
    expect(src.match(/quickLinks=/g)).toHaveLength(1)
    expect(src).toContain('quickLinks={desk}')
  })
})
