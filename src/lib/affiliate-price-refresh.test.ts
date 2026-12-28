import { describe, expect, it, vi } from 'vitest'
import { Prisma } from '@/generated/prisma/client'
import { licenceClearedSql } from './licence-stamp'
import { accessTradeGet, applyPriceChanges, applyStockReconcile, fetchFeedPrices, campaignsFromEnv, diffPrices, feedPrice, merchantNameFor, repairAffLink, type ExistingListing } from './affiliate-price-refresh'

const feed = (rows: [string, number, string | null][]) =>
  new Map(rows.map(([id, price, affiliateUrl]) => [id, { price, affiliateUrl }]))

describe('feedPrice', () => {
  it('prefers the discounted price when the discount flag is set', () => {
    expect(feedPrice({ price: 30_000_000, discount: 25_990_000, status_discount: 1 })).toBe(25_990_000)
  })
  it('ignores the discount when the flag is off', () => {
    expect(feedPrice({ price: 30_000_000, discount: 1, status_discount: 0 })).toBe(30_000_000)
  })
  // ⛔ A zero price renders as "Free / Miễn phí". Refusing it is the whole reason this is a
  // function and not an inline expression.
  it('refuses zero, negative and unparseable prices', () => {
    expect(feedPrice({ price: 0 })).toBeNull()
    expect(feedPrice({ price: -5 })).toBeNull()
    expect(feedPrice({ price: 'liên hệ' })).toBeNull()
    expect(feedPrice({})).toBeNull()
  })
})

describe('repairAffLink', () => {
  it('inserts the campaign id into the shape the feed hands out', () => {
    expect(repairAffLink('https://go.isclix.com/deep_link/123?url=x', '456'))
      .toBe('https://go.isclix.com/deep_link/123/456?url=x')
  })
  it('leaves an already well-formed link alone', () => {
    const ok = 'https://go.isclix.com/deep_link/123/456?url=x'
    expect(repairAffLink(ok, '999')).toBe(ok)
  })
  it('refuses a shape it does not recognise rather than shipping it', () => {
    expect(repairAffLink('https://example.com/whatever', '456')).toBeNull()
    expect(repairAffLink(undefined, '456')).toBeNull()
  })
})

describe('diffPrices', () => {
  const rows = (...l: ExistingListing[]) => l
  it('updates only what moved', () => {
    const r = diffPrices(
      rows({ id: 'a', externalId: 'SKU1', price: 100, affiliateUrl: 'L1' },
           { id: 'b', externalId: 'SKU2', price: 200, affiliateUrl: 'L2' }),
      feed([['SKU1', 150, 'L1'], ['SKU2', 200, 'L2']]),
    )
    expect(r.changes).toEqual([{ id: 'a', externalId: 'SKU1', from: 100, to: 150, affiliateUrl: null }])
    expect(r.unchanged).toBe(1)
  })
  it('carries a moved affiliate link even when the price held', () => {
    const r = diffPrices(rows({ id: 'a', externalId: 'SKU1', price: 100, affiliateUrl: 'OLD' }), feed([['SKU1', 100, 'NEW']]))
    expect(r.changes[0]).toMatchObject({ id: 'a', to: 100, affiliateUrl: 'NEW' })
  })
  // ⛔ The reason a listing absent from the feed is COUNTED and not hidden: one failed page of a
  // 49-page walk would otherwise read as thousands of delisted products.
  it('counts feed-absent listings without changing them', () => {
    const r = diffPrices(rows({ id: 'a', externalId: 'GONE', price: 100, affiliateUrl: 'L' }), feed([]))
    expect(r.changes).toEqual([])
    expect(r.missingFromFeed).toBe(1)
  })
  it('passes null for an unchanged link so the writer COALESCEs the existing one', () => {
    const r = diffPrices(rows({ id: 'a', externalId: 'SKU1', price: 100, affiliateUrl: 'L' }), feed([['SKU1', 120, 'L']]))
    expect(r.changes[0].affiliateUrl).toBeNull()
  })

  /**
   * The 2026-09-18 retire pass. `missingFromFeed` was computed and thrown away, so the feeds
   * declared `in_stock` about products the merchant had delisted — see feedStock.
   */
  it('nominates a delisted row only when it was genuinely absent from the walk', () => {
    const r = diffPrices(
      rows({ id: 'a', externalId: 'GONE', price: 100, affiliateUrl: 'L' }),
      feed([]),
      new Set<string>(),
    )
    expect(r.missingIds).toEqual(['a'])
  })

  /**
   * ⛔ THE CASE THAT MAKES `seenIds` NECESSARY. A row the merchant published at `price: 0` is
   * dropped by `feedPrice` and is therefore absent from `feed` — identical in shape to a delisting.
   * Retiring it would mark a live product sold over one bad night of merchant data.
   */
  it('does NOT nominate a row the walk saw but could not price', () => {
    const r = diffPrices(
      rows({ id: 'a', externalId: 'SKU1', price: 100, affiliateUrl: 'L' }),
      feed([]),
      new Set(['SKU1']),
    )
    expect(r.missingFromFeed).toBe(1)
    expect(r.missingIds).toEqual([])
  })

  it('nominates nothing at all when the caller cannot say what the walk saw', () => {
    const r = diffPrices(rows({ id: 'a', externalId: 'GONE', price: 100, affiliateUrl: 'L' }), feed([]))
    expect(r.missingIds).toEqual([])
  })

  it('reports the rows still in the feed, which is how a retired SKU comes back', () => {
    const r = diffPrices(
      rows({ id: 'a', externalId: 'SKU1', price: 100, affiliateUrl: 'L' }),
      feed([['SKU1', 100, 'L']]),
      new Set(['SKU1']),
    )
    expect(r.presentIds).toEqual(['a'])
  })
})

