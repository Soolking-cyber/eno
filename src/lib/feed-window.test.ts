import { describe, it, expect, vi, beforeEach } from 'vitest'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { feedPagePlan, seatOrder } from './feed-window'
import { JOB_SELLER_IDS } from './job-listing'
import { GOODS_CATEGORY_SLUGS, SHARED_SEAT_SELLERS } from './feed-diversity'

/** The vehicle storefronts' shared seat, exactly as the window reads it (feed-diversity.test.ts holds it equal to the importer's). */
const VEHICLE_SELLER_IDS = [...SHARED_SEAT_SELLERS['vehicle-rentals']]
/** eno's car rental partners (2026-11-17): a seat of their own, empty in these cases unless a test says otherwise. */
const CAR_PARTNER_SELLER_IDS = [...SHARED_SEAT_SELLERS['car-partners']]
const MOTO_PARTNER_SELLER_IDS = [...SHARED_SEAT_SELLERS['moto-partners']]
const HOUSING_PARTNER_SELLER_IDS = [...SHARED_SEAT_SELLERS['housing-partners']]

/**
 * ⛔ THESE TESTS EXIST BECAUSE FOUR REVIEWERS INDEPENDENTLY REFUTED THE FIRST CUT AND NOTHING IN
 * THE SUITE COULD HAVE CAUGHT ANY OF IT. `feed-diversity.test.ts` covers `mergeRoundRobin`, a pure
 * helper that was never wrong; every real defect lived in `diverseFeedWindow`, which touches the
 * database and so had no test at all. Each case below is one of those defects, measured first.
 */

const groupBy = vi.fn()
const findMany = vi.fn()
const aggregate = vi.fn()
/**
 * ⛔ PRISMA 8, FAKED AT THE QUERY CHAIN (docs/prisma8-move.md, "The feed engine", review 2). where8From7 / orderBy8From7 /
 * select8From7 hand back the Prisma 7 values they were given, and each chain the engine builds is replayed as the Prisma 7
 * call it replaced — `findMany` / `groupBy` / `aggregate` above — so every case below still asserts on the filter, order
 * and limit the engine asked for, and still injects failures and moved rows where it needs them. Prisma 8 returns groups
 * unordered and the engine sorts them, so a mocked group with no `_max` is given a best rank by its position (the mock's
 * order). PHASE 2 (the card reads by id) is answered from the rows the reads returned (`seen`), recorded in `cardReads`,
 * and never counted as a fan-out read. The same engine on a REAL Postgres: feed-window.pg8.test.ts and
 * api/listings/route.goods-seats.test.ts.
 */
vi.mock('./where8/from7', () => ({
  where8From7: (_m: string, w: unknown) => {
    if (fault.refuse?.(JSON.stringify(w))) throw new Error('where8From7: a shape it does not cover')
    return { p7: w }
  },
}))
vi.mock('./where8/order7', () => ({ orderBy8From7: (_m: string, o: unknown) => ({ p7: o }) }))
vi.mock('./where8/select7', () => ({ select8From7: (_m: string, q: { selectP7: (sel: unknown) => unknown }, sel: unknown) => q.selectP7(sel) }))
vi.mock('./db8', () => ({
  db8: { orm: { public: { Listing: listing({}), Category: { select: () => ({ all: async () => [...seenSlugs].map((slug) => ({ id: `cat:${slug}`, slug })) }) } } } },
}))
type Chain = { where?: any; orderBy?: unknown; take?: number; skip?: number; select?: unknown }
/** Faults a case injects: a filter the compiler refuses (thrown while the query is BUILT), a failed card read. */
const fault: { refuse: ((where: string) => boolean) | null; cards: number; message: string } = { refuse: null, cards: 0, message: 'connection reset' }
const seen = new Map<string, any>()
const seenSlugs = new Set<string>()
const cardReads: Array<{ kind: 'scope' | 'cards'; where: any }> = []
/** Ids the phase-2 SCOPE read no longer returns — a row unpublished between the phases. */
const unpublished = new Set<string>()
/** Phase-1 rows carry `categoryId`; a mocked row given only `category.slug` gets the id the fake Category read maps back. */
function remember(rows: unknown) {
  if (!Array.isArray(rows)) return rows
  return rows.map((r: any) => {
    const slug = r?.category?.slug
    if (slug) seenSlugs.add(slug)
    const row = slug && r.categoryId === undefined ? { ...r, categoryId: `cat:${slug}` } : r
    seen.set(row.id, row)
    return row
  })
}
/** A callback filter (`(l) => l.id.in(ids)`) read back as the Prisma 7 object it means. */
const recorder = new Proxy({}, { get: (_t, col: string) => ({ in: (v: unknown[]) => ({ [col]: { in: v } }), eq: (v: unknown) => ({ [col]: v }) }) })
function listing(q: Chain): any {
  const next = (patch: Chain) => listing({ ...q, ...patch })
  return {
    where: (w: any) => next({ where: typeof w === 'function' ? w(recorder) : w.p7 }),
    orderBy: (o: any) => next({ orderBy: o.p7 }),
    limit: (n: number) => next({ take: n }),
    offset: (n: number) => next({ skip: n }),
    select: (...cols: string[]) => next({ select: Object.fromEntries(cols.map((c) => [c, true])) }),
    selectP7: (sel: unknown) => next({ select: sel }),
    all: async () => {
      const ids: string[] | undefined = q.where?.id?.in ?? q.where?.AND?.[1]?.id?.in
      if (ids) {
        const kind = q.where.AND ? 'scope' as const : 'cards' as const
        cardReads.push({ kind, where: q.where })
        if (kind === 'cards' && fault.cards > 0) {
          fault.cards--
          throw new Error(fault.message)
        }
        const live = ids.filter((id) => seen.has(id) && !(kind === 'scope' && unpublished.has(id)))
        return kind === 'scope' ? live.map((id) => ({ id })) : live.map((id) => seen.get(id))
      }
      return remember(await findMany({ where: q.where, orderBy: q.orderBy, take: q.take, ...(q.skip !== undefined ? { skip: q.skip } : {}), select: q.select }))
    },
    aggregate: async () => ({ best: (await aggregate({ where: q.where, _max: { rankScore: true } }))._max.rankScore }),
    groupBy: (by: string) => ({
      aggregate: async () => ((await groupBy({ by: [by], where: q.where, _max: { rankScore: true } })) as any[])
        .map((g, i) => ({ sellerId: g.sellerId, best: g._max?.rankScore ?? 1 - i / 1000 })),
    }),
  }
}
// The window must carry the licensing scope; the identity here lets a test assert it was applied.
const scopeOpts: unknown[] = []
vi.mock('./edition-scope', () => ({
  scopedListingWhere: async (w: unknown, opts?: unknown) => {
    scopeOpts.push(opts)
    return { AND: [w, { sellerId: { notIn: ['desk'] } }] }
  },
}))

const { diverseFeedHead, diverseFeedWindow, feedPageAfterHead, __resetFeedWindowCache } = await import('./feed-window')

const RANK_DESC = [{ rankScore: 'desc' as const }, { id: 'desc' as const }]
const row = (id: string, sellerId: string) => ({ id, sellerId })

/** A seller with `n` rows, ids `<seller>-0…`. */
const stock = (sellerId: string, n: number) => Array.from({ length: n }, (_, i) => row(`${sellerId}-${i}`, sellerId))

beforeEach(() => {
  __resetFeedWindowCache()
  groupBy.mockReset()
  findMany.mockReset()
  aggregate.mockReset()
  scopeOpts.length = 0
  seen.clear()
  seenSlugs.clear()
  cardReads.length = 0
  unpublished.clear()
  fault.refuse = null
  fault.cards = 0
  fault.message = 'connection reset'
})

