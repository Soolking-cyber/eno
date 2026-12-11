import MERGED from './merged-guides.json'

/**
 * GUIDES MERGED INTO AN OLDER PAGE (owner, 2026-12-11: "1 ok" — merge the duplicate guides with 301s).
 *
 * Each of these was a Reach guide that Google never showed (Search Console, 90 days to 2026-12-09: no impressions; URL Inspection
 * "Discovered – currently not indexed" or "URL is unknown to Google") while it sent the same searches to an older page: "is it cheaper
 * to buy iphone in vietnam" to /best-place-to-buy-iphone-vietnam (position 8), "cheap phones in vietnam" to
 * /phones-under-10-million-vietnam (5.4), "cheapest phone in vietnam" to /budget-5g-phones-vietnam (7.7). Two pages for one search
 * split it; the redirect hands the address to the page Google already chose.
 *
 * ⛔ A MERGED SLUG NEVER COMES BACK BY ITSELF. Reach still holds these articles as published, and a later re-approval would make
 * scripts/carry-guides.mjs carry one back: planCarry reads merged-guides.json and refuses it. Its text, its translations and its registry line
 * are gone (guides.test.ts holds the registry and src/content/guides one to one); the redirect is what stays.
 * ⚠️ OTHER GUIDES' BODIES STILL LINK SOME OF THESE ADDRESSES (11 English and Vietnamese texts, 126 translations, 2026-12-11). Those
 * texts carry a person's review digest (content.ts refuses a changed text), so the text keeps the old address and the renderer
 * (teach-guide-body.tsx) links it to the target through followMerged: without that, the body's live-link check finds no registry line
 * and prints the words unlinked. A `related` card naming a merged slug simply drops out (library-guide.tsx relatedLink).
 *
 * `/<folder>/guides/<slug>` (the English guides' language folders, src/lib/lang-pinned.ts LIVE_FOLDERS) goes to the plain target: the
 * targets are English pages with no folder copies. ⚠️ LITERAL, NOT AN IMPORT of lang-pinned (next.config.ts loads this file, and
 * lang-pinned pulls in '@/' modules); merged.test.ts holds it equal to LIVE_FOLDERS.
 */
export type MergedGuide = { lang: 'en' | 'vi'; into: string; on: string }
export const MERGED_GUIDES: Readonly<Record<string, MergedGuide>> = MERGED as Record<string, MergedGuide>

export const MERGE_FOLDERS = ['ru', 'ko', 'fr', 'zh-hans', 'zh-hant', 'ja', 'km', 'ms', 'th', 'hi', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he'] as const

type Redirect = { source: string; destination: string; permanent: true }

export function mergedGuideRedirects(): Redirect[] {
  return Object.entries(MERGED_GUIDES).flatMap(([slug, m]) => {
    if (m.lang === 'vi') return [{ source: `/huong-dan/${slug}`, destination: m.into, permanent: true as const }]
    return [
      { source: `/guides/${slug}`, destination: m.into, permanent: true as const },
      { source: `/:folder(${MERGE_FOLDERS.join('|')})/guides/${slug}`, destination: m.into, permanent: true as const },
    ]
  })
}

/**
 * A body link's address after the merge: `/guides/<merged>` or `/huong-dan/<merged>` (its own language's address only) is the page
 * it was merged into; any other address is itself. The merged guide's #anchor named a heading that no longer exists, so it is dropped.
 */
export function followMerged(href: string): string {
  const m = href.match(/^\/(guides|huong-dan)\/([a-z0-9-]+)(?:[?#].*)?$/)
  const merged = m ? MERGED_GUIDES[m[2]] : undefined
  return merged && (m![1] === 'guides' ? 'en' : 'vi') === merged.lang ? merged.into : href
}
