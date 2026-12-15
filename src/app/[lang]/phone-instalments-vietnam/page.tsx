import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * PHONE INSTALMENTS — the English half; Vietnamese half at /mua-dien-thoai-tra-gop.
 *
 * ⛔ NO LENDER, CARD OR FINANCE COMPANY IS NAMED, AND NO RATE IS QUOTED AS A FACT. Terms here move
 * constantly and vary by handset, promotion and applicant; a specific APR in an evergreen article is
 * a claim that goes stale silently and that a reader may act on. The durable, checkable advice is
 * the one question that makes any two offers comparable — total amount payable — and that is what
 * this page teaches instead.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/phone-instalments-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'phone-instalments-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function PhoneInstalmentsVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
