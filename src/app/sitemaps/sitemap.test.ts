import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * ⛔ A BULK IMPORT MUST NOT PUSH ANYTHING OUT OF THE SITEMAP.
 *
 * /sitemap.xml used to be one urlset built from two `take: 45000` windows ordered by `updatedAt desc`.
 * A 44,000-row property import (or any affiliate sync) fills such a window with its own fresh rows,
 * and every category × district combo, storefront and listing URL that only OLDER rows supported
 * disappeared from it — silently. It is now an index of capped children (src/lib/sitemap.ts), with
 * the derivations taken from whole-table aggregates.
 *
 * ⚠️ THE FAKE DATABASE APPLIES `where`, `orderBy`, `skip` and `take` — a mock that returned every
 * fixture row would make the edition and affiliate assertions pass with the predicates deleted.
 */

type Row = {
  id: string
  sellerId: string
  categoryId: string
  district: string | null
  /** The rentals building pages' scope (rental-buildings.ts); absent = none. */
  buildingKey?: string | null
  attributes?: string | null
  affiliateUrl: string | null
  /** An import's id at its source (`fb:` = a member's own Facebook import); absent = a member post. */
  externalId?: string | null
  /** Only the thin-import rule reads it (`notThinImport`, src/lib/sitemap.ts). */
  description?: string
  /** The staff-only purchase link of an eno-run partner's row (partner-purchase-link.ts); absent = none. */
  purchaseLink?: { url?: string; updatedAt?: Date } | null
  verified: boolean
  status: string
  updatedAt: Date
  /** What every page's lastmod reads since I3c. Defaults to `updatedAt` (see `row`). */
  postedAt: Date
  subcategorySlug?: string | null
  /** `Listing.city` / `location` — the rentals city pages' province predicate reads them (rental-cities.ts). */
  city?: string | null
  location?: string | null
  listingType?: string | null
  condition?: string | null
  model?: string | null
  brandSlug?: string | null
  currency?: string | null
  priceUnit?: string | null
  /** A teacher listing's own video column and its profile row — what the search verdict reads (2026-10-20). */
  video?: string | null
  teacherProfile?: { fullName: string; bio: string; videoUrl: string | null; videoOnRequest: boolean; hideFromSearch: boolean } | null
}

type HelpRow = { id: string; editedAt: Date | null; createdAt: Date; updatedAt: Date }
/** The fields of a rent-index district row that `pages.xml` reads (D3): its slug, count and cells. */
type Stat = { n: number; median: number | null }
type RentRow = { slug: string; total: number; cells: Record<'apartment' | 'house' | 'room', Stat>; bands: Record<'studio' | 'br1' | 'br2' | 'br3plus', Stat> }
type RentLookup = { known: true; index: { computedAt: string; districts: RentRow[] } } | { known: false }
const h = vi.hoisted(() => ({
  /** The green-coffee price list as its loader answers: lots (submitted), no lots (left out) or null (a failed read). */
  coffee: null as null | { lots: unknown[]; pricedAt: string; lastChangeAt: string | null; readAt: string },
  rows: [] as Row[],
  hubLive: { car: 1, motorbike: 1 } as Record<string, number>,
  lookups: 0,
  help: [] as HelpRow[],
  rent: { known: false } as RentLookup,
  rentReads: 0,
  failAggregate: false,
  failCount: false,
  failFindMany: false,
  services: false,
  // Schools with what their page lists (public reviews, live jobs) and the newest date among those (queries.ts
  // schoolsForSitemap, which index-rule.test.tsx runs for real against the page).
  schools: [] as { slug: string; status: string; reviews: number; jobs: number; lastmod: Date | null }[],
  failSchools: false,
  // Closed Teachers' Choice years (queries.ts awardYearsForSitemap).
  awardYears: [] as { year: number; lastmod: Date }[],
  // The Teacher Cost & Pay Index's editions, newest first, and its errata, when a test swaps in its own (null = the real files).
  costEditions: null as { edition: string; frozenAt: string }[] | null,
  costErrata: null as { edition: string; at: string; text: string }[] | null,
  modelPages: [] as { slug: string; lastmod: Date | null }[],
  failModelPages: false,
  /** The marketplace's lists with language folders, for the tests that ask for them (null = no folder live, as every other test). */
  folderLists: null as null | import('@/lib/lang-pinned').ViPilot,
  listingLangs: {} as Record<string, string[]>,
}))
const CATEGORY_SLUGS: Record<string, string> = vi.hoisted(() => ({
  'cat-rentals': 'rentals', 'cat-fashion': 'fashion-beauty', 'cat-books': 'books-stationery', 'cat-hobbies': 'hobbies-sports', 'cat-pets': 'pets', 'cat-services': 'services', 'cat-empty': 'jobs',
  'cat-furniture': 'furniture-appliances', 'cat-food': 'food-drink', 'cat-electronics': 'electronics', 'cat-vehicles': 'vehicles',
  'cat-teachers': 'teachers',
}))
/**
 * Seller id → handle. `sub_shop` is served on its own subdomain, `subshop.eno.vn` (a subdomain is the
 * handle without underscores, owner 2026-09-28 — like production's `sdc_store` → `sdcstore.eno.vn`);
 * `old_shop` would be `oldshop.eno.vn`, but a PERSON holds `oldshop`, and the exact handle decides a
 * label, so its canonical stays the path; `apple` is a BRAND slug, which never gets a subdomain, so it
 * keeps the path too (src/lib/storefront.ts).
 */
const SELLER_HANDLES: Record<string, string> = vi.hoisted(() => ({
  'old-shop': 'old_shop', 'sub-shop': 'sub_shop', 'brand-shop': 'apple',
}))
const PERSON_HANDLES = vi.hoisted(() => new Set(['oldshop']))
const BRAND_SLUGS = vi.hoisted(() => new Set(['apple']))

type Where = Record<string, unknown>
function matches(row: Record<string, unknown>, where: Where | undefined): boolean {
  if (!where) return true
  return Object.entries(where).every(([key, cond]) => {
    if (key === 'AND') return (cond as Where[]).every((w) => matches(row, w))
    if (key === 'OR') return (cond as Where[]).some((w) => matches(row, w))
    if (key === 'NOT') return !matches(row, cond as Where)
    // The landing pages narrow by `category: { slug }` (seo-landing-where.ts).
    if (key === 'category') return CATEGORY_SLUGS[row.categoryId as string] === (cond as { slug: string }).slug
    // The new-Apple rows' staff link (new-apple.ts newAppleOfferWhere: `purchaseLink: { updatedAt: { gte } }`).
    if (key === 'purchaseLink') return !!row.purchaseLink && matches(row.purchaseLink as Record<string, unknown>, cond as Where)
    // The price pages read SHOP rows only (`seller: { ownerId: null }`, lowest-prices.ts). Owned here: the
    // person's own storefront and the desk.
    // …or a storefront eno runs: `seller: { OR: [{ ownerId: null }, …pinned pairs] }` (eno-run-partners.ts) — each arm alone.
    if (key === 'seller' && cond && typeof cond === 'object' && 'OR' in (cond as object)) {
      // Only the ownerless arm can match a fixture: no fixture storefront is an eno-run pair (owner + officialPartner),
      // so a pinned arm ({ id, ownerId, officialPartner }) matches none — never by seller id alone (commit gate).
      return (cond as { OR: Where[] }).OR.some((arm) => 'ownerId' in arm && (arm as { ownerId: unknown }).ownerId === null
        && matches(row, { seller: arm } as Where))
    }
    if (key === 'seller' && cond && typeof cond === 'object' && 'ownerId' in (cond as object) && (cond as { ownerId: unknown }).ownerId === null) {
      return !['own-seller', 'desk-seller'].includes(row.sellerId as string)
    }
    const value = row[key] ?? null
    if (cond !== null && typeof cond === 'object' && !(cond instanceof Date)) {
      const c = cond as { in?: unknown[]; notIn?: unknown[]; not?: unknown; contains?: string; startsWith?: string; gte?: Date }
      if ('in' in c) return c.in!.includes(value)
      // The new-Apple freshness window (new-apple.ts NEW_APPLE_FRESH_MS): `updatedAt: { gte }`.
      if ('gte' in c) return value instanceof Date && c.gte instanceof Date && value.getTime() >= c.gte.getTime()
      if ('startsWith' in c) return typeof value === 'string' && value.startsWith(c.startsWith!)
      if ('notIn' in c) return !c.notIn!.includes(value)
      if ('not' in c) return value !== c.not
      if ('contains' in c) return typeof value === 'string' && value.toLowerCase().includes(c.contains!.toLowerCase())
      throw new Error(`fake db: unsupported condition on ${key}: ${JSON.stringify(cond)}`)
    }
    return value === cond
  })
}

// The /schools read in the pages child (src/lib/schools/queries.ts schoolsForSitemap): the active schools whose page
// passes THE index rule — the real page-seo.ts schoolPageIndexable, the function the page's robots call — dated by
// the newest thing the page lists. Its reads are run against the real page in src/app/[lang]/schools/[slug]/
// index-rule.test.tsx, and its review SQL against a real Postgres in queries.probe.test.ts.
vi.mock('@/lib/schools/queries', async () => {
  const { schoolPageIndexable } = await vi.importActual<typeof import('@/lib/schools/page-seo')>('@/lib/schools/page-seo')
  return {
    schoolsForSitemap: async () => {
      if (h.failSchools) throw new Error('fake db: schools unavailable')
      return h.schools
        .filter((x) => x.status === 'active' && schoolPageIndexable(x))
        .sort((a, b) => (a.slug < b.slug ? -1 : 1))
        .map((x) => ({ slug: x.slug, lastmod: x.lastmod }))
    },
    awardYearsForSitemap: async () => h.awardYears,
  }
})

vi.mock('@/lib/db', () => ({
  db: {
    listing: {
      count: async ({ where }: { where?: Where } = {}) => {
        if (h.failCount) throw new Error('fake db: count unavailable')
        return h.rows.filter((r) => matches(r, where)).length
      },
      findMany: async ({ where, orderBy, skip = 0, take }: { where?: Where; orderBy?: { id?: 'asc' | 'desc'; updatedAt?: 'asc' | 'desc' }; skip?: number; take?: number } = {}) => {
        if (h.failFindMany) throw new Error('fake db: findMany unavailable')
        let out = h.rows.filter((r) => matches(r, where))
        if (orderBy?.id) out = [...out].sort((a, b) => (a.id < b.id ? -1 : 1) * (orderBy.id === 'desc' ? -1 : 1))
        // Honoured so the OLD `updatedAt desc, take 45000` shape can be run against this suite.
        if (orderBy?.updatedAt) out = [...out].sort((a, b) => (a.updatedAt.getTime() - b.updatedAt.getTime()) * (orderBy.updatedAt === 'desc' ? -1 : 1))
        // `category.slug` rides along for the same reason: the old query selected it.
        return out.slice(skip, take === undefined ? undefined : skip + take).map((r) => ({ ...r, category: { slug: CATEGORY_SLUGS[r.categoryId] } }))
      },
      // `_max` fills only the fields asked for, as Prisma does — so a route still reading
      // `_max.updatedAt` after asking for `postedAt` gets undefined, not a plausible date.
      groupBy: async ({ by, where, _max = {} }: { by: (keyof Row)[]; where?: Where; _max?: Partial<Record<keyof Row, true>> }) => {
        // `_count._all` is always filled: a query that did not ask for it never reads it.
        const groups = new Map<string, Record<string, unknown> & { _max: Record<string, Date | null>; _count: { _all: number } }>()
        for (const r of h.rows.filter((x) => matches(x, where))) {
          const key = JSON.stringify(by.map((k) => r[k]))
          const g = groups.get(key) ?? { ...Object.fromEntries(by.map((k) => [k, r[k]])), _max: maxOf([], _max), _count: { _all: 0 } }
          g._max = maxOf([r], _max, g._max)
          g._count._all++
          groups.set(key, g)
        }
        return [...groups.values()]
      },
      aggregate: async ({ where, _max = {} }: { where?: Where; _max?: Partial<Record<keyof Row, true>> }) => {
        if (h.failAggregate) throw new Error('fake db: aggregate unavailable')
        const rows = h.rows.filter((r) => matches(r, where))
        return { _max: maxOf(rows, _max), _count: { _all: rows.length } }
      },
    },
    category: {
      findMany: async () => Object.entries(CATEGORY_SLUGS).map(([id, slug]) => ({ id, slug })),
    },

    seller: {
      findMany: async ({ where }: { where?: Where } = {}) =>
        ['import-seller', 'old-shop', 'sub-shop', 'brand-shop', 'desk-seller', 'own-seller', 'mixed-seller', ...Array.from({ length: 12 }, (_, i) => `teacher-seller-${i}`)]
          .map((id) => ({ id, handle: SELLER_HANDLES[id] ? { handle: SELLER_HANDLES[id] } : null }))
          .filter((s) => matches(s, where)),
    },
    // What `storefrontByLabel` / `storefrontByHandle` (one label) and `storefrontCanonicals` (a set,
    // pages.xml) read to decide whether the subdomain serves a handle. `h.lookups` counts the batch's
    // reads. The label reads are `Prisma.sql` objects: every handle whose own spelling or
    // underscore-free form is among the values.
    $queryRaw: async (q: { values: unknown[]; strings?: readonly string[] }) => {
      // The thin-import rule's read (`notThinImport`, src/lib/sitemap.ts): the live imports long enough to submit.
      if (q.strings?.join('').includes('length(l.description)')) {
        return h.rows
          .filter((r) => r.verified && r.status === 'active' && r.affiliateUrl === null && r.externalId && !r.externalId.startsWith('fb:'))
          .filter((r) => (r.description ?? '').length >= (q.values[0] as number))
          .map((r) => ({ id: r.id }))
      }
      h.lookups++
      const want = new Set(q.values as string[])
      const rows = [
        ...Object.entries(SELLER_HANDLES).map(([id, handle]) => ({ handle, sellerId: id as string | null })),
        ...[...PERSON_HANDLES].map((handle) => ({ handle, sellerId: null })),
      ]
      return rows.filter((r) => want.has(r.handle) || want.has(r.handle.replace(/_/g, '')))
    },
    handle: {
      findUnique: async ({ where }: { where: { handle: string } }) => {
        if (PERSON_HANDLES.has(where.handle)) return { handle: where.handle, seller: null }
        const id = Object.keys(SELLER_HANDLES).find((k) => SELLER_HANDLES[k] === where.handle)
        return id ? { handle: where.handle, seller: { id, name: id, bannerUrl: null, bannerMobileUrl: null } } : null
      },
    },
    brand: {
      findUnique: async ({ where }: { where: { slug: string } }) => (BRAND_SLUGS.has(where.slug) ? { slug: where.slug } : null),
      findMany: async ({ where }: { where: { slug: { in: string[] } } }) => {
        h.lookups++
        return [...BRAND_SLUGS].filter((slug) => where.slug.in.includes(slug)).map((slug) => ({ slug }))
      },
    },
    forumPost: { findMany: async () => h.help },
  },
}))

/** The vehicle-hire hubs' live counts (their predicate joins Category, which the fake db does not model). */
vi.mock('@/lib/vehicle-hubs', () => ({
  vehicleHubLiveCount: async (kind: string) => h.hubLive[kind] ?? 0,
  VEHICLE_HUB_KIND_BY_SLUG: {
    'car-rental-ho-chi-minh-city': 'car', 'thue-xe-tu-lai-tphcm': 'car',
    'motorbike-rental-ho-chi-minh-city': 'motorbike', 'thue-xe-may-tphcm': 'motorbike',
  },
}))

/** The model price pages pages.xml submits (src/lib/model-pages.ts has its own suite): a list per test, or a failed read. */
vi.mock('@/lib/model-pages', () => ({
  submittableModelPages: async () => {
    if (h.failModelPages) throw new Error('model pages read failed')
    return h.modelPages
  },
  // What the hubs list (/gia, /price — the same memoised index in the real module): the submittable pages, by name.
  linkedModelPages: async () => {
    if (h.failModelPages) throw new Error('model pages read failed')
    return h.modelPages.map((p) => ({ slug: p.slug, name: p.slug }))
  },
  modelPagePath: (slug: string, lang: string) => (lang === 'vi' ? `/gia/${slug}` : `/price/${slug}`),
  modelHubPath: (lang: string) => (lang === 'vi' ? '/gia' : '/price'),
}))

