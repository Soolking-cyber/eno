import { describe, expect, it } from 'vitest'
import {
  crowdingSellers, mergeRoundRobin, diversifyBySeller, diversifyRail, diversityAppliesTo, DEFAULT_FEED_SORT, FEED_DIVERSITY_WINDOW, SHARED_SEAT_SELLERS, seatKey, sharedSeatsFor,
  GOODS_CATEGORY_SLUGS, GOODS_SEATS, GOODS_SEAT_ROWS, HOME_FEED_SEATS, goodsSeatsFor, isSecondHandGoods, reserveGoodsSeats, splitRepeatedCovers,
} from './feed-diversity'
import { CATEGORY_BY_SLUG, TAXONOMY } from './taxonomy'
import { JOB_SELLER_IDS } from './job-listing'
// The importer's own pinned storefront ids — the source of truth the feed's literal copy must equal.
import { VEHICLE_SELLER_IDS } from './vehicle-rental-listing'

/**
 * ⚠️ THE FIXTURE IS THE REAL PRODUCTION SHAPE, MEASURED 2026-08-13: 35 active listings, of which 14
 * were ONE partner's e-visa variants holding positions 0-13, and 21 were everything else. Every
 * assertion below is about that shape, so a future change that "passes the tests" has to keep
 * working for the case this was written for.
 */
const row = (id: string, sellerId: string | null) => ({ id, sellerId })

/** Fourteen from one seller first — exactly how rankScore ordered them on production. */
const PROD_SHAPE = [
  ...Array.from({ length: 14 }, (_, i) => row(`visa-${i}`, 'vietkite')),
  ...Array.from({ length: 21 }, (_, i) => row(`other-${i}`, `seller-${i}`)),
]

describe('the first screen stops being one catalogue', () => {
  it('breaks a 14-listing run so the first 12 are not all one seller', () => {
    const out = diversifyBySeller(PROD_SHAPE)
    const firstPage = out.slice(0, 12)
    const fromVietkite = firstPage.filter((r) => r.sellerId === 'vietkite').length
    // Before: 12 of 12. The round-robin gives that seller its best listing and then moves on.
    expect(fromVietkite).toBe(1)
    expect(new Set(firstPage.map((r) => r.sellerId)).size).toBe(12)
  })

  it('KEEPS every listing — this is an ordering, never a filter', () => {
    const out = diversifyBySeller(PROD_SHAPE)
    expect(out).toHaveLength(PROD_SHAPE.length)
    expect(new Set(out.map((r) => r.id))).toEqual(new Set(PROD_SHAPE.map((r) => r.id)))
  })

  it('leads with the seller whose BEST listing ranked highest — rank is not discarded', () => {
    // vietkite's best listing was rank 0, so it still leads the page.
    expect(diversifyBySeller(PROD_SHAPE)[0]!.id).toBe('visa-0')
  })

  it('preserves each seller relative order — a seller\'s own listings never reshuffle', () => {
    const mine = diversifyBySeller(PROD_SHAPE).filter((r) => r.sellerId === 'vietkite').map((r) => r.id)
    expect(mine).toEqual(Array.from({ length: 14 }, (_, i) => `visa-${i}`))
  })
})

describe('it is safe on the shapes that are not the problem', () => {
  it('returns a single-seller catalogue untouched — there is nothing to interleave', () => {
    const only = Array.from({ length: 8 }, (_, i) => row(`a-${i}`, 'solo'))
    expect(diversifyBySeller(only).map((r) => r.id)).toEqual(only.map((r) => r.id))
  })

  it('handles an already-diverse feed as a no-op', () => {
    const diverse = Array.from({ length: 10 }, (_, i) => row(`x-${i}`, `s-${i}`))
    expect(diversifyBySeller(diverse).map((r) => r.id)).toEqual(diverse.map((r) => r.id))
  })

  it('is a no-op below three rows', () => {
    expect(diversifyBySeller([row('a', 's'), row('b', 's')]).map((r) => r.id)).toEqual(['a', 'b'])
  })

  /**
   * ⚠️ Rows with no seller must NOT be pooled. Bucketing them together would invent exactly the
   * monopoly this function exists to break — a synthetic "no-seller" run taking consecutive slots.
   */
  it('treats seller-less rows as individuals, never as one group', () => {
    const mixed = [
      row('n-0', null), row('n-1', null), row('n-2', null),
      row('s-0', 'shop'), row('s-1', 'shop'),
    ]
    const out = diversifyBySeller(mixed)
    expect(out).toHaveLength(5)
    // The three unattributed rows keep their own slots; 'shop' contributes one per round.
    expect(out.slice(0, 4).filter((r) => r.sellerId === 'shop')).toHaveLength(1)
  })
})

describe('determinism — the SSR seed and the client feed must agree', () => {
  it('is a pure function: same input, same output, every time', () => {
    const a = diversifyBySeller(PROD_SHAPE).map((r) => r.id)
    const b = diversifyBySeller(PROD_SHAPE).map((r) => r.id)
    expect(a).toEqual(b)
  })

  it('does not mutate its input', () => {
    const input = [...PROD_SHAPE]
    const before = input.map((r) => r.id)
    diversifyBySeller(input)
    expect(input.map((r) => r.id)).toEqual(before)
  })

  /**
   * Pagination coherence: every page inside the window is a slice of ONE reordered sequence, so
   * consecutive pages neither repeat nor skip a listing. This is the property that lets the route
   * slice a reordered window instead of issuing skip/take.
   */
  it('paginates without duplicates or gaps inside the window', () => {
    const out = diversifyBySeller(PROD_SHAPE)
    const page1 = out.slice(0, 12).map((r) => r.id)
    const page2 = out.slice(12, 24).map((r) => r.id)
    const page3 = out.slice(24, 36).map((r) => r.id)
    const seen = [...page1, ...page2, ...page3]
    expect(new Set(seen).size).toBe(seen.length)
    expect(seen.length).toBe(PROD_SHAPE.length)
  })
})

