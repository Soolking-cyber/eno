import { SEARCH_TOOLS_BY_NAME, SearchToolError } from '@/app/api/mcp/search/tools'
import { OAUTH_ISSUER } from '@/lib/api/oauth'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { logError } from '@/lib/log'
import { conditionChoice } from '@/lib/listing-condition'
import { PARTNER_RETURN_POLICIES, type PartnerReturnPolicy } from '@/lib/partner-return-policies'
import { feedIdentifiers, gpcFor } from '@/lib/product-feed'
import { stripMarkdown } from '@/lib/strip-md'
import { TAXONOMY } from '@/lib/taxonomy'
import { redactContact } from '@/lib/vehicle-rental-listing'
import type { BankPeriod } from '@/lib/ads/bank-periods'
import { adProduct, adTarget, parseAdId } from './ad-item'
import { CHECKOUT_VERSION, UCP_CHECKOUT } from './agent'
import { vietqrProfileHandlers } from './vietqr-handler'

/**
 * ── UNIVERSAL COMMERCE PROTOCOL: eno.vn's CATALOG (owner, 2026-11-27: "build ucp endpoints … catalog partner shops") ──
 *
 * UCP (ucp.dev, Google + Shopify) lets an AI agent find a business's products from the profile at /.well-known/ucp and
 * call its catalog. This is the 2026-08-25 release's shopping catalog over REST: `dev.ucp.shopping.catalog.search`
 * (POST {endpoint}/catalog/search) and `dev.ucp.shopping.catalog.lookup` (POST {endpoint}/catalog/lookup and
 * /catalog/product), endpoint https://eno.vn/api/ucp. Schemas read from https://ucp.dev/2026-08-25/schemas/… on
 * 2026-11-27: product (id, title, description{plain}, price_range, variants≥1), variant (id, title, description, price),
 * price (amount in ISO 4217 MINOR units — VND has none, so whole đồng), pagination (cursor, has_next_page).
 *
 * The same catalog over MCP: src/lib/ucp/mcp.ts (2026-12-19).
 * ⛔ GOODS HAVE NO CHECKOUT AND NO PAYMENT HANDLER: eno.vn's buyers pay sellers directly. The checkout capability and the
 * `vn.eno.vietqr` handler the profile declares are for eno.vn's own ads only (checkout.ts, vietqr-handler.ts).
 * ⛔ GOODS FOR SALE ONLY. UCP's shopping catalog is products: a rental, a job or a service is not one, so every read here is
 * `type=sell` and a lookup of anything else is "not found".
 * ⛔ VISIBILITY AND TEXT ARE THE MCP SEARCH SERVER'S (src/app/api/mcp/search/tools.ts), REUSED, NEVER COPIED: its search
 * runs the site's own feed (verified, active, edition-scoped, teachers excluded, withheld aisles dropped) and its detail
 * read the listing page's rule; both strip contact details from seller text. A commission (affiliate) listing carries
 * the tag `sponsored`, the disclosure the site prints.
 * A PARTNER SHOP'S product names the shop and links its own return policy (src/lib/partner-return-policies.ts, owner
 * 2026-11-28): `variants[].seller` {name, links: refund_policy} and a response `policies` entry
 * (dev.ucp.shopping.policy.return) whose `applies_to` points at those products. Other sellers carry neither.
 *
 * WHAT AN AGENT FILTERS ON (owner 2026-12-06, "1 by 1 go" after the UCP data audit). The 2026-08-25 product has no
 * condition, brand or place field, and on a second-hand marketplace those are what a buyer asks for, so they travel in
 * the schema's own extension points instead of only inside the description text:
 *  · `tags`: the condition word (new / like_new / used), `negotiable`, `sponsored`;
 *  · `metadata`: condition, brand, model, mpn, location {area, district, city, country VN}, negotiable, posted_at;
 *  · `categories`: the marketplace path (taxonomy `merchant`, "Electronics > Phones & Tablets") and the Google product
 *    category id the Merchant feed sends (`gpcFor`, taxonomy `google_product_category`);
 *  · `variants[].barcodes`: a GTIN only where an importer stored a real one (`feedIdentifiers` checks the digit);
 *  · `media[].alt_text`: the title.
 * ⛔ NO GUESSED FACT: no condition when the seller gave none, no barcode from a shop's own sku, no options (a listing is
 * one item; its storage or colour is free text). Brand, model and identifiers come from one extra scoped read
 * (`listingFacts`), and the model passes the same contact filter as every other seller-typed field.
 */
