import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * ĐIỆN THOẠI TẦM TRUNG ĐÁNG MUA — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED. The English page (/best-value-phones-vietnam) spends its length on
 * what a newcomer cannot assume — which brands have official distribution here, whether a handset
 * bought abroad works on local bands, that a foreign warranty is not serviced in Vietnam. A
 * Vietnamese reader knows every one of those already and hesitates somewhere else entirely: chi phí
 * mỗi năm sử dụng rather than sticker price, thanh khoản (how fast and how well the phone resells),
 * whether a brand's update promise survives contact with reality, and whether a used previous-gen
 * flagship beats a new mid-ranger. So this article is built around resale economics and the things
 * a spec sheet does not say; the English one is built around arriving from outside.
 *
 * ⛔ KHÔNG CÓ GIÁ TRONG BÀI. Prices move monthly; live figures come from the marketplace's own
 * listings via /iphone-18-vietnam.
 *
 * ⛔ KHÔNG XẾP HẠNG CỬA HÀNG. The marketplace lists several retailers and earns affiliate revenue
 * from some of them.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); mid-range "bốn phiên bản Android và năm năm vá bảo mật" →
 * Galaxy A56/A36/A26 six Android upgrades and six years, Redmi Note 14 4G four and six years of security (Notebookcheck), in the
 * update-window paragraph and its FAQ. The sources are English: no Vietnamese official page on update policy was found.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/dien-thoai-tam-trung-dang-mua.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'dien-thoai-tam-trung-dang-mua'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function DienThoaiTamTrungDangMuaPage() {
  return <PhoneGuidePage slug={SLUG} />
}
