import { INDEXED_FOLDERS, LIVE_FOLDERS, folderOf, hreflangOf } from '@/lib/lang-pinned'

/**
 * The hreflang entries the language folders add to a page with a folder copy: the live ones Google may index (lang-pinned.ts
 * INDEXED_FOLDERS), in LIVE_FOLDERS order — a live folder outside INDEXED_FOLDERS is `noindex` and named by no page. {} with none.
 */
export const folderLanguages = (path: string): Record<string, string> => Object.fromEntries(LIVE_FOLDERS.filter((f) => INDEXED_FOLDERS.includes(f)).map((f) => [hreflangOf(f), `/${folderOf(f)}${path}`]))
