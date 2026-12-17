import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * NÊN MUA iPHONE HAY SAMSUNG — the Vietnamese half.
 *
 * ⛔ NO SPEC TABLE, same as the English page: the specs are identical in every country and the
 * useful answer is local. ⚠️ But the local answer differs BY READER, which is why the two pages
 * diverge: an expat weighs "will I take this home", a Vietnamese buyer weighs giá thu lại, bảo hành
 * chính hãng in their own province, and the fact that Samsung is assembled in Bắc Ninh and Thái
 * Nguyên. Translating the English version would miss all three.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/nen-mua-iphone-hay-samsung.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'nen-mua-iphone-hay-samsung'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function NenMuaIphoneHaySamsungPage() {
  return <PhoneGuidePage slug={SLUG} />
}
