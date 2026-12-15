import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * ⛔ A CATEGORY PURGE REACHES ITS LATER PAGES, AND NO OTHER CATEGORY'S (2026-12-10, src/lib/category-pages.ts). `/c/teachers?page=2`
 * is the ISR entry `/en/c/teachers/~p/2`, which the path purge cannot name — and /c/teachers carries a purge that must withdraw a
 * profile (an identity decision, a takedown). Every later page carries its category's tag (category-pages-server.test.ts holds
 * that the render takes it), expired here; the paged ROUTE's tag would have expired every category's later pages on every
 * teacher save (teachers/revalidate.ts).
 */
const purged = vi.hoisted(() => [] as unknown[][])
vi.mock('next/cache', () => ({
  revalidatePath: (p: string, t?: string) => { purged.push(['path', p, t]) },
  revalidateTag: (tag: string, profile: unknown) => { purged.push(['tag', tag, profile]) },
}))

const { revalidatePublicPath, pagedCategoryOf } = await import('./revalidate-lang')

beforeEach(() => { purged.length = 0 })

describe('revalidatePublicPath — a category or district page\'s later pages', () => {
  it('/c/teachers: both variants, then the later pages of /c/teachers alone, at once', () => {
    revalidatePublicPath('/c/teachers')
    expect(purged).toEqual([['path', '/en/c/teachers', undefined], ['path', '/vi/c/teachers', undefined], ['tag', 'c-paged:teachers', { expire: 0 }]])
  })

  it('a district: its category\'s later pages (district pages carry the category\'s tag)', () => {
    revalidatePublicPath('/c/teachers/d7')
    expect(purged.at(-1)).toEqual(['tag', 'c-paged:teachers', { expire: 0 }])
  })

  it('the home page: both variants, and the hourly copy of its rows behind a filtered link (browse-route.ts)', () => {
    revalidatePublicPath('/')
    expect(purged).toEqual([['path', '/en', undefined], ['path', '/vi', undefined]]) // the switch off: as ever
    purged.length = 0; vi.stubEnv('ENO_BROWSE_SSR', '1')
    revalidatePublicPath('/')
    vi.unstubAllEnvs()
    expect(purged).toEqual([['path', '/en', undefined], ['path', '/vi', undefined], ['tag', 'browse-home', { expire: 0 }]])
  })

  it('any other path, and a pattern, purge nothing more', () => {
    revalidatePublicPath('/listings/x')
    revalidatePublicPath('/c/[category]', 'page')
    expect(purged.map(([, p]) => p)).toEqual(['/en/listings/x', '/vi/listings/x', '/[lang]/c/[category]'])
    for (const p of ['/c', '/c/x/y/z', '/listings/x', '/c/[category]', '/c/x/[district]']) expect(pagedCategoryOf(p), p).toBeNull()
    expect(pagedCategoryOf('/c/rentals/d2')).toBe('rentals')
  })
})