/**
 * ⛔ /c/teachers WAS EMPTY (disc-03 / rentals-01): the page scoped its own `where` with `{ teachers: true }`,
 * and the window re-applied the scope WITHOUT it — the default teacher exclusion emptied the page. The
 * opt-in is optional and off by default, so home and storefront windows keep excluding teachers.
 */
describe('diverseFeedWindow — the teacher opt-in', () => {
  it('re-applies the scope with the default exclusion unless the caller opts in', async () => {
    findMany.mockResolvedValue([])
    groupBy.mockResolvedValue([])
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(scopeOpts).toEqual([undefined])
    await diverseFeedWindow({ status: 'active', categoryId: 't' }, RANK_DESC, { teachers: true })
    expect(scopeOpts).toEqual([undefined, { teachers: true }])
  })
})

describe('diverseFeedWindow', () => {
  /**
   * ⛔ THE DEFECT THAT SHIPPED IN THE FIRST CUT, AND THE ONE THAT WAS INVISIBLE. Groups were sorted
   * in JS by `row[0].rankScore` — a field `LISTING_CARD_SELECT` does not select: `undefined` on every
   * card row, so every group tied and the ordering collapsed to ascending `id`, silently. The ranking
   * reads each group's MAX `rankScore` — since the Prisma 8 move sorted here (Prisma 8 cannot order
   * groups by an aggregate and returns every group, in no order): best first, `sellerId` desc on a tie,
   * the twelve best kept. ⚠️ The cap must follow the sort: `slice(0, 12)` of an unordered list could
   * drop the top-ranked seller, and a different one on the SSR render than on the API call.
   */
  it('⛔ KEEPS THE TWELVE SELLERS WITH THE BEST `rankScore`, BEST FIRST — NOT THE FIRST TWELVE GROUPS RETURNED', async () => {
    // Fourteen groups in no particular order; two tie at 0.5 (`sellerId` desc breaks it: 'p' before 'k').
    const best: Record<string, number> = { a: 0.1, b: 0.9, c: 0.3, d: 0.8, e: 0.05, f: 0.7, g: 0.6, h: 0.65, k: 0.5, p: 0.5, q: 0.2, r: 0.4, s: 0.35, t: 0.45 }
    groupBy.mockResolvedValue(Object.entries(best).map(([sellerId, rankScore]) => ({ sellerId, _max: { rankScore } })))
    findMany.mockImplementation(async ({ where }: any) => {
      const s = where?.AND?.[1]?.sellerId
      return s ? stock(s, 30) : []
    })
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(groupBy.mock.calls[0][0]._max).toEqual({ rankScore: true })
    // The round-robin deals the groups in their ranked order, so its first round IS that order.
    expect(win.slice(0, 12).map((r: any) => r.sellerId)).toEqual(['b', 'd', 'f', 'h', 'g', 'p', 'k', 't', 'r', 's', 'c', 'q'])
    expect(new Set(win.map((r: any) => r.sellerId)).has('a')).toBe(false)
    expect(new Set(win.map((r: any) => r.sellerId)).has('e')).toBe(false)
  })

  /**
   * ⛔ THE LICENSING BOUNDARY, AND THE CACHE KEY IS PART OF IT. The two editions differ only by
   * this exclusion, so a window keyed on the caller's raw predicate could serve the marketplace a
   * head built for the services edition — visa SKUs on a licensed sàn TMĐT, out of a cache.
   */
  it('⛔ CARRIES THE EDITION SCOPE INTO EVERY READ', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    const scoped = { AND: [{ status: 'active' }, { sellerId: { notIn: ['desk'] } }] }
    expect(groupBy.mock.calls[0][0].where).toEqual(scoped)
    for (const [arg] of findMany.mock.calls) expect(arg.where.AND[0]).toEqual(scoped)
  })

  /**
   * PHASE 2 (the cards, by id): the SCOPE read carries the same `scoped` predicate, AND-ed with the window's ids, and a card
   * is kept only if that read returns its id — so a row unpublished between the phases is dropped, and nothing shifts.
   */
  it('⛔ phase 2 rechecks the scope, and drops a row that left it between the phases', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    unpublished.add('a-1')
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    const scoped = { AND: [{ status: 'active' }, { sellerId: { notIn: ['desk'] } }] }
    const scopeReads = cardReads.filter((r) => r.kind === 'scope')
    expect(scopeReads).toHaveLength(1)
    expect(scopeReads[0]!.where.AND[0]).toEqual(scoped)
    expect(win.map((r: any) => r.id)).not.toContain('a-1')
    // Everything else in its place: the dealt order minus that one row.
    expect(win.slice(0, 4).map((r: any) => r.id)).toEqual(['a-0', 'b-0', 'b-1', 'a-2'])
    expect(win).toHaveLength(59)
  })

  it('a card read that fails once is tried again: the page is served', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    const err = vi.spyOn(console, 'error').mockImplementation(() => {})
    fault.cards = 1
    expect(await diverseFeedWindow({ status: 'active' }, RANK_DESC)).toHaveLength(60)
    expect(cardReads.filter((r) => r.kind === 'cards')).toHaveLength(2)
    err.mockRestore()
  })

  it('a card read that TIMED OUT is not tried again: a stalled database gets no second wait', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    fault.cards = 1
    fault.message = 'timeout exceeded when trying to connect'
    await expect(diverseFeedWindow({ status: 'active' }, RANK_DESC)).rejects.toThrow('timeout exceeded')
    expect(cardReads.filter((r) => r.kind === 'cards')).toHaveLength(1)
  })

  it('⛔ a card read that fails twice fails the request — and is not memoized: the next request builds again', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    const err = vi.spyOn(console, 'error').mockImplementation(() => {})
    fault.cards = 2
    await expect(diverseFeedWindow({ status: 'active' }, RANK_DESC)).rejects.toThrow('connection reset')
    err.mockRestore()
    const before = groupBy.mock.calls.length
    expect(await diverseFeedWindow({ status: 'active' }, RANK_DESC)).toHaveLength(60)
    expect(groupBy.mock.calls.length).toBe(before + 1)
  })

  it('⛔ a filter the compiler refuses is a FAILED READ, not a thrown request: the seller reads fall back to one query', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    // A seller read names one seller (a string); the fallback reads the scope alone (its `sellerId` is the `notIn`).
    findMany.mockImplementation(async ({ where }: any) => (typeof where?.AND?.[1]?.sellerId === 'string' ? stock(where.AND[1].sellerId, 30) : stock('fallback', 60)))
    const err = vi.spyOn(console, 'error').mockImplementation(() => {})
    fault.refuse = (w) => w.includes('"sellerId":"b"')
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(win.every((r: any) => r.sellerId === 'fallback')).toBe(true)
    err.mockRestore()
  })

  it('phase 2 reads once per build, and not at all on a memo hit', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(cardReads.map((r) => r.kind).sort()).toEqual(['cards', 'scope'])
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(cardReads).toHaveLength(2)
  })

  /**
   * ⛔ THE HEAD MUST BE THE SAME HEAD ON PAGE 5 AS ON PAGE 1. Every page past the window excludes
   * "the ids the window served", so a head that is recomputed per request is an assumption about
   * the database rather than a guarantee — and a transient failure at offset 120 that swapped in a
   * different head is exactly how the 23-repeat bug came back.
   */
  it('⛔ COMPUTES THE WINDOW ONCE AND REUSES IT ACROSS PAGES', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    const first = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    const calls = groupBy.mock.calls.length + findMany.mock.calls.length
    const second = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(second.map((r: any) => r.id)).toEqual(first.map((r: any) => r.id))
    expect(groupBy.mock.calls.length + findMany.mock.calls.length).toBe(calls)
  })

  /** A different predicate is a different window — the memo must not answer for it. */
  it('keys the memo on the predicate, so a filtered feed gets its own window', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    const after = groupBy.mock.calls.length
    await diverseFeedWindow({ status: 'active', categoryId: 'c1' }, RANK_DESC)
    expect(groupBy.mock.calls.length).toBe(after + 1)
  })

  /**
   * ⛔ A PARTIAL FAN-OUT IS NOT A WINDOW. Catching per query and substituting `[]` would silently
   * drop a seller and produce a head no other request agrees with. All sellers or none — and
   * "none" is the single-query window, not a 500 on the busiest public endpoint in the app.
   */
  it('⛔ FALLS BACK TO ONE QUERY WHEN ANY SELLER READ FAILS, RATHER THAN SERVING A PARTIAL HEAD', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany
      .mockRejectedValueOnce(new Error('connection reset'))
      .mockResolvedValue(stock('fallback', 60))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(win).toHaveLength(60)
    expect(win.every((r: any) => r.sellerId === 'fallback')).toBe(true)
  })

  it('falls back to one query when the groupBy fails, or when there is only one seller', async () => {
    groupBy.mockResolvedValue(null as never)
    groupBy.mockRejectedValueOnce(new Error('nope'))
    findMany.mockResolvedValue(stock('only', 60))
    expect(await diverseFeedWindow({ status: 'active' }, RANK_DESC)).toHaveLength(60)

    __resetFeedWindowCache()
    groupBy.mockReset()
    groupBy.mockResolvedValue([{ sellerId: 'only' }])
    findMany.mockClear()
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(findMany).toHaveBeenCalledTimes(1)
  })

  /**
   * ⛔ THE GROUP RANKING IS COMPUTED FROM `rankScore`, SO THIS SERVES ONLY THE SORT THAT ORDERS BY
   * IT. `diversityAppliesTo()` gates the callers to the default sort today; this is what keeps the
   * two honest if anyone widens it — on a price sort the fan-out would rank groups by a field the
   * rows are not sorted by, which is worse than no diversity at all.
   */
  it('⛔ DECLINES TO DIVERSIFY ANY SORT IT CANNOT RANK GROUPS FOR', async () => {
    findMany.mockResolvedValue(stock('a', 60))
    const win = await diverseFeedWindow({ status: 'active' }, [{ price: 'asc' }, { id: 'desc' }])
    expect(groupBy).not.toHaveBeenCalled()
    expect(win).toHaveLength(60)
  })

  /**
   * ⛔ AN UNDER-FILLED WINDOW IS TOPPED UP, NOT ABANDONED. Falling back to `single()` here returned
   * sixty consecutive rows from the one deep seller and reinstated the monopoly this exists to
   * remove. The top-up must exclude what the merge already holds, or the window repeats itself.
   */
  it('⛔ TOPS UP A SHORT WINDOW INSTEAD OF ABANDONING THE DIVERSE HEAD', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => {
      const s = where?.AND?.[1]?.sellerId
      if (s) return stock(s, 5)                       // 10 rows total — well short of 60
      return stock('tail', 50)                        // the top-up read
    })
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(win).toHaveLength(60)
    expect(win.slice(0, 4).map((r: any) => r.sellerId)).toEqual(['a', 'b', 'a', 'b'])
    const topUp = findMany.mock.calls.at(-1)![0]
    expect(topUp.where.AND[1].id.notIn).toHaveLength(10)
  })

  /** The window is a fixed 60 whatever the fan-out returns — a page-sized window cannot paginate. */
  it('returns exactly FEED_DIVERSITY_WINDOW rows when the fan-out over-delivers', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }, { sellerId: 'c' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 40))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(win).toHaveLength(60)
    expect(new Set(win.map((r: any) => r.sellerId)).size).toBe(3)
  })
})

