import type { Metadata } from 'next'
import { SITE_NAME } from './edition'

/**
 * ⛔ A CATEGORY'S NEXT PAGE IS A REAL, FOLLOWABLE URL (2026-12-10). Netlify AXIS, an agent-experience benchmark, measured that
 * day that an AI agent could not get past the first 24 listings of any category: "Show more" was a button with no href, and
 * `/c/jobs?page=2` rendered page 1 again. Now `/c/<category>?page=N` and `/c/<category>/<district>?page=N` server-render the
 * Nth page of the same sequence page 1 starts and Show more continues (/api/listings at offset (N−1)×24), and Show more is an
 * `<a href="…?page=N+1">` the grid's script still takes over in place.
 *
 * ⛔ THE PAGE IS IN THE PATH INSIDE, IN THE QUERY OUTSIDE. Both pages are ISR, and an ISR page cannot read its query (reading
 * `searchParams` renders every view of /c/rentals per request — the Singapore DB hit the category layout refuses). So the proxy
 * rewrites `?page=N` into a hidden segment: `/c/jobs?page=2` renders `/[lang]/c/jobs/~p/2` (the `(index)/~p/[page]` and
 * `[district]/~p/[page]` routes, which render the same page component). Each page is its own ISR entry and its own edge-cache
 * entry (the Worker's key keeps every non-tracking parameter, infra/cloudflare/eno-html-edge-cache.js keySearch).
 * ⚠️ `~p` IS NEVER A PUBLIC ADDRESS: no district slug can hold `~`, and the proxy 404s a public path that names the segment, so
 * page 2 has one URL.
 */
export const PAGE_PARAM = 'page'
export const PAGE_SEGMENT = '~p'
/** Cards a category or district page server-renders, and Show more's step ((index)/page.tsx, [district]/page.tsx). */
export const CATEGORY_PAGE_SIZE = 24
/**
 * The deepest page any scope has: 4,800 listings at 24 a page (2026-12-10: /c/rentals, the deepest, holds ~193). A page past it is a
 * 404 before any render, so a crawler walking rel=next cannot turn the series into thousands of deep-OFFSET reads on the live DB.
 */
export const MAX_CATEGORY_PAGE = 200

/**
 * THE TAG EVERY LATER PAGE (`?page=N`, N ≥ 2) OF ONE CATEGORY CARRIES — its own and its districts' (category-pages-server.ts
 * tagPagedRender). A purge of `/c/<category>` or one of its districts expires them by it (revalidate-lang.ts): their page numbers
 * are not known at purge time, and the paged ROUTE's tag would expire every category's later pages on every teacher save.
 */
export const pagedTag = (categorySlug: string) => `c-paged:${categorySlug}`

/** `/c/<category>` or `/c/<category>/<district>` — the two pages that take `?page`. */
const CATEGORY_PATH = /^\/c\/[^/]+(?:\/[^/]+)?$/
/** A public `/c/…` path naming the internal segment (raw or percent-encoded). */
const NAMES_SEGMENT = /^\/c\/(?:[^/]+\/)+(?:~|%7[Ee])p(?:\/|$)/

/**
 * Where the proxy renders a public page path: unchanged, the paged internal path, or `null` for a 404.
 * - a category or district path with `?page=N`, 2 ≤ N ≤ MAX_CATEGORY_PAGE → `<path>/~p/N`;
 * - the same with a page past MAX_CATEGORY_PAGE → null (out of range, as `[page]` answers past the last page);
 * - a public `/c/…` path that names `~p` → null (the internal segment has no public address);
 * - anything else, `?page=1`, and a value that is not a page number (`0`, `01`, `abc`) → unchanged: page 1, as before.
 */
export function categoryRenderPath(pathname: string, search: URLSearchParams): string | null {
  if (NAMES_SEGMENT.test(pathname)) return null
  if (!CATEGORY_PATH.test(pathname)) return pathname
  const raw = search.get(PAGE_PARAM)
  if (raw === null || !/^[1-9]\d*$/.test(raw)) return pathname
  if (raw.length > 6 || Number(raw) > MAX_CATEGORY_PAGE) return null
  return Number(raw) === 1 ? pathname : `${pathname}/${PAGE_SEGMENT}/${raw}`
}

