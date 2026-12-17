import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * iPHONE BATTERY REPLACEMENT IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /thay-pin-iphone-o-dau and is written from scratch, not translated.
 *
 * ⛔ THE TWO PAGES DIVERGE BY READER, not by wording. This one is read by someone
 * living in or visiting Vietnam who does not know the local repair market at all: it spends its
 * length on what the Settings screens mean, whether a handset bought abroad can be serviced here,
 * the two Vietnamese words to say at the counter, and what a repair does to the phone's resale
 * record. The Vietnamese page assumes every one of those and answers the questions a local actually
 * types instead — pin zin bóc máy against pin công ty, IC lập trình, chống nước, bảo hành bao lâu.
 *
 * ⚠️ THE ADVICE IS SPECIFIC AND CHECKABLE. Every claim here is something a reader can verify on
 * their own phone in under a minute, because "choose a reputable repair shop" ranks for nothing.
 * Where a figure is a rating or an approximation rather than a fact, it says so.
 *
 * ⛔ NO SHOP IS NAMED OR RANKED. The marketplace lists several of these retailers and earns
 * affiliate revenue from some of them, so a ranking here would be an advertisement with an
 * editorial byline. What each KIND of service is good at is the honest version — and the version
 * that survives a chain changing its repair pricing next month.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/iphone-battery-replacement-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'iphone-battery-replacement-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function IphoneBatteryReplacementVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