describe('the window', () => {
  it('is five pages of twelve, so the reorder covers far more than anyone scrolls', () => {
    expect(FEED_DIVERSITY_WINDOW).toBe(60)
    expect(FEED_DIVERSITY_WINDOW % 12).toBe(0)
  })
})

/**
 * ⚠️ THE WINDOW EDGE — the case codex caught on review and the fixture above cannot reach.
 * The route slices a sequence of [diversified first WINDOW] ++ [natural tail]. A page straddling
 * the boundary must still come back FULL: a short page is read by the client as "feed exhausted",
 * and a client that advances by the requested limit instead skips the rows that were never sent.
 */
describe('pages that straddle the window edge', () => {
  const big = Array.from({ length: 90 }, (_, i) => row(`r-${i}`, i < 40 ? 'bulk' : `s-${i}`))
  /** Exactly what src/app/api/listings/route.ts builds. */
  const sequence = (rows: typeof big) => [
    ...diversifyBySeller(rows.slice(0, FEED_DIVERSITY_WINDOW)),
    ...rows.slice(FEED_DIVERSITY_WINDOW),
  ]

  it('returns a FULL page when the slice crosses the boundary', () => {
    const page = sequence(big).slice(55, 55 + 12)
    expect(page).toHaveLength(12)
  })

  it('covers every row exactly once across consecutive pages spanning the edge', () => {
    const seq = sequence(big)
    const seen: string[] = []
    for (let off = 0; off < big.length; off += 12) seen.push(...seq.slice(off, off + 12).map((r) => r.id))
    expect(seen).toHaveLength(big.length)
    expect(new Set(seen).size).toBe(big.length)
  })

  it('leaves the tail past the window in natural rank order', () => {
    const seq = sequence(big)
    expect(seq.slice(FEED_DIVERSITY_WINDOW).map((r) => r.id))
      .toEqual(big.slice(FEED_DIVERSITY_WINDOW).map((r) => r.id))
  })
})

describe('diversityAppliesTo', () => {
  // ⛔ THE REGRESSION. With a visa desk and a ticket partner in the catalogue, `sort=price-low`
  // returned 0, 30k, 790k, 50k, 1.24M, 60k, 1.32M, 100k on production (2026-08-24): two
  // individually-ascending lists zipped together by the seller round-robin. Every row was sorted
  // and the feed was not, so the cheapest listing sat in row 2.
  it('leaves an explicitly chosen order alone', () => {
    for (const sort of ['price-low', 'price-high', 'recent', 'popular']) {
      expect(diversityAppliesTo(sort)).toBe(false)
    }
  })

  it('still applies to the default blend, which is what it was built for', () => {
    expect(diversityAppliesTo(DEFAULT_FEED_SORT)).toBe(true)
    expect(DEFAULT_FEED_SORT).toBe('newest') // legacy name for the relevance blend, not "recent"
  })

  // An unknown string is what the route sees for a hand-typed or stale URL; the route resolves it
  // to the default, so anything that is not a known explicit sort must be treated as no preference.
  it('treats an unrecognised sort as no preference', () => {
    expect(diversityAppliesTo('')).toBe(false)
    expect(diversityAppliesTo('nonsense')).toBe(false)
  })
})

// A round-robin over rows a caller sorted by price is exactly the production failure, expressed
// as a unit: the mechanism is not wrong, applying it here is.
describe('the interaction the gate prevents', () => {
  it('demonstrates that diversifyBySeller destroys a price ordering', () => {
    const byPrice = [
      { id: 'a', sellerId: 's1', price: 30_000 },
      { id: 'b', sellerId: 's1', price: 50_000 },
      { id: 'c', sellerId: 's1', price: 60_000 },
      { id: 'd', sellerId: 's2', price: 790_000 },
      { id: 'e', sellerId: 's2', price: 1_240_000 },
      { id: 'f', sellerId: 's2', price: 1_320_000 },
    ]
    const out = diversifyBySeller(byPrice).map((r) => r.price)
    expect(out).toEqual([30_000, 790_000, 50_000, 1_240_000, 60_000, 1_320_000])
    // Sorted input, unsorted output — which is why the route must not call this on a price sort.
    expect(out).not.toEqual([...out].sort((x, y) => x - y))
  })
})

/**
 * ⛔ THE HALF `diversifyBySeller` CANNOT DO. It reorders a window it is HANDED, so when the top 60
 * by rankScore are all one seller it returns them untouched (`bySeller.size < 2`) and the front
 * page is one catalogue. Measured on production 2026-09-08: 10,215 listings, nine sellers, and all
 * 48 first-page cards from a single shop whose 152 imported rows shared an identical rankScore.
 * `mergeRoundRobin` is what turns per-seller fetches into an interleaved window.
 */
