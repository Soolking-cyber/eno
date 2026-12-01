import type { Metadata } from 'next'
import { SITE_NAME } from '@/lib/edition'
import { langMetadata, type LangParams } from '@/lib/lang-metadata'
import { OrderClient } from './order-client'

export const dynamic = 'force-dynamic'

const METADATA: Metadata = { title: `Your order | ${SITE_NAME}`, robots: { index: false, follow: false } }
export async function generateMetadata({ params }: LangParams): Promise<Metadata> {
  return langMetadata(params, METADATA, { title: `Đơn hàng của bạn | ${SITE_NAME}` })
}

/** /orders/[id] — a buyer's own "Buy now" order (src/lib/checkout/order.ts): its VietQR while it waits for the transfer, then
 *  where it is. Signed in as the buyer only; anyone else gets "not found". */
export default async function OrderPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params
  return <OrderClient id={id} />
}
