import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The weekly digest (owner, 2026-10-15) is the 2 newest apartments + the 2 newest teachers ADDED in
// the last 7 days + a sell prompt. These pin: the 7-day recency window (so "this week" is true and
// nothing repeats), the right two of each newest-first, the photo + plausibility filters, the
// teacherProfile → fallback resolution, the teachers-category opt-in, and the two kept pure helpers.
// Both reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the query.

type R = Record<string, unknown>
const h = vi.hoisted(() => ({ scopeOpts: [] as unknown[] }))

const DAY = 24 * 60 * 60 * 1000

vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The edition scope, in the shape the real scopedListingWhere returns (the desk excluded; the teachers category excluded
// unless opted in), recording what each read asked for.
const scoped = (w: object, opts?: { teachers?: boolean }) =>
  ({ AND: [w, { sellerId: { notIn: ['desk'] } }, ...(opts?.teachers ? [] : [{ categoryId: { not: 'teachers' } }])] })
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: object, opts?: { teachers?: boolean }) => { h.scopeOpts.push(opts); return scoped(w, opts) },
}))
vi.mock('@/lib/teachers/constants', () => ({ TEACHER_LISTING_TYPE: 'teacher' }))
vi.mock('@/lib/district-canonical', () => ({
  districtLabel: (_slug: string, name: string | null) => ({ en: name ? `${name} District` : '', vi: '' }),
  districtLinkSlug: (name: string) => name.toLowerCase().replace(/\s+/g, '-'),
}))

const { getDigestContent, homeHeading, plausibleHome } = await import('./digest')
const { districtLabel, districtLinkSlug } = await import('@/lib/district-canonical')

// createdAt defaults to "recently, within the window"; tests pass an age (ms ago) to order/exclude.
const ago = (ms: number) => new Date(Date.now() - ms)
const apt = (id: string, o: R = {}): R => ({
  id, title: `Apartment · 1 bed · 1 bath · 30 m² for rent — ${id}`, price: 9_000_000, currency: '₫',
  images: '["https://x/i.jpg"]', district: 'Quan 1', city: 'HCMC', areaM2: 30, attributes: '{"bedrooms":1}',
  categoryId: 'rentals', subcategorySlug: 'apartment-rental', createdAt: ago(60_000), ...o,
})
type Tp = { fullName: string; headline: string; photoUrl: string | null; status?: string } | null
const tch = (id: string, o: R & { teacherProfile?: Tp } = {}): R => ({
  id, title: `Teacher ${id}`, images: '["https://x/t.jpg"]', categoryId: 'teachers', listingType: 'teacher',
  teacherProfile: { fullName: `Teacher ${id}`, headline: 'IELTS 8.0 · 5 yrs', photoUrl: 'https://x/photo.jpg' },
  createdAt: ago(60_000), ...o,
})

let profiles = 0
/** The database holds exactly these rows (and the storefronts and categories they need). */
async function seed(rows: R[]) {
  const { db7, reset } = await pg8()
  await reset()
  await db7.category.createMany({
    data: ['rentals', 'teachers', 'phones'].map((id) => ({ id, name: id, nameVi: id, slug: id, icon: 'i', color: 'c' })),
  })
  await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }] })
  const tps: R[] = []
  await db7.listing.createMany({
    data: rows.map(({ teacherProfile, ...r }) => {
      if (teacherProfile) {
        const profileId = `00000000-0000-4000-8000-${String(++profiles).padStart(12, '0')}`
        tps.push({ nationality: 'GB', currentCity: 'HCMC', consentPublicAt: new Date(), ...(teacherProfile as R), profileId, listingId: r.id })
      }
      return { sellerId: 'shop', status: 'active', verified: true, description: 'd', location: 'l', city: 'c', price: 1, ...r } as never
    }),
  })
  if (tps.length) {
    await db7.profile.createMany({ data: tps.map((t) => ({ id: t.profileId as string })) })
    await db7.teacherProfile.createMany({ data: tps as never })
  }
}

beforeAll(async () => { await pg8() }, 60_000) // the first pg8() of the file starts the database
beforeEach(() => { h.scopeOpts = [] })
afterAll(async () => (await pg8()).close())

