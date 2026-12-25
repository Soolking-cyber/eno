import { expect, it, vi } from 'vitest'

// A closed year stays closed, whatever is back in the review queue (the rest: awards.probe.test.ts, a real Postgres).
vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({ db: { schoolAwardYear: { findUnique: async () => ({ year: 2026 }) } } }))
vi.mock('./queries', async (orig) => ({ ...(await orig<typeof import('./queries')>()), queuedReviewCountIn: async () => 3 }))

const { finaliseAwards } = await import('./awards')

it('a second close answers "already", with reviews waiting or not', async () => {
  expect(await finaliseAwards(2026, 'cron', new Date('2027-02-01T00:00:00Z'))).toEqual({ ok: true, already: true, places: 0, slugs: [] })
})
