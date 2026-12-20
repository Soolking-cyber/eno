import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import pg from 'pg'
import { pg8 } from '@/test/pg8'

/**
 * The search verdict where another page speaks for the profile (owner decisions 7 and 14, 2026-10-20): the sitemaps'
 * teacher rule (an allow-list of the live teacher listings whose profile passes — fails closed) and a teacher-only
 * storefront's robots tag. The verdict's own rules are search-floor.test.ts; this pins the reads and the plumbing. The
 * reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the query.
 */
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The edition scope, in the shape the real scopedListingWhere returns (the desk excluded; the teachers category excluded
// unless opted in), recording what each read asked for.
const h = vi.hoisted(() => ({ scopeOpts: [] as unknown[] }))
const scoped = (w: object, opts?: { teachers?: boolean }) =>
  ({ AND: [w, { sellerId: { notIn: ['desk'] } }, ...(opts?.teachers ? [] : [{ categoryId: { not: 'teachers' } }])] })
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: object, opts?: { teachers?: boolean }) => { h.scopeOpts.push(opts); return scoped(w, opts) },
}))

const { searchableTeacherListingIds, storefrontTeacherRobots, teacherSitemapScope } = await import('./search-index')

const thirty = Array.from({ length: 30 }, (_, i) => `w${i}`).join(' ')
type Tp = { fullName: string; bio: string; videoUrl: string | null; videoOnRequest: boolean; hideFromSearch: boolean }
const tp = (over: Partial<Tp> = {}): Tp => ({ fullName: 'Jane Doe', bio: thirty, videoUrl: null, videoOnRequest: false, hideFromSearch: false, ...over })
type Row = { id: string; sellerId?: string; video?: string | null; profile: Tp | null; over?: Record<string, unknown> }

let profiles = 0
/** The database holds exactly these teacher rows (and the storefronts, categories and accounts they need). */
async function seed(rows: Row[]) {
  const { db7, reset } = await pg8()
  await reset()
  await db7.category.createMany({ data: ['teachers', 'phones'].map((id) => ({ id, name: id, nameVi: id, slug: id, icon: 'i', color: 'c' })) })
  await db7.seller.createMany({ data: ['s1', 's2', 'desk'].map((id) => ({ id, name: id })) })
  await db7.listing.createMany({
    data: rows.map((r) => ({
      id: r.id, sellerId: r.sellerId ?? 's1', categoryId: 'teachers', listingType: 'teacher', status: 'active', verified: true, title: 't',
      description: 'd', price: 0, location: 'l', city: 'c', images: '[]', video: r.video ?? null, ...r.over,
    })),
  })
  const tps = rows.filter((r) => r.profile).map((r) => ({
    ...r.profile!, headline: 'h', nationality: 'GB', currentCity: 'HCMC', consentPublicAt: new Date(),
    profileId: `00000000-0000-4000-8000-${String(++profiles).padStart(12, '0')}`, listingId: r.id,
  }))
  await db7.profile.createMany({ data: tps.map((t) => ({ id: t.profileId })) })
  await db7.teacherProfile.createMany({ data: tps })
}

/** One row per predicate of the reads: each has a profile in search, so dropping the predicate lets it in. */
const DECOYS: Row[] = [
  { id: 'd-unverified', profile: tp(), over: { verified: false } }, { id: 'd-sold', profile: tp(), over: { status: 'sold' } },
  { id: 'd-sell', profile: tp(), over: { listingType: 'sell', categoryId: 'phones' } }, { id: 'd-desk', sellerId: 'desk', profile: tp() },
]

const { pool } = await pg8()
let reads = 0
pool.on('acquire', () => { reads++ })
beforeAll(async () => { await pg8() }, 60_000) // the first pg8() of the file starts the database
beforeEach(() => { h.scopeOpts = []; reads = 0 })
afterAll(async () => (await pg8()).close())

