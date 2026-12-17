import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'

/**
 * eSIM IN VIETNAM — the English half; Vietnamese half at /esim-viettel-vinaphone-mobifone.
 *
 * ⚠️ THE FOREIGNER'S VERSION OF THIS TOPIC IS A DIFFERENT ARTICLE FROM THE LOCAL ONE, which is why
 * the pair diverges so far. Registration requirements, keeping a home number alive, and the tourist
 * data packages matter here; none of them is what a Vietnamese reader is searching for.
 *
 * ⛔ NO PRICES AND NO PACKAGE NAMES. Operator tariffs change constantly and a stale number in an
 * evergreen guide is a claim a reader acts on at a counter.
 *
 * ⚠️ THE PLANS THEMSELVES ARE ONE LINK AWAY, AND THAT IS HOW THE RULE ABOVE STAYS AFFORDABLE. The
 * networks' eSIMs and data plans are live listings (services › esim — 63 from 9 networks, measured
 * 2026-09-27 on /api/listings), refreshed by scripts/import-esim.ts, each opening the network's own
 * page. The guide carries no tariff; the listings carry the tariff and say where the current one is.
 * The href comes from seoBrowseHref — there is no /c/<cat>/<subcat> route, so a subcategory browse
 * is the explorer's query string, built in one place.
 *
 * The registration requirement is written as "your own original identity document, the one you entered Vietnam on". Since
 * 2026-12-17 one sentence names the passport, quoting Circular 08/2026/TT-BKHCN's "foreign passport holder" (as the live VAT-refund
 * guide does). That is the only passport mention: no visa, residence or immigration wording on this page.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/esim-vietnam-guide.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 * The link to the eSIM plans, once built here with seoBrowseHref, is now typed in the JSON as the same address it built (/?category=services&subcategory=esim).
 */

const SLUG = 'esim-vietnam-guide'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

export default async function EsimVietnamGuidePage({ params }: PhoneGuideRouteProps) {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  return <PhoneGuidePage slug={SLUG} />
}
