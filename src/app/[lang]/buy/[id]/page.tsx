import type { Metadata } from 'next'
import { SITE_NAME } from '@/lib/edition'
import { langMetadata, type LangParams } from '@/lib/lang-metadata'
import { buyNowItem } from '@/lib/checkout/order'
import { logError } from '@/lib/log'
import { BuyClient } from './buy-client'

export const dynamic = 'force-dynamic'

const METADATA: Metadata = { title: `Checkout | ${SITE_NAME}`, robots: { index: false, follow: false } }
export async function generateMetadata({ params }: LangParams): Promise<Metadata> {
  return langMetadata(params, METADATA, { title: `Thanh toán | ${SITE_NAME}` })
}

/**
 * /buy/[id] — "Buy now" for a partner shop's product (owner 2026-12-01; src/lib/checkout). The item as it can be bought now
 * (price read here, sent back with the order so a price that moved since is refused, never charged), then — signed in — the
 * delivery form; the order page that follows shows the VietQR. `?src=mcp` marks a checkout opened from an AI chat's card.
 * Not a Buy now listing (any more): the page says so and links back to the listing.
 */
export default async function BuyPage({ params, searchParams }: { params: Promise<{ id: string }>; searchParams?: Promise<{ src?: string | string[] }> }) {
  const { id } = await params
  const sp = await searchParams
  const item = await buyNowItem(id).catch((e: unknown) => { logError(e, { op: 'buy.page' }); return null })
  return <BuyClient listingId={id} item={item} source={sp?.src === 'mcp' ? 'mcp' : 'web'} />
}
