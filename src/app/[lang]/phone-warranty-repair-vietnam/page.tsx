import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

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

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function PhoneWarrantyRepairVietnamPage() {
  return <PhoneGuidePage slug={SLUG} />
}
