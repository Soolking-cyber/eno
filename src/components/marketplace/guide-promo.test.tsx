import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { SITE_NAME } from '@/lib/edition'
import { liveLineArm, type LiveArm } from '@/lib/guides/live-line'

/**
 * The live sentence's read (guide-promo.tsx liveFact, 2026-12-20): the pick the lane ended on, counted over the lane's own predicate, in
 * the same try as the lane, and only in the live arm.
 */
const findMany = vi.hoisted(() => vi.fn())
const findFirst = vi.hoisted(() => vi.fn())
const count = vi.hoisted(() => vi.fn())
vi.mock('@/lib/db', () => ({ db: { listing: { findMany, count }, brand: { findFirst }, handle: { findUnique: vi.fn() } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object) => w }))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (l: object) => l }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: object[]) => l }))
vi.mock('@/lib/price-stat', () => ({ SALE_LISTING_TYPE: 'sell' }))
vi.mock('@/lib/model-pages', () => ({
  guideModel: () => undefined, modelHubPath: () => '/price', modelPagePath: () => '/price/x', modelPagesWhere: async () => [],
  modelPageName: (b: string, m: string) => (m.toLowerCase().startsWith(b.toLowerCase()) ? m : `${b} ${m}`),
}))
vi.mock('./guide-promo-lane', () => ({ GuidePromoLane: ({ cards }: { cards: { id: string }[] }) => <div>{cards.map((c) => c.id).join(' ')}</div> }))
import { GuideMoreShelf, GuidePromoShelf, guideLiveLine } from './guide-promo'
import { guidePromo } from '@/lib/guides/promo'

/** A slug of the given shape in the given arm: the arm is the slug's hash, so the test finds one rather than hoping. */
const inArm = (base: string, arm: LiveArm) => { for (let i = 0; ; i++) if (liveLineArm(`${base}-${i}`) === arm) return `${base}-${i}` }
const S26 = inArm('samsung-galaxy-s26-colours', 'live')
const BIKES = inArm('rent-a-motorbike-in-saigon', 'live')
const CARS = inArm('car-rental-in-saigon', 'live')

const cards = (n: number, from = 0) => Array.from({ length: n }, (_, i) => ({ id: `c${from + i}`, title: `Phone ${from + i}`, subcategorySlug: 'phones-tablets' }))
const row = (price: number, currency = '₫', listingType = 'sell') => ({ price, currency, listingType })
/** Nine sale prices, 1M to 9M: the middle half is 3M–7M. */
const nine = [1, 2, 3, 4, 5, 6, 7, 8, 9].map((m) => row(m * 1_000_000))
const isStats = (a: { select?: { listingType?: boolean } }) => !!a.select?.listingType

/** The card read answers `lane`, the count read `stats`; a predicate naming a line (`startsWith`) may answer its own cards. */
function serve(opts: { stats: object[]; lane?: number; line?: number }) {
  findMany.mockImplementation(async (a: { where: object; select?: { listingType?: boolean } }) => {
    if (isStats(a)) return opts.stats
    if (opts.line !== undefined && JSON.stringify(a.where).includes('startsWith')) return cards(opts.line, 100)
    return cards(opts.lane ?? 12)
  })
}

