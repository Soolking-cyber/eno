import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import { VI_PILOT_MARKETPLACE } from '@/lib/lang-pinned'

/**
 * The listing page's canonical, hreflang and description when it has a Vietnamese address (owner, 2026-12-27;
 * src/lib/listing-langs.ts). vitest runs as the services edition, whose lists are empty, so the marketplace's are put in.
 */
const row = vi.hoisted(() => ({ current: null as Record<string, unknown> | null }))
vi.mock('./get-listing', () => ({ getListing: async () => row.current, isListingViewable: async () => true, listingIsViewable: () => true }))
const dup = vi.hoisted(() => ({ current: false }))
vi.mock('@/lib/duplicate-import', () => ({ isDuplicateImport: async () => dup.current }))
const saved = vi.hoisted(() => ({ ko: false, ja: false, fail: false }))
vi.mock('@/lib/lang-pinned', async (original) => {
  const real = await original<typeof import('@/lib/lang-pinned')>()
  return { ...real, VI_PILOT: real.VI_PILOT_MARKETPLACE, liveFolderOf: (l: string) => real.liveFolderOf(l, real.VI_PILOT_MARKETPLACE) }
})
vi.mock('@/lib/listing-langs', async (original) => {
  const real = await original<typeof import('@/lib/listing-langs')>()
  return {
    ...real, servesListingLangs: (id: string) => real.servesListingLangs(id, VI_PILOT_MARKETPLACE),
    listingAlternates: (id: string, r: Parameters<typeof real.listingAlternates>[1], f: Parameters<typeof real.listingAlternates>[2], o: string) => real.listingAlternates(id, r, f, o, VI_PILOT_MARKETPLACE),
  }
})
vi.mock('@/lib/listing-langs-server', () => ({
  readableFolders: () => ['ko', 'ja'],
  readAgainWithinADay: async () => {},
  listingFolderLangs: async (rows: { id: string }[]) => { if (saved.fail) throw new Error('db down'); return new Map(rows.map((r) => [r.id, (['ko', 'ja'] as const).filter((l) => saved[l])])) },
  listingFolderTexts: async (l: { title: string; description: string }, _t: string[], lang: string) => ({ [l.title]: { [lang]: '중고 아이폰 13' }, [l.description]: { [lang]: '배송 전 꼼꼼히 점검한 중고 휴대폰입니다. '.repeat(8) } }),
  tagListingFolderRender: async () => {},
}))
const { generateMetadata } = await import('./page')

const VI = 'Máy đã qua sử dụng, được kiểm tra kỹ trước khi giao và bảo hành sáu tháng. '.repeat(5)
const EN = 'Used phone, fully tested before delivery, with a six-month warranty. '.repeat(5)
const phone = {
  id: 'l1', title: 'iPhone 13 128GB Pre-Owned', titleVi: 'iPhone 13 128GB Cũ Đẹp', description: EN, descriptionVi: VI, verified: true, status: 'active',
  price: 9_000_000, priceUnit: 'VND', currency: '₫', listingType: 'sell', subcategorySlug: null, affiliateUrl: null, externalId: 'haga:1', attributes: '{}',
  city: 'Hồ Chí Minh', location: 'Quận 2', images: '["https://sb.eno.vn/x.webp"]', category: { name: 'Electronics', nameVi: 'Điện tử', slug: 'electronics' },
  seller: { name: 'Shop', ownerId: null, officialPartner: false, owner: null },
}
const head = async (lang: string, over: Record<string, unknown> = {}) => {
  row.current = { ...phone, ...over }
  const m = await generateMetadata({ params: Promise.resolve({ id: 'l1', lang }) } as never)
  return { title: String(m.title), robots: m.robots, canonical: String(m.alternates?.canonical), languages: m.alternates?.languages, og: (m.openGraph as { url?: string }).url, description: m.description ?? '' }
}
const path = (u: string) => new URL(u).pathname

describe('a listing with Vietnamese words of its own', () => {
  it('each render is canonical to its own address and names both', async () => {
    const en = await head('en')
    const viHead = await head('vi')
    expect(path(en.canonical)).toBe('/listings/l1')
    expect(path(viHead.canonical)).toBe('/vi/listings/l1')
    expect(viHead.og).toBe(viHead.canonical)
    expect(en.languages).toEqual(viHead.languages)
    expect(Object.keys(en.languages ?? {})).toEqual(['en', 'vi-VN', 'x-default'])
    expect(viHead.description).toContain('Máy đã qua sử dụng')
    expect(en.description).toContain('Used phone')
  })

  it('⛔ no Vietnamese text, a thin import or a repeated one: the plain canonical on both, and no hreflang', async () => {
    for (const over of [{ descriptionVi: null }, { titleVi: null }, { description: 'Short.' }]) {
      const h = await head('vi', over)
      expect(path(h.canonical)).toBe('/listings/l1')
      expect(h.languages).toBeUndefined()
    }
    dup.current = true
    expect(path((await head('vi')).canonical)).toBe('/listings/l1')
    expect((await head('en')).languages).toBeUndefined()
    dup.current = false
  })

  it('a failed translation read is the plain page, never an error', async () => {
    saved.fail = true
    const h = await head('ko')
    saved.fail = false
    expect(path(h.canonical)).toBe('/listings/l1')
    expect(h.languages).toBeUndefined()
  })

  it('every language it is saved in: named on each render, and that language\'s render is canonical to itself in its own words', async () => {
    saved.ko = saved.ja = true
    const en = await head('en')
    expect(Object.keys(en.languages ?? {})).toEqual(['en', 'vi-VN', 'ko', 'ja', 'x-default'])
    const ko = await head('ko')
    expect(path(ko.canonical)).toBe('/ko/listings/l1')
    expect(ko.languages).toEqual(en.languages)
    expect(ko.title).toContain('중고 아이폰 13')
    expect(ko.description).toContain('배송 전 꼼꼼히')
    expect(ko.description).not.toMatch(/classifieds|Electronics/)
    // A language it has no words in: the page is there for its readers, canonical to the plain one.
    expect(path((await head('ru')).canonical)).toBe('/listings/l1')
    saved.ko = saved.ja = false
  })

  it('⛔ a folder render is tagged before the layout can answer 404, so a purge reaches a cached 404 too', () => {
    const src = readFileSync('src/app/[lang]/listings/[id]/(pdp)/layout.tsx', 'utf8')
    const tag = src.indexOf('await tagListingFolderRender(id)')
    expect(tag).toBeGreaterThan(0)
    expect(tag).toBeLessThan(src.indexOf('notFound()', src.indexOf('export default async function')))
  })
})