describe('searchableTeacherListingIds / teacherSitemapScope', () => {
  it('reads every live teacher listing — by listingType, in the edition scope, teachers opted in — with the verdict\'s fields only', async () => {
    await seed([{ id: 'in-words', profile: tp() }, ...DECOYS])
    const original = pg.Client.prototype.query
    const sent: string[] = []
    pg.Client.prototype.query = function (this: pg.Client, ...args: unknown[]) {
      const q = args[0] as string | { text?: string }
      sent.push(typeof q === 'string' ? q : q?.text ?? '')
      return (original as (...a: unknown[]) => unknown).apply(this, args)
    } as typeof original
    try {
      expect(await searchableTeacherListingIds()).toEqual(['in-words'])
    } finally { pg.Client.prototype.query = original }
    expect(h.scopeOpts).toEqual([{ teachers: true }])
    const read = sent.filter((q) => q.includes('FROM "public"."Listing"'))
    expect(read).toHaveLength(1)
    // The listing's id and video, and the profile's five fields the verdict reads — nothing else of the person.
    expect([...read[0].matchAll(/json_build_object\(([^)]*)\)/g)].flatMap((m) => [...m[1].matchAll(/'(\w+)'/g)].map((k) => k[1])).sort())
      .toEqual(['bio', 'fullName', 'hideFromSearch', 'videoOnRequest', 'videoUrl'])
    expect(read[0]).not.toMatch(/"(headline|photoUrl|nationality|phone|email)"/)
  })

  it('keeps exactly the profiles the verdict lets in, by id', async () => {
    await seed([
      { id: 'in-words', profile: tp() },
      { id: 'in-listing-video', video: 'https://x/l.mp4', profile: tp({ bio: '' }) },
      { id: 'out-thin', profile: tp({ bio: 'Hello.' }) },
      { id: 'out-private', profile: tp({ bio: '', videoUrl: 'https://x/v.mp4', videoOnRequest: true }) },
      { id: 'out-masked', video: 'https://x/l.mp4', profile: tp({ fullName: 'nn***' }) },
      { id: 'out-hidden', profile: tp({ hideFromSearch: true }) },
      { id: 'out-broken', video: 'https://x/l.mp4', profile: null },
      { id: 'a-in-second-shop', sellerId: 's2', profile: tp() },
      ...DECOYS,
    ])
    expect(await searchableTeacherListingIds()).toEqual(['a-in-second-shop', 'in-listing-video', 'in-words'])
  })

  it('⛔ the scope is an ALLOW-LIST: any row that is not a teacher, or a teacher on the list — none passes with an empty list', async () => {
    await seed([{ id: 'in-words', profile: tp() }, { id: 'out-thin', profile: tp({ bio: 'Hi' }) }])
    expect(await teacherSitemapScope()).toEqual({ OR: [{ listingType: { not: 'teacher' } }, { id: { in: ['in-words'] } }] })
    await seed([])
    expect(await teacherSitemapScope()).toEqual({ OR: [{ listingType: { not: 'teacher' } }, { id: { in: [] } }] })
  })
})

