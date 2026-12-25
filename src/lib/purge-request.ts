import 'server-only'
import { revalidateTag } from 'next/cache'
import { z } from 'zod'
import { BROWSE_HOME_TAG } from '@/lib/browse-route'
import { pagedTag } from '@/lib/category-pages'
import { FOLDER_LANGS, folderOf } from '@/lib/lang-pinned'
import { LANG_VARIANTS } from '@/lib/lang-variant'
import { REVALIDATE_CAP } from '@/lib/listing-surfaces'
import { revalidatePublicPath } from '@/lib/revalidate-lang'

/**
 * A PAGE REFRESH ASKED FOR BY THE RUST SERVICE (POST /api/internal/purge). It runs revalidatePublicPath, so the language
 * folders, later pages and patterns behave as they do for a TypeScript write.
 *
 * ⛔ A SHAPE THAT CAN NEVER MATCH A PAGE IS REFUSED, NOT ACCEPTED. A purge of a path no page carries returns normally and
 * changes nothing, and a listing page is kept for 30 days: so no language prefix (revalidatePublicPath adds them), no query
 * (`?page=2` goes with its category), and only patterns with the one type that matches their pages. The first two are
 * 'layout' because those pages sit in a route group (`(pdp)`, `(index)`): a 'page' purge of them matches nothing.
 */
export const PURGE_PATTERNS: Readonly<Record<string, 'page' | 'layout'>> = {
  '/listings/[id]': 'layout',
  '/c/[category]': 'layout',
  '/schools/awards/[year]': 'page',
}

const SEGMENT = '[A-Za-z0-9_-][A-Za-z0-9._-]*'
const PLAIN_PATH = new RegExp(`^/(?:${SEGMENT}(?:/${SEGMENT})*)?$`)
const CATEGORY = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const NOT_PUBLIC = new Set<string>([...LANG_VARIANTS, ...FOLDER_LANGS.map(folderOf), 'api'])
const PAGED_PREFIX = pagedTag('')

export function isPurgePath(path: string): boolean {
  return path.length <= 256 && PLAIN_PATH.test(path) && !NOT_PUBLIC.has(path.split('/')[1].toLowerCase())
}
export function isPurgeTag(tag: string): boolean {
  return tag === BROWSE_HOME_TAG || (tag.length <= 128 && tag.startsWith(PAGED_PREFIX) && CATEGORY.test(tag.slice(PAGED_PREFIX.length)))
}

export const purgeRequest = z.strictObject({
  paths: z.array(z.string().refine(isPurgePath)).max(REVALIDATE_CAP).default([]),
  patterns: z.array(
    z.strictObject({ path: z.string(), type: z.enum(['page', 'layout']) })
      .refine((p) => Object.hasOwn(PURGE_PATTERNS, p.path) && PURGE_PATTERNS[p.path] === p.type),
  ).max(Object.keys(PURGE_PATTERNS).length).default([]),
  tags: z.array(z.string().refine(isPurgeTag)).max(100).default([]),
}).refine((b) => b.paths.length + b.patterns.length + b.tags.length > 0)

/** Purges every entry once and says how many there were. */
export function runPurge({ paths, patterns, tags }: z.infer<typeof purgeRequest>): number {
  const once = { paths: new Set(paths), patterns: new Set(patterns.map((p) => p.path)), tags: new Set(tags) }
  for (const path of once.paths) revalidatePublicPath(path)
  for (const path of once.patterns) revalidatePublicPath(path, PURGE_PATTERNS[path])
  for (const tag of once.tags) revalidateTag(tag, { expire: 0 })
  return once.paths.size + once.patterns.size + once.tags.size
}
