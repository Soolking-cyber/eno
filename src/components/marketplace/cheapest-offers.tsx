import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Price } from '@/components/marketplace/price'
import { ShopBuyLink } from '@/components/marketplace/shop-buy-button'
import { Tr } from '@/context/language-context'
import { isShopLinkSeller } from '@/lib/eno-run-sellers'
import { PARTNER_STRIP } from '@/lib/partner-strip'
import type { SerializedListingCard } from '@/lib/types'

/** A card carries no shop name; the partner strip has it by the same pinned id. */
const shopName = (sellerId: string) => PARTNER_STRIP.find((p) => p.enoRunSellerId === sellerId)?.name ?? ''

/** Rows shown, and the fewest that still make a comparison. */
const ROWS = 5
const FLOOR = 2

/**
 * "Cheapest right now" on a model's price page (owner, 2026-12-24): the five lowest asks with who asks them, so a visitor from
 * Google compares and acts without opening each listing. ⛔ EVERY SELLER, BY PRICE ALONE — the page's own cheapest-first order: a
 * private seller's row stands where its price puts it and opens the listing; a shop's row also gets "Buy at". What a sale pays
 * eno never picks or orders a row (/legal/ranking #commission). The "Ad" line shows only when a row can earn.
 */
export function CheapestOffers({ listings, lang, low = 0 }: {
  listings: SerializedListingCard[]; lang: 'en' | 'vi'
  /** The bottom of the page's typical range: a price under half of it is a typo or a deposit, left out here (the grid still shows it). */
  low?: number
}) {
  const rows = listings.filter((l) => l.price > 0 && l.price >= low / 2).slice(0, ROWS)
  if (rows.length < FLOOR) return null
  const paid = rows.some((l) => l.isSponsored)
  return (
    <section aria-labelledby="cheapest-now" className="mt-6 max-w-3xl">
      <h2 id="cheapest-now" className="text-base font-semibold text-foreground"><Bilingual en="Cheapest right now" vi="Rẻ nhất hiện tại" /></h2>
      <ul className="mt-2 divide-y divide-border border-y border-border">
        {rows.map((l) => (
          <li key={l.id} data-sid={l.sellerId} className="flex items-center justify-between gap-4 py-2">
            <Link href={`/listings/${l.id}`} className="group min-w-0 flex-1">
              <Price native price={l.price} currency={l.currency} priceUnit="" dual={false} className="text-base font-semibold" />
              <span className="block truncate text-sm text-body group-hover:underline">{lang === 'vi' ? l.titleVi || l.title : l.title}</span>
              {/* ⛔ NOT <Tr text="Ad">: the machine Vietnamese of the bare word is "Ví dụ" (for example), seen in the 2026-12-24 preview. */}
              <span className="block text-t-meta text-body">
                {l.condition === 'new' ? <Bilingual en="New" vi="Mới" /> : l.condition ? <Bilingual en="Used" vi="Đã qua sử dụng" /> : null}
                {l.isSponsored && <>{l.condition ? ' · ' : ''}<Bilingual en="Ad" vi="Quảng cáo" /></>}
              </span>
            </Link>
            {isShopLinkSeller(l.sellerId)
              ? <ShopBuyLink listingId={l.id} shop={shopName(l.sellerId)} from="price" className="shrink-0" />
              : <Link href={`/listings/${l.id}`} className="inline-flex min-h-11 shrink-0 items-center text-sm font-semibold text-accent-foreground hover:underline"><Tr text="View listing" /></Link>}
          </li>
        ))}
      </ul>
      {paid && (
        <p data-commission-disclosure="" className="mt-2 text-t-meta text-body">
          <Bilingual en="Ad · We may earn a commission when you buy from a row marked Ad, at no extra cost to you. Rows are in price order." vi="Quảng cáo · Chúng tôi có thể nhận hoa hồng khi bạn mua từ dòng có nhãn Quảng cáo, bạn không phải trả thêm. Các dòng xếp theo giá." />
        </p>
      )}
    </section>
  )
}
