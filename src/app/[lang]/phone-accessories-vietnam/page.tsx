import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * PHONE ACCESSORIES WORTH BUYING IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /phu-kien-dien-thoai-nen-mua and is written from scratch, not translated.
 *
 * ⛔ THE PAIR DIVERGES BY READER, NOT BY LANGUAGE. This page is read by someone who arrived
 * recently: it spends its length on what the climate does to the cheap things bolted to a phone,
 * whether a charger from home plugs in here at all, what a scooter mount costs a camera, and which
 * accessories are sold on every corner and worth nothing. The Vietnamese page assumes all of that
 * is obvious and answers a shopper's questions instead — full keo or keo viền, what to check before
 * leaving the counter after a fitting, which brand's fast charge dies with someone else's brick,
 * and what a 10.000 mAh power bank actually delivers.
 *
 * ⚠️ NO PRICES IN THE PROSE. Accessory pricing moves weekly and a figure written into an article is
 * wrong within a season; the live handset page carries current numbers instead.
 *
 * ⛔ NO SHOP IS RANKED OR NAMED AS "BEST". The marketplace lists several of these retailers and
 * earns affiliate revenue from some, so a ranking here would be an advertisement with an editorial
 * byline. Describing what each KIND of counter is good at survives that, and survives a shop
 * changing hands next month.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/phone-accessories-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'phone-accessories-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function PhoneAccessoriesVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