/** The newest value of each asked-for date field over `rows`, folded into `acc`. */
function maxOf(rows: Row[], fields: Partial<Record<keyof Row, true>>, acc: Record<string, Date | null> = {}) {
  const out: Record<string, Date | null> = {}
  for (const f of Object.keys(fields) as (keyof Row)[]) {
    out[f] = acc[f] ?? null
    for (const r of rows) {
      const d = r[f] as Date
      if (!out[f] || d > out[f]!) out[f] = d
    }
  }
  return out
}

/** The Teacher Cost & Pay Index's frozen editions and errata: the real files, or a test's own (getters, read per build). */
vi.mock('@/lib/teacher-cost-index-editions', async (orig) => {
  const real = await orig<typeof import('@/lib/teacher-cost-index-editions')>()
  return { ...real, get EDITIONS() { return h.costEditions ?? real.EDITIONS }, get ERRATA() { return h.costErrata ?? real.ERRATA } }
})

/** The rent index's snapshot, as the page reads it. `rentReads` pins that eno.forum never asks. */
vi.mock('@/app/[lang]/hcmc-rent-index/load-rent-index', () => ({
  loadRentIndex: async () => { h.rentReads++; return h.rent },
}))

/** The green-coffee price list's loader, as `h.coffee` says (one lot by default: see beforeEach). */
vi.mock('@/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices', () => ({
  loadCoffeePrices: async () => h.coffee,
}))
const COFFEE_LIST = { lots: [{ id: 'lot' }], pricedAt: '2026-11-21T02:06:46.806Z', lastChangeAt: null, readAt: '2026-11-30T03:00:00.000Z' }

/**
 * A district page's scope, as `districtScopeForSlug` resolves it: the stored spellings of the place. The
 * real one builds number-bounded LIKE clauses (district-match.ts) the fake database does not model; the
 * sitemap only passes it through to the count, so an exact-name scope keeps the test honest.
 */
const SPELLINGS: Record<string, string[]> = vi.hoisted(() => ({
  d2: ['Quận 2'], d3: ['Quận 3'], d7: ['Quận 7'], d9: ['Quận 9'], d10: ['Quận 10'],
  'thu-duc': ['Thủ Đức', 'Quận 2', 'Quận 9'], 'can-gio': ['Cần Giờ'], 'cu-chi': ['Củ Chi'],
}))
vi.mock('@/lib/district-slug', () => ({
  districtScopeForSlug: async (slug: string) => ({ district: { in: SPELLINGS[slug] ?? [] } }),
}))

/** The edition, switchable per test: a getter, so the route reads it on every request. */
vi.mock('@/lib/edition', async (orig) => ({
  ...(await orig<typeof import('@/lib/edition')>()),
  get IS_SERVICES() { return h.services },
}))

/**
 * The licensed-marketplace scope, emulated: the desk seller's rows are invisible to every read — and teacher profiles too,
 * unless the read opts in (`{ teachers: true }`), as the real scope's default exclusion does (edition-scope.ts).
 */
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: object, opts?: { teachers?: boolean }) =>
    ({ AND: [w, { sellerId: { notIn: ['desk-seller'] } }, ...(opts?.teachers ? [] : [{ categoryId: { not: 'cat-teachers' } }])] }),
}))

// These are the two-language rules: no language folder is live here (lang-folders.test.ts and folder-entries.test.ts hold the folders'),
// except where a test sets `h.folderLists` (the phone guides' folder copies, at the end).
vi.mock('@/lib/lang-pinned', async (load) => {
  const m = await load<typeof import('@/lib/lang-pinned')>()
  const off = { ...m.VI_PILOT_MARKETPLACE, folders: [] }
  return { ...m, LIVE_FOLDERS: [], get VI_PILOT_MARKETPLACE() { return h.folderLists ?? off } }
})

import { GET as indexGET } from '@/app/sitemap.xml/route'
import { sitemapIndexChildren } from '@/app/sitemap.xml/build'
import { GET as pagesGET } from '@/app/sitemaps/pages.xml/route'
import { GET as childGET } from '@/app/sitemaps/[file]/route'
import { GET as viGET } from '@/app/sitemaps/vi.xml/route'
import { viSitemapEntries } from '@/app/sitemaps/vi.xml/build'
import { buildPagesSitemap, RENT_FROZEN_PATHS, RentIndexUnavailable } from '@/app/sitemaps/pages.xml/build'
import { collectSitemaps } from '@/app/api/cron/indexnow/collect'
vi.mock('@/lib/listing-langs-server', () => ({
  listingFolderLangs: async (rows: { id: string }[], langs: string[]) => new Map(rows.map((r) => [r.id, (h.listingLangs[r.id] ?? []).filter((l) => langs.includes(l))])),
}))
import { LISTINGS_PER_SITEMAP, langUrlEntries, listingSitemapCount, parseListingSitemapFile, sitemapViLists } from '@/lib/sitemap'
import { FIXED_LANG, VI_PILOT_MARKETPLACE, hasViTwin, pinnedVariant } from '@/lib/lang-pinned'
import { GOPLUS_SELLER_ID } from '@/lib/goplus-seller'
import { MIN_INDEXABLE_LISTINGS } from '@/lib/index-floor'
import { canonicalDistrictSlug, isCuratedDistrict } from '@/lib/district-canonical'
import { storefrontCanonical } from '@/lib/storefront'
import { EXPAT_GUIDE_PATHS, MARKETPLACE_GUIDE_PATHS, guideDates } from '@/lib/expat-guides'
import { PHONE_GUIDE_PATHS } from '@/lib/phone-guides'
import * as teachRegistry from '@/lib/teach-guides/registry'
import { IPHONE_18_MODELS, IPHONE_DUO_MODEL } from '@/app/[lang]/iphone-18-vietnam/lowest-prices'
import { NEW_APPLE_SELLER_IDS } from '@/lib/new-apple'
import { isTeacherSurfacePath } from '@/lib/teachers/surface'
import { RENT_TOOL_SLUGS } from '@/lib/rent-tools/registry'
import { liveTools } from '@/lib/tools/content'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const HOST = 'https://eno.vn'
const locs = (xml: string) => [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1])
const child = async (file: string) => childGET(new Request(`${HOST}/sitemaps/${file}`), { params: Promise.resolve({ file }) })

/** A second-hand iPhone as the price pages select it (usedPriceWhere, lowest-prices.ts). */
const USED_IPHONE: Partial<Row> = {
  categoryId: 'cat-electronics', subcategorySlug: 'phones-tablets', brandSlug: 'apple', currency: '₫', listingType: 'sell', condition: 'used',
  sellerId: 'import-seller',
}

function row(over: Partial<Row> & Pick<Row, 'id'>): Row {
  const updatedAt = over.updatedAt ?? new Date('2026-01-01T00:00:00Z')
  return {
    sellerId: 'own-seller', categoryId: 'cat-fashion', district: null, affiliateUrl: null,
    verified: true, status: 'active', updatedAt, postedAt: updatedAt, ...over,
  }
}

/** A known snapshot, as `loadRentIndex()` answers once it has one. */
const SNAP_AT = '2026-09-29T01:00:00.000Z'
const snap = (districts: RentRow[] = []): RentLookup => ({ known: true, index: { computedAt: SNAP_AT, districts } })

const OLD = new Date('2025-06-01T00:00:00Z')
const FRESH = new Date('2026-09-24T00:00:00Z')

beforeEach(() => {
  vi.stubEnv('NEXT_PUBLIC_APP_URL', HOST)
  h.coffee = COFFEE_LIST
  h.rows = []
  h.hubLive = { car: 1, motorbike: 1 }
  h.lookups = 0
  h.help = []
  // Known and empty: the route throws without a snapshot (D3), and most tests are about something else.
  h.rent = snap()
  h.rentReads = 0
  h.failAggregate = false
  h.failCount = false
  h.failFindMany = false
  h.services = false
  h.schools = []
  h.failSchools = false
  h.awardYears = []
  h.costEditions = null
  h.costErrata = null
  h.modelPages = []
  h.failModelPages = false
  h.folderLists = null
  h.listingLangs = {}
})
afterEach(() => { vi.unstubAllEnvs() })

describe('/sitemap.xml: one flat urlset while small, the index once large (2026-11-18)', () => {
  it('is a <urlset> of every pages.xml URL, then every listing-child URL, in their order', async () => {
    h.rows = [row({ id: 'own-a', categoryId: 'cat-fashion' }), row({ id: 'own-b', categoryId: 'cat-electronics' })]
    const res = await indexGET()
    const xml = await res.text()
    expect(res.headers.get('content-type')).toContain('application/xml')
    expect(xml).toMatch(/^<\?xml[^>]*\?>\s*<urlset /)
    expect(xml).not.toContain('<sitemapindex')
    const listings = locs(await (await child('listings-0.xml')).text())
    expect(listings).toEqual([`${HOST}/listings/own-a`, `${HOST}/listings/own-b`])
    expect(locs(xml)).toEqual([...locs(await (await pagesGET()).text()), ...listings])
    // ⛔ the reason for the change: no loc a crawler would fetch as a page and find no <title> in
    expect(locs(xml).some((u) => u.endsWith('.xml'))).toBe(false)
  })

  it('holds the pages alone when nothing is submitted', async () => {
    h.rows = [row({ id: 'imp-1', affiliateUrl: 'https://nhatot.com/x' })]
    const xml = await (await indexGET()).text()
    expect(xml).toMatch(/<urlset /)
    expect(locs(xml)).toEqual(locs(await (await pagesGET()).text()))
  })

  it('is a <sitemapindex> naming the pages child and one per LISTINGS_PER_SITEMAP, once past what one flat file can hold', async () => {
    h.rows = Array.from({ length: 3 * LISTINGS_PER_SITEMAP + 1 }, (_, i) => row({ id: `own-${String(i).padStart(6, '0')}` }))
    const xml = await (await indexGET()).text()
    expect(xml).toMatch(/^<\?xml[^>]*\?>\s*<sitemapindex /)
    expect(locs(xml)).toEqual([
      `${HOST}/sitemaps/pages.xml`,
      `${HOST}/sitemaps/listings-0.xml`,
      `${HOST}/sitemaps/listings-1.xml`,
      `${HOST}/sitemaps/listings-2.xml`,
      `${HOST}/sitemaps/listings-3.xml`,
    ])
  }, 60_000)

  it('throws with the pages child when the rent snapshot is unknown: the last good copy stays, no partial file', async () => {
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {})
    h.rent = { known: false }
    await expect(indexGET()).rejects.toThrow(RentIndexUnavailable)
    quiet.mockRestore()
  })
})

describe('the listing children', () => {
  /**
   * ⛔ THE REGRESSION: the old file emitted at most 45,000 listing URLs, so the 45,001st listing was
   * in no sitemap at all. Every submitted listing must now be in exactly one child.
   */
  it('cover EVERY submitted listing exactly once, each child ≤ LISTINGS_PER_SITEMAP listings', async () => {
    const n = LISTINGS_PER_SITEMAP + 7
    h.rows = Array.from({ length: n }, (_, i) => row({ id: `own-${String(i).padStart(6, '0')}`, updatedAt: new Date(Date.UTC(2026, 0, 1) + i * 1000) }))
    const seen: string[] = []
    for (const loc of (await sitemapIndexChildren()).locs.filter((l) => l.includes('/listings-'))) {
      const file = loc.split('/').pop()!
      const urls = locs(await (await child(file)).text())
      expect(urls.length).toBeLessThanOrEqual(LISTINGS_PER_SITEMAP)
      seen.push(...urls)
    }
    expect(seen.length).toBe(n)
    expect(new Set(seen).size).toBe(n)
    expect(seen).toContain(`${HOST}/listings/own-${String(n - 1).padStart(6, '0')}`)
  }, 60_000)

  it('keep the submission rules: no imported/affiliate row, no hidden or unverified row, no desk row', async () => {
    h.rows = [
      row({ id: 'own-live' }),
      row({ id: 'imp-live', affiliateUrl: 'https://muaban.net/x', sellerId: 'import-seller' }),
      row({ id: 'own-hidden', status: 'hidden' }),
      row({ id: 'own-unverified', verified: false }),
      row({ id: 'desk-live', sellerId: 'desk-seller' }),
      // An eno-run partner's chat-only row (public link NULL, the link in the staff table) IS submitted — owner 2026-11-15,
      // asked with the Merchant Center history in front of them: "Home and Google".
      row({ id: 'staff-link-live', purchaseLink: { url: 'https://go.isclix.com/x' }, sellerId: 'own-seller' }),
    ]
    const xml = await (await child('listings-0.xml')).text()
    expect(xml).toMatch(/<urlset /)
    expect(locs(xml)).toEqual([`${HOST}/listings/own-live`, `${HOST}/listings/staff-link-live`])
    expect(xml).toContain('<lastmod>2026-01-01T00:00:00.000Z</lastmod>')
  })

  // ⛔ Owner 2026-11-19, "Unsubmit thinnest imports": an import under 200 characters stays crawlable but is not asked for.
  it('drop an import whose description is under 200 characters, never a member post', async () => {
    const text = (n: number) => 'x'.repeat(n)
    h.rows = [
      row({ id: 'gp-room', externalId: 'goplus:1', description: text(137), sellerId: 'import-seller' }),
      row({ id: 'chat-only-199', externalId: 'cps-1', description: text(199), purchaseLink: { url: 'https://go.isclix.com/x' } }),
      row({ id: 'chat-only-200', externalId: 'cps-2', description: text(200), purchaseLink: { url: 'https://go.isclix.com/y' } }),
      row({ id: 'cribs-flat', externalId: 'saigoncribs:1', description: text(1200), sellerId: 'import-seller' }),
      row({ id: 'member-short', description: text(10) }),
      row({ id: 'member-fb-short', externalId: 'fb:123', description: text(10) }),
      row({ id: 'long-but-hidden', externalId: 'goplus:2', description: text(900), status: 'hidden' }),
    ]
    const want = ['chat-only-200', 'cribs-flat', 'member-fb-short', 'member-short']
    expect(locs(await (await child('listings-0.xml')).text())).toEqual(want.map((id) => `${HOST}/listings/${id}`))
    expect((await sitemapIndexChildren()).submitted).toBe(want.length)
  })

  /**
   * The HCMC vehicle-hire import (scripts/import-vehicle-rentals.ts, ~6,400 rows) is reference stock:
   * browsable, `noindex` on the PDP (src/lib/rental-places.ts), and never submitted. Pinned here so a
   * change to the affiliate rule cannot quietly push thousands of copied car pages into the sitemap.
   */
  it('never submits an imported vehicle-hire listing, and still submits a car a real seller posted', async () => {
    h.rows = [
      row({ id: 'car-imported', affiliateUrl: 'https://www.mioto.vn/car/vinfast-vf5-2026/KJJRTU', sellerId: 'import-seller' }),
      row({ id: 'bike-imported', affiliateUrl: 'https://janmotorbike.com/product/airblade/', sellerId: 'import-seller' }),
      row({ id: 'car-own' }),
    ]
    expect(locs(await (await child('listings-0.xml')).text())).toEqual([`${HOST}/listings/car-own`])
  })

  /**
   * Linked jobs (scripts/import-jobs.ts — 35 of the 35 live jobs on 2026-10-20) are reference stock like the vehicle hire
   * above: `noindex, follow` on the PDP since teacher visibility plan item 18 (job-listing.ts isLinkedJobReference), and
   * never submitted. A job an employer posts on eno has no affiliateUrl: indexable, and submitted. The board that lists the
   * linked ones (/jobs-vietnam-expats) and /c/jobs are submitted on linked jobs alone, as they are today.
   */
  it('never submits a linked job, still submits a job an employer posted on eno, and keeps the board and /c/jobs', async () => {
    const teaching = { categoryId: 'cat-empty', subcategorySlug: 'teaching', listingType: 'job' } as const
    const linked = row({ id: 'job-linked', ...teaching, affiliateUrl: 'https://teast.co/job/power-english-esl-7f3a', sellerId: 'teast-co-import-seller-0001' })
    h.rows = [linked, row({ id: 'job-own', ...teaching })]
    expect(locs(await (await child('listings-0.xml')).text())).toEqual([`${HOST}/listings/job-own`])
    h.rows = [linked]
    expect((await sitemapIndexChildren()).locs).toEqual([`${HOST}/sitemaps/pages.xml`])
    const pages = locs(await (await pagesGET()).text())
    expect(pages.filter((u) => u.includes('/listings/'))).toEqual([])
    expect(pages).toEqual(expect.arrayContaining([`${HOST}/jobs-vietnam-expats`, `${HOST}/c/jobs`]))
  })

  it('404 anything that is not a bounded listings-<k>.xml, and answer an empty urlset past the end', async () => {
    for (const bad of ['listings.xml', 'listings-01.xml', 'listings--1.xml', 'listings-200.xml', 'foo.xml', 'pages.txt']) {
      expect((await child(bad)).status, bad).toBe(404)
    }
    h.rows = [row({ id: 'own-1' })]
    const past = await child('listings-3.xml')
    expect(past.status).toBe(200)
    expect(locs(await past.text())).toEqual([])
  })

  it('parse and count children the same way the index does', () => {
    expect(parseListingSitemapFile('listings-0.xml')).toBe(0)
    expect(parseListingSitemapFile('listings-199.xml')).toBe(199)
    expect(parseListingSitemapFile('listings-200.xml')).toBeNull()
    expect(listingSitemapCount(0)).toBe(0)
    expect(listingSitemapCount(1)).toBe(1)
    expect(listingSitemapCount(LISTINGS_PER_SITEMAP)).toBe(1)
    expect(listingSitemapCount(LISTINGS_PER_SITEMAP + 1)).toBe(2)
    expect(listingSitemapCount(Number.NaN)).toBe(0)
  })
})