describe('mergeRoundRobin', () => {
  it('⛔ INTERLEAVES, so no seller can hold a run', () => {
    expect(mergeRoundRobin([['a1', 'a2', 'a3'], ['b1', 'b2'], ['c1']]))
      .toEqual(['a1', 'b1', 'c1', 'a2', 'b2', 'a3'])
  })

  // ⚠️ Group order is priority order: the strongest seller still leads the page.
  it('keeps the first group leading and preserves order within a group', () => {
    const out = mergeRoundRobin([['a1', 'a2'], ['b1', 'b2']])
    expect(out[0]).toBe('a1')
    expect(out.indexOf('a1')).toBeLessThan(out.indexOf('a2'))
    expect(out.indexOf('b1')).toBeLessThan(out.indexOf('b2'))
  })

  // A shallow seller stops appearing rather than leaving a hole in the feed.
  it('skips exhausted groups instead of leaving gaps', () => {
    expect(mergeRoundRobin([['a1'], ['b1', 'b2', 'b3']])).toEqual(['a1', 'b1', 'b2', 'b3'])
  })

  it('loses nothing and invents nothing', () => {
    const groups = [['a1', 'a2'], ['b1'], [], ['c1', 'c2', 'c3']]
    const out = mergeRoundRobin(groups)
    expect(out).toHaveLength(6)
    expect([...out].sort()).toEqual(['a1', 'a2', 'b1', 'c1', 'c2', 'c3'])
  })

  it('handles the empty and single-group cases', () => {
    expect(mergeRoundRobin([])).toEqual([])
    expect(mergeRoundRobin([[], []])).toEqual([])
    expect(mergeRoundRobin([['only']])).toEqual(['only'])
  })
})

/**
 * ⛔ SHARED SEATS — the shape measured on production 2026-09-25: nine carriers imported as nine
 * storefronts, 7 plans each, all tied at the top of the rank order, filling 18 of the first 24 cards.
 */
describe('a catalogue sold by many storefronts shares one seat', () => {
  const esim = (carrier: string, i: number) => ({ id: `${carrier}-${i}`, sellerId: carrier, subcategorySlug: 'esim' })
  const CARRIERS = ['fpt', 'local', 'vnsky', 'wintel', 'itel', 'vnm', 'mobi', 'vina', 'viettel']
  const SHAPE = [
    ...CARRIERS.flatMap((c) => Array.from({ length: 7 }, (_, i) => esim(c, i))),
    ...Array.from({ length: 20 }, (_, i) => ({ id: `other-${i}`, sellerId: `seller-${i}`, subcategorySlug: null })),
  ]

  it('WITHOUT the rule, nine carriers are nine seats — the flood', () => {
    const first = diversifyBySeller(SHAPE).slice(0, 24)
    expect(first.filter((r) => r.subcategorySlug === 'esim').length).toBeGreaterThanOrEqual(9)
  })

  it('WITH the rule, the catalogue takes one card per round', () => {
    const first = diversifyBySeller(SHAPE, { sharedSeats: true }).slice(0, 21)
    // 21 seats in round one: the catalogue's first row, then the twenty other sellers.
    expect(first.filter((r) => r.subcategorySlug === 'esim')).toHaveLength(1)
  })

  it('keeps every row — a reorder, never a cap', () => {
    const out = diversifyBySeller(SHAPE, { sharedSeats: true })
    expect(out).toHaveLength(SHAPE.length)
    expect(new Set(out.map((r) => r.id)).size).toBe(SHAPE.length)
  })

  it('is off inside the aisle itself, where the carriers ARE the variety', () => {
    expect(sharedSeatsFor('esim')).toBe(false)
    expect(sharedSeatsFor(null)).toBe(true)
    // Any other subcategory has no catalogue rows to collapse — the rule would only cost a query.
    expect(sharedSeatsFor('visa-legal')).toBe(false)
    expect(sharedSeatsFor(undefined)).toBe(true)
    const aisle = diversifyBySeller(SHAPE.filter((r) => r.subcategorySlug === 'esim'), { sharedSeats: sharedSeatsFor('esim') })
    expect(new Set(aisle.slice(0, 9).map((r) => r.sellerId)).size).toBe(9)
  })

  it('seats a row by its seller unless the rule is on AND the row is in a shared subcategory', () => {
    expect(seatKey({ id: 'a', sellerId: 's', subcategorySlug: 'esim' })).toBe('s')
    expect(seatKey({ id: 'a', sellerId: 's', subcategorySlug: 'esim' }, { sharedSeats: true })).toBe('__catalogue__esim')
    expect(seatKey({ id: 'a', sellerId: 's', subcategorySlug: 'visa-legal' }, { sharedSeats: true })).toBe('s')
    expect(seatKey({ id: 'a', sellerId: null }, { sharedSeats: true })).toBe('__no-seller__a')
  })
})

/**
 * ⛔ K-JOBS (2026-09-29): 7 of the first 12 home cards were linked jobs, one per board storefront.
 * The boards share ONE seat — keyed by SELLER, so a member's own job post keeps its own.
 */
describe('the job boards share one seat', () => {
  it('seats every board as one catalogue, only when the rule is on', () => {
    for (const id of JOB_SELLER_IDS) {
      expect(seatKey({ id: 'x', sellerId: id, subcategorySlug: 'teaching' }, { sharedSeats: true })).toBe('__catalogue__job-boards')
      expect(seatKey({ id: 'x', sellerId: id, subcategorySlug: 'teaching' })).toBe(id)
    }
    // A member's own teaching post is not a board: its seller is its seat.
    expect(seatKey({ id: 'x', sellerId: 'member-1', subcategorySlug: 'teaching' }, { sharedSeats: true })).toBe('member-1')
  })

  it('12 job rows from 6 boards plus 6 other sellers → at most one job in the first 7', () => {
    const boards = JOB_SELLER_IDS.slice(0, 6)
    const jobs = boards.flatMap((b) => [row(`${b}-0`, b), row(`${b}-1`, b)])
    const others = Array.from({ length: 6 }, (_, i) => row(`o${i}`, `seller-${i}`))
    const out = diversifyBySeller([...jobs, ...others], { sharedSeats: true })
    expect(out.slice(0, 7).filter((r) => JOB_SELLER_IDS.includes(r.sellerId!))).toHaveLength(1)
    expect(out).toHaveLength(18) // a round-robin, not a cap: every row is still in the feed
  })

  it('is off inside Jobs (the boards ARE the variety there) and inside any subcategory', () => {
    expect(sharedSeatsFor(null, 'jobs')).toBe(false)
    expect(sharedSeatsFor(null, null)).toBe(true)
    expect(sharedSeatsFor(null, 'services')).toBe(true)
    expect(sharedSeatsFor('esim', null)).toBe(false)
  })
})

