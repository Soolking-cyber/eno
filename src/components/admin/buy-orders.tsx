import 'server-only'
import { logError } from '@/lib/log'
import { Alert } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Card } from '@/components/ui/card'
import { TriangleAlert } from '@/components/ui/icons'
import { formatMoneyFull } from '@/lib/vnd'
import { adminOrders } from '@/lib/checkout/order'
import { BuyOrderActions } from '@/components/admin/buy-order-actions'

/**
 * CATALOGUE › ORDERS — "Buy now" orders for partner shops' goods, paid by VietQR to eno's account (owner 2026-12-01). Every
 * open order (lapsed and buyer-cancelled ones too: a late transfer is still matched by its reference) and the rest of the
 * last 60 days, newest first. The steps, in order:
 *   1. Mark paid — the reference AND the amount are on the statement, and the PAYER'S NAME is the buyer's (a different name is
 *      the triangulation-fraud tell: call the buyer before going on);
 *   2. call the buyer's phone, check the listing is still live at the price paid (shown here), buy it from the store with the
 *      buyer's name, phone and address → Bought from store (the store's order number);
 *   3. Shipped, Delivered. Cancel at any point before shipping; a paid order that is cancelled is Refunded in full to the
 *      account the money came from — never to another one.
 * Server-rendered behind the Catalogue page's getAdmin(); the buttons' API re-checks it. Admin chrome: English only.
 */
const utc = (iso: string) => `${iso.slice(0, 16).replace('T', ' ')} UTC`
const STATUS: Record<string, { label: string; variant: 'warning' | 'neutral' | 'success' | 'brand' }> = {
  awaiting_transfer: { label: 'Awaiting transfer', variant: 'warning' },
  expired: { label: 'Lapsed', variant: 'neutral' },
  paid: { label: 'Paid — buy it', variant: 'brand' },
  ordered: { label: 'Bought from store', variant: 'brand' },
  shipped: { label: 'Shipped', variant: 'brand' },
  delivered: { label: 'Delivered', variant: 'success' },
  cancelled: { label: 'Cancelled', variant: 'neutral' },
  refunded: { label: 'Refunded', variant: 'neutral' },
}

export async function BuyOrders() {
  let orders: Awaited<ReturnType<typeof adminOrders>>
  try {
    orders = await adminOrders()
  } catch (e) {
    logError(e, { op: 'admin.buyOrders' })
    return (
      <Alert tone="destructive" icon={<TriangleAlert className="h-4 w-4" />} title="The orders could not be read">
        The database read failed — reload.
      </Alert>
    )
  }
  return (
    <section aria-labelledby="buy-orders-title" className="space-y-3">
      <div>
        <h2 id="buy-orders-title" className="text-base font-semibold text-foreground">Buy now orders</h2>
        <p className="text-sm text-muted-foreground">
          Mark paid only when the reference, the amount and the payer&apos;s name on the statement all match. Then call the buyer,
          check the listing is still live at the price paid, and buy it from the store in the buyer&apos;s name and address.
          Refunds go only to the account the money came from.
        </p>
      </div>
      {orders.length === 0 ? (
        <p className="text-sm text-muted-foreground">No orders yet.</p>
      ) : (
        <ul className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {orders.map((o) => {
            const st = STATUS[o.status] ?? { label: o.status, variant: 'neutral' as const }
            const moved = o.listingNow && (!o.listingNow.live || o.listingNow.amountVnd !== o.amountVnd)
            return (
              <li key={o.id}>
                <Card className="space-y-1.5 p-3 text-sm">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono font-semibold text-foreground">{o.reference}</span>
                    <span className="font-semibold tabular-nums text-foreground">{formatMoneyFull(o.amountVnd, '₫')}</span>
                    <Badge variant={st.variant}>{st.label}</Badge>
                    {o.payerPaidAt && o.storedStatus === 'awaiting_transfer' && <Badge variant="warning">Buyer says paid {utc(o.payerPaidAt)}</Badge>}
                    {o.storedStatus === 'cancelled' && o.paidAt && <Badge variant="warning">Paid — refund owed</Badge>}
                  </div>
                  <p className="text-foreground">
                    <a className="underline" href={`/listings/${encodeURIComponent(o.listingId)}`} target="_blank" rel="noreferrer">{o.title}</a> · {o.store}
                  </p>
                  {(moved || !o.listingNow) && (
                    <p className="text-xs font-semibold text-destructive">
                      {!o.listingNow ? 'The listing is gone.' : !o.listingNow.live ? 'The listing is no longer live.' : `The price is now ${formatMoneyFull(o.listingNow.amountVnd, '₫')}.`} Check with the store before buying.
                    </p>
                  )}
                  <p className="text-xs text-foreground">
                    {o.buyerName} · <a className="underline" href={`tel:${o.buyerPhone}`}>{o.buyerPhone}</a>{o.buyerEmail ? ` · ${o.buyerEmail}` : ''}
                  </p>
                  <p className="text-xs text-foreground">{o.address}{o.note ? ` — “${o.note}”` : ''}</p>
                  <p className="text-xs text-muted-foreground">
                    To {o.receiver} · {o.source === 'mcp' ? 'from an AI chat · ' : ''}ordered {utc(o.createdAt)}{o.status === 'awaiting_transfer' ? ` · expires ${utc(o.expiresAt)}` : ''}
                  </p>
                  {o.adminNote && <pre className="whitespace-pre-wrap rounded-lg bg-muted p-2 text-xs text-muted-foreground">{o.adminNote}</pre>}
                  <BuyOrderActions id={o.id} reference={o.reference} storedStatus={o.storedStatus} wasPaid={!!o.paidAt} />
                </Card>
              </li>
            )
          })}
        </ul>
      )}
    </section>
  )
}