/**
 * ⛔ THE TWO DEFECTS THE SECOND REVIEW ROUND FOUND IN THE MEMO ITSELF. Both were invisible to the
 * first set of tests because both call sites pass the same projection and the happy path never
 * fails — which is exactly the shape of a bug that waits.
 */
describe('the window memo', () => {
  // (The memo was keyed on `select` while callers chose the projection; the engine serves one — the card — since the
  // Prisma 8 move, so that case is gone with the parameter.)

  /**
   * ⛔ A FALLBACK HEAD IS A DIFFERENT HEAD. Caching the natural top-60 that a transient failure
   * produces would make every following page exclude a set the reader never saw — the repeats-and-
   * gaps bug, reintroduced by the very cache meant to prevent it, and held for a full minute.
   */
  it('⛔ NEVER CACHES A FALLBACK WINDOW, SO A TRANSIENT FAILURE COSTS ONE REQUEST NOT A MINUTE', async () => {
    groupBy.mockRejectedValueOnce(new Error('transient'))
    findMany.mockResolvedValue(stock('natural', 60))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    // The next request must try again rather than inherit the fallback head.
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    const second = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(new Set(second.map((r: any) => r.sellerId))).toEqual(new Set(['a', 'b']))
  })
  /**
   * ⛔ A WINDOW OF PURE TOP-UP IS A FALLBACK WEARING THE DIVERSE FLAG. If every fan-out comes back
   * empty (the rows moved between the groupBy and the reads), the 60 rows are natural order — and
   * caching that as a diverse head is the 23-repeat regression reintroduced by the cache meant to
   * prevent it. Found by a reviewer reading the return statement, not by any test.
   */
  it('⛔ DOES NOT CACHE AN ALL-TOP-UP WINDOW AS A DIVERSE HEAD', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => (where?.AND?.[1]?.sellerId ? [] : stock('natural', 60)))
    const first = await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(first.every((r: any) => r.sellerId === 'natural')).toBe(true)
    // Not memoized: the next request must fan out again rather than inherit this head.
    const before = groupBy.mock.calls.length
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(groupBy.mock.calls.length).toBe(before + 1)
  })
})

/**
 * ⛔ A `fresh` WINDOW NEVER TOUCHES THE MEMO (2026-10-15) — the teacher ISR pages. The memo is process-local and no purge
 * clears it, so a purged /c/teachers regenerating within its TTL re-baked the rows the purge withdrew (a trust change, a
 * hidden profile, the identity tick) for six or 24 hours. Fresh = read the database every time, store nothing, and
 * leave every other caller's entry alone.
 */
describe('the window memo — `fresh` (teacher ISR pages)', () => {
  const T_WHERE = { status: 'active', categoryId: 'teachers' }
  const diverse = () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
  }

  it('two identical fresh calls BOTH read the database', async () => {
    diverse()
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true, fresh: true })
    const after = groupBy.mock.calls.length
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true, fresh: true })
    expect(groupBy.mock.calls.length).toBe(after + 1)
  })

  it('a fresh call leaves NO entry a later non-fresh call could hit', async () => {
    diverse()
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true, fresh: true })
    const after = groupBy.mock.calls.length
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true })
    expect(groupBy.mock.calls.length).toBe(after + 1)
  })

  it('a fresh call ignores the entry a non-fresh call left — it reads the rows a purge just changed', async () => {
    diverse()
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true })
    // The data moves (a purge's reason): the fresh page must see it, while the memo still holds the old head.
    findMany.mockImplementation(async ({ where }: any) => stock(`${where?.AND?.[1]?.sellerId ?? 'x'}-new`, 30))
    const fresh = await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true, fresh: true })
    expect(fresh.every((r: any) => r.sellerId.endsWith('-new'))).toBe(true)
    // …and the memoized caller keeps its own entry, untouched (no extra build).
    const after = groupBy.mock.calls.length
    const memo = await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true })
    expect(groupBy.mock.calls.length).toBe(after)
    expect(memo.some((r: any) => r.sellerId.endsWith('-new'))).toBe(false)
  })

  it('a fresh FALLBACK build does not evict a memoized caller\'s entry under the same key', async () => {
    diverse()
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true })
    groupBy.mockRejectedValueOnce(new Error('transient'))
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true, fresh: true })
    await Promise.resolve() // let the build's settle handlers run, were any attached
    const after = groupBy.mock.calls.length
    await diverseFeedWindow(T_WHERE, RANK_DESC, { teachers: true })
    expect(groupBy.mock.calls.length).toBe(after) // still a hit
  })

  /**
   * ⛔ …AND THE PAGE HAS TO ASK FOR IT (review, 2026-10-16). Every case above stays green with the option unused: drop
   * `fresh` from /c/teachers and the re-bake is back; set it for every category and the memo is gone from every
   * category page. So the call is pinned, keyed on the teachers slug — never a constant. Read as source: an async server
   * page over a live database. The district page's twin sits beside its `teachers: true` pin
   * (c/[category]/[district]/district-status-contract.test.ts).
   */
  it('⛔ /c/teachers asks for it: every window call on the category page keys `fresh` on the teachers slug', () => {
    const src = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/page.tsx'), 'utf8')
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/(^|[^:])\/\/.*$/gm, '$1')
    const calls = [...src.matchAll(/\bdiverseFeedWindow\(([^\n]*)$/gm)].map((m) => m[1])
    expect(calls.length).toBeGreaterThan(0)
    for (const args of calls) expect(args).toMatch(/\bfresh: cat\.slug === TEACHERS_CATEGORY_SLUG\b/)
  })
})

