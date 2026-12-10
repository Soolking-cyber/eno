import { describe, expect, it, vi } from 'vitest'
import { SITE_ROBOTS } from '@/lib/site-robots'
import { mapStagedJob, type StagedJob } from '@/lib/job-listing'

/**
 * The listing page's `robots` (generateMetadata) — teacher visibility plan item 18, owner decision 10 (applied 2026-10-20):
 * a LINKED job, an imported posting whose Apply button opens the original (job-listing.ts isLinkedJobReference), is live
 * but `noindex, follow`, beside the imported vehicle hire it follows (rental-places.ts isVehicleHireReference). An
 * employer's own job, and every other live listing, is indexed: it carries SITE_ROBOTS (since 2026-12-06 named here, not left
 * undefined — an undefined `robots` drops the layout's large-image-preview default).
 */
const row = vi.hoisted(() => ({ current: null as Record<string, unknown> | null }))
vi.mock('./get-listing', () => ({
  getListing: async () => row.current,
  isListingViewable: async () => true,
  listingIsViewable: () => true,
}))
// The repeated-import read (src/lib/duplicate-import.ts): false unless a test says the row repeats an older one.
const dup = vi.hoisted(() => ({ current: false }))
vi.mock('@/lib/duplicate-import', () => ({ isDuplicateImport: async () => dup.current }))
const { generateMetadata } = await import('./page')

const NOINDEX = { index: false, follow: true }

// A TEAST posting as the lead pipeline stages it, mapped by the importer's own code — the row is what
// scripts/import-jobs.ts stores (mutableOf: listingType 'job', the mapped link, place, pay and attributes).
const NOW = Date.parse('2026-10-19T05:00:00Z')
const staged: StagedJob = {
  key: 'k1', url: 'https://teast.co/job/power-english-esl-7f3a?utm_source=x', source: 'teast',
  title: 'ESL Teacher', employer: 'Power English', city: 'Ho Chi Minh City', salary: '40,000,000 VND / month', employment: 'PART_TIME',
  datePosted: '2026-10-07T02:00:00.000Z', applyBy: '2026-10-21', category: 'teaching', coverPath: 'covers/k1.png',
}
const mapped = mapStagedJob(staged, NOW)
if (!mapped.ok) throw new Error(`fixture refused by mapStagedJob: ${mapped.reason}`)
const j = mapped.job
const linkedJob = {
  id: 'L1', title: j.title, titleVi: null, description: j.description, descriptionVi: j.descriptionVi, verified: true, status: 'active',
  price: j.price, priceUnit: j.priceUnit, currency: '₫', salaryM: j.salaryM, listingType: 'job', subcategorySlug: j.subcategorySlug,
  affiliateUrl: j.affiliateUrl, city: j.city, location: j.location, attributes: JSON.stringify(j.attributes), images: '["https://sb.eno.vn/x.webp"]',
  category: { name: 'Jobs', slug: j.categorySlug },
}
const robotsOf = async (over: Record<string, unknown> = {}, lang = 'en') => {
  row.current = { ...linkedJob, ...over }
  return (await generateMetadata({ params: Promise.resolve({ id: 'L1', lang }) } as never)).robots
}

