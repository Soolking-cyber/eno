import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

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
 * ⚠️ NO "PASSPORT" IN THE PROSE — the brief's shared-page vocabulary rule (a page.tsx compiles on
 * eno.vn too). The requirement is written as "your own original identity document, the one you
 * entered Vietnam on", which is the same instruction to the reader.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/esim-vietnam-guide.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 * The link to the eSIM plans, once built here with seoBrowseHref, is now typed in the JSON as the same address it built (/?category=services&subcategory=esim).
 */

const SLUG = 'esim-vietnam-guide'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function EsimVietnamGuidePage() {
  return <PhoneGuidePage slug={SLUG} />
}