/**
 * ⛔ home-01 (UX program 2, 2026-10-04): 0 of the first 12 home cards were used goods — the vehicle
 * import's seven storefronts took seven seats. They share ONE, keyed by SELLER (corrections: a member's
 * own car or motorbike for rent keeps its own seat).
 */
describe('the vehicle-rental storefronts share one seat', () => {
  it("seats exactly the importer's storefronts — the literal copy cannot drift from VEHICLE_SELLERS", () => {
    // feed-diversity.ts keeps the ids as a literal (importing the importer would load its tables into
    // every feed route); a storefront the importer adds must fail here until the copy has it too.
    expect([...SHARED_SEAT_SELLERS['vehicle-rentals']].sort()).toEqual([...VEHICLE_SELLER_IDS].sort())
    // The car rental partners (2026-11-17) share one seat of their own: four storefronts written at once.
    expect(SHARED_SEAT_SELLERS['car-partners']).toHaveLength(4)
    for (const id of SHARED_SEAT_SELLERS['car-partners']) expect(seatKey({ id: 'x', sellerId: id, subcategorySlug: 'car-rental' }, { sharedSeats: true })).toBe('__catalogue__car-partners')
    // …and the motorbike rental partners (2026-11-22): two storefronts, 23 listings written at once; HIMOTO (Hà Nội, 2026-11-30) the third, Dung Motorbikes (2026-12-25) the fourth, Xe Tốt Xuân Hạnh (2026-12-29) the fifth, Phuong Nam Motobike the sixth.
    expect(SHARED_SEAT_SELLERS['moto-partners']).toHaveLength(6)
    expect(SHARED_SEAT_SELLERS['housing-partners']).toHaveLength(4)
    for (const id of SHARED_SEAT_SELLERS['moto-partners']) expect(seatKey({ id: 'x', sellerId: id, subcategorySlug: 'motorbike-rental' }, { sharedSeats: true })).toBe('__catalogue__moto-partners')
    expect(VEHICLE_SELLER_IDS).toHaveLength(7)
    for (const id of VEHICLE_SELLER_IDS) expect(id).toMatch(/^vehicle-import-seller-/)
  })

  it('6 vehicle rentals from 6 storefronts take one seat', () => {
    const shops = VEHICLE_SELLER_IDS.slice(0, 6)
    const cars = shops.map((s, i) => ({ id: `v${i}`, sellerId: s, subcategorySlug: i % 2 ? 'motorbike-rental' : 'car-rental' }))
    const goods = Array.from({ length: 6 }, (_, i) => row(`g${i}`, `seller-${i}`))
    const out = diversifyBySeller([...cars, ...goods], { sharedSeats: true })
    // Round one is the vehicle seat's best card plus the six sellers: one vehicle in the first seven.
    expect(out.slice(0, 7).filter((r) => VEHICLE_SELLER_IDS.includes(r.sellerId!))).toHaveLength(1)
    expect(new Set(cars.map((r) => seatKey(r, { sharedSeats: true })))).toEqual(new Set(['__catalogue__vehicle-rentals']))
    expect(out).toHaveLength(12) // a round-robin, not a cap
  })

  it("a member's own car rental keeps its own seat, and the seat is off without the rule", () => {
    expect(seatKey({ id: 'm', sellerId: 'member-7', subcategorySlug: 'car-rental' }, { sharedSeats: true })).toBe('member-7')
    expect(seatKey({ id: 'x', sellerId: VEHICLE_SELLER_IDS[0], subcategorySlug: 'car-rental' })).toBe(VEHICLE_SELLER_IDS[0])
    // Inside the aisle itself every storefront is its own seat again.
    expect(sharedSeatsFor('car-rental', 'rentals')).toBe(false)
  })
})

/**
 * ⛔ K-VARIANTS (2026-09-29): the electronics rail was eight variants of one iPhone from one seller
 * under one cover photo. diversifyRail may DROP rows (a rail is a sample), unlike the feed.
 */
