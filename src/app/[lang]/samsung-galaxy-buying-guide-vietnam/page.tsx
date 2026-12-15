import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * WHICH SAMSUNG GALAXY TO BUY IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /mua-samsung-galaxy-dong-nao and is written from scratch, not translated.
 *
 * ⛔ THE PAIR DIVERGES ON PURPOSE, AND THE DIVERGENCE IS THE READER. This page is read by someone
 * who arrived with an iPhone habit, does not know what the letter in front of the number means,
 * cannot assume the warranty they know from home applies here, and is weighing the purchase against
 * how long they are staying. The Vietnamese page answers what a local actually argues about: an
 * older S against a newer A at the same money, máy Hàn and the shutter sound that cannot be turned
 * off, which month of the year the discount lands, and how to read the firmware region code at the counter.
 * Machine-translating either one would answer the wrong questions in both languages.
 *
 * ⚠️ NO PRICES IN THE PROSE. A number in an article is stale within a quarter, and Galaxy numbers
 * go stale faster than most — which is itself the subject of a section here. Live figures come from
 * the marketplace's own listings, linked in the body.
 *
 * ⛔ NO SHOP IS RANKED OR RECOMMENDED BY NAME. The marketplace lists several of these retailers and
 * earns affiliate revenue from some, so a ranking here would be an advertisement with an editorial
 * byline. Naming what each KIND of shop is good at is the honest version.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); the S line's update commitment is "one of the longest" of any
 * Android family, no longer "the longest" (body and FAQ: another Android family promises as many years).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/samsung-galaxy-buying-guide-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'samsung-galaxy-buying-guide-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function SamsungGalaxyBuyingGuideVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
