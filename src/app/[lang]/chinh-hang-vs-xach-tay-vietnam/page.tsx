import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'
import { NewIphoneBlock, newIphoneOffers } from '../iphone-18-vietnam/new-offers-block'

/**
 * CHÍNH HÃNG VS XÁCH TAY — the English half. The Vietnamese half is /iphone-chinh-hang-va-xach-tay.
 *
 * ⚠️ THE TERMS ARE KEPT IN VIETNAMESE ON PURPOSE. "chính hãng" and "xách tay" are what every shop
 * sign, every listing and every conversation actually says; translating them to "genuine" and
 * "hand-carried" would teach a reader words nobody here uses, and the page exists to make a
 * shopfront legible.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/chinh-hang-vs-xach-tay-vietnam.json, rendered by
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

const SLUG = 'chinh-hang-vs-xach-tay-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function ChinhHangVsXachTayVietnamPage({ params }: PhoneGuideRouteProps) {
  // A folder copy is the words alone: no new-iPhone block (phone-guide.tsx).
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  // `ledeRow` only WITH rows: an empty one would still move the phone's "On this page" row up under the lede (SeoArticle).
  const offers = await newIphoneOffers()
  return offers.length ? <PhoneGuidePage slug={SLUG} ledeRow={<NewIphoneBlock lang="en" rows={offers} />} /> : <PhoneGuidePage slug={SLUG} />
}
