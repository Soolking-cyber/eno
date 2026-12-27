import { revalidatePath, revalidateTag } from 'next/cache'
import { LANG_VARIANTS } from './lang-variant'
import { VI_PILOT, folderOf, hasFolderTwin } from './lang-pinned'
import { BROWSE_HOME_TAG } from './browse-route'
import { pagedTag } from './category-pages'
import { listingFoldersTag } from './listing-folders-tag'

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
  // entry `/en/c/teachers/~p/2`, which no path above names, and its page number is not known here. Every later page of a category
  // (and of its districts) carries the category's own tag (pagedTag, category-pages-server.ts tagPagedRender), expired here at
  // once — like a path purge — and no other category's: /c/teachers is purged on every teacher save (teachers/revalidate.ts).
  // The hourly copy of the home's rows behind a filtered link ((home)/page.tsx): it exists only with that switch on (browse-route.ts).
  if (path === '/' && process.env.ENO_BROWSE_SSR === '1') revalidateTag(BROWSE_HOME_TAG, { expire: 0 })
  // ⛔ A LISTING'S LANGUAGE-FOLDER COPIES (`/ko/listings/x`), all at once: their paths are not named above — hasFolderTwin cannot say from
  // the path whether they exist — and each render carries the listing's own tag (listing-langs-server.ts tagListingFolderRender).
  const listing = VI_PILOT.folders?.length ? /^\/listings\/([^/[\]]+)$/.exec(path)?.[1] : undefined
  if (listing) revalidateTag(listingFoldersTag(listing), { expire: 0 })
  const slug = pagedCategoryOf(path)
  if (slug) revalidateTag(pagedTag(slug), { expire: 0 })
}

/** The category of a public category (`/c/x`) or district (`/c/x/y`) path, or null for any other path (and for a pattern). */
export function pagedCategoryOf(path: string): string | null {
  return /^\/c\/([^/[\]]+)(?:\/[^/[\]]+)?$/.exec(path)?.[1] ?? null
}
