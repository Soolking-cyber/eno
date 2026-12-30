import 'server-only'
import { db } from '@/lib/db'
import type { ApiAuth } from '@/lib/api/auth'
import { MESSAGING_TOOLS } from '@/lib/mcp/messaging-tools'
import { ToolError, type McpTool } from '@/lib/mcp/tool-types'
import { TOOLS } from '@/lib/mcp/tools'
import { visibleSavedWhere } from '@/lib/saved-listings'

/**
 * WHAT /api/webmcp RUNS FOR THE SIGNED-IN VISITOR'S BROWSER AGENT (owner, 2026-12-31: "add all whats recommended as many as
 * possible") — the server half of SIGNED_IN_TOOLS in src/lib/webmcp-script.ts.
 *
 * ⛔ THE MCP SERVER'S OWN TOOLS, NOT COPIES: each one but the Saved list calls the /api/mcp tool named here, so its rules are
 * the ones an MCP agent already gets — the 🤖 AI label, no contact or payment details, no desk, support or teacher threads,
 * three unanswered messages at most, the daily budgets (shared: they are per person), a listing's owner check, the publish guards.
 * ⛔ LEFT OUT ON PURPOSE (told to the owner): making or accepting offers (binding), deleting, buying ads, webhooks, bulk writes.
 * ⛔ SHORT ANSWERS: Chrome's guidance is about 1,500 characters, so each is cut here to what an agent needs.
 */
const CHATS = 10
const MESSAGES = 12
/** The newest messages come whole: a condition or a question past the cut must not go unread before a reply. */
const WHOLE = 3
const LISTINGS = 10
const SAVED = 15

const cut = (s: string, max: number) => (s.length > max ? `${Array.from(s).slice(0, max).join('')}…` : s)

/** The visitor as an MCP caller: their own session, their own shop, only the scopes these tools use. */
async function visitorAuth(profileId: string): Promise<ApiAuth> {
  const seller = await db.seller.findUnique({ where: { ownerId: profileId }, select: { id: true } })
  return { keyId: 'webmcp', profileId, sellerId: seller?.id ?? '', scopes: new Set(['messages:read', 'messages:write', 'listings:read', 'listings:write']) }
}

/** One MCP tool, its input checked by its own schema as /api/mcp does. */
async function mcp(tools: readonly McpTool[], name: string, auth: ApiAuth, args: Record<string, unknown>): Promise<Record<string, unknown>> {
  const tool = tools.find((t) => t.name === name)
  if (!tool) throw new Error(`webmcp: no MCP tool ${name}`)
  const parsed = tool.input.safeParse(args)
  if (!parsed.success) throw new ToolError('invalid_input', parsed.error.issues.map((i) => `${i.path.join('.') || '(root)'}: ${i.message}`).join('; '))
  return (await tool.handler(auth, parsed.data as Record<string, unknown>)) as Record<string, unknown>
}
const chat = (name: string, auth: ApiAuth, args: Record<string, unknown>) => mcp(MESSAGING_TOOLS, name, auth, args)
const shop = (name: string, auth: ApiAuth, args: Record<string, unknown>) => {
  // ⛔ Without a shop `sellerId` is '': never a query with it.
  if (!auth.sellerId) throw new ToolError('no_shop', 'This account has no listings of its own yet. fill_post_form starts the first one.')
  return mcp(TOOLS, name, auth, args)
}

type Chat = { id: string; listing_title: string; listing_price: number | null; your_role: string; with: string; unread: number; last_message: string | null; last_message_at: string; last_offer: unknown }
type Message = { id: string; from: string; by_ai: boolean; kind: string; text: string; offer: unknown; sent_at: string }
type Row = { id: string; title: string; price: number; priceUnit: string; status: string; verified: boolean; views: number; contactCount: number }

