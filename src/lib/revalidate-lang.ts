import { revalidatePath } from 'next/cache'
import { LANG_VARIANTS } from './lang-variant'
import { VI_PILOT, folderOf, hasFolderTwin } from './lang-pinned'
import { PAGE_SEGMENT } from './category-pages'

/**
 * ⛔ PURGE A PUBLIC PATH IN EVERY LANGUAGE — `revalidatePath('/listings/x')` NO LONGER PURGES ANYTHING.
 *
 * Pages render under the hidden `[lang]` segment (src/proxy.ts), so the ISR entry for `/listings/x`
 * is keyed `/vi/listings/x` and `/en/listings/x`, and its implicit tag is `_N_T_/vi/listings/x`.
 * Measured on Next 16.3.1: `revalidatePath('/items/7')` tombstoned `_N_T_/items/7`, which no cached
 * page carries — it returned normally and changed nothing. A sold or edited listing would have kept
 * showing its old page for the full 30-day window, silently.
 *
 * A PATTERN (`/listings/[id]` with a type) is prefixed with the segment itself, which covers both
 * variants in one tag.
 */
export function revalidatePublicPath(path: string, type?: 'page' | 'layout'): void {
  if (path.includes('[')) {
    revalidatePath(`/[lang]${path === '/' ? '' : path}`, type)
    return
  }
  for (const lang of LANG_VARIANTS) revalidatePath(`/${lang}${path === '/' ? '' : path}`, type)
  // ⛔ AND EVERY LIVE LANGUAGE FOLDER'S COPY (src/lib/lang-pinned.ts LIVE_FOLDERS): `/ko/c/rentals` is the ISR entry
  // `/ko/c/rentals`, which neither variant's tag reaches. Only for a path that has folder copies (hasFolderTwin), which is
  // the only kind a folder renders; none while no folder is live.
  for (const lang of VI_PILOT.folders ?? []) if (hasFolderTwin(path, lang, VI_PILOT)) revalidatePath(`/${folderOf(lang)}${path === '/' ? '' : path}`, type)
  // ⛔ AND A CATEGORY OR DISTRICT PAGE'S LATER PAGES (src/lib/category-pages.ts, 2026-12-10): `/c/teachers?page=2` is the ISR
  // entry `/en/c/teachers/~p/2`, which no path above names, and its page number is not known here. Purged by the paged route's
  // own pattern instead — every category's (or every district's) later pages at once, since the tag carries no slug; that costs
  // them one regeneration each on their next request. The tag is Next's own (revalidate-lang.test.ts derives it from the files).
  const paged = pagedRouteOf(path)
  if (paged) revalidatePath(paged, 'page')
}

/** The `~p/[page]` route under a public category (`/c/x`) or district (`/c/x/y`) path, or null for any other path. */
export function pagedRouteOf(path: string): string | null {
  if (/^\/c\/[^/[\]]+$/.test(path)) return `/[lang]/c/[category]/(index)/${PAGE_SEGMENT}/[page]`
  if (/^\/c\/[^/[\]]+\/[^/[\]]+$/.test(path)) return `/[lang]/c/[category]/[district]/${PAGE_SEGMENT}/[page]`
  return null
}