describe('getDigestContent — apartments', () => {
  it('returns the 2 newest (within the week), newest first, mapped to card fields', async () => {
    await seed([apt('a', { createdAt: ago(1 * DAY) }), apt('b', { createdAt: ago(2 * DAY) }), apt('c', { createdAt: ago(3 * DAY) })])
    const c = await getDigestContent()
    expect(c.apartments.map((x) => x.id)).toEqual(['a', 'b'])
    expect(c.apartments[0]).toMatchObject({ heading: 'Apartment · 1 bed · 1 bath · 30 m²', price: 9_000_000, currency: '₫', image: 'https://x/i.jpg', area: 'Quan 1 District' })
  })

  it('a tie on createdAt is broken by id, highest first', async () => {
    const at = ago(1 * DAY)
    await seed([apt('a1', { createdAt: at }), apt('a3', { createdAt: at }), apt('a2', { createdAt: at })])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['a3', 'a2'])
  })

  it('excludes apartments older than the 7-day window', async () => {
    await seed([apt('old', { createdAt: ago(8 * DAY) }), apt('fresh', { createdAt: ago(1 * DAY) })])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['fresh'])
  })

  it('drops an apartment with no usable photo (images "[\\"\\"]")', async () => {
    await seed([apt('bad', { images: '[""]', createdAt: ago(1000) }), apt('ok1', { createdAt: ago(2000) }), apt('ok2', { createdAt: ago(3000) })])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['ok1', 'ok2'])
  })

  it('drops a portal typo (3 beds in 16.5 m²)', async () => {
    await seed([apt('typo', { areaM2: 16.5, attributes: '{"bedrooms":3}', createdAt: ago(1000) }), apt('ok1', { createdAt: ago(2000) }), apt('ok2', { createdAt: ago(3000) })])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['ok1', 'ok2'])
  })

  it('keeps a ₫1,200 price typo out via the DB price band (and a ₫106M one, and keeps both ends of the band)', async () => {
    await seed([
      apt('cheap', { price: 1_200, createdAt: ago(1000) }), apt('dear', { price: 106_000_000, createdAt: ago(1500) }),
      apt('min', { price: 2_000_000, createdAt: ago(2000) }), apt('max', { price: 80_000_000, createdAt: ago(3000) }),
    ])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['min', 'max'])
  })

  it('area is null when the row has no district', async () => {
    await seed([apt('a', { district: null, city: '' })])
    expect((await getDigestContent()).apartments[0].area).toBeNull()
  })

  it('only live apartment rentals in the edition scope: every other row is left out, however new', async () => {
    await seed([
      apt('D-unverified', { verified: false, createdAt: ago(100) }), apt('D-sold', { status: 'sold', createdAt: ago(100) }),
      apt('D-room', { subcategorySlug: 'room-rental', createdAt: ago(100) }), apt('D-phones', { categoryId: 'phones', createdAt: ago(100) }),
      apt('D-desk', { sellerId: 'desk', createdAt: ago(100) }),
      apt('ok1', { createdAt: ago(2000) }), apt('ok2', { createdAt: ago(3000) }),
    ])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['ok1', 'ok2'])
  })

  it('reads the newest 50 with a photo: a row with no photo at all never takes a fetched slot', async () => {
    // 50 photo-less rows newer than the two real ones: the DB filter keeps them out of the 50 fetched.
    const none = Array.from({ length: 50 }, (_, i) => apt(`N${String(i).padStart(2, '0')}`, { images: '[]', createdAt: ago(100 + i) }))
    await seed([...none, apt('ok1', { createdAt: ago(2000) }), apt('ok2', { createdAt: ago(3000) })])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['ok1', 'ok2'])
  })

  it('bounded: 50 rows are fetched, so a 51st behind 50 unusable newer ones is not reached', async () => {
    const bad = Array.from({ length: 50 }, (_, i) => apt(`B${String(i).padStart(2, '0')}`, { images: '[""]', createdAt: ago(100 + i) }))
    await seed([...bad, apt('ok1', { createdAt: ago(2000) })])
    expect((await getDigestContent()).apartments).toEqual([])
    await seed([...bad.slice(1), apt('ok1', { createdAt: ago(2000) })])
    expect((await getDigestContent()).apartments.map((x) => x.id)).toEqual(['ok1'])
  })
})

