import { describe, it, expect, vi } from 'vitest'

/**
 * A RETIRED ARGUMENT IS REFUSED, NEVER DROPPED (McpTool.retired, route.ts). The schema parse strips unknown keys, so an old
 * caller sending send_message's `offer_amount` (moved to make_offer, 2026-12-01) would otherwise send a plain message and be
 * told it succeeded. The refusal comes before the handler: nothing is sent.
 */
vi.mock('@/lib/ratelimit', () => ({
  rateLimit: vi.fn(async () => ({ success: true, remaining: 59, limit: 60, resetSec: 60, windowSec: 60 })),
}))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.7' }))
vi.mock('@/lib/api/auth', () => ({
  resolveApiKey: vi.fn(async () => ({
    ok: true,
    auth: { keyId: 'k', sellerId: '', profileId: 'p', scopes: new Set(['messages:read', 'messages:write']) },
    rate: { limit: 600, remaining: 599 },
  })),
  API_RATE_PER_MIN: 600,
  API_RATE_WINDOW_SEC: 60,
}))

const call = (name: string, args: Record<string, unknown>) =>
  new Request('https://eno.vn/api/mcp', {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: 'Bearer eno_live_x' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }),
  }) as never

describe('retired tool arguments', { timeout: 20_000 }, () => {
  it('send_message and contact_seller refuse offer_amount, naming make_offer, before anything runs', async () => {
    const { POST } = await import('./route')
    const { MESSAGING_TOOLS } = await import('@/lib/mcp/messaging-tools')
    const spies = ['send_message', 'contact_seller'].map((n) => vi.spyOn(MESSAGING_TOOLS.find((t) => t.name === n)!, 'handler'))
    for (const [name, args] of [
      ['send_message', { conversation_id: 'cv1', message: 'Would you take 4.5M?', offer_amount: 4_500_000 }],
      ['contact_seller', { listing_id: 'l1', message: 'Hi', offer_amount: 4_500_000 }],
      // make_offer's own name, sent to a message tool, is refused the same way (gate 2026-12-01).
      ['send_message', { conversation_id: 'cv1', message: 'Would you take 4.5M?', amount: 4_500_000 }],
      ['contact_seller', { listing_id: 'l1', message: 'Hi', amount: 4_500_000 }],
    ] as const) {
      const body = await (await POST(call(name, args))).json()
      expect(body.result.isError, name).toBe(true)
      const { error } = JSON.parse(body.result.content[0].text)
      expect(error.code, name).toBe('invalid_input')
      expect(error.message, name).toMatch(/make_offer.*Nothing was sent/)
    }
    for (const s of spies) expect(s).not.toHaveBeenCalled()
  })

  it('a null for the retired argument (a strict-mode client filling every field) is no refusal', async () => {
    const { POST } = await import('./route')
    const { MESSAGING_TOOLS } = await import('@/lib/mcp/messaging-tools')
    const spy = vi.spyOn(MESSAGING_TOOLS.find((t) => t.name === 'send_message')!, 'handler').mockResolvedValue({ message_id: 'm1', app_url: 'https://eno.vn/messages/cv1' })
    const body = await (await POST(call('send_message', { conversation_id: 'cv1', message: 'Hello', offer_amount: null }))).json()
    expect(body.result.isError).toBeUndefined()
    expect(spy).toHaveBeenCalledOnce()
  })
})
