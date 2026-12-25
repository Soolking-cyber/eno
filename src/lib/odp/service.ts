import { SEARCH_TOOLS_BY_NAME, SearchToolError } from '@/app/api/mcp/search/tools'
import { OAUTH_ISSUER } from '@/lib/api/oauth'
import { BANK_PERIOD } from '@/lib/ads/bank-periods'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'

/**
 * ── OFFERING DISCOVERY PROTOCOL (ODP 1.0, draft-kavian-offering-discovery-protocol-01) — eno.vn as a Service ──
 * Owner 2026-11-29: "https://directory.inflowpay.ai/publish/ help to submit". The InFlow B2AI Directory admits a Service whose
 * Service Document (GET /.well-known/odp, `application/odp+json`, no auth) advertises `list-offerings` and `get-offering`.
 *
 * DISCOVERY ONLY, READ ONLY. Two operations, both `not-required` auth, no `protocols` block: eno.vn's buyers pay sellers
 * directly, and the one thing eno.vn sells — an ad — is bought signed in (x402 with an eno.vn token, or VietQR on the
 * dashboard), which is not ODP's AEP enrollment, so no payment protocol is advertised that ODP would read as open.
 * Offerings: eno.vn's own ad offering (`eno-ads`, first on page one) and goods for sale, read through the MCP search
 * server's tools (src/app/api/mcp/search/tools.ts) — the site's own feed and listing rule: live, verified, edition-scoped
 * (eno's desk never shows), teachers out, contact details stripped from seller text. Never copied here.
 * Paging: an opaque `next` link (base64url offset, ≤ the MCP search's offset cap 200), valid as long as the catalog is.
 */
export const ODP_VERSION = '1.0'
export const ODP_MEDIA = 'application/odp+json'
export const ODP_BASE = '/api/odp/'
const ORIGIN = OAUTH_ISSUER
const LIMIT_DEFAULT = 20
const LIMIT_MAX = 100
const SEARCH_PAGE_MAX = 20 // the MCP search's own page cap
/** At most this many rows a page, whatever `limit` asks (1..100 is accepted, as ODP requires; a page may hold fewer and
 *  carry `next`): two search reads per request at most, so the per-address limit bounds the reads it causes. */
const PAGE_ROWS_MAX = 2 * SEARCH_PAGE_MAX
const OFFSET_MAX = 200
export const AD_OFFERING_ID = 'eno-ads'
const ID_RE = /^[A-Za-z0-9._~-]{1,128}$/

type Json = Record<string, unknown>

/** The Service Document (service-document.schema.json). */
export function serviceDocument(): Json {
  return {
    odp_version: ODP_VERSION,
    name: 'eno.vn',
    description:
      'Vietnam\'s marketplace for expats and locals, in English and Vietnamese: phones, laptops, furniture and other goods for sale from partner shops and private sellers, plus rentals, vehicles, services and jobs. Offerings here are goods for sale, priced in Vietnamese đồng; buyers contact and pay the seller directly on eno.vn. eno.vn\'s own offering is an ad that puts a listing among its sponsored results.',
    language: 'en',
    localizations: ['en'],
    keywords: ['marketplace', 'Vietnam', 'Ho Chi Minh City', 'second-hand', 'phones', 'laptops', 'furniture', 'expats', 'classifieds'],
    branding: {
      icon: { src: '/icon-512.png', type: 'image/png' },
      logo: { src: '/logo.svg', type: 'image/svg+xml' },
    },
    website_url: `${ORIGIN}/`,
    documentation_url: `${ORIGIN}/developers`,
    support_url: `${ORIGIN}/contact`,
    mcp: [{ type: 'streamable-http', url: `${ORIGIN}/api/mcp`, name: 'eno Agentic Commerce', description: 'Search eno.vn listings and read their details; signed in, sell and message sellers.' }],
    operations: [
      { name: 'list-offerings', authentication: 'not-required' },
      { name: 'get-offering', authentication: 'not-required' },
    ],
    http: { endpoint_base: ODP_BASE },
  }
}

