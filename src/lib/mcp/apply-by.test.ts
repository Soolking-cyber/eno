import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * ⛔ A JOB'S "APPLY BY" DAY OVER MCP (2026-12-09 — src/lib/apply-by.ts). create_listing and update_listing take an optional
 * `apply_by` (or `applyBy`, arg-names.ts) and hand it to the REAL createListingCore / updateListingCore as attributes.applyBy;
 * the core judges it (a real day from tomorrow to 180 days ahead in Vietnam, else `apply_by_invalid`, `detail` the window).
 * Called the way the server calls a tool (route.ts: currentArgNames → the input schema → the handler), with the core's
 * dependency wall faked as core/listings.apply-by.test.ts fakes it.
 *
 * Where the core does NOT judge the day — anything but a first-party hiring post — it stores whatever is sent, unjudged (the
 * first describe shows it), so the tools drop the argument there instead of writing a stray "Apply by" row onto a phone or a
 * "Looking for work" post.
 */

type Row = Record<string, any>

const h = vi.hoisted(() => ({
  updates: [] as Row[],
  creates: [] as Row[],
  current: {} as Row,
  category: {} as Row,
}))

// ── The core's wall (core/listings.apply-by.test.ts) ──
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
    category: { findUnique: async () => h.category },
    // The tool's read (id, owner, trust, phone) and the core's (partner, account type) in one row.
    seller: { findUnique: async () => ({ id: 'seller-1', ownerId: 'owner-1', trustTier: 'standard', trustScore: 100, phone: null, officialPartner: false, owner: { accountType: 'business' } }) },
    priceChange: { create: () => ({}) },
    $transaction: async (ops: unknown[]) => ops,
  },
}))
vi.mock('@/lib/edition-scope', async (orig) => ({ ...(await orig<Record<string, unknown>>()), deskSellerIds: async () => [] }))
vi.mock('@/lib/listing-index', () => ({ reindexListing: async () => {}, removeFromIndex: async () => {} }))
vi.mock('@/lib/trust', () => ({ recordEngagement: async () => {} }))
vi.mock('@/lib/stale', () => ({ canBump: () => false }))
vi.mock('@/lib/translate', () => ({ warmTranslations: async () => {} }))
// listingObjectKey too: the photo-refusal read (listing-photo-refusal.ts) finds no stored object to look up for these URLs.
vi.mock('@/lib/listing-image', () => ({ isListingImageUrl: () => true, listingObjectKey: () => null }))
vi.mock('@/lib/core/media', () => ({ isCanonicalVideoUrl: () => true, removeListingVideoByUrl: async () => {} }))
vi.mock('@/lib/brand', () => ({
  categoryHasBrand: () => false,
  resolveBrand: async () => null,
  bumpBrandCount: async () => {},
  enrichBrandLogoIfMissing: async () => {},
}))
vi.mock('@/lib/syndicate', () => ({ syndicateListing: async () => {}, syndicateListingIfPublic: async () => {} }))
vi.mock('@/lib/meta-capi', () => ({ sendMetaCapiEvent: async () => {}, metaUserDataFromHeaders: () => ({}) }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: async () => {}, dispatchListingEventsBatch: async () => {}, generateWebhookSecret: () => 'x' }))
vi.mock('@/lib/ranking', () => ({ browseRankScore: () => 0, recomputeRankScoreForListing: async () => {} }))
vi.mock('@/lib/compliance/account-state', () => ({ identityGateEnforced: () => false }))
vi.mock('@/lib/compliance/seller-publish-gate', () => ({ assertSellerMayPublish: async () => {}, sellerPublishDecision: async () => ({ ok: true }) }))
vi.mock('@/lib/released-charge-gate', () => ({ releasedChargeGate: async () => null }))
vi.mock('@/lib/duplicate-guard', () => ({ findDuplicateListing: async () => null }))
vi.mock('@/lib/ai-moderation', () => ({ moderateListingById: async () => {} }))
vi.mock('@/lib/image-provenance', () => ({ indexAndCheckProvenance: async () => {} }))
vi.mock('@/lib/price-drop', () => ({ priceChangeEffects: async () => ({ data: {}, audit: null, notify: null }) }))
vi.mock('@/lib/urgent', () => ({ activateUrgentGate: async () => ({ ok: true }), urgentQuotaFree: async () => true, URGENT: {} }))
// ── …and the rest of the tool module's graph (job-text.test.ts) ──
vi.mock('@/lib/api/auth', () => ({ listingOwnedBy: async () => true }))
vi.mock('@/lib/ssrf', () => ({ assertSafeUrl: async () => {} }))
vi.mock('@/lib/core/bulk', () => ({ bulkImportCore: async () => ({}), rehostListingImage: async (u: string) => u, claimRehostedImages: async () => {}, discardRehostedImages: async () => {}, BULK_MAX_ROWS: 200 }))
vi.mock('@/lib/core/sync', () => ({ syncListingsCore: async () => ({}), SYNC_MAX_ROWS: 200 }))
vi.mock('@/lib/core/seller', () => ({ updateSellerCore: async () => ({ ok: true }) }))
vi.mock('@/lib/enforcement', () => ({ postingGate: async () => null }))
vi.mock('@/lib/listing-analytics', () => ({ getListingAnalytics: async () => ({}) }))

