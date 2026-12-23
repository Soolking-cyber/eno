import { TITLE_MAX_PX, titlePx } from './serp-width'
import { clipTitle, fitsTitle, titleWithPrice } from './meta-description'

/**
 * ⛔ TWO ITEMS NEVER SHARE A <title> BECAUSE ONE CUT TOOK AWAY WHAT TELLS THEM APART (A15, 2026-12-15). A shop lists the S/M and the
 * M/L of one watch, or one internet plan in three cities, at one price; the title was cut before the size or the city, and Google
 * saw 25 pages in pairs. When a title had to be cut AND a live item of the same shop reads the same once cut, the words this item
 * has and the other lacks go back in, before the price: "Apple Watch Series 10 46mm… · S/M — 10,090,000 đ".
 * ⚠️ FROM THE TWO TITLES THEMSELVES, never a list of sizes or cities: nothing is invented, and any shop's next pair is covered.
 */
// A barcode (8 to 14 digits) tells two items apart for a till, not for a reader; "(25062PC34G)/Silver" is a code and a colour.
const words = (s: string) => s.replace(/\)\//g, ') ').split(/\s+/).map((w) => w.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}"″%]+$/gu, '')).filter((w) => w && !/^\d{8,14}$/.test(w))
const same = (a: string, b: string) => a.toLocaleLowerCase('vi') === b.toLocaleLowerCase('vi')

// A number says nothing without its unit: "· 90 Celesta Rise" was a flat of 90 m² (2026-12-23).
const UNIT = /^(m²|m2|gb|tb|mm|cm|km|cc|kg|w|inch|mbps)$/i

/** The words of `title` that at least one of the others does not have, in its own order; '' when every one of them is shared. */
export function ownWords(title: string, others: readonly string[]): string {
  const theirs = others.map(words)
  const mine = words(title)
  const own = mine.map((w) => theirs.some((t) => !t.some((x) => same(x, w))))
  return mine.filter((w, i) => own[i] || (i > 0 && own[i - 1] && UNIT.test(w) && /^[\d.,]+$/.test(mine[i - 1]))).join(' ')
}

/** A seller's Markdown marks are not words: "# FULLY FURNISHED STUDIO", "🏡 **1-BEDROOM APARTMENT**" (7 live listings, 2026-12-23). A pair, or the opening mark of one the length limit cut: "3** hotel" stays. */
export const plainHead = (title: string): string => title.replace(/^\s*#{1,6}\s+/, '').replace(/(^|\s)\*\*(\S|\S[^*]*\S)\*\*(?![*\p{L}\p{N}])/gu, '$1$2').replace(/(^|\s)\*\*(?=\p{Lu})/u, '$1').replace(/\s+/g, ' ').trim() || title

/** A home's title in fewer letters, every fact kept: "2BR apartment 90 m² · …" (Vietnamese "Căn hộ 2PN 90 m² · …"). */
export const homeShort = (title: string): string =>
  title.replace(/^(\d+)-bedroom /i, '$1BR ').replace(/^(Căn hộ (?:dịch vụ )?\d+) phòng ngủ(?= )/, '$1PN').replace(/, (?=[\d.,]+ m² · )/, ' ')

/**
 * ⛔ A HOME'S <title> IS SAID SHORTER, NOT CUT (owner, 2026-12-23). An imported home reads "2-bedroom apartment, 90 m² · Celesta Rise,
 * Nha Be": beside its price it lost the building ("… · Celesta Rise…") or came back as "2-bedroom apartm… · 90 Celesta Rise Nha Be".
 * The first of these that fits beside the price: the title, homeShort, then without the district after the building, then without the
 * word "apartment". Only the importers' shape; any other title, and a home none of them fits, keeps its words for the cut.
 * ⛔ Only a district or town is left out, never a size (every ending dropped from the 5,477 live rentals was one). "Ward 5" and "12 Lê Lợi" keep theirs: several districts have one. ⛔ For rentals only (the caller's gate). ⚠️ `dropped`: a fact was left out, so a twin must be looked for (the page does).
 */
export function homeHead(title: string, price: string, max = 60): { head: string; dropped: boolean } {
  if (!/^(\d+-bedroom |Studio |Duplex |Room |Căn hộ |Phòng |Biệt thự |Nhà )/.test(title) || !/ · /.test(title)) return { head: title, dropped: false }
  const short = homeShort(title)
  const place = /^(.* · [^·]+), (?:District \d+|Quận \d+|[^,·\d]+)$/.exec(short)?.[1]
  const building = place && !/(ward|phường|p\.|số|street|hẻm|đường) ?\d+$| · (?:\d|đường |hẻm )[^·]*$/i.test(place) ? place : short
  const bare = building.replace(/^(\d+BR) (?:serviced )?apartment /i, '$1 ').replace(/^Căn hộ (?:dịch vụ )?(?=\d+PN )/, '')
  const tail = price ? ` — ${price}` : ''
  const head = [title, short, building, bare].find((t) => fitsTitle(`${t}${tail}`, max)) ?? short
  return { head, dropped: head !== title && head !== short }
}

/** Was this title cut to make its <title>? */
export const isCut = (head: string, title: string): boolean => !head.startsWith(title)

/**
 * The <title> of a listing whose cut title other items share: its head, shorter, then its own words, then the price. The plain head
 * when it has no word of its own or they leave the head nothing to say.
 */
export function titleApart(title: string, price: string, siteName: string, others: readonly string[], max = 60): string {
  const plain = titleWithPrice(title, price, siteName, max)
  const own = ownWords(title, others)
  if (!own) return plain
  const tail = ` · ${own}${price ? ` — ${price}` : ''}`
  const room = max - tail.length
  const px = TITLE_MAX_PX - titlePx(tail)
  // Under about four words of the item's name the line says nothing: the words give way, then the price.
  if (room < 18 || px < 160) {
    if (!price) return plain
    const bare = titleApart(title, '', siteName, others, max)
    return bare === titleWithPrice(title, '', siteName, max) ? plain : bare
  }
  const out = `${clipTitle(title, room, px)}${tail}`
  return fitsTitle(out, max) ? out : plain
}