/** A Problem Details body (problem-details.schema.json). */
export function problem(status: number, code: string, title: string, detail?: string, invalid?: { in: string; name: string; reason: string }[]) {
  return { type: 'about:blank', title, status, code, ...(detail ? { detail } : {}), ...(invalid ? { invalid_params: invalid } : {}) }
}
export class OdpError extends Error {
  constructor(readonly status: number, readonly code: string, message: string, readonly invalid?: { in: string; name: string; reason: string }[]) { super(message) }
}

// ── Offerings ─────────────────────────────────────────────────────────────────────────────────────────────────────

const vnd = (n: number) => ({ type: 'fixed', amount: String(Math.round(n)), currency: 'VND' })
/** Money through vnd.ts, in this Service's language (English). */
const dong = (n: number) => formatMoneyFull(n, '₫', moneyLocale('en'))
const priced = (p: unknown): p is number => typeof p === 'number' && Number.isFinite(p) && p > 0

/** eno.vn's own offering: an ad on a listing, from the week's price (bank-periods.ts) — the cheapest way to buy one. */
function adOffering(full: boolean): Json {
  const base: Json = {
    id: AD_OFFERING_ID,
    name: 'Ad on eno.vn (sponsored listing)',
    price: { type: 'starting_at', amount: String(BANK_PERIOD.week.priceVnd), currency: 'VND' },
  }
  if (!full) return base
  return {
    odp_version: ODP_VERSION,
    ...base,
    // Prices from the one table every surface quotes, so they cannot drift. Only the đồng (VietQR) path is described: what
    // eno.vn advertises in an outside directory stays its plain bank-transfer offer (commit gate 2026-11-29).
    description: `Puts one of a shop's own live listings first in matching search and category results, the home feed and similar-listing rows, labelled "Ad". Paid by VietQR bank transfer: ${dong(BANK_PERIOD.week.priceVnd)} for ${BANK_PERIOD.week.days} days, ${dong(BANK_PERIOD.month.priceVnd)} for ${BANK_PERIOD.month.days} days, ${dong(BANK_PERIOD.quarter.priceVnd)} for ${BANK_PERIOD.quarter.days} days (Dashboard › Ads). Bought by the listing's own shop, signed in on eno.vn.`,
    web_url: `${ORIGIN}/advertising-policy`,
  }
}

type SearchRow = { id: string; title: string; price: number; condition: string | null; location: string | null; district: string | null; city: string | null; image: string | null; url: string; sponsored?: boolean }
type DetailRow = SearchRow & { images: string[]; description: string; listing_type: string; status: string }

const where = (r: Pick<SearchRow, 'location' | 'district' | 'city'>) => [r.location, r.district, r.city].filter(Boolean).join(', ')
/** A paid or commission listing keeps its label here, as on every agent door but the MCP server (mcp/search/tools.ts). */
const ad = (r: Pick<SearchRow, 'sponsored'>): Json => (r.sponsored ? { sponsored: true } : {})
function listingItem(r: SearchRow, full: boolean): Json {
  const item: Json = { id: r.id, name: r.title, price: vnd(r.price), ...(r.image ? { images: [{ src: r.image }] } : {}), ...ad(r) }
  if (!full) return item
  const summary = [r.condition && `Condition: ${r.condition}`, where(r)].filter(Boolean).join('. ')
  return { odp_version: ODP_VERSION, ...item, ...(summary ? { description: summary } : {}), web_url: r.url }
}

const encodeCursor = (offset: number) => Buffer.from(JSON.stringify({ o: offset })).toString('base64url')
function decodeCursor(c: string | null): number {
  if (c === null) return 0
  try {
    const o = JSON.parse(Buffer.from(c, 'base64url').toString('utf8')).o
    if (Number.isInteger(o) && o >= 0 && o <= OFFSET_MAX) return o
  } catch { /* fall through */ }
  throw new OdpError(400, 'INVALID_REQUEST', 'The cursor is not one this Service issued.', [{ in: 'query', name: 'cursor', reason: 'unknown cursor' }])
}

/** The query parameters every ODP GET takes (`limit` 1..100, `representation` terse|full) and this list's `cursor`;
 *  a repeated or unknown value is a 400 (draft-01). */
