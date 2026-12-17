import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * FOLDABLE PHONES IN VIETNAM — the English half; Vietnamese half at /dien-thoai-gap-nen-mua-loai-nao.
 *
 * ⛔ THE ADVICE IS DELIBERATELY CAUTIOUS AND SAYS SO. A first-generation folding phone is the one
 * product category where this site's readers can lose a lot of money to a failure mode nobody can
 * assess at launch, and the honest position — wait unless you can absorb the repair — is worth more
 * than a confident recommendation that ages badly. No durability claim is made in either direction,
 * because none can be made truthfully four days after a launch.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/foldable-phones-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'foldable-phones-vietnam'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function FoldablePhonesVietnamPage() {
  return <PhoneGuidePage slug={SLUG} />
}
