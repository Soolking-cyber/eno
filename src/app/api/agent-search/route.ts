/**
 * GET /api/agent-search?q=… — eno.vn's own free stand-in for Cloudflare "Search for Agents" (/.well-known/search), the
 * target of the redirect the guard Worker turns on once the month's free AI Search allowance is nearly used
 * (src/lib/agent-search.ts says why). Markdown passages; also POST with text/plain or JSON {"q": "…"}. The redirect is a
 * 307, so a POST stays a POST; Cloudflare's QUERY form gets 405 here (Next route handlers cannot export QUERY) — GET is
 * the form Cloudflare's own agent:method meta tag advertises. Reads no cookie, changes nothing, answers only
 * what the anonymous MCP search answers, rate-limited like /ask.
 * Paging (`page`, or `offset` + `limit`) and the "More:" line, and the close matches an over-specific query falls back
 * to: src/lib/agent-search.ts (Netlify AXIS, 2026-12-10).
 */
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { SEARCH_TOOLS_BY_NAME, SearchToolError } from '@/app/api/mcp/search/tools'
import { SITE_ORIGIN } from '@/app/md/markdown-response'
import { agentSearchUrl, matchGuides, readCapped, readPaging, readQuery, renderAnswer, searchWithFallback, type AgentListing, type AgentPage, type AgentPaging } from '@/lib/agent-search'
import { filtersFromParams, intentFilters, readIntent, type GivenFilters } from '@/lib/agent-search-intent'

export const dynamic = 'force-dynamic'

const PER_IP_PER_MIN = 20
const GLOBAL_PER_MIN = 300
const BODY_MAX = 4096
const HEAD = { 'content-type': 'text/markdown; charset=utf-8', 'cache-control': 'no-store', 'access-control-allow-origin': '*', 'x-robots-tag': 'noindex' }
const md = (body: string, status = 200, extra: Record<string, string> = {}) => new Response(body, { status, headers: { ...HEAD, ...extra } })

const busy = () => md('Too many searches right now. Wait a minute and try again.\n', 429, { 'retry-after': '60' })
/** Per address, BEFORE any body is read (commit gate, opus). */
const perIp = async (req: Request) => (await rateLimit('agent-search-ip', clientIp(req), PER_IP_PER_MIN, '1 m')).success

/**
 * search_listings' answer as one page; a row set it does not recognise is an empty page. An input the tool's schema
 * refuses is too (as before paging: the query alone was never refused). `filters` are the ones read out of the words
 * (agent-search-intent.ts); words that are all read leave no `q`, which browses those filters.
 */
async function searchPage(q: string, filters: Record<string, string | number>, lang: 'en' | 'vi', offset: number, limit: number): Promise<AgentPage> {
  const tool = SEARCH_TOOLS_BY_NAME.get('search_listings')!
  const args = tool.input.safeParse({ ...(q ? { q } : {}), ...filters, lang, limit, offset })
  if (!args.success) return { total: 0, listings: [], next_offset: null, capped: false }
  const r = (await tool.handler(args.data as Record<string, unknown>)) as { total?: unknown; listings?: unknown; next_offset?: unknown; capped?: unknown }
  const listings = Array.isArray(r.listings) ? (r.listings as AgentListing[]) : []
  return { total: Number(r.total) || listings.length, listings, next_offset: typeof r.next_offset === 'number' ? r.next_offset : null, capped: r.capped === true }
}

/**
 * `given`: fields the caller passed itself (or `raw=1`, none) — then nothing is read out of the words. Otherwise the words
 * are read (agent-search-intent.ts) and the answer says how. Either way the close matches' More link carries the fields as
 * state; the page's own More link keeps the caller's form (the same words read again give the same reading).
 */
