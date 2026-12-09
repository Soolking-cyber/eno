import 'server-only'
import { unstable_cache } from 'next/cache'
import { notFound } from 'next/navigation'
import { pagedTag } from './category-pages'

/** How long a "past the last page" 404 is kept (seconds): the page's own ISR window is 6 h (category) or 24 h (district). */
export const PAST_LAST_REVALIDATE = 60

/**
 * A no-op read whose only job is its `revalidate`: inside an ISR render Next lowers the render's revalidate to the shortest
 * `unstable_cache` it ran (node_modules/next/dist/server/web/spec-extension/unstable-cache.js, the `prerender-legacy` case), and the
 * stored entry takes that value (app-render.js applyMetadataFromPrerenderResult). Measured 2026-12-10 on Next 16.3.8: a
 * prerender-legacy store at 21600 read 60 after one call.
 */
const shortLived = unstable_cache(async () => true, ['category-page-past-last'], { revalidate: PAST_LAST_REVALIDATE })

/**
 * ⛔ A PAGE PAST A SCOPE'S LAST IS A 404 THAT LIVES A MINUTE, NOT THE PAGE'S 6 H / 24 H (src/lib/category-pages.ts, 2026-12-10).
 * `?page=N` renders at an ISR route, so a plain `notFound()` there is stored for the route's whole window: when stock grows,
 * page 1's fresh rel=next / Show more link to page N+1 would land on that stored 404 for hours. Lowering this render's revalidate
 * keeps every normal page on its ISR window and lets the 404 go stale after a minute (the Worker never stores a 404 at all —
 * infra/cloudflare/eno-html-edge-cache.js originShareable). Call it where the page decides it is past the last page, in
 * generateMetadata and in the page body alike.
 */
export async function pastLastPage(): Promise<never> {
  await shortLived()
  notFound()
}

/**
 * ⛔ A LATER PAGE CARRIES ITS CATEGORY'S TAG (pagedTag), so a purge of that category reaches it and no other category's: a no-op
 * `unstable_cache` with that tag and no `revalidate` adds the tag to this render's tags (unstable-cache.js, the `prerender-legacy`
 * case) — which the stored entry carries (`x-next-cache-tags`, cache-handler.cjs set) — and leaves its ISR window as it was.
 * Call it on page N ≥ 2 only; page 1 is purged by its own path.
 */
export async function tagPagedRender(categorySlug: string): Promise<void> {
  await unstable_cache(async () => true, ['c-paged', categorySlug], { tags: [pagedTag(categorySlug)] })()
}
