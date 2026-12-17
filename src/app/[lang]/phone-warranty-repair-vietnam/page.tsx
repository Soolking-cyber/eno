import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * PHONE WARRANTY AND REPAIR IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /bao-hanh-sua-chua-dien-thoai and is written from scratch, not translated.
 *
 * ⚠️ THE TWO PAGES ANSWER DIFFERENT QUESTIONS ON PURPOSE. A foreigner arrives holding a handset
 * bought somewhere else and wants to know whether that warranty follows them here, who is even
 * allowed to touch the phone, how long they will be without it, and how to hand a locked device to
 * a stranger they cannot easily talk to. A Vietnamese reader knows all of that and is instead
 * deciding between ép kính and a full display swap, between màn zin bóc máy and màn lô, and
 * reading the exclusions on a phiếu bảo hành. Translating either page would answer the wrong
 * questions in both languages.
 *
 * ⛔ NO PRICES IN THE PROSE — repair quotes move faster than an article does, and a stale figure is
 * worse than none. Turnaround ranges are given as ranges and labelled as estimates. Live retail
 * figures live on /iphone-18-vietnam, which reads the marketplace's own listings.
 *
 * ⛔ NO SHOP OR CHAIN IS NAMED AS "BEST". The marketplace lists several of these retailers and
 * earns affiliate revenue from some, so a ranking here would be an advertisement with an editorial
 * byline. What each KIND of repairer is good at is the honest version, and it survives a chain
 * changing its service terms next month.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/phone-warranty-repair-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'phone-warranty-repair-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function PhoneWarrantyRepairVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