describe('diversifyRail', () => {
  /** A cover whose dHash is one hex digit repeated: any two different digits differ in ≥16 bits. */
  const H = (n: number) => `https://x.supabase.co/l/${n}-h${(n % 16).toString(16).repeat(16)}.webp`
  const SAME = 'https://x.supabase.co/l/a-hd8d6d6f4d6d6d6d4.webp'
  const rail = (id: string, sellerId: string, cover: string, model: string | null = null) =>
    ({ id, sellerId, images: [cover], brandSlug: model ? 'apple' : null, model })

  it('8 same-cover iPhones plus 4 others → one iPhone, first', () => {
    const phones = Array.from({ length: 8 }, (_, i) => rail(`p${i}`, 'shop', SAME, `iPhone 18 Pro ${i}`))
    const others = [rail('o1', 's1', H(1)), rail('o2', 's2', H(2)), rail('o3', 's3', H(3)), rail('o4', 's4', H(4))]
    const out = diversifyRail([...phones, ...others], { take: 8 })
    expect(out[0].id).toBe('p0')
    expect(out.filter((r) => r.id.startsWith('p'))).toHaveLength(1)
    expect(out).toHaveLength(5)
  })

  it('a one-seller rail of distinct covers stays full (no per-seat cap under three seats)', () => {
    const rows = Array.from({ length: 10 }, (_, i) => rail(`r${i}`, 'only', H(i)))
    expect(diversifyRail(rows, { take: 8 })).toHaveLength(8)
  })

  it('one card per (seller, model), at most two per seller once three sellers are in reach', () => {
    const rows = [
      rail('a1', 'a', H(1), 'Galaxy S25'), rail('a2', 'a', H(2), 'Galaxy S25'), rail('a3', 'a', H(3), 'Galaxy S24'),
      rail('a4', 'a', H(4), 'Galaxy S23'), rail('b1', 'b', H(5), null), rail('c1', 'c', H(6), null),
    ]
    const out = diversifyRail(rows, { take: 8 }).map((r) => r.id)
    expect(out).not.toContain('a2') // same seller, same model as a1
    expect(out.filter((id) => id.startsWith('a'))).toHaveLength(2)
  })

  it('modelScope "global" dedupes a model across sellers; interleave off keeps the given order', () => {
    const rows = [rail('x', 's1', H(1), 'iPhone 17'), rail('y', 's2', H(2), 'iPhone 17'), rail('z', 's1', H(3), 'iPhone 16')]
    expect(diversifyRail(rows, { take: 6, modelScope: 'global', interleave: false, perSeat: Infinity }).map((r) => r.id)).toEqual(['x', 'z'])
  })

  it('same input, same output', () => {
    const rows = Array.from({ length: 20 }, (_, i) => rail(`r${i}`, `s${i % 4}`, H(i), i % 3 ? `M${i % 5}` : null))
    expect(diversifyRail(rows, { take: 8 })).toEqual(diversifyRail(rows, { take: 8 }))
  })

  it('⛔ `min` is a floor: a pool that is one photo throughout keeps its rail, distinct rows first', () => {
    // One importer, one cover, one model: the rules alone keep a single card, and the home client
    // hides a rail under MIN_RAIL_ITEMS (3) — the category rail used to show eight.
    const same = Array.from({ length: 12 }, (_, i) => rail(`p${i}`, 'shop', SAME, 'iPhone 18 Pro'))
    expect(diversifyRail(same, { take: 8 })).toHaveLength(1)
    expect(diversifyRail(same, { take: 8, min: 4 }).map((r) => r.id)).toEqual(['p0', 'p1', 'p2', 'p3'])
    // The distinct rows lead and the repeats fill behind them, in rail order.
    const mixed = [...same.slice(0, 5), rail('o1', 'shop', H(1))]
    expect(diversifyRail(mixed, { take: 8, min: 4 }).map((r) => r.id)).toEqual(['p0', 'o1', 'p1', 'p2'])
    // A floor never overrides a rail that already clears it, and never exceeds `take`.
    const distinct = Array.from({ length: 10 }, (_, i) => rail(`r${i}`, 'only', H(i)))
    expect(diversifyRail(distinct, { take: 8, min: 4 })).toEqual(diversifyRail(distinct, { take: 8 }))
    expect(diversifyRail(same, { take: 2, min: 4 })).toHaveLength(2)
  })
})

/**
 * ⛔ C7 (UX program 2, owner 2026-10-05): the home page's default feed seats second-hand goods — at least
 * two of the first four cards and four of the first twelve, whenever the head holds that many. Measured
 * read-only on production the same day: every seat the round-robin dealt first was a rental importer or a
 * shared catalogue, so the first goods card was the ninth. Seats only — rankScore is never read here.
 */
