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

/** The words of `title` that at least one of the others does not have, in its own order; '' when every one of them is shared. */
export function ownWords(title: string, others: readonly string[]): string {
  const theirs = others.map(words)
  return words(title).filter((w) => theirs.some((t) => !t.some((x) => same(x, w)))).join(' ')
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
