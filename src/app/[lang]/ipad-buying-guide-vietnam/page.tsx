import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * WHICH iPAD TO BUY IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /mua-ipad-loai-nao-tot and is written from scratch rather than translated.
 *
 * ⛔ THE TWO HALVES ANSWER DIFFERENT QUESTIONS ON PURPOSE. This page is read by someone living in or
 * visiting Vietnam who is deciding between buying here and bringing one in: it spends its length on
 * the local/import split, on whether a cellular model earns its premium when data is cheap and Wi-Fi
 * is everywhere, and on what a passport is and is not enough for. The Vietnamese page assumes all of
 * that is already known and goes where a local buyer actually goes — which line suits a student, what
 * a refurbished unit is really being sold as, and whether a third-party stylus is good enough.
 *
 * ⚠️ NO PRICES IN THE PROSE. Apple's Vietnamese pricing moves with promotions and with the đồng, so a
 * figure typed here is wrong within a quarter and stays wrong for years. Where a number matters, the
 * page points at the live price page, which reads the marketplace's own listings.
 *
 * ⛔ NO SHOP IS RANKED OR NAMED AS "BEST". The marketplace lists several of these retailers and earns
 * affiliate revenue from some, so a ranking here would be an advertisement with an editorial byline.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/ipad-buying-guide-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'ipad-buying-guide-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function IpadBuyingGuideVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
