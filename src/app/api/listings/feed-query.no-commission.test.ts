import { describe, expect, it, vi } from 'vitest'

/**
 * `noCommission` — THE MCP SERVER'S SEARCH LEAVES COMMISSION LISTINGS OUT IN THE QUERY (owner 2026-12-01, Manufact policy
 * review), so its `total` and paging count only what it serves. Only that caller asks; the site's feed is unchanged. The
 * predicate must keep every ordinary listing: they have NO outbound link, and SQL's NOT over a NULL column is NULL.
 */
vi.mock('@/lib/db', () => ({
  db: {
    listing: { groupBy: vi.fn(async () => []) },
    category: { findUnique: vi.fn(async () => null) },
  },
}))
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: unknown) => w,
  marketplaceListingScope: async () => ({}),
  teacherExclusion: async () => null,
}))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (r: unknown) => r }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: unknown) => l }))

import { NOT_COMMISSION_WHERE, buildFeedFilters, resolveFeedFilters } from './feed-query'
import { commissionUrlPrefixes, isCommissionLink } from '@/lib/affiliate-commission'

type Pred = { OR?: Array<{ affiliateUrl?: unknown; NOT?: { OR: Array<{ affiliateUrl: { startsWith: string; mode: string } }> } }> }

/** The predicate, read as SQL would: null keeps the row; otherwise a row is kept unless a prefix matches (case-insensitive). */
const keeps = (url: string | null) => {
  const [isNull, not] = (NOT_COMMISSION_WHERE as Pred).OR!
  if (url === null) return isNull.affiliateUrl === null
  return !not.NOT!.OR.some((c) => url.toLowerCase().startsWith(c.affiliateUrl.startsWith.toLowerCase()))
}

describe('buildFeedFilters — noCommission', () => {
  it('is in the AND array only when asked, in both of resolveFeedFilters\' readings', async () => {
    const plain = await buildFeedFilters(new URLSearchParams('q=iphone'))
    expect(plain.andFilters).not.toContain(NOT_COMMISSION_WHERE)
    const asked = await buildFeedFilters(new URLSearchParams('q=iphone'), { noCommission: true })
    expect(asked.andFilters).toContain(NOT_COMMISSION_WHERE)
    expect(asked.where).toEqual({ AND: asked.andFilters })
    const resolved = await resolveFeedFilters(new URLSearchParams('q=iphone'), { noCommission: true })
    expect(resolved.andFilters).toContain(NOT_COMMISSION_WHERE)
  })

  it('keeps every listing without an outbound link or with a non-commission one, and drops what isCommissionLink flags', () => {
    expect(commissionUrlPrefixes.length).toBeGreaterThan(0)
    for (const url of [null, 'https://shopee.vn/x?aff=1', 'https://batdongsan.com.vn/ad/1', 'https://mioto.vn/car/2', 'https://notgo.isclix.com.evil/x']) {
      expect(keeps(url), String(url)).toBe(true)
    }
    for (const url of ['https://go.isclix.com/deep_link/1/2?url=x', 'https://www.shorten.asia/abc', 'http://click.accesstrade.vn/x', 'HTTPS://GO.ISCLIX.COM/deep_link/1']) {
      expect(isCommissionLink(url), url).toBe(true)
      expect(keeps(url), url).toBe(false)
    }
  })
})