export function readQuery(url: URL): { limit: number; full: boolean; cursor: string | null } {
  const one = (name: string) => {
    const all = url.searchParams.getAll(name)
    if (all.length > 1) throw new OdpError(400, 'INVALID_REQUEST', `\`${name}\` is given more than once.`, [{ in: 'query', name, reason: 'repeated' }])
    return all[0] ?? null
  }
  const rep = one('representation')
  if (rep !== null && rep !== 'terse' && rep !== 'full') throw new OdpError(400, 'INVALID_REQUEST', '`representation` is terse or full.', [{ in: 'query', name: 'representation', reason: 'unknown value' }])
  const lim = one('limit')
  const limit = lim === null ? LIMIT_DEFAULT : /^[0-9]{1,3}$/.test(lim) ? Number(lim) : NaN
  if (!Number.isInteger(limit) || limit < 1 || limit > LIMIT_MAX) throw new OdpError(400, 'INVALID_REQUEST', '`limit` is a whole number from 1 to 100.', [{ in: 'query', name: 'limit', reason: 'out of range' }])
  return { limit, full: rep === 'full', cursor: one('cursor') }
}

/** GET {endpoint_base}offerings — the ad offering first on page one, then goods for sale, newest first. */
export async function listOfferings(url: URL): Promise<Json> {
  const { limit, full, cursor } = readQuery(url)
  const offset = decodeCursor(cursor)
  const items: Json[] = []
  // The ad only on the FIRST page (no cursor) — never "offset 0", or `?limit=1` would hand back the same page for ever.
  if (cursor === null) items.push(adOffering(full))
  const tool = SEARCH_TOOLS_BY_NAME.get('search_listings')!
  let next = offset
  let more = true
  // The MCP search answers at most 20 a page: read on until this page is full, the catalog ends, or the offset cap.
  const target = Math.min(limit, PAGE_ROWS_MAX)
  let reads = 0
  while (items.length < target && more && next <= OFFSET_MAX && reads < 2) {
    reads++
    const take = Math.min(SEARCH_PAGE_MAX, target - items.length)
    let out: { listings: SearchRow[]; next_offset: number | null }
    try {
      out = (await tool.handler({ type: 'sell', price_min: 1, limit: take, offset: next, lang: 'en' })) as typeof out
    } catch (e) {
      // The search refusing a page (its own caps) ends the list; it is not a failure of this one.
      if (e instanceof SearchToolError) { more = false; break }
      throw e
    }
    for (const r of out.listings) if (priced(r.price)) items.push(listingItem(r, full))
    // Only forward: an answer that does not move the offset ends the list (never a loop holding a worker).
    if (out.next_offset === null || out.next_offset <= next) more = false
    else next = out.next_offset
  }
  const hasNext = more && next <= OFFSET_MAX
  const params = new URLSearchParams({ cursor: encodeCursor(next), limit: String(limit), ...(full ? { representation: 'full' } : {}) })
  return { odp_version: ODP_VERSION, items, ...(hasNext ? { next: `${ODP_BASE}offerings?${params}` } : {}) }
}

/** GET {endpoint_base}offerings/{id} — the full Offering, or null when no live listing for sale (or the ad) has that id. */
export async function getOffering(id: string): Promise<Json | null> {
  if (!ID_RE.test(id) || id === '.' || id === '..') return null
  if (id === AD_OFFERING_ID) return adOffering(true)
  const tool = SEARCH_TOOLS_BY_NAME.get('get_listing_details')!
  let listing: DetailRow
  try {
    ;({ listing } = (await tool.handler({ id })) as { listing: DetailRow })
  } catch (e) {
    if (e instanceof SearchToolError) return null
    throw e
  }
  if (listing.listing_type !== 'sell' || listing.status !== 'active' || !priced(listing.price)) return null
  const description = listing.description?.trim() || [listing.condition && `Condition: ${listing.condition}`, where(listing)].filter(Boolean).join('. ')
  return {
    odp_version: ODP_VERSION,
    id: listing.id,
    name: listing.title,
    ...(description ? { description } : {}),
    ...(listing.images?.length ? { images: listing.images.slice(0, 16).map((src) => ({ src })) } : {}),
    web_url: listing.url,
    price: vnd(listing.price),
    ...ad(listing),
  }
}
