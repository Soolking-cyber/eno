import { SITE_NAME } from '@/lib/edition'
import { sentenceDescription, titleWithSite } from '@/lib/meta-description'
import { formatMoneyFull } from '@/lib/vnd'
import { BAG_KG, isDefectLot } from '@/lib/coffee-prices'
import type { CoffeePriceList } from './load-coffee-prices'
import { liveFolderOf } from '@/lib/lang-pinned'
import { folderText } from '@/lib/i18n/folder-copy'
import { monthYearIn, longDayIn } from '@/lib/i18n/folder-dates'
import HEADS from '@/content/article-chrome/heads.json'

/**
 * ⚠️ DATED BY THE READ, NOT BY THE LAST CHANGE: the prices are live (the page is force-dynamic), so "listed on <today>" is
 * true, while the day a lot was created (September for the first lots) would read as a stale page in November.
 *
 * The title and description, one language per variant (the `/vi` twin is its own self-canonical URL, as the rent index's
 * meta.ts explains), with the live figures in the description: the commercial grades' lowest and highest price per kg and
 * per 60 kg bag, and the day they were priced.
 * ⚠️ "LISTED ON eno.vn", NEVER "VIETNAM'S PRICE" (plan review 2026-11-30): these are sellers' asking prices for graded lots,
 * not a market benchmark, and the words must not claim one. No figures (a failed read, no lots) → the plain wording.
 */
export function coffeePriceMeta(list: CoffeePriceList | null, lang: string): { title: string; description: string } {
  const vi = lang === 'vi'
  // Graded commercial lots only: a defect lot's price is not the low of the grades the snippet names (gate review).
  const commercial = list?.lots.filter((l) => l.kind === 'commercial' && !isDefectLot(l.title)) ?? []
  const prices = commercial.map((l) => l.price)
  const low = prices.length ? Math.min(...prices) : null
  const high = prices.length ? Math.max(...prices) : null
  const money = (v: number) => formatMoneyFull(v, '₫', vi ? 'vi' : 'en')
  const day = list ? new Date(list.readAt).toLocaleDateString(vi ? 'vi-VN' : 'en-GB', { day: 'numeric', month: vi ? 'numeric' : 'short', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }) : null
  const month = list ? new Date(list.readAt).toLocaleDateString('en-GB', { month: vi ? 'numeric' : 'short', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }) : null

  if (vi) {
    const title = `Giá cà phê nhân xanh Robusta bán sỉ theo kg${month ? `, tháng ${month}` : ''} | ${SITE_NAME}`
    const description =
      low !== null && high !== null && day
        ? `Giá cà phê Robusta nhân xanh eno Trading ngày ${day}: ${money(low)} – ${money(high)}/kg, tức ${money(low * BAG_KG)} – ${money(high * BAG_KG)} mỗi bao 60 kg. Bán từ 1 bao, theo sàng 18, 16, 13.`
        : `Giá chào bán cà phê Robusta nhân xanh Đắk Lắk trên ${SITE_NAME}: theo kg, theo bao 60 kg và theo tấn, từng loại sàng và tỷ lệ đen vỡ.`
    return { title, description: sentenceDescription(description) }
  }

  const folder = liveFolderOf(lang)
  if (folder) {
    const read = list ? new Date(list.readAt) : null
    const title = read ? folderText(HEADS.coffeeTitleMonth, lang, { month: monthYearIn(read, folder) }) : folderText(HEADS.coffeeTitle, lang)
    const description = low !== null && high !== null && read
      ? folderText(HEADS.coffeeDescription, lang, { site: SITE_NAME, day: longDayIn(read, folder), low: money(low), high: money(high), lowBag: money(low * BAG_KG), highBag: money(high * BAG_KG) })
      : folderText(HEADS.coffeeDescriptionPlain, lang, { site: SITE_NAME })
    return { title: titleWithSite(title, SITE_NAME, 60), description: sentenceDescription(description) }
  }

  const title = titleWithSite(`Green Robusta Coffee Price per kg, Vietnam${month ? ` (${month})` : ''}`, SITE_NAME, 60)
  const description =
    low !== null && high !== null && day
      ? `eno Trading's wholesale green Robusta listed on ${SITE_NAME}, ${day}: ${money(low)} – ${money(high)} per kg, ${money(low * BAG_KG)} – ${money(high * BAG_KG)} per 60 kg bag. From one bag, by screen grade.`
      : `Wholesale green Robusta from Đắk Lắk listed on ${SITE_NAME}: prices per kg, per 60 kg bag and per tonne, by screen grade and defect ratio.`
  return { title, description: sentenceDescription(description) }
}
