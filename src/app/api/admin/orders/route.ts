import { NextResponse } from 'next/server'
import { z } from 'zod'
import { ApiError, route } from '@/lib/api/handler'
import { ADMIN_ACTIONS, adminOrderAction } from '@/lib/checkout/order'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * POST /api/admin/orders — Admin › Orders: move one "Buy now" order a step (src/lib/checkout/order.ts adminOrderAction).
 *   paid       the transfer is in the account — `note` = the payer's name as the statement shows it (it must be the buyer)
 *   ordered    bought from the store — `note` = the store's order number
 *   shipped · delivered
 *   cancel     `note` = the reason (from awaiting transfer, paid or ordered)
 *   refunded   a paid order that was cancelled — `note` = the refund transfer's reference, to the account the money came from
 * Every step is a conditional update: a second press, or another admin's, is 409 bad_transition.
 */
export const POST = route(
  { auth: 'admin', body: z.object({ id: z.string().min(1).max(64), action: z.enum(ADMIN_ACTIONS), note: z.string().max(300).optional() }) },
  async ({ admin, body }) => {
    const out = await adminOrderAction(body.id, body.action, admin, body.note)
    if (!out.ok) {
      if (out.code === 'not_found') throw new ApiError('not_found', 404)
      if (out.code === 'note_required') throw new ApiError('note_required', 400)
      throw new ApiError('bad_transition', 409)
    }
    return NextResponse.json(out)
  },
)
