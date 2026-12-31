import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { meantElsewhere, otherScript } from '@/lib/concierge/converse-words'
import { CONCIERGE_HIDDEN_SUBCATEGORIES, isConciergeCategory } from '@/lib/concierge/categories'
import { EDITION_BANNED } from '@/lib/concierge/guards'
import type { MascotLine } from '@/lib/concierge/mascot-lines'
import { digits, read, sayNumber, searchWords, SENTENCE_MAX, viewOf, type Reading, type SearchView } from '@/lib/concierge/understand'
import { readExplorerUrl } from '@/lib/explorer-url'
import { countInRange, type PriceHistogram } from '@/lib/price-histogram'
import { RENTAL_PRICE_BANDS } from '@/lib/rental-price-bands'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'
import { CATEGORY_BY_SLUG, LISTING_TYPES, TAXONOMY, facetsFor, subcategoriesFor } from '@/lib/taxonomy'
import { VN_PROVINCES } from '@/lib/vn-areas'

/**
 * THE MASCOT'S SHORT CONVERSATION (owner, 2026-12-31, after trying the search: "it doesn't ask follow up questions"). State in, answer in;
 * next state, results page and the one next question out. Plain rules, no paid AI. Behind POST /api/search/understand, which the website
 * and the phone apps both ask: the rules live here alone.
 *
 * ⛔ NOTHING IS INVENTED: a question is asked only while it still splits the results, and its quick answers are the view's own filters that
 * have results now (`look`, the feed's live counts).
 * ⛔ THE STATE COMES FROM THE CALLER AND IS NOT TRUSTED: `href` is read back into known filters (readingOf) and never opened as given.
 * Pure but for `look`: no database, no clock, no `window`.
 */
export const QUESTIONS = ['what', 'kind', 'area', 'price', 'rooms', 'condition', 'period', 'wider'] as const
export type Question = (typeof QUESTIONS)[number]
export type Talk = { /** The search so far, as its address. */ href?: string; /** Asked already, or not to be asked. */ asked?: Question[]; asking?: Question | null }
/** `pick` comes back as given. `min` / `max`: a price, for languages whose money is written another way. */
export type Option = { pick: string; en: string; vi: string; min?: number; max?: number }
export type Asked = { line: MascotLine; options: Option[] }
export type Answer = { text: string } | { pick: string }

/** What a view holds, as the feed counts it. `facets`: subcategory, category, area, province, condition, and the view's own (attr). */
export type Counts = { facets: Readonly<Record<string, Readonly<Record<string, number>> | undefined>>; attr: Readonly<Record<string, Readonly<Record<string, number>> | undefined>>; prices: PriceHistogram | null }
export type Look = {
  /** The results page's own count, or null: not in time. */
  total: (href: string) => Promise<number | null>
  counts: (href: string, prices: boolean) => Promise<Counts | null>
}
export type Step =
  | { end: true }
  /** Not understood: the question stands. */
  | { href: null; talk: Talk }
  | (SearchView & { total: number | null; talk: Talk; ask: Asked | null })

const MAX_QUESTIONS = 4
/** So few are looked at faster than asked about. */
const FEW = 5
const OPTIONS = 5

/* ─── the state ───────────────────────────────────────────────────────────────────────────────── */

const EMPTY: Reading = { category: '', subcategory: '', filters: {}, words: '' }
/** The longest search a conversation carries: 60 characters of Thai or Korean are 540 in an address, before its filters. The route takes the same. */
export const HREF_MAX = 1_200
/** An address back into the filters it names, each one known; what is not is dropped. */
export function readingOf(href: string | undefined): Reading {
  if (!href || href.length > HREF_MAX || !/^\/(?:vi)?\?/.test(href)) return EMPTY
  const s = readExplorerUrl(href.slice(href.indexOf('?')))
  const category = isConciergeCategory(s.category) ? s.category : ''
  const subcategory = category && !CONCIERGE_HIDDEN_SUBCATEGORIES.has(s.subcategory) && subcategoriesFor(category).some((x) => x.slug === s.subcategory) ? s.subcategory : ''
  const filters: Record<string, string> = {}
  if (LISTING_TYPES.some((t) => t.value === s.listingType)) filters.type = s.listingType
  if (s.district !== 'all' && DISTRICTS.some((d) => d.slug === s.district)) filters.district = s.district
  if (VN_PROVINCES.some((p) => p.code === s.province)) filters.province = s.province
  if (s.condition === 'new' || s.condition === 'used') filters.condition = s.condition
  if (s.sort !== 'newest') filters.sort = s.sort
  const [min, max] = s.priceRange === 'all' ? [] : s.priceRange.split('-')
  if (/^\d{1,12}$/.test(min ?? '')) filters.priceMin = min!
  if (/^\d{1,12}$/.test(max ?? '')) filters.priceMax = max!
  if (category) for (const [k, v] of Object.entries(s.customFilters)) if (facetsFor(category, subcategory || null).some((f) => f.key === k)) filters[k] = v
  return { category, subcategory, filters, words: searchWords(s.query) }
}
const without = (f: Record<string, string>, keys: readonly string[]) => Object.fromEntries(Object.entries(f).filter(([k]) => !keys.includes(k)))
const PLACE = ['district', 'province', 'workIn'], PRICE = ['priceMin', 'priceMax'], DETAIL = ['bedrooms', 'aptType', 'furnishing', 'native', 'ageGroup', 'jobtype', 'condition', 'rentalPeriod']
/** The filters a question fills. */
const FILLS: Readonly<Record<Question, readonly string[]>> = { what: [], kind: [], area: PLACE, price: PRICE, rooms: ['bedrooms', 'aptType'], condition: ['condition'], period: ['rentalPeriod'], wider: [] }