type Run = (auth: ApiAuth, args: Record<string, unknown>) => Promise<Record<string, unknown>>
export const WEBMCP_RUN: Readonly<Record<string, Run>> = {
  list_my_chats: async (auth, args) => {
    const all = (await chat('list_conversations', auth, { unread_only: args.unread_only })).conversations as Chat[]
    return {
      chats: all.slice(0, CHATS).map((c) => ({
        chat_id: c.id, with: c.with, listing_title: cut(c.listing_title, 80), listing_price: c.listing_price, your_role: c.your_role, unread: c.unread,
        last_message: c.last_message === null ? null : cut(c.last_message, 100), last_message_at: c.last_message_at, last_offer: c.last_offer,
      })),
      more: all.length > CHATS,
    }
  },
  read_chat: async (auth, args) => {
    const t = await chat('get_conversation', auth, { conversation_id: args.chat_id })
    const all = t.messages as Message[]
    const l = t.listing as { id: string; title: string; price: number | null }
    return {
      chat_id: t.id, with: t.with, your_role: t.your_role, listing: { id: l.id, title: cut(l.title, 80), price: l.price },
      // An older offer still waiting for the visitor stays in: decline_offer needs its id.
      messages: all.filter((m, i) => i >= all.length - MESSAGES || (m.from === 'them' && (m.offer as { status?: string } | null)?.status === 'pending')).map((m) => ({ id: m.id, from: m.from, by_ai: m.by_ai, kind: m.kind, text: all.indexOf(m) >= all.length - WHOLE ? m.text : cut(m.text, 200), offer: m.offer, sent_at: m.sent_at })),
      earlier: all.length > MESSAGES,
    }
  },
  reply_in_chat: async (auth, args) => {
    const r = await chat('send_message', auth, { conversation_id: args.chat_id, message: args.message })
    return { message: `Sent, labelled as an AI assistant's (🤖 AI). The chat: ${r.app_url}` }
  },
  decline_offer: async (auth, args) => {
    const r = await chat('decline_offer', auth, { conversation_id: args.chat_id, message_id: args.offer_id })
    return { message: `Declined. The chat: ${r.app_url}` }
  },
  list_saved_listings: async (auth) => {
    const listing = await visibleSavedWhere()
    const rows = await db.savedListing.findMany({
      where: { profileId: auth.profileId, listing: { is: listing } },
      orderBy: [{ createdAt: 'desc' }, { listingId: 'asc' }],
      take: SAVED + 1,
      select: { listing: { select: { id: true, title: true, price: true, priceUnit: true, status: true, district: true, city: true } } },
    })
    return {
      listings: rows.slice(0, SAVED).map(({ listing: l }) => ({
        id: l.id, title: cut(l.title, 80), price: l.price, price_unit: l.priceUnit, status: l.status, place: [l.district, l.city].filter(Boolean).join(', '),
      })),
      more: rows.length > SAVED,
    }
  },
  list_my_listings: async (auth, args) => {
    const r = await shop('list_listings', auth, { limit: LISTINGS, cursor: args.cursor, status: args.status })
    return {
      listings: (r.listings as Row[]).map((l) => ({
        id: l.id, title: cut(l.title, 80), price: l.price, price_unit: l.priceUnit, status: l.status, public: l.verified && l.status !== 'hidden', views: l.views, leads: l.contactCount,
      })),
      next_cursor: r.next_cursor,
    }
  },
  // ⛔ THE WHOLE TEXT, never cut: update_my_listing replaces it whole, so an agent that saw a part would delete the rest.
  read_my_listing: async (auth, args) => {
    const l = (await shop('get_listing', auth, { id: args.listing_id })).listing as (Row & { description: string; condition: string | null; url: string }) | null
    if (!l) throw new ToolError('not_found', 'That listing is no longer there.')
    return {
      id: l.id, title: l.title, description: l.description, price: l.price, price_unit: l.priceUnit, condition: l.condition, status: l.status,
      public: l.verified && l.status !== 'hidden', url: l.url,
    }
  },
  update_my_listing: async (auth, args) => {
    const { listing_id, title, description, price, condition } = args
    if ([title, description, price, condition].every((v) => v === undefined)) throw new ToolError('invalid_input', 'Give at least one of title, description, price or condition.')
    const r = await shop('update_listing', auth, { id: listing_id, title, description, price, condition })
    return { message: `Saved${r.held ? ', but the listing is off the site until eno has checked it' : r.unpublished ? ', but the listing is not shown on the site' : ''}. The listing's id: ${String(listing_id)}` }
  },
  set_my_listing_status: async (auth, args) => {
    const r = await shop('set_listing_status', auth, { id: args.listing_id, status: args.status })
    // "active" is not yet "public": a listing can still be waiting for eno's check. A failed look says only what is known.
    const now = r.status === 'active' ? await shop('get_listing', auth, { id: args.listing_id }).catch(() => null) : null
    const waiting = (now?.listing as { verified?: boolean } | null | undefined)?.verified === false
    return { message: `The listing is now ${String(r.status)}${waiting ? ', but not public yet: it waits for a check by eno' : ''}.` }
  },
}

/** The answer a browser agent gets: the tool's, or `{ error }` with the reason (Chrome drops a thrown one's). */
export async function runWebmcpTool(profileId: string, name: string, args: Record<string, unknown>): Promise<Record<string, unknown>> {
  try {
    return await WEBMCP_RUN[name](await visitorAuth(profileId), args)
  } catch (e) {
    // The sentence, with the detail a refused edit names (such as the words to take out).
    if (e instanceof ToolError) return { error: e.detail ? `${e.message} (${e.detail})` : e.message }
    throw e
  }
}