describe('the goods seats (home default feed)', () => {
  type SeatRow = { id: string; sellerId: string; listingType: string; condition?: string | null; category: { slug: string } }
  const goods = (id: string, sellerId = id, slug = 'electronics'): SeatRow => ({ id, sellerId, listingType: 'sell', condition: 'used', category: { slug } })
  const rental = (id: string, sellerId = id): SeatRow => ({ id, sellerId, listingType: 'rent', category: { slug: 'rentals' } })
  const ids = (rows: { id: string }[]) => rows.map((r) => r.id)
  const goodsIn = (rows: SeatRow[], n: number) => rows.slice(0, n).filter(isSecondHandGoods).length
  /** Twelve rentals from twelve sellers, then four goods from four shops, then more rentals. */
  const NO_EARLY_GOODS = [
    ...Array.from({ length: 12 }, (_, i) => rental(`r${i}`)),
    goods('g0'), goods('g1'), goods('g2'), goods('g3'),
    ...Array.from({ length: 6 }, (_, i) => rental(`t${i}`)),
  ]

  it('pins the minimums the disclosure states in words (legal-copy.test.tsx holds the words)', () => {
    expect(GOODS_SEATS).toEqual([{ within: 4, min: 2 }, { within: 12, min: 4 }])
    expect(GOODS_SEAT_ROWS).toBe(4)
  })

  it('⛔ with no goods among the first twelve, goods take cards 3, 4, 11 and 12 — cards 1 and 2 stay the feed’s own', () => {
    const out = reserveGoodsSeats(NO_EARLY_GOODS)
    expect(ids(out).slice(0, 12)).toEqual(['r0', 'r1', 'g0', 'g1', 'r2', 'r3', 'r4', 'r5', 'r6', 'r7', 'g2', 'g3'])
    // The rentals it displaced follow in their own order, and the tail is untouched.
    expect(ids(out).slice(12)).toEqual(['r8', 'r9', 'r10', 'r11', 't0', 't1', 't2', 't3', 't4', 't5'])
    expect(goodsIn(out, 4)).toBe(2)
    expect(goodsIn(out, 12)).toBe(4)
  })

  it('goods the feed already deals early count where they fall — only the shortfall moves', () => {
    const head = [goods('g0'), rental('r0'), rental('r1'), rental('r2'), rental('r3'), goods('g1'), ...Array.from({ length: 8 }, (_, i) => rental(`s${i}`)), goods('g2'), goods('g3')]
    const out = reserveGoodsSeats(head)
    // Card 1 is already goods; card 4 is the first seat that has to be claimed.
    expect(ids(out).slice(0, 4)).toEqual(['g0', 'r0', 'r1', 'g1'])
    expect(goodsIn(out, 12)).toBe(4)
    expect(ids(out).slice(10, 12)).toEqual(['g2', 'g3'])
  })

  it('a head that already meets both minimums comes back unchanged', () => {
    const head = [rental('r0'), goods('g0'), rental('r1'), goods('g1'), rental('r2'), goods('g2'), rental('r3'), goods('g3'), rental('r4'), rental('r5'), rental('r6'), rental('r7'), rental('r8')]
    expect(ids(reserveGoodsSeats(head))).toEqual(ids(head))
  })

  it('a claimed seat prefers a shop with no goods card yet — four seats are four shops when four exist', () => {
    const head = [
      ...Array.from({ length: 4 }, (_, i) => rental(`r${i}`)),
      goods('a1', 'A'), goods('a2', 'A'), goods('a3', 'A'), goods('b1', 'B'), goods('c1', 'C'), goods('d1', 'D'),
      ...Array.from({ length: 8 }, (_, i) => rental(`s${i}`)),
    ]
    const out = reserveGoodsSeats(head)
    expect(ids(out).slice(2, 4)).toEqual(['a1', 'b1'])
    expect(new Set(out.slice(0, 12).filter(isSecondHandGoods).map((r) => r.sellerId))).toEqual(new Set(['A', 'B', 'C', 'D']))
  })

  it('…and repeats a shop only when no other shop has goods to offer', () => {
    const head = [
      ...Array.from({ length: 6 }, (_, i) => rental(`r${i}`)), goods('a1', 'A'), goods('a2', 'A'),
      ...Array.from({ length: 6 }, (_, i) => rental(`s${i}`)), goods('a3', 'A'), goods('a4', 'A'),
    ]
    const out = reserveGoodsSeats(head)
    expect(ids(out).slice(0, 4)).toEqual(['r0', 'r1', 'a1', 'a2'])
    expect(ids(out).slice(4, 12)).toEqual(['r2', 'r3', 'r4', 'r5', 's0', 's1', 'a3', 'a4'])
  })

  it('⛔ not enough goods: the seats it can fill, then the feed in order; none at all leaves the head untouched', () => {
    const one = [...Array.from({ length: 10 }, (_, i) => rental(`r${i}`)), goods('g0'), rental('r10')]
    expect(ids(reserveGoodsSeats(one))).toEqual(['r0', 'r1', 'g0', 'r2', 'r3', 'r4', 'r5', 'r6', 'r7', 'r8', 'r9', 'r10'])
    const none = Array.from({ length: 20 }, (_, i) => rental(`r${i}`))
    expect(ids(reserveGoodsSeats(none))).toEqual(ids(none))
    expect(reserveGoodsSeats([])).toEqual([])
  })

  it('⛔ a permutation that keeps every non-goods row in order, and meets both minimums whenever it can — 2,000 generated heads', () => {
    let seed = 7
    const rand = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648
    for (let n = 0; n < 2000; n++) {
      const len = Math.floor(rand() * 40)
      const share = rand()
      const head: SeatRow[] = Array.from({ length: len }, (_, i) =>
        rand() < share ? goods(`g${i}`, `shop${Math.floor(rand() * 5)}`) : rental(`r${i}`, `owner${Math.floor(rand() * 9)}`))
      const out = reserveGoodsSeats(head)
      expect(out).toHaveLength(head.length)
      expect(new Set(ids(out))).toEqual(new Set(ids(head)))
      const total = head.filter(isSecondHandGoods).length
      expect(goodsIn(out, 4)).toBeGreaterThanOrEqual(Math.min(2, total))
      expect(goodsIn(out, 12)).toBeGreaterThanOrEqual(Math.min(4, total))
      // Only goods rows move: every other row keeps the dealt order.
      expect(ids(out.filter((r) => !isSecondHandGoods(r)))).toEqual(ids(head.filter((r) => !isSecondHandGoods(r))))
      // Pure: the same head gives the same order (the SSR head and the API's head must agree).
      expect(ids(reserveGoodsSeats(head))).toEqual(ids(out))
    }
  })

  it('diversifyBySeller reserves them only when asked — every other caller is unchanged', () => {
    const rows = [...Array.from({ length: 12 }, (_, i) => rental(`r${i}`)), goods('g0'), goods('g1'), goods('g2'), goods('g3')]
    expect(ids(diversifyBySeller(rows))).toEqual(ids(rows))
    expect(ids(diversifyBySeller(rows, { sharedSeats: true }))).toEqual(ids(rows))
    const seated = diversifyBySeller(rows, { sharedSeats: true, goodsSeats: true })
    expect(goodsIn(seated, 4)).toBe(2)
    expect(goodsIn(seated, 12)).toBe(4)
    // The seats apply after the deal, so the seller round-robin still decides everything else.
    expect(ids(seated)).toEqual(ids(reserveGoodsSeats(diversifyBySeller(rows, { sharedSeats: true }))))
  })

  it('goods = for sale, in a category of things', () => {
    expect(isSecondHandGoods(goods('x'))).toBe(true)
    expect(isSecondHandGoods(goods('x', 'x', 'furniture-appliances'))).toBe(true)
    expect(isSecondHandGoods(rental('x'))).toBe(false)
    // VinWonders' tickets are `sell` rows, and a house for sale is real estate — neither is second-hand goods.
    expect(isSecondHandGoods(goods('x', 'x', 'tickets-travel'))).toBe(false)
    expect(isSecondHandGoods(goods('x', 'x', 'property'))).toBe(false)
    expect(isSecondHandGoods({ listingType: 'wanted', category: { slug: 'electronics' } })).toBe(false)
    expect(isSecondHandGoods({ listingType: 'sell' })).toBe(false)
    // ⛔ The published sentence says second-hand: a new or unrecorded condition never claims a seat.
    expect(isSecondHandGoods({ listingType: 'sell', condition: 'used', category: { slug: 'electronics' } })).toBe(true)
    expect(isSecondHandGoods({ listingType: 'sell', condition: 'new', category: { slug: 'electronics' } })).toBe(false)
    expect(isSecondHandGoods({ listingType: 'sell', condition: null, category: { slug: 'electronics' } })).toBe(false)
    expect(isSecondHandGoods({ listingType: 'sell', category: { slug: 'vehicles' } })).toBe(false)
    expect(isSecondHandGoods({ listingType: 'sell', category: null })).toBe(false)
  })

  it('⛔ every category that takes `sell` is classified — a new one fails here until somebody decides', () => {
    // Real estate, bookings, consumables and animals take `sell` and are not second-hand goods.
    const NOT_GOODS = ['property', 'tickets-travel', 'food-drink', 'pets']
    for (const c of TAXONOMY) {
      if (!c.types.includes('sell')) {
        expect(GOODS_CATEGORY_SLUGS, c.slug).not.toContain(c.slug)
        continue
      }
      expect(GOODS_CATEGORY_SLUGS.includes(c.slug) !== NOT_GOODS.includes(c.slug), `${c.slug} must be goods or not-goods, not both or neither`).toBe(true)
    }
    for (const slug of GOODS_CATEGORY_SLUGS) expect(CATEGORY_BY_SLUG[slug]?.types, slug).toContain('sell')
    for (const slug of ['rentals', 'jobs', 'teachers', 'services']) expect(GOODS_CATEGORY_SLUGS).not.toContain(slug)
  })
})

