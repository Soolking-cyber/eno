import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'
import { NewIphoneBlock, newIphoneOffers } from '../iphone-18-vietnam/new-offers-block'
import { IphonePriceList } from '@/components/marketplace/iphone-price-list'
import { loadIphonePrices } from '@/lib/iphone-prices'

/**
 * MUA iPHONE Ở ĐÂU UY TÍN — the Vietnamese half of the pair.
 *
 * ⛔ WRITTEN, NOT TRANSLATED, and the two articles deliberately diverge. The English page spends its
 * length on what a foreigner cannot assume — that a passport is enough, what VN/A means, how the VAT
 * refund works. A Vietnamese reader already knows all of that and is asking different questions:
 * which chain is actually cheapest after the promotion, what "máy trưng bày" and "hàng dựng" mean,
 * how to check a shop before paying a deposit, and whether the online price is the real price.
 * Machine-translating either page would answer the wrong questions in both languages.
 *
 * ⚠️ NO SHOP IS NAMED AS "UY TÍN NHẤT". The marketplace lists several of these retailers and earns
 * affiliate revenue from some, so a ranking here would be an advertisement with an editorial byline.
 * ⚠️ The "iPhone 18 trên eno.vn" block under the intro (2026-11-26, new-offers-block.tsx) is outside the article, ranks nothing
 * (the lowest listed price per model and its shop) and carries the commission line — see the English pair's header.
 *
 * THE WORDS ARE DATA SINCE 2026-12-15: src/content/phone-guides/mua-iphone-o-dau-uy-tin.json, rendered by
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

const SLUG = 'mua-iphone-o-dau-uy-tin'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default async function MuaIPhoneODauUyTinPage() {
  // `ledeRow` only WITH rows: an empty one would still move the phone's "On this page" row up under the lede (SeoArticle).
  const [offers, prices] = await Promise.all([newIphoneOffers(), loadIphonePrices().catch(() => null)])
  // Each block only with rows (the price list fails soft: src/lib/iphone-prices.ts); with neither, no ledeRow at all, since an
  // empty one would move the phone's "On this page" row (seo-article.tsx).
  const priced = prices?.rows.length ? prices : null
  if (!offers.length && !priced) return <PhoneGuidePage slug={SLUG} railAfter="dia-chi-mua" />
  return <PhoneGuidePage slug={SLUG} railAfter="dia-chi-mua" ledeRow={<>{offers.length ? <NewIphoneBlock lang="vi" rows={offers} /> : null}{priced ? <IphonePriceList lang="vi" prices={priced} cite="home" /> : null}</>} />
}
