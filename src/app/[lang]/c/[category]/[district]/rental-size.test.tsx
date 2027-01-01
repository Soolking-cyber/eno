import { describe, expect, it, vi } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { districtLabel } from '@/lib/district-canonical'
import { GOPLUS_SELLER_ID } from '@/lib/goplus-seller'
import { fitsDescription, fitsTitle } from '@/lib/meta-description'
import { RENTAL_SIZE_PAGES } from '@/lib/rental-size-pages'

/**
 * A RENTALS PAGE BY DISTRICT AND BEDROOMS, RENDERED WHOLE over a small database that applies every `where` (src/lib/rental-size-pages.ts): the
 * grid, the count, the table, the ItemList and page 2 must all be one set, without the homes for Vietnamese tenants only.
 */
type Row = Record<string, unknown> & { id: string; price: number; sellerId: string }
const h = vi.hoisted(() => {
  // eno.vn's edition, whose pages have a /vi twin; the tests' own default is the other one.
  process.env.NEXT_PUBLIC_ENO_EDITION = 'marketplace'
  return { rows: [] as Record<string, unknown>[], lang: 'en' }
})

vi.mock('@/lib/db', () => {
  type W = Record<string, unknown>
  const ok = (r: W, w?: W): boolean => !w || Object.entries(w).every(([k, c]) => {
    if (c === undefined) return true
    if (k === 'AND') return ([] as W[]).concat(c as W).every((x) => ok(r, x))
    if (k === 'OR') return (c as W[]).some((x) => ok(r, x))
    if (k === 'NOT') return !([] as W[]).concat(c as W).every((x) => ok(r, x))
    const v = (r[k] ?? null) as string | null
    if (c === null || typeof c !== 'object') return v === c
    return Object.entries(c as W).every(([op, x]) => {
      if (op === 'mode') return true
      if (op === 'contains') return v !== null && v.includes(x as string)
      if (op === 'endsWith') return v !== null && v.endsWith(x as string)
      if (op === 'equals') return v === x
      if (op === 'startsWith') return v !== null && v.startsWith(x as string)
      if (op === 'in') return (x as unknown[]).includes(v)
      if (op === 'notIn') return v !== null && !(x as unknown[]).includes(v)
      if (op === 'not') return v !== x
      if (op === 'gt') return v !== null && v > (x as string)
      throw new Error(`fake db: ${k} ${op}`)
    })
  })
  const find = (where?: W) => h.rows.filter((r) => ok(r, where))
  return {
    db: {
      category: { findUnique: async () => ({ id: 'cat-rentals', slug: 'rentals', name: 'Rentals', nameVi: 'Cho thuê' }) },
      listing: {
        count: async ({ where }: { where?: W }) => find(where).length,
        findMany: async ({ where, skip = 0, take = 1e9 }: { where?: W; skip?: number; take?: number }) => find(where).sort((a, b) => Number(b.rankScore) - Number(a.rankScore)).slice(skip, skip + take),
        groupBy: async ({ by, where }: { by: string[]; where?: W }) => {
          const g = new Map<unknown, number>()
          for (const r of find(where)) g.set(r[by[0]] ?? null, (g.get(r[by[0]] ?? null) ?? 0) + 1)
          return [...g].map(([v, n]) => ({ [by[0]]: v, _count: { _all: n } }))
        },
      },
    },
  }
})
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object) => w }))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (r: object) => r }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: object[]) => l, cachedTranslations: async () => ({}) }))
vi.mock('@/lib/category-pages-server', () => ({ pastLastPage: async () => { throw new Error('404') }, tagPagedRender: async () => {} }))
vi.mock('../../../hcmc-rent-index/load-rent-index', () => ({ loadRentIndex: async () => ({ known: false }) }))
// The dealing by seller has its own tests (feed-window.test.ts); here, the rows of the `where` it is given, in rank order.
vi.mock('@/lib/feed-window', async () => {
  const { db } = await import('@/lib/db')
  const read = (where: object, skip: number, take: number) => db.listing.findMany({ where, skip, take })
  return {
    diverseFeedWindow: (where: object) => read(where, 0, 200),
    feedPageAfterHead: (_dealt: unknown, where: object, _o: unknown, _s: unknown, at: { offset: number; limit: number }) => read(where, at.offset, at.limit),
  }
})
vi.mock('@/lib/rent-index-retry', () => ({ rentIndexRetrySoon: async () => {} }))
vi.mock('@/lib/rental-guide-links', () => ({ RENTAL_GUIDE_LIMIT: 6, rentalGuides: () => [] }))
vi.mock('../category-data', () => ({ loadRentalCityChips: async () => [{ slug: 'ho-chi-minh-city' }] }))
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/seller-listings', () => ({
  SellerListings: ({ listings, serverScope, sortable }: { listings: Row[]; serverScope?: object; sortable?: boolean }) =>
    <div data-grid={listings.map((l) => l.id).join(' ')} data-scope={serverScope ? 'feed' : 'none'} data-sortable={String(sortable)} />,
}))
vi.mock('next/navigation', () => ({
  notFound: () => { throw new Error('404') }, permanentRedirect: (to: string) => { throw new Error(`308 ${to}`) },
  useRouter: () => ({ push() {}, refresh() {} }), usePathname: () => '/', useSearchParams: () => new URLSearchParams(),
}))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: h.lang, tr: (en: string, vn?: string) => (h.lang === 'vi' ? vn ?? en : en) }),
  Tr: ({ text }: { text: string }) => <>{text}</>,
}))

