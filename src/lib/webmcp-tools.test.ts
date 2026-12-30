import { beforeEach, describe, expect, it, vi } from 'vitest'
import { SIGNED_IN_TOOLS } from './webmcp-script'

/** /api/webmcp's tools (src/lib/webmcp-tools.ts): the MCP server's own, run for the visitor, answered short. */
const h = vi.hoisted(() => ({ seller: { id: 'shop-1' } as { id: string } | null, calls: [] as { name: string; auth: Record<string, unknown>; args: unknown }[], answers: {} as Record<string, unknown>, saved: [] as unknown[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({ db: { seller: { findUnique: async () => h.seller }, savedListing: { findMany: async () => h.saved } } }))
vi.mock('@/lib/saved-listings', () => ({ visibleSavedWhere: async () => ({}) }))
vi.mock('@/lib/mcp/messaging-tools', async () => ({ MESSAGING_TOOLS: await fakes(['list_conversations', 'get_conversation', 'send_message', 'decline_offer']) }))
vi.mock('@/lib/mcp/tools', async () => ({ TOOLS: await fakes(['list_listings', 'get_listing', 'update_listing', 'set_listing_status']) }))
async function fakes(names: string[]) {
  const { z } = await import('zod')
  return names.map((name) => ({ name, input: z.record(z.string(), z.unknown()), handler: async (auth: Record<string, unknown>, args: unknown) => {
    h.calls.push({ name, auth, args })
    const a = h.answers[name]
    if (a instanceof Error) throw a
    return a
  } }))
}
const { WEBMCP_RUN, runWebmcpTool } = await import('./webmcp-tools')
const { ToolError } = await import('@/lib/mcp/tool-types')

beforeEach(() => { h.seller = { id: 'shop-1' }; h.calls = []; h.answers = {}; h.saved = [] })

describe('the visitor\'s WebMCP tools', () => {
  it('one entry for each tool the script offers', () => {
    expect(Object.keys(WEBMCP_RUN).sort()).toEqual(SIGNED_IN_TOOLS.map((t) => t.name).sort())
  })

  it('run as the visitor and their own shop', async () => {
    h.answers.set_listing_status = { id: 'l1', status: 'sold' }
    expect(await runWebmcpTool('me', 'set_my_listing_status', { listing_id: 'l1', status: 'sold' })).toEqual({ message: 'The listing is now sold.' })
    expect(h.calls[0]).toMatchObject({ name: 'set_listing_status', auth: { profileId: 'me', sellerId: 'shop-1' }, args: { id: 'l1', status: 'sold' } })
  })

  it('back on sale but waiting for a check: says it is not public yet', async () => {
    h.answers.set_listing_status = { id: 'l1', status: 'active' }
    h.answers.get_listing = { listing: { verified: false } }
    expect((await runWebmcpTool('me', 'set_my_listing_status', { listing_id: 'l1', status: 'active' })).message).toContain('not public yet')
    h.answers.get_listing = { listing: { verified: true } }
    expect((await runWebmcpTool('me', 'set_my_listing_status', { listing_id: 'l1', status: 'active' })).message).toBe('The listing is now active.')
  })

  it('without a shop, no listing tool runs a query', async () => {
    h.seller = null
    for (const [name, args] of [['list_my_listings', {}], ['read_my_listing', { listing_id: 'l1' }], ['update_my_listing', { listing_id: 'l1', price: 5 }], ['set_my_listing_status', { listing_id: 'l1', status: 'sold' }]] as const) {
      expect((await runWebmcpTool('me', name, args)).error).toContain('no listings')
    }
    expect(h.calls).toEqual([])
  })

  it('answers are short: 10 chats, the last 12 messages and an older open offer, long text cut', async () => {
    const chat = { id: 'c', listing_title: 't', listing_price: 1, your_role: 'buyer', with: 'An', unread: 0, last_message: 'm'.repeat(140), last_message_at: 'd', last_offer: null }
    h.answers.list_conversations = { conversations: Array.from({ length: 12 }, () => chat) }
    const chats = await runWebmcpTool('me', 'list_my_chats', {}) as { chats: { last_message: string }[]; more: boolean }
    expect(chats.chats).toHaveLength(10)
    expect(chats.more).toBe(true)
    expect(chats.chats[0].last_message).toHaveLength(101)
    h.answers.get_conversation = { id: 'c', with: 'An', your_role: 'buyer', listing: { id: 'l', title: 't', price: 1 }, messages: Array.from({ length: 20 }, (_, i) => ({ id: `m${i}`, from: 'them', by_ai: false, kind: 'text', text: 'x'.repeat(900), offer: i === 2 ? { amount: 5, status: 'pending' } : i === 3 ? { amount: 5, status: 'declined' } : null, sent_at: 'd' })) }
    const read = await runWebmcpTool('me', 'read_chat', { chat_id: 'c' }) as { messages: { id: string; text: string }[]; earlier: boolean }
    expect(read.messages.map((m) => m.id)).toEqual(['m2', ...Array.from({ length: 12 }, (_, i) => `m${i + 8}`)])
    expect(read.messages.map((m) => m.text.length)).toEqual([...Array.from({ length: 10 }, () => 201), 900, 900, 900])
    expect(read.earlier).toBe(true)
    expect(h.calls.at(-1)).toMatchObject({ args: { conversation_id: 'c' } })
  })

  it('a refusal is its sentence and detail; anything else is thrown for the route to log', async () => {
    h.answers.send_message = new ToolError('waiting_for_reply', 'Wait for the other side to reply.')
    expect(await runWebmcpTool('me', 'reply_in_chat', { chat_id: 'c', message: 'hi' })).toEqual({ error: 'Wait for the other side to reply.' })
    h.answers.update_listing = new ToolError('banned', 'Take these words out.', 'title:zalo')
    expect(await runWebmcpTool('me', 'update_my_listing', { listing_id: 'l', title: 'zalo' })).toEqual({ error: 'Take these words out. (title:zalo)' })
    h.answers.send_message = new Error('db down')
    await expect(runWebmcpTool('me', 'reply_in_chat', { chat_id: 'c', message: 'hi' })).rejects.toThrow('db down')
  })

  it('the visitor\'s own listing is read whole: an edit replaces the whole text', async () => {
    const description = 'd'.repeat(4000)
    h.answers.get_listing = { listing: { id: 'l', title: 't', description, price: 5, priceUnit: 'VND', condition: 'used', status: 'hidden', verified: true, url: 'u' } }
    expect(await runWebmcpTool('me', 'read_my_listing', { listing_id: 'l' })).toMatchObject({ description, public: false })
  })

  it('an edit that takes the listing off the site says so', async () => {
    h.answers.update_listing = { held: true, unpublished: false, listing: null }
    expect((await runWebmcpTool('me', 'update_my_listing', { listing_id: 'l', price: 5 })).message).toContain('off the site')
  })

  it('an edit names something to change', async () => {
    expect((await runWebmcpTool('me', 'update_my_listing', { listing_id: 'l' })).error).toContain('at least one')
    expect(h.calls).toEqual([])
  })
})
