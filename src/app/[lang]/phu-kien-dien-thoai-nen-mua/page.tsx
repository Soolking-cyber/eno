import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * PHỤ KIỆN ĐIỆN THOẠI NÊN MUA — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles deliberately answer different questions. The
 * English page orients a newcomer: what the climate does, whether a charger from home plugs into a
 * Vietnamese socket, what the wet season and a scooter mount cost a phone. A Vietnamese reader
 * knows all of that already and is standing at an accessory counter deciding something else —
 * full keo or keo viền, what to check before leaving after a fitting, which brand's fast charge
 * dies with someone else's brick, what a 10.000 mAh power bank really delivers, and which of the
 * things on the wall are tiền oan. Machine-translating either page would answer the wrong
 * questions in both languages.
 *
 * ⚠️ KHÔNG CÓ GIÁ TRONG BÀI. Giá phụ kiện thay đổi theo tuần; trang giá máy đọc từ tin rao thật
 * mới là chỗ để con số.
 *
 * ⚠️ KHÔNG XẾP HẠNG VÀ KHÔNG GỌI TÊN CỬA HÀNG NÀO LÀ "UY TÍN NHẤT". The marketplace lists several
 * of these retailers and earns affiliate revenue from some, so a ranking here would be an
 * advertisement with an editorial byline.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/phu-kien-dien-thoai-nen-mua.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'phu-kien-dien-thoai-nen-mua'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function PhuKienDienThoaiNenMuaPage() {
  return <PhoneGuidePage slug={SLUG} />
}
