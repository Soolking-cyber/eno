import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * BÁN ĐIỆN THOẠI CŨ ĐƯỢC GIÁ — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the pair diverges on purpose. The English half at
 * /selling-your-phone-vietnam spends its length on what a foreign seller cannot assume — that an
 * imported LL/A handset is worth less here than a VN/A one, that an English-only listing shrinks the
 * audience, that erasing a phone while still signed in to iCloud becomes an international problem
 * once they have flown home. A Vietnamese seller knows all of that already and is asking different
 * questions: is ký gửi better than bán đứt, how does a shop decide máy còn zin or đã bung, how do I
 * not get ép giá on my own listing, and how does the fake transfer-confirmation scam actually run.
 * Translating either page would answer the wrong questions in both languages.
 *
 * ⛔ KHÔNG CÓ GIÁ CỤ THỂ TRONG BÀI. Prices go stale; the live figures live on /iphone-18-vietnam,
 * which reads the marketplace's own listings. No shop is named as the best place to sell, either.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/ban-dien-thoai-cu-duoc-gia.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'ban-dien-thoai-cu-duoc-gia'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function BanDienThoaiCuDuocGiaPage() {
  return <PhoneGuidePage slug={SLUG} />
}