describe('goodsSeatsFor — the API serves the home feed only for the explorer’s default request', () => {
  const on = (qs: string) => goodsSeatsFor(new URLSearchParams(qs))

  it('⛔ the explorer’s own default request, every page, every language (listings-explorer.tsx fetchFeedPage)', () => {
    for (const offset of [0, 12, 24, 48]) {
      // ⛔ EXACTLY AS THE EXPLORER SENDS IT, `adc=1` included (it lacked it from 2026-11-25 to 11-30 while the explorer sent it).
      expect(on(`sort=newest&verified=true&limit=12&offset=${offset}&lang=en&adc=1`)).toBe(true)
      expect(on(`sort=newest&verified=true&limit=12&offset=${offset}&lang=vi&adc=1&adpreview=1`)).toBe(true)
      expect(on(`sort=newest&verified=true&limit=12&offset=${offset}&lang=en`)).toBe(true)
      expect(on(`sort=newest&verified=true&limit=12&offset=${offset}&lang=vi`)).toBe(true)
      expect(on(`lang=ko&sort=newest&verified=all&limit=12&offset=${offset}&lang=ko`)).toBe(true)
    }
    expect(on('')).toBe(true)
    expect(on('facets=0&limit=24')).toBe(true)
    // An empty value is no value, and `all` is feed-query.ts's "no filter".
    expect(on('q=&district=all&category=all&type=all&condition=all')).toBe(true)
  })

  it('⛔ off for anything that chooses: a category, a filter, words, another order, a storefront', () => {
    for (const qs of [
      'category=electronics', 'subcategory=phones', 'subcategory=all', 'q=sofa', 'q=all', 'sort=price-low', 'sort=recent',
      'district=d1', 'province=Ho Chi Minh', 'ward=Ben Nghe', 'seller=abc', 'excludeSeller=abc', 'type=sell',
      'condition=used', 'priceMin=1000', 'priceMax=5000', 'deal=good', 'featured=true', 'attr_color=red',
      'range_year=2010-2020', 'hasVideo=1', 'building=sunrise-city', 'lat=10.7&lng=106.6&radiusKm=5',
      'brand=apple', 'model=iPhone 15', 'line=iPhone', 'priorityCategory=electronics', 'kind=places', 'homes=1',
      'histogram=1', 'ids=a,b',
      // ⚠️ An UNKNOWN parameter turns them off too: a filter added next month fails toward "unchanged".
      'utm_source=fb',
    ]) expect(on(`sort=newest&verified=true&limit=12&offset=0&${qs}`), qs).toBe(false)
  })

  it('⛔ the home render’s rules are the rules the API derives for that request — or page 2 repeats or skips a card', () => {
    const p = new URLSearchParams('sort=newest&verified=true&limit=12&offset=12&lang=vi&adc=1')
    expect({ sharedSeats: sharedSeatsFor(p.get('subcategory'), p.get('category')), goodsSeats: goodsSeatsFor(p) }).toEqual(HOME_FEED_SEATS)
    expect(HOME_FEED_SEATS).toEqual({ sharedSeats: true, goodsSeats: true })
    expect(Object.isFrozen(HOME_FEED_SEATS)).toBe(true)
  })
})