describe('storefrontTeacherRobots — a teacher-only storefront speaks for its profile', () => {
  it('⛔ a shop with stock keeps its tag whatever its teacher card says — and is not even read (review round 2, codex)', async () => {
    await seed([{ id: 'L1', profile: tp({ hideFromSearch: true }) }])
    reads = 0
    expect(await storefrontTeacherRobots('s1', 3)).toBeUndefined()
    expect(reads).toBe(0)
    expect(h.scopeOpts).toEqual([])
  })
  it('no teacher profile either (an empty shop): unchanged — and another shop\'s, the desk\'s or a dead row never counts', async () => {
    await seed([
      { id: 'other-shop', sellerId: 's2', profile: tp({ hideFromSearch: true }) },
      { id: 'dead', profile: tp({ hideFromSearch: true }), over: { status: 'hidden' } },
      { id: 'held', profile: tp({ hideFromSearch: true }), over: { verified: false } },
      { id: 'goods', profile: tp({ hideFromSearch: true }), over: { listingType: 'sell', categoryId: 'phones' } },
    ])
    expect(await storefrontTeacherRobots('s1', 0)).toBeUndefined()
    expect(h.scopeOpts).toEqual([{ teachers: true }])
    expect(await storefrontTeacherRobots('desk', 0)).toBeUndefined()
  })
  it('⛔ teacher-only: every profile it shows out of search (hidden, masked or thin) → noindex, follow', async () => {
    for (const p of [tp({ hideFromSearch: true }), tp({ fullName: 'nn***' }), tp({ bio: 'Hi' }), tp({ fullName: 'nn***', hideFromSearch: true })]) {
      // Another shop's profile in search must not rescue this one.
      await seed([{ id: 'L1', profile: p }, { id: 'L2', sellerId: 's2', profile: tp() }])
      expect(await storefrontTeacherRobots('s1', 0), JSON.stringify(p)).toEqual({ index: false, follow: true })
    }
    await seed([{ id: 'L1', video: 'https://x/l.mp4', profile: null }])
    expect(await storefrontTeacherRobots('s1', 0)).toEqual({ index: false, follow: true })
  })
  it('teacher-only with a profile in search: unchanged', async () => {
    await seed([{ id: 'L1', profile: tp() }])
    expect(await storefrontTeacherRobots('s1', 0)).toBeUndefined()
    await seed([{ id: 'L1', profile: tp({ bio: 'Hi' }) }, { id: 'L2', profile: tp() }])
    expect(await storefrontTeacherRobots('s1', 0)).toBeUndefined()
  })
})

describe('returns what the Prisma 7 queries returned (removed with Prisma 7)', () => {
  const select = { id: true, video: true, teacherProfile: { select: { fullName: true, bio: true, videoUrl: true, videoOnRequest: true, hideFromSearch: true } } } as const
  beforeAll(async () => {
    await seed([
      { id: 'in-words', profile: tp() }, { id: 'in-listing-video', video: 'https://x/l.mp4', profile: tp({ bio: '' }) },
      { id: 'out-thin', profile: tp({ bio: 'Hello.' }) }, { id: 'out-broken', video: 'https://x/l.mp4', profile: null },
      { id: 'b-s2-out', sellerId: 's2', profile: tp({ hideFromSearch: true }) }, { id: 'c-s2-out', sellerId: 's2', profile: tp({ fullName: 'nn***' }) },
      ...DECOYS,
    ])
  })

  it('searchableTeacherListingIds: the same rows, in the same order, through the same verdict', async () => {
    const { db7 } = await pg8()
    const rows = await db7.listing.findMany({ where: scoped({ listingType: 'teacher', verified: true, status: 'active' }, { teachers: true }), select, orderBy: { id: 'asc' } })
    expect(rows.map((r) => r.id)).toEqual(['b-s2-out', 'c-s2-out', 'in-listing-video', 'in-words', 'out-broken', 'out-thin'])
    const { teacherSearchFacts, teacherSearchVerdict } = await import('./search-floor')
    expect(await searchableTeacherListingIds()).toEqual(rows.filter((r) => teacherSearchVerdict(teacherSearchFacts(r.teacherProfile, r)).indexable).map((r) => r.id))
  })

  it('storefrontTeacherRobots: the same answer for every shop', async () => {
    const { db7 } = await pg8()
    const { teacherSearchFacts, teacherSearchVerdict } = await import('./search-floor')
    const answers: unknown[] = []
    for (const sellerId of ['s1', 's2', 'desk', 'none']) {
      const rows = await db7.listing.findMany({ where: scoped({ sellerId, listingType: 'teacher', verified: true, status: 'active' }, { teachers: true }), select })
      const want = !rows.length ? undefined : rows.some((r) => teacherSearchVerdict(teacherSearchFacts(r.teacherProfile, r)).indexable) ? undefined : { index: false, follow: true }
      const got = await storefrontTeacherRobots(sellerId, 0)
      expect(got, sellerId).toEqual(want)
      answers.push(got)
    }
    expect(answers).toContainEqual({ index: false, follow: true }) // both answers occur
  })
})
