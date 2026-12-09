import { GET as llmsTxt } from '@/app/llms.txt/route'
import { markdownResponse, SITE_ORIGIN } from '../markdown-response'
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { cardListing, homeFeedParams, homeMdPage, HOME_MD_PAGE_SIZE, isTeachersView, renderHomeListings, renderTeachersPointer, withheldCard, type HomeCard } from '@/lib/home-md-listings'

/**
 * The markdown representation of `/`, reached by the Accept-header rewrite in next.config.ts.
 *
 * ── WHY THIS RE-SERVES /llms.txt RATHER THAN HAVING ITS OWN PROSE ───────────────────────────────
 * ⛔ THE HOME PAGE'S DESCRIPTION OF ITSELF IS EDITION-GATED, AND A SECOND COPY OF IT IS A LICENSING
 * DEFECT WAITING FOR SOMEONE TO EDIT ONE AND NOT THE OTHER. eno.vn may not describe visa, itinerary
 * or PayPal surfaces; eno.forum must. `src/app/llms.txt/route.ts` already solves exactly that
 * problem for exactly this audience — it exists because `public/llms.txt` was shared and hardcoded,
 * so eno.forum spent months introducing itself as "eno.vn, a trusted classifieds marketplace" to
 * every agent that asked. Writing a fresh marketing blurb here would recreate that bug in a new
 * file, one rewrite away from the same readers.
 *
 * So the body is not paraphrased, adapted or "kept in sync" — it is the SAME BYTES, produced by the
 * same function. There is nothing to drift.
 *
 * ⚠️ AND IT IS ALREADY MARKDOWN. llms.txt is an `# H1` + `> summary` + `## sections` document with
 * markdown links throughout; only its `content-type` says text/plain, because that is what the
 * llms.txt convention asks for. This route changes the content type and nothing else.
 *
 * ⚠️ YES, THIS IMPORTS ONE ROUTE MODULE FROM ANOTHER. That is unusual and it is the point: a route
 * file is a plain ES module, and importing its handler is the only way to reuse the body without
 * either duplicating the prose or editing a file outside this change's scope. The cleaner shape is
 * to lift MARKETPLACE_BODY / SERVICES_BODY into `src/lib/`, export them, and have both routes read
 * them; do that when someone next owns both files. Nothing here depends on this staying an import —
 * only on the bytes coming from one place.
 * ⚠️ Only `GET` is imported. Re-exporting llms.txt's `revalidate` would silently give this route
 * that route's caching, which is precisely what `markdownResponse` refuses to have (see its
 * no-store comment).
 */

/**
 * ⚠️ EXPLICIT, NOT INHERITED. The safety of this route rests on its `no-store` (see
 * markdown-response.ts): these bytes are served from the SAME URL as an HTML page, so anything
 * that stores them under that key serves markdown to browsers. Next 15+ leaves GET route handlers
 * uncached by default, which means `no-store` alone is enough TODAY — and that is precisely the
 * kind of framework default that changes under you in a major bump. Declaring it here makes the
 * guarantee local to the file whose comment claims it.
 */
export const dynamic = 'force-dynamic'

/**
 * ⛔ A FILTERED HOME URL ANSWERS ITS LISTINGS, NOT THE SUMMARY (Netlify AXIS, 2026-12-10: `/?category=rentals&district=d2…`
 * gave an agent the site summary and no listing, the browser 18). The rewrite keeps the query string, so the filters are
 * here; src/lib/home-md-listings.ts turns them into the explorer's own feed request, and the feed answers it exactly as
 * it answers the grid. The unfiltered `/` (and any URL the explorer reads as unfiltered) stays llms.txt byte for byte.
 * Each filtered answer is a feed query that no cache in front of this route can hold (markdown is no-store), so it is
 * rate-limited per address like the agent search; the summary is not.
 */
const PER_IP_PER_MIN = 20

async function listingsView(req: Request, search: URLSearchParams): Promise<Response | null> {
  const wardOf = await wardNames(search)
  const params = homeFeedParams(search, wardOf)
  if (!params) return null
  if (isTeachersView(params)) return markdownResponse(renderTeachersPointer(SITE_ORIGIN, search))
  if (!(await rateLimit('home-md-ip', clientIp(req), PER_IP_PER_MIN, '1 m')).success) {
    return markdownStatus('Too many requests right now. Wait a minute and try again.\n', 429, { 'retry-after': '60' })
  }
  const page = homeMdPage(search)
  params.set('limit', String(HOME_MD_PAGE_SIZE))
  params.set('offset', String((page - 1) * HOME_MD_PAGE_SIZE))
  params.set('facets', '0')
  const lang = search.get('lang') === 'vi' ? 'vi' : 'en'
  try {
    // Imported here, so the summary (and its tests) never load the feed and its database.
    const { buildFeedPayload } = await import('@/app/api/listings/feed-payload')
    // noAi: the keyword path, never the paid ranking, for an anonymous caller (the MCP search's rule) — and the one
    // production answers the grid with anyway (Vertex has no credentials there). No ad slot either.
    const { body } = await buildFeedPayload(params, { noAi: true })
    const rows = (Array.isArray(body.listings) ? body.listings : []) as HomeCard[]
    const total = Number(body.total) || 0
    const listings = rows.filter((c) => !withheldCard(c)).map((c) => cardListing(c, SITE_ORIGIN, lang))
    // Paging follows the feed's own page (rows), so a withheld row never ends it early (tools.ts does the same).
    const more = rows.length === HOME_MD_PAGE_SIZE && page * HOME_MD_PAGE_SIZE < total
    return markdownResponse(renderHomeListings({ origin: SITE_ORIGIN, search, page, total, listings, more }))
  } catch (e) {
    console.error('[md/home] filtered listings failed', e)
    return markdownStatus('The listings are unavailable right now. Try again shortly, or use https://eno.vn/api/agent-search?q=….\n', 503, { 'retry-after': '60' })
  }
}

/** A markdown answer with another status (markdownResponse's headers: no-store, Vary: Accept). */
function markdownStatus(body: string, status: number, extra: Record<string, string>): Response {
  const res = markdownResponse(body)
  return new Response(res.body, { status, headers: { ...Object.fromEntries(res.headers), ...extra } })
}

/** The ward names for a `?ward=` code — the data /api/geo serves the explorer, read only when the URL names a ward. */
async function wardNames(search: URLSearchParams): Promise<(province: string, ward: string) => string | null> {
  if (!search.get('ward')) return () => null
  const units = (await import('@/data/vn-units.json')).default as { code: string; wards: { code: string; nameEn: string }[] }[]
  return (province, ward) => units.find((p) => p.code === province)?.wards.find((w) => w.code === ward)?.nameEn ?? null
}

export async function GET(req?: Request) {
  if (req) {
    const view = await listingsView(req, new URL(req.url).searchParams)
    if (view) return view
  }
  // llmsTxt() builds a fresh NextResponse per call, so consuming the body stream here cannot
  // starve a concurrent request for /llms.txt itself.
  const body = await llmsTxt().text()
  return markdownResponse(body)
}
