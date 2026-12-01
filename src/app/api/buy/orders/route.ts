import { NextResponse } from 'next/server'
import { z } from 'zod'
import { route } from '@/lib/api/handler'
import { buyerOrders, buyerSchema, createProductOrder } from '@/lib/checkout/order'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const headers = { 'Cache-Control': 'private, no-store' }

/** GET /api/buy/orders — the signed-in buyer's "Buy now" orders, newest first (src/lib/checkout/order.ts). */
export const GET = route({ auth: 'userId' }, async ({ userId }) => NextResponse.json({ orders: await buyerOrders(userId) }, { headers }))

/**
 * POST /api/buy/orders — "Buy now" (owner 2026-12-01): a signed-in buyer orders one partner-shop product, paid by VietQR bank
 * transfer (createProductOrder). `expectedVnd` is the price the checkout page showed; a price that moved since is refused with
 * the new one, never charged silently. The same buyer pressing again gets their open order for the item back (200, existing).
 * Refusals: not_buyable 404 · price_changed 409 (+ amount_vnd) · bad_phone 400 · too_many_open 409 · rate_limited 429 ·
 * bank_unavailable 503.
 */
export const POST = route(
  {
    auth: 'userId',
    body: z.object({
      listingId: z.string().min(1).max(64),
      expectedVnd: z.number().int().positive(),
      buyer: buyerSchema,
      source: z.enum(['web', 'mcp']).default('web'),
      lang: z.enum(['en', 'vi']).default('en'),
    }),
  },
  async ({ userId, body }) => {
    const out = await createProductOrder({ profileId: userId, listingId: body.listingId, expectedVnd: body.expectedVnd, buyer: body.buyer, source: body.source, lang: body.lang })
    if (out.ok) return NextResponse.json({ order: out.order, existing: !!out.existing }, { status: out.existing ? 200 : 201, headers })
    switch (out.code) {
      case 'not_buyable': return NextResponse.json({ error: 'not_buyable' }, { status: 404, headers })
      case 'price_changed': return NextResponse.json({ error: 'price_changed', amount_vnd: out.amount_vnd }, { status: 409, headers })
      case 'bad_phone': return NextResponse.json({ error: 'bad_phone' }, { status: 400, headers })
      case 'too_many_open': return NextResponse.json({ error: 'too_many_open' }, { status: 409, headers })
      case 'rate_limited': return NextResponse.json({ error: 'rate_limited' }, { status: 429, headers })
      default: return NextResponse.json({ error: 'bank_unavailable' }, { status: 503, headers })
    }
  },
)