describe('the vehicle-hire hubs in the pages child', () => {
  const pagesLocs = async () => locs(await (await pagesGET()).text())
  it('submits each hub pair while it has live stock, and drops a pair the moment it has none (it serves noindex then)', async () => {
    expect(await pagesLocs()).toEqual(expect.arrayContaining([
      `${HOST}/car-rental-ho-chi-minh-city`, `${HOST}/thue-xe-tu-lai-tphcm`,
      `${HOST}/motorbike-rental-ho-chi-minh-city`, `${HOST}/thue-xe-may-tphcm`,
    ]))
    h.hubLive = { car: 5, motorbike: 0 }
    const out = await pagesLocs()
    expect(out).toContain(`${HOST}/car-rental-ho-chi-minh-city`)
    expect(out).not.toContain(`${HOST}/motorbike-rental-ho-chi-minh-city`)
    expect(out).not.toContain(`${HOST}/thue-xe-may-tphcm`)
  })
})

describe('the pages child', () => {
  /** `n` rows of one kind, ids `${prefix}-0…`, for the floor cases. */
  const many = (n: number, prefix: string, over: Partial<Row>) => Array.from({ length: n }, (_, i) => row({ id: `${prefix}-${i}`, ...over }))

  /**
   * ⛔ THE STARVATION, REPRODUCED. 45,001 FRESH imported rows (the size of a full nhatot run) sit in
   * one district under one seller; the only rows in /c/fashion-beauty/thao-dien and the only rows
   * of the "oldshop" storefront are older. The old derivation read the newest 45,000 rows, so both
   * URLs vanished. The aggregates see the whole table.
   *
   * ⚠️ TEN OLD ROWS, NOT TWO (SEO wave B, I1): a district page is submitted only at the floor of
   * MIN_INDEXABLE_LISTINGS own listings, so the old stock has to be a page's worth — split 6 + 4
   * across two spellings, which also pins that the floor is applied to the MERGED count.
   */
  it('keeps combos and storefronts that only OLDER rows support, however large the fresh import', async () => {
    h.rows = [
      ...Array.from({ length: LISTINGS_PER_SITEMAP + 1 }, (_, i) =>
        row({ id: `imp-${i}`, sellerId: 'import-seller', categoryId: 'cat-rentals', district: 'Quận 1', affiliateUrl: 'https://nhatot.com/x', updatedAt: FRESH }),
      ),
      ...many(6, 'old-a', { sellerId: 'old-shop', categoryId: 'cat-fashion', district: 'Thảo Điền', updatedAt: OLD }),
      ...many(4, 'old-b', { sellerId: 'old-shop', categoryId: 'cat-fashion', district: 'Thao Dien', updatedAt: new Date('2025-07-01T00:00:00Z') }),
    ]
    const xml = await (await pagesGET()).text()
    const urls = locs(xml)
    expect(xml).toMatch(/<urlset /)
    // ⚠️ THE CANONICAL SLUG (district-canonical.ts): "Thảo Điền" is a spelling of the curated District 2
    // entry (SEO wave B, D0), and /c/<cat>/thao-dien now 308s to /c/<cat>/d2 — the sitemap submits
    // where it lands.
    expect(urls).toContain(`${HOST}/c/fashion-beauty/d2`)
    expect(urls).not.toContain(`${HOST}/c/fashion-beauty/thao-dien`)
    expect(urls).toContain(`${HOST}/old_shop`)
    expect(urls).toContain(`${HOST}/c/fashion-beauty`)
    // Imported stock still supports its CATEGORY. Its LISTING URLs are withheld (not in this file at
    // all), and so are a category × district combo that ONLY imports reach and — since I2 — the
    // storefront of a seller whose every listing is imported.
    expect(urls).toContain(`${HOST}/c/rentals`)
    expect(urls).not.toContain(`${HOST}/sellers/import-seller`)
    expect(urls).not.toContain(`${HOST}/c/rentals/d1`)
    expect(urls).not.toContain(`${HOST}/c/rentals/quan-1`)
    expect(urls.some((u) => u.includes('/listings/'))).toBe(false)
    // Two spellings of one place are one URL, carrying the later of their two dates.
    // (One URL and, since phase 1 of the Vietnamese URLs, its one `/vi` twin.)
    expect(urls.filter((u) => u.endsWith('/c/fashion-beauty/d2'))).toEqual([`${HOST}/c/fashion-beauty/d2`, `${HOST}/vi/c/fashion-beauty/d2`])
    expect(xml).toContain(`<loc>${HOST}/c/fashion-beauty/d2</loc><lastmod>2025-07-01T00:00:00.000Z</lastmod>`)
    // The home page's lastmod is the freshest live row anywhere.
    expect(xml).toContain(`<loc>${HOST}/</loc><lastmod>${FRESH.toISOString()}</lastmod>`)
  }, 60_000)

  /**
   * ⛔ RULE A (SEO wave B, I1; decision I-a): A CATEGORY × DISTRICT PAGE IS SUBMITTED ONLY WITH AT
   * LEAST MIN_INDEXABLE_LISTINGS OF OUR OWN VERIFIED, ACTIVE LISTINGS, AND NEVER FOR RENTALS BY THAT
   * COUNT. Below the floor the page is `noindex, follow` or thin; an import is someone else's
   * catalogue (lead, 2026-09-24, under the owner's 2026-09-17 rule), so it never counts toward it.
   */
  it('submits a district page at N own listings and not at N - 1', async () => {
    h.rows = [
      ...many(MIN_INDEXABLE_LISTINGS, 'own-q5', { district: 'Quận 5' }),
      ...many(MIN_INDEXABLE_LISTINGS - 1, 'own-q3', { district: 'Quận 3' }),
    ]
    const urls = locs(await (await pagesGET()).text())
    expect(urls).toContain(`${HOST}/c/fashion-beauty/d5`)
    expect(urls).not.toContain(`${HOST}/c/fashion-beauty/d3`)
  })

  it('adds up the spellings of one place before the floor, and counts no import, hidden or unverified row', async () => {
    const half = MIN_INDEXABLE_LISTINGS / 2
    h.rows = [
      // 5 + 5 across "Quận 7" / "District 7" is one `d7` page of 10 → submitted.
      ...many(half, 'own-q7', { district: 'Quận 7' }),
      ...many(half, 'own-d7', { district: 'District 7' }),
      // 5 + 4 is one page of 9 → not.
      ...many(half, 'own-q8', { district: 'Quận 8' }),
      ...many(half - 1, 'own-d8', { district: 'District 8' }),
      // N - 1 own live rows, plus imports, a hidden and an unverified own row: still N - 1 that count.
      ...many(MIN_INDEXABLE_LISTINGS - 1, 'own-q3', { district: 'Quận 3', updatedAt: OLD }),
      ...many(30, 'imp-q3', { sellerId: 'import-seller', district: 'Quận 3', affiliateUrl: 'https://muaban.net/x', updatedAt: FRESH }),
      row({ id: 'own-q3-hidden', district: 'Quận 3', status: 'hidden' }),
      row({ id: 'own-q3-unverified', district: 'Quận 3', verified: false }),
      // A Hà Nội district that only imports reach → never.
      ...many(MIN_INDEXABLE_LISTINGS, 'imp-hn', { sellerId: 'import-seller', district: 'Quận Cầu Giấy', affiliateUrl: 'https://www.nhatot.com/1.htm' }),
    ]
    const xml = await (await pagesGET()).text()
    const urls = locs(xml)
    expect(urls.filter((u) => u.startsWith(`${HOST}/c/fashion-beauty/`))).toEqual([`${HOST}/c/fashion-beauty/d7`])
    // The category page still counts imported stock; the import seller's storefront does not (I2).
    expect(xml).toContain(`<loc>${HOST}/c/fashion-beauty</loc><lastmod>${FRESH.toISOString()}</lastmod>`)
    expect(urls).not.toContain(`${HOST}/sellers/import-seller`)
  })

  /**
   * ⛔ OWN COUNTS NEVER QUALIFY A RENTALS DISTRICT PAGE (rule A). This test used to pin the opposite —
   * one own rental in `d3` submitted `/c/rentals/d3` — which held only because no own rental existed.
   * Rentals district pages enter the sitemap through the rent index's rule (SEO wave B, D3), never by
   * their own count; the lastmod rule for the pages that ARE submitted is unchanged (own row's date).
   */
  it('never submits a rentals district page by its own count, however many', async () => {
    h.rows = [
      ...many(MIN_INDEXABLE_LISTINGS * 3, 'own-rent-q3', { categoryId: 'cat-rentals', district: 'Quận 3', updatedAt: OLD }),
      ...many(MIN_INDEXABLE_LISTINGS, 'own-books-q3', { district: 'Quận 3', updatedAt: OLD }),
      row({ id: 'imp-books-q3', sellerId: 'import-seller', district: 'Quận 3', affiliateUrl: 'https://muaban.net/x', updatedAt: FRESH }),
    ]
    const xml = await (await pagesGET()).text()
    const urls = locs(xml)
    expect(urls.some((u) => u.startsWith(`${HOST}/c/rentals/`))).toBe(false)
    expect(urls).toContain(`${HOST}/c/rentals`)
    // A district page that does qualify is dated by OUR newest row, never by an import's fresher sync.
    expect(xml).toContain(`<loc>${HOST}/c/fashion-beauty/d3</loc><lastmod>${OLD.toISOString()}</lastmod>`)
  })

  it('keeps the edition boundary and the empty-category rule', async () => {
    h.rows = [
      ...many(MIN_INDEXABLE_LISTINGS, 'own', { categoryId: 'cat-fashion', district: 'Quận 3' }),
      ...many(MIN_INDEXABLE_LISTINGS, 'desk', { sellerId: 'desk-seller', categoryId: 'cat-services', district: 'Quận 1' }),
    ]
    const urls = locs(await (await pagesGET()).text())
    expect(urls).not.toContain(`${HOST}/c/services`)
    expect(urls.some((u) => u.includes('/c/services/'))).toBe(false)
    expect(urls).not.toContain(`${HOST}/sellers/desk-seller`)
    expect(urls).not.toContain(`${HOST}/c/jobs`) // a category with no live listing is never submitted
    expect(urls).toContain(`${HOST}/c/fashion-beauty/d3`)
    expect(urls).toContain(`${HOST}/sellers/own-seller`)
  })

  /**
   * ⛔ STOREFRONTS (SEO wave B, I2): ONLY A SELLER WITH A LISTING OF ITS OWN, AT ITS PAGE'S OWN
   * CANONICAL (`storefrontCanonical`, the value `/<handle>` puts in `<link rel="canonical">`), AND
   * NOT AT ALL WHILE THAT CANONICAL IS A SUBDOMAIN (decision I-b, at its default). The loop used to
   * submit `${host}/<handle>` for every seller with any live row, imports included, while the page
   * canonicalised to `<handle>.eno.vn`.
   */
  it('submits a storefront at its own canonical: the path, never a subdomain', async () => {
    h.rows = [
      row({ id: 'own-1', sellerId: 'own-seller' }),
      // Dated by its own listing, never by an import's fresher sync.
      row({ id: 'old-1', sellerId: 'old-shop', updatedAt: OLD }),
      row({ id: 'old-imp', sellerId: 'old-shop', affiliateUrl: 'https://tiki.vn/x', updatedAt: FRESH }),
      row({ id: 'sub-1', sellerId: 'sub-shop' }),
      row({ id: 'brand-1', sellerId: 'brand-shop' }),
    ]
    const xml = await (await pagesGET()).text()
    const urls = locs(xml)
    // Three handle sellers, one batched handle read and one batched brand read — never two per seller.
    // Read before the per-handle calls below, which make reads of their own.
    expect(h.lookups).toBe(2)
    // Each submitted <loc> IS the page's canonical, from the one function the page calls.
    expect(await storefrontCanonical('old_shop', HOST)).toBe(`${HOST}/old_shop`)
    expect(await storefrontCanonical('apple', HOST)).toBe(`${HOST}/apple`)
    expect(urls).toContain(`${HOST}/old_shop`)
    expect(urls).toContain(`${HOST}/apple`)
    expect(urls).toContain(`${HOST}/sellers/own-seller`)
    expect(xml).toContain(`<loc>${HOST}/old_shop</loc><lastmod>${OLD.toISOString()}</lastmod>`)
    // The subdomain shop: its page canonicalises to the subdomain, so neither that nor the path is submitted.
    expect(await storefrontCanonical('sub_shop', HOST)).toBe('https://subshop.eno.vn')
    expect(urls.filter((u) => /subshop|sub-shop|sub_shop/.test(u))).toEqual([])
    expect(urls.every((u) => u.startsWith(HOST))).toBe(true)
  })

  it('leaves out a storefront with no listing of its own: all imported, or none live', async () => {
    h.rows = [
      row({ id: 'own-1', sellerId: 'own-seller' }),
      ...many(20, 'imp', { sellerId: 'import-seller', affiliateUrl: 'https://muaban.net/x', updatedAt: FRESH }),
      row({ id: 'old-imp', sellerId: 'old-shop', affiliateUrl: 'https://tiki.vn/x' }),
      row({ id: 'old-hidden', sellerId: 'old-shop', status: 'hidden' }),
      row({ id: 'old-unverified', sellerId: 'old-shop', verified: false }),
      row({ id: 'brand-sold', sellerId: 'brand-shop', status: 'sold' }),
      row({ id: 'desk-1', sellerId: 'desk-seller' }),
    ]
    const urls = locs(await (await pagesGET()).text())
    expect(urls).toContain(`${HOST}/sellers/own-seller`)
    for (const out of ['/sellers/import-seller', '/old_shop', '/sellers/old-shop', '/apple', '/sellers/brand-shop', '/sellers/desk-seller']) {
      expect(urls, out).not.toContain(`${HOST}${out}`)
    }
  })

  it('on eno.forum: the path canonical on www.eno.forum, and no subdomain shop', async () => {
    const FORUM = 'https://www.eno.forum'
    vi.stubEnv('NEXT_PUBLIC_APP_URL', FORUM)
    h.rows = [row({ id: 'old-1', sellerId: 'old-shop' }), row({ id: 'sub-1', sellerId: 'sub-shop' })]
    const urls = locs(await (await pagesGET()).text())
    expect(urls).toContain(`${FORUM}/old_shop`)
    expect(await storefrontCanonical('sub_shop', FORUM)).toBe('https://subshop.eno.forum')
    expect(urls.filter((u) => /subshop|sub-shop|sub_shop/.test(u))).toEqual([])
    expect(urls.every((u) => u.startsWith(FORUM))).toBe(true)
  })

  // ⚠️ Live, self-canonical, indexable on both editions — and absent from the sitemap until 2026-09-29.
  it('submits the contact, partners and ranking-disclosure pages', async () => {
    h.rows = []
    const urls = locs(await (await pagesGET()).text())
    for (const p of ['contact', 'partners', 'legal/ranking']) expect(urls).toContain(`${HOST}/${p}`)
  })
})

