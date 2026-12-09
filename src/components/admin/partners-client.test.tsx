// @vitest-environment jsdom
import * as React from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { PartnerLead } from '@/lib/partner-leads'
import { PartnersClient } from './partners-client'

/**
 * ADMIN › PARTNERS (src/components/admin/partners-client.tsx). Pinned: each lead shows the shop's name (or its site's host),
 * when it came in, a link to the site, and a way to reach the shop (mailto, tel + Zalo); New leads are what the page opens
 * on, and an empty list says no shop has asked yet.
 */
const lead = (over: Partial<PartnerLead>): PartnerLead => ({
  id: 'c1', status: 'open', createdAt: '2026-12-09T03:00:00.000Z', website: 'https://shop.vn/', business: null, email: null, phone: null, lang: 'vi', ...over,
})
const render = (leads: PartnerLead[]) => new DOMParser().parseFromString(renderToStaticMarkup(<PartnersClient leads={leads} />), 'text/html')

describe('PartnersClient', () => {
  it('a phone lead: host as the name, Vietnam time, site link, tel and Zalo', () => {
    const doc = render([lead({ phone: '+84987654321' })])
    const text = doc.body.textContent ?? ''
    expect(text).toContain('shop.vn')
    expect(text).toContain('9 Dec 2026')
    expect(text).toContain('10:00') // 03:00 UTC is 10:00 in Vietnam
    expect(text).toContain('page in VI')
    expect(doc.querySelector('a[href="https://shop.vn/"]')?.getAttribute('rel')).toContain('noopener')
    expect(doc.querySelector('a[href="tel:+84987654321"]')).not.toBeNull()
    expect(doc.querySelector('a[href="https://zalo.me/0987654321"]')).not.toBeNull()
  })

  it('an email lead with a business name shows the name and a mailto', () => {
    const doc = render([lead({ business: 'Cà phê Mộc', email: 'owner@shop.vn' })])
    expect(doc.body.textContent).toContain('Cà phê Mộc')
    expect(doc.querySelector('a[href="mailto:owner@shop.vn"]')).not.toBeNull()
    expect(doc.querySelector('a[href^="https://zalo.me"]')).toBeNull()
  })

  it('opens on New and counts every status in its filter', () => {
    const doc = render([lead({ id: 'a' }), lead({ id: 'b', status: 'contacted', website: 'https://other.vn/' }), lead({ id: 'c', status: 'imported' })])
    const text = doc.body.textContent ?? ''
    expect(text).toContain('New (1)')
    expect(text).toContain('Contacted (1)')
    expect(text).toContain('Imported or not a fit (1)')
    expect(text).toContain('All (3)')
    expect(text).not.toContain('other.vn') // the Contacted one waits under its own filter
  })

  it('with no lead at all, says so', () => {
    expect(render([]).body.textContent).toContain('No shop has asked to join yet.')
  })
})
