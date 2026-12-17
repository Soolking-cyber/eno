import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * iPHONE 18 VS iPHONE 17 — the English half; Vietnamese half at /co-nen-len-doi-iphone-18.
 *
 * ⛔ IT DOES NOT PRINT PRICES. The live figures belong on /iphone-18-vietnam, which reads them from
 * the marketplace's own listings hourly; a number typed into an evergreen article goes stale in
 * weeks and this repo has already paid for a stale price once. The article links there instead and
 * talks about the things that do not move — what changed, who should care, and how the upgrade
 * economics work in a market with a deep second-hand tier.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/iphone-18-vs-iphone-17-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'iphone-18-vs-iphone-17-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function Iphone18VsIphone17VietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
