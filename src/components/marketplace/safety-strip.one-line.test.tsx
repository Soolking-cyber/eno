// @vitest-environment jsdom
import { renderToString } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { LanguageProvider } from '@/context/language-context'
import { VI_OVERRIDES } from '@/generated/vi-overrides'
import { SafetyStrip } from './safety-strip'
import { ProtectionsRow } from './protections-row'

/**
 * ⛔ ONE SAFETY LINE ON A GOODS LISTING (owner, 2026-12-21, hub question 48: "yes"). The goods line is "Never pay a deposit
 * through a link." with the guide as its own link ("How buying safely works", /safety), then Report / Block: no
 * reports-and-disputes row and no separate guide link. Every other line (vehicle, housing, job, a linked listing's) is as it was.
 */
const dom = (props: Partial<Parameters<typeof SafetyStrip>[0]> & { categorySlug: string }, lang: 'en' | 'vi' = 'en') => {
  const div = document.createElement('div')
  div.innerHTML = renderToString(
    <LanguageProvider initialLang={lang} initialViDict={VI_OVERRIDES}>
      <SafetyStrip protections={<ProtectionsRow inline shortLabel accent />} action={<span data-actions="" />} quiet flow {...props} />
    </LanguageProvider>,
  )
  return div.firstElementChild as HTMLElement
}
const links = (el: HTMLElement) => [...el.querySelectorAll('a')].map((a) => [a.textContent, a.getAttribute('href')])

describe('SafetyStrip on a goods listing', () => {
  it('one sentence, the guide as its link, then Report / Block', () => {
    const el = dom({ categorySlug: 'electronics', subcategorySlug: 'phones-tablets' })
    const p = el.querySelector('p')!
    expect(p.textContent).toBe('Never pay a deposit through a link. How buying safely works')
    expect(links(el)).toEqual([['How buying safely works', '/safety']])
    // Its 44px hit area, on a positioned host (globals.css `tap-44`).
    expect(el.querySelector('a')!.className.split(/\s+/)).toEqual(expect.arrayContaining(['relative', 'tap-44']))
    expect(el.querySelector('[data-protections-row]')).toBeNull()
    expect(el.textContent).not.toContain('Safe trading guide')
    expect(el.querySelector('[data-actions]')).not.toBeNull()
  })

  it('Vietnamese', () => {
    const el = dom({ categorySlug: 'furniture-appliances' }, 'vi')
    expect(el.querySelector('p')!.textContent).toBe('Đừng bao giờ đặt cọc qua đường link. Cách mua bán an toàn')
  })

  it('vehicle, housing and job lines keep their words, the disputes row and the guide link', () => {
    for (const props of [{ categorySlug: 'vehicles', subcategorySlug: 'motorbikes' }, { categorySlug: 'rentals', subcategorySlug: 'apartments' }, { categorySlug: 'jobs' }]) {
      const el = dom(props)
      expect(el.textContent).not.toContain('How buying safely works')
      expect(el.querySelector('[data-protections-row]')).not.toBeNull()
      expect(links(el).some(([, href]) => href === '/safety')).toBe(true)
    }
  })

  it('a service (the e-Visa aisle too) keeps the long goods line, the disputes row and the guide link', () => {
    for (const sub of ['cleaning', 'visa-legal', 'legal-permits']) {
      const el = dom({ categorySlug: 'services', subcategorySlug: sub })
      expect(el.textContent).toContain('Meet in a public place, inspect, then pay.')
      expect(el.textContent).not.toContain('How buying safely works')
      expect(el.querySelector('[data-protections-row]')).not.toBeNull()
      expect(el.textContent).toContain('Safe trading guide')
    }
  })

  it('a linked goods listing keeps its own line and guide link', () => {
    const el = dom({ categorySlug: 'electronics', variant: 'affiliate-purchase', protections: undefined })
    expect(el.textContent).toContain("Buy only on the shop's own website")
    expect(el.textContent).toContain('Safe trading guide')
    expect(el.textContent).not.toContain('How buying safely works')
  })
})
