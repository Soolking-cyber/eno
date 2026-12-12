import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { localizedHref } from '@/lib/lang-pinned'
import { DISTRICTS_PROVINCE_CODE } from '@/components/marketplace/listings-explorer.constants'
import { rentToolPath } from '@/lib/rent-tools/registry'

/**
 * THE RENTAL JOURNEY'S DOORS FROM THE TWO HCMC RENTAL GUIDES (task 18): under the intro, three plain links — the rent check (the bare tool,
 * an indexable page), the apartments listed now in Ho Chi Minh City (the explorer's own filters: category, subcategory, province code —
 * canonicalises to `/`, so rel="nofollow") and the city's rentals page. No state is carried: the reader has not picked anything yet.
 * Rendered from `LibraryGuide` for the two guide slugs (RENTAL_JOURNEY_GUIDES), so the approved guide text and its digest are untouched.
 */
export const RENTAL_JOURNEY_GUIDES: readonly string[] = ['how-to-find-an-apartment-in-ho-chi-minh-city', 'thue-chung-cu-tphcm']

export function RentalJourneyLinks({ lang }: { lang: 'en' | 'vi' }) {
  const homes = localizedHref(`/?${new URLSearchParams({ category: 'rentals', subcategory: 'apartment-rental', province: DISTRICTS_PROVINCE_CODE }).toString()}`, lang)
  return (
    <nav aria-labelledby="rental-journey-links-title" className="mt-6 max-w-prose rounded-2xl bg-tint px-4 py-4 text-base text-body">
      <p id="rental-journey-links-title" className="font-semibold text-foreground"><Bilingual en="Check a rent, then see what is listed" vi="Kiểm tra giá thuê, rồi xem các căn đang đăng" /></p>
      <ul className="mt-2 grid gap-1">
        <li><Link href={rentToolPath('hcmc-rent-check', lang)} className="font-semibold text-accent-foreground hover:underline"><Bilingual en="Check a rent against the rent index" vi="So giá thuê với chỉ số giá thuê" /></Link></li>
        <li><Link href={homes} rel="nofollow" prefetch={false} className="font-semibold text-accent-foreground hover:underline"><Bilingual en="Apartments listed now in Ho Chi Minh City" vi="Căn hộ đang đăng ở TP.HCM" /></Link></li>
        <li><Link href={localizedHref('/c/rentals/ho-chi-minh-city', lang)} className="font-semibold text-accent-foreground hover:underline"><Bilingual en="Homes for rent in Ho Chi Minh City" vi="Nhà cho thuê ở TP.HCM" /></Link></li>
      </ul>
    </nav>
  )
}
