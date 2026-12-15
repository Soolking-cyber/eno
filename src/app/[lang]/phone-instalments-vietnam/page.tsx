import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * PHONE INSTALMENTS — the English half; Vietnamese half at /mua-dien-thoai-tra-gop.
 *
 * ⛔ NO LENDER, CARD OR FINANCE COMPANY IS NAMED, AND NO RATE IS QUOTED AS A FACT. Terms here move
 * constantly and vary by handset, promotion and applicant; a specific APR in an evergreen article is
 * a claim that goes stale silently and that a reader may act on. The durable, checkable advice is
 * the one question that makes any two offers comparable — total amount payable — and that is what
 * this page teaches instead.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/phone-instalments-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'phone-instalments-vietnam'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function PhoneInstalmentsVietnamPage() {
  return <PhoneGuidePage slug={SLUG} />
}
