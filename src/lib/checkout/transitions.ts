// ── "Buy now" order steps an admin takes (Admin › Catalogue › Orders) — pure, shared by order.ts and the admin buttons ──────

export const ADMIN_ACTIONS = ['paid', 'ordered', 'shipped', 'delivered', 'cancel', 'refunded'] as const
export type AdminAction = (typeof ADMIN_ACTIONS)[number]

export type Stamp = 'paidAt' | 'orderedAt' | 'shippedAt' | 'deliveredAt' | 'cancelledAt' | 'refundedAt'

/** From which STORED statuses each action may move an order, where to, its button, and what the admin must write down. */
export const TRANSITIONS: Record<AdminAction, { from: readonly string[]; to: string; stamp: Stamp; label: string; needs: string }> = {
  // A transfer is matched on a lapsed or a buyer-cancelled order too: money that arrived is never stranded.
  paid: { from: ['awaiting_transfer', 'cancelled'], to: 'paid', stamp: 'paidAt', label: 'Mark paid', needs: "Payer's name on the statement" },
  ordered: { from: ['paid'], to: 'ordered', stamp: 'orderedAt', label: 'Bought from store', needs: "Store's order number" },
  shipped: { from: ['ordered'], to: 'shipped', stamp: 'shippedAt', label: 'Shipped', needs: '' },
  delivered: { from: ['shipped'], to: 'delivered', stamp: 'deliveredAt', label: 'Delivered', needs: '' },
  // From shipped too: goods refused at the door go back to the store, and the buyer is refunded in full (gate 2026-12-01).
  // Delivered is final: a later return under the shop's policy is passed on by staff by hand (Quy chế Art. 3).
  cancel: { from: ['awaiting_transfer', 'paid', 'ordered', 'shipped'], to: 'cancelled', stamp: 'cancelledAt', label: 'Cancel', needs: 'Reason' },
  // Only an order that was paid and then cancelled is refunded — to the account the money came from.
  refunded: { from: ['cancelled'], to: 'refunded', stamp: 'refundedAt', label: 'Refunded', needs: "Refund transfer's reference" },
}

/** The steps open to an order now. `paid` on a cancelled order only when it was never paid — and it then stays cancelled with
 *  the payment recorded (order.ts adminOrderAction), so a refund follows; `refunded` only when it was paid. */
export function actionsFor(storedStatus: string, wasPaid: boolean): AdminAction[] {
  return ADMIN_ACTIONS.filter((a) => TRANSITIONS[a].from.includes(storedStatus))
    .filter((a) => !(a === 'paid' && storedStatus === 'cancelled' && wasPaid))
    .filter((a) => !(a === 'refunded' && !wasPaid))
}
