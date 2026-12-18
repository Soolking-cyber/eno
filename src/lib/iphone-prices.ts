import 'server-only'
import { vnIsoDay } from '@/lib/calendar-day'
import { DATA_LICENCE_URL } from '@/lib/data-licence'
import { csvField } from '@/lib/rent-index'
import { loadModelBand, modelPageIndex, modelPagePath, submittableModelPages } from '@/lib/model-pages'

/**
 * ── iPHONE ASKING PRICES ON ENO.VN (owner, 2026-12-11: "3 ok" — cite boxes and CSVs on the used-iPhone page) ─────────────────────
 * One row per iPhone model page that eno.vn submits (src/lib/model-pages.ts submittableModelPages: the band claims a market, with
 * enough of our own rows), with the figures that page prints: the typical asking price (the middle half, P25–P75), how many live
 * listings and how many different sellers. Shown on /buying-a-used-iphone-vietnam (the dataset's home, with its cite box) and
 * /best-place-to-buy-iphone-vietnam, and served as /iphone-prices-vietnam.csv.
 *
 * ⛔ ASKING PRICES OF LIVE LISTINGS, ALL CONDITIONS AND STORAGE SIZES — the model pages' one band (owner, 2026-11-17), never "used
 * prices" or "what phones sell for". Every caption says so. The iPhone 18 models and the Duo have hand-written pages
 * (/iphone-18-vietnam) and no model page, so they are not here.
 * ⛔ ONE SNAPSHOT FOR THE PAGES AND THE FILE: computed once an hour per process and shared in flight (the model index's own
 * pattern), so the CSV never disagrees with the table it was downloaded beside. A failed read is never kept.
 */
export type IphonePriceRow = { slug: string; name: string; n: number; sellers: number; p25: number; p75: number }
export type IphonePrices = { rows: IphonePriceRow[]; computedAt: string }

export const IPHONE_PRICES_HOME = '/buying-a-used-iphone-vietnam'
export const IPHONE_PRICES_CSV = '/iphone-prices-vietnam.csv'
export const IPHONE_PRICES_NAME = 'iPhone Asking Prices in Vietnam'

/**
 * The Dataset JSON-LD of /buying-a-used-iphone-vietnam, the list's home (moved here from the page so it can be tested; a page
 * module may export only what Next.js allows). `url` is the page's own address.
 * ⚠️ `temporalCoverage` IS THE DAY OF THE HOURLY SNAPSHOT, in Ho Chi Minh City time — the asking prices live that day, never a
 * range of posting dates (the rent index's rule). NO `version`: this list has no versioned rules to name, and the snapshot's
 * time is already `dateModified`. A time that does not parse leaves the coverage out rather than throwing.
 */
export function iphonePricesDataset(prices: IphonePrices, site: { origin: string; url: string; siteName: string }): Record<string, unknown> {
  const at = Date.parse(prices.computedAt)
  return {
    '@context': 'https://schema.org',
    '@type': 'Dataset',
    name: IPHONE_PRICES_NAME,
    description:
      `The typical asking price (25th to 75th percentile) in Vietnamese đồng of each iPhone model with enough live listings on ${site.siteName}, new and used together and every storage size, with the number of listings and of different sellers; computed hourly. A model is published only with at least 5 listings from at least 3 sellers. Asking prices, not sale prices.`,
    url: site.url,
    creator: { '@type': 'Organization', name: site.siteName, url: site.origin },
    license: DATA_LICENCE_URL,
    usageInfo: `${site.url}#cite`,
    isAccessibleForFree: true,
    dateModified: prices.computedAt,
    ...(Number.isFinite(at) ? { temporalCoverage: vnIsoDay(new Date(at)) } : {}),
    spatialCoverage: { '@type': 'Place', name: 'Vietnam' },
    distribution: [{ '@type': 'DataDownload', encodingFormat: 'text/csv', contentUrl: `${site.origin}${IPHONE_PRICES_CSV}` }],
  }
}

const TTL_MS = 3_600_000
let memo: { at: number; value: Promise<IphonePrices> } | null = null

/** Newest first, then the line-up's own order: "Apple iPhone 16 Pro Max" is generation 16, tier "pro max". */
const parts = (name: string) => { const m = name.match(/iPhone (\d+)(.*)$/i); return { gen: m ? Number(m[1]) : 0, rest: (m?.[2] ?? '').trim().toLowerCase() } }
const TIER: Record<string, number> = { 'pro max': 0, pro: 1, plus: 2, air: 3, '': 4, mini: 5, e: 6 }

export function sortIphoneRows(rows: IphonePriceRow[]): IphonePriceRow[] {
  return [...rows].sort((a, b) => {
    const [x, y] = [parts(a.name), parts(b.name)]
    return y.gen - x.gen || (TIER[x.rest] ?? 7) - (TIER[y.rest] ?? 7) || a.name.localeCompare(b.name, 'en')
  })
}

async function compute(now: Date): Promise<IphonePrices> {
  const [index, pages] = await Promise.all([modelPageIndex(), submittableModelPages()])
  const entries = pages
    .map((p) => index.bySlug.get(p.slug))
    .filter((e): e is NonNullable<typeof e> => !!e && e.brandSlug === 'apple' && e.subcategorySlug === 'phones-tablets' && /^iphone\b/i.test(e.model))
  const rows: IphonePriceRow[] = []
  // One query each, in turn: ten small reads, never ten at once against a 20-connection pool.
  for (const e of entries) {
    const band = await loadModelBand(e)
    if (band?.claim) rows.push({ slug: e.slug, name: e.name, n: band.n, sellers: band.sellers, p25: band.p25, p75: band.p75 })
  }
  return { rows: sortIphoneRows(rows), computedAt: now.toISOString() }
}

/** The snapshot, at most an hour old. */
export function loadIphonePrices(now = new Date()): Promise<IphonePrices> {
  if (memo && now.getTime() - memo.at < TTL_MS) return memo.value
  const value = compute(now)
  const entry = { at: now.getTime(), value }
  memo = entry
  value.catch(() => { if (memo === entry) memo = null })
  return value
}

/** Test seam. */
export function __resetIphonePrices() {
  memo = null
}

export const IPHONE_CSV_COLUMNS = ['computed_utc', 'model', 'listings', 'sellers', 'typical_asking_low_vnd', 'typical_asking_high_vnd', 'page_url'] as const

export function iphonePricesCsv(p: IphonePrices, origin = 'https://eno.vn'): string {
  const lines = [IPHONE_CSV_COLUMNS.join(',')]
  for (const r of p.rows) lines.push([p.computedAt, r.name, r.n, r.sellers, r.p25, r.p75, `${origin}${modelPagePath(r.slug, 'en')}`].map(csvField).join(','))
  return lines.join('\r\n') + '\r\n'
}
