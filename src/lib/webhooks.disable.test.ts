import { beforeEach, describe, expect, it, vi } from 'vitest'

// The fifteenth failure in a row switches an endpoint off, and only while the count still says so: a delivery that
// succeeds between the count and the switch has set it back to 0, and the endpoint stays on.

type Row = Record<string, any>
const h = vi.hoisted(() => ({ row: { failureCount: 0, enabled: true }, successInBetween: false }))

vi.mock('server-only', () => ({}))
vi.mock('@/lib/ssrf', () => ({ safeFetch: async () => new Response(null, { status: 500 }) }))
vi.mock('@/lib/db', () => ({
  db: {
    webhookEndpoint: {
      findMany: async () => [{ id: 'w1', url: 'https://hooks.example/in', secret: 'whsec_c2VjcmV0', events: '*' }],
      update: async ({ data }: Row) => {
        if (data.failureCount?.increment) h.row.failureCount += data.failureCount.increment
        if ('enabled' in data) h.row.enabled = data.enabled
        const answer = { failureCount: h.row.failureCount }
        if (h.successInBetween) h.row.failureCount = 0
        return answer
      },
      updateMany: async ({ where, data }: Row) => {
        if (where.failureCount && h.row.failureCount < where.failureCount.gte) return { count: 0 }
        Object.assign(h.row, data)
        return { count: 1 }
      },
    },
  },
}))

const { dispatchListingEvent } = await import('./webhooks')

beforeEach(() => { h.row = { failureCount: 14, enabled: true }; h.successInBetween = false })

describe('switching a failing webhook off', () => {
  it('the fifteenth failure in a row switches it off', async () => {
    await dispatchListingEvent('listing.created', 'L1', 'shop-1')
    expect(h.row).toEqual({ failureCount: 15, enabled: false })
  })
  it('the fourteenth does not', async () => {
    h.row.failureCount = 13
    await dispatchListingEvent('listing.created', 'L1', 'shop-1')
    expect(h.row).toEqual({ failureCount: 14, enabled: true })
  })
  it('a success recorded in between keeps it on', async () => {
    h.successInBetween = true
    await dispatchListingEvent('listing.created', 'L1', 'shop-1')
    expect(h.row).toEqual({ failureCount: 0, enabled: true })
  })
})
