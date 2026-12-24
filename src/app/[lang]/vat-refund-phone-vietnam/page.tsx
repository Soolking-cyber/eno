import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * CLAIMING THE VAT REFUND ON A PHONE — the English half of the pair; the Vietnamese half is
 * /hoan-thue-vat-mua-dien-thoai and is written from scratch, not translated.
 *
 * ⛔ THE TWO HALVES ANSWER DIFFERENT QUESTIONS BECAUSE THE READERS ARE ON OPPOSITE SIDES OF THE
 * ELIGIBILITY LINE. The airport refund is for departing foreign passport holders, so this page is
 * the operational one: who qualifies, the invoice you can only obtain at the till, the order of
 * counters at the terminal, and the threshold that decides whether the queue pays. A Vietnamese
 * reader is, in the ordinary case, NOT eligible — so the Vietnamese page leads by saying so, then
 * covers the two things that reader actually needs: getting the invoice right when buying for a
 * departing relative, and the domestic red-invoice/input-VAT question they were probably really
 * asking. Translating either page would answer the wrong question in both languages.
 *
 * ⚠️ FIGURES ARE HEDGED WHERE THEY ARE HEDGY. The 85/15 split and the 2,000,000 ₫ floor are
 * regulatory and stated flat (re-checked 2026-12-11: Decree 181/2025 Appendix IV; the procedure is Circular 84/2026/TT-BTC since
 * 1 July 2026, electronic, customs at least 30 minutes before departure). ⚠️ THE RATE ON A PHONE IS 8% UNTIL 31 DECEMBER 2026
 * (Decree 174/2025/NĐ-CP's cut covers phones and tablets), 10% after unless extended: re-check this page in January 2027.
 * ⚠️ REVIEWERS FLAG THE 8% AS WRONG (twice on 2026-12-11) from the older decrees (72/2024, 180/2024), whose cut EXCLUDED IT goods,
 * phones among them. Decree 174/2025 dropped that exclusion list: LuatVietnam "Điện thoại di động, máy tính bảng... được giảm thuế
 * GTGT từ 01/7/2025" (luatvietnam.vn/tin-van-ban-moi/dien-thoai-di-dong-may-tinh-bang-duoc-giam-thue-gtgt-tu-01-7-2025-186-102801-article.html)
 * and Thư Viện Pháp Luật agree. Measure against the decree, not against memory; the airport list, counter opening hours and customs practice vary and
 * are described as varying. No handset price appears here — /iphone-18-vietnam carries live figures
 * read from real listings, and a number typed into prose is stale the week after it ships.
 *
 * ⛔ NO SHOP IS NAMED OR RANKED, and no bank is named. The marketplace lists several of these
 * retailers and earns affiliate revenue from some; what the reader needs is which KIND of shop can
 * issue the document, which is also the version that survives a retailer joining or leaving the
 * scheme.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/vat-refund-phone-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'vat-refund-phone-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG, { searchTitle: 'VAT refund on a phone in Vietnam: who can claim it' })
}

export default async function VatRefundPhoneVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
