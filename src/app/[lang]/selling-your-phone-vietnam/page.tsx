import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * SELLING YOUR PHONE IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /ban-dien-thoai-cu-duoc-gia and is written from scratch, not translated.
 *
 * ⛔ THE TWO HALVES ANSWER DIFFERENT QUESTIONS, because the two readers arrive with different gaps.
 * A foreign resident or visitor does not know that the LL/A handset they brought from home is worth
 * less here than an identical VN/A one, does not know an English-only listing halves the audience,
 * and is the person most likely to erase a phone while still signed in to iCloud and then discover
 * it from another country. This page spends its length there. The Vietnamese half assumes all of
 * that is obvious and spends its length on ký gửi, on how a shop grades "zin" versus "đã bung", and
 * on the transfer-confirmation scam — questions a local actually types.
 *
 * ⛔ NO PRICES IN THE PROSE. Figures go stale and this page is meant to be right next year; the live
 * numbers live on /iphone-18-vietnam, which reads the marketplace's own listings. No shop is named
 * as the best place to sell either — the marketplace lists several of these retailers.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/selling-your-phone-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'selling-your-phone-vietnam'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function SellingYourPhoneVietnamPage() {
  return <PhoneGuidePage slug={SLUG} />
}
