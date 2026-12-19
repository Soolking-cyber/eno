'use client'

import Link from 'next/link'
import { Star, ChevronRight, ShieldCheck, CheckCircle2, MessageCircle } from "@/components/ui/icons"
import { useLanguage, Tr } from '@/context/language-context'
import { Badge } from '@/components/ui/badge'
import { getInitials } from '@/lib/utils'
import { RatingValue } from './rating-value'
import { PDP_SECTION_TITLE } from './section-title'
import { ReportContentButton } from './report-content-button'
import type { SellerReviewPreview } from '@/lib/seller-metrics'

/**
 * Compact reviews block for the PDP seller area. Shows the seller-level average +
 * total and up to two verified-first review snippets, then links to the full
 * storefront. Renders NOTHING when there are no reviews (no empty state).
 */
export function ReviewsPreview({
  reviews,
  total,
  avg,
  sellerHref,
}: {
  reviews: SellerReviewPreview[]
  total: number
  avg: number
  sellerHref: string
}) {
  const { tr } = useLanguage()
  // `total` / `avg` are the stars (Seller.reviewCount / rating), which leave "Chatted with this seller" reviews out
  // (chat-review.ts): a seller with only those still shows them, under a heading with no count or stars.
  if (reviews.length === 0) return null

  return (
    // No outer margin: the PDP wrapper owns this block's spacing (hairline + pt), so a
    // margin here double-counted against the buy-box column's gap.
    <section>
      {/* Shared PDP section-header treatment (SECTION_TITLE, section-title.ts); the count + rating
          drop to text-sm so the heading word carries the weight, aligned on the baseline. */}
      <h2 className={`mb-3 flex items-baseline gap-1.5 ${PDP_SECTION_TITLE}`}>
        {tr('Buyer reviews', 'Đánh giá về người bán')}
        {total > 0 && <span className="text-sm font-medium text-muted-foreground">({total})</span>}
        {/* self-center: an inline-flex box's baseline comes from its FIRST item — the star SVG,
            whose "baseline" is its bottom edge — so baseline-aligning this chip lifts the number
            off the heading's baseline. Optically centering the icon+number pair is the stable way. */}
        {total > 0 && (
          <span className="ml-1 inline-flex items-center gap-0.5 self-center text-sm font-medium text-body">
            <Star className="h-4 w-4 fill-rating text-rating" aria-hidden />
            <RatingValue value={avg} />
          </span>
        )}
      </h2>

      <ul className="space-y-3">
        {reviews.map((r, i) => (
          <li key={i} className="flex gap-3">
            <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-tint text-xs font-bold text-body">
              {getInitials(r.author)}
            </span>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="truncate text-sm font-semibold text-foreground">{r.author}</span>
                {r.verified && (
                  <Badge
                    variant="neutral"
                    size="sm"
                    className="gap-0.5 px-1.5 font-medium text-accent-foreground"
                  >
                    {/* What the review is OF (Review.basis, a seller-confirmed service deal): ⛔ "Confirmed …", never
                        "Verified", and no seal (spec v3 A1) — the storefront's words. No basis: a goods sale or an
                        accepted offer, as before. */}
                    {r.basis === 'chat' ? <MessageCircle aria-hidden className="h-3 w-3" /> : r.basis ? <CheckCircle2 aria-hidden className="h-3 w-3" /> : <ShieldCheck aria-hidden className="h-3 w-3" />}
                    {r.basis === 'rental' ? tr('Confirmed rental', 'Thuê đã xác nhận')
                      : r.basis === 'lesson' ? tr('Confirmed lesson', 'Buổi học đã xác nhận')
                      : r.basis === 'service' ? tr('Confirmed service', 'Dịch vụ đã xác nhận')
                      : r.basis === 'chat' ? tr('Chatted with this seller', 'Đã trò chuyện với người bán')
                      : tr('Verified buyer', 'Người mua đã xác minh')}
                  </Badge>
                )}
              </div>
              {/* User content — machine-translated into the viewer's language like the
                  storefront reviews (Tr handles arbitrary strings, not just UI copy). */}
              <p className="mt-0.5 line-clamp-3 text-sm text-body"><Tr text={r.text} /></p>
              {/* App Store gate `ugc-safety` (R5): report this review. `id` is in the payload only while
                  the gate is on (seller-metrics.ts), and the control renders nothing while it is off. */}
              {r.id && <ReportContentButton kind="review" id={r.id} className="-ml-2 mt-0.5" />}
            </div>
          </li>
        ))}
      </ul>

      {/* Same See-all shape as the Shelf rails (label + chevron) — one idiom across the PDP. */}
      <Link
        href={sellerHref}
        className="mt-3 inline-flex items-center gap-0.5 text-sm font-semibold text-accent-foreground hover:underline"
      >
        {tr('See all', 'Xem tất cả')}
        <ChevronRight className="h-4 w-4" aria-hidden />
      </Link>
    </section>
  )
}
