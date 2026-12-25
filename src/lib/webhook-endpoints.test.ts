import { beforeEach, describe, expect, it, vi } from 'vitest'

// One way to register a webhook, whichever door asks: the same event names, and the count under the shop's lock.
const h = vi.hoisted(() => ({ steps: [] as string[], have: 0, events: '' }))
vi.mock('server-only', () => ({}))
vi.mock('next/server', async (orig) => ({ ...(await orig<typeof import('next/server')>()), after: () => {} }))
vi.mock('@/lib/ssrf', () => ({ assertSafeUrl: async () => {} }))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => null, getCurrentProfileId: async () => 'p1', getCurrentProfile: async () => ({ id: 'p1', accountType: 'business' }) }))
vi.mock('@/lib/api/auth', () => ({ resolveApiKey: async () => ({ ok: true, auth: { sellerId: 's1' }, rate: { limit: 600, remaining: 599, resetSec: 60 } }) }))
vi.mock('@/lib/db', () => ({
  db: {
    seller: { findUnique: async () => ({ id: 's1' }) },
    $transaction: async (fn: (tx: unknown) => unknown) => fn({
      $executeRaw: async (_s: TemplateStringsArray, key: string) => { h.steps.push(`lock ${key}`) },
      webhookEndpoint: {
        count: async () => { h.steps.push('count'); return h.have },
        create: async ({ data }: { data: { url: string; events: string } }) => {
          h.steps.push('create'); h.events = data.events
          return { id: 'w1', url: data.url, events: data.events, enabled: true, failureCount: 0, lastError: null, lastDeliveryAt: null, createdAt: new Date(0) }
        },
      },
    }),
  },
}))

const { webhookEvents } = await import('./webhook-endpoints')
const post = (events: unknown) => new Request('https://eno.vn/x', { method: 'POST', body: JSON.stringify({ url: 'https://shop.example/hook', events }) }) as never
const refusal = async (r: Response) => (r.ok ? null : String(r.status))
const doors: Record<string, (events: unknown) => Promise<string | null>> = {
  dashboard: async (e) => refusal(await (await import('@/app/api/webhooks/route')).POST(post(e))),
  'partner API': async (e) => refusal(await (await import('@/app/api/v1/webhooks/route')).POST(post(e))),
  MCP: async (events) => {
    const { TOOLS_BY_NAME } = await import('@/lib/mcp/tools')
    const auth = { keyId: 'k', sellerId: 's1', profileId: 'p1', scopes: new Set(['listings:write']) } as never
    return TOOLS_BY_NAME.get('register_webhook')!.handler(auth, { url: 'https://shop.example/hook', events }).then(() => null, (e: { code: string }) => e.code)
  },
}

beforeEach(() => { h.steps = []; h.have = 0; h.events = '' })

describe.each(Object.entries(doors))('%s', (_name, register) => {
  it('counts and creates under the shop\'s lock', async () => {
    expect(await register(['listing.created', 'listing.created', 'listing.deleted'])).toBeNull()
    expect(h.steps).toEqual(['lock webhooks:s1', 'count', 'create'])
    expect(h.events).toBe('listing.created listing.deleted')
  }, 20_000)
  it('["*"] is every event; an unknown name is refused, beside "*" too; the eleventh is refused', async () => {
    expect(await register(['*'])).toBeNull()
    expect(h.events).toBe('*')
    h.steps = []
    expect(await register(['*', 'listing.sold'])).not.toBeNull()
    expect(h.steps).toEqual([])
    h.have = 10
    expect(await register(['*'])).not.toBeNull()
    expect(h.steps).not.toContain('create')
  }, 20_000)
})

it('reads the forms the doors take', () => {
  for (const all of [undefined, null, '*', [], '', ['*']]) expect(webhookEvents(all)).toEqual({ events: '*' })
  expect(webhookEvents('listing.created, listing.updated')).toEqual({ events: 'listing.created listing.updated' })
  expect(webhookEvents({ a: 1 })).toEqual({ unknown: null })
})