export const UCP_VERSION = '2026-08-25'
const SPEC = `https://ucp.dev/${UCP_VERSION}`
export const UCP_ENDPOINT = `${OAUTH_ISSUER}/api/ucp`
export const UCP_SEARCH = 'dev.ucp.shopping.catalog.search'
export const UCP_LOOKUP = 'dev.ucp.shopping.catalog.lookup'

const LIMIT_DEFAULT = 10
const LIMIT_MAX = 20 // the MCP search's own page cap
const OFFSET_MAX = 200
const LOOKUP_MAX = 10 // each id is one detail read: the rate limit counts requests (commit gate 2026-11-27)

/** The business profile served at /.well-known/ucp (schemas/ucp.json `business_schema`). */
export function ucpProfile() {
  return {
    ucp: {
      version: UCP_VERSION,
      services: {
        'dev.ucp.shopping': [
          { version: UCP_VERSION, spec: `${SPEC}/specification/overview`, transport: 'rest', schema: `${SPEC}/services/shopping/rest.openapi.json`, endpoint: UCP_ENDPOINT },
          { version: UCP_VERSION, spec: `${SPEC}/specification/overview`, transport: 'mcp', schema: `${SPEC}/services/shopping/mcp.openrpc.json`, endpoint: `${UCP_ENDPOINT}/mcp` },
        ],
      },
      capabilities: {
        [UCP_SEARCH]: [{ version: UCP_VERSION, spec: `${SPEC}/specification/shopping/catalog/search`, schema: `${SPEC}/schemas/shopping/catalog_search.json` }],
        [UCP_LOOKUP]: [{ version: UCP_VERSION, spec: `${SPEC}/specification/shopping/catalog/lookup`, schema: `${SPEC}/schemas/shopping/catalog_lookup.json` }],
        // eno.vn's own ads only (src/lib/ucp/checkout.ts): paid on eno.vn by VietQR, the handler below.
        [UCP_CHECKOUT]: [{ version: CHECKOUT_VERSION, spec: `${SPEC}/specification/shopping/checkout`, schema: `${SPEC}/schemas/shopping/checkout.json` }],
      },
      payment_handlers: vietqrProfileHandlers(),
    },
  }
}

type Json = Record<string, unknown>
/** The `ucp` member of a catalog response (ucp.json `response_catalog_schema`): version, status, the capability used. */
const meta = (capability: string, status: 'success' | 'error' = 'success') => ({ version: UCP_VERSION, status, capabilities: { [capability]: [{ version: UCP_VERSION }] } })

/** A UCP error body (common/types/error_response.json). */
export function ucpError(capability: string, code: string, content: string) {
  return { ucp: meta(capability, 'error'), messages: [{ type: 'error', code, content, severity: 'unrecoverable' }] }
}

export class UcpRequestError extends Error {
  constructor(readonly code: string, message: string) { super(message) }
}

/**
 * Đồng, whole (VND's ISO 4217 exponent is 0). Measured 2026-11-27: all 3,823 live listings for sale are priced in ₫ and none
 * at 0 — and a row whose price is not a positive number is never published (`priced`), so no product claims "0 VND".
 */
const money = (amount: number) => ({ amount: Math.round(amount), currency: 'VND' })
const priced = (r: { price: unknown }) => typeof r.price === 'number' && Number.isFinite(r.price) && r.price > 0

type Row = {
  id: string; title: string; price: number; condition: string | null; location: string | null; district: string | null; city: string | null
  category: string; subcategory?: string | null; negotiable?: boolean; posted_at?: string; images: string[]; sponsored: boolean; url: string; description?: string
}

/** The marketplace path in the request's language: "Electronics > Phones & Tablets", or the category alone. */
function categoryPath(slug: string, sub: string | null | undefined, lang: Lang): string {
  const c = TAXONOMY.find((x) => x.slug === slug)
  if (!c) return slug
  const s = sub ? c.subcategories.find((x) => x.slug === sub) : undefined
  const name = (x: { name: string; nameVi: string }) => (lang === 'vi' ? x.nameVi : x.name)
  return s ? `${name(c)} > ${name(s)}` : name(c)
}

