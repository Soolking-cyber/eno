import { POST_HIDDEN_ON_MARKETPLACE, subcategoriesFor } from '@/lib/taxonomy'

/**
 * THE SUBCATEGORY TABS OF A GOODS CATEGORY PAGE (owner, 2026-12-21, hub question 47: "yes"; from the Playerok study, r28).
 * Where /c/<goods category>'s strip had its sort tabs it now picks a subcategory: All · Phones & tablets · Smartwatches · …
 * and the order moved into the sort select (SellerListings `subcats`). A plain module, so the page and its test share it.
 *
 * Which ones: the subcategories with at least SUBCAT_TAB_MIN live listings in the page's own scope, the fullest first (ties
 * in the taxonomy's order), at most SUBCAT_TABS_MAX, so All + the tabs, the sort select and Filters fit one line at 1280px.
 * The rest stay one tap away in Filters. Fewer than two qualify → no tabs at all: one tab beside All would only repeat All.
 * A subcategory this edition withholds from posting (POST_HIDDEN_ON_MARKETPLACE) is never a tab. Counts are keyed by the
 * stored slug; a legacy slug the taxonomy no longer lists simply has no tab.
 */
export const SUBCAT_TABS_MAX = 6
/** A tab of two listings is a dead end dressed as a section. */
export const SUBCAT_TAB_MIN = 5

export type SubcatTab = { slug: string; name: string; nameVi: string }

export function subcatTabs(categorySlug: string, counts: Readonly<Record<string, number>>): SubcatTab[] {
  const rows = subcategoriesFor(categorySlug)
    .map((s, i) => ({ s, i, n: counts[s.slug] ?? 0 }))
    .filter((r) => r.n >= SUBCAT_TAB_MIN && !POST_HIDDEN_ON_MARKETPLACE.has(`${categorySlug}/${r.s.slug}`))
    .sort((a, b) => b.n - a.n || a.i - b.i)
    .slice(0, SUBCAT_TABS_MAX)
  return rows.length >= 2 ? rows.map(({ s }) => ({ slug: s.slug, name: s.name, nameVi: s.nameVi })) : []
}
