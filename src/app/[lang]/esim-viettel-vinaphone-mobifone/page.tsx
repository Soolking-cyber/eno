import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * eSIM VIETTEL, VINAPHONE, MOBIFONE — the Vietnamese half.
 *
 * ⛔ NO TARIFFS OR PACKAGE NAMES, same rule as the English page: operator pricing moves constantly
 * and a stale figure here is a claim a reader acts on at a counter.
 *
 * ⚠️ THE QUESTION IS DIFFERENT FROM ITS PAIR. The English page is about a foreigner getting a local
 * number at all; a Vietnamese reader already has one and is asking how to CONVERT a physical SIM to
 * eSIM, whether the number survives, and what happens when they change phones — which is where this
 * spends its length.
 *
 * ⚠️ THE LIVE PLANS ARE ONE LINK AWAY (services › esim, 63 listings from 9 networks, measured
 * 2026-09-27) — same arrangement and same reasoning as the English page: the listings carry the
 * tariffs and open the network's own page, so this guide never has to.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/esim-viettel-vinaphone-mobifone.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 * The link to the eSIM plans, once built here with seoBrowseHref, is now typed in the JSON as the same address it built (/?category=services&subcategory=esim).
 */

const SLUG = 'esim-viettel-vinaphone-mobifone'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function EsimViettelVinaphoneMobifonePage() {
  return <PhoneGuidePage slug={SLUG} />
}