/**
 * ⛔ EVERY <lastmod> IS THE DATE OF WHAT ITS PAGE SHOWS (SEO wave B, I3c). Before: the listing
 * surfaces were dated by `updatedAt` (a re-sync, a view — anything), the nine keyword landings all
 * shared the home page's date, the help answers carried a date a vote could move, and the guides and
 * the rent index carried none.
 */
describe('the pages child: lastmod from what each page shows', () => {
  const lastmodOf = (xml: string, loc: string) => {
    // A `/vi` pair's entries carry `xhtml:link` alternates after the lastmod (src/lib/sitemap.ts langUrlEntries).
    const m = xml.match(new RegExp(`<loc>${loc.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}</loc>(?:<lastmod>([^<]+)</lastmod>)?(?:<xhtml:link [^>]*/>)*</url>`))
    if (!m) throw new Error(`${loc} is not in the sitemap`)
    return m[1]
  }
  const many = (n: number, prefix: string, over: Partial<Row>) => Array.from({ length: n }, (_, i) => row({ id: `${prefix}-${i}`, ...over }))
  const POSTED = new Date('2026-03-01T00:00:00Z')
  const SYNCED = new Date('2026-09-28T00:00:00Z')

  it('dates the home page, categories, districts and storefronts by postedAt, never by a later write', async () => {
    // Every row was re-written on SYNCED (an import re-sync, a flag) but posted on POSTED.
    h.rows = many(MIN_INDEXABLE_LISTINGS, 'own', { sellerId: 'old-shop', district: 'Quận 5', postedAt: POSTED, updatedAt: SYNCED })
    const xml = await (await pagesGET()).text()
    expect(lastmodOf(xml, `${HOST}/`)).toBe(POSTED.toISOString())
    expect(lastmodOf(xml, `${HOST}/c/fashion-beauty`)).toBe(POSTED.toISOString())
    expect(lastmodOf(xml, `${HOST}/c/fashion-beauty/d5`)).toBe(POSTED.toISOString())
    expect(lastmodOf(xml, `${HOST}/old_shop`)).toBe(POSTED.toISOString())
    expect(xml).not.toContain(SYNCED.toISOString())
  })

  it('dates each keyword landing by its own rail, so none shares the home date', async () => {
    const d = (day: number) => new Date(Date.UTC(2026, 8, day))
    h.rent = snap()
    h.rows = [
      row({ id: 'rent', categoryId: 'cat-rentals', postedAt: d(2) }),
      row({ id: 'sofa-used', categoryId: 'cat-furniture', condition: 'Đã qua sử dụng', postedAt: d(3) }),
      // A NEW sofa is not on the "secondhand" rail, so it must not date it.
      row({ id: 'sofa-new', categoryId: 'cat-furniture', condition: 'Mới 100%', postedAt: d(20) }),
      row({ id: 'coffee', categoryId: 'cat-food', subcategorySlug: 'coffee-tea', listingType: 'wholesale', postedAt: d(4) }),
      row({ id: 'coffee-retail', categoryId: 'cat-food', subcategorySlug: 'coffee-tea', listingType: 'sell', postedAt: d(21) }),
      // The price pages read the last write to a row they price: posted early, re-priced on the 5th.
      // ⛔ SECOND-HAND ONLY since 2026-10-03 (usedPriceWhere): a NEW unit of the model must not date the page.
      row({ id: 'pro', ...USED_IPHONE, model: 'iPhone 18 Pro', postedAt: d(1), updatedAt: d(5) }),
      row({ id: 'pro-new', ...USED_IPHONE, condition: 'Mới 100%', model: 'iPhone 18 Pro', postedAt: d(1), updatedAt: d(22) }),
      // ⛔ A PERSON's own used unit does not date it either: the price pages quote shops only.
      row({ id: 'pro-private', ...USED_IPHONE, sellerId: 'own-seller', model: 'iPhone 18 Pro', postedAt: d(1), updatedAt: d(23) }),
      row({ id: 'duo', ...USED_IPHONE, model: 'iPhone Duo', postedAt: d(1), updatedAt: d(6) }),
      // The hub also prices the second-hand iPhone 17 line.
      row({ id: '17pm', ...USED_IPHONE, model: 'iPhone 17 Pro Max', postedAt: d(1), updatedAt: d(7) }),
      // The freshest row on the site, in a category no landing rails.
      row({ id: 'book', categoryId: 'cat-fashion', postedAt: d(25) }),
    ]
    const xml = await (await pagesGET()).text()
    const home = lastmodOf(xml, `${HOST}/`)
    expect(home).toBe(d(25).toISOString())
    const landings = {
      'housing-vietnam-expats': d(2).toISOString(),
      'moving-sales-vietnam': d(3).toISOString(),
      'wholesale-green-coffee-vietnam': d(4).toISOString(),
      'iphone-18-pro-vietnam': d(5).toISOString(),
      'iphone-duo-vietnam': d(6).toISOString(),
      // The hub prices both Pro models, the Duo and the second-hand iPhone 17 line.
      'iphone-18-vietnam': d(7).toISOString(),
      // No row of the model: listed, undated.
      'iphone-18-pro-max-vietnam': undefined,
      'hcmc-rent-index': '2026-09-29T01:00:00.000Z',
    }
    for (const [path, want] of Object.entries(landings)) expect(lastmodOf(xml, `${HOST}/${path}`), path).toBe(want)
    for (const path of Object.keys(landings)) expect(lastmodOf(xml, `${HOST}/${path}`), path).not.toBe(home)
    // An empty jobs rail: not submitted at all (it answers noindex).
    expect(locs(xml)).not.toContain(`${HOST}/jobs-vietnam-expats`)
    expect(locs(xml)).not.toContain(`${HOST}/motorbikes-for-sale-vietnam`)
  })

  // ⛔ AND THE NEW TABLE'S ROWS SINCE 2026-11-26 (newPriceWhere, lowest-prices.ts): the three shops' `new:` units of the line.
  it('dates the iPhone price pages by the newest write to EITHER table — never by a stranger’s new or like-new unit', async () => {
    const d = (day: number) => new Date(Date.UTC(2026, 10, day))
    // The new table quotes only rows the nightly confirmed in the last 72 hours (new-apple.ts NEW_APPLE_FRESH_MS): "now" is the 10th.
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(d(10))
    const NEW_IPHONE: Partial<Row> = {
      categoryId: 'cat-electronics', subcategorySlug: 'phones-tablets', brandSlug: 'apple', currency: '₫', listingType: 'sell',
      condition: 'new', sellerId: NEW_APPLE_SELLER_IDS[0], externalId: 'new:sd-1',
    }
    h.rows = [
      row({ id: 'pro-used', ...USED_IPHONE, model: 'iPhone 18 Pro', postedAt: d(1), updatedAt: d(5) }),
      // The shops' new units: the Pro re-priced on the 9th (newer than its used row), the Pro Max only new.
      row({ id: 'pro-new', ...NEW_IPHONE, model: 'iPhone 18 Pro', postedAt: d(1), updatedAt: d(9), purchaseLink: { updatedAt: d(9) } }),
      row({ id: 'max-new', ...NEW_IPHONE, externalId: 'new:sd-2', model: 'iPhone 18 Pro Max', postedAt: d(1), updatedAt: d(7), purchaseLink: { updatedAt: d(7) } }),
      // ⛔ None of these is a row either table shows: a stranger's new unit, a like-new one, a shop row outside the namespace,
      // a new row on the accessory shelf.
      row({ id: 'stranger-new', ...NEW_IPHONE, sellerId: 'import-seller', model: 'iPhone Duo', postedAt: d(1), updatedAt: d(20), purchaseLink: { updatedAt: d(20) } }),
      row({ id: 'like-new', ...NEW_IPHONE, condition: 'like_new', model: 'iPhone Duo', postedAt: d(1), updatedAt: d(21), purchaseLink: { updatedAt: d(21) } }),
      row({ id: 'no-prefix', ...NEW_IPHONE, externalId: 'at:123', model: 'iPhone Duo', postedAt: d(1), updatedAt: d(22), purchaseLink: { updatedAt: d(22) } }),
      row({ id: 'case', ...NEW_IPHONE, subcategorySlug: 'phone-cases', model: 'iPhone Duo', postedAt: d(1), updatedAt: d(23), purchaseLink: { updatedAt: d(23) } }),
      // …nor a shop's new unit the nightly has not confirmed for more than three days.
      row({ id: 'stale-duo', ...NEW_IPHONE, externalId: 'new:sd-3', model: 'iPhone Duo', postedAt: d(1), updatedAt: d(6), purchaseLink: { updatedAt: d(6) } }),
    ]
    const xml = await (await pagesGET()).text()
    vi.useRealTimers()
    expect(lastmodOf(xml, `${HOST}/iphone-18-pro-vietnam`)).toBe(d(9).toISOString())
    expect(lastmodOf(xml, `${HOST}/iphone-18-pro-max-vietnam`)).toBe(d(7).toISOString())
    expect(lastmodOf(xml, `${HOST}/iphone-18-vietnam`)).toBe(d(9).toISOString())
    expect(lastmodOf(xml, `${HOST}/iphone-duo-vietnam`)).toBeUndefined()
  })

  it('submits a gated landing once it has a listing, dated by it', async () => {
    h.rows = [
      row({ id: 'job', categoryId: 'cat-empty', subcategorySlug: 'teaching', listingType: 'job', postedAt: new Date('2026-09-10T00:00:00Z') }),
    ]
    const xml = await (await pagesGET()).text()
    expect(lastmodOf(xml, `${HOST}/jobs-vietnam-expats`)).toBe('2026-09-10T00:00:00.000Z')
  })

  // ⛔ The jobs landing is the TEACHING jobs board since B2 (2026-10-18): only a live teaching job post submits and dates
  // it, with the page's own predicate — a newer job in another aisle, or a Wanted ad in Teaching, is not on its board.
  it('the jobs landing counts and dates by teaching job posts only', async () => {
    const other = [
      row({ id: 'barista', categoryId: 'cat-empty', subcategorySlug: 'hospitality', listingType: 'job', postedAt: new Date('2026-09-12T00:00:00Z') }),
      row({ id: 'seeking', categoryId: 'cat-empty', subcategorySlug: 'teaching', listingType: 'wanted', postedAt: new Date('2026-09-13T00:00:00Z') }),
    ]
    h.rows = other
    expect(locs(await (await pagesGET()).text())).not.toContain(`${HOST}/jobs-vietnam-expats`)
    h.rows = [...other, row({ id: 'teach', categoryId: 'cat-empty', subcategorySlug: 'teaching', listingType: 'job', postedAt: new Date('2026-09-10T00:00:00Z') })]
    expect(lastmodOf(await (await pagesGET()).text(), `${HOST}/jobs-vietnam-expats`)).toBe('2026-09-10T00:00:00.000Z')
  })

  /**
   * ⛔ SECOND-HAND FOCUS, 2026-10-03 (src/lib/retired-categories.ts): a retired shelf is never submitted, on
   * either edition, however many live rows it holds. /motorbikes-for-sale-vietnam 308s (to /c/vehicles since 2026-10-17)
   * on BOTH editions — a submitted URL that redirects is a Search Console error; /c/pets, /c/books-stationery and
   * /c/hobbies-sports serve noindex — a submitted noindex URL is the other one. Each shelf here holds enough rows for
   * its category page AND a district page to qualify, so only the retirement rule can keep them out.
   * /c/vehicles is a shelf again (owner, 2026-10-17): with the same rows it IS submitted, a second control.
   */
  it('never submits a retired shelf or its district pages, nor /motorbikes-for-sale-vietnam, on either edition', async () => {
    h.rows = [
      ...many(MIN_INDEXABLE_LISTINGS, 'bike', { categoryId: 'cat-vehicles', subcategorySlug: 'motorbike', district: 'Quận 5', postedAt: new Date('2026-09-11T00:00:00Z') }),
      ...many(MIN_INDEXABLE_LISTINGS, 'book', { categoryId: 'cat-books', district: 'Quận 5' }),
      ...many(MIN_INDEXABLE_LISTINGS, 'kite', { categoryId: 'cat-hobbies', district: 'Quận 5' }),
      ...many(MIN_INDEXABLE_LISTINGS, 'cat', { categoryId: 'cat-pets', district: 'Quận 5' }),
      // The control: a live shelf with the same rows IS submitted, page and district.
      ...many(MIN_INDEXABLE_LISTINGS, 'coat', { categoryId: 'cat-fashion', district: 'Quận 5' }),
    ]
    const RETIRED = ['books-stationery', 'hobbies-sports', 'pets']
    for (const services of [false, true]) {
      h.services = services
      const urls = locs(await (await pagesGET()).text())
      for (const slug of RETIRED) expect(urls.filter((u) => u.includes(`/c/${slug}`)), `${slug}, services=${services}`).toEqual([])
      expect(urls).not.toContain(`${HOST}/motorbikes-for-sale-vietnam`)
      expect(urls).toContain(`${HOST}/c/fashion-beauty`)
      expect(urls).toContain(`${HOST}/c/vehicles`)
      expect(urls.some((u) => u.startsWith(`${HOST}/c/vehicles/`)), `vehicles district, services=${services}`).toBe(true)
      expect(urls.some((u) => u.startsWith(`${HOST}/c/fashion-beauty/`)), `control district, services=${services}`).toBe(true)
    }
  })

  it('keeps every landing, undated, when its read fails', async () => {
    h.failAggregate = true
    h.rows = [row({ id: 'book' })]
    const xml = await (await pagesGET()).text()
    for (const path of [
      'housing-vietnam-expats', 'iphone-18-vietnam', 'iphone-18-pro-vietnam', 'iphone-18-pro-max-vietnam', 'iphone-duo-vietnam',
      'jobs-vietnam-expats', 'moving-sales-vietnam', 'wholesale-green-coffee-vietnam',
    ]) {
      expect(lastmodOf(xml, `${HOST}/${path}`), path).toBeUndefined()
    }
  })

  it('the green-coffee price list and its /vi twin: submitted with lots (dated by the last price), left out with none, undated on a failed read', async () => {
    const coffee = [`${HOST}/robusta-coffee-price-vietnam`, `${HOST}/vi/robusta-coffee-price-vietnam`]
    let xml = await (await pagesGET()).text()
    for (const u of coffee) {
      expect(locs(xml), u).toContain(u)
      expect(lastmodOf(xml, u), u).toBe('2026-11-21T02:06:46.806Z')
    }
    h.coffee = { ...COFFEE_LIST, lots: [] }
    xml = await (await pagesGET()).text()
    for (const u of coffee) expect(locs(xml), u).not.toContain(u)
    h.coffee = null
    xml = await (await pagesGET()).text()
    for (const u of coffee) {
      expect(locs(xml), u).toContain(u)
      expect(lastmodOf(xml, u), u).toBeUndefined()
    }
  })

  it('never reads the rent index on eno.forum, where the page 404s, and does not submit it there', async () => {
    h.services = true
    h.rent = snap()
    h.rows = [row({ id: 'book' })]
    const urls = locs(await (await pagesGET()).text())
    expect(h.rentReads).toBe(0)
    expect(urls).not.toContain(`${HOST}/hcmc-rent-index`)
    h.services = false
    await pagesGET()
    expect(h.rentReads).toBe(1)
  })

  it('submits the four rent tools on eno.vn, undated, each with its /vi twin — and none of them on eno.forum, where they 404', async () => {
    h.rows = [row({ id: 'book' })]
    const xml = await (await pagesGET()).text()
    for (const s of RENT_TOOL_SLUGS) {
      expect(locs(xml), s).toContain(`${HOST}/${s}`)
      expect(locs(xml), s).toContain(`${HOST}/vi/${s}`)
      expect(lastmodOf(xml, `${HOST}/${s}`), s).toBeUndefined()
    }
    // Restored in `finally`, so services mode cannot leak into a later test even if an assertion here throws (the file's
    // beforeEach resets it too; this test does not lean on that).
    h.services = true
    try {
      const forum = locs(await (await pagesGET()).text())
      for (const s of RENT_TOOL_SLUGS) expect(forum.some((u) => u.endsWith(`/${s}`)), s).toBe(false)
    } finally {
      h.services = false
    }
  })

  it('…and leaves the marketplace edition behind it (the services switch above was restored)', () => {
    expect(h.services).toBe(false)
  })

  it('submits the tools hub on eno.vn with its /vi twin, and exactly the generated tools the registry has live, each dated by its review — none of it on eno.forum', async () => {
    h.rows = [row({ id: 'book' })]
    const xml = await (await pagesGET()).text()
    expect(locs(xml)).toContain(`${HOST}/tools`)
    expect(locs(xml)).toContain(`${HOST}/vi/tools`)
    // Whatever src/lib/tools/registry.ts holds: none when eno.vn first ships, then every carried tool.
    const live = liveTools()
    expect(locs(xml).filter((u) => u.includes('/tools/')).sort()).toEqual(live.flatMap(({ entry }) => [`${HOST}/tools/${entry.slug}`, `${HOST}/vi/tools/${entry.slug}`]).sort())
    for (const { entry } of live) expect(xml, entry.slug).toContain(`<loc>${HOST}/tools/${entry.slug}</loc><lastmod>${entry.reviewed}</lastmod>`)
    h.services = true
    try {
      expect(locs(await (await pagesGET()).text()).some((u) => /\/tools(\/|$)/.test(u))).toBe(false)
    } finally {
      h.services = false
    }
  })

  it('dates a help answer by editedAt, else createdAt — never by updatedAt, which a vote moves', async () => {
    const created = new Date('2026-07-21T00:03:00Z')
    const voted = new Date('2026-09-29T00:00:00Z')
    h.help = [
      { id: 'never-edited', editedAt: null, createdAt: created, updatedAt: voted },
      { id: 'edited', editedAt: new Date('2026-09-27T10:00:00Z'), createdAt: created, updatedAt: voted },
    ]
    const xml = await (await pagesGET()).text()
    expect(lastmodOf(xml, `${HOST}/help/never-edited`)).toBe(created.toISOString())
    expect(lastmodOf(xml, `${HOST}/help/edited`)).toBe('2026-09-27T10:00:00.000Z')
    expect(xml).not.toContain(voted.toISOString())
  })

  it('dates every guide by the date its page prints: the registry’s updated ?? published', async () => {
    const xml = await (await pagesGET()).text()
    const guides = [...MARKETPLACE_GUIDE_PATHS.map((p) => p.slice(1)), ...PHONE_GUIDE_PATHS]
    expect(guides.length).toBeGreaterThan(40)
    const HUBS = ['car-rental-ho-chi-minh-city', 'thue-xe-tu-lai-tphcm', 'motorbike-rental-ho-chi-minh-city', 'thue-xe-may-tphcm']
    for (const slug of guides) {
      const d = guideDates(slug)
      // A vehicle-hire hub prints its newest listing change as dateModified (vehicleHubContent), which
      // only its own load knows, so it is submitted with no lastmod rather than the registry's date.
      expect(lastmodOf(xml, `${HOST}/${slug}`), slug).toBe(HUBS.includes(slug) ? undefined : d.updated ?? d.published)
    }
    for (const slug of HUBS) expect(xml, slug).toContain(`<loc>${HOST}/${slug}</loc>`)
    expect(lastmodOf(xml, `${HOST}/renting-an-apartment-vietnam-foreigner`)).toBe('2026-09-27')
    // The services-only arrival guides, on eno.forum.
    h.services = true
    const forum = await (await pagesGET()).text()
    for (const p of EXPAT_GUIDE_PATHS) {
      const d = guideDates(p.slice(1))
      expect(lastmodOf(forum, `${HOST}${p}`), p).toBe(d.updated ?? d.published)
    }
  })

  /**
   * The teacher hub is code, not a registry entry: its <lastmod> is its newest edit, its own copy's or its newest live
   * guide's, by the rule its page's dateModified reads too (registry.ts `teachHubNewest`, tested on fixture dates in
   * teach-guides.test.ts). A sentinel answer shows the sitemap asks that rule, with the live guides: on 2026-10-18 the
   * two candidate dates were the same day, so a real one could not tell.
   */
  it('dates the teacher hub by the one rule its page reads (registry.ts teachHubNewest)', async () => {
    const rule = vi.spyOn(teachRegistry, 'teachHubNewest').mockReturnValue('2031-02-03')
    try {
      const xml = await (await pagesGET()).text()
      expect(lastmodOf(xml, `${HOST}${teachRegistry.TEACH_BASE}`)).toBe('2031-02-03')
      expect(rule.mock.calls.map(([live]) => live.map((e) => e.slug))).toEqual([teachRegistry.releasedGuides().map((e) => e.slug)])
    } finally {
      rule.mockRestore()
    }
  })

  /**
   * The sitemap names each iPhone model page after the model it prices (`iPhone 18 Pro` →
   * /iphone-18-pro-vietnam) instead of importing the page, which would drag React into the route.
   * This pins that each such page exists and prices exactly that model.
   */
  it('names each iPhone model page after a model lowest-prices.ts prices, and each page prices it', () => {
    const models = [...IPHONE_18_MODELS, IPHONE_DUO_MODEL]
    for (const m of models) {
      const dir = `${m.toLowerCase().replace(/\s+/g, '-')}-vietnam`
      const src = readFileSync(join(process.cwd(), 'src/app/[lang]', dir, 'page.tsx'), 'utf8')
      const literal = src.match(/\bmodel:\s*'([^']+)'/)?.[1]
      const named = /\bmodel:\s*IPHONE_DUO_MODEL\b/.test(src) ? IPHONE_DUO_MODEL : literal
      expect(named, dir).toBe(m)
    }
  })
})

