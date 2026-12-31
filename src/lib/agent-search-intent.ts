import { parseQuery } from '@/lib/query-parse'
import { formatMoneyFull } from '@/lib/vnd'

/**
 * A QUESTION TYPED AS WORDS, READ INTO THE SEARCH'S OWN FIELDS — for the agent surfaces only (/api/agent-search, the
 * /.well-known/search fallback, and NLWeb /ask), which hand search_listings one string.
 *
 * ⛔ WHY (Netlify AXIS, 2026-12-10, vi-rent): an agent asked "phòng trọ quận 7 dưới 6 triệu" and got a sleep speaker and a
 * moving service; "cho thuê phòng quận 7" got an e-scooter in Quận 2 and a villa sold as a sofa; "room district 7 under
 * 6 million" got guides only. Every word was ANDed as text, and "dưới", "triệu", "cho thuê", "trọ", "giá rẻ" are in no
 * listing. The same request in search_listings' own fields (rentals, ≤ 6,000,000 đ, cheapest first, "quận 7") found 49
 * District 7 rentals from 3.4M. The district already worked (district-query.ts, inside the search); this reads the rest.
 *
 * ⚠️ A FALSE READING IS WORSE THAN NONE (query-parse.ts's rule). Two commit-gate rounds proved it here, each finding NEW
 * false readings in this file's own price code: "quận 2 - 6 triệu" as 2–6M (district lost), "1.200 triệu" as 1.2M,
 * "pro max 25 triệu" with "max" eaten, "thuê bao" as rent; then "more than 5 million" and "approximately 6 million" as a
 * CEILING, "3 tỷ đồng phú nhuận" keeping the currency as a word. The answer to a mechanism that grows an edge each round is
 * less mechanism: a price is read only where the person NAMED the bound (query-parse.ts `explicit`), never from a bare
 * amount, which query-parse.ts itself calls safe only behind a removable chip. So: every rule fails toward "leave it as
 * words", the answer says what it read ("Read as"), and a reading is STATE — a page reached from it carries the fields,
 * never words to read again (agent-search.ts agentSearchUrl).
 *
 * What is read, and nothing else:
 *  · FOR RENT → type rent: "cho thuê", "for rent", "to rent", "for lease", "rental(s)", "rent"; and "thuê" ("cần/muốn/tìm
 *    thuê") ONLY right before a home or a named vehicle (THUE_THING) — "thuê bao" is a subscription, "thuê thợ", "thuê gia
 *    sư" are hiring, "thuế" is tax, and a bare "thuê xe" is as often a car WITH a driver or a moving truck (services).
 *  · A VEHICLE TO RENT → its rentals aisle (VEHICLES), beside a for-rent word and only when no home is named (HOME: "car
 *    parking" is the flat's).
 *  · A ROOM TO RENT → category rentals: "phòng trọ", "nhà trọ", "boarding house/room" (no listing says "trọ": titles
 *    read "Studio 20 m²"); and, beside a for-rent word, "phòng"/"room(s)" — not a room of the home ("2 phòng", "phòng ngủ"),
 *    not "văn phòng", not Phong Nha.
 *  · A PRICE → price_min / price_max, ONLY a bound the person named, as query-parse.ts reads it (`explicit`: "dưới", "trên",
 *    "under", "over", "below", "above" + an amount with a money unit), and a RANGE in a form with no other reading:
 *    "từ|between|from A … đến|to|and B <unit>", or full-digit amounts ("3.000.000 - 5.000.000 đ"); "1.200 triệu" is twelve
 *    hundred million, "2.250 tỷ" two and a quarter. NOT a bare amount ("25 triệu", "max 6tr", "tối đa 6 triệu", "more than",
 *    "approximately"): any bare amount among them and no price is read — the words stay as typed. Read on a copy without a
 *    "/tháng", "per month" tail, with Đồng Nai / Tháp / Khởi / Xoài held whole (query-parse.ts takes "triệu đồng" as the
 *    currency); the copy replaces the words only when a price is read, with "giá"/"price" right before it.
 *  · CHEAP → cheapest first: "giá rẻ", "rẻ (nhất)", "cheap(est)", "affordable", "inexpensive", "low cost".
 *  · Lead-ins that ask rather than describe, at the start only: "tìm", "tôi cần", "find", "looking for", "show me"…
 */

type VehicleRental = 'ebike-rental' | 'motorbike-rental' | 'car-rental' | 'bicycle-rental'