/** Seller text as it may leave the site (the MCP search's own rule): no markdown, no contact details. */
const offSiteOrNull = (v: unknown) => {
  const t = typeof v === 'string' ? redactContact(stripMarkdown(v)).replace(/[ \t]+/g, ' ').trim() : ''
  return t || null
}

type Facts = { brand: string | null; model: string | null; mpn?: string; gtin?: string }
/**
 * Brand (display name), model and identifiers for these listings — one scoped read, plus the brand names. Degrades to
 * nothing on a failure: the products still go out, without these fields.
 */
async function listingFacts(ids: string[]): Promise<Map<string, Facts>> {
  if (!ids.length) return new Map()
  try {
    const where = await scopedListingWhere({ id: { in: ids } })
    const rows = await db.listing.findMany({ where, select: { id: true, brandSlug: true, model: true, attributes: true } })
    const slugs = [...new Set(rows.map((r) => r.brandSlug).filter((s): s is string => !!s))]
    const brands = slugs.length ? await db.brand.findMany({ where: { slug: { in: slugs } }, select: { slug: true, name: true } }) : []
    const brandName = new Map(brands.map((b) => [b.slug, b.name]))
    return new Map(rows.map((r) => {
      const model = offSiteOrNull(r.model)
      const ident = feedIdentifiers({ model, attributes: r.attributes, brandSlug: r.brandSlug })
      // An MPN that only repeats the model says nothing new; one an importer stored is sent (filtered like any seller text).
      const mpn = ident.mpn && ident.mpn !== model ? offSiteOrNull(ident.mpn) : null
      return [r.id, { brand: (r.brandSlug && brandName.get(r.brandSlug)) || null, model, ...(mpn ? { mpn } : {}), ...(ident.gtin ? { gtin: ident.gtin } : {}) }] as const
    }))
  } catch (e) {
    logError(e, { where: 'ucp.listing-facts' })
    return new Map()
  }
}

/**
 * Which of these listings a partner shop sells: listing id → its return policy. One read, and only partner rows come back
 * (`sellerId IN` the policy map) — no other seller's id is ever read into this module, let alone sent.
 */
async function partnerPolicies(ids: string[]): Promise<Map<string, PartnerReturnPolicy>> {
  if (!ids.length) return new Map()
  try {
    // Scoped like every public listing read (edition-lint Rule A), though these ids are rows the scoped search just showed.
    const where = await scopedListingWhere({ id: { in: ids }, sellerId: { in: Object.keys(PARTNER_RETURN_POLICIES) } })
    const rows = await db.listing.findMany({ where, select: { id: true, sellerId: true } })
    return new Map(rows.map((r) => [r.id, PARTNER_RETURN_POLICIES[r.sellerId]] as const))
  } catch (e) {
    // Degrade, never fail: the products still go out, without the shop's policy (commit gate 2026-11-28).
    logError(e, { where: 'ucp.partner-policies' })
    return new Map()
  }
}

type Lang = 'en' | 'vi'
/** The request's `context.language` (context.json): Vietnamese when it starts with "vi", else English. */
function langOf(req: Json): Lang {
  const context = isRecord(req.context) ? req.context : {}
  return typeof context.language === 'string' && context.language.toLowerCase().startsWith('vi') ? 'vi' : 'en'
}
const policyText = (name: string, lang: Lang) =>
  lang === 'vi'
    ? `Bán bởi ${name}: đổi trả và hoàn tiền theo chính sách riêng của ${name} trên website của họ.`
    : `Sold by ${name}: returns, exchanges and refunds follow ${name}'s own policy on its website.`
const policyTitle = (name: string, lang: Lang) => (lang === 'vi' ? `Chính sách đổi trả của ${name}` : `${name} return policy`)