/**
 * ⛔ THE BUILDER IS WHAT THE ROUTE SERVES (SEO wave B, I4 moved the route's body into build.ts so the
 * IndexNow cron can read it in-process). `'require'` is the route's own mode; `'optional'` differs only
 * when the rent snapshot is unknown, and then only by the rent index's URL, which it FREEZES.
 */
describe('the model price pages in the pages child (src/lib/model-pages.ts, rule A)', () => {
  it('submits both languages of every submittable page, dated by its own rows', async () => {
    h.modelPages = [{ slug: 'apple-iphone-13', lastmod: new Date('2026-11-10T00:00:00Z') }, { slug: 'honda-wave-alpha', lastmod: null }]
    const xml = await (await pagesGET()).text()
    expect(xml).toContain(`<loc>${HOST}/gia/apple-iphone-13</loc><lastmod>2026-11-10T00:00:00.000Z</lastmod>`)
    expect(xml).toContain(`<loc>${HOST}/price/apple-iphone-13</loc><lastmod>2026-11-10T00:00:00.000Z</lastmod>`)
    expect(xml).toContain(`<loc>${HOST}/gia/honda-wave-alpha</loc></url>`)
    expect(xml).toContain(`<loc>${HOST}/price/honda-wave-alpha</loc></url>`)
  })

  it('submits none when there are none — and no hub, which 404s then', async () => {
    expect(locs(await (await pagesGET()).text()).filter((l) => /\/(gia|price)(\/|$)/.test(l))).toEqual([])
  })

  it('submits the two hubs (2026-11-27), undated, right before the pages, while there is a page to list', async () => {
    h.modelPages = [{ slug: 'apple-iphone-13', lastmod: new Date('2026-11-10T00:00:00Z') }]
    const xml = await (await pagesGET()).text()
    expect(xml).toContain(`  <url><loc>${HOST}/gia</loc></url>\n  <url><loc>${HOST}/price</loc></url>\n  <url><loc>${HOST}/gia/apple-iphone-13</loc>`)
    for (const hub of ['/gia', '/price']) expect(locs(xml).filter((l) => l === `${HOST}${hub}`), hub).toHaveLength(1)
  })

  it('⛔ a failed read rejects the build (the last good copy stays; IndexNow pings no removals)', async () => {
    h.failModelPages = true
    await expect(buildPagesSitemap({ rentIndex: 'require' })).rejects.toThrow(/model pages read failed/)
    await expect(pagesGET()).rejects.toThrow(/model pages read failed/)
  })
})

describe('the pages builder and the IndexNow collector', () => {
  const fixture = () => [
    row({ id: 'own-1', district: 'Quận 1', categoryId: 'cat-electronics' }),
    row({ id: 'imp-1', affiliateUrl: 'https://nhatot.com/x', sellerId: 'import-seller', categoryId: 'cat-rentals', district: 'Quận 1' }),
    row({ id: 'desk-1', sellerId: 'desk-seller' }),
  ]

  it("'require' mode is byte-identical to the route: known snapshot on eno.vn, and eno.forum, which reads none", async () => {
    h.rows = fixture()
    for (const [services, rent] of [[false, snap()], [true, { known: false }]] as const) {
      h.services = services
      h.rent = rent as RentLookup
      const built = await buildPagesSitemap({ rentIndex: 'require' })
      expect(built.frozen).toEqual([])
      expect(built.xml).toBe(await (await pagesGET()).text())
    }
  })

  it("'optional' mode with a known snapshot is the same document, nothing frozen", async () => {
    h.rows = fixture()
    h.rent = snap()
    const opt = await buildPagesSitemap({ rentIndex: 'optional' })
    expect(opt.frozen).toEqual([])
    expect(opt.xml).toBe((await buildPagesSitemap({ rentIndex: 'require' })).xml)
  })

  it("'optional' mode with an unknown snapshot freezes the rent index's URLs and leaves them out — nothing else differs", async () => {
    h.rows = fixture()
    h.rent = { known: false }
    const opt = await buildPagesSitemap({ rentIndex: 'optional' })
    expect(opt.frozen).toEqual([...RENT_FROZEN_PATHS])
    h.rent = snap()
    const req = (await buildPagesSitemap({ rentIndex: 'require' })).xml
    expect(locs(opt.xml)).toEqual(locs(req).filter((u) => u !== `${HOST}/hcmc-rent-index` && u !== `${HOST}/vi/hcmc-rent-index`))
    expect(locs(req)).toContain(`${HOST}/hcmc-rent-index`)
  })

  it("'optional' mode on eno.forum freezes nothing and never reads the snapshot", async () => {
    h.services = true
    const opt = await buildPagesSitemap({ rentIndex: 'optional' })
    expect(opt.frozen).toEqual([])
    expect(h.rentReads).toBe(0)
  })

  it('the collector reads every child in-process: own stock only, never an import or the desk, frozen passed through', async () => {
    h.rows = fixture()
    h.rent = { known: false }
    const got = await collectSitemaps()
    const urls = [...got.urls.keys()]
    expect(urls).toContain(`${HOST}/listings/own-1`)
    expect(urls).not.toContain(`${HOST}/listings/imp-1`)
    expect(urls).not.toContain(`${HOST}/listings/desk-1`)
    expect(urls.every((u) => new URL(u).host === 'eno.vn')).toBe(true)
    expect(urls).not.toContain(`${HOST}/hcmc-rent-index`)
    expect(got.frozen).toEqual([...RENT_FROZEN_PATHS])
    expect(got.children.map((c) => c.path)).toEqual(['/sitemaps/pages.xml', '/sitemaps/listings-0.xml'])
    // The pages child's URLs are the builder's, lastmods included.
    const pages = locs((await buildPagesSitemap({ rentIndex: 'optional' })).xml)
    for (const u of pages) expect(got.urls.has(u), u).toBe(true)
  })
})

/**
 * ⛔ RULE A, SECOND HALF (SEO wave B, D3; decision D-c): a rentals district page is submitted when the
 * rent snapshot gives it the block (a publishable cell), its row passes I1's floor, and the page itself
 * is indexable by its live count. Never by own-listing counts, never on eno.forum, never dated.
 */
