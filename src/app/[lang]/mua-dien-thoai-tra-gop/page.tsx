import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * MUA ĐIỆN THOẠI TRẢ GÓP — the Vietnamese half.
 *
 * ⛔ NO LENDER IS NAMED AND NO RATE IS QUOTED AS FACT, same rule as the English page: terms move
 * monthly and an evergreen article that states one goes stale silently, which matters more here
 * because this is the page a reader acts on with money.
 *
 * ⚠️ IT ANSWERS A DIFFERENT QUESTION FROM ITS PAIR. The English page spends its length on whether a
 * foreigner can get a plan at all; that is not the Vietnamese reader's problem. Theirs is choosing
 * between thẻ tín dụng and công ty tài chính, spotting bảo hiểm khoản vay on the contract, and
 * knowing what a missed payment does to CIC.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/mua-dien-thoai-tra-gop.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'mua-dien-thoai-tra-gop'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function MuaDienThoaiTraGopPage() {
  return <PhoneGuidePage slug={SLUG} />
}
