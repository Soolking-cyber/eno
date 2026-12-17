import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * CÓ NÊN LÊN ĐỜI iPHONE 18 — the Vietnamese half.
 *
 * ⛔ NO PRICES IN THE PROSE, same rule as the English page: the live figures live on
 * /iphone-18-vietnam and a number typed here goes stale silently.
 *
 * ⚠️ THE ANGLE DIFFERS. The English page argues the upgrade as a subtraction for someone who may
 * leave the country; this one is written for a reader who will resell locally and cares about
 * giá thu lại, thu cũ đổi mới, and whether to wait for the spring non-Pro models — the questions
 * that actually get typed in Vietnamese.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/co-nen-len-doi-iphone-18.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'co-nen-len-doi-iphone-18'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function CoNenLenDoiIphone18Page() {
  return <PhoneGuidePage slug={SLUG} />
}
