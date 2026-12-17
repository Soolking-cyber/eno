import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * BẢO HÀNH VÀ SỬA CHỮA ĐIỆN THOẠI — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles deliberately diverge. The English page
 * (/phone-warranty-repair-vietnam) spends its length on what a foreigner cannot assume: that a
 * warranty bought abroad does not follow them here, that Apple has no store to walk into, how to
 * hand a locked phone to a shop they cannot easily talk to. A Vietnamese reader knows all of that.
 * What they are actually deciding is ép kính or thay màn, màn zin bóc máy or màn lô, pin zin or
 * "pin dung lượng cao" — and which line on the phiếu bảo hành is the one that will be used to
 * refuse the claim. That vocabulary has no English page to be translated from.
 *
 * ⛔ KHÔNG CÓ GIÁ TRONG BÀI. Giá sửa chữa thay đổi nhanh hơn bài viết; một con số cũ còn tệ hơn
 * không có số nào. Thời gian sửa được ghi dưới dạng khoảng ước lượng. Giá máy mới xem tại
 * /iphone-18-vietnam, đọc trực tiếp từ tin rao.
 *
 * ⚠️ KHÔNG XẾP HẠNG VÀ KHÔNG GỌI TÊN CỬA HÀNG NÀO LÀ "UY TÍN NHẤT". Sàn có liên kết doanh thu với
 * một số nhà bán lẻ, nên một bảng xếp hạng ở đây là quảng cáo đội lốt bài viết.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/bao-hanh-sua-chua-dien-thoai.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'bao-hanh-sua-chua-dien-thoai'

export const metadata: Metadata = phoneGuideMetadata(SLUG, { plainSuffix: true })

export default function BaoHanhSuaChuaDienThoaiPage() {
  return <PhoneGuidePage slug={SLUG} />
}