import { RENTAL_SIZE_H1, RENTAL_SIZE_LABEL, rentalSizeMetadata, rentalsPlaceLabel } from '../category-copy'
import Page, { generateMetadata } from './page'
import { RentalSizeHeading, RentalSizeName } from './rental-size'

let n = 0
const homes = (count: number, bedrooms: string, price: number, over: object = {}) => Array.from({ length: count }, () => ({
  id: `h${++n}`, title: `Home ${n}`, categoryId: 'cat-rentals', subcategorySlug: 'apartment-rental', verified: true, status: 'active', district: 'Quận 2',
  location: 'Phường Thảo Điền', city: 'Hồ Chí Minh', price, priceUnit: 'VND/month', currency: '₫', sellerId: 's1', rankScore: 1000 - n,
  attributes: JSON.stringify({ bedrooms }), facetTokens: null, affiliateUrl: null, ...over,
}))
const SLUG = '1-bedroom-district-2-thao-dien'
const props = (district: string, page?: string) => ({ params: Promise.resolve({ lang: h.lang, category: 'rentals', district, ...(page ? { page } : {}) }) })
const html = async (district: string, page?: string) => renderToStaticMarkup(await Page(props(district, page)))
const grid = (s: string) => /data-grid="([^"]*)"/.exec(s)![1].split(' ')
const text = (s: string) => s.replace(/<script[\s\S]*?<\/script>/g, '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ')

