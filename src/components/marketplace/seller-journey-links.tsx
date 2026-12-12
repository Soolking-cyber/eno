import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { localizedHref } from '@/lib/lang-pinned'

/**
 * THE SECOND-HAND SELLER JOURNEY'S DOORS FROM THE TWO "WHERE TO SELL USED ITEMS" GUIDES (task 17): under the intro, the asking-price
 * calculator (which can carry a CONFIRMED price to the post form) and, beside it, direct posting. Both are plain links, nothing is carried
 * by them: the reader has chosen nothing yet. Rendered from `LibraryGuide` for the two slugs (SELLER_JOURNEY_GUIDES) so the approved guide
 * text and its review digest are untouched. English and Vietnamese pages each have their own words, written and checked separately.
 */
export const SELLER_JOURNEY_GUIDES: readonly string[] = ['where-to-sell-used-items-vietnam', 'ban-do-cu-o-dau-web-app-thanh-ly']

export function SellerJourneyLinks({ lang }: { lang: 'en' | 'vi' }) {
  return (
    <nav aria-labelledby="seller-journey-links-title" className="mt-6 max-w-prose rounded-2xl bg-tint px-4 py-4 text-base text-body">
      <p id="seller-journey-links-title" className="font-semibold text-foreground"><Bilingual en="Selling something? Price it first, or post right away" vi="Định bán món đồ? Định giá trước, hoặc đăng ngay" /></p>
      <ul className="mt-2 grid gap-1">
        <li><Link href={localizedHref('/tools/used-item-asking-price-calculator', lang)} className="font-semibold text-accent-foreground hover:underline"><Bilingual en="Work out an asking price (optional)" vi="Tính giá rao bán (không bắt buộc)" /></Link></li>
        <li><Link href={localizedHref('/post', lang)} rel="nofollow" prefetch={false} className="font-semibold text-accent-foreground hover:underline"><Bilingual en="Post an item without the price helper" vi="Đăng tin ngay, không cần tính giá" /></Link></li>
      </ul>
    </nav>
  )
}