/**
 * ⛔ THE ARITHMETIC THAT CARRIED TWO OF THE THREE MEASURED DEFECTS, AND HAD NO TEST. Both lived in
 * route code — a double-counted offset, and a guard that sent every page past the window down an
 * un-excluded query. Each cost the same 23 repeats across four pages of the live feed.
 */
describe('feedPagePlan', () => {
  // fable asked for exactly these offsets on a 70-row head; 60 is the boundary, 55 the straddle.
  it('plans the boundary offsets a 60-row head produces', () => {
    expect(feedPagePlan(60, 0, 48)).toEqual({ fromHead: { start: 0, end: 48 }, tailSkip: 0, tailTake: 0 })
    expect(feedPagePlan(60, 48, 24)).toEqual({ fromHead: { start: 48, end: 60 }, tailSkip: 0, tailTake: 12 })
    expect(feedPagePlan(60, 55, 24)).toEqual({ fromHead: { start: 55, end: 60 }, tailSkip: 0, tailTake: 19 })
    // ⛔ AT THE BOUNDARY THE TAIL STARTS AT ZERO, NOT AT `offset`. Reading it at `skip: offset`
    // counts the offset twice and serves rows 120-179 where 60-119 belong.
    expect(feedPagePlan(60, 60, 60)).toEqual({ fromHead: null, tailSkip: 0, tailTake: 60 })
    expect(feedPagePlan(60, 72, 24)).toEqual({ fromHead: null, tailSkip: 12, tailTake: 24 })
  })

  /**
   * ⛔ THE PROPERTY THE WHOLE CHANGE IS JUDGED ON, PROVEN EXHAUSTIVELY RATHER THAN SAMPLED: paging
   * a feed serves every row exactly once. This walks a 200-row feed at four page sizes and asserts
   * no repeat and no gap — the same statement the live measurement makes ("240 rows, 240 distinct"),
   * but over every offset instead of four of them.
   */
  it('⛔ SERVES EVERY ROW EXACTLY ONCE, AT EVERY PAGE SIZE', () => {
    const HEAD = 60, TOTAL = 200
    for (const limit of [12, 24, 48, 60]) {
      const seen: number[] = []
      for (let offset = 0; offset < TOTAL; offset += limit) {
        const plan = feedPagePlan(HEAD, offset, limit)
        // Head rows are indices 0..59 of the reordered head; tail rows are the natural order with
        // those 60 excluded, i.e. feed indices 60.. — the two index spaces the route keeps apart.
        if (plan.fromHead) for (let i = plan.fromHead.start; i < plan.fromHead.end; i++) seen.push(i)
        for (let i = 0; i < plan.tailTake; i++) {
          const idx = HEAD + plan.tailSkip + i
          if (idx < TOTAL) seen.push(idx)
        }
      }
      expect(new Set(seen).size, `limit=${limit}: repeats`).toBe(seen.length)
      expect(seen.length, `limit=${limit}: gaps`).toBe(TOTAL)
    }
  })

  /** A head shorter than the window (a small or heavily filtered catalogue) must still be exact. */
  it('handles a head shorter than the window', () => {
    expect(feedPagePlan(7, 0, 24)).toEqual({ fromHead: { start: 0, end: 7 }, tailSkip: 0, tailTake: 17 })
    expect(feedPagePlan(0, 0, 24)).toEqual({ fromHead: null, tailSkip: 0, tailTake: 24 })
  })
})

/**
 * ⛔ SHARED SEATS (feed-diversity.ts). Measured 2026-09-25: nine carriers were the nine freshest
 * sellers, took nine of the fan-out's twelve seats, and filled ~3/4 of the home window.
 */
describe('diverseFeedWindow — shared seats', () => {
  const ESIM_IN = { subcategorySlug: { in: ['esim'] } }
  const isCatalogueRead = (where: any) => JSON.stringify(where).includes('"in":["esim"]')
  /** The seats' best ranks: the eSIM aisle's, and (K-JOBS) the job boards' — null = no rows in that seat. */
  const seatBests = (esim: number | null, jobs: number | null = null) => async ({ where }: any) =>
    ({ _max: { rankScore: isCatalogueRead(where) ? esim : jobs } })
  const carrierRows = (n: number) => ['fpt', 'local', 'vnsky'].flatMap((c) =>
    Array.from({ length: n }, (_, i) => ({ id: `${c}-${i}`, sellerId: c, subcategorySlug: 'esim' })))

  it('⛔ keeps catalogue rows out of the SELLER fan-out — null-safely', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(seatBests(0.6))
    findMany.mockImplementation(async ({ where }: any) => (isCatalogueRead(where) ? carrierRows(10) : stock(where.AND[1].sellerId, 30)))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    const clause = groupBy.mock.calls[0][0].where.AND[1]
    // ⚠️ `NULL NOT IN ('esim')` is NULL in SQL — without the explicit null arm every listing with no
    // subcategory would vanish from the fan-out.
    expect(clause).toEqual({ OR: [{ subcategorySlug: null }, { subcategorySlug: { notIn: ['esim'] } }] })
    expect(aggregate.mock.calls[0][0].where.AND[1]).toEqual(ESIM_IN)
  })

  it('places the catalogue by its best rank and interleaves its sellers inside the seat', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(seatBests(0.6))
    findMany.mockImplementation(async ({ where }: any) => (isCatalogueRead(where) ? carrierRows(10) : stock(where.AND[1].sellerId, 30)))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    // Best rank 0.6 beats both sellers, so round one leads with the catalogue, then a, then b.
    expect(win.slice(0, 3).map((r: any) => r.id)).toEqual(['fpt-0', 'a-0', 'b-0'])
    // …and the catalogue's next rows come from the NEXT carriers, one per round.
    expect(win.slice(3, 6).map((r: any) => r.id)).toEqual(['local-0', 'a-1', 'b-1'])
    expect(win[6].id).toBe('vnsky-0')
  })

  it('⛔ every seller in the catalogue gets a turn — ties sort in CLUSTERS, so a short fetch starves most', async () => {
    const nine = ['c1', 'c2', 'c3', 'c4', 'c5', 'c6', 'c7', 'c8', 'c9']
    // All tied, id-desc order: each carrier's 7 plans arrive together, one carrier after another.
    const clustered = nine.flatMap((c) => Array.from({ length: 7 }, (_, i) => ({ id: `${c}-${i}`, sellerId: c, subcategorySlug: 'esim' })))
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(seatBests(0.6))
    findMany.mockImplementation(async ({ where, take }: any) =>
      (isCatalogueRead(where) ? clustered.slice(0, take) : stock(where.AND[1].sellerId, 30)))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    const carriersInWindow = new Set(win.filter((r: any) => r.subcategorySlug === 'esim').map((r: any) => r.sellerId))
    expect(carriersInWindow.size).toBe(9)
  })

  it('a catalogue that ranks below a seller sits after it', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(seatBests(0.45))
    findMany.mockImplementation(async ({ where }: any) => (isCatalogueRead(where) ? carrierRows(10) : stock(where.AND[1].sellerId, 30)))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    expect(win.slice(0, 3).map((r: any) => r.id)).toEqual(['a-0', 'fpt-0', 'b-0'])
  })

  it('⛔ falls back to one query when the catalogue read fails, like any partial fan-out', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockRejectedValue(new Error('connection reset'))
    findMany.mockResolvedValue(stock('fallback', 60))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    expect(win.every((r: any) => r.sellerId === 'fallback')).toBe(true)
  })

  it('WITHOUT the option nothing changes: no aggregate, and the fan-out reads `scoped` as before', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a' }, { sellerId: 'b' }])
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    expect(aggregate).not.toHaveBeenCalled()
    const scoped = { AND: [{ status: 'active' }, { sellerId: { notIn: ['desk'] } }] }
    expect(groupBy.mock.calls[0][0].where).toEqual(scoped)
  })

  it('memoizes the two rules as two windows', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(seatBests(null))
    findMany.mockImplementation(async ({ where }: any) => stock(where?.AND?.[1]?.sellerId ?? 'x', 30))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC)
    const after = groupBy.mock.calls.length
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    expect(groupBy.mock.calls.length).toBe(after + 1)
  })
})

