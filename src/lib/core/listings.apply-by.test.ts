import { readFileSync } from 'node:fs'
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * ⛔ A HIRING POST'S "APPLY BY" DAY (owner, 2026-12-09 — src/lib/apply-by.ts): Search Console warned "Missing field
 * validThrough" on first-party jobs, so the post wizard's routes REQUIRE the day and every other path VALIDATES one it sends.
 * Against the real createListingCore / updateListingCore with a faked db (listings.job-text.test.ts' dependency wall):
 *   · the wizard's routes (`requireApplyBy` — POST /api/listings, PATCH /api/listings/[id]): a hiring post without a day is
 *     refused `apply_by_required`, and a day outside tomorrow…180 days ahead (Vietnam) `apply_by_invalid`, `detail` the
 *     window — on an edit too, so an older job with none gets one before the wizard can save it;
 *   · every other path (/api/v1, MCP, a sync, a Facebook import): no day is fine; a day that is sent is held to the window,
 *     except the day the row already stores, sent back unchanged;
 *   · only HIRING posts (Jobs, `job` intent): a `wanted` post, a listing elsewhere and a LINKED (imported) job are never judged,
 *     and the job importer writes its rows without these cores at all.
 */

type Row = Record<string, any>

const h = vi.hoisted(() => ({
  updates: [] as Row[],
  creates: [] as Row[],
  current: {} as Row,
}))

vi.mock('@/lib/review-seat-listings', () => ({ ownerIsReviewSeat: async () => false, reviewSeatListingIds: async () => [] }))
vi.mock('next/server', () => ({ after: () => {} }))
vi.mock('next/cache', () => ({ revalidatePath: () => {} }))
vi.mock('@/lib/db', () => ({
  db: {
    listing: {
      findUnique: async () => h.current,
      update: async ({ data }: Row) => { h.updates.push(data); return { id: 'listing-1' } },
      create: async ({ data }: Row) => { h.creates.push(data); return { id: 'new-1', ...data } },
      count: async () => 0,
    },
    seller: { findUnique: async () => ({ officialPartner: false, owner: { accountType: 'business' } }) },
    priceChange: { create: () => ({}) },
    $transaction: async (ops: unknown[]) => ops,
  },
}))
vi.mock('@/lib/edition-scope', async (orig) => ({ ...(await orig<Record<string, unknown>>()), deskSellerIds: async () => [] }))
vi.mock('@/lib/listing-index', () => ({ reindexListing: async () => {}, removeFromIndex: async () => {} }))
vi.mock('@/lib/trust', () => ({ recordEngagement: async () => {} }))
vi.mock('@/lib/stale', () => ({ canBump: () => false }))
vi.mock('@/lib/translate', () => ({ warmTranslations: async () => {} }))
vi.mock('@/lib/listing-image', () => ({ isListingImageUrl: () => true }))
vi.mock('@/lib/core/media', () => ({ isCanonicalVideoUrl: () => true, removeListingVideoByUrl: async () => {} }))
vi.mock('@/lib/brand', () => ({
  categoryHasBrand: () => false,
  resolveBrand: async () => null,
  bumpBrandCount: async () => {},
  enrichBrandLogoIfMissing: async () => {},
}))
vi.mock('@/lib/syndicate', () => ({ syndicateListing: async () => {}, syndicateListingIfPublic: async () => {} }))
vi.mock('@/lib/meta-capi', () => ({ sendMetaCapiEvent: async () => {}, metaUserDataFromHeaders: () => ({}) }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: async () => {} }))
vi.mock('@/lib/ranking', () => ({ browseRankScore: () => 0, recomputeRankScoreForListing: async () => {} }))
vi.mock('@/lib/compliance/account-state', () => ({ identityGateEnforced: () => false }))
vi.mock('@/lib/compliance/seller-publish-gate', () => ({ assertSellerMayPublish: async () => {}, sellerPublishDecision: async () => ({ ok: true }) }))
vi.mock('@/lib/released-charge-gate', () => ({ releasedChargeGate: async () => null }))
vi.mock('@/lib/duplicate-guard', () => ({ findDuplicateListing: async () => null }))
vi.mock('@/lib/ai-moderation', () => ({ moderateListingById: async () => {} }))
vi.mock('@/lib/image-provenance', () => ({ indexAndCheckProvenance: async () => {} }))
vi.mock('@/lib/price-drop', () => ({ priceChangeEffects: async () => ({ data: {}, audit: null, notify: null }) }))
vi.mock('@/lib/urgent', () => ({ activateUrgentGate: async () => ({ ok: true }), urgentQuotaFree: async () => true, URGENT: {} }))

const { createListingCore, updateListingCore } = await import('@/lib/core/listings')

/** Noon in Saigon on 9 Dec 2026: the window is 2026-12-10 … 2027-06-07. */
const NOW = Date.parse('2026-12-09T05:00:00Z')
const WINDOW = '2026-12-10..2027-06-07'
const TOMORROW = '2026-12-10'
const LAST = '2027-06-07'

