'use client'

import type { ReactNode } from 'react'
import { Button } from '@/components/ui/button'
import { ArrowUpRight } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { handleExternalClick } from '@/lib/native-browser'
import { buyPath, type BuyPlace } from '@/lib/shop-buy-link'
import { cn } from '@/lib/utils'

/**
 * "Buy at <shop>" (owner, 2026-12-24) — the public way to a shop's own page, for the AccessTrade shops eno runs
 * (src/lib/eno-run-sellers.ts isShopLinkSeller). Always the counted address (/api/buy/<id>), never the tracked link; always
 * `sponsored nofollow`; always with "Ad" and the commission sentence in reach (the box's own line here, the section's elsewhere).
 */
const REL = 'sponsored nofollow noopener'

/**
 * The listing page's action: Buy first, Chat now second (`children`), the disclosure under both. `shop` null → the children alone,
 * exactly as before. Pinned (a phone's bottom tier): the two share one row so the tier grows by its one disclosure line only. Chat keeps
 * a fixed width and Buy takes the rest, so a shop's name stays on one line (blind test 25 Dec 2026); a longer name may still wrap.
 */
export function ShopBuyBox({ shop, listingId, pinned = false, children }: { shop: string | null; listingId: string; pinned?: boolean; children: ReactNode }) {
  const { tr } = useLanguage()
  if (!shop) return <>{children}</>
  return (
    <div data-shop-buy="" className={cn('grid gap-2', pinned && 'max-md:grid-cols-[minmax(0,1fr)_8.25rem] max-md:has-[[data-resume]]:grid-cols-1')}>
      <Button asChild variant="cta" size="lg" className={cn('w-full min-h-11 whitespace-normal text-center', pinned && 'max-md:min-h-12 max-md:rounded-xl max-md:px-3 max-md:text-t-card max-md:font-semibold')}>
        <a href={buyPath(listingId, 'listing')} target="_blank" rel={REL} data-commission="true" onClick={handleExternalClick}>
          {tr('Buy at {shop}', 'Mua tại {shop}').replace('{shop}', shop)}
          <ArrowUpRight className="size-4" aria-hidden />
        </a>
      </Button>
      <div>{children}</div>
      <p data-commission-disclosure="" className="col-span-full text-t-meta text-body max-md:text-center">
        {tr('Ad · We may earn a commission, at no extra cost to you.', 'Quảng cáo · Chúng tôi có thể nhận hoa hồng, bạn không trả thêm.')}
      </p>
    </div>
  )
}

/** The text link of a table row or a shelf card. Its section carries the "Ad" line. `lang`: the section's own language, if fixed. */
export function ShopBuyLink({ listingId, shop, from, lang, short = false, className }: {
  listingId: string; shop: string; from: BuyPlace; lang?: 'en' | 'vi'; short?: boolean; className?: string
}) {
  const { tr } = useLanguage()
  const words = lang === 'vi' ? 'Mua tại {shop}' : lang === 'en' ? 'Buy at {shop}' : tr('Buy at {shop}', 'Mua tại {shop}')
  const full = words.replace('{shop}', shop)
  return (
    <a
      href={buyPath(listingId, from)} target="_blank" rel={REL} lang={lang} data-commission="true" onClick={handleExternalClick}
      aria-label={short ? full : undefined}
      className={cn('inline-flex min-h-11 items-center gap-1 text-sm font-semibold text-accent-foreground hover:underline', className)}
    >
      {short ? tr('Buy', 'Mua') : full} <ArrowUpRight className="inline size-4 shrink-0" aria-hidden />
    </a>
  )
}

/** The same counted link under its own words (a tour on Klook: src/lib/guide-tickets.ts). The caller prints the disclosure. */
export function ShopBuyAnchor({ id, from, label, lang }: { id: string; from: BuyPlace; label: string; lang: 'en' | 'vi' }) {
  return (
    <a
      href={buyPath(id, from)} target="_blank" rel={REL} lang={lang} data-commission="true" onClick={handleExternalClick}
      className="inline-flex min-h-11 items-center gap-1 text-base font-semibold text-accent-foreground hover:underline"
    >
      {label} <ArrowUpRight className="inline size-4 shrink-0" aria-hidden />
    </a>
  )
}
