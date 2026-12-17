import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'
import { NewIphoneBlock, newIphoneOffers } from '../iphone-18-vietnam/new-offers-block'

/**
 * iPHONE CHÍNH HÃNG VÀ XÁCH TAY — the Vietnamese half.
 *
 * ⛔ IT DIVERGES FROM THE ENGLISH PAGE DELIBERATELY. The English article has to establish what the
 * two words even mean; a Vietnamese reader knows that and is weighing something narrower — máy lock
 * vs quốc tế, which suffix is worth avoiding, what a shop's own warranty is actually worth, and how
 * much of the price gap comes back at resale. Translating the English page would spend half its
 * length explaining vocabulary the reader already has.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/iphone-chinh-hang-va-xach-tay.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */
/**
 * ⚠️ ONE HOUR, SINCE 2026-11-26, for the "iPhone 18 on eno.vn" block under the intro (new-offers-block.tsx) — the cheapest new
 * Pro, Pro Max and Duo the shops list here. The article itself is static text; the block reads live listings, so without a
 * `revalidate` a page built before the import would never show it. With none listed (or a failed read) the block is absent and
 * the page is the article as it always was.
 */
export const revalidate = 3600

const SLUG = 'iphone-chinh-hang-va-xach-tay'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default async function IphoneChinhHangVaXachTayPage() {
  // `ledeRow` only WITH rows: an empty one would still move the phone's "On this page" row up under the lede (SeoArticle).
  const offers = await newIphoneOffers()
  return offers.length ? <PhoneGuidePage slug={SLUG} ledeRow={<NewIphoneBlock lang="vi" rows={offers} />} /> : <PhoneGuidePage slug={SLUG} />
}
