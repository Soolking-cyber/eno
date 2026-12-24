import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * HOÀN THUẾ VAT KHI MUA ĐIỆN THOẠI — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the divergence is forced by the law itself: the airport refund is
 * for departing FOREIGN passport holders, so the English reader at /vat-refund-phone-vietnam is
 * eligible and needs the operational article — eligibility, the invoice obtained at the till, the
 * order of the counters, the threshold, the disqualifiers. A Vietnamese reader is, in the ordinary
 * case, NOT eligible, so an article that walks them through the terminal would be answering a
 * question they cannot act on. This page therefore says that in the first section, then spends its
 * length on the two things a Vietnamese searcher actually needs: how to get the invoice right when
 * buying a handset for a relative who is about to fly out (the name and passport number must be
 * theirs, at the till, with no fixing it afterwards), and the domestic red-invoice / input-VAT
 * question they were probably really typing — what a hóa đơn GTGT is good for, and the one thing
 * people wrongly believe it does for a private buyer.
 *
 * ⚠️ HEDGED WHERE THE FACT IS HEDGY. The 85/15 split and the 2.000.000 đ floor are regulatory and
 * stated flat. The airport list, customs practice and the non-cash payment threshold for input-VAT
 * deduction have all moved, so they are described as moving rather than pinned to a number this
 * file would be wrong about next year.
 *
 * ⛔ NO SHOP AND NO BANK IS NAMED. Prices live on /iphone-18-vietnam, which reads real listings.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/hoan-thue-vat-mua-dien-thoai.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'hoan-thue-vat-mua-dien-thoai'

export const metadata: Metadata = phoneGuideMetadata(SLUG, { searchTitle: 'Hoàn thuế VAT mua điện thoại: ai được hoàn?' })

export default function HoanThueVatMuaDienThoaiPage() {
  return <PhoneGuidePage slug={SLUG} />
}
