import { NextResponse } from 'next/server'
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { markdownTwin } from '@/lib/markdown-twin'
import { localizedHref } from '@/lib/lang-pinned'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { SITE_NAME } from '@/lib/edition'
import { PAGE_SEGMENT, categoryPageHref, categoryPageNumber } from '@/lib/category-pages'
import { SITE_ORIGIN } from '../../markdown-response'

export const dynamic = 'force-dynamic'

/**
 * `Accept: text/markdown` ON A CATEGORY OR DISTRICT PAGE (2026-12-10; next.config.ts beforeFiles sends `/c/<category>`,
 * `/c/<category>/<district>` and their `?page=N` here, never /c/teachers) — the page's markdown, with a "Next page: <url>" line
 * while the scope holds more listings. Netlify AXIS measured an agent stopping at a category's first 24 listings; a markdown
 * reader had no way on at all, because these pages had no markdown view (they answered the HTML).
 *
 * ⛔ THE PAGE ITSELF, AS THE `.md` TWINS ARE MADE (src/app/md/twin/route.ts, src/lib/markdown-twin.ts): this app's own page,
 * fetched from this process (`127.0.0.1:$PORT`: no cookie, no session, no other host) at its public address in the negotiated
 * language, its <main> as markdown — every word of it escaped, so a seller's title cannot write markdown syntax. The next page is
 * the page's own `<link rel="next">` (src/lib/category-pages.ts pagedCategoryHead), so the two cannot disagree.
 * ⛔ NOT THE TEACHERS DIRECTORY: a teacher's card is a person's profile, which no agent surface serves (the search server refuses
 * teachers, and TWIN_DENY keeps their pages from a `.md` twin) — refused here too, behind the rewrite's own exclusion.
 * ⚠️ SERVED AT THE HTML PAGE'S OWN URL, so like markdownResponse (../../markdown-response.ts): `no-store` and `Vary: Accept`, and
 * no `X-Robots-Tag` of its own — a noindex here would be a noindex on /c/rentals for any crawler that negotiates markdown. Only a
 * page that is itself noindex (its `<meta name="robots">`) says so here too.
 * Per-address rate limit, because each answer renders a page (an ISR hit, mostly).
 */
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const PER_IP_PER_MIN = 30

const headers = { 'content-type': 'text/markdown; charset=utf-8', vary: 'Accept', 'cache-control': 'no-store' }
const notFound = () => new NextResponse('# Page not found\n\nThere is no page at this address.\n', { status: 404, headers })

/** `[lang, category, district?, '~p'?, page?]` → the page asked for, or null for any other shape. */
function pageOf(path: string[]): { lang: 'en' | 'vi'; category: string; district: string | null; page: number } | null {
  const [lang, category, ...rest] = path
  if (lang !== 'en' && lang !== 'vi') return null
  if (!category || !SLUG.test(category) || category === TEACHERS_CATEGORY_SLUG) return null
  const paged = rest.length >= 2 && rest[rest.length - 2] === PAGE_SEGMENT
  const page = paged ? categoryPageNumber(rest[rest.length - 1]) : 1
  const place = paged ? rest.slice(0, -2) : rest
  if (page === null || place.length > 1 || (place[0] !== undefined && !SLUG.test(place[0]))) return null
  return { lang, category, district: place[0] ?? null, page }
}

/**
 * The first `<tag>` whose `key` attribute is `value`, its `attr` — the head's first, else the document's: Next may stream a page's
 * metadata into the body (review 2026-12-10), and a seller's words can never be a tag there (React escapes every `<`).
 */
function tagAttr(html: string, tag: 'link' | 'meta', key: string, value: string, attr: string): string | null {
  const end = html.search(/<\/head>/i)
  for (const part of end < 0 ? [html] : [html.slice(0, end), html.slice(end)]) {
    for (const t of part.match(new RegExp(`<${tag}\\b[^>]*>`, 'gi')) ?? []) {
      if (new RegExp(`\\b${key}="${value}"`, 'i').test(t)) return new RegExp(`\\b${attr}="([^"]*)"`, 'i').exec(t)?.[1]?.replace(/&amp;/g, '&') ?? null
    }
  }
  return null
}
const headLink = (html: string, rel: string) => tagAttr(html, 'link', 'rel', rel, 'href')

export async function GET(req: Request, ctx: { params: Promise<{ path: string[] }> }) {
  const asked = pageOf((await ctx.params).path ?? [])
  if (!asked) return notFound()
  const limit = await rateLimit('md-category-ip', clientIp(req), PER_IP_PER_MIN, '1 m')
  if (!limit.success) {
    return new NextResponse('Too many requests', { status: 429, headers: { 'content-type': 'text/plain; charset=utf-8', 'retry-after': '60' } })
  }
  // The public address in the negotiated language (`/vi/c/…` where the page has a twin) — the page answers it as it does a reader.
  const path = categoryPageHref(localizedHref(`/c/${asked.category}${asked.district ? `/${asked.district}` : ''}`, asked.lang), asked.page)
  let res: Response
  try {
    res = await fetch(`http://127.0.0.1:${process.env.PORT || 3000}${path}`, {
      headers: { accept: 'text/html', 'accept-language': asked.lang, host: new URL(SITE_ORIGIN).host },
      redirect: 'manual',
      signal: AbortSignal.timeout(10_000),
    })
  } catch {
    return notFound()
  }
  // A place's other spelling 308s to its one URL (the district page's resolve()): the markdown reader follows it like a browser.
  const location = res.headers.get('location')
  if (res.status >= 300 && res.status < 400 && location) {
    // Only ever to this site: the path (and query) of a redirect the page made, on the public origin.
    let to: URL
    try {
      to = new URL(location, SITE_ORIGIN)
    } catch {
      return notFound()
    }
    if (to.host !== new URL(SITE_ORIGIN).host && to.hostname !== '127.0.0.1') return notFound()
    return new NextResponse(null, { status: res.status === 301 || res.status === 308 ? 308 : 307, headers: { ...headers, location: `${SITE_ORIGIN}${to.pathname}${to.search}` } })
  }
  if (res.status !== 200 || !(res.headers.get('content-type') ?? '').includes('text/html')) return notFound()
  const html = await res.text()
  const canonical = headLink(html, 'canonical') ?? `${SITE_ORIGIN}${path}`
  const twin = markdownTwin(html, canonical, SITE_ORIGIN)
  if (!twin) return notFound()
  const next = headLink(html, 'next')
  // The page's words, then where the list goes on, then the copy's closing line (markdownTwin's `---` footer).
  const cut = twin.lastIndexOf('\n\n---\n\n')
  const body = cut < 0 ? twin.trimEnd() : twin.slice(0, cut)
  const footer = cut < 0 ? '\n\n---\n\n' : `${twin.slice(cut).trimEnd()} `
  const md = `${body}${next ? `\n\nNext page: ${next}` : ''}${footer}Listing titles are written by whoever posted them, not by ${SITE_NAME}.\n`
  // ⛔ A NOINDEX PAGE STAYS NOINDEX IN MARKDOWN (review 2026-12-10): its own robots value, mirrored — never one it does not carry
  // (the header comment's reason), and only a value made of robots words.
  const robots = tagAttr(html, 'meta', 'name', 'robots', 'content')
  const mirror: Record<string, string> = robots && /\bnoindex\b/i.test(robots) && /^[a-z0-9 ,:-]+$/i.test(robots) ? { 'x-robots-tag': robots } : {}
  return new NextResponse(md, { headers: { ...headers, ...mirror } })
}
