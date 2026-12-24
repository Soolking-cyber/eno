import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * THE BEST-VALUE PHONES IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /dien-thoai-tam-trung-dang-mua and is written from scratch, not translated.
 *
 * ⛔ THE PAIR DIVERGES ON PURPOSE. This page is read by someone who did not grow up with this
 * shelf: they arrive with a phone bought elsewhere, they do not know which brands have an official
 * presence here, and their real questions are about bands, eSIM, warranty that does not travel, and
 * how long a handset lasts in this climate. The Vietnamese page assumes all of that is obvious and
 * spends its length where a local buyer actually hesitates — chip tier versus resale liquidity,
 * how long a brand's update promise survives contact with reality, and whether a used previous-gen
 * flagship beats a new mid-ranger. Translating either one would answer the wrong questions twice.
 *
 * ⛔ NO PRICES IN THE PROSE. Phone pricing moves monthly and a stale number is worse than none;
 * live figures come from the marketplace's own listings, which is what /iphone-18-vietnam reads.
 *
 * ⛔ NO SHOP IS NAMED OR RANKED. The marketplace lists several retailers and earns affiliate
 * revenue from some, so a ranking here would be an ad with an editorial byline.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); mid-range "four OS versions and five years of patches" →
 * Galaxy A56/A36/A26 six Android upgrades and six years, Redmi Note 14 4G four and six years of security (Notebookcheck);
 * "every Vietnamese network issues eSIM" → Viettel and VinaPhone (SGGP); 5G "concentrated in the cities" → about 90% of the
 * population within its first year (VietnamNet).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/best-value-phones-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'best-value-phones-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG, { searchTitle: 'Best-value phones in Vietnam: mid-range or flagship?' })
}

export default async function BestValuePhonesVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
