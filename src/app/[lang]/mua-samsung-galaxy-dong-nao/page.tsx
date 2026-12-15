import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * MUA SAMSUNG GALAXY DÒNG NÀO — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles deliberately answer different questions. The
 * English page spends its length on what a foreigner cannot assume: what the letter in front of the
 * number means at all, that a passport is enough, that a Samsung Vietnam warranty is a Vietnam
 * warranty and not a global one. A Vietnamese reader knows all of that on arrival and is arguing
 * about something else entirely — an older S against a newer A at the same money, whether máy Hàn is
 * worth the shutter sound, Exynos against Snapdragon on a given generation, and which month of the
 * year the real discount lands. Machine-translating either page would answer the wrong questions in
 * both languages.
 *
 * ⚠️ KHÔNG CÓ GIÁ TRONG BÀI. Giá Galaxy rớt nhanh hơn iPhone — đó chính là một mục của bài này — nên
 * mọi con số viết ra đều sai sau một quý. Giá thực đọc từ tin rao của chính sàn, qua link trong bài.
 *
 * ⛔ KHÔNG XẾP HẠNG CỬA HÀNG NÀO LÀ "UY TÍN NHẤT". Sàn có niêm yết nhiều nhà bán lẻ trong số đó và có
 * doanh thu tiếp thị liên kết từ một vài nơi, nên một bảng xếp hạng ở đây là quảng cáo đội lốt bài
 * viết. Mô tả từng KIỂU cửa hàng giỏi việc gì mới là phiên bản trung thực.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); the S line's update commitment is "thuộc hàng dài nhất" (one of
 * the longest) among Android phones, no longer "dài nhất" (body and FAQ: another Android family promises as many years).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/mua-samsung-galaxy-dong-nao.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'mua-samsung-galaxy-dong-nao'

// 2026-12-11: its most-seen search is "các dòng điện thoại samsung mới nhất hiện nay" (position 11), so the title names it.
export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function MuaSamsungGalaxyDongNaoPage() {
  return <PhoneGuidePage slug={SLUG} />
}
