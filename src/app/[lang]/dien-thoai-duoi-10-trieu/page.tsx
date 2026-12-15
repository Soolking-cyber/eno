import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * ĐIỆN THOẠI DƯỚI 10 TRIỆU — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and it answers a different reader. The English page
 * (/phones-under-10-million-vietnam) spends its length on what a foreigner cannot assume: that the
 * mid-range brands sold here are unfamiliar but mainstream, that an imported unit can miss a band or
 * ship a China-market software build, that eSIM and NFC are not guaranteed at this price, and that a
 * passport is enough to buy outright. A Vietnamese reader knows all of that already. This page argues
 * the question they actually type instead — máy mới tầm trung hay flagship cũ — and spends a whole
 * section on the marketing numbers that mislead in this segment (chấm camera, RAM mở rộng, số W sạc
 * nhanh, 120Hz trên tấm nền LCD) plus the local inspection that decides a used purchase. Machine
 * translation of either page would answer the wrong questions in both languages.
 *
 * ⛔ KHÔNG GHI GIÁ CỤ THỂ trong bài: giá cũ đi rất nhanh rồi bị trích dẫn mãi. Con số duy nhất là
 * ngân sách 10 triệu, tức chính chủ đề; phần giá thật trỏ sang /iphone-18-vietnam đọc tin rao trực
 * tiếp. Cũng không xếp hạng hay gọi tên cửa hàng nào là "uy tín nhất" — sàn có liên kết doanh thu với
 * một số nhà bán lẻ, nên một bảng xếp hạng ở đây là quảng cáo đội lốt bài viết.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); no fact corrected — "tầm trung ngắn hơn flagship và khác nhau giữa
 * các hãng" holds against the sources (Galaxy S25 and Pixel seven years, Galaxy A56 six, Redmi Note 14 4G four Android upgrades).
 * The sources are English: no Vietnamese official page on update policy was found.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/dien-thoai-duoi-10-trieu.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */
export const revalidate = 3600

const SLUG = 'dien-thoai-duoi-10-trieu'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function DienThoaiDuoi10TrieuPage() {
  return <PhoneGuidePage slug={SLUG} railAfter="may-cu-cung-tam-tien" />
}
