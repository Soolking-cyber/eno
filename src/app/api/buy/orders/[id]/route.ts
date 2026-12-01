import { NextResponse } from 'next/server'
import { ApiError, route } from '@/lib/api/handler'
import { buyerOrder } from '@/lib/checkout/order'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/** GET /api/buy/orders/[id] — one of the signed-in buyer's own orders, with its VietQR while it waits for the transfer.
 *  Anyone else's order is 404, the same as one that does not exist. */
export const GET = route({ auth: 'userId' }, async ({ userId, params }) => {
  const order = await buyerOrder(params.id ?? '', userId)
  if (!order) throw new ApiError('not_found', 404)
  return NextResponse.json({ order }, { headers: { 'Cache-Control': 'private, no-store' } })
})