/** The response's `policies` (policy.json): one return policy per partner, over the products it sells (`applies_to`). */
type ReturnPolicyOut = { type: 'dev.ucp.shopping.policy.return'; description: { plain: string }; url: string; applies_to: string[] }
function returnPolicies(targets: { path: string; policy: PartnerReturnPolicy | undefined }[], lang: Lang): ReturnPolicyOut[] {
  const byUrl = new Map<string, { policy: PartnerReturnPolicy; paths: string[] }>()
  for (const t of targets) {
    if (!t.policy) continue
    const g = byUrl.get(t.policy.url) ?? { policy: t.policy, paths: [] }
    g.paths.push(t.path)
    byUrl.set(t.policy.url, g)
  }
  return [...byUrl.values()].map(({ policy, paths }) => ({
    type: 'dev.ucp.shopping.policy.return' as const,
    description: { plain: policyText(policy.name, lang) },
    url: policy.url,
    applies_to: paths,
  }))
}

/** One listing → a UCP product with its single variant (a listing is one item; its id is both). */
function toProduct(r: Row, inputs?: { id: string; match: string }[], policy?: PartnerReturnPolicy, lang: Lang = 'en', facts?: Facts) {
  const where = [r.location, r.district, r.city].filter(Boolean).join(', ')
  // Required and non-empty (description.json minProperties 1): the seller's text when the read has it, else what the card shows.
  const plain = r.description?.trim() || [r.title, r.condition && `Condition: ${r.condition}`, where].filter(Boolean).join('. ')
  const price = money(r.price)
  // The form's three words (new / like_new / used) when the seller picked one; otherwise the seller's own words, as written.
  const condition = r.condition ? (conditionChoice(r.condition)?.value ?? r.condition) : null
  const gpc = gpcFor(r.category, r.subcategory)
  const variant: Json = {
    id: r.id,
    title: r.title,
    description: { plain },
    url: r.url,
    price,
    availability: { available: true, status: 'in_stock' },
    ...(facts?.gtin ? { barcodes: [{ type: 'GTIN', value: facts.gtin }] } : {}),
    // `seller` only for a partner shop (its public name and its own return policy); a private seller is named on the page.
    ...(policy ? { seller: { name: policy.name, links: [{ type: 'refund_policy', url: policy.url, title: policyTitle(policy.name, lang) }] } } : {}),
    ...(inputs ? { inputs } : {}),
  }
  return {
    id: r.id,
    title: r.title,
    description: { plain },
    url: r.url,
    categories: [
      { value: categoryPath(r.category, r.subcategory, lang), taxonomy: 'merchant' },
      ...(gpc ? [{ value: gpc, taxonomy: 'google_product_category' }] : []),
    ],
    price_range: { min: price, max: price },
    media: r.images.map((url, i) => ({ type: 'image', url, alt_text: i ? `${r.title} (${i + 1})` : r.title })),
    tags: [
      ...(condition && conditionChoice(condition) ? [condition] : []),
      ...(r.negotiable ? ['negotiable'] : []),
      ...(r.sponsored ? ['sponsored'] : []),
    ],
    metadata: {
      ...(condition ? { condition } : {}),
      ...(facts?.brand ? { brand: facts.brand } : {}),
      ...(facts?.model ? { model: facts.model } : {}),
      ...(facts?.mpn ? { mpn: facts.mpn } : {}),
      location: { ...(r.location ? { area: r.location } : {}), ...(r.district ? { district: r.district } : {}), ...(r.city ? { city: r.city } : {}), country: 'VN' },
      ...(typeof r.negotiable === 'boolean' ? { negotiable: r.negotiable } : {}),
      ...(r.posted_at ? { posted_at: r.posted_at } : {}),
    },
    variants: [variant],
  }
}

const isRecord = (v: unknown): v is Json => typeof v === 'object' && v !== null && !Array.isArray(v)

/** A category filter value → one of the marketplace's category slugs (by slug or name, any case), else null. */
function categorySlug(value: string): string | null {
  const v = value.trim().toLowerCase()
  const hit = TAXONOMY.find((c) => c.slug !== 'teachers' && (c.slug === v || c.name.toLowerCase() === v || c.nameVi.toLowerCase() === v))
  return hit?.slug ?? null
}