describe('a guide\'s live sentence, read with its lane', () => {
  beforeEach(() => {
    findMany.mockReset()
    findFirst.mockReset()
    findFirst.mockImplementation(async ({ where }: { where: { slug: string } }) => ({ samsung: { name: 'Samsung' } } as Record<string, { name: string }>)[where.slug] ?? null)
  })
  afterEach(() => vi.unstubAllEnvs())

  it('a line the lane ended on: its typical asking price from its priced sale rows, in English and Vietnamese', async () => {
    serve({ stats: [...nine, row(0), row(500, '$'), row(2_000_000, '₫', 'wanted')] })
    expect(await guideLiveLine(S26, 'en')).toBe(`Typical asking price 3M–7M đ for Samsung Galaxy S26 models, from 9 listings on ${SITE_NAME}.`)
    expect(await guideLiveLine(S26, 'vi')).toBe(`Giá rao phổ biến 3tr–7tr cho các mẫu Samsung Galaxy S26, từ 9 tin trên ${SITE_NAME}.`)
    expect(findFirst).toHaveBeenCalledWith(expect.objectContaining({ where: { slug: 'samsung', status: 'active' } }))
  })

  it('⛔ counts the lane\'s own predicate: the count read\'s `where` is the card read\'s for that pick', async () => {
    serve({ stats: nine })
    await guideLiveLine(S26, 'en')
    const reads = findMany.mock.calls.map(([a]) => a as { where: object; select?: { listingType?: boolean } })
    const stats = reads.filter(isStats)
    expect(stats).toHaveLength(1)
    expect(stats[0].where).toEqual(reads.find((a) => !isStats(a))!.where)
    expect(JSON.stringify(stats[0].where)).toContain('"startsWith":"Galaxy S26"')
  })

  it('below eight priced sale rows, a count of every live row instead', async () => {
    serve({ stats: [...nine.slice(0, 7), row(0), row(0), row(500, '$'), row(4_000_000, '₫', 'wanted')] })
    expect(await guideLiveLine(S26, 'en')).toBe(`Samsung Galaxy S26 models: 11 listings on ${SITE_NAME}.`)
    expect(await guideLiveLine(S26, 'vi')).toBe(`Các mẫu Samsung Galaxy S26: 11 tin trên ${SITE_NAME}.`)
  })

  it('a lane that fell through to the brand names the brand\'s phones, counted over the brand', async () => {
    serve({ stats: nine.slice(0, 5), line: 1 })
    expect(await guideLiveLine(S26, 'en')).toBe(`Samsung phones: 5 listings on ${SITE_NAME}.`)
    const stats = findMany.mock.calls.map(([a]) => a).filter(isStats)
    expect(JSON.stringify(stats[0].where)).not.toContain('startsWith')
  })

  it('a hire topic: counted only, in Ho Chi Minh City, however many prices it has', async () => {
    expect(guidePromo(BIKES)?.topic).toBe('motorbike-rental')
    expect(guidePromo(CARS)?.topic).toBe('car-rental')
    serve({ stats: [...nine, ...nine] })
    expect(await guideLiveLine(BIKES, 'en')).toBe(`Motorbikes to rent in Ho Chi Minh City: 18 listings on ${SITE_NAME}.`)
    expect(await guideLiveLine(CARS, 'vi')).toBe(`Ô tô cho thuê tại TP. Hồ Chí Minh: 18 tin trên ${SITE_NAME}.`)
  })

  it('the holdout arm reads nothing for it and says nothing; its lane is as before', async () => {
    const holdout = inArm('samsung-galaxy-s26-colours', 'holdout')
    serve({ stats: nine })
    expect(await guideLiveLine(holdout, 'en')).toBeNull()
    expect(findMany).not.toHaveBeenCalled()
    expect(renderToStaticMarkup(<>{await GuidePromoShelf({ promo: guidePromo(holdout)!, slug: holdout, liveLine: true })}</>)).toContain('c0')
    expect(findMany.mock.calls.map(([a]) => a).filter(isStats)).toEqual([])
  })

  it('a page whose description carries no sentence (a language folder\'s copy) reads no count; its own-language page reads one', async () => {
    serve({ stats: nine })
    const promo = guidePromo(S26)!
    expect(renderToStaticMarkup(<>{await GuidePromoShelf({ promo, slug: S26 })}</>)).toContain('c0')
    expect(renderToStaticMarkup(<>{await GuideMoreShelf({ promo, slug: S26, liveLine: false })}</>)).toBe('')
    expect(findMany.mock.calls.map(([a]) => a).filter(isStats)).toEqual([])
    await GuidePromoShelf({ promo, slug: S26, liveLine: true })
    expect(findMany.mock.calls.map(([a]) => a).filter(isStats)).toHaveLength(1)
  })

  it('no sentence, and no read for one, on a lane that names nothing: homes, goods, a price band, a shop', async () => {
    serve({ stats: nine })
    for (const base of ['apartments-for-rent-in-district-2', 'where-to-sell-used-items', 'cheapest-phones-to-buy', 'saigon-cribs-apartments']) {
      const slug = inArm(base, 'live')
      expect(guidePromo(slug), slug).not.toBeNull()
      expect(await guideLiveLine(slug, 'en'), slug).toBeNull()
    }
    expect(findMany).not.toHaveBeenCalled()
  })

  it('a housing guide reads its own homes, and its See all opens the same ones (2026-12-31: a studio guide opened on 24 to 54 million đ flats)', async () => {
    serve({ stats: [] })
    const seeAll = async (slug: string) => ((await GuidePromoShelf({ promo: guidePromo(slug)!, slug })) as { props: { seeAll: string } }).props.seeAll
    const studio = await seeAll('studio-apartment')
    const where = JSON.stringify(findMany.mock.calls[0][0].where)
    expect(where).toContain('aptType')
    expect(where).toContain('"lte":10000000')
    expect(studio).toBe('/?category=rentals&subcategory=apartment-rental&priceMin=2000000&priceMax=10000000&attr_aptType=studio')
    findMany.mockClear()
    const d3 = 'district-3-apartment-rents-ho-chi-minh-city'
    const district = await seeAll(d3)
    expect(JSON.stringify(findMany.mock.calls[0][0].where)).toContain('Quận 3')
    expect(district).toBe('/?category=rentals&subcategory=apartment-rental&district=d3')
  })

  it('a renting guide links the pages by district and bedrooms that are at the floor, and no other guide counts one', async () => {
    serve({ stats: [] })
    count.mockImplementation(async (a: { where: object }) => (JSON.stringify(a.where).includes('bedrooms:1') ? 10 : 9))
    const slug = 'apartments-for-rent-in-thao-dien-and-district-7'
    const lane = (await GuidePromoShelf({ promo: guidePromo(slug)!, slug })) as { props: { sizes: { href: string; place: { en: string } }[] } }
    expect(lane.props.sizes.map((s) => s.href)).toEqual(['/c/rentals/1-bedroom-district-2-thao-dien'])
    // Named as the page names itself: District 2 (Thao Dien), never the district's wider "District 2 (Thu Duc)".
    expect(lane.props.sizes[0].place.en).toBe('District 2 (Thao Dien)')
    expect(count).toHaveBeenCalledTimes(3)
    await GuidePromoShelf({ promo: guidePromo('serviced-apartment')!, slug: 'serviced-apartment' })
    expect(count).toHaveBeenCalledTimes(3)
  })

  it('no sentence without a lane, or without a brand name to print; the lane does not wait on the sentence', async () => {
    serve({ stats: nine, lane: 2, line: 0 })
    expect(await guideLiveLine(S26, 'en'), 'two cards: no lane').toBeNull()
    findFirst.mockResolvedValue(null)
    serve({ stats: nine })
    expect(await guideLiveLine(S26, 'en')).toBeNull()
    expect(renderToStaticMarkup(<>{await GuidePromoShelf({ promo: guidePromo(S26)!, slug: S26 })}</>)).toContain('c0')
  })

  it('⛔ a failed count read costs the sentence, never the lane: its cards still show, one line in the log except at build', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    try {
      findMany.mockImplementation(async (a: { select?: { listingType?: boolean } }) => { if (isStats(a)) throw new Error('down'); return cards(12) })
      expect(await guideLiveLine(S26, 'en')).toBeNull()
      expect(log).toHaveBeenCalledTimes(1)
      expect(log.mock.calls[0][0]).toBe('[guide-promo] read failed')
      expect(renderToStaticMarkup(<>{await GuidePromoShelf({ promo: guidePromo(S26)!, slug: S26, liveLine: true })}</>)).toContain('c0 c1')
      log.mockClear()
      vi.stubEnv('NEXT_PHASE', 'phase-production-build')
      expect(await guideLiveLine(S26, 'en')).toBeNull()
      expect(renderToStaticMarkup(<>{await GuidePromoShelf({ promo: guidePromo(S26)!, slug: S26, liveLine: true })}</>)).toContain('c0 c1')
      expect(log).not.toHaveBeenCalled()
    } finally {
      log.mockRestore()
    }
  })

  it('⛔ no Ho Chi Minh City count on a hire guide that fell through to the whole topic, or is about another place', async () => {
    const vinfast = inArm('vinfast-scooter-rental-saigon', 'live')
    expect(guidePromo(vinfast)?.picks?.length).toBe(3)
    // The VinFast and electric picks find nothing, so the lane is the whole topic: the sentence would not be about the guide.
    findMany.mockImplementation(async (a: { where: object; select?: { listingType?: boolean } }) => (isStats(a) ? nine : JSON.stringify(a.where).includes('ebike-rental"}') ? [] : cards(12)))
    expect(renderToStaticMarkup(<>{await GuidePromoShelf({ promo: guidePromo(vinfast)!, slug: vinfast, liveLine: true })}</>)).toContain('c0')
    expect(await guideLiveLine(vinfast, 'en')).toBeNull()
    const daNang = inArm('thue-xe-may-da-nang', 'live')
    expect(guidePromo(daNang)).toEqual({ topic: 'motorbike-rental' })
    serve({ stats: nine })
    expect(await guideLiveLine(daNang, 'vi')).toBeNull()
    expect(findMany.mock.calls.map(([a]) => a).filter(isStats)).toEqual([])
  })
})
