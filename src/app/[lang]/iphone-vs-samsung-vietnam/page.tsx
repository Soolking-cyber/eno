import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * iPHONE OR SAMSUNG IN VIETNAM — the English half; Vietnamese half at /nen-mua-iphone-hay-samsung.
 *
 * ⛔ IT REFUSES THE SPEC-SHEET COMPARISON, deliberately. Every publication on earth has written
 * "iPhone vs Samsung" from a spec table, and none of it helps someone standing in a shop in Hồ Chí
 * Minh City, because the specs are the same everywhere and the things that differ are local:
 * resale, repair availability, what the local price actually is, and the fact that Samsung
 * manufactures here. That is the whole reason this page can be useful rather than a duplicate.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/iphone-vs-samsung-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'iphone-vs-samsung-vietnam'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function IphoneVsSamsungVietnamPage() {
  return <PhoneGuidePage slug={SLUG} />
}