/**
 * ⛔ K-JOBS (2026-09-29): 7 of the first 12 home cards were linked jobs from seven boards — eighteen
 * ownerless board storefronts took the fan-out's seller seats one each. The boards share ONE seat,
 * keyed by seller (feed-diversity.ts SHARED_SEAT_SELLERS), beside the eSIM aisle's.
 */
describe('diverseFeedWindow — the job boards share one seat', () => {
  const isEsimRead = (where: any) => JSON.stringify(where).includes('"in":["esim"]')
  const isBoardsRead = (where: any) => JSON.stringify(where).includes(`"in":${JSON.stringify(JOB_SELLER_IDS)}`)
  // The vehicle storefronts' seat (home-01) is empty in these cases unless a test says otherwise.
  const isVehicleRead = (where: any) => JSON.stringify(where).includes(`"in":${JSON.stringify(VEHICLE_SELLER_IDS)}`)
    || JSON.stringify(where).includes(`"in":${JSON.stringify(CAR_PARTNER_SELLER_IDS)}`)
    || JSON.stringify(where).includes(`"in":${JSON.stringify(MOTO_PARTNER_SELLER_IDS)}`)
    || JSON.stringify(where).includes(`"in":${JSON.stringify(HOUSING_PARTNER_SELLER_IDS)}`)
  const boards = JOB_SELLER_IDS.slice(0, 3)
  const boardRows = boards.flatMap((b) => Array.from({ length: 5 }, (_, i) => ({ id: `${b}-${i}`, sellerId: b, price: 0 })))
  const esimRows = ['fpt', 'mobi'].flatMap((c) => Array.from({ length: 5 }, (_, i) => ({ id: `${c}-${i}`, sellerId: c, subcategorySlug: 'esim' })))
  const fanOut = async ({ where }: any) => (isEsimRead(where) ? esimRows : isBoardsRead(where) ? boardRows : stock(where.AND[1].sellerId, 30))

  it('keeps every board out of the SELLER fan-out, beside the eSIM clause', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockResolvedValue({ _max: { rankScore: null } })
    findMany.mockImplementation(fanOut)
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    const where = groupBy.mock.calls[0][0].where
    expect(where.AND[1]).toEqual({ OR: [{ subcategorySlug: null }, { subcategorySlug: { notIn: ['esim'] } }] })
    expect(where.AND[2]).toEqual({ sellerId: { notIn: [...JOB_SELLER_IDS, ...VEHICLE_SELLER_IDS, ...CAR_PARTNER_SELLER_IDS, ...MOTO_PARTNER_SELLER_IDS, ...HOUSING_PARTNER_SELLER_IDS] } })
    // One aggregate per seat, each narrowing the scoped predicate by the seat's own clause.
    expect(aggregate.mock.calls.map((c) => c[0].where.AND[1])).toEqual([
      { subcategorySlug: { in: ['esim'] } }, { sellerId: { in: JOB_SELLER_IDS } }, { sellerId: { in: VEHICLE_SELLER_IDS } },
      { sellerId: { in: CAR_PARTNER_SELLER_IDS } }, { sellerId: { in: MOTO_PARTNER_SELLER_IDS } },
      { sellerId: { in: HOUSING_PARTNER_SELLER_IDS } },
    ])
  })

  it('two seats interleave with the sellers by their best rank — each takes ONE turn per round', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(async ({ where }: any) => ({ _max: { rankScore: isEsimRead(where) ? 0.6 : isVehicleRead(where) ? null : 0.55 } }))
    findMany.mockImplementation(fanOut)
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    // Round one: eSIM (0.6), boards (0.55), a (0.5), b (0.4); round two again one of each.
    expect(win.slice(0, 4).map((r: any) => r.id)).toEqual(['fpt-0', `${boards[0]}-0`, 'a-0', 'b-0'])
    expect(win.slice(4, 8).map((r: any) => r.id)).toEqual(['mobi-0', `${boards[1]}-0`, 'a-1', 'b-1'])
    // So the first twelve hold at most three board rows — not one per board.
    expect(win.slice(0, 12).filter((r: any) => JOB_SELLER_IDS.includes(r.sellerId))).toHaveLength(3)
  })

  it('a seat tied with a seller sits after it (sellers first on a tie)', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockImplementation(async ({ where }: any) => ({ _max: { rankScore: isEsimRead(where) || isVehicleRead(where) ? null : 0.5 } }))
    findMany.mockImplementation(fanOut)
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    expect(win.slice(0, 3).map((r: any) => r.id)).toEqual(['a-0', `${boards[0]}-0`, 'b-0'])
  })

  it('a board row at price 0 ("Salary: see details") does not jump its seat the way a free eSIM does', async () => {
    const mixed = [{ id: 'paid', sellerId: boards[0], price: 9_000_000 }, { id: 'nosalary', sellerId: boards[1], price: 0 }]
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }])
    aggregate.mockImplementation(async ({ where }: any) => ({ _max: { rankScore: isEsimRead(where) || isVehicleRead(where) ? null : 0.6 } }))
    findMany.mockImplementation(async ({ where }: any) => (isBoardsRead(where) ? mixed : stock(where.AND[1].sellerId, 30)))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    expect(win[0].id).toBe('paid')
  })
})

/**
 * ⛔ home-01 (UX program 2, 2026-10-04): the seven vehicle-import storefronts (Mioto, BonbonCar and five
 * motorbike shops) took seven fan-out seats and the first home screen held no used goods. They share
 * ONE seat, keyed by seller like the job boards.
 */