describe('splitRepeatedCovers', () => {
  // The real column: a JSON string, the shape LISTING_CARD_SELECT reads (an array here hid that it never matched).
  const row = (id: string, hash?: string) => ({ id, images: JSON.stringify(hash ? [`https://x/${id}-h${hash}.webp`, 'https://x/second.webp'] : ['https://x/old.webp']) })
  const a = 'cdcc49dbb9210d0f'
  const b = '43361dafa78f2f1f'

  it('keeps the first row of a cover and moves later ones to repeats, in order, even when each row has its own file', () => {
    const { distinct, repeats } = splitRepeatedCovers([row('1', a), row('2', a), row('3', b), row('4', a)])
    expect(distinct.map((r) => r.id)).toEqual(['1', '3'])
    expect(repeats.map((r) => r.id)).toEqual(['2', '4'])
  })
  it('never calls an unhashed or photoless row a repeat', () => {
    const { distinct, repeats } = splitRepeatedCovers([row('1'), row('2'), { id: '3', images: '[]' }, { id: '4' }])
    expect(distinct).toHaveLength(4)
    expect(repeats).toHaveLength(0)
  })
  it('loses nothing', () => {
    const rows = [row('1', a), row('2', a), row('3', b), row('4', b), row('5')]
    const { distinct, repeats } = splitRepeatedCovers(rows)
    expect([...distinct, ...repeats].map((r) => r.id).sort()).toEqual(['1', '2', '3', '4', '5'])
  })
})

/**
 * 2026-11-18: a 154-row partner import filled Trending's whole pool, so the per-seat cap switched off and 14 of 16 cards
 * were one seller. crowdingSellers names who a top-up read leaves out.
 */
describe('crowdingSellers', () => {
  const row = (id: string, sellerId: string, subcategorySlug: string | null = null) => ({ id, sellerId, subcategorySlug })

  it('a pool that fills the rail two to a seat needs no top-up', () => {
    const rows = Array.from({ length: 40 }, (_, i) => row(`l${i}`, `s${i % 10}`))
    expect(crowdingSellers(rows, { take: 16 })).toEqual([])
  })

  it('names the one seller that is the whole pool', () => {
    const rows = Array.from({ length: 96 }, (_, i) => row(`l${i}`, 'big'))
    expect(crowdingSellers(rows, { take: 16 })).toEqual(['big'])
  })

  it('names only the seats over two when a few small sellers sit beside the crowd', () => {
    const rows = [...Array.from({ length: 90 }, (_, i) => row(`b${i}`, 'big')), row('x1', 'small1'), row('x2', 'small2'), row('x3', 'small2')]
    expect(crowdingSellers(rows, { take: 16 })).toEqual(['big'])
  })

  it('leaves out every seller of a crowding shared seat together', () => {
    const rows = Array.from({ length: 40 }, (_, i) => row(`e${i}`, `carrier${i % 4}`, 'esim'))
    expect(crowdingSellers(rows, { take: 16 }).sort()).toEqual(['carrier0', 'carrier1', 'carrier2', 'carrier3'])
  })

  it('follows the rail\'s own perSeat', () => {
    const rows = Array.from({ length: 24 }, (_, i) => row(`l${i}`, `s${i % 4}`))
    expect(crowdingSellers(rows, { take: 16, perSeat: 4 })).toEqual([])
    expect(crowdingSellers(rows, { take: 16 })).toEqual(['s0', 's1', 's2', 's3'])
  })
})

describe('diversifyRail fillCapped', () => {
  const row = (id: string, sellerId: string) => ({ id, sellerId, subcategorySlug: null, images: [`https://x/${id}.webp`] })
  // Three seats in reach switch the cap on: big ×7, shop ×2, one ×1.
  const rows = [...Array.from({ length: 7 }, (_, i) => row(`b${i}`, 'big')), row('s0', 'shop'), row('s1', 'shop'), row('o0', 'one')]

  it('off (the default): the cap leaves the rail short', () => {
    expect(diversifyRail(rows, { take: 8, interleave: false }).map((r) => r.id)).toEqual(['b0', 'b1', 's0', 's1', 'o0'])
  })

  it('on: the rows the cap alone turned away fill the rest, in rail order, after the distinct ones', () => {
    expect(diversifyRail(rows, { take: 8, interleave: false, fillCapped: true }).map((r) => r.id)).toEqual(['b0', 'b1', 's0', 's1', 'o0', 'b2', 'b3', 'b4'])
  })

  it('on: a capped row repeating a kept cover photo still stays out', () => {
    const SAME = 'https://x.supabase.co/l/a-hd8d6d6f4d6d6d6d4.webp' // a cover hash in the URL (image-hash-url.ts)
    const dup = [{ ...rows[0]!, images: [SAME] }, rows[1]!, { ...row('b2', 'big'), images: [SAME] }, ...rows.slice(7)]
    expect(diversifyRail(dup, { take: 8, interleave: false, fillCapped: true }).map((r) => r.id)).not.toContain('b2')
  })
})
