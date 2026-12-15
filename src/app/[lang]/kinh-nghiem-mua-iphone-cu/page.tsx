import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * KINH NGHIỆM MUA iPHONE CŨ — the Vietnamese half.
 *
 * ⚠️ IT SHARES THE INSPECTION WITH THE ENGLISH PAGE AND LITTLE ELSE. The English article has to
 * explain what a "99%" grade is; this one can assume it and spend the space on what a Vietnamese
 * buyer actually gets caught by — máy dựng, màn hình lô, pin chai được "cấy" số liệu, và cách mặc cả
 * quanh những thứ đó. The overlap is the checklist itself, which is the same phone either way.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); check 3 and its FAQ name Apple's "Không thể xác minh rằng iPhone
 * này có pin Apple chính hãng" message beside a missing battery-health entry; the "so ngày kích hoạt trên trang bảo hành Apple"
 * step under Máy dựng is dropped (no Apple page confirms that its coverage check still shows an activation date).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/kinh-nghiem-mua-iphone-cu.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'kinh-nghiem-mua-iphone-cu'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function KinhNghiemMuaIPhoneCuPage() {
  return <PhoneGuidePage slug={SLUG} />
}
