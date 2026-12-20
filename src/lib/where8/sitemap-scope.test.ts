import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// ⛔ THE REAL SITEMAP FILTER THROUGH where8From7 (gate 2026-12-20). /all-listings, /feed.xml and the app widget compile
// `submittedListingWhere()` (sitemap.ts): the edition scope, `affiliateUrl: null`, the teacher allow-list
// (`OR: [{ listingType: { not } }, { id: { in: [...] } }]`) and the thin-import exclusion (`OR: [..., { id: { in: <every
// long import> } }]`). Their own tests stub it; here the real function runs against the test database (its raw SQL and
// lookups as in the app) and Prisma 7 and Prisma 8 must return the same rows — and the rows the rules name. The marketplace
// edition only: it is the one built and deployed (since 2026-11-26).
const h = vi.hoisted(() => ({ db7: undefined as unknown }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true, EDITION: 'marketplace' }))
vi.mock('@/lib/visa-shop', () => ({ VISA_SHOP_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/trips/dm-thread', () => ({ TRIP_DESK_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/db', () => ({ db: h.db7 }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('react', async (orig) => ({ ...(await orig<typeof import('react')>()), cache: <F,>(f: F) => f }))

const P = (n: number) => `00000000-0000-4000-8000-00000000000${n}`
const LONG = 'a long and useful description '.repeat(10) // over MIN_IMPORT_DESCRIPTION_CHARS (200)

describe('submittedListingWhere → where8From7: the same rows as Prisma 7', () => {
  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    h.db7 = db7
    vi.stubEnv('HIDDEN_DESK_OWNER_EMAILS', undefined)
    vi.stubEnv('MARKETPLACE_ALLOWED_OWNER_EMAILS', undefined)
    await db7.profile.createMany({ data: [{ id: P(1), email: 'visa@desk.test' }, { id: P(2), email: 'someone@mail.test' }, { id: P(3) }, { id: P(4) }] })
    await db7.seller.createMany({ data: [{ id: 'visa', name: 'Visa desk', ownerId: P(1) }, { id: 'person', name: 'Person', ownerId: P(2) }, { id: 'importer', name: 'Importer' }] })
    await db7.category.createMany({
      data: [
        { id: 'rentals', name: 'Rentals', nameVi: 'R', slug: 'rentals', icon: 'i', color: 'c' },
        { id: 'teachers', name: 'Teachers', nameVi: 'T', slug: 'teachers', icon: 'i', color: 'c' },
      ],
    })
    const at = (d: number) => new Date(Date.UTC(2026, 11, d))
    const row = (id: string, over: Record<string, unknown>) => ({
      id, sellerId: 'importer', categoryId: 'rentals', title: `T ${id}`, description: LONG, price: 1, location: 'l', city: 'c',
      images: '[]', verified: true, status: 'active', createdAt: at(1), ...over,
    })
    await db7.listing.createMany({
      data: [
        row('member', { sellerId: 'person', externalId: null, description: 'short' }), // a member post: always submitted
        row('long', { externalId: 'partner:1' }), // a long import: submitted
        row('thin', { externalId: 'partner:2', description: 'too short' }), // a thin import: not
        // A pair of their own (a repeat matches on title + price OR on the description, so not LONG, which `long` has).
        row('dup-old', { externalId: 'partner:3', title: 'Same', price: 5, description: `${LONG} pair`, createdAt: at(2) }), // the older: submitted
        row('dup-new', { externalId: 'partner:4', title: 'Same', price: 5, description: `${LONG} pair`, createdAt: at(3) }), // its repeat: not
        row('fb', { externalId: 'fb:9', description: 'short' }), // a Facebook import: like a member post
        row('desk', { sellerId: 'visa', externalId: null }), // the visa desk: never on eno.vn
        row('link-out', { externalId: null, affiliateUrl: 'https://example.com/x' }), // a link-out: not
        row('sold', { externalId: null, status: 'sold' }), // not live: not
        row('teacher', { externalId: null, categoryId: 'teachers', listingType: 'teacher' }), // a teacher with no profile: not
        row('teacher-ok', { sellerId: 'person', externalId: null, categoryId: 'teachers', listingType: 'teacher' }), // listable: yes
        row('teacher-thin', { sellerId: 'person', externalId: null, categoryId: 'teachers', listingType: 'teacher' }), // thin bio: not
      ],
    })
    // The allow-list's positive branch (gate 2026-12-20): one profile the search verdict lets in, one it keeps out.
    const profile = { headline: 'h', nationality: 'GB', currentCity: 'Hà Nội', consentPublicAt: at(1), hideFromSearch: false }
    await db7.teacherProfile.createMany({
      data: [
        { ...profile, profileId: P(3), listingId: 'teacher-ok', fullName: 'Jane Doe', bio: 'I teach English to children and adults. '.repeat(40) },
        { ...profile, profileId: P(4), listingId: 'teacher-thin', fullName: 'John Roe', bio: 'Hello.' },
      ],
    })
  }, 60_000)
  afterAll(async () => {
    vi.unstubAllEnvs()
    await (await pg8()).close()
  })

  it('the real filter: same rows on both clients, and exactly the submitted ones', async () => {
    const { db7, db8 } = await pg8()
    const { submittedListingWhere } = await import('@/lib/sitemap')
    const { where8From7 } = await import('@/lib/where8/from7')
    for (const extra of [{}, { categoryId: 'rentals' }, { sellerId: 'importer' }]) {
      const where = await submittedListingWhere(extra)
      const want = (await db7.listing.findMany({ where, select: { id: true }, orderBy: { id: 'asc' } })).map((r) => r.id)
      const got = (await db8.orm.public.Listing.where(where8From7('Listing', where as never)).orderBy((l) => l.id.asc()).select('id').all()).map((r) => r.id)
      expect(got, JSON.stringify(extra)).toEqual(want)
    }
    const all = await submittedListingWhere()
    const ids = (await db8.orm.public.Listing.where(where8From7('Listing', all as never)).orderBy((l) => l.id.asc()).select('id').all()).map((r) => r.id)
    expect(ids).toEqual(['dup-old', 'fb', 'long', 'member', 'teacher-ok'])
  })
})
