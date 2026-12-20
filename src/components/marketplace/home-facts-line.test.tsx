// @vitest-environment jsdom
/**
 * ⛔ THE RENTALS CARD'S FACTS LINE (owner-approved 2026-12-20, the 10/10 hub's question 43 — src/lib/home-facts.ts): the home's
 * stored facts in the listing page's own words and order, in both server languages, the area grouped as the reader writes a
 * number, joined by the listing page's facts-line separator. Rendered to HTML (the card's server render) and as a client tree.
 */
import React from 'react'
import { renderToString } from 'react-dom/server'
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LanguageProvider } from '@/context/language-context'
import type { HomeFacts } from '@/lib/home-facts'
import { HomeFactsLine } from './home-facts-line'

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn(), prefetch: vi.fn() }), usePathname: () => '/c/rentals' }))

afterEach(cleanup)

const line = (lang: 'en' | 'vi', facts: HomeFacts) => (
  <LanguageProvider initialLang={lang} initialViDict={{}}>
    <HomeFactsLine facts={facts} className="x" />
  </LanguageProvider>
)
const text = (lang: 'en' | 'vi', facts: HomeFacts) => {
  const div = document.createElement('div')
  div.innerHTML = renderToString(line(lang, facts))
  return div.textContent
}

describe('HomeFactsLine', () => {
  it('English: bedrooms · bathrooms · area, one and many, Studio, the top bucket', () => {
    expect(text('en', { beds: '2', baths: '2', area: 70 })).toBe('2 bedrooms · 2 bathrooms · 70 m²')
    expect(text('en', { beds: '0', baths: '1', area: 35 })).toBe('Studio · 1 bathroom · 35 m²')
    expect(text('en', { beds: '1', area: 20 })).toBe('1 bedroom · 20 m²')
    expect(text('en', { beds: '6+', baths: '6+', area: 1250 })).toBe('6+ bedrooms · 6+ bathrooms · 1,250 m²')
  })

  it('Vietnamese: the listing page\'s words ("phòng ngủ", the Details row\'s "toilet"), the area grouped with a dot', () => {
    expect(text('vi', { beds: '2', baths: '2', area: 70 })).toBe('2 phòng ngủ · 2 toilet · 70 m²')
    expect(text('vi', { beds: '0', baths: '1', area: 35 })).toBe('Studio · 1 toilet · 35 m²')
    expect(text('vi', { beds: '1', area: 1250.5 })).toBe('1 phòng ngủ · 1.250,5 m²')
  })

  it('one <p> with the class it is given, read by assistive tech (not hidden); the client render says what the server said', () => {
    const facts = { beds: '2', baths: '2', area: 70 }
    const html = renderToString(line('en', facts))
    expect(html).toMatch(/^<p data-home-facts="" class="x">/)
    expect(html.match(/<p\b/g)).toHaveLength(1)
    expect(html).not.toContain('aria-hidden')
    const { container } = render(line('en', facts))
    expect(container.textContent).toBe('2 bedrooms · 2 bathrooms · 70 m²')
  })
})
