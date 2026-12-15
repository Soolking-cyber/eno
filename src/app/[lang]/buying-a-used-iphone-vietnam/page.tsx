import type { Metadata } from 'next'
import { SITE_NAME } from '@/lib/edition'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'
import { IphonePriceList } from '@/components/marketplace/iphone-price-list'
import { CiteBox } from '@/app/[lang]/hcmc-rent-index/cite-box'
import { DATA_LICENCE_URL, LICENCE_HTML, LICENCE_TEXT } from '@/lib/data-licence'
import { IPHONE_PRICES_CSV, IPHONE_PRICES_NAME, loadIphonePrices, type IphonePrices } from '@/lib/iphone-prices'

/**
 * BUYING A USED iPHONE IN VIETNAM — the English half; Vietnamese half at /kinh-nghiem-mua-iphone-cu.
 *
 * ⚠️ THE INSPECTION IS THE ARTICLE. Everything else is framing: a reader who does the ten checks
 * below avoids essentially every expensive mistake in this market, and a reader who does none of
 * them is relying on luck whatever the listing said. So the checks are ordered by what they cost you
 * if skipped, not by how easy they are.
 *
 * 2026-12-15: Sources list added (Reach: under 3 sources cited); check 2: the IMEI is on the SIM tray up to iPhone 13 and on iPhone 14 and later Apple lists only Settings and the box (Apple 108037)
 * (Apple: none from iPhone 14 on); check 3 and its FAQ name Apple's "Unable to verify this iPhone has a genuine Apple battery"
 * message beside a missing reading, so a blank screen is not the only sign of a third-party battery.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/buying-a-used-iphone-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words: the price list, the cite box and the Dataset JSON-LD below.
 */

const SLUG = 'buying-a-used-iphone-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG)
}

/**
 * ── THE PRICE TABLE AND ITS CITE BOX (owner, 2026-12-11: "3 ok") ───────────────────────────────────────────────────────────────
 * This page is the home of "iPhone asking prices on eno.vn" (src/lib/iphone-prices.ts): the list under the intro, the terms in
 * the cite box (#cite, CC BY 4.0, src/lib/data-licence.ts), the Dataset node, and /iphone-prices-vietnam.csv.
 * ⚠️ FAILS SOFT: a read that fails, or no model with a claim, renders the guide exactly as before — no list, no cite box, and no
 * Dataset (a Dataset describing figures the page does not show, the rent index's rule). Hourly, like the figures.
 * The cite box speaks English (`english`): the page is English-only.
 */
export const revalidate = 3600

const ORIGIN = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
const URL_ = `${ORIGIN}/${SLUG}`

function datasetLd(prices: IphonePrices): Record<string, unknown> {
  return {
    '@context': 'https://schema.org',
    '@type': 'Dataset',
    name: IPHONE_PRICES_NAME,
    description:
      `The typical asking price (25th to 75th percentile) in Vietnamese đồng of each iPhone model with enough live listings on ${SITE_NAME}, new and used together and every storage size, with the number of listings and of different sellers; computed hourly. A model is published only with at least 5 listings from at least 3 sellers. Asking prices, not sale prices.`,
    url: URL_,
    creator: { '@type': 'Organization', name: SITE_NAME, url: ORIGIN },
    license: DATA_LICENCE_URL,
    usageInfo: `${URL_}#cite`,
    isAccessibleForFree: true,
    dateModified: prices.computedAt,
    spatialCoverage: { '@type': 'Place', name: 'Vietnam' },
    distribution: [{ '@type': 'DataDownload', encodingFormat: 'text/csv', contentUrl: `${ORIGIN}${IPHONE_PRICES_CSV}` }],
  }
}

export default async function BuyingAUsedIPhoneVietnamPage({ params }: PhoneGuideRouteProps) {
  // A folder copy is the words alone: the price list, its cite box and the Dataset are this English page's (phone-guide.tsx).
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} />
  const prices = await loadIphonePrices().catch(() => null)
  if (!prices?.rows.length) return <PhoneGuidePage slug={SLUG} />
  const day = new Date(prices.computedAt).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' })
  // The year from the same Saigon date as the day, so a snapshot computed after 17:00 UTC on 31 December names one year.
  const year = day.slice(-4)
  const citation = `${SITE_NAME} (${year}). ${IPHONE_PRICES_NAME}, ${day}. ${URL_} ${LICENCE_TEXT}`
  const htmlSnippet = `${IPHONE_PRICES_NAME}, ${day} (<a href="${URL_}">${SITE_NAME}</a>, ${LICENCE_HTML})`
  return (
    <PhoneGuidePage
      slug={SLUG}
      ledeRow={<IphonePriceList lang="en" prices={prices} cite="here" />}
      afterSections={<CiteBox english url={URL_} htmlSnippet={htmlSnippet} citation={citation} />}
      jsonLd={[datasetLd(prices)]}
    />
  )
}