describe('getDigestContent — teachers', () => {
  it('returns the 2 newest live teachers (within the week) with name/headline/photo', async () => {
    await seed([tch('t1', { createdAt: ago(1 * DAY) }), tch('t2', { createdAt: ago(2 * DAY) }), tch('t3', { createdAt: ago(3 * DAY) })])
    const c = await getDigestContent()
    expect(c.teachers.map((x) => x.id)).toEqual(['t1', 't2'])
    expect(c.teachers[0]).toMatchObject({ name: 'Teacher t1', headline: 'IELTS 8.0 · 5 yrs', image: 'https://x/photo.jpg' })
  })

  it('excludes teachers older than the 7-day window', async () => {
    await seed([tch('old', { createdAt: ago(10 * DAY) }), tch('fresh', { createdAt: ago(1 * DAY) })])
    expect((await getDigestContent()).teachers.map((x) => x.id)).toEqual(['fresh'])
  })

  it('only live teacher listings with a live profile, in the edition scope: every other row is left out, however new', async () => {
    await seed([
      tch('D-unverified', { verified: false, createdAt: ago(100) }), tch('D-sold', { status: 'sold', createdAt: ago(100) }),
      tch('D-sell', { listingType: 'sell', createdAt: ago(100) }), tch('D-hidden', { teacherProfile: { fullName: 'H', headline: 'h', photoUrl: 'https://x/h.jpg', status: 'hidden' }, createdAt: ago(100) }),
      tch('D-noprofile', { teacherProfile: null, createdAt: ago(100) }), tch('D-desk', { sellerId: 'desk', createdAt: ago(100) }),
      tch('ok1', { createdAt: ago(2000) }), tch('ok2', { createdAt: ago(3000) }),
    ])
    expect((await getDigestContent()).teachers.map((x) => x.id)).toEqual(['ok1', 'ok2'])
  })

  it('falls back to the listing title + first image when teacherProfile fields are empty', async () => {
    await seed([tch('t1', { title: 'Fallback Name', images: '["https://x/img.jpg"]', teacherProfile: { fullName: '', headline: '', photoUrl: null } })])
    expect((await getDigestContent()).teachers[0]).toMatchObject({ name: 'Fallback Name', headline: null, image: 'https://x/img.jpg' })
  })

  it('drops a teacher with no photo at all', async () => {
    await seed([tch('nop', { images: '[]', teacherProfile: { fullName: 'X', headline: '', photoUrl: null }, createdAt: ago(1000) }), tch('ok', { createdAt: ago(2000) })])
    expect((await getDigestContent()).teachers.map((x) => x.id)).toEqual(['ok'])
  })

  it('trims whitespace-only teacherProfile fields before the fallback', async () => {
    await seed([tch('t1', { title: 'Listing Title', images: '["https://x/img.jpg"]', teacherProfile: { fullName: '   ', headline: '  ', photoUrl: '   ' } })])
    expect((await getDigestContent()).teachers[0]).toMatchObject({ name: 'Listing Title', headline: null, image: 'https://x/img.jpg' })
  })

  it('opts the teachers category back in (2nd scopedListingWhere arg)', async () => {
    await seed([tch('t1')])
    expect((await getDigestContent()).teachers.map((x) => x.id)).toEqual(['t1'])
    expect(h.scopeOpts).toContainEqual({ teachers: true })
    // and the apartments query opts OUT (no teachers flag)
    expect(h.scopeOpts.filter((o) => o === undefined).length).toBe(1)
  })
})