describe('diverseFeedWindow — the vehicle storefronts share one seat', () => {
  const isVehicleRead = (where: any) => JSON.stringify(where).includes(`"in":${JSON.stringify(VEHICLE_SELLER_IDS)}`)
  const shops = VEHICLE_SELLER_IDS.slice(0, 6)
  const vehicleRows = shops.flatMap((v) => Array.from({ length: 4 }, (_, i) => ({ id: `${v}-${i}`, sellerId: v, subcategorySlug: 'car-rental', price: 500_000 })))

  it('6 vehicle storefronts take one turn per round, not six', async () => {
    groupBy.mockResolvedValue(['a', 'b', 'c', 'd', 'e', 'f'].map((s, i) => ({ sellerId: s, _max: { rankScore: 0.5 - i / 100 } })))
    aggregate.mockImplementation(async ({ where }: any) => ({ _max: { rankScore: isVehicleRead(where) ? 0.9 : null } }))
    findMany.mockImplementation(async ({ where }: any) => (isVehicleRead(where) ? vehicleRows : stock(where.AND[1].sellerId, 30)))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    const isVehicle = (r: any) => VEHICLE_SELLER_IDS.includes(r.sellerId)
    // Round one: the vehicle seat (best 0.9) leads with ONE card, then the six sellers.
    expect(win.slice(0, 7).filter(isVehicle)).toHaveLength(1)
    expect(win.slice(0, 12).filter(isVehicle)).toHaveLength(2)
    // The seat still deals its own storefronts in turn: its first two cards are two different shops.
    expect(new Set(win.filter(isVehicle).slice(0, 2).map((r: any) => r.sellerId)).size).toBe(2)
  })

  it('keeps every vehicle storefront out of the SELLER fan-out', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 0.5 } }, { sellerId: 'b', _max: { rankScore: 0.4 } }])
    aggregate.mockResolvedValue({ _max: { rankScore: null } })
    findMany.mockImplementation(async ({ where }: any) => stock(where.AND[1].sellerId, 30))
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    const notIn = groupBy.mock.calls[0][0].where.AND[2].sellerId.notIn
    for (const id of VEHICLE_SELLER_IDS) expect(notIn).toContain(id)
  })
})

describe('seatOrder — the order inside the shared eSIM seat', () => {
  it('leads with the free plan, then interleaves the rest by carrier (owner, 2026-09-27)', () => {
    const rows = [
      { id: 'fpt109', sellerId: 'fpt', price: 109000 },
      { id: 'fpt69', sellerId: 'fpt', price: 69000 },
      { id: 'vina99', sellerId: 'vina', price: 99000 },
      { id: 'mobi159', sellerId: 'mobi', price: 159000 },
      { id: 'mobiFree', sellerId: 'mobi', price: 0 },
    ]
    expect(seatOrder(rows).map((r) => r.id)).toEqual(['mobiFree', 'fpt109', 'vina99', 'mobi159', 'fpt69'])
  })

  it('keeps free plans inside the seller round-robin — one carrier cannot take the first turns', () => {
    const rows = [
      { id: 'fpt109', sellerId: 'fpt', price: 109000 },
      { id: 'mobiFreeA', sellerId: 'mobi', price: 0 },
      { id: 'mobiFreeB', sellerId: 'mobi', price: 0 },
      { id: 'vina99', sellerId: 'vina', price: 99000 },
    ]
    expect(seatOrder(rows).map((r) => r.id)).toEqual(['mobiFreeA', 'fpt109', 'vina99', 'mobiFreeB'])
  })

  it('with freeFirst off (the job boards seat) a price of 0 is just a row', () => {
    const rows = [{ id: 'a1', sellerId: 'a', price: 9 }, { id: 'b0', sellerId: 'b', price: 0 }, { id: 'a2', sellerId: 'a', price: 0 }]
    expect(seatOrder(rows, { freeFirst: false }).map((r) => r.id)).toEqual(['a1', 'b0', 'a2'])
  })

  it('is plain seller round-robin when nothing is free, and never drops or repeats a row', () => {
    const rows = [{ id: 'a1', sellerId: 'a', price: 1 }, { id: 'a2', sellerId: 'a', price: 2 }, { id: 'b1', sellerId: 'b', price: 3 }]
    const out = seatOrder(rows)
    expect(out.map((r) => r.id)).toEqual(['a1', 'b1', 'a2'])
    expect(new Set(out).size).toBe(rows.length)
  })
})

/**
 * ⛔ C7 — THE GOODS SEATS' CANDIDATES. reserveGoodsSeats (feed-diversity.ts) can only move goods rows the
 * window holds, and the window is the twelve best-ranked SELLERS: when rentals, job employers and the
 * shared catalogues fill all twelve, it holds no goods at all. The window then fetches the best goods row
 * of each best-ranked goods seller it lacks — and nothing at all when it already offers four goods shops.
 */
