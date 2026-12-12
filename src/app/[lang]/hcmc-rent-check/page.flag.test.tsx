// @vitest-environment jsdom
import * as React from 'react'
import { renderToString } from 'react-dom/server'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * RELEASE CONTROL NEXT_PUBLIC_RENT_CHECK_JOURNEY (default OFF): with it off /hcmc-rent-check is the tool as before the journey: no budget
 * field, no journey panel, no state URL read, no noindex on a state URL, no stock probe. On, the journey is there. The editorial additions
 * (static links) are not behind it.
 */
const h = vi.hoisted(() => ({ probe: vi.fn(async () => ({ exact: 0, cheapest: null, unknownBedrooms: 0, nearby: [], adjacent: [] })) }))
vi.mock('next/navigation', async (orig) => ({ ...(await orig<typeof import('next/navigation')>()), useRouter: () => ({ replace: () => {}, push: () => {}, refresh: () => {} }) }))
vi.mock('next/headers', () => ({ headers: async () => new Headers({ 'user-agent': 'Mozilla/5.0 (Macintosh) Safari/605.1.15' }) }))
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/lib/rental-journey-stock', () => ({ probeStockCached: h.probe }))
vi.mock('@/lib/rental-journey-beacon', () => ({ beaconJourney: () => {} }))
vi.mock('../hcmc-rent-index/load-rent-index', () => {
  const stats = (n: number, p25: number, median: number, p75: number) => ({ n, p25, median, p75, nArea: 0, medianPerM2: null })
  const none = { n: 3, p25: null, median: null, p75: null, nArea: 0, medianPerM2: null }
  return { loadRentIndex: async () => ({ known: true, index: { computedAt: '2026-12-08T01:00:00.000Z', districts: [{ slug: 'quan-7', name: 'Quận 7', nameEn: 'District 7', partOf: null, total: 60, cells: { apartment: stats(40, 9_000_000, 12_000_000, 16_000_000), house: none, room: stats(12, 3_500_000, 4_200_000, 5_000_000) }, bands: { studio: none, br1: stats(24, 8_040_000, 10_000_000, 12_960_000), br2: none, br3plus: none } }] } }) }
})

const SP = { district: 'quan-7', subcategory: 'apartment-rental', attr_bedrooms: '1', priceMax: '9000000' }
async function load(flag: boolean) {
  vi.resetModules()
  if (flag) vi.stubEnv('NEXT_PUBLIC_RENT_CHECK_JOURNEY', '1'); else vi.unstubAllEnvs()
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  const page = await import('./page')
  const { LanguageProvider } = await import('@/context/language-context')
  const html = async (sp: Record<string, string>) => {
    const tree = await page.default({ params: Promise.resolve({ lang: 'en' }), searchParams: Promise.resolve(sp) })
    return renderToString(<LanguageProvider initialLang="en" initialViDict={{}}>{tree}</LanguageProvider>)
  }
  const robots = async (sp: Record<string, string>) => (await page.generateMetadata({ params: Promise.resolve({ lang: 'en' }), searchParams: Promise.resolve(sp) })).robots
  return { html, robots }
}
beforeEach(() => { h.probe.mockClear() })
afterEach(() => { vi.unstubAllEnvs() })

describe('/hcmc-rent-check release control', { timeout: 30_000 }, () => {
  it('OFF (default): no budget field, no journey panel, no probe, the bare tool even with state keys in the URL, no noindex on it', async () => {
    const p = await load(false)
    const bare = await p.html({})
    const state = await p.html(SP)
    expect(bare).not.toContain('Your monthly budget')
    expect(state).not.toContain('Your monthly budget')
    expect(state).not.toContain('Homes listed now')
    expect(state).not.toContain('data-journey-stock')
    expect(h.probe).not.toHaveBeenCalled()
    expect(await p.robots(SP)).toBeUndefined() // metadata exactly as before: no `noindex` added by a state URL
    expect(await p.robots({})).toBeUndefined()
    expect(bare).toContain('Rent you were asked') // the tool itself is untouched
  })
  it('ON: the budget field, the journey panel and the probe are there, and a state URL is noindex', async () => {
    const p = await load(true)
    expect(await p.html({})).toContain('Your monthly budget')
    const state = await p.html(SP)
    expect(state).toContain('Homes listed now')
    expect(h.probe).toHaveBeenCalledTimes(1)
    expect(await p.robots(SP)).toMatchObject({ index: false, follow: true })
    expect(await p.robots({})).toBeUndefined()
  })
})