export type IntentFilters = {
  type?: 'rent'
  category?: 'rentals'
  subcategory?: VehicleRental
  price_min?: number
  price_max?: number
  sort?: 'price-low'
}

export type AgentIntent = IntentFilters & {
  /** The words still searched as text (the district phrase and any -word among them). */
  text: string
  /** What was read, in words, for the answer's "Read as" line. Empty = nothing read. */
  read: string[]
}

/** search_listings' own fields for an intent (only those read). */
export function intentFilters(i: AgentIntent): IntentFilters {
  const f: IntentFilters = {}
  if (i.type) f.type = i.type
  if (i.category) f.category = i.category
  if (i.subcategory) f.subcategory = i.subcategory
  if (i.price_min !== undefined) f.price_min = i.price_min
  if (i.price_max !== undefined) f.price_max = i.price_max
  if (i.sort) f.sort = i.sort
  return f
}

// ⛔ NO LOOKBEHIND (an older Safari fails the whole bundle on one): a word's left edge is a captured group put back.
// U+2060 (word joiner) counts as part of a word: it holds "Đồng Nai" together through the price reading (holdNames).
const L = '(^|[^\\p{L}\\p{N}\\u2060])'
const R = '(?=$|[^\\p{L}\\p{N}\\u2060])'
const re = (body: string, flags = 'iu') => new RegExp(`${L}(?:${body})${R}`, flags)

/** Removes the first match of `rx` (whose group 1 is the left edge): the text without it, and the words taken. */
function take(s: string, rx: RegExp): [string, string | null] {
  const m = rx.exec(s)
  if (!m) return [s, null]
  const edge = m[1] ?? ''
  return [s.slice(0, m.index) + edge + ' ' + s.slice(m.index + m[0].length), m[0].slice(edge.length).trim()]
}

const tidy = (s: string) => s.replace(/⁠/g, ' ').replace(/\s+/g, ' ').replace(/\s+([,;.])/g, '$1')
  .replace(/^[\s,;.\-–]+|[\s,;.\-–]+$/g, '').replace(/([,;])(\s*[,;])+/g, '$1').trim()