const isHome = (r: Reading) => r.category === 'rentals' && (HOME_RENTAL_SUBCATS as readonly string[]).includes(r.subcategory)
const RIDES = new Set(['motorbike-rental', 'car-rental', 'bicycle-rental', 'ebike-rental'])
/** The questions a view may still be asked, in the owner's order. */
export function questionsFor(r: Reading): Question[] {
  const c = r.category
  const all: Question[] = !c ? (r.words ? ['price', 'condition', 'area'] : ['what'])
    : c === 'rentals' ? (!r.subcategory ? ['kind', 'area'] : isHome(r) ? ['area', 'price', 'rooms'] : RIDES.has(r.subcategory) ? ['area', 'period'] : r.subcategory === 'office-rental' ? ['area', 'price'] : ['area'])
      : c === 'services' || c === 'jobs' || c === 'teachers' ? ['kind', 'area']
        : ['kind', 'price', 'condition', 'area']
  return all.filter((q) => !FILLS[q].some((k) => r.filters[k]) && !(q === 'kind' && (r.subcategory || r.words)))
}
const lineOf = (q: Question, r: Reading): MascotLine => (q === 'kind' && r.category === 'services' ? 'ask-service' : q === 'price' ? (r.category === 'rentals' ? 'ask-month' : 'ask-budget') : `ask-${q}`)

/* ─── the quick answers ───────────────────────────────────────────────────────────────────────── */

type Counted = Option & { count: number }
const most = (o: Counted[]) => o.filter((x) => x.count > 0).sort((a, b) => b.count - a.count).slice(0, OPTIONS)
/** Money as short as a button: 500k, 5M, 1.5B; 500k, 5 tr, 1,5 tỷ. */
const short = (n: number, vi: boolean) => {
  const [v, unit] = n >= 1e9 ? [n / 1e9, vi ? ' tỷ' : 'B'] : n >= 1e6 ? [n / 1e6, vi ? ' tr' : 'M'] : [n / 1e3, 'k']
  const s = String(+v.toFixed(1))
  return `${vi ? s.replace('.', ',') : s}${unit}`
}
function priceOption(min: number | null, max: number | null): Option {
  const say = (vi: boolean) => (min === null ? `${vi ? 'Dưới' : 'Under'} ${short(max!, vi)}` : max === null ? `${vi ? 'Trên' : 'Over'} ${short(min, vi)}` : `${short(min, vi)}–${short(max, vi)}`)
  return { pick: `price=${min ?? ''}-${max ?? ''}`, en: say(false), vi: say(true), ...(min !== null && { min }), ...(max !== null && { max }) }
}
/** A home's price buttons are the site's own; anything else is cut in three where its own prices lie. */
function priceOptions(h: PriceHistogram | null, rent: boolean): Counted[] {
  if (!h || h.total <= 0) return []
  let bands: readonly { min: number | null; max: number | null }[] = RENTAL_PRICE_BANDS
  if (!rent) {
    let sum = 0
    const cuts: number[] = []
    h.counts.forEach((n, i) => {
      sum += n
      if (cuts.length < 2 && sum >= (h.total * (cuts.length + 1)) / 3 && i + 1 < h.edges.length - 1) cuts.push(h.edges[i + 1])
    })
    if (!cuts.length) return []
    bands = [{ min: null, max: cuts[0] }, ...(cuts[1] ? [{ min: cuts[0], max: cuts[1] }] : []), { min: cuts.at(-1)!, max: null }]
  }
  return bands.map((b) => ({ ...priceOption(b.min, b.max), count: Math.round(countInRange(h, b.min, b.max).count) })).filter((o) => o.count > 0)
}
/** "Go Vap District", "Thu Duc City" on a button. */
const noNote = (s: string) => s.replace(/ \(.*\)$| (?:District|City)$/u, '')
function areaOptions(r: Reading, c: Counts): Counted[] {
  if (r.category === 'teachers') return most((facetsFor('teachers', r.subcategory || null).find((f) => f.key === 'workIn')?.options ?? []).map((o) => ({ pick: `workIn=${o.value}`, en: o.label, vi: o.labelVi, count: c.attr.workIn?.[o.value] ?? 0 })))
  // ⚠️ Districts 2 and 9 are part of Thủ Đức and counted with it (listings-explorer.constants.ts).
  const districts = DISTRICTS.filter((d) => !['all', 'd2', 'd9'].includes(d.slug)).map((d) => ({ pick: `district=${d.slug}`, en: noNote(d.nameEn), vi: noNote(d.name), count: c.facets.area?.[d.slug] ?? 0 }))
  const cities = VN_PROVINCES.map((p) => ({ pick: `province=${p.code}`, en: p.nameEn, vi: p.name, count: c.facets.province?.[p.nameEn] ?? 0 }))
  // The city itself only where most of its listings name no district.
  const known = districts.reduce((n, d) => n + d.count, 0)
  return most([...districts, ...cities.filter((x) => x.pick !== 'province=79' || known < x.count / 2)])
}
function optionsFor(q: Question, r: Reading, c: Counts): Counted[] {
  if (q === 'what') return most(TAXONOMY.filter((x) => isConciergeCategory(x.slug)).map((x) => ({ pick: `category=${x.slug}`, en: x.name, vi: x.nameVi, count: c.facets.category?.[x.slug] ?? 0 })))
  if (q === 'kind') return most(subcategoriesFor(r.category).filter((x) => !CONCIERGE_HIDDEN_SUBCATEGORIES.has(x.slug) && !/other$/.test(x.slug)).map((x) => ({ pick: `subcategory=${x.slug}`, en: x.name, vi: x.nameVi, count: c.facets.subcategory?.[x.slug] ?? 0 })))
  if (q === 'area') return areaOptions(r, c)
  if (q === 'price') return priceOptions(c.prices, r.category === 'rentals')
  if (q === 'condition') return most([{ pick: 'condition=used', en: 'Used', vi: 'Đã sử dụng', count: c.facets.condition?.used ?? 0 }, { pick: 'condition=new', en: 'New', vi: 'Mới', count: c.facets.condition?.new ?? 0 }])
  if (q === 'rooms') return most([1, 2, 3, 4, 5, 6].map((n) => ({ pick: `bedrooms=${n}`, en: `${n} ${n === 1 ? 'bedroom' : 'bedrooms'}`, vi: `${n} phòng ngủ`, count: c.attr.bedrooms?.[n] ?? 0 }))).sort((a, b) => a.pick.localeCompare(b.pick))
  if (q === 'period') return most((facetsFor('rentals', r.subcategory).find((f) => f.key === 'rentalPeriod')?.options ?? []).map((o) => ({ pick: `rentalPeriod=${o.value}`, en: o.label, vi: o.labelVi, count: c.attr.rentalPeriod?.[o.value] ?? 0 })))
  return []
}
/** Two answers at least, one of them leaving clearly fewer results. */
const splits = (o: Counted[], total: number) => o.length >= 2 && o.some((x) => x.count <= total * 0.9)
const plain = (o: Counted): Option => ({ pick: o.pick, en: o.en, vi: o.vi, ...(o.min !== undefined && { min: o.min }), ...(o.max !== undefined && { max: o.max }) })