const JOBS = { id: 'c-jobs', slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm' }
const SELLER = { id: 'seller-1', ownerId: 'owner-1', trustTier: 'standard', trustScore: 100, phone: null }
const CLEAN = 'Teach English to adults and teenagers at our centre in District 7. 20–25 teaching hours a week, Monday to '
  + 'Saturday. Bachelor’s degree and a 120-hour TEFL certificate required; we apply for your work permit.'
const FACETS = { jobtype: 'fulltime', experience: '1-3-years', workMode: 'on-site' }

type Over = { attributes?: Record<string, unknown>; listingType?: string; category?: Row; subcategorySlug?: string | null; requireApplyBy?: boolean; imported?: boolean }
/** A hiring post in Jobs › Teaching, as the wizard sends it (a job needs no photo). */
function createJob(over: Over = {}) {
  return createListingCore({
    seller: SELLER,
    guestCreate: false,
    category: (over.category ?? JOBS) as typeof JOBS,
    title: 'English teacher, District 7',
    price: over.category ? 9_000_000 : 0,
    body: {
      listingType: over.listingType ?? 'job', subcategorySlug: over.subcategorySlug === undefined ? 'teaching' : over.subcategorySlug,
      description: CLEAN, district: 'Quận 7', salaryM: 25, images: over.category ? ['a.webp', 'b.webp', 'c.webp'] : [],
      price: over.category ? 9_000_000 : undefined,
      attributes: over.attributes ?? FACETS,
    },
    headers: new Headers(),
    ...(over.imported ? { imported: { titleVi: null, descriptionVi: null } } : {}),
    ...(over.requireApplyBy !== undefined ? { requireApplyBy: over.requireApplyBy } : {}),
  })
}

/** A live Jobs › Teaching row as updateListingCore reads it. */
function jobRow(overrides: Row = {}): Row {
  return {
    title: 'English teacher, District 7', description: CLEAN, district: 'Quận 7', location: 'Quận 7', city: 'Hồ Chí Minh',
    brandSlug: null, model: null, subcategorySlug: 'teaching', verified: true, images: [], video: null,
    condition: null, year: null, listingType: 'job', titleVi: null, descriptionVi: null,
    price: 25_000_000, createdAt: new Date('2026-10-01'), sellerId: 'seller-1', previousPrice: null, priceDropAt: null,
    lowestNotifiedPrice: null, priceDropNotifiedAt: null, urgentUntil: null,
    negotiable: false, salaryM: 25, affiliateUrl: null, priceUnit: 'VND/month', attributes: JSON.stringify(FACETS),
    externalId: null, facetTokens: null,
    seller: { trustTier: 'standard', owner: { email: 'school@example.com' } },
    category: { slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm' },
    status: 'active',
    verificationMethod: null, verifiedAt: null, verificationNotes: null, identityHold: false,
    ...overrides,
  }
}
const WIZARD = { requireApplyBy: true }
const refused = (error: string) => ({ ok: false, code: 400, error, detail: WINDOW })

beforeAll(() => { vi.useFakeTimers({ toFake: ['Date'], now: NOW }) })
afterAll(() => { vi.useRealTimers() })
beforeEach(() => {
  h.updates = []
  h.creates = []
  h.current = jobRow()
})

describe('create — the post wizard’s route (requireApplyBy)', () => {
  it('a hiring post without a day is refused apply_by_required, with the window', async () => {
    await expect(createJob({ requireApplyBy: true })).rejects.toMatchObject({ code: 'apply_by_required', detail: WINDOW })
    await expect(createJob({ requireApplyBy: true, attributes: { ...FACETS, applyBy: '' } })).rejects.toMatchObject({ code: 'apply_by_required' })
    expect(h.creates).toEqual([])
  })

  it('a day from tomorrow to 180 days ahead is stored as sent', async () => {
    for (const day of [TOMORROW, LAST]) {
      await createJob({ requireApplyBy: true, attributes: { ...FACETS, applyBy: day } })
      expect(JSON.parse(h.creates.at(-1)!.attributes)).toMatchObject({ applyBy: day })
    }
  })

  it('today, a past day, the 181st day or a malformed one is refused apply_by_invalid', async () => {
    for (const day of ['2026-12-09', '2026-11-30', '2027-06-08', '2026-02-31', '10/12/2026', 20261210]) {
      await expect(createJob({ requireApplyBy: true, attributes: { ...FACETS, applyBy: day } }), String(day)).rejects.toMatchObject({ code: 'apply_by_invalid', detail: WINDOW })
    }
    expect(h.creates).toEqual([])
  })

  it('only a HIRING post: a “Looking for work” post and a listing outside Jobs are not asked', async () => {
    await createJob({ requireApplyBy: true, listingType: 'wanted', subcategorySlug: 'hospitality', attributes: {} })
    await createJob({ requireApplyBy: true, category: { id: 'c-pets', slug: 'pets', name: 'Pets', nameVi: 'Thú cưng' }, listingType: 'sell', subcategorySlug: null, attributes: {} })
    expect(h.creates).toHaveLength(2)
  })
})

describe('create — every other path (/api/v1, MCP, a Facebook import)', () => {
  it('no day is fine; a good one is stored', async () => {
    await createJob()
    expect(JSON.parse(h.creates[0].attributes)).not.toHaveProperty('applyBy')
    await createJob({ attributes: { ...FACETS, applyBy: TOMORROW } })
    expect(JSON.parse(h.creates[1].attributes)).toMatchObject({ applyBy: TOMORROW })
  })

  it('a day that is sent is still held to the window', async () => {
    for (const day of ['2026-12-09', '2027-06-08', 'next friday']) {
      await expect(createJob({ attributes: { ...FACETS, applyBy: day } }), day).rejects.toMatchObject({ code: 'apply_by_invalid', detail: WINDOW })
    }
  })

  it('a Facebook import (`imported`) is an optional path too: a job with no day publishes', async () => {
    await createJob({ imported: true })
    expect(h.creates).toHaveLength(1)
  })
})

describe('edit — the post wizard’s route (requireApplyBy)', () => {
  it('⛔ an older job with no day cannot be saved without one', async () => {
    expect(await updateListingCore('listing-1', { title: 'English teacher, District 7 — evenings', attributes: FACETS }, WIZARD)).toEqual(refused('apply_by_required'))
    expect(h.updates).toEqual([])
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: TOMORROW } }, WIZARD)).toEqual({ ok: true })
    expect(JSON.parse(h.updates[0].attributes)).toMatchObject({ applyBy: TOMORROW })
  })

  it('the same window, even for the day the row already stores', async () => {
    h.current = jobRow({ attributes: JSON.stringify({ ...FACETS, applyBy: '2026-12-01' }) })
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: '2026-12-01' } }, WIZARD)).toEqual(refused('apply_by_invalid'))
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: '2027-06-08' } }, WIZARD)).toEqual(refused('apply_by_invalid'))
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: LAST } }, WIZARD)).toEqual({ ok: true })
  })

  it('a save that sends no attributes leaves the stored day alone and is not judged (the native apps’ edit screens)', async () => {
    expect(await updateListingCore('listing-1', { title: 'English teacher, District 7 — evenings' }, WIZARD)).toEqual({ ok: true })
  })

  it('a move into the job intent is judged on the day the row will keep', async () => {
    h.current = jobRow({ listingType: 'wanted', subcategorySlug: 'hospitality', title: 'Barista looking for shifts', description: 'Two years in cafés, latte art, evenings and weekends.' })
    expect(await updateListingCore('listing-1', { listingType: 'job' }, WIZARD)).toEqual(refused('apply_by_required'))
    expect(await updateListingCore('listing-1', { listingType: 'job', attributes: { ...FACETS, applyBy: TOMORROW } }, WIZARD)).toEqual({ ok: true })
  })

  it('a LINKED job (an import) keeps the board’s date: never judged', async () => {
    h.current = jobRow({ affiliateUrl: 'https://example.com/jobs/1', attributes: JSON.stringify({ applyBy: '2026-11-01', source: 'Board' }) })
    expect(await updateListingCore('listing-1', { attributes: { applyBy: '2026-11-01', source: 'Board' } }, WIZARD)).toEqual({ ok: true })
    expect(await updateListingCore('listing-1', { attributes: { source: 'Board' } }, WIZARD)).toEqual({ ok: true })
  })
})