/** Cursor = the next offset, base64url-encoded JSON (opaque to the platform, as pagination.json asks). */
const encodeCursor = (offset: number) => Buffer.from(JSON.stringify({ o: offset })).toString('base64url')
function decodeCursor(c: unknown): number {
  if (c === undefined || c === null || c === '') return 0
  try {
    const o = JSON.parse(Buffer.from(String(c), 'base64url').toString('utf8')).o
    if (Number.isInteger(o) && o >= 0 && o <= OFFSET_MAX) return o
  } catch { /* fall through */ }
  throw new UcpRequestError('invalid_cursor', 'The pagination cursor is not one this catalog issued.')
}

/** POST /catalog/search (catalog_search.json `search_request` → `search_response`). */
export async function ucpSearch(body: unknown) {
  const req = isRecord(body) ? body : {}
  const filters = isRecord(req.filters) ? req.filters : {}
  const pagination = isRecord(req.pagination) ? req.pagination : {}
  const limitIn = Number(pagination.limit ?? LIMIT_DEFAULT)
  if (!Number.isInteger(limitIn) || limitIn < 1) throw new UcpRequestError('invalid_request', '`pagination.limit` must be a whole number of at least 1.')
  const limit = Math.min(limitIn, LIMIT_MAX)
  const offset = decodeCursor(pagination.cursor)
  const messages: Json[] = []
  // `categories` are OR'd (search_filters.json); the feed takes one category, so the first one this catalog knows is used.
  const cats = Array.isArray(filters.categories) ? filters.categories.filter((c): c is string => typeof c === 'string') : []
  const slugs = cats.map(categorySlug).filter((s): s is string => s !== null)
  if (cats.length && !slugs.length) messages.push({ type: 'info', code: 'not_found', content: `No category here matches ${cats.slice(0, 3).join(', ')}; searched every category.` })
  else if (slugs.length > 1) messages.push({ type: 'info', content: `Searched the first matching category (${slugs[0]}) only.` })
  const price = isRecord(filters.price) ? filters.price : {}
  const lang = langOf(req)
  const tool = SEARCH_TOOLS_BY_NAME.get('search_listings')!
  const out = (await tool.handler({
    q: typeof req.query === 'string' ? req.query : undefined,
    category: slugs[0],
    type: 'sell',
    // At least 1 đồng: "contact for price" rows never reach a catalog that must state one (as the model pages ask, priceMin=1).
    price_min: Math.max(1, Number.isInteger(price.min) ? Number(price.min) : 1),
    price_max: Number.isInteger(price.max) ? price.max : undefined,
    limit,
    offset,
    lang,
  }).catch((e: unknown) => {
    // The search tool names what is wrong with the request (a negative price): the caller's error, not ours.
    throw e instanceof SearchToolError ? new UcpRequestError('invalid_request', e.message) : e
  })) as { total: number; listings: (Omit<Row, 'images'> & { image: string | null })[]; next_offset: number | null }
  const rows = out.listings.filter(priced)
  const [partners, facts] = await Promise.all([partnerPolicies(rows.map((l) => l.id)), listingFacts(rows.map((l) => l.id))])
  const products = rows.map((l) => toProduct({ ...l, images: l.image ? [l.image] : [] }, undefined, partners.get(l.id), lang, facts.get(l.id)))
  const policies = returnPolicies(rows.map((l, i) => ({ path: `$.products[${i}]`, policy: partners.get(l.id) })), lang)
  // The MCP search already stops at offset 200; held here too, so a cursor this catalog issues always decodes.
  const hasNext = out.next_offset !== null && out.next_offset <= OFFSET_MAX
  return {
    ucp: meta(UCP_SEARCH),
    products,
    pagination: { has_next_page: hasNext, ...(hasNext ? { cursor: encodeCursor(out.next_offset!) } : {}), total_count: out.total },
    ...(policies.length ? { policies } : {}),
    ...(messages.length ? { messages } : {}),
  }
}

/** One listing in full (the MCP detail read), or null when no live listing for sale has that id. */
async function readOne(id: string): Promise<Row | null> {
  const tool = SEARCH_TOOLS_BY_NAME.get('get_listing_details')!
  try {
    const { listing } = (await tool.handler({ id })) as { listing: Row & { listing_type: string; status: string; description: string } }
    if (listing.listing_type !== 'sell' || listing.status !== 'active' || !priced(listing)) return null
    return listing
  } catch (e) {
    if (e instanceof SearchToolError) return null
    throw e
  }
}

