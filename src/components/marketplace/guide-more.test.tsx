import { beforeEach, describe, expect, it, vi } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'

/** The row at the end of a guide (guide-promo.tsx GuideMoreShelf, 2026-12-20): the topic's NEXT listings, never one the row under the intro shows. */
const findMany = vi.hoisted(() => vi.fn())
vi.mock('@/lib/db', () => ({ db: { listing: { findMany }, handle: { findUnique: vi.fn() } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object) => w }))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (l: object) => l }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: object[]) => l }))
vi.mock('@/lib/model-pages', () => ({ guideModel: () => undefined, modelHubPath: () => '/price', modelPagePath: () => '/price/x', modelPagesWhere: async () => [] }))
vi.mock('./guide-promo-lane', () => ({
  GuidePromoLane: ({ cards, more, seeAll, action }: { cards: { id: string }[]; more?: boolean; seeAll: string; action?: string }) => (
    <div data-more={String(!!more)} data-see-all={seeAll} data-action={action}>{cards.map((c) => c.id).join(' ')}</div>
  ),
}))
import { GuideMoreShelf, GuidePromoShelf } from './guide-promo'

const rows = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `l${i}`, title: `Flat ${i}`, subcategorySlug: 'apartment-rental' }))
const ids = (html: string) => html.match(/>([^<]*)</)![1].split(' ')
const draw = async (el: Promise<React.ReactElement | null>) => renderToStaticMarkup(<>{await el}</>)

describe('GuideMoreShelf', () => {
  beforeEach(() => { findMany.mockReset() })
  const serve = (n: number) => findMany.mockImplementation(async ({ take }: { take: number }) => rows(n).slice(0, take))

  it('shows the next twelve, none of them in the first row, with no second action', async () => {
    serve(40)
    const promo = { topic: 'homes' as const, action: 'post-home' as const }
    const first = ids(await draw(GuidePromoShelf({ promo })))
    const html = await draw(GuideMoreShelf({ promo, slug: 'x' }))
    expect(first).toHaveLength(12)
    expect(ids(html)).toHaveLength(12)
    expect(ids(html).filter((id) => first.includes(id))).toEqual([])
    expect(html).toContain('data-more="true"')
    expect(html).toContain('data-see-all="/c/rentals/ho-chi-minh-city"')
    expect(html).not.toContain('data-action')
  })

  it('never shows two listings of one title', async () => {
    findMany.mockImplementation(async ({ take }: { take: number }) => rows(40).map((r, i) => (i >= 12 ? { ...r, title: `Duplex ${i % 5}` } : r)).slice(0, take))
    expect(ids(await draw(GuideMoreShelf({ promo: { topic: 'homes' }, slug: 'x' })))).toEqual(['l12', 'l13', 'l14', 'l15', 'l16'])
  })

  it('is left out when fewer than four are left, when the first row is, and for a partner\'s shop', async () => {
    serve(15)
    expect(await draw(GuideMoreShelf({ promo: { topic: 'homes' }, slug: 'x' }))).toBe('')
    serve(2)
    expect(await draw(GuideMoreShelf({ promo: { topic: 'homes' }, slug: 'x' }))).toBe('')
    serve(40)
    expect(await draw(GuideMoreShelf({ promo: { shop: 'saigoncribs' }, slug: 'x' }))).toBe('')
  })

  it('with mixSellers, one home of each seller stands before the second of any (the HCMC Rent Index)', async () => {
    findMany.mockImplementation(async ({ take }: { take: number }) => rows(30).map((r, i) => ({ ...r, sellerId: i < 20 ? 'big' : `s${i}` })).slice(0, take))
    const promo = { topic: 'homes' as const, mixSellers: true, picks: [{ sub: 'apartment-rental', priceMin: 4_000_000, priceMax: 8_500_000 }, {}] }
    const html = await draw(GuidePromoShelf({ promo }))
    expect(html).toContain('data-see-all="/?category=rentals&amp;subcategory=apartment-rental&amp;priceMin=4000000&amp;priceMax=8500000"')
    expect(ids(html)).toEqual(['l0', ...Array.from({ length: 10 }, (_, i) => `l${20 + i}`), 'l1'])
    expect(JSON.stringify(findMany.mock.calls[0][0].where)).toContain('"price":{"gte":4000000,"lte":8500000}')
  })
})
