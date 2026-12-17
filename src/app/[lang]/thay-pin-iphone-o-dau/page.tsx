import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * THAY PIN iPHONE Ở ĐÂU — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles answer different questions on purpose. The
 * English page (/iphone-battery-replacement-vietnam) spends its length on what a foreign reader
 * cannot assume: what the Settings screens mean, whether a handset bought abroad can be serviced
 * here, and the two Vietnamese words to say at the counter. A Vietnamese reader knows all of that
 * and is asking something else entirely — pin zin bóc máy or pin công ty, what an IC lập trình
 * does to the health reading, whether the phone survives rain afterwards, how long a shop's own
 * bảo hành is worth. Machine-translating either page would answer the wrong questions twice.
 *
 * ⚠️ MỌI BƯỚC KIỂM TRA ĐỀU LÀM ĐƯỢC NGAY TRÊN MÁY. A guide that says "chọn cửa hàng uy tín" is
 * worth nothing to a reader and ranks for nothing; every claim here is verifiable in under a minute.
 *
 * ⛔ NO SHOP IS NAMED OR RANKED. The marketplace lists several of these retailers and earns
 * affiliate revenue from some, so a ranking here would be an advertisement with an editorial byline.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/thay-pin-iphone-o-dau.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'thay-pin-iphone-o-dau'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function ThayPinIphoneODauPage() {
  return <PhoneGuidePage slug={SLUG} />
}