describe('edit — every other path (/api/v1, a sync)', () => {
  it('no day is fine, and attributes without one remove it (a replace, as ever)', async () => {
    h.current = jobRow({ attributes: JSON.stringify({ ...FACETS, applyBy: TOMORROW }) })
    expect(await updateListingCore('listing-1', { attributes: FACETS })).toEqual({ ok: true })
    expect(JSON.parse(h.updates[0].attributes)).not.toHaveProperty('applyBy')
  })

  it('a NEW day is held to the window; the stored day sent back unchanged is not judged again', async () => {
    h.current = jobRow({ attributes: JSON.stringify({ ...FACETS, applyBy: '2026-12-01' }) })
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: '2026-12-01' } })).toEqual({ ok: true })
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: '2026-12-02' } })).toEqual(refused('apply_by_invalid'))
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: '2026-13-01' } })).toEqual(refused('apply_by_invalid'))
    expect(await updateListingCore('listing-1', { attributes: { ...FACETS, applyBy: TOMORROW } })).toEqual({ ok: true })
  })

  it('a move into the job intent with no attributes is not judged off the wizard’s route', async () => {
    h.current = jobRow({ listingType: 'wanted', subcategorySlug: 'hospitality', title: 'Barista looking for shifts', description: 'Two years in cafés, latte art, evenings and weekends.' })
    expect(await updateListingCore('listing-1', { listingType: 'job' })).toEqual({ ok: true })
  })
})

describe('the job importer', () => {
  it('writes its rows without these cores, so no new rule can refuse an import', () => {
    const src = readFileSync('scripts/import-jobs.ts', 'utf8')
    expect(src).not.toMatch(/createListingCore|updateListingCore|core\/listings/)
  })
})
