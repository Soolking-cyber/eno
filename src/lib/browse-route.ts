import { MASK_KEYS } from '@/lib/explorer-url-keys'

/**
 * ⛔ A FILTERED LINK'S OWN DOCUMENT (A03/P08, 2026-12-15). `/` is one cached page for every query string, so `/?category=…&brand=…`
 * reached a phone as the undirected home, hidden behind placeholders until the JavaScript and then the request had landed: 5-7 s. The
 * proxy renders such a link at this hidden route instead, with its first page of results already in the HTML.
 *
 * ⛔ ONE SWITCH, OFF UNLESS SET: `ENO_BROWSE_SSR=1` in the server's environment, read per request. Off — or for any request below that
 * does not qualify — the link gets today's page. Nothing else changes: same address, same canonical, same explorer.
 * ⛔ A READER'S PAGE LOAD ONLY (`Sec-Fetch-Dest: document`, which every current browser sends): an in-app navigation, a prefetch, a
 * crawler or a script keeps the cached page, so no query-string permutation becomes a render per visit or a page to index.
 * ⚠️ ONE DATABASE READ PER SUCH PAGE LOAD: the page it replaces asked /api/listings for the same rows a few seconds later, and the edge
 * may have answered that from its 60 s copy; this read is the server's own. At most 12 run at once (browse-document.ts MAX_READS).
 * ⚠️ The edge Worker still stores `/?…` when a crawler or a link preview fetches it (no Sec-Fetch-Dest), and a reader's load of the
 * same address then gets that stored page, today's, until it expires (5 min, measured 2026-12-15).
 * ⛔ `~browse` IS NEVER A PUBLIC ADDRESS (the proxy answers 404), as `~p` is not (src/lib/category-pages.ts).
 */
export const BROWSE_PATH = '/~browse'
/** On the hourly copy of the home's own rows that such a page draws ((home)/page.tsx); expired with the home page (revalidate-lang.ts). */
export const BROWSE_HOME_TAG = 'browse-home'

/** Keys this route does not answer: a ward is named by a look-up, and the other views and a photo search draw more than one page of cards. */
const NOT_HERE = ['ward', 'view', 'match', 'focus', 'adpreview', 'building']
const FILTER_KEYS = MASK_KEYS.filter((k) => !NOT_HERE.includes(k))

/** Does this query ask for filters the route answers? Every key once, nothing it leaves to the page, and nothing oversized. */
export function browseQuery(search: URLSearchParams): boolean {
  let filters = false
  const seen = new Set<string>()
  for (const [k, v] of search) {
    if (seen.has(k)) return false
    seen.add(k)
    if (!v) continue
    if (NOT_HERE.includes(k)) return false
    if ((FILTER_KEYS as readonly string[]).includes(k) || k.startsWith('attr_') || k.startsWith('range_')) filters = true
  }
  return filters && search.toString().length <= 512
}

/** The whole rule: the switch, the request, the query. `pathname` is the page's own path, language prefix already taken off. */
export function servesBrowse(req: { method: string; headers: Headers }, pathname: string, search: URLSearchParams): boolean {
  return process.env.ENO_BROWSE_SSR === '1' && pathname === '/' && req.method === 'GET' &&
    req.headers.get('sec-fetch-dest') === 'document' && !req.headers.has('rsc') && browseQuery(search)
}

/** A public path that names the hidden route, raw or percent-encoded. */
export const NAMES_BROWSE = /^\/(?:~|%7[Ee])browse(?:\/|$)/
