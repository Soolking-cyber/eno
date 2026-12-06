import type { Metadata } from 'next'

/**
 * THE SITEWIDE ROBOTS META: `<meta name="robots" content="max-image-preview:large">` on every page that sets no robots of its own
 * (GSC walk-through, 2026-12-06: "maximum organic visibility").
 *
 * Google shows a large image beside a result, and in Discover, only for a page that allows one with this directive; with no
 * robots meta it may show at most its default, smaller preview (developers.google.com/search/docs/crawling-indexing/
 * robots-meta-tag, …/appearance/google-discover). The home page, the guides and the Teach in Vietnam pages already carried it;
 * the language folders, categories, the data pages, listings and every landing page did not — 4,800 folder pages among them.
 *
 * ⛔ THE ONE PREVIEW DIRECTIVE, NO `index`, `follow` OR `googleBot`. Both are the default when unstated, so no page becomes more
 * or less indexable through this. That is what makes it safe in the root layout: Next REPLACES a layout's `robots` with a
 * page's own (it does not merge them), so every page that sets `{ index: false }` keeps exactly that, and a page that sets
 * its own preview rule (HOME_ROBOTS, TEACH_ROBOTS) keeps its own. teach-in-vietnam/[slug]/page.test.ts holds a layout to this
 * constant and this constant to the preview keys, so a noindex added to a layout fails that test first (a source check: see
 * its own note on what it cannot see).
 */
export const SITE_ROBOTS = { 'max-image-preview': 'large' } as const satisfies Metadata['robots']