/** What to let go of when nothing is there: what costs the person least first. */
const WIDER: readonly { pick: string; en: string; vi: string; drop: (r: Reading) => Reading }[] = [
  { pick: 'wide=area', en: 'Any area', vi: 'Khu vực nào cũng được', drop: (r) => ({ ...r, filters: without(r.filters, PLACE) }) },
  { pick: 'wide=price', en: 'Any price', vi: 'Giá nào cũng được', drop: (r) => ({ ...r, filters: without(r.filters, PRICE) }) },
  { pick: 'wide=detail', en: 'Fewer details', vi: 'Bớt chi tiết', drop: (r) => ({ ...r, filters: without(r.filters, DETAIL) }) },
  { pick: 'wide=words', en: 'Without the extra words', vi: 'Bỏ bớt từ khóa', drop: (r) => (r.category || Object.keys(r.filters).length ? { ...r, words: '' } : r) },
  { pick: 'wide=all', en: 'Show all of this kind', vi: 'Xem tất cả loại này', drop: (r) => (r.category ? { ...EMPTY, category: r.category, subcategory: r.subcategory } : r) },
]
async function wider(r: Reading, lang: string, look: Look): Promise<Option[]> {
  const here = viewOf(r, lang)?.href
  const seen = new Set([here])
  const tries = WIDER.map((w) => ({ w, href: viewOf(w.drop(r), lang)?.href })).filter((x): x is { w: (typeof WIDER)[number]; href: string } => !!x.href && !seen.has(x.href) && !!seen.add(x.href))
  const found = await Promise.all(tries.map(async ({ w, href }) => ({ w, n: (await look.total(href)) ?? 0 })))
  const some = found.filter((x) => x.n > 0)
  // "Show all" only where no single thing helps.
  return (some.length > 1 ? some.filter((x) => x.w.pick !== 'wide=all') : some).slice(0, 4).map(({ w }) => ({ pick: w.pick, en: w.en, vi: w.vi }))
}

/* ─── an answer, in the context of the question ───────────────────────────────────────────────── */