describe('the pages child: rentals district pages that carry the rent block (D3)', () => {
  const stat = (n: number): Stat => ({ n, median: n ? 12_000_000 : null })
  const rentRow = (slug: string, total: number, cells: Partial<Record<'apartment' | 'house' | 'room' | 'studio' | 'br1' | 'br2' | 'br3plus', number>>): RentRow => ({
    slug,
    total,
    cells: { apartment: stat(cells.apartment ?? 0), house: stat(cells.house ?? 0), room: stat(cells.room ?? 0) },
    bands: { studio: stat(cells.studio ?? 0), br1: stat(cells.br1 ?? 0), br2: stat(cells.br2 ?? 0), br3plus: stat(cells.br3plus ?? 0) },
  })
  /** `n` live imported places in `district` — what the district page counts as `total`. */
  const places = (n: number, district: string, over: Partial<Row> = {}) => Array.from({ length: n }, (_, i) => row({
    id: `rent-${district}-${over.status ?? 'live'}-${over.subcategorySlug ?? 'apt'}-${i}`, categoryId: 'cat-rentals', district,
    subcategorySlug: 'apartment-rental', affiliateUrl: 'https://nhatot.com/x', sellerId: 'import-seller', ...over,
  }))
  const rentalsLocs = (xml: string) => locs(xml).filter((u) => u.startsWith(`${HOST}/c/rentals/`))
  const lastmodOf = (xml: string, loc: string) => xml.match(new RegExp(`<loc>${loc}</loc>(<lastmod>[^<]+</lastmod>)?(?:<xhtml:link [^>]*/>)*</url>`))?.[1]

  /**
   * ⛔ THE CITY PAGES ARE THE OWNER'S EXCEPTION TO RULE A (2026-11-30, "sitemap anyway"; rental-cities.ts): submitted on their own
   * count — places, live, in the area filter's province — at the floor, with their /vi twins, undated; never a city under it,
   * and never a Hanoi or Da Nang DISTRICT page (those stay rule A's).
   */
  it('submits the city pages at the floor, undated with their twins, and no non-HCMC district page', async () => {
    h.rent = snap([rentRow('d7', 40, { br1: 12 })])
    h.rows = [
      ...places(40, 'Quận 7', { city: 'Hồ Chí Minh' }),
      ...places(MIN_INDEXABLE_LISTINGS, 'Tây Hồ', { city: 'Hà Nội' }),
      ...places(MIN_INDEXABLE_LISTINGS - 1, 'Sơn Trà', { city: 'Đà Nẵng' }),
    ]
    const xml = await (await pagesGET()).text()
    expect(rentalsLocs(xml)).toEqual([`${HOST}/c/rentals/d7`, `${HOST}/c/rentals/ho-chi-minh-city`, `${HOST}/c/rentals/hanoi`])
    expect(lastmodOf(xml, `${HOST}/c/rentals/hanoi`)).toBeUndefined()
    expect(xml).toContain(`<loc>${HOST}/vi/c/rentals/hanoi</loc><xhtml:link `)
    expect(xml).not.toContain(`${HOST}/c/rentals/tay-ho`)
  })

  it('submits a building page at the floor with a median of its own, and no other (owner, 2026-12-25)', async () => {
    h.rent = snap([rentRow('d2', 40, { br2: 12 })])
    const two = { attributes: JSON.stringify({ bedrooms: '2' }), price: 20_000_000 } as Partial<Row>
    h.rows = [
      ...places(MIN_INDEXABLE_LISTINGS + 10, 'Quận 2', { buildingKey: 'empire-city', ...two }),
      // At the floor with no size of ten homes, so no figure; a building with no page; a building under the floor.
      ...places(MIN_INDEXABLE_LISTINGS, 'Quận 2 ', { buildingKey: 'estella-heights' }),
      ...places(MIN_INDEXABLE_LISTINGS + 10, 'Quận 4', { buildingKey: 'no-page-tower', ...two }),
      ...places(MIN_INDEXABLE_LISTINGS - 1, 'Quận 1', { buildingKey: 'the-marq', ...two }),
    ]
    const xml = await (await pagesGET()).text()
    expect(rentalsLocs(xml).filter((u) => !/\/(?:d\d+|ho-chi-minh-city)$/.test(u))).toEqual([`${HOST}/c/rentals/empire-city`])
    expect(xml).toContain(`<loc>${HOST}/vi/c/rentals/empire-city</loc>`)
    expect(lastmodOf(xml, `${HOST}/c/rentals/empire-city`)).toBeUndefined()
  })

  it('submits a page by district and bedrooms at the floor with a median, without the homes for Vietnamese tenants only (2027-01-02)', async () => {
    h.rent = snap([rentRow('d2', 40, { br2: 12 })])
    const flat = (bedrooms: string, over: Partial<Row> = {}) => ({ attributes: JSON.stringify({ bedrooms }), price: 20_000_000, priceUnit: 'VND/month', currency: '₫', ...over }) as Partial<Row>
    h.rows = [
      ...places(MIN_INDEXABLE_LISTINGS, 'Quận 2', flat('1')),
      ...places(MIN_INDEXABLE_LISTINGS - 1, 'Quận 3', flat('1')),
      ...places(MIN_INDEXABLE_LISTINGS + 10, 'Quận 3', flat('1', { sellerId: GOPLUS_SELLER_ID })),
      // Ten homes, but no ten monthly rents: no median.
      ...places(MIN_INDEXABLE_LISTINGS, 'Quận 7', flat('2', { priceUnit: null })),
    ]
    const xml = await (await pagesGET()).text()
    expect(rentalsLocs(xml).filter((u) => u.includes('-bedroom-'))).toEqual([`${HOST}/c/rentals/1-bedroom-district-2-thao-dien`])
    expect(xml).toContain(`<loc>${HOST}/vi/c/rentals/1-bedroom-district-2-thao-dien</loc>`)
  })

  it('submits d7 exactly once, undated, when its row has a publishable cell and the page is at the floor', async () => {
    h.rent = snap([rentRow('d7', 40, { br1: 12, house: 10 })])
    h.rows = places(40, 'Quận 7')
    const xml = await (await pagesGET()).text()
    expect(rentalsLocs(xml)).toEqual([`${HOST}/c/rentals/d7`])
    expect(lastmodOf(xml, `${HOST}/c/rentals/d7`)).toBeUndefined()
    expect(xml).toContain(`<loc>${HOST}/c/rentals/d7</loc><xhtml:link `)
    // Its `/vi` twin, undated too (src/lib/sitemap.ts langUrlEntries).
    expect(lastmodOf(xml, `${HOST}/vi/c/rentals/d7`)).toBeUndefined()
    expect(xml).toContain(`<loc>${HOST}/vi/c/rentals/d7</loc><xhtml:link `)
  })

  /**
   * ⛔ RULES v5: A DISTRICT WHOSE APARTMENTS ARE ALL STUDIOS IS SUBMITTED EXACTLY AS BEFORE. In a real snapshot a band is a
   * subset of the apartment cell at the same floor, so the Studio band can change which figures the block prints, never
   * whether there is a block (district-rent-cells.test.ts checks that over every consistent shape) — these rows are the
   * 2026-10-20 shape: every counted apartment a GoPlus Studio or Duplex room, the 1-bedroom band under the floor.
   */
  it('submits a district whose counted apartments are all Studio rooms, and not one under the floor (rules v5)', async () => {
    h.rent = snap([
      rentRow('d7', 40, { apartment: 12, studio: 12 }),
      rentRow('d3', 40, { apartment: MIN_INDEXABLE_LISTINGS - 1, studio: MIN_INDEXABLE_LISTINGS - 1 }),
    ])
    h.rows = [...places(40, 'Quận 7'), ...places(40, 'Quận 3')]
    expect(rentalsLocs(await (await pagesGET()).text())).toEqual([`${HOST}/c/rentals/d7`])
  })

  it('leaves out can-gio (one house), cu-chi (two houses) and a row whose total is under the floor', async () => {
    h.rent = snap([
      rentRow('can-gio', 1, { house: 1 }),
      rentRow('cu-chi', 2, { house: 2 }),
      // Impossible while MIN_CELL_N equals N (a cell of 10 needs a total of 10): pins the second check.
      rentRow('d10', MIN_INDEXABLE_LISTINGS - 1, { house: MIN_INDEXABLE_LISTINGS }),
    ])
    h.rows = [...places(30, 'Cần Giờ'), ...places(30, 'Củ Chi'), ...places(30, 'Quận 10')]
    expect(rentalsLocs(await (await pagesGET()).text())).toEqual([])
  })

  it('submits d2, d9 and thu-duc each once, and never a twin spelling or a place that is not curated', async () => {
    h.rent = snap([
      rentRow('thu-duc', 60, { br1: 20 }), rentRow('d2', 30, { br2: 11 }), rentRow('d9', 30, { room: 15 }),
      rentRow('quan-2', 30, { br2: 11 }), rentRow('ha-noi', 30, { br1: 11 }),
    ])
    h.rows = [...places(30, 'Quận 2'), ...places(30, 'Quận 9'), ...places(20, 'Thủ Đức')]
    const urls = rentalsLocs(await (await pagesGET()).text())
    expect(urls).toEqual([`${HOST}/c/rentals/thu-duc`, `${HOST}/c/rentals/d2`, `${HOST}/c/rentals/d9`])
    for (const u of urls) {
      const slug = u.split('/').pop()!
      expect(canonicalDistrictSlug(slug), slug).toBe(slug)
      expect(isCuratedDistrict(slug), slug).toBe(true)
    }
  })

  /**
   * ⛔ THE PAGE'S OWN INDEXABILITY, READ LIVE. The snapshot can be a day old; the page decides its robots
   * from its live count, and under the floor it is at best "indexable but unsubmitted" (I1b's window) —
   * so a district that emptied since the snapshot is not submitted, even while rows that left recently
   * keep its page indexable. Vehicle hire never counts: the page counts places only.
   */
  it('leaves out a district whose page is now under the floor, whatever the snapshot said', async () => {
    h.rent = snap([rentRow('d3', 30, { br1: 12 })])
    const recent = new Date(Date.now() - 24 * 3600_000)
    h.rows = [
      ...places(MIN_INDEXABLE_LISTINGS - 1, 'Quận 3'),
      ...places(5, 'Quận 3', { subcategorySlug: 'car-rental' }),
      ...places(20, 'Quận 3', { status: 'hidden', updatedAt: recent, postedAt: recent }),
    ]
    expect(rentalsLocs(await (await pagesGET()).text())).toEqual([])
    h.rows.push(...places(1, 'Quận 3', { subcategorySlug: null, id: 'rent-q3-null-sub' } as Partial<Row>))
    expect(rentalsLocs(await (await pagesGET()).text())).toEqual([`${HOST}/c/rentals/d3`])
  })

  it('keeps I1: own rentals in d3 with no snapshot row are not submitted, however many', async () => {
    h.rent = snap([])
    h.rows = places(MIN_INDEXABLE_LISTINGS * 3, 'Quận 3', { affiliateUrl: null, sellerId: 'own-seller' })
    expect(rentalsLocs(await (await pagesGET()).text())).toEqual([])
  })

  it('on eno.forum: none of them, and no rent-index read', async () => {
    h.services = true
    h.rent = snap([rentRow('d7', 40, { br1: 12 })])
    h.rows = places(40, 'Quận 7')
    expect(rentalsLocs(await (await pagesGET()).text())).toEqual([])
    expect(h.rentReads).toBe(0)
  })

  it("an unknown snapshot in 'require' mode throws RentIndexUnavailable, and the route rejects — no Response of any status", async () => {
    h.rent = { known: false }
    h.rows = places(40, 'Quận 7')
    await expect(buildPagesSitemap({ rentIndex: 'require' })).rejects.toBeInstanceOf(RentIndexUnavailable)
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {})
    await expect(pagesGET()).rejects.toBeInstanceOf(RentIndexUnavailable)
    quiet.mockRestore()
  })

  it("an unknown snapshot in 'optional' mode: no rentals URL, no rent index, both frozen — every other URL present", async () => {
    h.rows = places(40, 'Quận 7')
    h.rent = snap([rentRow('d7', 40, { br1: 12 })])
    const known = locs((await buildPagesSitemap({ rentIndex: 'require' })).xml)
    expect(known).toContain(`${HOST}/c/rentals/d7`)
    expect(known).toContain(`${HOST}/vi/c/rentals/d7`)
    h.rent = { known: false }
    const opt = await buildPagesSitemap({ rentIndex: 'optional' })
    // The `/vi` twins of the district pages freeze with them (phase 1, 2026-11-19).
    expect(opt.frozen).toEqual(['/c/rentals/', '/vi/c/rentals/', '/hcmc-rent-index', '/vi/hcmc-rent-index'])
    expect(opt.xml).not.toContain('<lastmod>' + SNAP_AT)
    expect(locs(opt.xml)).toEqual(known.filter((u) => u !== `${HOST}/hcmc-rent-index` && u !== `${HOST}/vi/hcmc-rent-index` && !u.startsWith(`${HOST}/c/rentals/`) && !u.startsWith(`${HOST}/vi/c/rentals/`)))
  })

  it('a database error inside the builder makes every sitemap route reject — never a cached 500', async () => {
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {})
    h.rent = snap([rentRow('d7', 40, { br1: 12 })])
    h.rows = places(40, 'Quận 7')
    h.failCount = true
    await expect(buildPagesSitemap({ rentIndex: 'require' })).rejects.toThrow(/count unavailable/)
    await expect(buildPagesSitemap({ rentIndex: 'optional' })).rejects.toThrow(/count unavailable/)
    await expect(pagesGET()).rejects.toThrow(/count unavailable/)
    // The index and the listing children rethrow too (they used to return a JSON 500, which ISR caches).
    await expect(indexGET()).rejects.toThrow(/count unavailable/)
    h.failCount = false
    h.failFindMany = true
    await expect(child('listings-0.xml')).rejects.toThrow(/findMany unavailable/)
    quiet.mockRestore()
  })
})

/**
 * THE HCMC TEACHER COST & PAY INDEX (D1): the series page only, dated as its Dataset's dateModified (the newest freeze or a
 * later erratum to any edition). ⛔ NEVER AN EDITION'S OWN URL, superseded or newest (owner, 2026-12-17: "make sure we dont
 * submit old date if [we] have new ones in the future"; Google filed /2026-10 under the series page). Marketplace only.
 */
describe('the pages child: the HCMC Teacher Cost & Pay Index', () => {
  const lastmodOf = (xml: string, loc: string) => xml.match(new RegExp(`<loc>${loc.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}</loc>(?:<lastmod>([^<]+)</lastmod>)?</url>`))?.[1]
  const SERIES = `${HOST}/hcmc-teacher-cost-pay-index`
  const THREE = [
    { edition: '2026-12', frozenAt: '2026-12-01T01:00:00.000Z' },
    { edition: '2026-11', frozenAt: '2026-11-01T01:00:00.000Z' },
    { edition: '2026-10', frozenAt: '2026-10-21T05:11:39.330Z' },
  ]

  it('submits the series page, dated as its Dataset’s dateModified — and no edition’s own URL', async () => {
    const { EDITIONS, ERRATA } = await vi.importActual<typeof import('@/lib/teacher-cost-index-editions')>('@/lib/teacher-cost-index-editions')
    expect(EDITIONS.length).toBeGreaterThan(1) // the real files hold a superseded edition (2026-10), so the test below bites
    const xml = await (await pagesGET()).text()
    expect(locs(xml)).toContain(SERIES)
    // The newest freeze or a later erratum to any edition, worked out here by hand.
    const latest = [EDITIONS[0].frozenAt, ...ERRATA.map((x) => x.at)].reduce((a, b) => (Date.parse(b) > Date.parse(a) ? b : a))
    expect(lastmodOf(xml, SERIES)).toBe(latest)
    const { teacherCostIndexDataset } = await vi.importActual<typeof import('@/lib/teacher-cost-index')>('@/lib/teacher-cost-index')
    expect(lastmodOf(xml, SERIES)).toBe(teacherCostIndexDataset(EDITIONS, { origin: HOST, name: 'eno.vn' }, ERRATA).dateModified)
    expect(locs(xml).filter((u) => u.startsWith(`${SERIES}/`))).toEqual([])
  })

  it('a newer edition supersedes the older ones: still only the series page, dated by the newest freeze', async () => {
    h.costEditions = THREE
    h.costErrata = []
    const xml = await (await pagesGET()).text()
    expect(locs(xml).filter((u) => u.includes('hcmc-teacher-cost-pay-index'))).toEqual([SERIES])
    expect(lastmodOf(xml, SERIES)).toBe('2026-12-01T01:00:00.000Z')
  })

  it('an erratum to a superseded edition dates the series (the Dataset says it) — and submits no edition', async () => {
    h.costEditions = THREE
    h.costErrata = [{ edition: '2026-10', at: '2026-12-05T03:00:00.000Z', text: 'A corrected district name.' }]
    const xml = await (await pagesGET()).text()
    expect(locs(xml).filter((u) => u.includes('hcmc-teacher-cost-pay-index'))).toEqual([SERIES])
    expect(lastmodOf(xml, SERIES)).toBe('2026-12-05T03:00:00.000Z')
  })

  it('on eno.forum: none of it', async () => {
    h.services = true
    const urls = locs(await (await pagesGET()).text())
    expect(urls.filter((u) => u.includes('hcmc-teacher-cost-pay-index'))).toEqual([])
  })
})

describe('the school directory in the pages child (2026-10-04)', () => {
  it('submits /schools and every school page the index rule passes — a public review OR an open job — dated by what it lists', async () => {
    h.schools = [
      { slug: 'ila-vietnam', status: 'active', reviews: 1, jobs: 0, lastmod: new Date('2026-10-02T03:00:00Z') },
      { slug: 'vus', status: 'active', reviews: 2, jobs: 1, lastmod: new Date('2026-10-03T03:00:00Z') },
      // ⛔ Job-only: indexable on its page, and until 2026-10-20 never submitted (plan P1 item 17).
      { slug: 'rmit-university-vietnam', status: 'active', reviews: 0, jobs: 1, lastmod: new Date('2026-10-05T03:00:00Z') },
      { slug: 'no-reviews-yet', status: 'active', reviews: 0, jobs: 0, lastmod: null },
      { slug: 'hidden-school', status: 'hidden', reviews: 1, jobs: 1, lastmod: new Date('2026-10-04T03:00:00Z') },
    ]
    const { xml } = await buildPagesSitemap({ rentIndex: 'require' })
    expect(xml).toContain(`<loc>${HOST}/schools</loc><lastmod>2026-10-05`)
    expect(xml).toContain(`<loc>${HOST}/teachers/cover</loc></url>`) // the cover-lessons landing (2026-10-07)
    expect(xml).toContain(`<loc>${HOST}/schools/ila-vietnam</loc><lastmod>2026-10-02`)
    expect(xml).toContain(`<loc>${HOST}/schools/vus</loc>`)
    expect(xml).toContain(`<loc>${HOST}/schools/rmit-university-vietnam</loc><lastmod>2026-10-05`)
    expect(xml).not.toContain('/schools/no-reviews-yet')
    expect(xml).not.toContain('/schools/hidden-school')
    expect(xml).not.toContain('/schools/awards') // no year closed yet
  })

  it("submits each closed Teachers' Choice year, dated by its closing", async () => {
    h.awardYears = [{ year: 2026, lastmod: new Date('2026-12-31T17:10:00Z') }]
    const { xml } = await buildPagesSitemap({ rentIndex: 'require' })
    expect(xml).toContain(`<loc>${HOST}/schools/awards/2026</loc><lastmod>2026-12-31`)
  })

  it('a failed school read submits /schools alone and never fails the sitemap', async () => {
    h.failSchools = true
    const { xml } = await buildPagesSitemap({ rentIndex: 'require' })
    expect(xml).toContain(`<loc>${HOST}/schools</loc><xhtml:link `) // undated (the links follow the loc directly)
    expect(xml).not.toContain('/schools/')
  })

  it('is not submitted from eno.forum (its copy is a duplicate)', async () => {
    h.services = true
    h.schools = [{ slug: 'vus', status: 'active', reviews: 1, jobs: 1, lastmod: new Date('2026-10-03T03:00:00Z') }]
    const { xml } = await buildPagesSitemap({ rentIndex: 'require' })
    expect(xml).not.toContain('/schools')
  })
})

/**
 * ⛔ eno.forum HANDS THE TEACHER SURFACE TO eno.vn (owner decision 6, 2026-10-20; src/lib/teachers/surface.ts), so its
 * sitemaps submit no teacher page — a submitted URL that redirects is a Search Console error: not /c/teachers, not a
 * district page of it, not a profile, and not a storefront whose only own listing is a profile (a page with nothing of its
 * own left on the forum). eno.vn submits every one of them, as before. Measured 2026-10-20: www.eno.forum submitted
 * /c/teachers, all 112 live profiles and 111 profile-only storefronts.
 */
