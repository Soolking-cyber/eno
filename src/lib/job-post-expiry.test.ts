import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * Job posts whose poster is away leave the listings (owner, 2026-12-10). What these pin: only person-written live job posts
 * (never an imported one), only when the owner has neither signed in nor written within the window, the write is the
 * 'expired' status a Relist can undo, and every page that showed the post is purged.
 */
const h = vi.hoisted(() => ({
  sql: '' as string, values: [] as unknown[],
  rows: [] as { id: string; title: string | null; ownerId: string | null; locale: string | null }[],
  bells: [] as Record<string, unknown>[], purged: [] as string[], reindexed: [] as string[], events: [] as unknown[][],
}))

vi.mock('@/lib/db', () => ({
  db: {
    $queryRaw: vi.fn(async (sql: { text?: string; sql?: string; values?: unknown[] }) => {
      h.sql = String(sql.text ?? sql.sql ?? '')
      h.values = sql.values ?? []
      return h.rows
    }),
    notification: { createMany: vi.fn(async (a: { data: Record<string, unknown>[]; skipDuplicates?: boolean }) => { expect(a.skipDuplicates).toBe(true); h.bells.push(...a.data); return { count: a.data.length } }) },
  },
}))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (p: string) => h.purged.push(p) }))
vi.mock('@/lib/listing-index', () => ({ reindexListing: async (id: string) => { h.reindexed.push(id) } }))
vi.mock('@/lib/webhooks', () => ({ dispatchListingEvent: async (...a: unknown[]) => { h.events.push(a) } }))

const { expireAwayJobPosts, JOB_POSTER_AWAY_DAYS, JOB_EXPIRED_NOTICE_COPY } = await import('./job-post-expiry')
const flat = (s: string) => s.replace(/\s+/g, ' ')

beforeEach(() => {
  h.sql = ''; h.values = []; h.rows = []; h.bells = []; h.purged = []; h.reindexed = []; h.events = []
})

describe('expireAwayJobPosts', () => {
  it('⛔ person-written live job posts only, poster away by BOTH signs, older than the window — set to expired', async () => {
    await expireAwayJobPosts()
    const sql = flat(h.sql)
    expect(sql).toContain(`UPDATE "Listing" l SET "status" = 'expired'`)
    expect(sql).toContain(`l."status" = 'active' AND l."listingType" = 'job' AND l."affiliateUrl" IS NULL`)
    expect(sql).toContain(`l."postedAt" <`)
    expect(sql).toContain(`JOIN "Profile" p ON p."id" = s."ownerId"`) // an ownerless importer never matches
    expect(sql).toContain(`(p."lastSeenAt" IS NULL OR p."lastSeenAt" <`)
    expect(sql).toContain(`NOT EXISTS (SELECT 1 FROM "Message" m WHERE m."senderProfileId" = p."id"`)
    expect(sql).toContain(`RETURNING l."id", l."title"`)
    expect(JOB_POSTER_AWAY_DAYS).toBe(30)
    expect(sql).toContain(`now() - interval '${JOB_POSTER_AWAY_DAYS} days'`)
    expect(h.values).toEqual([]) // no bound parameters: the window is a literal
  })

  it('nothing expired → nothing purged', async () => {
    expect(await expireAwayJobPosts()).toEqual([])
    expect(h.purged).toEqual([])
    expect(h.bells).toEqual([])
  })

  it('each expired post leaves its cached page, the index and the partner webhooks; the home and jobs pages are purged once', async () => {
    h.rows = [{ id: 'a', title: 'English teacher', ownerId: 'u1', locale: 'vi' }, { id: 'b', title: null, ownerId: 'u2', locale: 'en' }]
    expect(await expireAwayJobPosts(new Date('2026-12-11T02:00:00Z'))).toEqual(['a', 'b'])
    expect(h.purged).toEqual(['/listings/a', '/listings/b', '/', '/c/jobs'])
    expect(h.reindexed).toEqual(['a', 'b'])
    expect(h.events).toEqual([
      ['listing.status_changed', 'a', undefined, { status: 'expired' }],
      ['listing.status_changed', 'b', undefined, { status: 'expired' }],
    ])
  })

  it('⛔ each poster gets ONE bell for the day, in their language, naming the post and pointing at My listings', async () => {
    h.rows = [{ id: 'a', title: 'English teacher', ownerId: 'u1', locale: 'vi' }, { id: 'b', title: null, ownerId: 'u2', locale: 'en' }, { id: 'c', title: 'x', ownerId: null, locale: null }]
    await expireAwayJobPosts(new Date('2026-12-11T02:00:00Z'))
    expect(h.bells).toEqual([
      { id: 'job-expired-a-2026-12-11', recipientId: 'u1', type: 'system', title: 'English teacher', body: JOB_EXPIRED_NOTICE_COPY.body.vi, listingId: 'a', url: '/dashboard/listings' },
      { id: 'job-expired-b-2026-12-11', recipientId: 'u2', type: 'system', title: 'Your job post', body: JOB_EXPIRED_NOTICE_COPY.body.en, listingId: 'b', url: '/dashboard/listings' },
    ])
    expect(JOB_EXPIRED_NOTICE_COPY.body.en).toContain(`${JOB_POSTER_AWAY_DAYS} days`)
    expect(JOB_EXPIRED_NOTICE_COPY.body.vi).toContain(`${JOB_POSTER_AWAY_DAYS} ngày`)
    for (const b of Object.values(JOB_EXPIRED_NOTICE_COPY.body)) expect(b.length).toBeLessThanOrEqual(114) // the bell's three lines (apply-by-notice.ts)
  })
})