/** POST /catalog/lookup (catalog_lookup.json `lookup_request` → `lookup_response`): product and variant ids are one id here. */
export async function ucpLookup(body: unknown) {
  const req = isRecord(body) ? body : {}
  const ids = Array.isArray(req.ids) ? req.ids.filter((x): x is string => typeof x === 'string' && x.trim() !== '').map((x) => x.trim()) : []
  if (!ids.length) throw new UcpRequestError('invalid_request', '`ids` must list at least one product or variant id.')
  if (ids.length > LOOKUP_MAX) throw new UcpRequestError('invalid_request', `At most ${LOOKUP_MAX} ids per lookup.`)
  const unique = [...new Set(ids)]
  // eno.vn's own ad products (`ad:<listingId>[:period]`, ad-item.ts): one eligibility read per listing, whatever ids name it.
  const adIds = unique.filter((id) => parseAdId(id))
  const adGroups = new Map<string, Map<BankPeriod, { id: string; match: string }[]>>()
  for (const id of adIds) {
    const a = parseAdId(id)!
    const g = adGroups.get(a.listingId) ?? new Map<BankPeriod, { id: string; match: string }[]>()
    const period = a.period ?? 'week'
    g.set(period, [...(g.get(period) ?? []), { id, match: a.period ? 'exact' : 'featured' }])
    adGroups.set(a.listingId, g)
  }
  const adHits = await Promise.all([...adGroups].map(async ([listingId, g]) => [g, await adTarget(listingId)] as const))
  const found = await Promise.all(unique.filter((id) => !parseAdId(id)).map(async (id) => [id, await readOne(id)] as const))
  const hits = found.filter(([, r]) => r)
  const hitIds = hits.map(([, r]) => r!.id)
  const [partners, facts] = await Promise.all([partnerPolicies(hitIds), listingFacts(hitIds)])
  const lang = langOf(req)
  const products = hits.map(([id, r]) => toProduct(r!, [{ id, match: 'exact' }], partners.get(r!.id), lang, facts.get(r!.id)))
  const policies = returnPolicies(hits.map(([, r], i) => ({ path: `$.products[${i}]`, policy: partners.get(r!.id) })), lang)
  for (const [g, t] of adHits) if (t) products.push(adProduct(t, lang, g) as unknown as (typeof products)[number])
  const adMissing = adHits.filter(([, t]) => !t).flatMap(([g]) => [...g.values()].flat().map((i) => i.id))
  const missing = [...found.filter(([, r]) => !r).map(([id]) => id), ...adMissing]
  return {
    ucp: meta(UCP_LOOKUP),
    products,
    ...(policies.length ? { policies } : {}),
    ...(missing.length ? { messages: missing.map((id) => ({ type: 'info', code: 'not_found', content: id })) } : {}),
  }
}

/** POST /catalog/product (catalog_lookup.json `get_product_request` → `get_product_response`). */
export async function ucpProduct(body: unknown): Promise<{ status: number; body: Json }> {
  const req = isRecord(body) ? body : {}
  const id = typeof req.id === 'string' ? req.id.trim() : ''
  if (!id) throw new UcpRequestError('invalid_request', '`id` is required.')
  const ad = parseAdId(id)
  if (ad) {
    const t = await adTarget(ad.listingId)
    if (!t) return { status: 200, body: ucpError(UCP_LOOKUP, 'not_found', `No live listing on eno.vn can carry the ad ${id}.`) }
    return { status: 200, body: { ucp: meta(UCP_LOOKUP), product: adProduct(t, langOf(req)) } }
  }
  const r = await readOne(id)
  // A business outcome, not a transport failure: HTTP 200 with ucp.status "error" (the catalog REST binding's rule).
  if (!r) return { status: 200, body: ucpError(UCP_LOOKUP, 'not_found', `No live listing for sale has the id ${id}.`) }
  const [partners, facts] = await Promise.all([partnerPolicies([r.id]), listingFacts([r.id])])
  const policy = partners.get(r.id)
  const lang = langOf(req)
  const policies = returnPolicies([{ path: '$.product', policy }], lang)
  return { status: 200, body: { ucp: meta(UCP_LOOKUP), product: toProduct(r, undefined, policy, lang, facts.get(r.id)), ...(policies.length ? { policies } : {}) } }
}