const LEAD_IN = /^(?:tôi cần tìm|tôi cần|tôi muốn tìm|tôi muốn|cần tìm|tìm kiếm|tìm giúp tôi|tìm giúp|tìm|find me|find|i'm looking for|i am looking for|looking for|search for|show me|i need|i want)\s+/iu

const RENT = re('cho thuê|cho thue|for rent|to rent|for lease|rentals|rental|rent')
const THINGS = 'phòng|nhà|căn hộ|chung cư|studio|xe máy|xe tay ga|xe đạp|xe điện|xe tự lái|ô tô tự lái|mặt bằng|văn phòng|biệt thự|villa|homestay|kho|officetel|condotel'
const THUE_THING = new RegExp(`${L}(?:(?:cần|muốn|tìm)\\s+)?thuê(?=\\s+(?:${THINGS})${R})`, 'iu')

// A vehicle to rent is its own aisle: measured 2026-12-10, "cheap motorbike rental district 1" read as for rent + the word
// "motorbike", cheapest first, put District 1 STUDIOS first (their text mentions motorbike parking). "xe máy điện" before
// "xe máy". A bare "bike" stays text: in Vietnam it is as often a motorbike as a bicycle.
const VEHICLES: [VehicleRental, RegExp, string][] = [
  ['ebike-rental', re('xe máy điện|xe may dien|xe điện|xe dien|e-bikes?|ebikes?|e-scooters?|electric scooters?|electric motorbikes?'), 'electric scooter rentals'],
  ['motorbike-rental', re('xe máy|xe may|xe tay ga|motorbikes?|motorcycles?|scooters?'), 'motorbike rentals'],
  ['car-rental', re('ô tô tự lái|o to tu lai|xe tự lái|xe tu lai|ô tô|o to|xe hơi|xe hoi|self-drive cars?|cars?'), 'car rentals'],
  ['bicycle-rental', re('xe đạp|xe dap|bicycles?'), 'bicycle rentals'],
]
// A home named anywhere means the vehicle is a feature of it ("căn hộ … chỗ đậu ô tô", "studio with motorbike parking").
// Accented "phòng"/"nhà" only: unaccented they are Phong Nha and Nha Trang, where people rent motorbikes.
const HOME = re('căn hộ|can ho|chung cư|chung cu|phòng|nhà|biệt thự|biet thu|apartments?|studios?|condos?|flats?|rooms?|house|houses|villas?|homestay|duplex|penthouse|parking|đậu xe|dau xe|gửi xe|gui xe|để xe|de xe')

const ROOM_TO_RENT = re('phòng trọ|phong tro|nhà trọ|nha tro|boarding house|boarding room')
// Beside a for-rent word only. Group 2 (a number or "văn" right before) refuses it: "2 phòng", "văn phòng".
const ROOM = new RegExp(`${L}(\\d+\\s?|văn\\s+|van\\s+)?(?:phòng|phong|rooms|room)(?!\\s+(?:ngủ|ngu|khách|khach|tắm|tam|bếp|bep|làm việc|lam viec|vệ sinh|ve sinh|nha))${R}`, 'iu')
function takeRoom(s: string): [string, string | null] {
  const m = ROOM.exec(s)
  if (!m || m[2]) return [s, null]
  return take(s, ROOM)
}

const CHEAP = re('giá rẻ nhất|giá rẻ|gia re nhat|gia re|rẻ nhất|rẻ|cheapest|cheap|affordable|inexpensive|low[- ]cost|low price')

/* ─── price ───────────────────────────────────────────────────────────────────────────────────── */

// "đồng" + one of these is only ever the place (Đồng Nai, Đồng Tháp, Đồng Khởi, Đồng Xoài): held with a word joiner (U+2060)
// through query-parse.ts, which reads "3 triệu đồng" as one price, then put back as a space. ⛔ ONLY THESE: "Phú", "Hồ", "Hòa"
// … also start the NEXT place after a currency "đồng" ("dưới 3 tỷ đồng phú nhuận", "… đồng hồ chí minh"), gate round 2.
const DONG_NAMES = re('(?:đồng|dong)\\s+(?:nai|tháp|thap|khởi|khoi|xoài|xoai)', 'giu')
const holdNames = (s: string) => s.replace(DONG_NAMES, (m, edge: string) => edge + m.slice(edge.length).replace(/\s+/g, '\u2060'))

const TAIL = new RegExp(`(\\d\\s*(?:triệu|trieu|tr|million|mil|tỷ|ty|billion|k|nghìn|ngàn|đồng|đ|vnd|vnđ)?)\\s*(?:\\/\\s*|per\\s+|a\\s+|mỗi\\s+|một\\s+)(?:tháng|thang|month|mo)${R}`, 'giu')
/** "giá" / "price" right before a price that was read. */
const LEAD = new RegExp(`${L}(?:giá|price)\\s*$`, 'iu')

const NUM = '\\d{1,3}(?:[.,]\\d{3})+|\\d+(?:[.,]\\d{1,2})?'
const UNIT = 'triệu|trieu|tr|millions|million|mil|tỷ|ty|billions|billion|nghìn|nghin|ngàn|ngan|k|đồng|đ|vnd|vnđ'
const RANGE_WORDS = new RegExp(`${L}(?:từ|tu|between|from)\\s+(${NUM})\\s*(${UNIT})?\\s*(?:đến|den|tới|toi|to|and|-|–)\\s*(${NUM})\\s*(${UNIT})${R}`, 'iu')
const FULL = '\\d{1,3}(?:[.,]\\d{3}){2,}'
const RANGE_FULL = new RegExp(`${L}(?:(?:từ|tu|between|from)\\s+)?(${FULL})\\s*(?:đồng|đ|vnd|vnđ)?\\s*(?:đến|den|tới|toi|to|and|-|–)\\s*(${FULL})\\s*(?:đồng|đ|vnd|vnđ)?${R}`, 'iu')

const scale = (unit: string | undefined) => {
  const u = (unit ?? '').toLowerCase()
  if (/^(tỷ|ty|billion)/.test(u)) return 1e9
  if (/^(triệu|trieu|tr|million|mil)/.test(u)) return 1e6
  if (/^(nghìn|nghin|ngàn|ngan|k)$/.test(u)) return 1e3
  return 1
}
/** "1.200" and "1,200,000" group thousands ("1.200 triệu"); "6.5" and "6,5" are decimals — and so is "2.250 tỷ": no
 *  listing asks two thousand billion. */
const num = (s: string, unitScale = 1) =>
  /^\d{1,3}(?:[.,]\d{3})+$/.test(s) && !(unitScale === 1e9 && /^\d{1,3}[.,]\d{3}$/.test(s)) ? Number(s.replace(/[.,]/g, '')) : Number(s.replace(',', '.'))
/** query-parse.ts's floor: nothing here is listed under it. */
const PRICE_FLOOR = 50_000

type PriceRead = { text: string; min?: number; max?: number }

/** `s` without the price phrase at `at`, and "giá"/"price" right before it. */
function cut(s: string, at: number, length: number): string {
  return `${s.slice(0, at).replace(LEAD, '$1')} ${s.slice(at + length)}`
}

export function readPrice(s: string): PriceRead | null {
  const t = holdNames(s).replace(TAIL, '$1')
  const words = RANGE_WORDS.exec(t)
  const full = words ? null : RANGE_FULL.exec(t)
  const range = words ?? full
  if (range) {
    let lo: number, hi: number
    if (words) {
      const sa = scale(words[3] ?? words[5]), sb = scale(words[5])
      lo = num(words[2], sa) * sa; hi = num(words[4], sb) * sb
    } else { lo = num(full![2]); hi = num(full![3]) }
    if (lo >= PRICE_FLOOR && lo <= hi) {
      const edge = range[1] ?? ''
      return { text: cut(t, range.index + edge.length, range[0].length - edge.length), min: lo, max: hi }
    }
  }
  const parsed = parseQuery(t)
  const bounds = parsed.facets.filter((f) => f.kind !== 'year')
  // Only bounds the person named. One bare amount among them and nothing is read (query-parse.ts: an inferred price is a
  // soft reading, safe only behind a chip a person can take off).
  if (!bounds.length || bounds.some((f) => !f.explicit)) return null
  // The words minus each bound, where it is found as typed; query-parse.ts's own text where it is not (it re-spaces a glued
  // operator). Its year facet stays in the words: search_listings has no year field.
  const year = parsed.facets.find((f) => f.kind === 'year')
  let rest = t
  for (const f of bounds) {
    const at = rest.indexOf(f.source)
    if (at < 0) { rest = year ? `${parsed.text} ${year.source}` : parsed.text; break }
    rest = cut(rest, at, f.source.length)
  }
  return { text: rest, min: parsed.priceMin, max: parsed.priceMax }
}

const money = (n: number) => formatMoneyFull(n, '₫', 'en')
const sayPrice = (min?: number, max?: number) =>
  min !== undefined && max !== undefined ? (min === max ? money(max) : `${money(min)} to ${money(max)}`)
    : max !== undefined ? `up to ${money(max)}` : `from ${money(min!)}`

export function readIntent(q: string): AgentIntent {
  const out: AgentIntent = { text: '', read: [] }
  let s = q.normalize('NFC').replace(/\s+/g, ' ').trim().replace(LEAD_IN, '')
  let hit: string | null

  ;[s, hit] = take(s, RENT)
  if (!hit) [s, hit] = take(s, THUE_THING)
  if (hit) {
    out.type = 'rent'; out.read.push('for rent')
    let again: string | null
    do { [s, again] = take(s, RENT) } while (again)
  }
  if (out.type && !HOME.test(s)) {
    for (const [sub, rx, said] of VEHICLES) {
      ;[s, hit] = take(s, rx)
      if (!hit) continue
      out.category = 'rentals'; out.subcategory = sub; out.read.push(said)
      break
    }
  }
  if (!out.subcategory) {
    ;[s, hit] = take(s, ROOM_TO_RENT)
    if (!hit && out.type) [s, hit] = takeRoom(s)
    if (hit) { out.category = 'rentals'; out.read.push('rentals') }
  }

  const price = readPrice(s)
  if (price) {
    s = price.text
    if (price.min !== undefined) out.price_min = price.min
    if (price.max !== undefined) out.price_max = price.max
    out.read.push(sayPrice(price.min, price.max))
  }

  ;[s, hit] = take(s, CHEAP)
  if (hit) { out.sort = 'price-low'; out.read.push('cheapest first') }

  out.text = tidy(s)
  return out
}

/** The fields an agent may pass to /api/agent-search instead of words to read (search_listings' own names). */
export const FILTER_PARAMS = ['type', 'category', 'subcategory', 'price_min', 'price_max', 'sort'] as const
export type GivenFilters = Partial<Record<(typeof FILTER_PARAMS)[number], string | number>>

/** Those fields from a URL, as given (the tool's own schema validates them); null when none is given. */
export function filtersFromParams(sp: URLSearchParams): GivenFilters | null {
  const f: GivenFilters = {}
  for (const k of FILTER_PARAMS) {
    const v = sp.get(k)?.trim()
    if (!v) continue
    f[k] = k === 'price_min' || k === 'price_max' ? Number(v) : v.slice(0, 60)
  }
  return Object.keys(f).length ? f : null
}