/**
 * ⛔ WHICH ROWS THE NIGHTLY PRICE WRITE MAY LAND ON (2026-10-01, review). It excluded only tombstones, so a
 * HIDDEN row — an ad-ban sweep or import-screen hide, journaled for --rollback (src/lib/journaled-hide.ts) —
 * had its price and "updatedAt" rewritten every night, and the rollback then refused it as "touched by a
 * later write". The guard is in the SQL (atomic with the write), so it is read off the statement itself.
 */
describe('applyPriceChanges', () => {
  const statementFor = async (changes: Parameters<typeof applyPriceChanges>[2]) => {
    const sqls: Prisma.Sql[] = []
    const written = await applyPriceChanges({ $executeRaw: async (q) => { sqls.push(q); return 1 } }, Prisma, changes)
    return { sqls, written }
  }

  it('writes ACTIVE and SOLD rows only — never a hidden, removed or any other status', async () => {
    const { sqls } = await statementFor([{ id: 'h1', externalId: 'X', from: 100, to: 120, affiliateUrl: null }])
    expect(sqls).toHaveLength(1)
    const where = sqls[0].sql.replace(/\s+/g, ' ').match(/WHERE (.*?)\s*$/)![1]
    // An ALLOWLIST on l.status, ANDed to the id join: exactly the two states this job moves rows between.
    expect(where).toMatch(/^l\.id = v\.id AND l\.status IN \('[a-z]+'(, '[a-z]+')*\)$/)
    const allowed = [...where.matchAll(/'([a-z]+)'/g)].map((m) => m[1]).sort()
    expect(allowed).toEqual(['active', 'sold'])
    for (const st of ['hidden', 'removed', 'stale', 'draft']) expect(allowed, st).not.toContain(st)
    // The write itself is unchanged: price + COALESCEd link + updatedAt, values bound, never interpolated.
    expect(sqls[0].sql).toMatch(/SET price = v\.price,\s+"affiliateUrl" = COALESCE\(v\.aff, l\."affiliateUrl"\),\s+"updatedAt" = now\(\)/)
    expect(sqls[0].values).toEqual(['h1', 120, null])
  })

  it('chunks at 500 rows, every chunk carrying the same guard', async () => {
    const many = Array.from({ length: 1001 }, (_, i) => ({ id: `l${i}`, externalId: `X${i}`, from: 1, to: 2, affiliateUrl: null }))
    const { sqls, written } = await statementFor(many)
    expect(sqls).toHaveLength(3)
    expect(written).toBe(3)
    for (const q of sqls) expect(q.sql).toContain("l.status IN ('active', 'sold')")
  })
})

describe('applyStockReconcile', () => {
  it('a restore carries the licence check\'s guard, as every status change back to active; a retire needs none', async () => {
    const sqls: { sql: string; values: unknown[] }[] = []
    await applyStockReconcile({ $executeRaw: async (q) => { sqls.push(q); return 1 } }, Prisma, { retire: ['r1'], restore: ['b1'] })
    const [retire, restore] = sqls
    expect(restore.sql).toContain(`AND ${licenceClearedSql()}`)
    expect(restore.values).toEqual(['b1'])
    expect(retire.sql).not.toContain('verificationMethod')
  })
})

