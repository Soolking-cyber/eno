import { beforeEach, describe, expect, it, vi } from 'vitest'

const calls = vi.hoisted(() => ({ saved: [] as Record<string, unknown>[] }))
vi.mock('@/lib/db', () => ({ db: { seller: { findUnique: async () => ({ id: 's1' }) } } }))
vi.mock('@/lib/api/handler', () => ({
  route: (_options: unknown, handler: (ctx: unknown) => unknown) => (req: Request) => handler({ req, profile: { id: 'p1' } }),
  ApiError: Error,
}))
vi.mock('@/lib/core/seller', () => ({
  updateSellerCore: async (_seller: string, _profile: string, body: Record<string, unknown>) => {
    calls.saved.push(body)
    return { ok: true }
  },
}))
const { PATCH } = await import('./route')
beforeEach(() => { calls.saved = [] })

describe('seller web editor compatibility', () => {
  it.each([
    [{ bio: 'New', idNumber: '' }, { bio: 'New' }],
    [{ bio: 'New' }, { bio: 'New' }],
    [{ idNumber: null }, { idNumber: null }],
    [{ idNumber: '000000000002' }, { idNumber: '000000000002' }],
  ])('preserves omitted or legacy blank numbers and forwards explicit edits %#', async (body, expected) => {
    const req = new Request('http://local.test/api/seller', { method: 'PATCH', body: JSON.stringify(body) })
    await (PATCH as unknown as (r: Request) => Promise<unknown>)(req)
    expect(calls.saved).toEqual([expected])
  })
})
