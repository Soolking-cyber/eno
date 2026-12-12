import { DATA_LICENCE_URL } from '@/lib/data-licence'
import { IS_SERVICES } from '@/lib/edition'
import { rentIndexCsv } from '@/lib/rent-index'
import { loadRentIndex } from '@/app/[lang]/hcmc-rent-index/load-rent-index'
import { referenceCsv, rentReferenceEnabled } from '@/lib/rent-reference'
import { approvedRevision, currentApproved } from '@/lib/rent-reference-store'
import { prismaSql } from '@/lib/outcome-store'

/**
 * /hcmc-rent-index.csv — the table on /hcmc-rent-index as a file, under the page's licence: CC BY 4.0, credit eno.vn
 * with a link (nofollow is fine) — owner, 2026-12-09 (src/lib/data-licence.ts); the terms live in the page's cite box, #cite.
 *
 * ⛔ THE SAME SNAPSHOT AS THE PAGE, NOT A SECOND QUERY. Both call `loadRentIndex()`, which reads one
 * cached daily computation; neither route keeps an ISR copy of its own, so there is no second clock
 * for the file to drift on. Every row carries `snapshot_utc`, the same instant the page prints as its
 * snapshot date.
 *
 * ⚠️ OUTSIDE `[lang]` ON PURPOSE: a data file has no language, and src/proxy.ts never rewrites a
 * dotted path, so this is served at exactly the URL the page and the Dataset JSON-LD advertise.
 */
export const dynamic = 'force-dynamic'

/**
 * ⛔ THE DATED, REPRODUCIBLE ASSET (task 21) — `?revision=current|r-<12 hex>[&format=json]`, ONLY with RENT_REFERENCE_ASSET=1 and ONLY for an
 * APPROVED revision (an unapproved one is a staff preview and answers 404 here). Without the parameter, or with the flag off, the route is
 * exactly the live index CSV below. The file is the stored aggregate, never recomputed: same revision, same bytes, forever.
 */
async function referenceResponse(revision: string, format: string | null): Promise<Response> {
  const none = new Response('Not found', { status: 404 })
  if (!/^(current|r-[0-9a-f]{12})$/.test(revision)) return none
  let agg
  try { agg = revision === 'current' ? (await currentApproved(prismaSql))?.aggregate : await approvedRevision(prismaSql, revision) } catch { return new Response('Try again shortly.\n', { status: 503, headers: { 'Cache-Control': 'no-store', 'Retry-After': '300' } }) }
  if (!agg) return none
  const json = format === 'json'
  return new Response(json ? JSON.stringify(agg, null, 1) + '\n' : referenceCsv(agg), {
    headers: {
      'Content-Type': json ? 'application/json; charset=utf-8' : 'text/csv; charset=utf-8',
      'Content-Disposition': `inline; filename="hcmc-rent-reference-${agg.revision}.${json ? 'json' : 'csv'}"`,
      // A named revision never changes; "current" moves when a person approves another.
      'Cache-Control': revision === 'current' ? 'no-cache' : 'public, max-age=3600',
      Link: `<https://eno.vn/hcmc-rent-index#cite>; rel="describedby", <${DATA_LICENCE_URL}>; rel="license"`,
    },
  })
}

export async function GET(req?: Request) {
  // Marketplace only, like the page (see the note there).
  if (IS_SERVICES) return new Response('Not found', { status: 404 })
  if (req && rentReferenceEnabled()) {
    const u = new URL(req.url)
    const rev = u.searchParams.get('revision')
    if (rev !== null) return referenceResponse(rev, u.searchParams.get('format'))
  }
  const lookup = await loadRentIndex()
  // ⚠️ 503 + no-store, never an empty 200: a scraper or a newsroom script must not save a header-only
  // file as "the data", and a CDN must not keep the failure.
  if (!lookup.known) {
    return new Response('The rent index could not be computed just now. Please try again shortly.\n', {
      status: 503,
      headers: { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store', 'Retry-After': '300' },
    })
  }
  return new Response(rentIndexCsv(lookup.index), {
    headers: {
      'Content-Type': 'text/csv; charset=utf-8',
      'Content-Disposition': 'inline; filename="hcmc-rent-index.csv"',
      // ⚠️ no-cache, not a max-age: Cloudflare caches `.csv` by extension, and an edge copy an hour
      // older than the page is exactly the disagreement this route exists to rule out. The body is
      // served from the cached snapshot, so revalidating costs one cache read, not a query.
      'Cache-Control': 'no-cache',
      // Points a script that fetched only the file at the page that states the citation terms.
      Link: `<https://eno.vn/hcmc-rent-index#cite>; rel="describedby", <${DATA_LICENCE_URL}>; rel="license"`,
    },
  })
}
