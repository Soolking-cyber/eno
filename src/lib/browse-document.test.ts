import { beforeEach, describe, expect, it, vi } from 'vitest'

/** The server's own first page for a filtered link (browse-document.ts): which language it asks in, and how much it will do at once. */
const answerFeed = vi.fn()
vi.mock('server-only', () => ({}))
vi.mock('@/app/api/listings/feed-answer', () => ({ answerFeed: (...a: unknown[]) => answerFeed(...a) }))
vi.mock('@/lib/log', () => ({ logError: vi.fn(), logInfo: vi.fn() }))
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...real, languageOfSegment: (s: Parameters<typeof real.languageOfSegment>[0]) => real.languageOfSegment(s, real.VI_PILOT_MARKETPLACE) }
})
const { serverFeed } = await import('./browse-document')
const S26 = 'category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26'
const asked = () => (answerFeed.mock.calls[0][0] as URLSearchParams).get('lang')

beforeEach(() => { answerFeed.mockReset(); answerFeed.mockResolvedValue({ body: { listings: [], total: 0 } }) })

describe('serverFeed', () => {
  it.each([['en', 'en'], ['vi', 'vi'], ['ko', 'ko'], ['zh-hans', 'zh-Hans'], ['zh-hant', 'zh-Hant']])('the folder %s asks for the language %s', async (segment, lang) => {
    expect(await serverFeed(segment, S26, new Headers())).toMatchObject({ search: S26, payload: { total: 0 } })
    expect(asked()).toBe(lang)
  })

  it('twelve reads at once, then the page goes out as it always has; a finished read makes room', async () => {
    const done: (() => void)[] = []
    answerFeed.mockImplementation(() => new Promise((r) => { done.push(() => r({ body: { listings: [], total: 0 } })) }))
    const first = Array.from({ length: 12 }, () => serverFeed('en', S26, new Headers()))
    expect(await serverFeed('en', S26, new Headers())).toBeNull()
    expect(answerFeed).toHaveBeenCalledTimes(12)
    done.forEach((f) => f())
    expect((await Promise.all(first)).every(Boolean)).toBe(true)
    answerFeed.mockResolvedValue({ body: { listings: [], total: 0 } })
    expect(await serverFeed('en', S26, new Headers())).not.toBeNull()
  })

  it('a failed read gives its place back', async () => {
    answerFeed.mockRejectedValue(new Error('down'))
    for (let i = 0; i < 15; i++) expect(await serverFeed('en', S26, new Headers())).toBeNull()
    expect(answerFeed).toHaveBeenCalledTimes(15)
  })
})
