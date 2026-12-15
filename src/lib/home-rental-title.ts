/**
 * ⛔ A HOME FOR RENT FILED AS SOMETHING FOR SALE (A11, 2026-12-15). "FOR RENT: MINI VILLA HOUSE …" sat under Furniture › Sofa with the
 * condition "used", so its page and the product feeds told search engines a 14-million-đồng second-hand sofa was on sale. One rule for
 * the publish guard (listing-guard.ts), the page's structured data (listing-jsonld.ts), the feeds (product-feed.ts) and the correction
 * script (scripts/fix-homes-filed-as-goods.ts).
 *
 * ⚠️ THE TITLE MUST OPEN ON IT, OR SAY "<a home> for rent". A word anywhere is not enough: "bed for a rented room" and "lều, nhà bạt cho
 * thuê" are goods. A home word right after "for rent" / "cho thuê" — a description or two between in English — is the whole test.
 * Client-safe: no imports.
 */
export type HomeRentalShelf = 'house-rental' | 'apartment-rental' | 'room-rental'

/** The end of a word in either language: `\\b` reads "ộ" as a boundary. */
const END = '(?![\\p{L}\\p{N}])'
// ⚠️ THE PUBLISH GUARD REFUSES ON THESE WORDS, so a word that also names equipment or a workplace gets its exceptions here (commit
// gate, 2026-12-15): "For rent: studio lights", "Karaoke room for rent", "Cho thuê nhà kho / nhà xưởng" are not homes.
const EN: [HomeRentalShelf, string][] = [
  ['apartment-rental', 'apartments?|condos?|condominiums?|studios?(?![\\p{L}\\p{N}])(?!\\s+(?:lights?|lighting|lamps?|flash\\w*|strobes?|mics?|microphones?|monitors?|speakers?|headphones?|equipment|gear|kits?|stands?|backdrops?|softbox\\w*|sessions?|time|hire|space))|penthouses?|duplex'],
  ['house-rental', 'houses?|villas?|townhouses?'],
  ['room-rental', 'rooms?|bedrooms?'],
]
const VI: [HomeRentalShelf, string][] = [
  ['apartment-rental', 'căn hộ|chung cư|studio(?!\\s+(?:chụp|ảnh|thu|quay|ghi|livestream|make|trang|tập|nhảy|yoga|đèn|thiết bị))|penthouse|duplex'],
  ['house-rental', 'nhà(?!\\s+(?:bạt|phao|hơi|lều|rạp|bóng|chó|mèo|búp bê|kho|xưởng|máy|hàng|xe|kính|vệ sinh|container|di động|tiền chế|lắp ghép|sách))|biệt thự|villa'],
  ['room-rental', 'phòng trọ|phòng ngủ|phòng cho thuê|phòng ở'],
]
/** Things named with a home word that nobody lives in: a whole word before it, never the tail of one ("smart room" is not "art room"). */
const NOT_A_HOME = /(?:^|[^\p{L}\p{N}])(?:doll|dog|cat|bird|play|tree|bounc\w*|inflatable|party|meeting|tent|karaoke|storage|store|recording|music|rehearsal|practice|conference|function|event|class|server|cold|green|boat|photo|photography|dance|yoga|film|video|podcast|tattoo|art|pilates)\s*-?\s*(?:house|room|studio)s?(?![\p{L}\p{N}])/iu
/** "Villa for rent or sale", "Sell house, 10 rooms for rent": the home itself is for sale too, and the aisle may be right (review, 2026-12-15). */
const FOR_SALE = /(?:^|[^\p{L}\p{N}])(?:sale|sell|selling|bán|nhượng)(?![\p{L}\p{N}])/iu
/** …but "tiện buôn bán", "bán hàng": a house to let where a shop can trade. */
const TRADING = /buôn bán|bán hàng/giu
const rule = (src: string) => new RegExp(src, 'iu')
const OPEN = '^[^\\p{L}\\p{N}]*'
const RULES: [HomeRentalShelf, RegExp][] = [
  // The nearest home word decides: one pattern per word gap, so "FOR RENT: MINI VILLA HOUSE" is a house at its first home word.
  ...[0, 1, 2, 3].flatMap((gap) => EN.map(([s, w]): [HomeRentalShelf, RegExp] => [s, rule(`${OPEN}for (?:rent|lease)[^\\p{L}\\p{N}]+(?:[\\p{L}\\p{N}.'-]+\\s+){${gap}}(?:${w})${END}`)])),
  ...EN.map(([s, w]): [HomeRentalShelf, RegExp] => [s, rule(`${OPEN}(?:[\\p{L}\\p{N}.'-]+\\s+){0,3}(?:${w})\\s+for\\s+(?:rent|lease)${END}`)]),
  ...VI.map(([s, w]): [HomeRentalShelf, RegExp] => [s, rule(`${OPEN}(?:cần\\s+)?cho\\s+thuê[^\\p{L}\\p{N}]+(?:nguyên\\s+(?:căn\\s+)?|gấp\\s+)?(?:${w})${END}`)]),
]

/** Which home a title offers for rent, or null when it does not plainly offer one. */
export function homeForRent(...titles: (string | null | undefined)[]): HomeRentalShelf | null {
  for (const raw of titles) {
    const t = raw?.normalize('NFC').replace(/\s+/g, ' ').trim()
    if (!t || NOT_A_HOME.test(t) || FOR_SALE.test(t.replace(TRADING, ' '))) continue
    for (const [shelf, re] of RULES) if (re.test(t)) return shelf
  }
  return null
}

/** Categories and intents where such a title is at home: a rental, a wanted ad, a letting agent's service, a job, a community notice. */
const GOODS_INTENTS = new Set(['sell', 'wholesale', 'free'])
/** Not `property`, where homes are sold: "House with 10 rooms for rent" there is a house for sale with tenants. */
const HOME_AISLES = new Set(['rentals', 'property'])
/** Is this row a home for rent filed as goods? */
export function homeFiledAsGoods(l: { categorySlug: string; listingType: string; title: string; titleVi?: string | null }): boolean {
  return !HOME_AISLES.has(l.categorySlug) && GOODS_INTENTS.has(l.listingType) && homeForRent(l.title, l.titleVi) !== null
}
