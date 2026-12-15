import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * ĐIỆN THOẠI 5G GIÁ RẺ — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles deliberately diverge. The English page
 * (/budget-5g-phones-vietnam) is read by someone holding a handset bought abroad, so it argues about
 * n41/n77/n78 band lists on imported model numbers, what a passport is enough for, and SIM registration.
 * A Vietnamese reader buys locally, so none of that is a question. What they ask instead: has 5G
 * reached my area yet, does my current SIM already work, does 5G eat the battery, how many years
 * will a cheap 5G chip keep getting updates, is RAM ảo real, and whether the same money is better
 * spent on a new budget 5G phone or a two-generation-old flagship. Different questions, so a machine
 * translation of either page would answer the wrong ones in both languages.
 *
 * ⚠️ KHÔNG GHI GIÁ TRONG BÀI. Giá phân khúc này thay đổi từng quý; con số viết vào đây sai sau vài
 * tuần. Giá thực tế đọc từ tin rao của sàn.
 *
 * ⚠️ KHÔNG XẾP HẠNG hay gọi tên cửa hàng nào là "uy tín nhất" — sàn có doanh thu liên kết với một số
 * nhà bán lẻ, nên một bảng xếp hạng ở đây là quảng cáo đội lốt bài viết.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); coverage "chưa theo kịp" / city cores only → 91,9% of the
 * population by April 2026 (VnEconomy), indoors and the countryside kept as the caveat; bands "khoảng 2.6 GHz và 3.5 GHz" →
 * Viettel 2.500–2.600, VinaPhone 3.700–3.800, MobiFone 3.800–3.900 MHz (SGGP), so look for n41 + n77, since MobiFone's block is
 * above n78's 3.3–3.8 GHz.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/dien-thoai-5g-gia-re.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'dien-thoai-5g-gia-re'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function DienThoai5GGiaRePage() {
  return <PhoneGuidePage slug={SLUG} />
}