describe('merchantNameFor', () => {
  it('an unmapped campaign falls back to its slug', () => {
    expect(merchantNameFor('other_cps')).toBe('other_cps')
  })

  /**
   * ⛔ EVERY CAMPAIGN IMPORTED UNDER A `--name` MUST BE HERE, because the miss is SILENT and
   * permanent: the cron looks the storefront up by this name, finds nothing, records
   * `no_storefront`, and those listings keep their import-day price forever. Measured
   * 2026-09-09 — `ben` and `dienthoaivui` had never once been refreshed.
   */
  it('the two used shelves the owner brought back (2026-11-14) map to their storefronts again', () => {
    // Hidden 2026-10-13 ("remove all accesstrade products"), back 2026-11-14 ("import all 2nd hand one with comission"),
    // under the storefront names they always had — the cron finds them by exactly these strings.
    expect(merchantNameFor('cellphones_cps')).toBe('CellphoneS')
    expect(merchantNameFor('dienthoaivui')).toBe('Điện Thoại Vui')
  })

  /**
   * ⛔ SECOND-HAND FOCUS, 2026-10-03: every Tiki and BỀN COMPUTER row is hidden, so their campaigns are
   * out of the map. A stale env entry then resolves to the bare slug — no storefront has that name —
   * and the route reports `no_storefront` instead of walking a whole feed for rows it may not touch.
   */
  it('a retired campaign falls back to its slug, which names no storefront', () => {
    expect(merchantNameFor('tiki_creator')).toBe('tiki_creator')
    expect(merchantNameFor('ben')).toBe('ben')
  })

  it('falls back to the slug for an unmapped campaign, rather than inventing a name', () => {
    expect(merchantNameFor('shopee_cps')).toBe('shopee_cps')
  })

  /**
   * ⛔ REGRESSION GUARD FOR A REAL DEFECT, not a hypothetical. When this was an object literal,
   * `MERCHANT_NAMES[campaign] ?? campaign` read through Object.prototype and returned a FUNCTION
   * for these slugs — `??` only catches null/undefined, and an inherited method is neither. The
   * signature says `string`. Do not "simplify" the Map back to an object literal.
   */
  it('falls back to the slug for inherited Object properties, not to a function', () => {
    for (const slug of ['constructor', 'toString', 'hasOwnProperty', 'valueOf', '__proto__']) {
      expect(merchantNameFor(slug)).toBe(slug)
    }
  })
})

describe('campaignsFromEnv', () => {
  // ⛔ The route used to fall back to 'cellphones_cps' on an empty value, so "stop the job" re-armed it.
  it('unset or empty means no campaigns at all — never a default', () => {
    expect(campaignsFromEnv(undefined)).toEqual([])
    expect(campaignsFromEnv(null)).toEqual([])
    expect(campaignsFromEnv('')).toEqual([])
    expect(campaignsFromEnv(' , ,')).toEqual([])
  })
  it('trims, drops empties and de-duplicates, keeping the order', () => {
    expect(campaignsFromEnv(' cellphones_cps, dienthoaivui,,cellphones_cps ')).toEqual(['cellphones_cps', 'dienthoaivui'])
  })
})

describe('accessTradeGet — a 429 is a wait, not a failure (measured 2026-11-14)', () => {
  const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })
  it('waits what the API asks, growing per attempt, then returns the answer', async () => {
    const answers = [json(429, { retry_after: 1.0 }), json(429, { retry_after: 1.0 }), json(200, { data: [] })]
    const calls: string[] = []
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async (u) => { calls.push(String(u)); return answers.shift()! })
    const waits: number[] = []
    const res = await accessTradeGet('https://api.accesstrade.vn/v1/datafeeds?page=2', 'k', { sleep: async (ms) => { waits.push(ms) } })
    expect(res.status).toBe(200)
    expect(calls).toHaveLength(3)
    expect(waits).toEqual([1_000, 2_000])
    fetchMock.mockRestore()
  })
  it('gives up after `tries` retries and hands back the 429, so the caller fails loudly', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => json(429, { retry_after: 1 }))
    const res = await accessTradeGet('u', 'k', { tries: 2, sleep: async () => {} })
    expect(res.status).toBe(429)
    expect(fetchMock).toHaveBeenCalledTimes(3)
    fetchMock.mockRestore()
  })
  it('does not retry anything but a 429', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => json(500, {}))
    const res = await accessTradeGet('u', 'k', { sleep: async () => { throw new Error('should not wait') } })
    expect(res.status).toBe(500)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    fetchMock.mockRestore()
  })
  // The nightly job's budget (codex, diff review round 4): no wait crosses it and no fetch outlives it.
  it('with a deadline, never waits past it: the 429 in hand is the answer', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => json(429, { retry_after: 1 }))
    const timeout = vi.spyOn(AbortSignal, 'timeout')
    const res = await accessTradeGet('https://api.accesstrade.vn/v1/datafeeds', 'k', { deadline: 1_500, now: () => 1_000, sleep: async () => { throw new Error('should not wait') } })
    expect(res.status).toBe(429)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(timeout).toHaveBeenCalledWith(500)
    fetchMock.mockRestore(); timeout.mockRestore()
  })
  it('a fractional deadline (a split budget) still hands AbortSignal.timeout whole milliseconds — Node throws on a fraction', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => json(200, { data: [] }))
    const timeout = vi.spyOn(AbortSignal, 'timeout')
    const res = await accessTradeGet('https://api.accesstrade.vn/v1/datafeeds', 'k', { deadline: 1_500.5, now: () => 1_000 })
    expect(res.status).toBe(200)
    expect(timeout.mock.calls.map((c) => Number.isInteger(c[0]))).toEqual([true])                                     // whole milliseconds
    timeout.mockRestore()
    // The premise: Node throws on a fraction (Bun accepts one; the whole-millisecond rule holds for both runtimes).
    if (!process.versions.bun) expect(() => AbortSignal.timeout(500.5)).toThrow()
    expect(fetchMock.mock.calls[0][1]?.signal).toBeInstanceOf(AbortSignal)
    fetchMock.mockRestore()
  })
  it('with the deadline already gone, makes no call at all and says so', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch')
    await expect(accessTradeGet('https://api.accesstrade.vn/v1/datafeeds', 'k', { deadline: 1_000, now: () => 1_000 })).rejects.toThrow(/out of time before \/v1\/datafeeds/)
    expect(fetchMock).not.toHaveBeenCalled()
    fetchMock.mockRestore()
  })
})