describe('the teacher surface: eno.vn submits it, eno.forum none of it', () => {
  const TEACHERS = Array.from({ length: 11 }, (_, i) => `teacher-${String(i).padStart(2, '0')}`)
  // A profile the search verdict lets into the sitemaps (30 words of About text) — the verdict is the next block's subject.
  const teacherProfile = { fullName: 'A Teacher', bio: Array.from({ length: 30 }, (_, i) => `w${i}`).join(' '), videoUrl: null, videoOnRequest: false, hideFromSearch: false }
  const fixtures = () => [
    // Eleven live profiles in one district (a district page at the floor), each its own handle-less person.
    ...TEACHERS.map((id, i) => row({ id, sellerId: `teacher-seller-${i}`, categoryId: 'cat-teachers', listingType: 'teacher', district: 'Quận 2', teacherProfile })),
    // A teacher who also sells something of their own, and a profile that is not public.
    row({ id: 'teacher-of-mixed', sellerId: 'mixed-seller', categoryId: 'cat-teachers', listingType: 'teacher', district: 'Quận 2', teacherProfile }),
    row({ id: 'mixed-dress', sellerId: 'mixed-seller' }),
    row({ id: 'teacher-hidden', sellerId: 'teacher-seller-11', categoryId: 'cat-teachers', listingType: 'teacher', status: 'hidden', teacherProfile }),
    row({ id: 'own-dress' }),
  ]
  const submitted = async () => {
    const index = (await sitemapIndexChildren()).locs
    const listings = (await Promise.all(index.filter((l) => l.includes('/listings-')).map(async (l) => locs(await (await child(l.split('/').pop()!)).text())))).flat()
    return { pages: locs((await buildPagesSitemap({ rentIndex: 'require' })).xml), listings }
  }
  const isTeacherUrl = (u: string) => isTeacherSurfacePath(new URL(u).pathname) || /\/(listings\/teacher-|sellers\/teacher-seller-)/.test(u)

  // The profile-only storefronts left on 2026-12-15 (A18): each is its one profile under another URL, and no page linked to 133 of them.
  it('eno.vn: /c/teachers, its district page and every live profile — and no storefront that only repeats one', async () => {
    h.rows = fixtures()
    const { pages, listings } = await submitted()
    expect(pages).toEqual(expect.arrayContaining([`${HOST}/c/teachers`, `${HOST}/c/teachers/d2`, `${HOST}/sellers/mixed-seller`]))
    for (let i = 0; i < 11; i++) expect(pages).not.toContain(`${HOST}/sellers/teacher-seller-${i}`)
    expect(listings).toEqual(expect.arrayContaining([...TEACHERS, 'teacher-of-mixed', 'mixed-dress', 'own-dress'].map((id) => `${HOST}/listings/${id}`)))
    expect(listings).not.toContain(`${HOST}/listings/teacher-hidden`)
  })

  it('⛔ eno.forum: no teacher URL at all — and exactly those leave: every other category, district, storefront and listing stays', async () => {
    h.rows = fixtures()
    const vn = await submitted()
    h.services = true
    const forum = await submitted()
    expect([...forum.pages, ...forum.listings].filter(isTeacherUrl)).toEqual([])
    // The teacher who also sells keeps a storefront: it still has a listing of its own on the forum.
    expect(forum.pages).toContain(`${HOST}/sellers/mixed-seller`)
    expect(forum.listings).toEqual(vn.listings.filter((u) => !isTeacherUrl(u)))
    // eno.forum pairs nothing (viPilotFor): eno.vn's `/vi` twins are the other difference, so the shelves compare plain.
    const isVi = (u: string) => /^\/vi(\/|$)/.test(new URL(u).pathname)
    expect(forum.pages.filter(isVi)).toEqual([])
    const shelves = (urls: string[]) => urls.filter((u) => /\/(c|sellers)\//.test(u) && !isVi(u))
    expect(shelves(forum.pages)).toEqual(shelves(vn.pages).filter((u) => !isTeacherUrl(u)))
  })

  it('the forum\'s home is still dated by a new profile: its shelf shows teachers, so /c/teachers leaves the loop, not the aggregate', async () => {
    const NEW = new Date('2026-10-19T00:00:00Z')
    h.rows = [...fixtures(), row({ id: 'teacher-newest', sellerId: 'teacher-seller-0', categoryId: 'cat-teachers', listingType: 'teacher', postedAt: NEW, updatedAt: NEW, teacherProfile })]
    h.services = true
    const xml = (await buildPagesSitemap({ rentIndex: 'require' })).xml
    expect(xml).toContain(`<loc>${HOST}/</loc><lastmod>${NEW.toISOString()}</lastmod>`)
    expect(xml).not.toContain(`${HOST}/c/teachers`)
  })
})

/**
 * ⛔ TEACHER PROFILES ONLY WHILE THEIR SEARCH VERDICT LETS THEM IN (owner decisions 7 and 14, 2026-10-20 —
 * src/lib/teachers/search-floor.ts, through submittedListingWhere): an About text of 30 words or more OR an intro video
 * the page plays — never a masked name, never once the teacher hid the profile from search engines, never a listing
 * without its profile. Exactly the profiles whose page answers `noindex`; the index's count and every child agree, and a
 * teacher-only storefront follows its profile out of pages.xml.
 */
describe('teacher profiles in the sitemaps (the search verdict)', () => {
  const thirty = Array.from({ length: 30 }, (_, i) => `w${i}`).join(' ')
  const profile = (over: Partial<NonNullable<Row['teacherProfile']>> = {}) =>
    ({ fullName: 'Jane Doe', bio: thirty, videoUrl: null, videoOnRequest: false, hideFromSearch: false, ...over })
  const teacherRow = (id: string, tp: Row['teacherProfile'], over: Partial<Row> = {}) =>
    row({ id, listingType: 'teacher', categoryId: 'cat-services', sellerId: 'own-seller', teacherProfile: tp, video: null, ...over })

  it('the listing child submits a profile over the floor, or with a video it plays — and none of the rest', async () => {
    h.rows = [
      row({ id: 'own-item', sellerId: 'old-shop' }),
      teacherRow('t-words', profile()),
      teacherRow('t-video', profile({ bio: '', videoUrl: 'https://x/v.mp4' })),
      teacherRow('t-listing-video', profile({ bio: '' }), { video: 'https://x/l.mp4' }),
      teacherRow('t-thin', profile({ bio: thirty.split(' ').slice(0, 29).join(' ') })),
      teacherRow('t-private', profile({ bio: '', videoUrl: 'https://x/v.mp4', videoOnRequest: true })),
      teacherRow('t-masked', profile({ fullName: 'nn***', videoUrl: 'https://x/v.mp4' })),
      teacherRow('t-hidden', profile({ hideFromSearch: true, videoUrl: 'https://x/v.mp4' })),
      teacherRow('t-broken', null, { video: 'https://x/l.mp4' }),
      // A teacher row that is not live is out on the old rules, verdict or not.
      teacherRow('t-paused', profile(), { status: 'hidden' }),
    ]
    expect(locs(await (await child('listings-0.xml')).text()).map((u) => u.split('/').pop())).toEqual(['own-item', 't-listing-video', 't-video', 't-words'])
  })

  it('the index counts with the SAME predicate: a profile under the floor fills no child', async () => {
    const own = Array.from({ length: LISTINGS_PER_SITEMAP }, (_, i) => row({ id: `own-${String(i).padStart(6, '0')}` }))
    h.rows = [...own, teacherRow('t-thin', profile({ bio: 'Hi.' }))]
    // One child's worth counted, and the thin profile is in no file
    expect((await sitemapIndexChildren()).locs).not.toContain(`${HOST}/sitemaps/listings-1.xml`)
    const flat = await (await indexGET()).text()
    expect(flat).toMatch(/<urlset /)
    expect(flat).not.toContain('/listings/t-thin')
    h.rows = [...own, teacherRow('t-words', profile())]
    expect((await sitemapIndexChildren()).locs).toContain(`${HOST}/sitemaps/listings-1.xml`)
  }, 60_000)

  it('a teacher-only storefront is never submitted: it repeats its profile, which is (A18, 2026-12-15)', async () => {
    for (const tp of [profile(), profile({ bio: '' }), profile({ hideFromSearch: true }), profile({ fullName: 'ab***' })]) {
      h.rows = [teacherRow('t-1', tp)]
      expect(locs(await (await pagesGET()).text()), JSON.stringify(tp)).not.toContain(`${HOST}/sellers/own-seller`)
    }
    // A seller with a listing of its own beside the profile keeps its storefront — under the floor or HIDDEN alike: the page
    // is about its stock and keeps its robots tag (review round 2), so the sitemap keeps asking for it. Only the profile
    // URL itself leaves.
    for (const tp of [profile({ bio: '' }), profile({ hideFromSearch: true })]) {
      h.rows = [teacherRow('t-1', tp), row({ id: 'own-item', sellerId: 'own-seller' })]
      expect(locs(await (await pagesGET()).text()), JSON.stringify(tp)).toContain(`${HOST}/sellers/own-seller`)
      expect(locs(await (await child('listings-0.xml')).text())).toEqual([`${HOST}/listings/own-item`])
    }
  })

  it('the IndexNow collector sees what the children list: a profile left out is never pinged as present', async () => {
    h.rows = [row({ id: 'own-item' }), teacherRow('t-hidden', profile({ hideFromSearch: true })), teacherRow('t-words', profile())]
    const { urls } = await collectSitemaps()
    expect(urls.has(`${HOST}/listings/t-words`)).toBe(true)
    expect(urls.has(`${HOST}/listings/t-hidden`)).toBe(false)
  })
})

/**
 * ⛔ THE `/vi` TWINS (phase 1 of the Vietnamese URLs, owner 2026-11-19 — src/lib/sitemap.ts `langUrlEntries`). A submitted
 * category, category × district, help or school page is a PAIR: its plain `<url>` and its `/vi` `<url>`, the same lastmod,
 * the same three `xhtml:link` alternates. Exactly the pages `hasViTwin` pairs in the head, home aside (pilot V-c) — and
 * never a listing, a storefront, a guide, any other page, or anything on eno.forum.
 */
describe('the /vi twins in the sitemaps (phase 1, 2026-11-19)', () => {
  const many = (n: number, prefix: string, over: Partial<Row>) => Array.from({ length: n }, (_, i) => row({ id: `${prefix}-${i}`, ...over }))
  type Entry = { loc: string; lastmod: string | null; links: Record<string, string> }
  const entries = (xml: string): Entry[] => [...xml.matchAll(/<url>([\s\S]*?)<\/url>/g)].map((m) => ({
    loc: /<loc>([^<]+)<\/loc>/.exec(m[1])![1],
    lastmod: /<lastmod>([^<]+)<\/lastmod>/.exec(m[1])?.[1] ?? null,
    links: Object.fromEntries([...m[1].matchAll(/<xhtml:link rel="alternate" hreflang="([^"]+)" href="([^"]+)"\/>/g)].map((l) => [l[1], l[2]])),
  }))
  const path = (u: string) => new URL(u).pathname
  const isVi = (u: string) => /^\/vi(\/|$)/.test(path(u))
  const seed = () => {
    h.rows = [
      ...many(10, 'fash', { sellerId: 'old-shop', categoryId: 'cat-fashion', district: 'Quận 1' }),
      row({ id: 'sub-1', sellerId: 'sub-shop', categoryId: 'cat-electronics' }),
      row({ id: 'own-1', categoryId: 'cat-electronics' }),
    ]
    h.help = [{ id: 'how-to-post', editedAt: null, createdAt: new Date('2026-07-21T00:00:00Z'), updatedAt: new Date('2026-09-29T00:00:00Z') }]
    h.schools = [{ slug: 'ila-vietnam', status: 'active', reviews: 1, jobs: 0, lastmod: new Date('2026-10-02T03:00:00Z') }]
    h.awardYears = [{ year: 2026, lastmod: new Date('2026-12-31T17:10:00Z') }]
  }

  it('declares the xhtml namespace on every urlset: the pages child, the flat /sitemap.xml and a listing child', async () => {
    seed()
    for (const xml of [await (await pagesGET()).text(), await (await indexGET()).text(), await (await child('listings-0.xml')).text()]) {
      expect(xml).toMatch(/<urlset xmlns="http:\/\/www\.sitemaps\.org\/schemas\/sitemap\/0\.9" xmlns:xhtml="http:\/\/www\.w3\.org\/1999\/xhtml">/)
    }
  })

  it('pairs every submitted family page — plain and /vi, the same lastmod, the same en / vi-VN / x-default links', async () => {
    seed()
    const all = entries(await (await pagesGET()).text())
    const byLoc = new Map(all.map((e) => [e.loc, e]))
    const combo = all.map((e) => e.loc).find((u) => u.startsWith(`${HOST}/c/fashion-beauty/`))
    expect(combo, 'the fixture submits one fashion district page').toBeDefined()
    const want = ['/c/fashion-beauty', '/c/electronics', path(combo!), '/help', '/help/how-to-post', '/schools', '/schools/ila-vietnam', '/schools/awards/2026']
    for (const p of want) {
      const plain = byLoc.get(`${HOST}${p}`)
      const vi = byLoc.get(`${HOST}/vi${p}`)
      expect(plain, p).toBeDefined()
      expect(vi, `/vi${p}`).toBeDefined()
      const links = { en: `${HOST}${p}`, 'vi-VN': `${HOST}/vi${p}`, 'x-default': `${HOST}${p}` }
      expect(plain!.links, p).toEqual(links)
      expect(vi!.links, `/vi${p}`).toEqual(links)
      expect(vi!.lastmod, `/vi${p}`).toBe(plain!.lastmod)
    }
    expect(byLoc.get(`${HOST}/help/how-to-post`)!.lastmod).toBe('2026-07-21T00:00:00.000Z')
    expect(byLoc.get(`${HOST}/vi/schools/awards/2026`)!.lastmod).toBe('2026-12-31T17:10:00.000Z')
    // Each loc once: the pair is two entries, never a duplicate.
    expect(new Set(all.map((e) => e.loc)).size).toBe(all.length)
  })

  it('pairs EXACTLY what hasViTwin pairs (the head\'s rule), home aside — never a listing, storefront, guide or other page', async () => {
    seed()
    const pagesXml = await (await pagesGET()).text()
    const flat = entries(await (await indexGET()).text())
    const all = entries(pagesXml)
    const plain = all.filter((e) => !isVi(e.loc))
    for (const e of plain) {
      const p = path(e.loc)
      const twin = p !== '/' && new URL(e.loc).host === 'eno.vn' && hasViTwin(p, VI_PILOT_MARKETPLACE)
      expect(Object.keys(e.links).length > 0, p).toBe(twin)
      expect(all.some((x) => x.loc === `${HOST}/vi${p}`), `/vi${p}`).toBe(twin)
    }
    // Every /vi entry is the twin of a submitted plain entry.
    for (const e of all.filter((x) => isVi(x.loc))) expect(e.links.en && all.some((x) => x.loc === e.links.en), e.loc).toBe(true)
    const vis = all.filter((e) => isVi(e.loc)).map((e) => path(e.loc))
    expect(vis).not.toContain('/vi') // pilot V-c: the home page's twin is not submitted
    // …and the rent tools (2026-11-23), each a family path of its own, and the tools hub (generated tools sit under it).
    for (const p of vis) expect(p, p).toMatch(new RegExp(`^/vi/(c|help|schools|hcmc-rent-index|robusta-coffee-price-vietnam|how-we-make-guides|tools|${RENT_TOOL_SLUGS.join('|')})(/|$)`))
    expect(vis).toContain('/vi/tools')
    for (const s of RENT_TOOL_SLUGS) expect(vis, s).toContain(`/vi/${s}`)
    expect(vis.some((p) => /^\/vi\/(listings|sellers|teachers|about|developers|guide)(\/|$)/.test(p))).toBe(false)
    expect(all.find((e) => e.loc === `${HOST}/teachers/cover`)?.links).toEqual({})
    expect(all.find((e) => e.loc === `${HOST}/about`)?.links).toEqual({})
    expect(all.find((e) => e.loc === `${HOST}/old_shop`)?.links).toEqual({})
    // The flat /sitemap.xml carries the same pairs, and its listing entries stay single.
    expect(flat.filter((e) => isVi(e.loc)).map((e) => e.loc)).toEqual(all.filter((e) => isVi(e.loc)).map((e) => e.loc))
    for (const e of flat.filter((x) => path(x.loc).startsWith('/listings/'))) expect(e.links).toEqual({})
    expect(flat.some((e) => path(e.loc).startsWith('/listings/'))).toBe(true)
  })

  it('a listing is one address per language it has words in, by the page head\'s rule; its hreflang is on the page, not here (2026-12-27)', async () => {
    const words = { titleVi: 'iPhone 13 cũ', description: 'Used iPhone 13.', descriptionVi: 'Máy đã qua sử dụng, được kiểm tra kỹ trước khi giao. '.repeat(6) }
    h.rows = [row({ id: 'own-a' }), { ...row({ id: 'own-b' }), ...words }, { ...row({ id: 'own-c' }), ...words, descriptionVi: 'Máy cũ.' }]
    h.listingLangs = { 'own-b': ['ko'], 'own-c': ['ja', 'ru'] }
    h.folderLists = (await vi.importActual<typeof import('@/lib/lang-pinned')>('@/lib/lang-pinned')).VI_PILOT_MARKETPLACE
    const got = entries(await (await child('listings-0.xml')).text())
    expect(got.map((e) => e.loc)).toEqual(['/listings/own-a', '/listings/own-b', '/vi/listings/own-b', '/ko/listings/own-b', '/listings/own-c', '/ru/listings/own-c', '/ja/listings/own-c'].map((p) => `${HOST}${p}`))
    for (const e of got) expect(e.links).toEqual({})
    h.services = true
    expect(locs(await (await child('listings-0.xml')).text())).toEqual([`${HOST}/listings/own-a`, `${HOST}/listings/own-b`, `${HOST}/listings/own-c`])
  })

  it('⛔ eno.forum pairs nothing: no /vi loc and no xhtml:link, in any of its sitemaps', async () => {
    seed()
    h.services = true
    expect(sitemapViLists().families).toEqual([])
    for (const xml of [await (await pagesGET()).text(), await (await indexGET()).text()]) {
      expect(entries(xml).filter((e) => isVi(e.loc))).toEqual([])
      expect(xml).not.toContain('<xhtml:link')
      expect(xml).toContain(`<loc>${HOST}/help</loc></url>`)
    }
  })

  it('langUrlEntries: one entry off the families, a pair on them, one again once a family is retired (rollback V-R)', () => {
    const one = (p: string, lists = VI_PILOT_MARKETPLACE) => langUrlEntries(HOST, p, '<lastmod>2026-01-01</lastmod>', lists)
    expect(one('/about')).toEqual([`  <url><loc>${HOST}/about</loc><lastmod>2026-01-01</lastmod></url>\n`])
    const links = `<xhtml:link rel="alternate" hreflang="en" href="${HOST}/c/rentals"/><xhtml:link rel="alternate" hreflang="vi-VN" href="${HOST}/vi/c/rentals"/><xhtml:link rel="alternate" hreflang="x-default" href="${HOST}/c/rentals"/>`
    expect(one('/c/rentals')).toEqual([
      `  <url><loc>${HOST}/c/rentals</loc><lastmod>2026-01-01</lastmod>${links}</url>\n`,
      `  <url><loc>${HOST}/vi/c/rentals</loc><lastmod>2026-01-01</lastmod>${links}</url>\n`,
    ])
    // App and form pages, listings and sellers never pair, whatever block called it.
    for (const p of ['/schools/suggest', '/schools/ila-vietnam/review', '/listings/abc', '/sellers/abc', '/c/rentals/d7/x', '/help/a/edit', '/c']) {
      expect(one(p), p).toHaveLength(1)
    }
    const retired = { ...VI_PILOT_MARKETPLACE, families: [], retiredFamilies: VI_PILOT_MARKETPLACE.families }
    expect(one('/c/rentals', retired)).toHaveLength(1)
    expect(one('/c/rentals', { live: [], retired: [] })).toHaveLength(1)
  })
})

/**
 * ⛔ /sitemaps/vi.xml (2026-11-27, for Cốc Cốc): EXACTLY THE ENTRIES OF pages.xml WHOSE URL RENDERS VIETNAMESE FOR EVERYONE —
 * the proxy's own resolver (`pinnedVariant`) decides, and every line is pages.xml's own, byte for byte. Never a URL of its
 * own: no page it lists can answer noindex, 404 or a redirect unless pages.xml's would.
 */
describe('/sitemaps/vi.xml: the Vietnamese pages of pages.xml', () => {
  const many = (n: number, prefix: string, over: Partial<Row>) => Array.from({ length: n }, (_, i) => row({ id: `${prefix}-${i}`, ...over }))
  const urlEntries = (xml: string) => [...xml.matchAll(/ {2}<url>[\s\S]*?<\/url>\n/g)].map((m) => m[0])
  const path = (u: string) => new URL(u).pathname
  const seed = () => {
    h.rows = [
      ...many(10, 'fash', { sellerId: 'old-shop', categoryId: 'cat-fashion', district: 'Quận 1' }),
      row({ id: 'sub-1', sellerId: 'sub-shop', categoryId: 'cat-electronics' }),
      row({ id: 'own-1', categoryId: 'cat-electronics' }),
    ]
    h.help = [{ id: 'how-to-post', editedAt: null, createdAt: new Date('2026-07-21T00:00:00Z'), updatedAt: new Date('2026-09-29T00:00:00Z') }]
    h.schools = [{ slug: 'ila-vietnam', status: 'active', reviews: 1, jobs: 0, lastmod: new Date('2026-10-02T03:00:00Z') }]
    h.modelPages = [{ slug: 'apple-iphone-13', lastmod: new Date('2026-11-10T00:00:00Z') }]
  }

  it('holds exactly the pages.xml entries that render Vietnamese for everyone, byte for byte and in order', async () => {
    seed()
    const pages = urlEntries(await (await pagesGET()).text())
    const res = await viGET()
    expect(res.headers.get('content-type')).toContain('application/xml')
    const xml = await res.text()
    expect(xml).toMatch(/^<\?xml[^>]*\?>\s*<urlset xmlns="http:\/\/www\.sitemaps\.org\/schemas\/sitemap\/0\.9" xmlns:xhtml="http:\/\/www\.w3\.org\/1999\/xhtml">/)
    const vi = urlEntries(xml)
    expect(vi).toEqual(pages.filter((e) => pinnedVariant(path(locs(e)[0]), VI_PILOT_MARKETPLACE) === 'vi'))
    expect(vi.length).toBeGreaterThan(10)
    for (const e of vi) expect(pages, e).toContain(e)
  })

  it('names the /vi twins, the Vietnamese guides, /gia and its pages — and no English or negotiating URL', async () => {
    seed()
    const got = locs(await (await viGET()).text()).map(path)
    const combo = got.find((p) => p.startsWith('/vi/c/fashion-beauty/'))
    expect(combo, 'the fixture submits one fashion district page').toBeDefined()
    for (const p of ['/vi/c/fashion-beauty', '/vi/c/electronics', '/vi/help', '/vi/help/how-to-post', '/vi/schools', '/vi/schools/ila-vietnam', '/vi/hcmc-rent-index', '/vi/tools', '/gia', '/gia/apple-iphone-13']) {
      expect(got, p).toContain(p)
    }
    // Every Vietnamese registry guide pages.xml submits (phone guides, marketplace guides, the vehicle hubs).
    const pagesLocs = locs(await (await pagesGET()).text()).map(path)
    const viGuides = Object.entries(FIXED_LANG).filter(([, v]) => v.lang === 'vi').map(([slug]) => `/${slug}`)
    expect(viGuides.filter((g) => pagesLocs.includes(g)).length).toBeGreaterThan(20)
    for (const g of viGuides.filter((x) => pagesLocs.includes(x))) expect(got, g).toContain(g)
    for (const p of got) expect(pinnedVariant(p, VI_PILOT_MARKETPLACE), p).toBe('vi')
    // Not the home page or its /vi twin (V-c keeps /vi out of pages.xml), no English address, no negotiating plain URL.
    for (const p of ['/', '/vi', '/price', '/price/apple-iphone-13', '/c/fashion-beauty', '/help', '/schools', '/about', '/old_shop', '/guides', '/secondhand-furniture-ho-chi-minh-city']) {
      expect(got, p).not.toContain(p)
    }
    expect(got.some((p) => p.startsWith('/listings/'))).toBe(false)
    expect(new Set(got).size).toBe(got.length)
  })

  it('keeps each /vi twin\'s alternates and lastmod as pages.xml wrote them', async () => {
    seed()
    const xml = await (await viGET()).text()
    const links = `<xhtml:link rel="alternate" hreflang="en" href="${HOST}/help/how-to-post"/><xhtml:link rel="alternate" hreflang="vi-VN" href="${HOST}/vi/help/how-to-post"/><xhtml:link rel="alternate" hreflang="x-default" href="${HOST}/help/how-to-post"/>`
    expect(xml).toContain(`  <url><loc>${HOST}/vi/help/how-to-post</loc><lastmod>2026-07-21T00:00:00.000Z</lastmod>${links}</url>\n`)
    expect(xml).toContain(`  <url><loc>${HOST}/gia/apple-iphone-13</loc><lastmod>2026-11-10T00:00:00.000Z</lastmod></url>\n`)
  })

  it('no hub without a model page to list (it 404s then)', async () => {
    seed()
    h.modelPages = []
    expect(locs(await (await viGET()).text()).map(path).filter((p) => /^\/gia(\/|$)/.test(p))).toEqual([])
  })

  it('⛔ rethrows like pages.xml: an unknown rent snapshot or a failed read keeps the last good copy, never a partial file', async () => {
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {})
    seed()
    h.rent = { known: false }
    await expect(viGET()).rejects.toThrow(RentIndexUnavailable)
    h.rent = snap()
    h.failModelPages = true
    await expect(viGET()).rejects.toThrow(/model pages read failed/)
    quiet.mockRestore()
  })

  it('on eno.forum (no /vi twins) only the pinned Vietnamese addresses qualify', async () => {
    seed()
    h.services = true
    const got = locs(await (await viGET()).text()).map(path)
    expect(got.some((p) => /^\/vi(\/|$)/.test(p))).toBe(false)
    expect(got).toContain('/gia/apple-iphone-13')
    expect(got).toContain('/mua-iphone-o-dau-uy-tin')
  })

  it('drops an entry on another host or with no parseable <loc>', () => {
    const e = (loc: string) => `  <url><loc>${loc}</loc></url>\n`
    expect(viSitemapEntries([e(`${HOST}/gia/x`), e('https://subshop.eno.vn/gia/x'), e('not a url'), '  <url></url>\n'], HOST, VI_PILOT_MARKETPLACE))
      .toEqual([e(`${HOST}/gia/x`)])
  })

  it('is not a child of /sitemap.xml, so the IndexNow cron never reads it', async () => {
    seed()
    expect((await sitemapIndexChildren()).locs.some((l) => l.endsWith('/vi.xml'))).toBe(false)
    expect((await collectSitemaps()).children.map((c) => c.path)).not.toContain('/sitemaps/vi.xml')
    expect(parseListingSitemapFile('vi.xml')).toBeNull()
  })
})

