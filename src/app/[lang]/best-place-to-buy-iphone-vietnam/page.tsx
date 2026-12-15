import type { Metadata } from 'next'
import { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideFolder, phoneGuideFolderMetadata, phoneGuideMetadata, type PhoneGuideRouteProps } from '@/components/marketplace/phone-guide'
import { NewIphoneBlock, newIphoneOffers } from '../iphone-18-vietnam/new-offers-block'
import { IphonePriceList } from '@/components/marketplace/iphone-price-list'
import { loadIphonePrices } from '@/lib/iphone-prices'

/**
 * WHERE TO BUY AN iPHONE IN VIETNAM — the English half of the pair; the Vietnamese half is
 * /mua-iphone-o-dau-uy-tin and is written from scratch, not translated.
 *
 * ⚠️ THE ADVICE IS SPECIFIC AND CHECKABLE, because a guide that says "buy from a reputable shop"
 * ranks for nothing and helps nobody. Where a figure is a range rather than a fact, it says so.
 *
 * ⛔ NO SHOP IS RANKED OR RECOMMENDED BY NAME AS "BEST". The marketplace lists several of these
 * retailers and takes affiliate revenue from some of them, so a ranking here would be an ad wearing
 * an editorial byline. Naming what each KIND of shop is good and bad at is the honest version, and
 * it is also the version that survives a retailer changing its prices next month.
 * ⚠️ THE "iPhone 18 on eno.vn" BLOCK UNDER THE INTRO (2026-11-26, new-offers-block.tsx) DOES NOT BREAK THIS: it is not part of
 * the article (no section, not in "On this page"), it ranks nothing — the lowest listed price per model and the shop listing
 * it — and it says in the same breath that the site may earn a commission. The advice below is unchanged by it.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/best-place-to-buy-iphone-vietnam.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */
/**
 * ⚠️ ONE HOUR, SINCE 2026-11-26, for the "iPhone 18 on eno.vn" block under the intro (new-offers-block.tsx) — the cheapest new
 * Pro, Pro Max and Duo the shops list here. The article itself is static text; the block reads live listings, so without a
 * `revalidate` a page built before the import would never show it. With none listed (or a failed read) the block is absent and
 * the page is the article as it always was.
 */
export const revalidate = 3600

const SLUG = 'best-place-to-buy-iphone-vietnam'

/**
 * `[lang]` is `en`, or a live language folder whose translation of this guide is complete (`/<folder>/<slug>`, step 2 of the
 * phone-guides plan): that copy's head and page are the folder's (phone-guide.tsx). Until then the proxy sends it to English.
 * The title says the searches it is found for, "best place to buy iphone in vietnam" and "buy iphone in vietnam" (Search Console,
 * Reach's weekly refresh plan, 2026-12-08: 801 impressions at position 8.2, "place" missing from the old title).
 */
export async function generateMetadata({ params }: PhoneGuideRouteProps): Promise<Metadata> {
  const folder = phoneGuideFolder((await params).lang, SLUG)
  return folder ? phoneGuideFolderMetadata(SLUG, folder) : phoneGuideMetadata(SLUG, { titleMax: 60 })
}

/**
 * The listing rail right after the first section (the reader came for the inventory). The JSON's `sources` (2026-12-11: the dated
 * price comparison in the FAQ, merged in from the retired guide /guides/is-it-cheaper-to-buy-iphone-in-vietnam) are the Article's
 * `citation` in JSON-LD only: this page has never shown them as a Sources list (`listSources: false`).
 */
const OPTIONS = { railAfter: 'where-to-shop', listSources: false } as const

export default async function BestPlaceToBuyIPhoneVietnamPage({ params }: PhoneGuideRouteProps) {
  // A folder copy is the words alone: no new-iPhone block, no price list, no listing rail (phone-guide.tsx). Its Sources list stays off.
  const folder = phoneGuideFolder((await params).lang, SLUG)
  if (folder) return <PhoneGuideFolderPage slug={SLUG} folder={folder} listSources={OPTIONS.listSources} />
  // `ledeRow` only WITH rows: an empty one would still move the phone's "On this page" row up under the lede (SeoArticle).
  const [offers, prices] = await Promise.all([newIphoneOffers(), loadIphonePrices().catch(() => null)])
  // Each block only with rows (the price list fails soft: src/lib/iphone-prices.ts); with neither, no ledeRow at all, since an
  // empty one would move the phone's "On this page" row (seo-article.tsx).
  const priced = prices?.rows.length ? prices : null
  if (!offers.length && !priced) return <PhoneGuidePage slug={SLUG} {...OPTIONS} />
  return <PhoneGuidePage slug={SLUG} {...OPTIONS} ledeRow={<>{offers.length ? <NewIphoneBlock lang="en" rows={offers} /> : null}{priced ? <IphonePriceList lang="en" prices={priced} cite="home" /> : null}</>} />
}