async function answer(q: string | null, paging: AgentPaging, given: GivenFilters | null): Promise<Response> {
  if (!q) return md('Add your search as ?q=… (for example /api/agent-search?q=studio%20district%201).\n', 400)
  if (!(await rateLimit('agent-search-all', 'all', GLOBAL_PER_MIN, '1 m')).success) return busy()
  // Any Vietnamese mark but é and è, which English borrows ("café", "crème").
  const lang = /[ăâđêôơưáàãíìĩóòõúùũýạ-ỹ]/i.test(q.normalize('NFC')) ? 'vi' : 'en'
  const guides = paging.offset === 0 ? matchGuides(q) : []
  // Fields the caller gave are checked by the tool's own schema first: a wrong one ("6,000,000", "Rent") is said, not an
  // empty search that reads as "nothing matches" (commit gate, opus).
  if (given && Object.keys(given).length) {
    const check = SEARCH_TOOLS_BY_NAME.get('search_listings')!.input.safeParse(given)
    if (!check.success) return md(`These search fields are not valid: ${check.error.issues.map((i) => `${i.path.join('.')} (${i.message})`).join('; ')}. Prices are whole đồng digits (price_max=6000000); type is sell, rent, job or wanted; sort is best, recent, price-low or price-high.\n`, 400)
  }
  const intent = given ? null : readIntent(q)
  const filters: Record<string, string | number> = given ?? intentFilters(intent!)
  const words = intent ? intent.text : q
  const more = (query: string, offset: number, state?: Record<string, string | number>) => agentSearchUrl(SITE_ORIGIN, query, offset, paging, state)
  try {
    const { page, close } = await searchWithFallback(
      words, paging,
      (query, offset) => searchPage(query, filters, lang, offset, paging.limit),
      (query, offset) => more(query, offset, filters),
    )
    return md(renderAnswer(q, page.listings, page.total, guides, {
      offset: paging.offset, more: page.next_offset !== null ? more(q, page.next_offset, given ?? undefined) : null, capped: page.capped, close,
      ...(intent?.read.length ? { read: intent.read, words: intent.text, raw: agentSearchUrl(SITE_ORIGIN, q, 0, { ...paging, offset: 0 }, {}) } : {}),
    }))
  } catch (e) {
    // The tool's own refusal (an offset past the pages it serves): its sentence is the answer, with the guides.
    if (e instanceof SearchToolError) return md(renderAnswer(q, [], 0, guides, { offset: paging.offset, notice: e.message }))
    // An outage is not "no match": an agent would take that as the answer (commit gate, opus).
    console.error('[agent-search] listing search failed', e)
    return md('The search is unavailable right now. Try again shortly, or use the MCP server at https://eno.vn/api/mcp/search.\n', 503, { 'retry-after': '60' })
  }
}

/** `q`, or `query` (the name NLWeb and many agents use). */
const queryParam = (sp: URLSearchParams) => sp.get('q') ?? sp.get('query')
/** The fields the caller gave, or none at all with `raw=1`: either way, nothing is read out of the words. */
const givenFilters = (sp: URLSearchParams): GivenFilters | null => filtersFromParams(sp) ?? (sp.get('raw') === '1' ? {} : null)

export async function GET(req: Request) {
  try {
    if (!(await perIp(req))) return busy()
    const sp = new URL(req.url).searchParams
    return await answer(readQuery(queryParam(sp)), readPaging(sp), givenFilters(sp))
  } catch (e) {
    console.error('[agent-search] failed', e)
    return md('The search failed. Try again shortly.\n', 500)
  }
}

export async function POST(req: Request) {
  try {
    if (!(await perIp(req))) return busy()
    const text = Number(req.headers.get('content-length') ?? 0) > BODY_MAX ? null : await readCapped(req, BODY_MAX)
    if (text === null) return md('The body is too large.\n', 413)
    const sp = new URL(req.url).searchParams
    return await answer(readQuery(queryParam(sp), { type: req.headers.get('content-type') ?? '', text }), readPaging(sp), givenFilters(sp))
  } catch (e) {
    console.error('[agent-search] failed', e)
    return md('The search failed. Try again shortly.\n', 500)
  }
}

export function OPTIONS() {
  return new Response(null, { status: 204, headers: { 'access-control-allow-origin': '*', 'access-control-allow-methods': 'GET, POST, OPTIONS', 'access-control-allow-headers': 'content-type', 'access-control-max-age': '86400' } })
}