const { TOOLS, ToolError } = await import('./tools')
const { currentArgNames } = await import('./arg-names')
const { createListingCore, updateListingCore } = await import('@/lib/core/listings')

/** Noon in Saigon on 9 Dec 2026: the window is 2026-12-10 … 2027-06-07. */
const NOW = Date.parse('2026-12-09T05:00:00Z')
const WINDOW = '2026-12-10..2027-06-07'
const TOMORROW = '2026-12-10'
const LAST = '2027-06-07'
const BAD_DAYS = ['2026-12-09', '2026-11-30', '2027-06-08', '2026-02-31', '10/12/2026', 'next friday']

const JOBS = { id: 'c-jobs', slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm' }
const PETS = { id: 'c-pets', slug: 'pets', name: 'Pets', nameVi: 'Thú cưng' }
const AUTH = { keyId: 'k1', sellerId: 'seller-1', profileId: 'p1', scopes: new Set(['listings:write']) }
const CLEAN = 'Teach English to adults and teenagers at our centre in District 7. 20–25 teaching hours a week, Monday to '
  + 'Saturday. Bachelor’s degree and a 120-hour TEFL certificate required; we apply for your work permit.'
const FACETS = { jobtype: 'fulltime', experience: '1-3-years', workMode: 'on-site' }

/** A tool call as /api/mcp makes it (route.ts): the old names renamed, the input schema parsed, then the handler. */
async function call(name: string, raw: Record<string, unknown>) {
  const tool = TOOLS.find((t) => t.name === name)!
  const named = currentArgNames(raw)
  if ('conflict' in named) throw new Error(named.conflict)
  return tool.handler(AUTH as never, tool.input.parse(named.args) as Record<string, unknown>)
}
const JOB = { category_slug: 'jobs', listing_type: 'job', title: 'English teacher, District 7', description: CLEAN, district: 'Quận 7', salary_m: 25 }
const PET = { category_slug: 'pets', listing_type: 'sell', title: 'Golden retriever puppy, 3 months', description: 'Vaccinated and dewormed, raised at home with children.', district: 'Quận 7', price: 9_000_000, images: ['a.webp', 'b.webp', 'c.webp'] }
const createdAttrs = (i = 0) => (h.creates[i].attributes ? JSON.parse(h.creates[i].attributes) : {})
const updatedAttrs = (i = 0) => JSON.parse(h.updates[i].attributes)

/** A live Jobs › Teaching row as both the tool and updateListingCore read it (core/listings.apply-by.test.ts). */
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
const SEEKER = { listingType: 'wanted', subcategorySlug: 'hospitality', title: 'Barista looking for shifts', description: 'Two years in cafés, latte art, evenings and weekends.' }

beforeAll(() => { vi.useFakeTimers({ toFake: ['Date'], now: NOW }) })
afterAll(() => { vi.useRealTimers() })
beforeEach(() => {
  h.updates = []
  h.creates = []
  h.current = jobRow()
  h.category = JOBS
})

describe('what the core does with applyBy where it does not judge it — why the tools drop it there', () => {
  it('a listing outside Jobs, sent the attribute directly, has it stored as sent, unjudged', async () => {
    await createListingCore({
      seller: { id: 'seller-1', ownerId: 'owner-1', trustTier: 'standard', trustScore: 100, phone: null }, guestCreate: false, category: PETS,
      title: PET.title, price: PET.price, headers: new Headers(),
      body: { listingType: 'sell', description: PET.description, district: PET.district, images: PET.images, price: PET.price, attributes: { applyBy: 'next friday' } },
    })
    expect(createdAttrs()).toMatchObject({ applyBy: 'next friday' })
  })

  it('so does a "Looking for work" post’s edit', async () => {
    h.current = jobRow(SEEKER)
    expect(await updateListingCore('listing-1', { attributes: { applyBy: 'next friday' } })).toEqual({ ok: true })
    expect(updatedAttrs()).toMatchObject({ applyBy: 'next friday' })
  })
})

describe('create_listing — apply_by', () => {
  it('a hiring post’s day reaches attributes.applyBy, from tomorrow to the 180th day', async () => {
    for (const day of [TOMORROW, LAST]) await call('create_listing', { ...JOB, apply_by: day })
    expect(createdAttrs(0)).toMatchObject({ applyBy: TOMORROW })
    expect(createdAttrs(1)).toMatchObject({ applyBy: LAST })
  })

  it('applyBy, its name on /api/v1, arrives the same way', async () => {
    await call('create_listing', { categorySlug: 'jobs', listingType: 'job', title: JOB.title, description: CLEAN, district: 'Quận 7', salaryM: 25, applyBy: TOMORROW })
    expect(createdAttrs()).toMatchObject({ applyBy: TOMORROW })
  })

  it('optional: a job without one is created, with no day', async () => {
    await call('create_listing', JOB)
    expect(h.creates).toHaveLength(1)
    expect(createdAttrs()).not.toHaveProperty('applyBy')
  })

  it.each(BAD_DAYS)('⛔ %s is refused with the core’s apply_by_invalid, the window as `detail`, and nothing is created', async (day) => {
    const e = await call('create_listing', { ...JOB, apply_by: day }).catch((x: unknown) => x)
    expect(e).toBeInstanceOf(ToolError)
    expect(e).toMatchObject({ code: 'apply_by_invalid', detail: WINDOW })
    expect((e as Error).message).toBe('apply_by must be a real day written YYYY-MM-DD, from tomorrow to 180 days ahead in Vietnam time (2026-12-10 to 2027-06-07); leave it out if the job has no closing date.')
    expect(h.creates).toEqual([])
  })

  it('ignored for a listing outside Jobs and for a "Looking for work" post: created, with no day stored', async () => {
    h.category = PETS
    await call('create_listing', { ...PET, apply_by: 'next friday' })
    h.category = JOBS
    await call('create_listing', { category_slug: 'jobs', listing_type: 'wanted', title: SEEKER.title, description: SEEKER.description, district: 'Quận 7', price: 0, apply_by: 'next friday' })
    expect(h.creates).toHaveLength(2)
    expect(createdAttrs(0)).not.toHaveProperty('applyBy')
    expect(createdAttrs(1)).not.toHaveProperty('applyBy')
  })
})

describe('update_listing — apply_by', () => {
  it('a hiring post’s new day is stored beside the attributes the row already has', async () => {
    await call('update_listing', { id: 'listing-1', apply_by: TOMORROW })
    expect(updatedAttrs()).toMatchObject({ ...FACETS, applyBy: TOMORROW })
  })

  it('applyBy arrives the same way', async () => {
    await call('update_listing', { id: 'listing-1', applyBy: LAST })
    expect(updatedAttrs()).toMatchObject({ ...FACETS, applyBy: LAST })
  })

  it.each(BAD_DAYS)('⛔ %s is refused with the core’s apply_by_invalid and the window; nothing is written', async (day) => {
    const e = await call('update_listing', { id: 'listing-1', apply_by: day }).catch((x: unknown) => x)
    expect(e).toBeInstanceOf(ToolError)
    expect(e).toMatchObject({ code: 'apply_by_invalid', detail: WINDOW, message: expect.stringMatching(/^apply_by must be a real day .* \(2026-12-10 to 2027-06-07\)/) })
    expect(h.updates).toEqual([])
  })

  it('the day the row already stores, sent back unchanged, is not judged again (the core’s rule off the wizard’s route)', async () => {
    h.current = jobRow({ attributes: JSON.stringify({ ...FACETS, applyBy: '2026-12-01' }) })
    await call('update_listing', { id: 'listing-1', title: 'English teacher, District 7 — evenings', apply_by: '2026-12-01' })
    expect(updatedAttrs()).toMatchObject({ ...FACETS, applyBy: '2026-12-01' })
  })

  it('an empty apply_by clears the stored day and keeps the rest (the core reads "" as none; sanitizeAttributes drops it)', async () => {
    h.current = jobRow({ attributes: JSON.stringify({ ...FACETS, applyBy: TOMORROW }) })
    await call('update_listing', { id: 'listing-1', apply_by: '' })
    expect(updatedAttrs()).toMatchObject(FACETS)
    expect(updatedAttrs()).not.toHaveProperty('applyBy')
  })

  it('an edit without apply_by sends no attributes: the stored day stays, unjudged', async () => {
    h.current = jobRow({ attributes: JSON.stringify({ ...FACETS, applyBy: '2026-12-01' }) })
    await call('update_listing', { id: 'listing-1', title: 'English teacher, District 7 — evenings' })
    expect(h.updates).toHaveLength(1)
    expect(h.updates[0].attributes).toBeUndefined()
  })

  it('ignored for a "Looking for work" post and for a linked (imported) job, whose date stays the board’s', async () => {
    h.current = jobRow(SEEKER)
    await call('update_listing', { id: 'listing-1', title: 'Barista looking for evening shifts', apply_by: 'next friday' })
    h.current = jobRow({ affiliateUrl: 'https://example.com/jobs/1', attributes: JSON.stringify({ applyBy: '2026-11-01', source: 'Board' }) })
    await call('update_listing', { id: 'listing-1', title: 'English teacher, District 7 — evenings', apply_by: TOMORROW })
    expect(h.updates).toHaveLength(2)
    for (const u of h.updates) expect(u.attributes).toBeUndefined()
  })
})
