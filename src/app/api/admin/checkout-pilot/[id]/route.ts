import { NextResponse } from 'next/server'
import { z } from 'zod'
import { route } from '@/lib/api/handler'
import { IS_SERVICES } from '@/lib/edition'
import { PilotError, cancel, load, markPaid, pageView, sayPaid, startPayment } from '@/lib/checkout-pilot/core'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const headers = { 'Cache-Control': 'private, no-store' }
const gone = () => NextResponse.json({ error: 'not_found' }, { status: 404, headers })

/** The checkout pilot's page data and its four buttons (src/lib/checkout-pilot/core.ts): admins only, like everything in it. */
export const GET = route({ auth: 'admin' }, async ({ params }) => {
  const s = IS_SERVICES ? null : await load(params.id ?? '')
  return s ? NextResponse.json({ checkout: pageView(s) }, { headers }) : gone()
})

export const POST = route({ auth: 'admin', body: z.object({ action: z.enum(['pay', 'said', 'paid', 'cancel']) }) }, async ({ params, body, admin }) => {
  if (IS_SERVICES) return gone()
  const id = params.id ?? ''
  try {
    const s = body.action === 'pay' ? await startPayment(id, admin) : body.action === 'said' ? await sayPaid(id, admin) : body.action === 'paid' ? await markPaid(id, admin) : await cancel(id)
    return NextResponse.json({ checkout: pageView(s) }, { headers })
  } catch (e) {
    if (e instanceof PilotError) return NextResponse.json({ error: e.code, message: e.message }, { status: e.code === 'not_found' ? 404 : 409, headers })
    throw e
  }
})