/** The `[page]` param → the page (1 when the route has none), or null for one the proxy never produces. */
export function categoryPageNumber(raw: string | undefined): number | null {
  if (raw === undefined) return 1
  if (!/^[1-9]\d{0,5}$/.test(raw)) return null
  const n = Number(raw)
  return n >= 2 && n <= MAX_CATEGORY_PAGE ? n : null
}

/** The last page of a scope of `total` rows (1 for an empty scope: page 1 always renders). */
export function lastCategoryPage(total: number): number {
  return Math.min(MAX_CATEGORY_PAGE, Math.max(1, Math.ceil(total / CATEGORY_PAGE_SIZE)))
}

/** Page `n` of the page at `base` (a path or an absolute URL with no query): page 1 is `base` itself. */
export function categoryPageHref(base: string, n: number): string {
  return n <= 1 ? base : `${base}?${PAGE_PARAM}=${n}`
}

/** " — page 2" before the title's " | eno.vn" ("trang" on a Vietnamese page), so no two pages share one <title>. */
function pagedTitle(title: Metadata['title'], page: number, lang: string): Metadata['title'] {
  const tag = ` — ${lang === 'vi' ? 'trang' : 'page'} ${page}`
  const suffix = ` | ${SITE_NAME}`
  const add = (t: string) => (t.endsWith(suffix) ? `${t.slice(0, -suffix.length)}${tag}${suffix}` : `${t}${tag}`)
  if (typeof title === 'string') return add(title)
  if (title && typeof title === 'object' && 'absolute' in title && typeof title.absolute === 'string') return { ...title, absolute: add(title.absolute) }
  return title
}

/**
 * The head of page `page` of `lastPage`, from page 1's (`md`, whose canonical is the language's own page-1 URL):
 * - every page: `<link rel="prev">` / `<link rel="next">` to its neighbours, in the canonical's language;
 * - page 2 on: canonical to ITSELF (`…?page=N`; Google: never page 1 as the canonical of a later page), every hreflang URL and
 *   og:url likewise, and the page in the title and the description (og/twitter's too). ⛔ THE ROBOTS ARE PAGE 1'S, UNTOUCHED — a category that is indexable is so on
 *   every page, one that is `noindex, follow` (empty for the window, retired, under the floor) on every page. The sitemaps
 *   list page 1 only (they never read this).
 */
export function pagedCategoryHead(md: Metadata, page: number, lastPage: number, lang: string): Metadata {
  const canonical = typeof md.alternates?.canonical === 'string' ? md.alternates.canonical : null
  if (!canonical) return md
  const at = (n: number) => categoryPageHref(canonical, n)
  const pagination: NonNullable<Metadata['pagination']> = {
    ...(page > 1 ? { previous: at(page - 1) } : {}),
    ...(page < lastPage ? { next: at(page + 1) } : {}),
  }
  const withLinks = pagination.previous || pagination.next ? { ...md, pagination } : md
  if (page <= 1) return withLinks
  const languages = md.alternates?.languages
    ? Object.fromEntries(Object.entries(md.alternates.languages).map(([k, v]) => [k, typeof v === 'string' ? categoryPageHref(v, page) : v]))
    : undefined
  // The description opens with the page, so a scope's pages are not one description 200 times (review 2026-12-10).
  const lead = (d: unknown) => (typeof d === 'string' && d ? `${lang === 'vi' ? 'Trang' : 'Page'} ${page}: ${d}` : d)
  const shared = (o: object) => {
    const x = o as { title?: unknown; description?: unknown }
    return {
      ...(typeof x.title === 'string' ? { title: pagedTitle(x.title, page, lang) } : {}),
      ...(typeof x.description === 'string' ? { description: lead(x.description) } : {}),
    }
  }
  return {
    ...withLinks,
    title: pagedTitle(md.title, page, lang),
    ...(typeof md.description === 'string' ? { description: lead(md.description) as string } : {}),
    alternates: { ...md.alternates, canonical: at(page), ...(languages ? { languages } : {}) },
    ...(md.openGraph ? { openGraph: { ...md.openGraph, ...shared(md.openGraph), url: at(page) } } : {}),
    ...(md.twitter ? { twitter: { ...md.twitter, ...shared(md.twitter) } } : {}),
  } as Metadata
}