describe('a rentals page by district and bedrooms', () => {
  const ours = [...homes(4, '1', 14_000_000), ...homes(26, '1', 28_000_000)]
  const others = [
    ...homes(40, '1', 6_000_000, { sellerId: GOPLUS_SELLER_ID }),
    ...homes(12, '2', 30_000_000),
    // The feed's District 2 takes in Thủ Đức; the page's does not.
    ...homes(5, '1', 9_000_000, { district: 'Thủ Đức', location: 'Phường Linh Trung' }),
    ...homes(3, '1', 9_000_000, { subcategorySlug: 'house-rental' }),
  ]

  it('⛔ the grid, its count, the table, the ItemList and the next page are one set, without the homes for Vietnamese tenants only', async () => {
    h.rows = [...others, ...ours]
    h.lang = 'en'
    const one = await html(SLUG)
    const two = await html(SLUG, '2')
    expect([...grid(one), ...grid(two)].sort()).toEqual(ours.map((r) => r.id).sort())
    expect(one).toContain('data-scope="none"')
    expect(one).toContain('data-sortable="false"')
    expect(one).toContain(`href="/c/rentals/${SLUG}?page=2"`)
    expect(two).not.toContain('?page=3')
    expect(one).not.toContain('Previous page')
    expect(two).toMatch(new RegExp(`href="/c/rentals/${SLUG}"[^>]*>(?:<[^>]+>)*Previous page`))
    const words = text(one)
    expect(words).toContain('1-bedroom apartments for rent in District 2 (Thao Dien), HCMC')
    expect(words).toContain('1-bedroom apartments for rent in District 2 (Thao Dien) now: 30.')
    expect(words).toContain('Homes marked for Vietnamese tenants only are not counted here.')
    expect(words).toContain('Lowest asking rent a month: 14M đ. Median: 28M đ.')
    expect(words).toMatch(/15M đ or less 4 20M đ or less 4 25M đ or less 4 30M đ or less 30/)
    expect(words).not.toContain('12M đ or less')
    expect(one).toMatch(/<caption[^>]*>Homes by monthly budget, \d/)
    const ld = JSON.parse(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/.exec(one)![1])['@graph']
    expect(ld[0].itemListElement.map((x: { name: string; position: number }) => `${x.position} ${x.name}`).slice(1)).toEqual(['2 Rentals', '3 Ho Chi Minh City', '4 District 2 (Thu Duc)', '5 1 bedroom'])
    const ids = new Set(ours.map((r) => r.id))
    expect(ld[1].itemListElement.every((x: { url: string }) => ids.has(x.url.split('/').pop()!))).toBe(true)
  })

  it('its district links it in the same row, at the floor only, and it links its district', async () => {
    h.rows = [...others.filter((r) => !r.attributes.includes('"2"')), ...homes(9, '2', 30_000_000), ...ours]
    h.lang = 'en'
    const d2 = await html('d2')
    expect(d2).toContain(`href="/c/rentals/${SLUG}"`)
    expect(d2).not.toContain('/c/rentals/2-bedroom-district-2-thao-dien')
    expect(d2).toContain('data-scope="feed"')
    expect(await html(SLUG)).toContain('href="/c/rentals/d2"')
  })

  it('the head: its own title, canonical and twin; stale and under the floor, noindex and no twin', async () => {
    h.rows = [...others, ...ours]
    h.lang = 'vi'
    const md = await generateMetadata(props(SLUG))
    expect(md.title).toBe('Cho thuê căn hộ 1 phòng ngủ tại Quận 2 (Thảo Điền), TP.HCM')
    expect(md.alternates?.canonical).toContain(`/vi/c/rentals/${SLUG}`)
    expect(text(await html(SLUG))).toContain('Không tính các căn chỉ dành cho khách thuê Việt Nam.')
    h.lang = 'en'
    h.rows = [...others, ...ours.slice(0, 9)]
    const thin = await generateMetadata(props(SLUG))
    expect(thin.robots).toEqual({ index: false, follow: true })
    expect(thin.alternates?.languages).toBeUndefined()
    h.rows = others
    await expect(html(SLUG)).rejects.toThrow('404')
  })

  it('titles and descriptions fit a result on every page, in both languages; the literals are the copy\'s', () => {
    const rents = { lowest: 12_500_000, median: 24_600_000, budgets: [{ max: 15_000_000, n: 2 }, { max: 20_000_000, n: 18 }] }
    for (const lang of ['en', 'vi'] as const) {
      h.lang = lang
      for (const p of RENTAL_SIZE_PAGES) {
        const place = rentalsPlaceLabel(p.district, districtLabel(p.district))
        const m = rentalSizeMetadata({ bedrooms: p.bedrooms, place, total: 273, linked: 'some', rents }, lang, 'eno.vn')
        expect(fitsTitle(m.title), m.title).toBe(true)
        expect(fitsDescription(m.description), m.description).toBe(true)
        expect(m.description).toContain(lang === 'vi' ? 'trung vị 24,6 triệu đ' : 'median 24.6 million đ')
        expect(m.title + m.description).not.toContain('—')
      }
      for (const b of [1, 2] as const) {
        expect(renderToStaticMarkup(<RentalSizeHeading bedrooms={b} place={{ en: 'X', vi: 'X' }} />)).toBe(`${RENTAL_SIZE_H1[b][lang]} X`)
        expect(renderToStaticMarkup(<RentalSizeName bedrooms={b} />)).toBe(RENTAL_SIZE_LABEL[b][lang])
      }
    }
  })
})
