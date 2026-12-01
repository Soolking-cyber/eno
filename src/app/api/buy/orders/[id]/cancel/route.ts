import { NextResponse } from 'next/server'
import { ApiError, route } from '@/lib/api/handler'
import { buyerCancel } from '@/lib/checkout/order'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/** POST /api/buy/orders/[id]/cancel — the buyer cancels an order they have not said they paid (buyerCancel). After
 *  "I've paid", or once paid, it is 409 order_closed: the money may be on its way, so they ask eno instead. */
export const POST = route({ auth: 'userId' }, async ({ userId, params }) => {
  const out = await buyerCancel(params.id ?? '', userId)
  if (!out.ok) throw new ApiError(out.code === 'order_closed' ? 'order_closed' : 'not_found', out.code === 'order_closed' ? 409 : 404)
  return NextResponse.json({ order: out.order }, { headers: { 'Cache-Control': 'private, no-store' } })
})