describe('returns what the Prisma 7 queries returned (removed with Prisma 7)', () => {
  it('the same two apartments and two teachers from a mixed catalogue', async () => {
    const at = ago(5 * DAY)
    await seed([
      apt('a-tie1', { createdAt: at }), apt('a-tie2', { createdAt: at }), apt('a-old', { createdAt: ago(8 * DAY) }),
      apt('a-typo', { areaM2: 16.5, attributes: '{"bedrooms":3}', createdAt: ago(100) }), apt('a-bad', { images: '[""]', createdAt: ago(200) }),
      apt('a-cheap', { price: 1_200, createdAt: ago(300) }), apt('a-room', { subcategorySlug: 'room-rental', createdAt: ago(300) }),
      apt('a-desk', { sellerId: 'desk', createdAt: ago(300) }), apt('a-ok', { createdAt: ago(6 * DAY) }),
      tch('t-tie1', { createdAt: at }), tch('t-tie2', { createdAt: at }), tch('t-old', { createdAt: ago(9 * DAY) }),
      tch('t-hidden', { teacherProfile: { fullName: 'H', headline: 'h', photoUrl: null, status: 'hidden' }, createdAt: ago(100) }),
      tch('t-fallback', { teacherProfile: { fullName: ' ', headline: '', photoUrl: null }, createdAt: ago(6 * DAY) }),
      tch('t-nophoto', { images: '[]', teacherProfile: { fullName: 'N', headline: 'n', photoUrl: null }, createdAt: ago(200) }),
    ])
    const { db7 } = await pg8()
    const since = new Date(Date.now() - 7 * DAY)
    const [homeRows, teacherRows] = await Promise.all([
      db7.listing.findMany({
        where: scoped({
          verified: true, status: 'active', category: { slug: 'rentals' }, subcategorySlug: 'apartment-rental',
          price: { gte: 2_000_000, lte: 80_000_000 }, images: { not: '[]' }, createdAt: { gte: since },
        }),
        orderBy: [{ createdAt: 'desc' }, { id: 'desc' }],
        take: 50,
        select: { id: true, title: true, price: true, currency: true, images: true, district: true, city: true, areaM2: true, attributes: true },
      }),
      db7.listing.findMany({
        where: scoped({ verified: true, status: 'active', listingType: 'teacher', teacherProfile: { is: { status: 'live' } }, createdAt: { gte: since } }, { teachers: true }),
        orderBy: [{ createdAt: 'desc' }, { id: 'desc' }],
        take: 50,
        select: { id: true, title: true, images: true, teacherProfile: { select: { fullName: true, headline: true, photoUrl: true } } },
      }),
    ])
    // The cards the Prisma 7 rows make, by the digest's own rules (first image, plausibility, two of each).
    const first = (images: string) => { try { const a = JSON.parse(images); return Array.isArray(a) && a.length ? String(a[0]) : null } catch { return null } }
    const apartments = homeRows.filter((r) => first(r.images) && plausibleHome(r)).slice(0, 2).map((r) => {
      const slug = r.district?.trim() ? districtLinkSlug(r.district) : ''
      return { id: r.id, heading: homeHeading(r.title), price: r.price, currency: r.currency, image: first(r.images)!, area: slug ? districtLabel(slug, r.district).en : (r.city || null) }
    })
    const teachers = teacherRows.filter((r) => r.teacherProfile?.photoUrl?.trim() || first(r.images)).slice(0, 2).map((r) => ({
      id: r.id, name: r.teacherProfile?.fullName?.trim() || r.title, headline: r.teacherProfile?.headline?.trim() || null,
      image: (r.teacherProfile?.photoUrl?.trim() || first(r.images))!,
    }))
    expect(apartments.map((a) => a.id)).toEqual(['a-tie2', 'a-tie1'])
    expect(teachers.map((t) => t.id)).toEqual(['t-tie2', 't-tie1'])
    expect(await getDigestContent()).toEqual({ apartments, teachers })
    // The fixture, as Prisma 7 reads it: the cards above were chosen from these rows (decoys out, the ties by id).
    expect(homeRows.map((r) => r.id)).toEqual(['a-typo', 'a-bad', 'a-tie2', 'a-tie1', 'a-ok'])
    expect(teacherRows.map((r) => r.id)).toEqual(['t-nophoto', 't-tie2', 't-tie1', 't-fallback'])
  })
})

describe('homeHeading', () => {
  it('cuts at " for rent"', () => {
    expect(homeHeading('Apartment · 2 bed · 64 m² for rent — Tân Bình')).toBe('Apartment · 2 bed · 64 m²')
  })
  it('keeps a title with no " for rent" and truncates past 70 code points', () => {
    expect(homeHeading('Studio flat')).toBe('Studio flat')
    expect(homeHeading('x'.repeat(80)).endsWith('…')).toBe(true)
  })
})

describe('plausibleHome', () => {
  it('passes when area is unknown', () => { expect(plausibleHome({ areaM2: null, attributes: null })).toBe(true) })
  it('fails under 12 m²', () => { expect(plausibleHome({ areaM2: 8, attributes: null })).toBe(false) })
  it('fails under 15 m² per bedroom', () => { expect(plausibleHome({ areaM2: 16.5, attributes: '{"bedrooms":3}' })).toBe(false) })
  it('passes a normal flat', () => { expect(plausibleHome({ areaM2: 45, attributes: '{"bedrooms":2}' })).toBe(true) })
})
