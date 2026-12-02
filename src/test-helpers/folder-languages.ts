import { LIVE_FOLDERS, folderOf, hreflangOf } from '@/lib/lang-pinned'

/** The hreflang entries the live language folders (lang-pinned.ts LIVE_FOLDERS) add to a page with a folder copy; {} with none live. */
export const folderLanguages = (path: string): Record<string, string> => Object.fromEntries(LIVE_FOLDERS.map((f) => [hreflangOf(f), `/${folderOf(f)}${path}`]))
