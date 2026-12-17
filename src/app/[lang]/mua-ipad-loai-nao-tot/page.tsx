import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * MUA iPAD LOẠI NÀO TỐT — the Vietnamese half of the pair; the English half is
 * /ipad-buying-guide-vietnam.
 *
 * ⛔ WRITTEN FROM SCRATCH, NOT TRANSLATED, AND DELIBERATELY A DIFFERENT ARTICLE. The English page is
 * read by someone deciding between buying here and bringing one in, so it spends its length on the
 * VN/A-versus-import split, on what a passport is enough for, and on the VAT refund. A Vietnamese
 * reader already knows all of that. This page goes where a local buyer actually goes: which line fits
 * a student versus someone who draws, what "likenew", "máy trưng bày" and "máy dựng" are really
 * selling, the at-the-counter inspection list, whether a third-party stylus is good enough, and how
 * many years of iPadOS are left in an older unit. Machine-translating either page would answer the
 * wrong questions in both languages.
 *
 * ⚠️ KHÔNG CÓ GIÁ TRONG BÀI. Giá Apple tại Việt Nam thay đổi theo đợt khuyến mãi; một con số gõ ở đây
 * sai trong một quý và sai mãi. Chỗ nào cần số thì trỏ sang trang giá đọc trực tiếp từ tin rao.
 *
 * ⚠️ KHÔNG XẾP HẠNG CỬA HÀNG. Sàn có liên kết tiếp thị với một số nhà bán lẻ, nên một bảng xếp hạng ở
 * đây là quảng cáo đội lốt bài viết.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/mua-ipad-loai-nao-tot.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'mua-ipad-loai-nao-tot'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function MuaIpadLoaiNaoTotPage() {
  return <PhoneGuidePage slug={SLUG} />
}
