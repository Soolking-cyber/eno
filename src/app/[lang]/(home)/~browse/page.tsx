import { headers } from 'next/headers'
import { serverFeed } from '@/lib/browse-document'
import Home, { generateMetadata } from '../page'

/**
 * `/?<filters>` as a reader's page load, behind `ENO_BROWSE_SSR` — the proxy renders it here (src/lib/browse-route.ts has the rule and
 * the reason); `~browse` has no public address. The page is the home page itself, its explorer started from the link's own first page
 * of results: the same layout, head (canonical `/`), questions and rails.
 * ⛔ PER REQUEST, NEVER STORED: it reads the query, so Next sends `private, no-store`, and the edge Worker passes that through.
 */
export const dynamic = 'force-dynamic'

export { generateMetadata }
export default async function BrowsePage({ params, searchParams }: { params: Promise<{ lang: string }>; searchParams: Promise<Record<string, string | string[] | undefined>> }) {
  const [{ lang }, query, head] = await Promise.all([params, searchParams, headers()])
  const search = new URLSearchParams(Object.entries(query).flatMap(([k, v]): [string, string][] => (typeof v === 'string' ? [[k, v]] : (v ?? []).slice(0, 1).map((x) => [k, x])))).toString()
  return <Home params={params} served={await serverFeed(lang, search, head as unknown as Headers)} />
}