describe('diverseFeedWindow — the goods seats’ candidates (home feed only)', () => {
  const HOME = { sharedSeats: true, goodsSeats: true } as const
  const GOODS_CLAUSE = { listingType: 'sell', condition: 'used', category: { slug: { in: [...GOODS_CATEGORY_SLUGS] } } }
  const isGoodsRead = (where: any) => JSON.stringify(where).includes('"listingType":"sell"')
  const rentals = (sellerId: string, n: number) => Array.from({ length: n }, (_, i) => ({ id: `${sellerId}-${i}`, sellerId, listingType: 'rent', category: { slug: 'rentals' } }))
  const goodsRows = (sellerId: string, n: number) => Array.from({ length: n }, (_, i) => ({ id: `${sellerId}-g${i}`, sellerId, listingType: 'sell', condition: 'used', category: { slug: 'electronics' } }))
  /** Twelve rental sellers fill the fan-out — the window holds no goods at all. */
  const RENTAL_SELLERS = Array.from({ length: 12 }, (_, i) => `r${String(i).padStart(2, '0')}`)
  const sellersGroup = (names: string[]) => names.map((s, i) => ({ sellerId: s, _max: { rankScore: 0.9 - i / 100 } }))
  const seatsEmpty = async () => ({ _max: { rankScore: null } })

  it('⛔ a window with no goods gets the best goods row of the four best goods shops, appended — and the head seats them', async () => {
    groupBy.mockImplementation(async ({ where }: any) => (isGoodsRead(where)
      ? sellersGroup(['gA', 'gB', 'gC', 'gD', 'gE'])
      : sellersGroup(RENTAL_SELLERS)))
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where }: any) => {
      if (isGoodsRead(where)) return goodsRows(where.AND[1].sellerId, 1)
      return rentals(where.AND[1].sellerId, 5)
    })
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, HOME)
    // The sixty-row window keeps its order; the four candidates follow it.
    expect(win).toHaveLength(64)
    expect(win.slice(60).map((r: any) => r.id)).toEqual(['gA-g0', 'gB-g0', 'gC-g0', 'gD-g0'])
    const goodsGroupBy = groupBy.mock.calls.map((c) => c[0]).find((a) => isGoodsRead(a.where))
    // ⛔ The licensing scope, narrowed by the goods clause — never widened.
    expect(goodsGroupBy.where).toEqual({ AND: [{ AND: [{ status: 'active' }, { sellerId: { notIn: ['desk'] } }] }, GOODS_CLAUSE] })
    // Four seats, four shops: the four best of the five goods shops (the cut now follows the engine's own sort).
    expect(findMany.mock.calls.filter(([a]) => isGoodsRead(a.where)).map(([a]) => a.where.AND[1].sellerId)).toEqual(['gA', 'gB', 'gC', 'gD'])
    // One row per shop, so the four seats are four shops — and never a row the window already holds (a listing
    // re-typed to goods between the two reads would otherwise come back as a second copy of itself).
    for (const [arg] of findMany.mock.calls.filter(([a]) => isGoodsRead(a.where))) {
      expect(arg.take).toBe(1)
      expect(arg.where.AND[2].id.notIn).toHaveLength(60)
    }

    __resetFeedWindowCache()
    const head = await diverseFeedHead({ status: 'active' }, RANK_DESC, HOME)
    const goodsAt = head.flatMap((r: any, i: number) => (r.listingType === 'sell' ? [i] : []))
    expect(goodsAt).toEqual([2, 3, 10, 11])
    expect(head).toHaveLength(64)
    expect(new Set(head.map((r: any) => r.id)).size).toBe(64)
  })

  it('reads nothing more when the window already offers goods from four shops — production’s case on 2026-10-05', async () => {
    const names = ['gA', 'gB', 'gC', 'gD', ...RENTAL_SELLERS.slice(0, 8)]
    groupBy.mockImplementation(async () => sellersGroup(names))
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where }: any) => {
      const s = where.AND[1].sellerId
      return s.startsWith('g') ? goodsRows(s, 5) : rentals(s, 5)
    })
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, HOME)
    expect(win).toHaveLength(60)
    expect(groupBy).toHaveBeenCalledTimes(1) // the seller fan-out only
    expect(findMany.mock.calls.some(([a]) => isGoodsRead(a.where))).toBe(false)
  })

  it('one goods shop in the whole catalogue: its best row, then the next goods rows until four', async () => {
    groupBy.mockImplementation(async ({ where }: any) => (isGoodsRead(where) ? sellersGroup(['gA']) : sellersGroup(RENTAL_SELLERS)))
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where, take }: any) => {
      if (!isGoodsRead(where)) return rentals(where.AND[1].sellerId, 5)
      const clause = where.AND[1]
      if (clause.sellerId) return goodsRows('gA', 1)
      // The top-up: every goods row not already held, in rank order.
      expect(clause.id.notIn).toContain('gA-g0')
      expect(clause.id.notIn).toHaveLength(61)
      return goodsRows('gA', 10).slice(1, 1 + take)
    })
    const head = await diverseFeedHead({ status: 'active' }, RANK_DESC, HOME)
    expect(head.slice(0, 12).filter((r: any) => r.listingType === 'sell').map((r: any) => r.id)).toEqual(['gA-g0', 'gA-g1', 'gA-g2', 'gA-g3'])
    expect(head.flatMap((r: any, i: number) => (r.listingType === 'sell' ? [i] : []))).toEqual([2, 3, 10, 11])
  })

  it('a catalogue smaller than the window is all in it already — no goods read at all', async () => {
    groupBy.mockImplementation(async () => sellersGroup(['r00', 'r01']))
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where }: any) => (where.AND[1]?.sellerId ? rentals(where.AND[1].sellerId, 3) : []))
    const win = await diverseFeedWindow({ status: 'active' }, RANK_DESC, HOME)
    expect(win).toHaveLength(6)
    expect(groupBy).toHaveBeenCalledTimes(1)
    expect(findMany.mock.calls.some(([a]) => isGoodsRead(a.where))).toBe(false)
  })

  it('⛔ a failed goods read serves the window without them — and is NOT memoized, so the next request tries again', async () => {
    groupBy.mockImplementation(async ({ where }: any) => {
      if (isGoodsRead(where)) throw new Error('connection reset')
      return sellersGroup(RENTAL_SELLERS)
    })
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where }: any) => rentals(where.AND[1].sellerId, 5))
    const first = await diverseFeedWindow({ status: 'active' }, RANK_DESC, HOME)
    expect(first).toHaveLength(60)
    const before = groupBy.mock.calls.length
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, HOME)
    expect(groupBy.mock.calls.length).toBeGreaterThan(before)
  })

  it('the goods rule is part of the memo key — with and without it are two windows', async () => {
    groupBy.mockImplementation(async () => sellersGroup(['gA', 'gB', 'gC', 'gD', 'r00']))
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where }: any) => {
      const s = where.AND[1].sellerId
      return s.startsWith('g') ? goodsRows(s, 12) : rentals(s, 12)
    })
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    const after = groupBy.mock.calls.length
    await diverseFeedWindow({ status: 'active' }, RANK_DESC, HOME)
    expect(groupBy.mock.calls.length).toBe(after + 1)
  })

  it('without the rule nothing changes: no goods read, and the head is the plain seller deal', async () => {
    groupBy.mockImplementation(async () => sellersGroup(RENTAL_SELLERS))
    aggregate.mockImplementation(seatsEmpty)
    findMany.mockImplementation(async ({ where }: any) => rentals(where.AND[1].sellerId, 5))
    const head = await diverseFeedHead({ status: 'active' }, RANK_DESC, { sharedSeats: true })
    expect(head).toHaveLength(60)
    expect(groupBy).toHaveBeenCalledTimes(1)
    expect(findMany.mock.calls.some(([a]) => isGoodsRead(a.where))).toBe(false)
  })
})

