import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * CHEAP 5G PHONES IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /dien-thoai-5g-gia-re and is written from scratch, not translated.
 *
 * ⛔ THE TWO HALVES ANSWER DIFFERENT QUESTIONS. This page is read by someone who arrived with a
 * handset bought somewhere else, so it spends its length on what a foreigner cannot assume: which
 * bands Vietnamese 5G actually runs on and why an imported model number decides whether you ever
 * see it, that covering most of the population is not a signal in every room, what a passport is and is
 * not enough for, and that eSIM is patchy at the bottom of the range. A Vietnamese reader already
 * knows all of that and is asking whether to move to 5G at all this year — which is the other page.
 *
 * ⚠️ NO PRICES IN THE PROSE. The entry price for 5G moves every quarter and a number here would be
 * wrong within weeks; live retail figures come from the marketplace's own listings instead.
 *
 * ⚠️ NO SHOP IS RANKED OR NAMED AS "BEST". The marketplace lists several of these retailers and
 * earns affiliate revenue from some, so a ranking here would be an advertisement with a byline.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); coverage "concentrated in a handful of places" → about 90% of
 * the population within a year and 91.9% by April 2026 (VietnamNet, VnEconomy), indoors and the countryside kept as the caveat;
 * bands "around 2.6 GHz and 3.5 GHz, n41/n78" → Viettel 2.5–2.6 GHz, VinaPhone 3.7–3.8 GHz, MobiFone 3.8–3.9 GHz (Ministry,
 * VnExpress), so n41 + n77 for all three networks (3.8–3.9 GHz is above n78's 3.3–3.8 GHz).
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/budget-5g-phones-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'budget-5g-phones-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
// 2026-12-11: "cheap phones" / "cheapest 5g" lead its searches, and /guides/cheapest-phone-in-vietnam now redirects here.
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function Budget5GPhonesVietnamPage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