const FILLER = /^(?:(?:um+|uh+|er+|erm|ok(?:ay)?|well|oh|so|yes|yeah|yep|maybe|probably|(?:i|we) (?:can|could|want to|would|will) (?:pay|spend|afford)|(?:my |our |the )?budget(?: is)?|ngân sách|i think|i guess|about|around|like|just|please|ừm*|à|ờ|dạ|vâng|ừ|chắc|chắc là|có lẽ|tầm|khoảng|cỡ|ở|in|for)[\s,]+)+/iu
const TAIL = /[\s,]+(?:please|thanks|thank you|nhé|nha|ạ|đi|thôi|yet|for now|chưa|is (?:fine|enough)|là đủ|is ok(?:ay)?|would be (?:good|fine|nice)|cũng được)$/iu
const whole = (body: string) => new RegExp(`^(?:${body})$`, 'iu')
const END = whole("(?:no[, ]*)?(?:stop|that'?s (?:all|it|enough|fine|good)(?: for now)?|that is (?:all|it)|enough|done|i'?m (?:done|good|fine)|we'?re done|finished|no more(?: questions)?|no thanks?|no thank you|thanks?(?: you)?(?: very much| so much)?|(?:good)?bye|cancel|quit|nothing(?: else)?|never ?mind|(?:thôi|được rồi|dạ|vâng|ừ|ok)?[, ]*(?:thôi|được rồi thôi|thôi được(?: rồi)?|đủ rồi|vậy là đủ|thế là đủ|vậy thôi|thế thôi|xong|xong rồi|hết rồi|dừng|dừng lại|kết thúc|không cần nữa|không hỏi nữa|cảm ơn|cám ơn|không,? cảm ơn|tạm biệt)(?: (?:nhé|bạn|nha|em|ạ))?)")
const ANY = /^(?:(?:it )?(?:does ?n[o']?t|does not|don'?t|do not) (?:really )?(?:matter|mind|care)|i (?:don'?t|do not) (?:mind|care|know)|any(?:thing|where|one| (?:area|place|district|price|budget|kind|type|one|condition|of them))?(?: is (?:fine|ok(?:ay)?|good))?|no (?:preference|limit|budget|matter)|whatever|whichever|either(?: one)?|both|all(?: of them)?|everything|everywhere|not sure|no idea|skip(?: (?:it|this|that))?|next(?: question)?|(?:sao|gì|đâu|nào|thế nào|loại nào|khu nào|khu vực nào|chỗ nào|quận nào|giá nào|bao nhiêu|cái nào)(?: cũng)?(?: được)?|bất kỳ(?: .{1,12})?|không quan trọng|tùy(?: bạn)?|tuỳ(?: bạn)?|không biết|chưa biết|chưa rõ|cả hai|tất cả|bỏ qua|không giới hạn|thoải mái)$/iu
const YES = whole("yes|yeah|yep|sure|ok(?:ay)?|please(?: do)?|do it|go ahead|yes please|look wider|wider|có|ừ|ừm|vâng|dạ|được|đồng ý|ok nhé|tìm rộng hơn|rộng hơn|được chứ|tìm đi")
const NO = whole('(?:no|not)(?: really)?|nope|nah|không|ko|không cần(?: đâu)?|khỏi')
const CHEAPER = /(?:^|\s)(?:cheaper|less(?: expensive)?|lower(?: price)?|too expensive|too much|rẻ hơn|thấp hơn|ít tiền hơn|mắc quá|đắt quá|cao quá|re hon)(?=\s|$)/iu
/** "less than ten" is a budget, not "cheaper". */
const THAN_A_NUMBER = /(?:^|\s)(?:(?:less|cheaper|lower|more|higher) than|rẻ hơn|thấp hơn|ít hơn|cao hơn|đắt hơn) (?:a hundred|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|một|hai|ba|bốn|năm|sáu|bảy|tám|chín|mười)(?=\s|$)/iu
/** An age is no condition: "toys for a 2 year old". */
const AGE = /(?:^|\s|-)(?:years?|yrs?|months?|weeks?)[\s-]olds?(?=\s|$)/iu
const DEARER = /(?:^|\s)(?:more expensive|pricier|higher(?: price)?|too cheap|đắt hơn|mắc hơn|cao cấp hơn|cao hơn|rẻ quá)(?=\s|$)/iu
const BIGGER = /(?:^|\s)(?:bigger|larger|more (?:space|rooms?|bedrooms?)|too small|rộng hơn|to hơn|lớn hơn|nhỏ quá|chật quá|nhiều phòng hơn)(?=\s|$)/iu
const SMALLER = /(?:^|\s)(?:smaller|fewer (?:rooms?|bedrooms?)|too big|nhỏ hơn|bé hơn|to quá|rộng quá|ít phòng hơn)(?=\s|$)/iu
/** It says itself that it is a new wish. */
const AFRESH = /^(?:(?:no|wait|không|à|à không|khoan)[, ]+)*(?:actually|instead|rather|i(?:'m| am) (?:now )?looking for|i (?:now )?(?:want|need) (?:to (?:find|rent|buy|hire) )?(?:an? |some )|looking for|find me|show me|thật ra|thực ra|thay vào đó|(?:tôi|mình) (?:muốn|cần) (?:tìm|thuê|mua)|đổi sang|chuyển sang|tìm)(?:\b|(?=\s|$))/iu
/** "I want a pool" adds to the search; only a thing with a shelf of its own, or a stronger word ("actually a guitar"), begins another. */
const WANTS = /^(?:(?:no|not|không)[, ]+)*(?:i (?:now )?(?:want|need)|(?:tôi|mình) (?:muốn|cần))/iu
/** A district by its number, whatever was asked. */
const DISTRICT_NO = /^(?:district|quận|quan|q\.?|d)\s?(\d{1,2})$/iu
/** "two or three", "2 hoặc 3": no one filter says it. */
const EITHER = /(?:^|\s)(\S+) (?:or|hoặc|hay) (\S+)/iu
const EITHER_CONDITION = /(?:^|\s)(?:(?:new|mới) (?:or|hoặc|hay) (?:used|old|second[- ]?hand|cũ)|(?:used|old|cũ) (?:or|hoặc|hay) (?:new|mới))(?=\s|$)/iu
const NOT_THIS = /(?:^|\s)(?:not|no|don'?t (?:want|need)|nothing|không(?: cần| phải| muốn| lấy)?|đừng)(?: an?)?(?: brand)?\s+$/iu
/** Their own home is no place on the site. */
const MY_PLACE = /^(?:at |to |near |ở |tại |gần )?(?:my |our )?(?:home|house|place|nhà)(?: (?:tôi|mình|em|của tôi|của mình))?$/iu
const FIRST_NUMBER = /^(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|một|hai|ba|bốn|năm|sáu|bảy|tám|chín|mười|hai mươi|ba mươi)(?= (?:to|đến|tới) )/iu
const ROOMS = /(?:^|\s)([1-6])\s*-?\s*(?:bed ?rooms?|beds?|rooms?|br|bdr|pn|phòng ngủ|phòng)(?=\s|$)/iu
const LONE = /^(?:district |quận |q\.? ?|d|số )?(\d+(?:[.,]\d+)?)(?: (?:million|millions|triệu|tr|m))?$/iu
const NUMBERS = /^(?:from |từ |between )?(\d+(?:[.,]\d+)?)\s*(?:-|–|to|and|đến|tới)\s*(\d+(?:[.,]\d+)?)$/iu
const CONDITION: readonly [RegExp, string][] = [[/(?:^|\s)(?:used|second[- ]?hand|pre-?owned|old|cũ|đã (?:qua )?(?:sử dụng|dùng)|2nd hand|xài rồi)(?=\s|$)(?!\s(?:navy|spice|school)(?:\s|$))/iu, 'used'], [/(?:^|\s)(?:brand[- ]new|new|mới(?: tinh)?|chưa (?:dùng|sử dụng))(?=\s|$)(?!\s(?:balance|era|york|zealand)(?:\s|$))/iu, 'new']]
const PERIOD: readonly [RegExp, string][] = ([['hour|hours|hourly|giờ', 'hourly'], ['day|days|daily|ngày', 'daily'], ['week|weeks|weekly|tuần', 'weekly'], ['month|months|monthly|tháng', 'monthly']] as const)
  .map(([w, to]) => [new RegExp(`(?:^|\\s)(?:(?:by|for|per|less than|about|theo|mỗi|thuê|khoảng) )?(?:(?:the|a|an|one|two|three|four|five|six|seven|ten|một|hai|ba|bốn|năm|sáu|bảy|mười|a few|vài|\\d+) )?(?:${w})(?=\\s|$)`, 'iu'), to])

/** A price nobody would name to the đồng: two figures. */
const round = (n: number) => { const step = 10 ** Math.max(0, Math.floor(Math.log10(n)) - 1); return Math.round(n / step) * step }
/** "2,5" and "2.5" are a half; "50.000" and "1,500,000" have a thousand's mark. */
const figure = (s: string) => Number(/^\d{1,3}(?:[.,]\d{3})+$/.test(s) ? s.replace(/[.,]/g, '') : s.replace(',', '.'))
/** A bare number as a budget: millions of đồng; for things, three figures are thousands ("500" is 500k). Null: no price anyone pays. */
function budget(n: number, r: Reading): number | null {
  if (n >= 10_000) return n
  if (r.category === 'rentals') return n >= 0.5 && n < 500 ? n * 1e6 : null
  // For a car "500" is million, for a phone thousand.
  if (r.category === 'vehicles') return n > 0 && n < 5_000 ? n * 1e6 : null
  return n >= 100 && n < 1_000 ? n * 1e3 : n > 0 && n < 100 ? n * 1e6 : null
}
type Heard = { as: 'end' | 'unclear' | 'yes' } | { as: 'any'; q: Question } | { as: 'ask'; q: Question } | { as: 'more'; r: Reading } | { as: 'new'; r: Reading }

const put = (r: Reading, q: Question, set: Record<string, string>): Reading => ({ ...r, filters: { ...without(r.filters, FILLS[q]), ...set } })
/** Another shelf under the search so far; what the new one does not take is dropped by viewOf. */
function shelf(r: Reading, category: string, subcategory: string): Reading {
  const { type: _type, ...filters } = r.filters
  return { category, subcategory, filters, words: '' }
}
const folded = (s: string) => s.toLowerCase().normalize('NFC').replace(/[^\p{L}\p{M}\p{N}]+/gu, ' ').trim()
/** The answer names one of the shelves the question offers, in its own words ("Repair", "Việc làm bán hàng"). */
function namedShelf(t: string, asking: Question | null | undefined, r: Reading): Reading | null {
  const said = folded(t).replace(/^đồ (?=.{4})/u, '')
  if (said.length < 3) return null
  const has = (names: string[]) => names.some((n) => { const f = folded(n); return f === said || (said.length > 3 && f.split(' ').length > 1 && f.includes(said)) })
  if (asking === 'kind') { const s = subcategoriesFor(r.category).find((x) => !CONCIERGE_HIDDEN_SUBCATEGORIES.has(x.slug) && has([x.name, x.nameVi])); return s ? shelf(r, r.category, s.slug) : null }
  if (asking === 'what') { const c = TAXONOMY.find((x) => isConciergeCategory(x.slug) && has([x.name, x.nameVi])); return c ? shelf(r, c.slug, '') : null }
  return null
}

function hear(talk: Talk, r: Reading, sentence: string, names: Readonly<Record<string, string>>): Heard {
  const asking = talk.asking
  const raw = sentence.normalize('NFC').replace(/[?!…。.]+(?=\s|$)/g, ' ').replace(/\s+/g, ' ').trim()
  const number = (w: string) => /^\d+$/.test(w) || !!sayNumber(w)
  const either = EITHER.exec(raw)
  if (either && number(either[1]) && number(either[2])) return { as: 'unclear' }
  let t = digits(raw.replace(FIRST_NUMBER, (w) => String(sayNumber(w))).normalize('NFC').replace(/[’]/g, "'").replace(/[?!…。？！"“”.]+(?=\s|$)/g, ' ').replace(/\s+/g, ' ').trim()).replace(/[\s,]+$/, '')
  if (END.test(t)) return { as: 'end' }
  const meant = meantElsewhere(raw)
  if (meant === 'end') return { as: 'end' }
  if (meant && asking === 'wider') return { as: meant === 'no' ? 'end' : 'yes' }
  if (meant && meant !== 'yes') return asking ? { as: 'any', q: asking } : { as: 'unclear' }
  if (meant) return { as: 'unclear' }
  // "yes, please", "dạ không ạ", "ok sure": the politeness around it says nothing.
  const short = t.replace(/,/g, ' ').replace(/\s+/g, ' ').replace(TAIL, '').trim(), bare = short.replace(/^(?:dạ|ok(?:ay)?|oh|well|um+|uh+|yes|yeah|vâng) (?=\S)/iu, '')
  const is = (re: RegExp) => re.test(t) || re.test(short) || re.test(bare)
  if (asking === 'wider') { if (is(NO)) return { as: 'end' }; if (is(YES)) return { as: 'yes' } }
  if (is(NO) && asking) return { as: 'any', q: asking }
  if (EITHER_CONDITION.test(t)) return { as: 'any', q: 'condition' }
  if (ANY.test(t)) {
    const about: Question | null = /area|place|district|where|khu|quận|đâu|chỗ/iu.test(t) ? 'area' : /price|budget|giá|bao nhiêu/iu.test(t) ? 'price' : null
    // "Shall I look wider?" "Doesn't matter." is a yes.
    if (asking === 'wider' && !about) return { as: 'yes' }
    const q = about ?? asking
    return q ? { as: 'any', q } : { as: 'unclear' }
  }
  for (let was = ''; was !== t;) { was = t; t = t.replace(FILLER, '').replace(TAIL, '').trim() }
  if (END.test(t)) return { as: 'end' }
  if (ANY.test(t) && asking) return { as: 'any', q: asking }
  if (!t) return { as: 'unclear' }

  let fresh = AFRESH.test(t), adds = false
  if (fresh) {
    const rest = t.replace(AFRESH, ' ').trim(), wish = read(rest, names)
    const answers = !wish.words || LONE.test(rest) || !!sayNumber(rest) || ROOMS.test(rest) || CONDITION.some(([w]) => w.test(rest))
    // Said about the home, the ride or the service on screen; among things for sale, any name is another thing.
    if (rest && !wish.category && (answers || (WANTS.test(t) && ['rentals', 'services', 'jobs', 'teachers'].includes(r.category)))) { t = rest; fresh = false; adds = true }
  }
  if (asking === 'area' && MY_PLACE.test(t)) return { as: 'unclear' }
  const max = Number(r.filters.priceMax), min = Number(r.filters.priceMin), beds = Number(r.filters.bedrooms)
  // Relative to what is on screen, when nothing else is named.
  if (t.split(' ').length <= 6 && !/\d/.test(t) && !THAN_A_NUMBER.test(t) && !(asking === 'period' && PERIOD.some(([w]) => w.test(t)))) {
    // "something cheaper in Binh Thanh": the place too.
    const there = (re: RegExp, to: Reading) => merge(to, Object.fromEntries(Object.entries(read(t.replace(re, ' ').trim(), names).filters).filter(([k]) => PLACE.includes(k))), '')
    // ⛔ "a higher floor", "less noisy": a word that is left says it is not about the price.
    const price = (re: RegExp) => re.test(t) && !read(t.replace(re, ' ').replace(/(?:^|\s)(?:an?|the|ones?|something|somewhere|anything|it|that|cái|chỗ|nào|gì)(?=\s|$)/giu, ' ').trim(), names).words
    if (price(CHEAPER)) return { as: 'more', r: there(CHEAPER, !max && min ? put(r, 'price', { priceMax: String(min) }) : max ? put(r, 'price', { priceMax: String(round(max * 0.75)), ...(min && min < max * 0.75 && { priceMin: String(min) }) }) : { ...r, filters: { ...r.filters, sort: 'price-low' } }) }
    if (price(DEARER)) return { as: 'more', r: there(DEARER, max ? put(r, 'price', { priceMin: String(max) }) : { ...r, filters: { ...r.filters, sort: 'price-high' } }) }
    if (isHome(r) && (BIGGER.test(t) || SMALLER.test(t))) {
      const to = beds + (BIGGER.test(t) ? 1 : -1)
      return !beds ? { as: 'ask', q: 'rooms' } : to < 1 || to > 6 ? { as: 'unclear' } : { as: 'more', r: put(r, 'rooms', { bedrooms: String(to) }) }
    }
  }
  if (!fresh) {
    const d = DISTRICT_NO.exec(t)?.[1]
    if (d) return DISTRICTS.some((x) => x.slug === `d${d}`) ? { as: 'more', r: put(r, 'area', r.category === 'teachers' ? { workIn: `d${d}` } : { district: `d${d}` }) } : { as: 'unclear' }
    if (asking === 'period') { const p = PERIOD.find(([w]) => w.test(t)); if (p && !t.replace(p[0], '').trim()) return { as: 'more', r: put(r, 'period', { rentalPeriod: p[1] }) } }
    const n = LONE.exec(t) ?? (sayNumber(t) && /^[\p{L}\s-]+$/u.test(t) && /^(?:one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|một|hai|ba|bốn|năm|sáu|bảy|tám|chín|mười)(?=\s|$)/iu.test(t) && t.split(' ').length <= 3 && !/room|phòng/iu.test(t) ? [t, String(sayNumber(t))] : null)
    const v = n && figure(n[1]), money = n && /million|triệu|tr$|m$/iu.test(t)
    if (v && !money) {
      if (asking === 'area') return Number.isInteger(v) && DISTRICTS.some((d) => d.slug === `d${v}`) ? { as: 'more', r: put(r, 'area', { district: `d${v}` }) } : { as: 'unclear' }
      if (asking === 'rooms') return Number.isInteger(v) && v >= 1 && v <= 6 ? { as: 'more', r: put(r, 'rooms', { bedrooms: String(v) }) } : { as: 'unclear' }
    }
    if (v && (asking === 'price' || money)) { const b = money ? v * 1e6 : budget(v, r); return b ? { as: 'more', r: put(r, 'price', { priceMax: String(b) }) } : { as: 'unclear' } }
    if (v && !/^(?:district|quận)/iu.test(t)) return { as: 'unclear' }
    const two = asking === 'price' ? NUMBERS.exec(t) : null
    if (two) { const a = budget(figure(two[1]), r), b = budget(figure(two[2]), r); if (a && b && a < b) return { as: 'more', r: put(r, 'price', { priceMin: String(a), priceMax: String(b) }) } }
    // "under 10" with no unit, asked for a budget.
    const bound = asking === 'price' ? /^(under|below|less than|cheaper than|lower than|up to|max(?:imum)?|dưới|rẻ hơn|thấp hơn|ít hơn|tối đa|không quá|over|above|more than|from|trên|từ) (\d+(?:[.,]\d+)?|[\p{L} ]{2,12})$/iu.exec(t) : null
    if (bound) { const b = budget(figure(bound[2]) || sayNumber(bound[2]) || 0, r); if (b) return { as: 'more', r: put(r, 'price', /over|above|more|from|trên|từ/iu.test(bound[1]) ? { priceMin: String(b) } : { priceMax: String(b) }) } }
    const named = namedShelf(t, asking, r)
    if (named) return { as: 'more', r: named }
  }

  // Rooms and condition are read here: alone, they mean a home and a thing to understand.ts.
  let rooms: string | undefined, condition: string | undefined, period: string | undefined
  // "monthly in district 7 under 2 million": the rest is read as well.
  if (asking === 'period' && !fresh) { const p = PERIOD.find(([w]) => w.test(t)); if (p) { period = p[1]; t = t.replace(p[0], ' ').replace(/\s+/g, ' ').trim() } }
  if (r.category === 'rentals') { t = t.replace(/^(một|hai|ba|bốn|năm|sáu|one|two|three|four|five|six)(?=\s(?:phòng|rooms?)(?:\s|$))/iu, (w) => String(sayNumber(w))); const b = ROOMS.exec(t); if (b && (isHome(r) || !r.subcategory)) { rooms = b[1]; t = `${t.slice(0, b.index)} ${t.slice(b.index + b[0].length)}`.trim() } }
  const things = !['rentals', 'services', 'jobs', 'teachers'].includes(r.category)
  if (things && !fresh && !AGE.test(t)) { const c = CONDITION.find(([w]) => w.test(t)); if (c && t.split(' ').length <= 5) {
    const spot = c[0].exec(t)!, before = t.slice(0, spot.index + (/^\s/.test(spot[0]) ? 1 : 0)), no = NOT_THIS.exec(before)
    condition = no ? (c[1] === 'new' ? 'used' : 'new') : c[1]
    // "a new bed" is no home with one bedroom: the article goes with the word.
    t = `${(no ? before.slice(0, no.index) : before).replace(/(?:^|\s)(?:an?|some)\s*$/iu, ' ')} ${t.slice(spot.index + spot[0].length)}`.replace(/\s+/g, ' ').trim()
  } }
  // A renter who names a motorbike wants to rent it.
  const buys = /(?:^|\s)(?:buy|buying|for sale|mua|bán)(?=\s|$)/iu.test(t)
  const n = t ? read(r.category === 'rentals' && !buys ? `${t.replace(/(?:^|\s)(?:instead|actually|thay vào đó|thật ra|thực ra)(?=\s|$)/giu, ' ')} for rent` : t.replace(/(?:^|\s)(?:instead|actually|thay vào đó|thật ra|thực ra)(?=\s|$)/giu, ' '), names) : EMPTY
  if (r.category === 'rentals' && !buys && n.filters.type === 'rent') delete n.filters.type
  const extra: Record<string, string> = { ...(rooms && { bedrooms: rooms }), ...(condition && { condition }), ...(period && { rentalPeriod: period }) }
  const words = n.words.split(' ').filter((w) => w && !/^(?:instead|actually|rather|thật|ra|sang|đổi|chuyển|tìm|one|ones|rent|for|cái|đó|đi|yes|có|vâng|dạ|là|not|no|không)$/iu.test(w)).join(' ')
  const facts = { ...n.filters, ...extra }

  if (n.category && !(n.category === 'rentals' && !n.subcategory && r.category === 'rentals')) {
    const same = n.category === r.category
    const next: Reading = { category: n.category, subcategory: n.subcategory, filters: facts, words }
    if (same && (n.subcategory === r.subcategory || !n.subcategory) && !(fresh && words)) return { as: 'more', r: merge({ ...r }, facts, words) }
    // The answer to "which kind?", or one home for another: what was said before stays.
    const answers = (!r.category || (same && !r.subcategory)) && (asking === 'kind' || asking === 'what' || !r.category || same)
    if ((answers && !(r.category === '' && r.words)) || (isHome(r) && isHome(next))) return { as: 'more', r: merge({ ...shelf(r, next.category, next.subcategory) }, facts, words) }
    return { as: 'new', r: next }
  }
  if (fresh && words) return { as: 'new', r: { category: n.category, subcategory: n.subcategory, filters: facts, words } }
  const count = words ? words.split(' ').length : 0
  if (Object.keys(facts).length) {
    // "type" alone ("for rent") says nothing new here.
    if (Object.keys(facts).some((k) => k !== 'type')) return { as: 'more', r: merge(r, facts, count <= 3 ? words : '') }
  }
  // Only words: the name of a thing or a place; to a question with closed answers, only what "with …" adds.
  const open = asking === 'what' || asking === 'kind' || asking === 'area' || !asking || asking === 'wider'
  // Nothing asked any more ("Tell me if you want something else"): a name is that something else.
  if (count && !asking && !adds && !/^(?:with|near|has|have|có|gần|kèm)\s/iu.test(t)) return { as: 'new', r: { ...EMPTY, filters: {}, words } }
  // Letters no place and no shelf here is written in: what it says to a question is not known, and it is no search word.
  if (count && asking && asking !== 'what' && asking !== 'kind' && otherScript(words)) return { as: 'unclear' }
  if (count && count <= 4 && (open || adds || /^(?:with|near|has|have|có|gần|kèm)\s/iu.test(t))) return { as: 'more', r: merge(r, {}, words) }
  return { as: 'unclear' }
}
/** What was said now over what was said before: a place replaces a place, a price a price. */
function merge(r: Reading, facts: Record<string, string>, words: string): Reading {
  let filters = { ...r.filters }
  for (const group of [PLACE, PRICE]) if (group.some((k) => facts[k])) filters = without(filters, group)
  filters = { ...filters, ...facts }
  // Teachers say where they can teach (understand.ts read, actions.ts WORK_IN).
  if (r.category === 'teachers' && filters.province) { filters.workIn = VN_PROVINCES.find((p) => p.code === filters.province)?.nameEn ?? ''; delete filters.province }
  if (r.category) delete filters.type
  const all = words && !r.words.toLowerCase().includes(words.toLowerCase()) ? `${r.words} ${words}`.trim() : r.words
  return { ...r, filters, words: all.length > 60 ? r.words : all }
}

/** A quick answer, checked against what this view knows. Null: none of ours. */
function picked(r: Reading, pick: string): { r: Reading; q: Question } | null {
  const [key, value = ''] = pick.split('=')
  const facet = (k: string) => !!r.category && !!facetsFor(r.category, r.subcategory || null).find((f) => f.key === k)?.options.some((o) => o.value === value)
  if (key === 'type' && value === 'sell') return { r: { ...EMPTY, filters: { type: 'sell' } }, q: 'wider' }
  if (key === 'category' && isConciergeCategory(value) && Object.hasOwn(CATEGORY_BY_SLUG, value)) return { r: shelf(r, value, ''), q: 'what' }
  if (key === 'subcategory' && !CONCIERGE_HIDDEN_SUBCATEGORIES.has(value) && subcategoriesFor(r.category).some((s) => s.slug === value)) return { r: { ...shelf(r, r.category, value), words: r.words }, q: 'kind' }
  if (key === 'district' && DISTRICTS.some((d) => d.slug === value && value !== 'all')) return { r: put(r, 'area', { district: value }), q: 'area' }
  if (key === 'province' && VN_PROVINCES.some((p) => p.code === value)) return { r: put(r, 'area', { province: value }), q: 'area' }
  if (key === 'workIn' && facet('workIn')) return { r: put(r, 'area', { workIn: value }), q: 'area' }
  if (key === 'bedrooms' && facet('bedrooms')) return { r: put(r, 'rooms', { bedrooms: value }), q: 'rooms' }
  if (key === 'rentalPeriod' && facet('rentalPeriod')) return { r: put(r, 'period', { rentalPeriod: value }), q: 'period' }
  if (key === 'condition' && (value === 'new' || value === 'used')) return { r: put(r, 'condition', { condition: value }), q: 'condition' }
  const price = key === 'price' ? /^(\d{0,12})-(\d{0,12})$/.exec(value) : null
  if (price && (price[1] || price[2])) return { r: put(r, 'price', { ...(price[1] && { priceMin: price[1] }), ...(price[2] && { priceMax: price[2] }) }), q: 'price' }
  const w = key === 'wide' && WIDER.find((x) => x.pick === pick)
  if (w) return { r: w.drop(r), q: value === 'area' ? 'area' : value === 'price' ? 'price' : 'wider' }
  return null
}

/* ─── one step ────────────────────────────────────────────────────────────────────────────────── */

const NO_NAMES: Readonly<Record<string, string>> = {}

const QUESTION_MS = 2_000
/** A second count is a help, never a wait: without it the first one stands. */
const soon = (n: Promise<number | null>): Promise<number | null> => {
  let t: ReturnType<typeof setTimeout> | undefined
  return Promise.race([n.catch(() => null), new Promise<null>((done) => { t = setTimeout(() => done(null), 800) })]).finally(() => clearTimeout(t))
}
// ⛔ Not "it" (IT jobs) nor "kia" (the car).
const NO_NAME = /^(?:a|an|the|as|in|on|of|so|and|or|but|if|is|its|it's|i|im|i'm|you|your|youre|you're|we|were|we're|he|she|they|there|here|this|that|these|those|what|when|where|are|am|was|does|can|could|would|will|just|like|please|inside|within|around|anywhere|somewhere|area|um+|uh+|ah|oh|hmm+|yeah|yes|well|là|thì|mà|ạ|nhé|nha|ừ|à|đó|này|bạn|tôi|mình|đi)$/iu
const TO_RENT: Readonly<Record<string, string>> = { motorbike: 'motorbike-rental', car: 'car-rental' }
const BUY_OR_RENT = /(?:^|[^\p{L}\p{M}])(?:buy|buying|bought|purchase|sale|sell|selling|used|second[- ]?hand|(?:pre[- ]?)?owned|new|under|below|mua|bán|ban|cũ|cu|mới|dưới|rent|rental|rentals|renting|hire|thuê|thue|(?:по)?куп\p{L}*|прод\p{L}*|аренд\p{L}*)(?![\p{L}\p{M}])/iu
export async function converse(talk: Talk, answer: Answer, { lang, names = NO_NAMES, look }: { lang: string; names?: Readonly<Record<string, string>>; look: Look }): Promise<Step> {
  const before = readingOf(talk.href)
  let asked = new Set(talk.asked ?? [])
  let r = before
  /** What this answer is added to: nothing, for a new wish. */
  let base = before
  let force: Question | null = null
  const lost: Step = { href: null, talk }

  if ('pick' in answer) {
    if (answer.pick === 'end') return { end: true }
    if (answer.pick === 'any') { if (!talk.asking) return lost; asked.add(talk.asking) } else {
      const p = picked(before, answer.pick)
      if (!p) return lost
      r = p.r
      if (p.q !== 'wider') asked.add(p.q)
      if (!talk.asking && p.q === 'what') asked = new Set()
    }
  } else {
    const said = answer.text.normalize('NFC').replace(/[\p{Cc}\p{Cf}]+/gu, ' ').replace(/\s+/g, ' ').trim().slice(0, SENTENCE_MAX)
    if (!said) return lost
    // ⛔ What eno.vn does not offer: the person's own words in the plain search (understand.ts).
    const h: Heard = EDITION_BANNED.test(said) ? { as: 'new', r: { ...EMPTY, filters: {}, words: searchWords(said) } }
      : talk.href ? hear(talk, before, said, names) : END.test(said.replace(/[.!?]+$/, '')) || meantElsewhere(said) === 'end' ? { as: 'end' } : { as: 'new', r: read(said, names) }
    if (h.as === 'end') return { end: true }
    if (h.as === 'unclear') return lost
    if (h.as === 'any') { asked.add(h.q); r = { ...before, filters: without(before.filters, FILLS[h.q]) } }
    if (h.as === 'ask') { force = h.q; asked.delete(h.q) }
    if (h.as === 'yes') {
      const first = (await wider(before, lang, look))[0]
      const p = first && picked(before, first.pick)
      if (!p) return lost
      r = p.r
      if (p.q !== 'wider') asked.add(p.q)
    }
    if (h.as === 'more') { r = h.r; if (talk.asking && talk.asking !== 'wider' && (FILLS[talk.asking].some((k) => r.filters[k] !== before.filters[k]) || (talk.asking === 'area' && r.words !== before.words) || (!FILLS[talk.asking].length && (r.category !== before.category || r.subcategory !== before.subcategory)))) asked.add(talk.asking) }
    if (h.as === 'new') { r = h.r; base = EMPTY; asked = new Set() }
  }

  // A place, and beside it only words that name nothing ("As youre inside Hochimin City", misheard): they are no search. ⛔ Any word that
  // could be a wish stays ("swimming pool"), and then nothing found is said.
  if ('text' in answer && r.words !== base.words && !EDITION_BANNED.test(answer.text) && PLACE.some((k) => read(answer.text, names).filters[k])) {
    const own = base.words && r.words.startsWith(base.words) ? r.words.slice(base.words.length) : r.words
    if (own.trim() && own.trim().split(/\s+/).every((w) => NO_NAME.test(w))) r = { ...r, words: base.words }
  }
  let view = viewOf(r, lang)
  // Everything let go of again ("anywhere" after a district alone): the shelf of everything.
  if (!view) return lost
  // What the view really holds: a filter this shelf has not is gone from it.
  r = readingOf(view.href)
  let total = await look.total(view.href)
  const banned = EDITION_BANNED.test(r.words)
  // "Motorbikes in Ho Chi Minh City", neither to buy nor to rent: the shelf that has them (81 to rent and a handful for sale, 2026-12-31).
  if (total !== null && total <= FEW && !banned && 'text' in answer && !base.category && before.category !== 'vehicles' && r.category === 'vehicles' && TO_RENT[r.subcategory] && !r.words && Object.keys(r.filters).every((k) => PLACE.includes(k)) && !BUY_OR_RENT.test(answer.text.normalize('NFC'))) {
    const rent = viewOf({ ...r, category: 'rentals', subcategory: TO_RENT[r.subcategory] }, lang)
    const some = rent && (await soon(look.total(rent.href)))
    if (rent && some && some > total * 3) { view = rent; total = some; r = readingOf(rent.href) }
  }
  const found = view
  const step = (asking: Question | null, ask: Asked | null): Step => ({ ...found, total, talk: { href: found.href, asked: [...asked], asking }, ask })
  // ⛔ Nothing is asked on about what eno.vn does not offer.
  if (total === null || banned) return step(null, null)
  if (total === 0) {
    const options = await wider(r, lang, look)
    return options.length ? step('wider', { line: 'ask-wider', options }) : step(null, null)
  }
  const due = force ? [force] : total <= FEW || asked.size >= MAX_QUESTIONS ? [] : questionsFor(r).filter((q) => !asked.has(q))
  if (!due.length) return step(null, null)
  // ⛔ What was found never waits long for the next question: past this it is shown without one (the browser gives up at 5 s).
  let late: ReturnType<typeof setTimeout> | undefined
  const next = async (): Promise<Step> => {
    const counts = await look.counts(found.href, due.includes('price'))
    if (!counts) return step(null, null)
    let counted = 0
    for (const q of due) {
      let options = optionsFor(q, r, counts)
      // ⚠️ The feed's facet counts leave the search words out (facet-counts.ts); the prices do not. With words each answer is counted itself.
      if (r.words && q !== 'price' && splits(options, Infinity)) {
        if (++counted > 2) break // each answer is a count of its own: two questions' worth at most
        options = (await Promise.all(options.map(async (o) => {
          const p = picked(r, o.pick)
          const v = p && viewOf(p.r, lang)
          return { ...o, count: v ? (await look.total(v.href)) ?? 0 : 0 }
        }))).filter((o) => o.count > 0)
      }
      if (!splits(options, total) && q !== force) continue
      if (!options.length) continue
      return step(q, { line: lineOf(q, r), options: options.map(plain) })
    }
    return step(null, null)
  }
  try {
    return await Promise.race([next(), new Promise<Step>((done) => { late = setTimeout(() => done(step(null, null)), QUESTION_MS) })])
  } finally {
    clearTimeout(late)
  }
}
