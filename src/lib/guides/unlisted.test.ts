import { describe, expect, it, vi } from 'vitest'

/**
 * An UNLISTED guide (registry.ts UNLISTED_GUIDES — the GoPlus pair, owner 2026-12-16: "hide goplus article from indexing") is
 * still a page, but `noindex, nofollow`, and no list names it: not liveGuides() (the sitemap, its folder copies, the hubs,
 * llms.txt) and not the agent search.
 */
vi.stubEnv('NEXT_PUBLIC_SUPABASE_URL', 'https://sb.eno.test')
vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { GUIDES, UNLISTED_GUIDES, isGuideListed, isGuideLive, liveGuides } = await import('./registry')
const { libraryGuideMetadata } = await import('@/components/marketplace/library-guide')
const { matchGuides } = await import('@/lib/agent-search')

describe('unlisted guides', () => {
  const now = new Date('2026-12-20T00:00:00Z')

  it('the GoPlus pair: live pages, out of every list', () => {
    expect([...UNLISTED_GUIDES].sort()).toEqual(['goplus-rentals-ho-chi-minh-city', 'goplus-thue-nha'])
    const live = liveGuides(now).map((e) => e.slug)
    for (const slug of UNLISTED_GUIDES) {
      const e = GUIDES.find((x) => x.slug === slug)
      expect(e, slug).toBeTruthy()
      expect(isGuideLive(e!, now), `${slug} still renders`).toBe(true)
      expect(isGuideListed(e!)).toBe(false)
      expect(live).not.toContain(slug)
    }
    expect(live.length).toBeGreaterThan(0)
    expect(matchGuides('goplus rentals ho chi minh city', GUIDES, now).map((g) => g.url).join(' ')).not.toMatch(/goplus/)
  })

  it('its page says noindex, nofollow; a listed guide keeps the library robots', async () => {
    vi.setSystemTime(now)
    try {
      expect((await libraryGuideMetadata('goplus-rentals-ho-chi-minh-city', 'en')).robots).toEqual({ index: false, follow: false })
      expect((await libraryGuideMetadata('goplus-thue-nha', 'vi')).robots).toEqual({ index: false, follow: false })
      const listed = liveGuides(now).find((e) => e.lang === 'en')!
      expect((await libraryGuideMetadata(listed.slug, 'en')).robots).not.toMatchObject({ index: false })
    } finally {
      vi.useRealTimers()
    }
  })
})
