// @vitest-environment jsdom
import * as React from 'react'
import { renderToString } from 'react-dom/server'
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { VI_OVERRIDES } from '@/generated/vi-overrides'
import { APARTMENT_BANDS, RENT_INDEX_RULES_VERSION, RENT_TYPES, type RentIndex, type Stats } from '@/lib/rent-index'
import { buildReferenceAggregate, type RefInputRow } from '@/lib/rent-reference'

/**
 * The dated comparison ON the Rent Index page (task 21): flag off = the page is the live page untouched (the loader is not even called);
 * flag on without an approved revision = unchanged; flag on with one = the section, "data as of", the revision, the stale warning when old,
 * the downloads and the correction history, in English and Vietnamese. Only the approved aggregate is read: the page never computes.
 */
const h = vi.hoisted(() => ({ ref: null as unknown, refLoads: 0, idx: null as unknown }))
vi.mock('./load-rent-index', () => ({ loadRentIndex: async () => ({ known: true, index: h.idx }) }))
vi.mock('./load-rent-reference', () => ({ loadPublicReference: async () => { h.refLoads++; return h.ref } }))
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/lib/teach-guides/site-links', () => ({ teachGuideLinks: () => [] }))
// The row of homes reads the listings; its own tests are guide-promo.test.tsx.
vi.mock('@/components/marketplace/guide-promo', () => ({ GuidePromoShelf: () => null }))

const empty: Stats = { n: 0, median: null, p25: null, p75: null, nArea: 0, medianPerM2: null }
const index: RentIndex = {
  rulesVersion: RENT_INDEX_RULES_VERSION, computedAt: '2026-12-13T03:00:00.000Z', read: 10, used: 10,
  excluded: { notResidential: 0, notForRent: 0, currency: 0, unit: 0, belowBand: 0, aboveBand: 0, commercial: 0, crossPosted: 0 },
  cityWide: Object.fromEntries(RENT_TYPES.map((t) => [t, empty])) as RentIndex['cityWide'],
  cityBands: Object.fromEntries(APARTMENT_BANDS.map((b) => [b, empty])) as RentIndex['cityBands'],
  districts: [], unassigned: 0, sources: [{ kind: 'members' }],
}
let seq = 0
const rows = (n: number, o: Partial<RefInputRow> = {}): RefInputRow[] => Array.from({ length: n }, () => ({
  id: `p-${++seq}`, price: 10_000_000 + seq * 1000, priceUnit: 'VND/month', currency: '₫', listingType: 'rent', subcategorySlug: 'apartment-rental',
  district: 'Quận 1', areaM2: 40, sellerId: `s-${seq}`, attributes: '{"bedrooms":"1"}', affiliateUrl: null, postedAt: null, status: 'active', verified: true, ...o,
}))
const approval = (revision: string, kind: 'initial' | 'correction', at: string) => ({ id: 1, revision, kind, approvedBy: 'staff@example.test', approvedAt: at, supersedes: null, change: {}, reason: '' })

let page: typeof import('./page')
let LanguageProvider: typeof import('@/context/language-context').LanguageProvider
beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace'); vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  page = await import('./page')
  ;({ LanguageProvider } = await import('@/context/language-context'))
})
afterAll(() => { vi.unstubAllEnvs() })
beforeEach(() => { h.idx = index; h.ref = null; h.refLoads = 0; vi.unstubAllEnvs(); vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace'); vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn') })

async function html(lang: 'en' | 'vi') {
  const tree = await page.default({ params: Promise.resolve({ lang }) })
  return renderToString(<LanguageProvider initialLang={lang} initialViDict={VI_OVERRIDES}>{tree}</LanguageProvider>)
}

describe('dated comparison on /hcmc-rent-index', () => {
  const agg = buildReferenceAggregate(rows(14), { now: new Date() })
  it('flag off: unchanged page, the reference loader is never called', async () => {
    h.ref = { aggregate: agg, approval: approval(agg.revision, 'initial', new Date().toISOString()), history: [] }
    const out = await html('en')
    expect(out).not.toContain('id="reference"')
    expect(h.refLoads).toBe(0)
  })
  it('flag on but nothing approved: unchanged page', async () => {
    vi.stubEnv('RENT_REFERENCE_ASSET', '1')
    expect(await html('en')).not.toContain('id="reference"')
    expect(h.refLoads).toBe(1)
  })
  it('flag on + approved: section with data-as-of, revision, downloads, methodology and history (en and vi)', async () => {
    vi.stubEnv('RENT_REFERENCE_ASSET', '1')
    vi.stubEnv('NEXT_PUBLIC_RENT_CHECK_JOURNEY', '') // off, whatever the shell exports
    h.ref = { aggregate: agg, approval: approval(agg.revision, 'initial', new Date().toISOString()), history: [approval(agg.revision, 'initial', new Date().toISOString())] }
    const en = await html('en')
    expect(en).toContain('id="reference"')
    expect(en).toContain(agg.revision)
    // "Data as of" is written out ("16 December 2026"); a bare toContain(asOf) only ever matched the approval date below.
    expect(en).toContain(new Date(agg.period.asOf).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }))
    expect(en).toContain(`/hcmc-rent-index.csv?revision=${agg.revision}`)
    expect(en).toMatch(/asking rents, not contract rents/)
    expect(en).toContain('First publication')
    expect(en).not.toContain('Stale data')
    // The district rows link to a rent-check STATE only while the rent check reads one (NEXT_PUBLIC_RENT_CHECK_JOURNEY, default off).
    expect(en).not.toContain('hcmc-rent-check?district=')
    vi.stubEnv('NEXT_PUBLIC_RENT_CHECK_JOURNEY', '1')
    expect(await html('en')).toContain('hcmc-rent-check?district=')
    vi.stubEnv('NEXT_PUBLIC_RENT_CHECK_JOURNEY', '') // the Vietnamese render below is the default state again (beforeEach also unstubs)
    const vi_ = await html('vi')
    expect(vi_).toContain('Số liệu tại ngày')
    expect(vi_).toContain('giá chào thuê, không phải giá trong hợp đồng')
  })
  it('approval dates are the Ho Chi Minh City day, not the UTC one', async () => {
    vi.stubEnv('RENT_REFERENCE_ASSET', '1')
    const at = '2026-12-15T18:30:00.000Z' // 01:30 on 16 December in Ho Chi Minh City
    h.ref = { aggregate: agg, approval: approval(agg.revision, 'initial', at), history: [approval(agg.revision, 'initial', at)] }
    const en = await html('en')
    const text = en.replace(/<!-- -->/g, '')
    expect(text).toContain('Approved on 2026-12-16.')
    expect(text).toContain('<span class="font-semibold text-foreground">2026-12-16</span>')
  })
  it('flag on + old revision: stale warning instead of silent serving', async () => {
    vi.stubEnv('RENT_REFERENCE_ASSET', '1')
    const old = buildReferenceAggregate(rows(14), { now: new Date(Date.now() - 90 * 86_400_000) })
    h.ref = { aggregate: old, approval: approval(old.revision, 'initial', '2026-09-01T00:00:00Z'), history: [] }
    const en = await html('en')
    expect(en).toContain('Stale data')
    expect(await html('vi')).toContain('Số liệu đã cũ')
  })
})
