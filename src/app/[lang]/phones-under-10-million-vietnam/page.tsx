import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * PHONES UNDER 10 MILLION ĐỒNG — the English half of the pair; the Vietnamese half is
 * /dien-thoai-duoi-10-trieu and is written from scratch, not translated.
 *
 * ⛔ THE PAIR DIVERGES BY READER, NOT BY LANGUAGE. This page is read by someone who already owns a
 * phone from another country and is deciding whether to buy a second one here: so it spends its
 * length on what a foreigner cannot assume — that the mid-range brands sold here are unfamiliar but
 * good, that an imported handset can miss a band or ship a regional software build without Google
 * services, that eSIM and NFC are not guaranteed at this price, and that a passport is enough to buy
 * outright. The Vietnamese article assumes all of that is known and argues the actual local
 * question instead: máy mới tầm trung or a used flagship, and which marketing numbers lie.
 *
 * ⛔ NO PRICES IN THE PROSE. A figure written into a guide is wrong within a quarter and then sits
 * there being quoted. The budget itself is the subject and stays; everything else points at
 * /iphone-18-vietnam, which reads live listings. No shop is ranked or named as "best" either — the
 * marketplace lists several retailers and earns affiliate revenue from some, so a ranking here would
 * be an advertisement wearing an editorial byline.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); no fact corrected — the update-policy sources (Pixel, Galaxy A56,
 * Redmi Note 14 4G, Galaxy S25) bear out "shorter than flagship, and different between brands". The eSIM claim stays uncited: its
 * only fetched source was the operator's own retail shop, which this page does not cite.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/phones-under-10-million-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */
export const revalidate = 3600

const SLUG = 'phones-under-10-million-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function PhonesUnder10MillionVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} railAfter="what-second-hand-buys" />
}