describe('the listing page\'s robots', () => {
  it('⛔ a LINKED job — the importer\'s own row — is noindex, follow on both language variants, with no unavailable_after', async () => {
    expect(linkedJob.affiliateUrl).toBe('https://teast.co/job/power-english-esl-7f3a')
    expect(JSON.parse(linkedJob.attributes).applyBy).toBe('2026-10-21') // the date the retired `unavailable_after` carried
    expect(await robotsOf({}, 'en')).toEqual(NOINDEX)
    expect(await robotsOf({}, 'vi')).toEqual(NOINDEX)
    expect(await robotsOf({ subcategorySlug: 'job-other' })).toEqual(NOINDEX)
    // The STORED link decides, as the sitemap's rule does: a link the page will not trust is still a copied posting.
    expect(await robotsOf({ affiliateUrl: 'http://teast.co/job/power-english-esl-7f3a' })).toEqual(NOINDEX)
  })

  it('an employer\'s OWN job post is indexed; a JobPosting one leaves Search at the end of its apply-by day (src/lib/listing-end.ts)', async () => {
    // applyBy 2026-10-21 → 23:59:59 +07:00, the instant its JobPosting validThrough names.
    const ends = { ...SITE_ROBOTS, unavailable_after: '2026-10-21T16:59:59.000Z' }
    const school = { ownerId: 'u1', officialPartner: false, owner: { accountType: 'business' } }
    expect(await robotsOf({ affiliateUrl: null, seller: school })).toEqual(ends)
    expect(await robotsOf({ affiliateUrl: null, seller: school }, 'vi')).toEqual(ends)
    expect(await robotsOf({ affiliateUrl: null, seller: { ownerId: 'u2', officialPartner: true, owner: { accountType: 'individual' } } })).toEqual(ends)
    expect(await robotsOf({ affiliateUrl: null, seller: { ownerId: null, officialPartner: false, owner: null } })).toEqual(ends)
    // A person's job publishes no JobPosting, so nothing tells Google when its day moves: no end. No apply-by day: no end.
    expect(await robotsOf({ affiliateUrl: null, seller: { ownerId: 'u3', officialPartner: false, owner: { accountType: 'individual' } } })).toEqual(SITE_ROBOTS)
    expect(await robotsOf({ affiliateUrl: null, seller: school, subcategorySlug: 'hospitality', attributes: '{}' })).toEqual(SITE_ROBOTS)
  })

  it('⛔ an imported rental gets no end date: a re-post keeps it live past any day announced ahead (review, 2026-12-10)', async () => {
    const rental = { listingType: 'rent', category: { name: 'Rentals', slug: 'rentals' }, subcategorySlug: 'apartment', attributes: '{}', description: 'x'.repeat(400) }
    const seller = { ownerId: null, officialPartner: false, owner: null }
    const postedAt = new Date('2026-12-01T03:00:00Z')
    expect(await robotsOf({ ...rental, affiliateUrl: 'https://www.nhatot.com/x.htm', sellerId: 'nhatot-import-seller-0001', externalId: 'nhatot:123456', postedAt, seller })).toEqual(SITE_ROBOTS)
    expect(await robotsOf({ ...rental, affiliateUrl: null, sellerId: 'goplus-partner', externalId: 'goplus:r1', postedAt, seller })).toEqual(SITE_ROBOTS)
  })

  it('a link-out row that is not a JOB is not a linked job: a Wanted ad, an imported home and a shop item keep their indexing', async () => {
    expect(await robotsOf({ listingType: 'wanted' })).toEqual(SITE_ROBOTS)
    const home = { listingType: 'rent', category: { name: 'Rentals', slug: 'rentals' }, subcategorySlug: 'apartment-rental', attributes: '{}', priceUnit: 'VND/month' }
    expect(await robotsOf({ ...home, affiliateUrl: 'https://rever.vn/x' })).toEqual(SITE_ROBOTS)
    expect(await robotsOf({ listingType: 'sell', category: { name: 'Electronics', slug: 'electronics' }, subcategorySlug: null, attributes: '{}', priceUnit: 'VND', affiliateUrl: 'https://tiki.vn/x' })).toEqual(SITE_ROBOTS)
  })

  it('⛔ the vehicle-hire precedent is unchanged: an imported car is noindex, a car a person posts is not', async () => {
    const car = { listingType: 'rent', category: { name: 'Rentals', slug: 'rentals' }, subcategorySlug: 'car-rental', attributes: '{}', priceUnit: 'VND/day' }
    expect(await robotsOf({ ...car, affiliateUrl: 'https://www.mioto.vn/car/vinfast-vf5-2026/KJJRTU' })).toEqual(NOINDEX)
    expect(await robotsOf({ ...car, affiliateUrl: null })).toEqual(SITE_ROBOTS)
  })

  it('a sold linked job is noindex too — the sold page answers first, as for every listing', async () => {
    expect(await robotsOf({ status: 'sold' })).toEqual(NOINDEX)
  })

  it('⛔ a THIN import (under 200 characters) is noindex, follow; a long import, a short member post and a short fb: import are not', async () => {
    const room = { listingType: 'rent', category: { name: 'Rentals', slug: 'rentals' }, subcategorySlug: 'apartment-rental', attributes: '{}', priceUnit: 'VND/month', affiliateUrl: null }
    const goplus = 'Duplex 20 m² on Nguyen Van Linh, District 7. Message GoPlus to book a viewing.' // the one-template room, ~80 chars
    expect(await robotsOf({ ...room, externalId: 'goplus:123', description: goplus })).toEqual(NOINDEX)
    expect(await robotsOf({ ...room, externalId: 'goplus:123', description: goplus }, 'vi')).toEqual(NOINDEX)
    expect(await robotsOf({ ...room, externalId: 'goplus:123', description: 'x'.repeat(199) })).toEqual(NOINDEX)
    expect(await robotsOf({ ...room, externalId: 'goplus:123', description: 'x'.repeat(200) })).toEqual(SITE_ROBOTS)
    expect(await robotsOf({ ...room, externalId: null, description: 'Short post.' })).toEqual(SITE_ROBOTS)
    expect(await robotsOf({ ...room, externalId: 'fb:999', description: 'Short post.' })).toEqual(SITE_ROBOTS)
    // Characters, not UTF-16 units, as Postgres length() counts them: 199 emoji (398 units) are thin, 200 are not.
    expect(await robotsOf({ ...room, externalId: 'goplus:1', description: '🏠'.repeat(199) })).toEqual(NOINDEX)
    expect(await robotsOf({ ...room, externalId: 'goplus:1', description: '🏠'.repeat(200) })).toEqual(SITE_ROBOTS)
    // An empty externalId is an import, as the sitemap's SQL reads it (`IS NOT NULL`).
    expect(await robotsOf({ ...room, externalId: '', description: 'Short.' })).toEqual(NOINDEX)
  })
})

describe('a repeated import (src/lib/duplicate-import.ts)', () => {
  it('⛔ is noindex, follow; the same row when it is the oldest copy is indexed', async () => {
    const longImport = { externalId: 'partner:1', affiliateUrl: null, listingType: 'rent', subcategorySlug: 'apartment-rental', category: { name: 'Rentals', slug: 'rentals' }, description: 'x'.repeat(400) }
    dup.current = true
    expect(await robotsOf(longImport)).toEqual(NOINDEX)
    dup.current = false
    expect(await robotsOf(longImport)).toEqual(SITE_ROBOTS)
  })
})