/**
 * ⛔ THE ENGLISH PHONE GUIDES' FOLDER COPIES (step 2 of the phone-guides plan, 2026-12-15): submitted exactly while their translation is
 * complete, like a library guide's (articleFolderEntries). Shipped dark; since the carry of 2026-12-16 (step 5) the committed translations,
 * all complete, are submitted, and with every folder live the plain entries are byte for byte what they are with none.
 */
describe('the English phone guides\' folder copies in pages.xml', () => {
  const real = () => vi.importActual<typeof import('@/lib/lang-pinned')>('@/lib/lang-pinned')
  const phoneLines = (xml: string) => xml.split('\n').filter((l) => PHONE_GUIDE_PATHS.some((p) => l.includes(`/${p}</loc>`)))

  it('as shipped, every folder live: a phone-guide folder URL exactly where its translation is committed, and the plain entries exactly as with no folder', async () => {
    const lp = await real()
    const off = await (await pagesGET()).text()
    h.folderLists = lp.VI_PILOT_MARKETPLACE
    const on = await (await pagesGET()).text()
    expect(lp.VI_PILOT_MARKETPLACE.folders).toEqual(lp.LIVE_FOLDERS)
    expect(on).toContain(`<loc>${HOST}/ru/guides</loc>`) // the folders are on: the library's hub has its copies…
    // …in the folders Google may index only (lang-pinned.ts INDEXED_FOLDERS): every one since 2026-12-27.
    expect(on).toContain(`${HOST}/tr/`)
    for (const f of lp.LIVE_FOLDERS) expect(on.includes(`<loc>${HOST}/${lp.folderOf(f)}</loc>`), f).toBe(lp.INDEXED_FOLDERS.includes(f))
    const inFolder = (l: string) => /\/[a-z-]+\/[a-z0-9-]+<\/loc>/.test(l.replace(HOST, ''))
    expect(phoneLines(off)).toHaveLength(PHONE_GUIDE_PATHS.length)
    expect(phoneLines(on).filter((l) => !inFolder(l))).toEqual(phoneLines(off))
    let live = 0
    for (const f of lp.LIVE_FOLDERS) for (const p of PHONE_GUIDE_PATHS) {
      const has = lp.INDEXED_FOLDERS.includes(f) && existsSync(`src/content/i18n/${f}/phone-guides/${p}.json`)
      if (has) live++
      expect(on.includes(`${HOST}/${lp.folderOf(f)}/${p}<`), `${f} ${p}`).toBe(has)
    }
    expect(live).toBeGreaterThan(0)
    expect(phoneLines(on)).toHaveLength(PHONE_GUIDE_PATHS.length + live)
  })

  it('a complete translation submits its copy right after the English page, dated as it; an incomplete one, a noindex folder\'s, and a Vietnamese pair, nothing', async () => {
    const lp = await real()
    // Injected, whatever is committed: every phone guide missing in every folder, but the Russian and the Turkish VAT guide. Russian is
    // a folder Google may index; Turkish is live but not in this list, so its complete copy is noindex and unlisted.
    const missing = lp.VI_PILOT_MARKETPLACE.folderMissing ?? {}
    const dark = PHONE_GUIDE_PATHS.map((p) => `/${p}`)
    const lists = Object.fromEntries(lp.LIVE_FOLDERS.map((f) => [f, [...(missing[f] ?? []), ...dark].filter((p) => (f !== 'ru' && f !== 'tr') || p !== '/vat-refund-phone-vietnam')]))
    h.folderLists = { ...lp.VI_PILOT_MARKETPLACE, folderMissing: lists, indexedFolders: ['ru'] }
    const xml = await (await pagesGET()).text()
    const d = guideDates('vat-refund-phone-vietnam')
    const lm = `<lastmod>${d.updated ?? d.published}</lastmod>`
    expect(xml).toContain(`  <url><loc>${HOST}/vat-refund-phone-vietnam</loc>${lm}</url>\n  <url><loc>${HOST}/ru/vat-refund-phone-vietnam</loc>${lm}</url>\n`)
    expect(phoneLines(xml).filter((l) => /\/[a-z-]+\/[a-z0-9-]+<\/loc>/.test(l.replace(HOST, '')))).toEqual([`  <url><loc>${HOST}/ru/vat-refund-phone-vietnam</loc>${lm}</url>`])
    expect(xml).not.toContain(`${HOST}/tr/vat-refund-phone-vietnam<`)
    expect(xml).not.toContain(`${HOST}/ja/vat-refund-phone-vietnam<`)
    // ru.xml takes it (the folder file filters pages.xml's own entries); tr.xml (noindex) and ja.xml (incomplete) do not.
    const { folderSitemapEntries } = await import('@/app/sitemaps/[file]/folder')
    const { entries } = await buildPagesSitemap({ rentIndex: 'require' })
    expect(folderSitemapEntries(entries, 'ru', HOST, h.folderLists).filter((e) => phoneLines(e).length)).toEqual([`  <url><loc>${HOST}/ru/vat-refund-phone-vietnam</loc>${lm}</url>\n`])
    expect(folderSitemapEntries(entries, 'tr', HOST, h.folderLists).filter((e) => phoneLines(e).length)).toEqual([])
    expect(folderSitemapEntries(entries, 'ja', HOST, h.folderLists).filter((e) => phoneLines(e).length)).toEqual([])
  })
})