describe('fetchFeedPrices — the unpriced SKUs ride along with their names (codex, gate round 4)', () => {
  it('drops a row with no usable price from the prices but hands back what the shop calls it', async () => {
    const page = { total: 2, data: [
      { sku: 'a', price: 13_590_000, name: 'iPhone 12 - Cũ đẹp', url: 'https://cellphones.com.vn/a-cu.html', aff_link: '' },
      { sku: 'b', price: 0, name: 'iPhone 17 Pro Max VN/A', url: 'https://cellphones.com.vn/b.html', aff_link: '' },
    ] }
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response(JSON.stringify(page), { status: 200 }))
    const out = await fetchFeedPrices('cellphones_cps', 'k', '1')
    expect([...out.prices.keys()]).toEqual(['a'])
    expect([...out.unpriced]).toEqual([['b', { name: 'iPhone 17 Pro Max VN/A', url: 'https://cellphones.com.vn/b.html' }]])
    expect(out.dropped).toBe(1)
    expect(out.seenIds.has('b')).toBe(true)
    fetchMock.mockRestore()
  })
  it('a SKU listed twice with prices keeps its FIRST priced row — the importer\'s rule (codex, gate round 12)', async () => {
    const page = { total: 2, data: [
      { sku: 'x', price: 9_990_000, name: 'iPhone 12 - Cũ đẹp', url: 'https://cellphones.com.vn/x-cu.html', aff_link: '' },
      { sku: 'x', price: 20_990_000, name: 'iPhone 17 Pro Max VN/A', url: 'https://cellphones.com.vn/x.html', aff_link: '' },
    ] }
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response(JSON.stringify(page), { status: 200 }))
    const out = await fetchFeedPrices('cellphones_cps', 'k', '1')
    expect(out.prices.get('x')).toMatchObject({ price: 9_990_000, name: 'iPhone 12 - Cũ đẹp' })
    fetchMock.mockRestore()
  })
  // codex, gate round 5: a SKU listed twice — once unpriced, once priced — is judged by its priced row, in either order.
  it.each([['unpriced first', [0, 1]], ['priced first', [1, 0]]] as const)('a SKU the feed lists priced AND unpriced is only in the prices (%s)', async (_, order) => {
    const rows = [
      { sku: 'x', price: 0, name: 'iPhone 17 Pro Max VN/A', url: 'https://cellphones.com.vn/x.html', aff_link: '' },
      { sku: 'x', price: 9_990_000, name: 'iPhone 12 - Cũ đẹp', url: 'https://cellphones.com.vn/x-cu.html', aff_link: '' },
    ]
    const page = { total: 2, data: order.map((i) => rows[i]) }
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async () => new Response(JSON.stringify(page), { status: 200 }))
    const out = await fetchFeedPrices('cellphones_cps', 'k', '1')
    expect(out.prices.get('x')?.price).toBe(9_990_000)
    expect(out.unpriced.has('x')).toBe(false)
    fetchMock.mockRestore()
  })
})
