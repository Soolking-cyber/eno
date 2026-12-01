import { NextResponse } from 'next/server'
import { ApiError, route } from '@/lib/api/handler'
import { markPayerPaid } from '@/lib/checkout/order'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/** POST /api/buy/orders/[id]/paid — "I've paid": eno's admins are told to look for the transfer now (markPayerPaid). It
 *  starts nothing by itself. Not the buyer's order: 404; no longer waiting for a transfer: 409 order_closed. */
export const POST = route({ auth: 'userId' }, async ({ userId, params }) => {
  const out = await markPayerPaid(params.id ?? '', userId)
  if (!out.ok) throw new ApiError(out.code === 'order_closed' ? 'order_closed' : 'not_found', out.code === 'order_closed' ? 409 : 404)
  return NextResponse.json({ order: out.order }, { headers: { 'Cache-Control': 'private, no-store' } })
})
