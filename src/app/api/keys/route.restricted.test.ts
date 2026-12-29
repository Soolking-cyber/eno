import { beforeEach, describe, expect, it, vi } from 'vitest'

/** A held or suspended business gets no new API key — "Sign in with eno"'s rule (oauth-grant.ts eligibleShop, run for real). */
const h = vi.hoisted(() => ({ state: 'good_standing', created: 0, live: 0, steps: [] as string[] }))
vi.mock('@/lib/admin', () => ({ getCurrentProfile: async () => ({ id: 'p1', accountType: 'business' }) }))
vi.mock('@/lib/db', () => {
  const tx = {
    $executeRaw: async (_: TemplateStringsArray, name: string) => { h.steps.push(`lock ${name}`) },
    apiKey: { count: async () => { h.steps.push('count'); return h.live }, create: async () => { h.steps.push('create'); h.created += 1; return { id: 'k1' } } },
  }
  return { db: {
    $transaction: async (run: (t: typeof tx) => unknown) => run(tx),
    profile: { findUnique: async () => ({ accountType: 'business', enforcementState: h.state }) },
    seller: { findUnique: async () => ({ id: 'shop1', name: 'Shop' }) },
    apiKey: { findMany: async () => [{ id: 'k0' }] },
  } }
})
vi.mock('@/lib/api/auth', () => ({ generateApiKey: () => ({ secret: 's', prefix: 'p', hashedKey: 'h' }) }))

const { GET, POST } = await import('./route')
const post = () => POST(new Request('https://eno.vn/api/keys', { method: 'POST', body: '{}' }) as never)
beforeEach(() => { h.state = 'good_standing'; h.created = 0; h.live = 0; h.steps = [] })

describe('POST /api/keys', () => {
  it.each(['held', 'suspended'])('⛔ %s: 403 restricted, nothing made; the existing keys are still listed', async (state) => {
    h.state = state
    const res = await post()
    expect(res.status).toBe(403)
    expect(await res.json()).toEqual({ error: 'restricted' })
    expect(h.created).toBe(0)
    expect(await (await GET()).json()).toEqual({ keys: [{ id: 'k0' }] })
  })
  it.each(['good_standing', 'warned', 'throttled'])('%s: a key is made', async (state) => {
    h.state = state
    expect((await post()).status).toBe(201)
    expect(h.created).toBe(1)
  })
  it('takes the shop\'s lock, then counts, then makes; ten are the limit', async () => {
    h.live = 9
    expect((await post()).status).toBe(201)
    expect(h.steps).toEqual(['lock api-keys:shop1', 'count', 'create'])
    h.live = 10
    const res = await post()
    expect([res.status, await res.json()]).toEqual([400, { error: 'too_many_keys', max: 10 }])
    expect(h.created).toBe(1)
  })
})