/** 25 of the first 48 rental cards were one partner's units with one cover (measured 2026-11-05). */
describe('a window full of one cover photo', () => {
  const COVER = 'cdcc49dbb9210d0f'
  const unit = (i: number) => ({ id: `unit-${i}`, sellerId: 'gp', title: 'Duplex 20 m²', images: JSON.stringify([`https://x/gp-${i}-h${COVER}.webp`]) })
  const other = (i: number) => ({ id: `other-${i}`, sellerId: 'gp', title: `Home ${i}`, images: JSON.stringify([`https://x/o-${i}-h${String(i).padStart(16, 'a')}.webp`]) })

  it('shows different photos first, tops up past the repeated title, and keeps the size', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 1 } }])
    const win = [other(1), unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7), unit(8), other(2)]
    findMany.mockImplementation(async (a: { where: { AND?: unknown[] }; take: number }) =>
      JSON.stringify(a.where).includes('"notIn":["Duplex 20 m²"]') ? [other(3), other(4)].slice(0, a.take) : win)
    const rows = await diverseFeedWindow({}, RANK_DESC)
    const ids = rows.map((r) => (r as { id: string }).id)
    expect(ids.slice(0, 5)).toEqual(['other-1', 'unit-1', 'other-2', 'other-3', 'other-4'])
    expect(ids).toHaveLength(win.length)
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('a top-up row repeating a cover under another title goes behind the new covers', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 1 } }])
    const sameCover = { id: 'shop-1', sellerId: 'gp', title: 'Commercial space', images: JSON.stringify([`https://x/s-h${COVER}.webp`]) }
    const win = [unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7), other(1)]
    findMany.mockImplementation(async (a: { where: unknown }) =>
      JSON.stringify(a.where).includes('"notIn":["Duplex 20 m²"]') ? [sameCover, other(2)] : win)
    const ids = (await diverseFeedWindow({}, RANK_DESC)).map((r) => (r as { id: string }).id)
    expect(ids.indexOf('other-2')).toBeLessThan(ids.indexOf('shop-1'))
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('tops up only from the sellers giving way, so a small seller keeps its seats', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 1 } }])
    const win = [unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7), other(1)]
    const asked: string[] = []
    findMany.mockImplementation(async (a: { where: unknown }) => {
      asked.push(JSON.stringify(a.where))
      return JSON.stringify(a.where).includes('Duplex') ? [] : win
    })
    await diverseFeedWindow({}, RANK_DESC)
    const topUp = asked.find((q) => q.includes('Duplex'))!
    expect(topUp).toContain('{"sellerId":"gp"}')
    expect(topUp).toContain('{"title":{"notIn":["Duplex 20 m²"]}}')
  })

  it('a small seller keeps its seats: repeats move only among that seller\'s own rows, and a big seller\'s top-up never takes them', async () => {
    const shared = JSON.stringify([`https://x/s-h${'b'.repeat(16)}.webp`])
    const small = [{ id: 's-1', sellerId: 'small', title: 'A', images: shared }, { id: 's-2', sellerId: 'small', title: 'B', images: shared }]
    const big = [unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7), unit(8)]
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 2 } }, { sellerId: 'small', _max: { rankScore: 1 } }])
    findMany.mockImplementation(async (a: { where: unknown }) => {
      const q = JSON.stringify(a.where)
      if (q.includes('Duplex')) return [other(5), other(6), other(7), other(8), other(9), other(10), other(11)]
      if (q.includes('"sellerId":"small"')) return small
      if (q.includes('"sellerId":"gp"')) return big
      return []
    })
    const ids = (await diverseFeedWindow({}, RANK_DESC)).map((r) => (r as { id: string }).id)
    expect(ids).toContain('s-1')
    expect(ids).toContain('s-2')
    expect(ids).toHaveLength(big.length + small.length)
    expect(new Set(ids).size).toBe(ids.length)
    // Both of the small seller's rows hold the positions they had before any of this ran: the round-robin's 2 and 4.
    expect(ids.indexOf('s-1')).toBe(1)
    expect(ids.indexOf('s-2')).toBe(3)
  })

  it('two sellers with walls each get their own query and quota', async () => {
    const wall = (seller: string) => Array.from({ length: 7 }, (_, i) => ({ id: `${seller}-${i}`, sellerId: seller, title: `${seller} unit`, images: JSON.stringify([`https://x/${seller}-${i}-h${(seller === 'a' ? 'a' : 'b').repeat(16)}.webp`]) }))
    const fresh = (seller: string, i: number) => ({ id: `${seller}-new-${i}`, sellerId: seller, title: `${seller} other ${i}`, images: JSON.stringify([`https://x/${seller}n${i}-h${String(i).padStart(15, '0')}${seller === 'a' ? 'c' : 'd'}.webp`]) })
    groupBy.mockResolvedValue([{ sellerId: 'a', _max: { rankScore: 2 } }, { sellerId: 'b', _max: { rankScore: 1 } }])
    findMany.mockImplementation(async (q: { where: unknown; take: number }) => {
      const w = JSON.stringify(q.where)
      if (w.includes('a unit')) return [fresh('a', 1), fresh('a', 2)]
      if (w.includes('b unit')) return [fresh('b', 1), fresh('b', 2)]
      if (w.includes('"sellerId":"a"')) return wall('a')
      if (w.includes('"sellerId":"b"')) return wall('b')
      return []
    })
    const ids = (await diverseFeedWindow({}, RANK_DESC)).map((r) => (r as { id: string }).id)
    expect(ids).toContain('a-new-1')
    expect(ids).toContain('b-new-1')
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('a few repeats cost no query: they only move behind the distinct covers', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 1 } }])
    findMany.mockResolvedValue([unit(1), unit(2), other(1)])
    const rows = await diverseFeedWindow({}, RANK_DESC)
    expect(rows.map((r) => (r as { id: string }).id)).toEqual(['unit-1', 'other-1', 'unit-2'])
    expect(findMany).toHaveBeenCalledTimes(1)
  })

  it('⛔ a top-up filter the compiler refuses costs the variety, not the feed (gate 2026-12-21)', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 1 } }])
    const win = [unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7), other(1)]
    const err = vi.spyOn(console, 'error').mockImplementation(() => {})
    findMany.mockResolvedValue(win)
    fault.refuse = (w) => w.includes('Duplex')
    const rows = await diverseFeedWindow({}, RANK_DESC)
    expect(rows.map((r) => (r as { id: string }).id).slice(0, 2)).toEqual(['unit-1', 'other-1'])
    expect(rows).toHaveLength(win.length)
    err.mockRestore()
  })

  it('a failed top-up still serves the reordered window', async () => {
    groupBy.mockResolvedValue([{ sellerId: 'gp', _max: { rankScore: 1 } }])
    const win = [unit(1), unit(2), unit(3), unit(4), unit(5), unit(6), unit(7), other(1)]
    const err = vi.spyOn(console, 'error').mockImplementation(() => {})
    findMany.mockImplementation(async (a: { where: unknown }) => {
      if (JSON.stringify(a.where).includes('Duplex')) throw new Error('down')
      return win
    })
    const rows = await diverseFeedWindow({}, RANK_DESC)
    expect(rows.map((r) => (r as { id: string }).id).slice(0, 2)).toEqual(['unit-1', 'other-1'])
    expect(rows).toHaveLength(win.length)
    err.mockRestore()
  })
})

/**
 * ⛔ A SERVER-RENDERED `?page=N` (src/lib/category-pages.ts, 2026-12-10) IS THE API'S OWN OFFSET (N−1)×size over the same dealt
 * head: page 2 is not page 1, consecutive pages tile the feed with no repeat and no gap, and past the head the tail query
 * excludes the head (feedPagePlan's two defects) — so Show more from page N continues exactly where page N stops.
 */
describe('feedPageAfterHead — page N of the dealt head, as /api/listings cuts it', () => {
  const head = [...stock('a', 30), ...stock('b', 30)]
  const tail = stock('c', 100)
  const page = (n: number) => feedPageAfterHead(head as never, { categoryId: 'jobs' }, RANK_DESC, { offset: (n - 1) * 24, limit: 24 }, { teachers: true })

  beforeEach(() => {
    findMany.mockImplementation(async (a: { skip: number; take: number }) => tail.slice(a.skip, a.skip + a.take))
  })

  it('page 2 is the head\'s rows 25–48, not page 1\'s, with no query', async () => {
    const two = await page(2)
    expect(two.map((r) => r.id)).toEqual(head.slice(24, 48).map((r) => r.id))
    expect(two.map((r) => r.id)).not.toEqual(head.slice(0, 24).map((r) => r.id))
    expect(findMany).not.toHaveBeenCalled()
  })

  it('pages 1–4 tile head + tail: every row once, in order', async () => {
    const all = [head.slice(0, 24), await page(2), await page(3), await page(4)].flat().map((r) => r.id)
    expect(all).toEqual([...head, ...tail.slice(0, 36)].map((r) => r.id))
    expect(new Set(all).size).toBe(96)
  })

  it('past the head the tail is scoped (teacher decision kept), excludes the head, and is measured from its end', async () => {
    await page(4)
    expect(findMany).toHaveBeenCalledTimes(1)
    const args = findMany.mock.calls[0][0] as { where: { AND: unknown[] }; orderBy: unknown; skip: number; take: number; select: unknown }
    expect(args.where.AND[0]).toEqual({ AND: [{ categoryId: 'jobs' }, { sellerId: { notIn: ['desk'] } }] })
    expect(args.where.AND[1]).toEqual({ id: { notIn: head.map((r) => r.id) } })
    expect(scopeOpts).toEqual([{ teachers: true }])
    // The page is decided on ids (scoped, ordered, cut); its cards are then read by those ids, in that order.
    expect(args).toMatchObject({ orderBy: RANK_DESC, skip: 12, take: 24, select: { id: true } })
    // …through windowCards: the scope re-checked beside the cards (the same scoped filter), the cards by id.
    const picked = tail.slice(12, 36).map((r) => r.id)
    expect(cardReads).toContainEqual({ kind: 'cards', where: { id: { in: picked } } })
    expect(cardReads).toContainEqual({ kind: 'scope', where: { AND: [args.where.AND[0], { id: { in: picked } }] } })
    expect(cardReads).toHaveLength(2)
  })

  it('a tail row taken down between the reads is dropped, not shown', async () => {
    const picked = tail.slice(12, 36).map((r) => r.id)
    await page(4) // remembers the rows
    unpublished.add(picked[3]!)
    expect((await page(4)).map((r) => r.id)).toEqual(picked.filter((id) => id !== picked[3]))
  })

  it('the tail\'s cards come back in the order its ids were picked; an empty tail reads no cards', async () => {
    expect((await page(4)).map((r) => r.id)).toEqual(tail.slice(12, 36).map((r) => r.id))
    cardReads.length = 0
    findMany.mockImplementation(async () => [])
    expect(await page(4)).toEqual([])
    expect(cardReads).toEqual([])
  })
})
