import { beforeEach, describe, expect, it, vi } from 'vitest'
import { join, relative, sep } from 'node:path'
import { readdirSync } from 'node:fs'

/**
 * ⛔ A CATEGORY PURGE REACHES ITS LATER PAGES (2026-12-10, src/lib/category-pages.ts). `/c/teachers?page=2` is the ISR entry
 * `/en/c/teachers/~p/2`, which the path purge cannot name — and /c/teachers carries a purge that must withdraw a profile
 * (an identity decision, a takedown). The paged route's own pattern does it; this checks the tag against Next's own derivation
 * from the real route files, so moving them cannot quietly turn the purge into a no-op.
 */
const purged = vi.hoisted(() => [] as [string, string | undefined][])
vi.mock('next/cache', () => ({ revalidatePath: (p: string, t?: string) => { purged.push([p, t]) } }))

const { revalidatePublicPath, pagedRouteOf } = await import('./revalidate-lang')

beforeEach(() => { purged.length = 0 })

describe('revalidatePublicPath — a category or district page\'s later pages', () => {
  it('/c/teachers: both variants, then every category\'s later pages by the paged route\'s pattern', () => {
    revalidatePublicPath('/c/teachers')
    expect(purged).toEqual([['/en/c/teachers', undefined], ['/vi/c/teachers', undefined], ['/[lang]/c/[category]/(index)/~p/[page]', 'page']])
  })

  it('a district: the district pages\' later pages', () => {
    revalidatePublicPath('/c/teachers/d7')
    expect(purged.at(-1)).toEqual(['/[lang]/c/[category]/[district]/~p/[page]', 'page'])
  })

  it('any other path, and a pattern, purge nothing more', () => {
    revalidatePublicPath('/listings/x')
    revalidatePublicPath('/c/[category]', 'page')
    revalidatePublicPath('/')
    expect(purged.map(([p]) => p)).toEqual(['/en/listings/x', '/vi/listings/x', '/[lang]/c/[category]', '/en', '/vi'])
    for (const p of ['/c', '/c/x/y/z', '/listings/x', '/c/[category]']) expect(pagedRouteOf(p), p).toBeNull()
  })

  it('the pattern is a tag each paged page really carries (Next\'s own derivation from the route files)', async () => {
    const { getImplicitTags } = await import('next/dist/server/lib/implicit-tags')
    const root = join(process.cwd(), 'src/app')
    const cases: [string, string, string][] = [
      ['[lang]/c/[category]/(index)/~p/[page]', '/c/teachers', '/en/c/teachers/~p/2'],
      ['[lang]/c/[category]/[district]/~p/[page]', '/c/teachers/d7', '/vi/c/teachers/d7/~p/3'],
    ]
    for (const [dir, path, pathname] of cases) {
      expect(readdirSync(join(root, dir))).toContain('page.tsx')
      const routeKey = '/' + relative(root, join(root, dir, 'page')).split(sep).join('/')
      const { tags } = await getImplicitTags(routeKey, pathname, null)
      expect(tags, routeKey).toContain(`_N_T_${pagedRouteOf(path)}/page`)
    }
  })
})
