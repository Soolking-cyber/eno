import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { readPrice } from '@/lib/agent-search-intent'
import { resolveAction } from '@/lib/concierge/actions'
import { isConciergeCategory } from '@/lib/concierge/categories'
import { EDITION_BANNED } from '@/lib/concierge/guards'
import { inferDistrictFromQuery } from '@/lib/district-query'
import { readExplorerUrl, type ExplorerUrlState } from '@/lib/explorer-url'
import { LANGS, type Language } from '@/lib/i18n/langs'
import { localizedHref } from '@/lib/lang-pinned'
import { variantOfLanguage } from '@/lib/lang-variant'
import { parseQuery } from '@/lib/query-parse'
import { SYNONYM_GROUPS, splitIntentWords } from '@/lib/search-synonyms'
import { CATEGORY_BY_SLUG, LISTING_TYPES, facetsFor, subcategoriesFor } from '@/lib/taxonomy'
import searchSynonyms from '@/data/search-synonyms.json'
import { VN_PROVINCES } from '@/lib/vn-areas'
import { formatMoneyFull } from '@/lib/vnd'

/**
 * ONE SENTENCE → THE VIEW IT ASKS FOR (owner, 2026-12-31: the mascot asks what a signed-out visitor is looking for and "make it
 * perform search on behalf of user"). Plain rules, no AI and no cost: English and Vietnamese by hand (CLUES), Russian by the
 * search's own synonyms, every other language by the category names the site already has in it (`names`). Read by
 * POST /api/search/understand, which the website and the phone apps both ask; the rules live here alone.
 *
 * ⛔ NOTHING IS INVENTED (query-parse.ts's own rule: a false reading is worse than none). A word no rule knows stays a search word;
 * a filter the view does not take is dropped by the guide's own validator (actions.ts), and `said` is read back from the address
 * that came out, so the mascot names only what was searched. Pure: no database, no clock, no `window`.
 */

/** A piece of what was searched, for tr(en, vi) on the reader's side. */
export type Said = { en: string; vi: string }
export type SearchView = { href: string; said: Said[] }

/** What the rules read, before it is an address. */
export type Reading = {
  category: string
  subcategory: string
  /** Catalog keys and values (types.ts ConciergeAction.filters). */
  filters: Record<string, string>
  words: string
}

/* ─── words ───────────────────────────────────────────────────────────────────────────────────── */

const EDGE = '[^\\p{L}\\p{M}\\p{N}]'
/** Scripts written without spaces: a name is found anywhere in them. */
const UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\p{Script=Thai}\p{Script=Khmer}\p{Script=Lao}\p{Script=Myanmar}]/u
const plain = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D')
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

const patterns = new Map<string, RegExp>()
/** `phrase` as whole words; an English one takes its plural too. Group 1 is the edge before it (no lookbehind: older Safari). */
function pattern(phrase: string): RegExp {
  let p = patterns.get(phrase)
  if (!p) {
    const body = escape(phrase).replace(/ /g, '\\s+')
    const plural = /[a-z]{3}$/.test(phrase) ? '(?:e?s)?' : ''
    p = UNSPACED.test(phrase) ? new RegExp(`()${body}`, 'iu') : new RegExp(`(^|${EDGE})${body}${plural}(?![\\p{L}\\p{M}])`, 'iu')
    if (patterns.size > 5_000) patterns.clear()
    patterns.set(phrase, p)
  }
  return p
}
type Span = { from: number; to: number }
/**
 * Where `text` says `phrase`. A Vietnamese phrase of two words or more is also found without its marks, in a text that has none
 * ("thue xe may"); a single word never ("nha" is Nha Trang as often as nhà).
 */
function find(text: string, phrase: string): Span | null {
  let m = pattern(phrase).exec(text)
  if (!m && phrase.includes(' ') && plain(phrase) !== phrase && plain(text) === text) m = pattern(plain(phrase)).exec(text)
  return m ? { from: m.index + m[1].length, to: m.index + m[0].length } : null
}
const without = (text: string, { from, to }: Span, instead = '') => `${text.slice(0, from)} ${instead} ${text.slice(to)}`.replace(/\s+/g, ' ').trim()

/* ─── numbers said aloud ──────────────────────────────────────────────────────────────────────── */

export const EN_NUMBER: Record<string, number> = {
  a: 1, one: 1, two: 2, three: 3, four: 4, five: 5, six: 6, seven: 7, eight: 8, nine: 9, ten: 10, eleven: 11, twelve: 12, thirteen: 13, fourteen: 14, fifteen: 15,
  sixteen: 16, seventeen: 17, eighteen: 18, nineteen: 19, twenty: 20, thirty: 30, forty: 40, fifty: 50, sixty: 60, seventy: 70, eighty: 80, ninety: 90,
}
export const VI_NUMBER: Record<string, number> = { một: 1, mốt: 1, hai: 2, ba: 3, bốn: 4, tư: 4, năm: 5, lăm: 5, sáu: 6, bảy: 7, bẩy: 7, tám: 8, chín: 9 }
export function sayNumber(words: string): number | null {
  let total = 0
  const said = words.toLowerCase().normalize('NFC').split(/[\s-]+/).filter(Boolean)
  for (const w of said) {
    if (w === 'and' || (w === 'a' && said.length > 1)) continue
    if (w === 'hundred' || w === 'trăm') total = (total || 1) * 100
    else if (w === 'mười' || (w === 'chục' && !(total % 10))) total += 10
    else if (w === 'mươi' || w === 'chục') total = total - (total % 10) + (total % 10) * 10
    else total += EN_NUMBER[w] ?? VI_NUMBER[w] ?? 0
  }
  return total || null
}
const EN_RUN = `(?:${Object.keys(EN_NUMBER).join('|')}|hundred)`
const VI_RUN = `(?:${Object.keys(VI_NUMBER).join('|')}|mười|mươi|chục|trăm)`
const SPOKEN_AMOUNT = new RegExp(`(^|${EDGE})(${EN_RUN}(?:(?:\\s+and)?[\\s-]+${EN_RUN})*|${VI_RUN}(?:\\s+${VI_RUN})*)(?=\\s+(?:million|billion|thousand|bed|triệu|tỷ|tỉ|nghìn|ngàn|chục|dollars?|usd|đô|phòng ngủ))`, 'giu')
const SPOKEN_DISTRICT = new RegExp(`(^|${EDGE})(quận|district)\\s+(mười một|mười hai|mười|nhất|${Object.keys(VI_NUMBER).join('|')}|${Object.keys(EN_NUMBER).slice(1, 13).join('|')})(?![\\p{L}\\p{M}])`, 'giu')
const HALF = new RegExp(`(^|${EDGE})(?:(?:(\\d+|${EN_RUN}) and )?(?:a )?half (?:a )?)(million|billion)`, 'giu')
const TENTHS = new RegExp(`(?<![\\d.,])(\\d+)\\s*(triệu|trieu|tr|tỷ|tỉ|ty)(?:(\\d{1,3})(?![\\p{L}\\p{N}])|\\s+(\\d{1,3}|${Object.keys(VI_NUMBER).join('|')})(?=\\s*(?:$|[,;/]|(?:một |mỗi |1 )?tháng|trở|đổ|quận|ở |tại )))`, 'giu')
/** "mười lăm triệu" → "15 triệu", "two bedrooms" → "2 bedrooms", "quận bảy" → "quận 7": ears write numbers either way. */
export const digits = (s: string) => s
  .replace(HALF, (all, edge: string, n: string | undefined, unit: string) => { const v = n ? Number(n) || sayNumber(n) : 0; return v === null ? all : `${edge}${v + 0.5} ${unit}` })
  .replace(SPOKEN_DISTRICT, (all, edge: string, word: string, n: string) => { const v = /^nhất$/iu.test(n) ? 1 : sayNumber(n); return v ? `${edge}${word} ${v}` : all })
  .replace(SPOKEN_AMOUNT, (all, edge: string, n: string) => { const v = sayNumber(n); return v ? `${edge}${v}` : all })
  .replace(/(\d+)\s*chục/giu, '$10')
  .replace(/(\d+)\s+(triệu|tỷ|tỉ)\s+rưỡi/giu, '$1.5 $2')
  // "2 million 500 thousand", "2 triệu 500 nghìn".
  .replace(/(\d+)\s*(millions?|triệu|trieu|tr)\s+(?:and\s+)?(\d{1,3})\s*(?:thousand|nghìn|nghin|ngàn|ngan|k)(?![\p{L}\p{M}\p{N}])/giu, (_, n: string, unit: string, k: string) => `${+(Number(n) + Number(k) / 1000).toFixed(3)} ${unit}`)
  // "5tr5", "3 triệu 5", "2 tỷ 500": what follows the unit is its tenths. Apart from it only at an end: "5 triệu 2 phòng ngủ" is two things.
  .replace(TENTHS, (_, n: string, unit: string, glued: string | undefined, apart: string | undefined) => { const f = glued ?? apart!; return `${n}.${VI_NUMBER[f.toLowerCase()] ?? f} ${/^t[ỷỉy]$/iu.test(unit) ? 'tỷ' : 'triệu'}` })

/* ─── price ───────────────────────────────────────────────────────────────────────────────────── */

const UNIT = '(?:triệu|trieu|tr|millions?|mil|tỷ|tỉ|ty|billions?|nghìn|nghin|ngàn|ngan|thousand|k)'
const NUM = '\\d+(?:[.,]\\d+)*'
const AMOUNT = `${NUM}\\s*${UNIT}(?![\\p{L}\\p{M}\\p{N}])`
const at = (body: string) => new RegExp(`(^|${EDGE})(?:${body})`, 'giu')
/** Bounds said in ways agent-search-intent.ts leaves alone, in the words it reads. Each needs an amount with its unit right after. */
const BOUNDS: [RegExp, string][] = [
  [at(`(?:nothing|no|not|never) (?:over|above|more than)|không (?:trên|hơn|vượt(?: quá)?)|khong (?:tren|hon)|less than|cheaper than|up to|at most|maximum(?: of)?|within|(?:my |the )?budget(?: is| of)?(?: about| around)?|tối đa|toi da|không quá|khong qua|rẻ hơn|re hon|thấp hơn|ngân sách|(?:giá )?dưới`) , '$1under '],
  [at('more than|at least|minimum(?: of)?|starting (?:at|from)|tối thiểu|toi thieu|ít nhất|it nhat|cao hơn|(?:giá )?trên'), '$1over '],
]
const AFTER_IT = new RegExp(`(${AMOUNT})\\s+(or less|or under|or below|max|maximum|trở xuống|tro xuong|đổ lại|do lai|or more|or above|trở lên|tro len)(?![\\p{L}\\p{M}])`, 'giu')
const ABOUT = new RegExp(`(^|${EDGE})(?:around|about|approximately|roughly|khoảng|khoang|tầm|cỡ|chừng)\\s+(${NUM})\\s*(${UNIT})(?![\\p{L}\\p{M}\\p{N}])`, 'iu')
const RANGE = new RegExp(`(^|[^\\p{L}\\p{M}\\p{N}.,])(?!(?:from|between|từ|tu)\\s)(${NUM}\\s*${UNIT}?\\s*(?:to|-|–|đến|tới)\\s*${AMOUNT})`, 'iu')
const NEXT_AMOUNT = new RegExp(`^\\s*${AMOUNT}`, 'iu')
/** "price", "a month": what stood beside an amount that was read. */
const BESIDE = /(^|\s)(?:giá|gia|price[ds]?|(?:a|per|each|mỗi|một|\/)\s*(?:month|tháng|day|ngày|hour|giờ)|monthly|hàng tháng)(?=\s|$)/giu

type Price = { text: string; min?: number; max?: number }
function price(text: string): Price {
  let t = text.replace(/\bdollars?\b/gi, 'usd').replace(/(\d)\s*mil(?![\p{L}\p{M}])/giu, '$1 million').replace(/tỉ(?![\p{L}\p{M}])/giu, 'tỷ').replace(/thousand/gi, 'nghìn')
  // "around 8 million": a fifth either side, and `said` shows both ends.
  t = t.replace(ABOUT, (all, edge: string, n: string, unit: string) => {
    const v = Number(n.replace(',', '.'))
    return v > 0 && /^\d+(?:[.,]\d{1,2})?$/.test(n) ? `${edge}from ${+(v * 0.8).toFixed(2)} ${unit} to ${+(v * 1.2).toFixed(2)} ${unit}` : all
  })
  t = t.replace(AFTER_IT, (_, amount: string, how: string) => `${/more|above|lên|len/i.test(how) ? 'over' : 'under'} ${amount}`)
  for (const [bound, word] of BOUNDS) t = t.replace(bound, (all: string, edge: string, where: number) => (NEXT_AMOUNT.test(t.slice(where + all.length)) ? word.replace('$1', edge) : all))
  if (!/(^|\s)(?:from|between|từ)\s+\d/iu.test(t)) t = t.replace(RANGE, '$1from $2')
  // "from 5 million" with no other end.
  t = t.replace(new RegExp(`(^|\\s)(?:from|từ)\\s+(${AMOUNT})(?!\\s*(?:to|and|-|–|đến|tới)\\s*\\d)`, 'giu'), '$1over $2')
  // "iphone 13 pro max 10 million": `max` there is the phone's.
  const named = readPrice(t)
  if (named) return { text: named.text.replace(BESIDE, ' '), min: named.min, max: named.max }
  // A bare amount is a budget. query-parse.ts calls that safe only where it can be taken back: the results page shows it as a chip, and the mascot says it.
  const bare = parseQuery(t, { now: new Date(2026, 0, 1) })
  const budget = bare.facets.find((f) => f.kind === 'priceMax')
  if (!budget) return { text }
  const spot = t.indexOf(budget.source)
  return { text: (spot < 0 ? bare.text : `${t.slice(0, spot)} ${t.slice(spot + budget.source.length)}`).replace(BESIDE, ' '), max: budget.value }
}

/* ─── what is wanted ──────────────────────────────────────────────────────────────────────────── */

/** A shelf: category, and its aisle when the words name one. */
type Aisle = readonly [category: string, subcategory?: string]
/**
 * Words that name an aisle. Written `a|b`; plain = it names the whole aisle and leaves the search; `+` after it = narrower than the
 * aisle, so it stays a search word too; `x>y` = y stays.
 */
type Clue = { rank: 0 | 1 | 2 | 3; words: string; to: Aisle; buy?: Aisle; /** Bought, the words stay: the aisle is wider than they are. */ stays?: true; set?: Record<string, string> }
/** Ranks: work, then services (what is to be done, over the thing it is done to), then homes and vehicles, then things. */
export const CLUES: readonly Clue[] = [
  // Work somebody looks for.
  { rank: 0, to: ['jobs', 'teaching'], words: 'teaching job|english teaching job|teacher job|job teaching|jobs teaching|teaching position|việc dạy|việc làm giáo viên|tuyển giáo viên' },
  { rank: 0, to: ['jobs'], words: 'job|jobs|work as|looking for work|find work|vacancies|việc làm|tìm việc|kiếm việc|tuyển dụng|công việc|việc part time' },
  // Services.
  { rank: 1, to: ['services', 'cleaning'], words: 'clean|cleaner|cleaning|cleaning service|cleaning lady|clean my house|clean my apartment|clean my home|clean my room|clean the house|clean my flat|house cleaning|house cleaner|maid|housekeeper|housekeeping|dọn dẹp|dọn dẹp nhà|dọn dẹp nhà cửa|giúp việc|người giúp việc|giúp việc nhà|vệ sinh nhà|vệ sinh nhà cửa|dọn vệ sinh|tạp vụ|người dọn nhà|thuê người dọn nhà|người dọn dẹp|cleaner for my house' },
  { rank: 1, to: ['services', 'moving-delivery'], words: 'mover|moving house|moving company|moving service|move house|move my things|move my furniture+|chuyển nhà|dịch vụ chuyển nhà|chuyển trọ|vận chuyển|giao hàng' },
  { rank: 1, to: ['services', 'repair'], words: 'repair|repairman|fix|handyman|plumber+|plumbing+|electrician+|sửa|sửa chữa|thợ sửa|thợ điện+|thợ nước+|sửa ống nước+|sửa điện+|sửa máy>máy|sửa xe>xe|sửa nhà|sửa tủ lạnh>tủ lạnh' },
  { rank: 1, to: ['services', 'beauty-wellness'], words: 'massage+|spa+|hair salon+|haircut+|hairdresser+|manicure+|nail salon+|cắt tóc+|làm tóc+|làm móng+|làm nail+' },
  { rank: 1, to: ['services', 'fitness-pt'], words: 'personal trainer|yoga teacher>yoga|yoga class>yoga|huấn luyện viên|huấn luyện viên cá nhân' },
  { rank: 1, to: ['services', 'photography'], words: 'photographer|photography|chụp ảnh|chụp hình|thợ chụp ảnh|nhiếp ảnh gia|quay phim+' },
  { rank: 1, to: ['services', 'childcare'], words: 'nanny|babysitter|babysitting|childcare|trông trẻ|giữ trẻ|bảo mẫu|trông bé|giữ em bé' },
  { rank: 1, to: ['services', 'pet-services'], words: 'pet grooming+|pet sitter+|pet sitting+|dog walker+|dog walking+|veterinarian|vet|thú y|chăm sóc thú cưng' },
  { rank: 1, to: ['services', 'airport-transfer'], words: 'airport transfer|airport pickup|airport pick up|taxi to the airport|ride to the airport|car to the airport|đưa đón sân bay|đón sân bay|xe sân bay|xe đi sân bay|xe ra sân bay' },
  { rank: 1, to: ['services', 'language-lessons'], words: 'vietnamese lesson|vietnamese class|learn vietnamese|vietnamese teacher|vietnamese tutor|study vietnamese|học tiếng việt|dạy tiếng việt' },
  { rank: 1, to: ['services', 'coworking'], words: 'coworking|co-working|coworking space|co-working space|shared office|không gian làm việc chung|văn phòng chia sẻ' },
  { rank: 1, to: ['services', 'legal-permits'], words: 'work permit+|lawyer+|legal service|legal advice|tax advisor+|giấy phép lao động+|luật sư+|tư vấn pháp lý' },
  { rank: 1, to: ['services', 'esim'], words: 'esim|e-sim|sim card|sim du lịch' },
  { rank: 1, to: ['services', 'internet-tv'], words: 'home internet|home wifi|internet installation|install internet|install wifi|lắp internet|lắp mạng|lắp wifi|lắp đặt internet' },
  // Teachers to hire.
  { rank: 1, to: ['teachers', 'english'], words: 'english teacher|english tutor|teacher of english|esl teacher|native english teacher|native teacher|teach me english|teach my kids english|teacher|tutor|learn english|english lesson|english class|giáo viên tiếng anh|gia sư tiếng anh|giáo viên bản ngữ|giáo viên nước ngoài|học tiếng anh|dạy tiếng anh|giáo viên|gia sư' },
  { rank: 1, to: ['teachers', 'exam-prep'], words: 'ielts teacher+|ielts tutor>ielts|toeic teacher>toeic|luyện thi ielts>ielts|giáo viên ielts>ielts|gia sư ielts>ielts|dạy ielts>ielts' },
  { rank: 1, to: ['teachers', 'subjects'], words: 'math teacher>math|math tutor>math|maths teacher>math|maths tutor>math|science teacher>science|science tutor>science|gia sư toán>toán|giáo viên toán>toán' },
  { rank: 1, to: ['teachers', 'other-languages'], words: ['chinese', 'korean', 'japanese', 'french', 'german'].flatMap((l) => [`${l} teacher>${l}`, `${l} tutor>${l}`]).join('|') + '|gia sư tiếng trung>tiếng trung|giáo viên tiếng trung>tiếng trung|gia sư tiếng hàn>tiếng hàn|giáo viên tiếng hàn>tiếng hàn|gia sư tiếng nhật>tiếng nhật|giáo viên tiếng nhật>tiếng nhật' },
  // Homes: to rent, unless buying is said.
  { rank: 2, to: ['rentals', 'apartment-rental'], buy: ['property', 'apartment'], words: 'apartment|flat|condo|condominium|căn hộ|chung cư|căn hộ chung cư|căn chung cư|penthouse+|duplex+' },
  { rank: 2, to: ['rentals', 'apartment-rental'], buy: ['property', 'apartment'], set: { aptType: 'studio' }, words: 'studio|studio apartment|căn hộ studio|phòng studio' },
  { rank: 2, to: ['rentals', 'homestay-serviced'], words: 'homestay|serviced apartment|service apartment|căn hộ dịch vụ' },
  { rank: 2, to: ['rentals', 'house-rental'], buy: ['property', 'house'], words: 'house|home|nhà|nhà nguyên căn|nhà ở|nhà riêng|townhouse|nhà phố|villa+|biệt thự+' },
  { rank: 2, to: ['rentals', 'room-rental'], words: 'room|room for rent|shared room|roommate|flatmate|phòng|phòng trọ|nhà trọ|ở ghép|tìm trọ|boarding house' },
  { rank: 2, to: ['rentals', 'hotel-short-stay'], words: 'hotel|hostel|guesthouse|guest house|khách sạn|nhà nghỉ' },
  { rank: 2, to: ['rentals', 'office-rental'], buy: ['property', 'office-retail'], words: 'office|office space|văn phòng|mặt bằng|retail space|shophouse|mặt bằng kinh doanh' },
  // Vehicles: to buy, unless renting is said.
  { rank: 2, to: ['rentals', 'motorbike-rental'], buy: ['vehicles', 'motorbike'], words: 'motorbike|motorcycle|motor bike|scooter|xe máy|xe tay ga|xe ga|xe số|xe gắn máy|honda+|yamaha+|vespa+|honda vision+|honda wave+|honda sh+|honda lead+|air blade+|airblade+|exciter+' },
  { rank: 2, to: ['rentals', 'ebike-rental'], buy: ['vehicles', 'ebike-scooter'], words: 'e-bike|ebike|electric bike|electric motorbike|electric scooter|xe điện|xe máy điện|xe đạp điện' },
  { rank: 2, to: ['rentals', 'car-rental'], buy: ['vehicles', 'car'], words: 'car|ô tô|oto|xe ô tô|xe hơi|xe tự lái|ô tô tự lái|self drive car|self-drive car|sedan+|suv+|toyota+|honda civic+|honda city+|honda crv+|honda cr-v+|mazda+|7 seater+|xe 7 chỗ+|xe 4 chỗ+' },
  { rank: 2, to: ['rentals', 'bicycle-rental'], buy: ['vehicles', 'bicycle'], words: 'bicycle|push bike|mountain bike+|road bike+|xe đạp' },
  { rank: 2, to: ['rentals', 'motorbike-rental'], buy: ['vehicles'], stays: true, words: 'bike' },
  // Things. Only shelves the site links (categories.ts); the rest is found by its words, everywhere.
  { rank: 3, to: ['electronics', 'phones-tablets'], words: 'phone|smartphone|cell phone|mobile phone|điện thoại|điện thoại di động|iphone+|samsung galaxy+|galaxy s+|oppo+|xiaomi+|redmi+|ipad+|tablet+|máy tính bảng+' },
  { rank: 3, to: ['electronics', 'phone-cases'], words: 'phone case|iphone case>iphone|ipad case>ipad|case for iphone>iphone|ốp lưng|ốp điện thoại|bao da' },
  { rank: 3, to: ['electronics', 'laptops-pcs'], words: 'laptop+|macbook+|thinkpad+|computer|desktop computer|gaming pc+|máy tính|máy tính xách tay+' },
  { rank: 3, to: ['electronics', 'tv-monitors'], words: 'tv+|television+|smart tv+|tivi+|computer monitor>monitor|monitor+|màn hình+|màn hình máy tính>màn hình' },
  { rank: 3, to: ['electronics', 'audio'], words: 'headphone+|earphone+|earbud+|airpods+|speaker+|bluetooth speaker+|loa+|tai nghe+|loa bluetooth+' },
  { rank: 3, to: ['electronics', 'cameras'], words: 'camera+|camera lens+|máy ảnh|ống kính+' },
  { rank: 3, to: ['electronics', 'security-cameras'], words: 'security camera|cctv|camera an ninh|camera giám sát|camera quan sát' },
  { rank: 3, to: ['electronics', 'gaming'], words: 'ps4+|ps5+|playstation+|xbox+|nintendo+|nintendo switch+|máy chơi game' },
  { rank: 3, to: ['electronics', 'smartwatch'], words: 'smartwatch|smart watch|apple watch+|đồng hồ thông minh' },
  { rank: 3, to: ['electronics', 'keyboards-mice'], words: 'computer mouse>mouse|bàn phím+|chuột máy tính>chuột|mechanical keyboard+' },
  { rank: 3, to: ['electronics', 'cables-chargers'], words: 'charger+|sạc+|sạc dự phòng+|power bank+|cáp sạc+|charging cable+' },
  { rank: 3, to: ['electronics', 'printers'], words: 'printer|máy in' },
  { rank: 3, to: ['furniture-appliances', 'sofa-seating'], words: 'sofa+|couch+|armchair+|chair+|office chair+|ghế+|ghế văn phòng+|ghế sofa+' },
  { rank: 3, to: ['furniture-appliances', 'tables-desks'], words: 'table+|desk+|office desk+|dining table+|bàn+|bàn làm việc+|bàn ăn+|bàn học+|bàn văn phòng+' },
  { rank: 3, to: ['furniture-appliances', 'beds-mattresses'], words: 'bed+|mattress+|giường+|nệm+|giường ngủ>giường' },
  { rank: 3, to: ['furniture-appliances', 'storage'], words: 'wardrobe+|bookshelf+|cabinet+|tủ quần áo+|kệ sách+|tủ+|kệ+' },
  { rank: 3, to: ['furniture-appliances', 'lighting-decor'], words: 'lamp+|rug+|đèn+|thảm+' },
  { rank: 3, to: ['furniture-appliances', 'white-goods'], words: 'fridge+|refrigerator+|washing machine+|air conditioner+|aircon+|tủ lạnh+|máy giặt+|máy lạnh+|điều hòa+' },
  { rank: 3, to: ['furniture-appliances', 'kitchenware'], words: 'rice cooker+|frying pan+|nồi+|nồi cơm điện+|chảo+' },
  { rank: 3, to: ['furniture-appliances', 'plants-garden'], words: 'house plant|houseplant|plant|cây cảnh' },
  { rank: 3, to: ['furniture-appliances', 'household-supplies'], words: 'cleaning supplies|nước giặt+|nước rửa chén+' },
  { rank: 3, to: ['furniture-appliances'], words: 'furniture|nội thất|đồ nội thất|đồ gia dụng' },
  { rank: 3, to: ['fashion-beauty', 'womens'], words: 'dress+|skirt+|váy+|đầm+' },
  { rank: 3, to: ['fashion-beauty', 'shoes'], words: 'shoe|sneaker+|giày|giày dép|dép+' },
  { rank: 3, to: ['fashion-beauty', 'bags'], words: 'handbag+|backpack+|túi xách+|balo+' },
  { rank: 3, to: ['fashion-beauty', 'watches-jewelry'], words: 'watch+|wristwatch+|jewelry+|đồng hồ+|trang sức+' },
  { rank: 3, to: ['fashion-beauty', 'beauty'], words: 'perfume+|makeup+|skincare+|nước hoa+|mỹ phẩm' },
  { rank: 3, to: ['fashion-beauty'], words: 'clothes|clothing|quần áo' },
  { rank: 3, to: ['baby-kids', 'strollers-seats'], words: 'stroller+|pram+|car seat+|xe đẩy em bé>xe đẩy|xe đẩy+' },
  { rank: 3, to: ['baby-kids', 'toys'], words: 'toy|kids toys|toy car+|đồ chơi|đồ chơi trẻ em|lego+' },
  { rank: 3, to: ['baby-kids', 'kids-clothing'], words: 'baby clothes|kids clothes|children clothes|quần áo trẻ em|quần áo em bé' },
  { rank: 3, to: ['baby-kids', 'kids-shoes'], words: 'kids shoes|children shoes|baby shoes|giày trẻ em|giày cho bé|giày em bé' },
  { rank: 3, to: ['tickets-travel', 'event-tickets'], words: 'concert ticket+|event ticket+|vé concert+|vé ca nhạc+' },
  { rank: 3, to: ['tickets-travel', 'tours'], words: 'tour|day trip+|tour du lịch' },
]
/** What a job is, beside "job": its aisle. The words stay. */
export const JOB_AISLES: readonly [string, string][] = [
  ['teaching', 'teacher|teaching|tutor|giáo viên|gia sư'], ['hospitality', 'waiter|waitress|barista|chef|cook|restaurant|hotel|receptionist|phục vụ|pha chế|bếp|lễ tân'],
  ['it-design', 'developer|programmer|software|designer|engineer|lập trình|thiết kế'], ['marketing-media', 'marketing|content|truyền thông'],
  ['sales-cs', 'sales|customer service|bán hàng|chăm sóc khách hàng'], ['office-admin', 'office|admin|accountant|kế toán|hành chính|văn phòng'],
  ['healthcare', 'nurse|doctor|y tá|điều dưỡng'], ['trades-labor', 'driver|tài xế|lái xe|bảo vệ|công nhân'],
  ['remote-freelance', 'remote|freelance|work from home|từ xa|tại nhà'], ['internship', 'internship|intern|thực tập'],
]
/** Phrases that hold an aisle's word and mean something else: unseen by the clues, kept as search words. */
export const NOT_A_CLUE = ['yoga studio', 'dance studio', 'recording studio', 'photo studio', 'music studio', 'tattoo studio', 'vacuum cleaner', 'air cleaner', 'window cleaner', 'house shoes', 'dog house', 'cat house', 'bird house', 'doll house',
  'office supplies', 'yamaha piano', 'yamaha guitar', 'yamaha keyboard', 'yamaha organ', 'toy house', 'car toy', 'phòng khám', 'phòng gym', 'phòng tập', 'nhà xe', 'nhà sách', 'bàn là', 'bàn ủi', '청소기', '掃除機', '吸尘器',
  'living room', 'dining room', 'phòng khách', 'phòng ngủ', 'phòng tắm', 'nhà hàng', 'nhà bếp', 'nhà trẻ', 'nhà thuốc', 'nhà vệ sinh', 'văn phòng phẩm', 'thuê bao', 'parking', 'car park', 'car parking',
  'motorbike parking', 'chỗ đậu ô tô', 'chỗ đậu xe', 'chỗ để xe', 'pet friendly', 'dog friendly', 'home office', 'work from home', 'at home', 'tại nhà', 'coffee house']
/** What follows describes the thing before it ("apartment with washing machine", "nhà có máy lạnh"). */
const DESCRIBES = new RegExp(`(?:^|\\s)(?:with|near|close to|next to|for my|for a|có|kèm|gần)\\s`, 'iu')

export const RENT = ['for rent', 'to rent', 'for lease', 'rental', 'rent', 'renting', 'hire', 'cho thuê', 'cần thuê', 'muốn thuê', 'thuê']
export const BUY = ['for sale', 'to buy', 'buy', 'buying', 'purchase', 'cần mua', 'mua', 'cần bán', 'bán']
export const CHEAP = ['cheapest', 'cheap', 'cheaper', 'affordable', 'inexpensive', 'low cost', 'low price', 'giá rẻ nhất', 'giá rẻ', 'rẻ nhất', 'giá tốt', 'rẻ']
export const NEWEST = ['newest', 'latest', 'most recent', 'mới đăng', 'mới nhất']
export const DEAREST = ['most expensive', 'đắt nhất']
export const FREE = ['for free', 'free stuff', 'giveaway', 'give away', 'miễn phí', 'cho tặng', 'đồ cho tặng']

/** Words that ask rather than describe: no listing says them, and the search wants every word it is given. */
export const ASKING = new Set(('a an the some any i im ive but cant cannot dont id we you me my our us your please is are am was be there can could would should do does did have has got want wants wanted need needs needed like looking look find finding search searching get getting show see give help '
  + 'to for of in at on by from and or with that this it its somewhere someone somebody something anything anyone thing things stuff around near nearby here good nice best hi hello hey eno ok okay um uh er so just really also who which where what how much price priced service services product products '
  + 'live stay place places move moving into per month monthly vietnam '
  + 'в на с для и за под до '
  + 'tôi mình muốn cần ạ nhé ơi với ở tại à ừ ờ ừm hm dùm giùm tìm kiếm hỏi giúp').split(' '))
/** The same, only where they stand at an end: inside a phrase they belong to it ("giày cho bé", "sách tiếng anh"). */
export const ASKING_AT_ENDS = new Set('cho có một cái chiếc con người em anh chị bạn nào loại giá gần quanh khu vực là để của được không đi và ai đó gì những xem các đồ món hàng sản phẩm chỗ nơi tháng'.split(' '))
/** English asking words that are also Vietnamese ones without their marks: a place's syllable ("Hội An", "Can Gio") or, beside marks, any word. */
export const ALSO_VIETNAMESE = new Set('an can do to the so me on or is by hi la'.split(' '))
const OF_A_PLACE = /\b(?:hoi|nghe|long|tan|binh|di|thuan) an\b|\ban (?:phu|khanh|giang|dong|hoi|thoi|binh|nhon|lac)\b|\bcan (?:tho|gio|giuoc|ho)\b/i
export function searchWords(text: string): string {
  const vietnamese = plain(text) !== text || OF_A_PLACE.test(text)
  const all = text.normalize('NFC').replace(/(^|\s)(?:dịch vụ|dich vu)(?=\s|$)/giu, ' ').replace(/['’]/g, '').replace(/[^\p{L}\p{M}\p{N}.+-]+/gu, ' ').split(/\s+/)
    .map((w) => w.replace(/^[.+-]+|[.-]+$/g, '')).filter((w) => w && (!ASKING.has(w.toLowerCase()) || (vietnamese && ALSO_VIETNAMESE.has(w.toLowerCase()))))
  while (all.length && ASKING_AT_ENDS.has(all[0].toLowerCase()) && !/^(?:đồ (?:ăn|chơi|bơi|uống|lót|điện|cổ)|món ăn|hàng hiệu|người mẫu|không (?:chung|dây|dầu))$/iu.test(all.slice(0, 2).join(' '))) all.shift()
  // …"tiếng anh", "trẻ em", "nhà hàng", "bàn là" end in one of them.
  while (all.length && ASKING_AT_ENDS.has(all[all.length - 1].toLowerCase()) && !/^(?:tiếng anh|trẻ em|trẻ con|nhà hàng|cửa hàng|bán hàng|giao hàng|bàn là)$/iu.test(all.slice(-2).join(' '))) all.pop()
  let s = ''
  for (const w of all) { if (`${s} ${w}`.length > 60) break; s = `${s} ${w}`.trim() }
  return s
}

/* ─── places ──────────────────────────────────────────────────────────────────────────────────── */

const HCMC = '79'
/** Cities as people say them, beside VN_PROVINCES' own names. Nha Trang, Đà Lạt and Vũng Tàu stay words: the search knows them, and their province is wider. */
export const CITY_NAMES: readonly [string, string][] = [
  [HCMC, 'ho chi minh city'], [HCMC, 'thành phố hồ chí minh'], [HCMC, 'tp hồ chí minh'], [HCMC, 'tp. hồ chí minh'], [HCMC, 'tp.hcm'], [HCMC, 'tp hcm'], [HCMC, 'tphcm'], [HCMC, 'hcm city'], [HCMC, 'hcmc'], [HCMC, 'hcm'],
  [HCMC, 'saigon'], [HCMC, 'sài gòn'], [HCMC, 'sai gon'], ['01', 'hanoi'], ['01', 'ha noi'], ['48', 'danang'], ['48', 'da nang'], ['48', 'đà nẵng city'],
  ...VN_PROVINCES.map((p): [string, string] => [p.code, p.name.toLowerCase()]), [HCMC, 'ho chi minh'],
]
/**
 * A city as a speech reader spells it: "Hochimin City", "Ho Chi Min", "Hoshimin" (owner, 2026-12-31: motorbikes there were "not found", in
 * District 1 of before). Said back to the names above; "anywhere in" and "the whole" before a place say nothing more.
 */
const HEARD_CITIES: readonly [RegExp, string][] = [
  [/(^|[^\p{L}])h[oôồ]w?[\s-]?(?:ch|sh|t)[iíe]{1,2}[\s-]?m[iíe]{1,2}n[ghk]?(?:[\s-]?(?:city|sity|ct))?(?![\p{L}\p{M}])/giu, 'ho chi minh city'],
  [/(^|[^\p{L}])(?:sa[iy]g[ou]+ng?|s[iy]gon|sai gong)(?:[\s-]city)?(?![\p{L}\p{M}])/giu, 'saigon'],
  [/(^|[^\p{L}])ha[\s-]?no[iy](?:[\s-]city)?(?![\p{L}\p{M}])/giu, 'hanoi'],
  [/(^|[^\p{L}])d[ae][\s-]?nang(?:[\s-]city)?(?![\p{L}\p{M}])/giu, 'danang'],
]
const ANYWHERE_IN = /(^|\s)(?:(?:anywhere|somewhere|everywhere|all over|inside)(?: (?:in|of|the))*|(?:in |of )?(?:the )?(?:whole|entire)(?: of)?)(?=\s+(?:in\s+)?(?:ho chi minh city|saigon|hanoi|danang)(?![\p{L}\p{M}]))/giu
const THE_CITY_OF = /(^|\s)(?:thành phố|thanh pho|tp\.?)\s+(?=(?:ho chi minh city|saigon|hanoi|danang)(?![\p{L}\p{M}]))/giu
const heard = (s: string): string => HEARD_CITIES.reduce((t, [re, name]) => t.replace(re, `$1${name}`), s).replace(ANYWHERE_IN, '$1in').replace(THE_CITY_OF, '$1')
const BEFORE_PLACE = /(?:^|\s)(?:in|at|near|around|ở|tại|gần|khu vực|tỉnh|thành phố|tp)\s*$/iu
function city(text: string): { code: string; text: string } | null {
  for (const [code, name] of CITY_NAMES) {
    const span = find(text, name)
    if (span) return { code, text: without(text, span).replace(BEFORE_PLACE, '') }
  }
  // Without its marks a province is also everyday words ("can tho", "phu tho"): only right after "in", "ở".
  for (const p of VN_PROVINCES) {
    const span = find(text, p.nameEn.toLowerCase())
    if (span && BEFORE_PLACE.test(text.slice(0, span.from))) return { code: p.code, text: without(text, span) }
  }
  return null
}
/** "D7", "q.7" right after "in" or "ở" is the district; elsewhere it may be a model's name (district-query.ts). */
const SHORT_DISTRICT = /(^|\s)(in|at|near|around|ở|o|tại|gần)\s+[dq]\.?\s?(\d{1,2})(?![\p{L}\p{N}])/giu

/* ─── other languages: the names the site already has ─────────────────────────────────────────── */

/** Aisles whose English names are clear outside their category ("Other", "Women", "Gear" are not). */
export const NAMED_AISLES: readonly Aisle[] = [
  ['rentals', 'apartment-rental'], ['rentals', 'house-rental'], ['rentals', 'room-rental'], ['rentals', 'hotel-short-stay'], ['rentals', 'office-rental'], ['vehicles', 'motorbike'], ['vehicles', 'bicycle'], ['vehicles', 'car'],
  ['electronics', 'phones-tablets'], ['electronics', 'laptops-pcs'], ['electronics', 'tv-monitors'], ['electronics', 'cameras'], ['furniture-appliances', 'sofa-seating'], ['furniture-appliances', 'tables-desks'],
  ['furniture-appliances', 'beds-mattresses'], ['services', 'cleaning'], ['services', 'repair'], ['services', 'childcare'], ['services', 'photography'], ['services', 'coworking'],
  ['fashion-beauty', 'shoes'], ['fashion-beauty', 'bags'], ['baby-kids', 'toys'], ['jobs'], ['teachers'], ['rentals'], ['services'], ['vehicles'], ['electronics'],
]
export const RENTED: Record<string, string> = { motorbike: 'motorbike-rental', bicycle: 'bicycle-rental', car: 'car-rental' }
const nameClues = new WeakMap<object, Clue[]>()
function cluesOf(names: Readonly<Record<string, string>>): readonly Clue[] {
  let own = nameClues.get(names)
  if (!own) {
    own = NAMED_AISLES.flatMap((to): Clue[] => {
      const [category, subcategory] = to
      const word = names[subcategory ? subcategoriesFor(category).find((s) => s.slug === subcategory)?.name ?? '' : CATEGORY_BY_SLUG[category]?.name ?? '']?.toLowerCase()
      if (!word || [...word].length < 2 || word.includes('|')) return []
      const rented = category === 'vehicles' && subcategory ? RENTED[subcategory] : undefined
      return [{ rank: category === 'services' || category === 'jobs' ? 1 : category === 'rentals' || rented ? 2 : 3, words: word, to: rented ? ['rentals', rented] : to, ...(rented ? { buy: to } : {}) }]
    })
    nameClues.set(names, own)
  }
  return own
}
/** Russian words → the synonym group's English one ("квартиру" → "apartment"), which CLUES knows. */
const CYRILLIC: ReadonlyMap<string, string> = new Map(
  (searchSynonyms.groups as { alsoTyped?: string[]; city?: string[] }[]).flatMap((g, i) => (g.alsoTyped ?? []).filter((w) => /[а-я]/i.test(w)).map((w): [string, string] => [w, g.city ? SYNONYM_GROUPS[i].find((t) => CITY_NAMES.some(([, n]) => n === t)) ?? SYNONYM_GROUPS[i][0] : SYNONYM_GROUPS[i][0]])),
)
const fromCyrillic = (s: string) => s.replace(/[а-яё]+(?:\s+[а-яё]+)?/giu, (run) => CYRILLIC.get(run.toLowerCase()) ?? run.replace(/[а-яё]+/giu, (w) => CYRILLIC.get(w.toLowerCase()) ?? w))

/* ─── reading ─────────────────────────────────────────────────────────────────────────────────── */

/** The text with NOT_A_CLUE's phrases blanked, letter for letter. */
function masked(text: string): string {
  for (const phrase of NOT_A_CLUE) for (let s = find(text, phrase); s; s = find(text, phrase)) text = text.slice(0, s.from) + '_'.repeat(s.to - s.from) + text.slice(s.to)
  return text
}
type Hit = Span & { clue: Clue; leave: string }
/** The clue that names what is wanted: the lowest rank, then the longest; a longer phrase around a clue beats it ("office chair" over "office"). */
function bestClue(text: string, clues: readonly Clue[]): Hit | null {
  const seen = masked(text)
  let best: Hit | null = null
  for (const clue of clues) {
    for (const entry of clue.words.split('|')) {
      const [phrase, rest] = entry.split('>')
      const keep = phrase.endsWith('+')
      const span = find(seen, keep ? phrase.slice(0, -1) : phrase)
      if (!span) continue
      const hit: Hit = { ...span, clue, leave: rest ?? (keep ? text.slice(span.from, span.to) : '') }
      if (!best) { best = hit; continue }
      const long = hit.to - hit.from
      const was = best.to - best.from
      const around = hit.from <= best.from && hit.to >= best.to && long > was
      const inside = best.from <= hit.from && best.to >= hit.to && was > long
      if (around || (!inside && (clue.rank < best.clue.rank || (clue.rank === best.clue.rank && long > was)))) best = hit
    }
  }
  return best
}

function takeAny(text: string, phrases: readonly string[]): [string, boolean] {
  let took = false
  for (const p of phrases) for (let s = find(text, p); s; s = find(text, p)) { text = without(text, s); took = true }
  return [text, took]
}
const BEDROOMS = /(^|[^\p{L}\p{N}.])([1-6])\s*-?\s*(?:bed ?rooms?|beds?|br|bdr|pn|phòng ngủ|phong ngu)(?![\p{L}\p{N}])/iu
/** Under this a home is rented by the month, over it bought: "nhà 3 tỷ". */
const BUYING_FROM = 300_000_000

/**
 * ⛔ WHAT SOMEBODY DOES NOT WANT SETS NO FILTER ("not in district 1", "không muốn thuê"): the search cannot leave a thing out, so it is
 * let go, and the mascot names only what is left. ⛔ Only its own thing goes: the place, the price and the rooms said after it stay
 * ("without furniture in district 7 under 10 million"). First the smallest piece: the one quality.
 */
const NOT_SO = new RegExp(`(^|${EDGE})(?:(?:not|non|semi|partly|partially|part)[\\s-]*(?:too |so |very |fully )?(?:furnished|native(?: speakers?)?|cheap|expensive|new|used)|(?:không|chưa)(?: có| cần| quá)? (?:nội thất|rẻ|đắt|mới|bản ngữ))(?![\\p{L}\\p{M}])`, 'giu')
const NOT_WANTED = new RegExp(`(^|${EDGE})((?:but )?(?:(?:i |we )?(?:don'?t|do not|does not|doesn'?t) (?:want|need|like)|not(?! (?:more|less|over|under|above|below|sure|only|far|too)(?![\\p{L}]))|no(?= [\\p{L}])(?! (?:more|less)(?![\\p{L}]))|without|except(?: for)?|excluding|other than|instead of|rather than|outside(?: of)?(?! (?:space|area|kitchen|toilet|bathroom|shower|terrace|patio|balcony|seating|seats?|parking|yard|garden|furniture|sofa|lights?|lighting|camera|tables?|chairs?|bench|unit|grill|stairs|doors?|play|toys?)(?![\\p{L}]))|(?:anywhere|everywhere|anything) but|(?:tôi |mình )?không (?:muốn|phải|cần|thích|thuê|mua|ở|có)|khong (?:muon|can|co)|ngoại trừ|trừ|ngoài(?= (?:quận|q\\.?\\s?\\d))|đừng))(?![\\p{L}\\p{M}])`, 'iu')
/** Where the clause of what is not wanted ends, whatever it was about. */
const CLAUSE_END = /$|[,;]|\.\s| but | nhưng | mà | chỉ |(?: i| we) (?:want|need)| (?:tôi|mình) (?:muốn|cần)/iu
/** What a sentence says next: a price, rooms, a place or another thing it should have. */
const NEXT_PRICE = `\\s\\d+(?:[.,]\\d+)*\\s*${UNIT}(?![\\p{L}\\p{M}])|\\s(?:(?:for|at|and) )?(?:under|below|over|up to|less than|cheaper than|more than|max|for|from|between|about|around|dưới|duoi|trên|từ|tầm|khoảng|tối đa|không quá|giá)\\s+[$€]?\\d`
const NEXT_THING = new RegExp(`${NEXT_PRICE}|\\s(?:with |có )?\\d+\\s*-?\\s*(?:bed|br|bdr|pn|phòng ngủ|phong ngu)|\\s(?:in|near|around|close to|ở|tại|gần)\\s|\\s(?:quận|quan|district)\\s?\\d|\\s[dq]\\.?\\s?\\d|\\s(?:with|có)\\s`, 'iu')
/** The districts themselves are what is not wanted, one or a row of them: "not in district 1 or 3", "trừ quận 1", "don't want to live in d1". */
const NO_DISTRICTS = /^(?:\s(?:to|live|living|stay|staying|be|being|rent|sống|thuê|mua|nhà))*(?:\s(?:in|near|around|at|ở|tại|gần)){0,2}\s(?:quận|quan|district|[dq])\.?\s?\d{1,2}(?:\s?(?:,|or|and|nor|hoặc|hay|và)\s?(?:(?:in|ở)\s)?(?:(?:quận|quan|district|[dq])\.?\s?)?\d{1,2}(?![\p{L}\p{M}\p{N}]|[.,]\d|\s?-?\s?(?:bed|phòng|pn|br|tr|mil|bil|ty|tỷ|tỉ|ng|k(?![\p{L}]))))*(?![\p{L}\p{N}])/iu
/** Something that may be missing: only that thing goes. ⛔ Every other way of saying no lets go of ALL of its clause, a price too: a search that
 *  is too wide is honest, one for what was refused is not. */
const MAY_LACK = /(?:without|no|không (?:cần|có)|khong (?:can|co))$/iu
/** …but no homes there at all ("no apartments in district 1", "không cần phòng ở quận 7"): the place is refused with them. */
const NO_HOMES_THERE = /^\s(?:more\s)?(?:apartments?|flats?|condos?|rooms?|houses?|homes?|studios?|villas?|places?|căn hộ|chung cư|nhà|phòng|phòng trọ|nhà trọ)\s(?:(?:in|at|near|around|under|below|over|ở|tại|gần|dưới|trên)\s|(?:quận|quan|district|[dq])\.?\s?\d)/iu
/** "no deposit apartment": what stands after the missing thing is what is wanted. */
const THE_HOME = /\s(?:apartments?|flats?|condos?|rooms?|houses?|studios?|motorbikes?|căn hộ|chung cư|phòng trọ|nhà nguyên căn)(?![\p{L}\p{M}])/iu
/** The missing thing itself, its number included ("không cần 2 phòng ngủ"); a place is none. */
const ITS_THING = /^\s(?!(?:in|near|around|at|ở|tại|gần)\s)(?:\d+\s)?\S+/iu
const DEPOSIT = new RegExp(`(^|${EDGE})(?:(?:with |a )*${NUM}\\s*${UNIT}\\s+(?:deposit|tiền cọc|đặt cọc|cọc)|(?:deposit(?: of)?|tiền cọc|đặt cọc|cọc)\\s+${NUM}\\s*${UNIT})(?![\\p{L}\\p{M}])`, 'giu')
/** "2-3 bedrooms": the shelf takes one number, and neither alone was said. */
const SOME_BEDROOMS = /(^|[^\p{L}\p{N}.])[1-6]\s*(?:-|–|to|or|hoặc|hay|đến)\s*[1-6]\s*-?\s*(?:bed ?rooms?|beds?|br|bdr|pn|phòng ngủ|phong ngu)(?![\p{L}\p{N}])/giu
const DELIVERED = /(^|\s)(?:(?:with )?free (?:delivery|shipping|wifi|parking)|miễn phí (?:vận chuyển|giao hàng|ship)|freeship)(?![\p{L}])/giu
/** An amount that was not read as a price is no search word either ("500 usd", a second budget): no listing says it. "4k" is a television's. */
const LEFT_OVER = new RegExp(`(^|${EDGE})(?:(?:under|over|from|to|about|around|dưới|trên|từ|đến|khoảng)\\s+)?(?:[$€]\\s?${NUM}|${NUM}\\s*(?:usd|\\$|€|euros?|dollars?|đô(?: la)?|triệu|trieu|tr|millions?|mil|tỷ|tỉ|billions?|nghìn|ngàn|thousand)|millions?|triệu)(?![\\p{L}\\p{M}\\p{N}])`, 'giu')
function wanted(sentence: string): string {
  // "don't want to pay more than 10 million" is a budget.
  let s = sentence.replace(/(?:(?:don'?t|do not|doesn'?t) want to|can'?t|cannot|not) (?:pay|spend) (?:more than|over)(?= )|without (?:paying|spending|going) (?:more than|over|above)(?= )|không (?:muốn |thể )?(?:trả|chi) (?:quá|hơn|trên)(?= )/giu, 'under')
  s = [NOT_SO, DEPOSIT, SOME_BEDROOMS, DELIVERED].reduce((t, p) => t.replace(p, '$1 '), s)
  for (let m = NOT_WANTED.exec(s); m; m = NOT_WANTED.exec(s)) {
    const rest = s.slice(m.index + m[0].length), end = rest.search(CLAUSE_END), clause = rest.slice(0, end)
    const districts = NO_DISTRICTS.exec(rest)?.[0].length
    const own = MAY_LACK.test(m[2]) && !NO_HOMES_THERE.test(clause) ? ITS_THING.exec(clause)?.[0].length : undefined
    const after = own === undefined ? '' : clause.slice(own), home = /no$/i.test(m[2]) ? after.search(THE_HOME) : -1, thing = after.search(NEXT_THING)
    const next = home < 0 ? thing : thing < 0 ? home : Math.min(home, thing)
    s = `${s.slice(0, m.index + m[1].length)} ${rest.slice(districts ?? (next < 0 ? end : own! + next))}`
  }
  return s.replace(/\s+/g, ' ').replace(/^[\s,;.]+/, '').trim()
}

/** `names`: the site's own strings in the reader's language, English → theirs (ui-dict.server.ts). */
export function read(sentence: string, names: Readonly<Record<string, string>>): Reading {
  const filters: Record<string, string> = {}
  let category = ''
  let subcategory = ''
  let t = fromCyrillic(digits(sentence.normalize('NFC').replace(/[’]/g, "'").replace(/[?!…。？！"“”]+/g, ' ').replace(/\s+/g, ' ').trim()))
  t = heard(t)
  const left = wanted(t)
  // Nothing but what is not wanted: the words as they are, and no filter from them.
  if (left !== t && !searchWords(left)) return { category, subcategory, filters, words: searchWords(t) }
  t = left
  sentence = left
  let on: boolean

  // Where: before anything is taken out, since a short name is read by the words around it.
  const d = inferDistrictFromQuery(t.replace(SHORT_DISTRICT, '$1$2 district $3'))
  if (d) { filters.district = d.slug; t = d.rest } else {
    const c = city(t)
    if (c) { filters.province = c.code; t = c.text }
  }

  const beds = BEDROOMS.exec(t)
  if (beds) t = without(t, { from: beds.index + beds[1].length, to: beds.index + beds[0].length })

  const cost = price(t)
  t = cost.text.replace(LEFT_OVER, '$1 ').replace(/\s+/g, ' ').trim()

  let hours = ''
  ;[t, on] = takeAny(t, ['part time', 'part-time', 'bán thời gian'])
  if (on) hours = 'parttime'
  ;[t, on] = takeAny(t, ['full time', 'full-time', 'toàn thời gian'])
  if (on) hours = 'fulltime'

  // Renting or buying: from the words, else from a budget no month's rent reaches.
  const clear = masked(t)
  const other = splitIntentWords(clear)
  const rent = RENT.some((p) => find(clear, p)) || other.type === 'rent' || (plain(t) === t && !!find(clear, 'thue'))
  const buy = !rent && (BUY.some((p) => find(clear, p)) || other.type === 'sell' || (cost.max ?? cost.min ?? 0) >= BUYING_FROM)

  // What: in the words before "with …" first; the rest describes it.
  const clues = [...CLUES, ...cluesOf(names)]
  const cut = DESCRIBES.exec(t)
  const hit = (cut && cut.index > 0 ? bestClue(t.slice(0, cut.index), clues) : null) ?? bestClue(t, clues)
  // A vehicle is bought unless renting is said; a home rented unless buying is.
  const bought = !!hit?.clue.buy && (hit.clue.buy[0] === 'vehicles' ? !rent : buy)
  const aisle = hit && (bought ? hit.clue.buy! : hit.clue.to)
  // ⛔ A shelf no page links (retired-categories.ts) is not opened: the words are searched everywhere instead.
  if (hit && aisle && isConciergeCategory(aisle[0])) {
    const { clue } = hit
    ;[category, subcategory = ''] = aisle
    t = without(t, hit, bought && clue.stays ? t.slice(hit.from, hit.to) : hit.leave)
    // The aisle's other names say nothing more ("room for rent phòng trọ").
    if (!(bought && clue.stays)) t = takeAny(t, clue.words.split('|').filter((w) => !w.endsWith('+') && !w.includes('>')))[0]
    if (clue.set && category === 'rentals') Object.assign(filters, clue.set)
  }
  if (category === 'jobs' && !subcategory) subcategory = JOB_AISLES.find(([, words]) => words.split('|').some((w) => find(t, w)))?.[0] ?? ''

  if (rent && category !== 'jobs') t = takeAny(t, plain(t) === t ? [...RENT, 'thue'] : RENT)[0]
  if (buy) t = takeAny(t, BUY)[0]
  if (other.type === 'rent' || other.type === 'sell') t = splitIntentWords(t).rest

  if (beds) t = takeAny(t, ['at least', 'ít nhất'])[0]
  if (beds && category) {
    if (facetsFor(category, subcategory || null).some((f) => f.key === 'bedrooms')) filters.bedrooms = beds[2]
    else t = `${t} ${beds[0].trim()}`
  } else if (beds) {
    // Bedrooms and nothing else: a home, and which kind is not said.
    category = buy ? 'property' : 'rentals'
    t = `${t} ${beds[0].trim()}`
  }
  if (hours && category === 'jobs') filters.jobtype = hours
  else if (hours) t = `${t} ${hours === 'parttime' ? 'part-time' : 'full-time'}`

  for (const [phrases, sort] of [[CHEAP, 'price-low'], [NEWEST, 'recent'], [DEAREST, 'price-high']] as const) {
    ;[t, on] = takeAny(t, phrases)
    if (on) filters.sort ??= sort
  }
  if (category === 'teachers') {
    ;[t, on] = takeAny(t, ['native speaker', 'native', 'bản ngữ', 'nước ngoài'])
    if (on || /native|bản ngữ/iu.test(sentence)) filters.native = 'native'
    ;[t, on] = takeAny(t, ['for kids', 'for my kids', 'for children', 'for my son', 'for my daughter', 'for my child', 'cho trẻ em', 'cho bé', 'cho con'])
    if (on) filters.ageGroup = 'kids'
    if (filters.province) { filters.workIn = VN_PROVINCES.find((p) => p.code === filters.province)?.nameEn ?? ''; delete filters.province }
    // Another subject than the shelf's ("yoga", "piano teacher"): not this shelf, the words as they are.
    if (subcategory === 'english' && !/english|esl|tiếng anh/iu.test(sentence) && searchWords(t)) { category = ''; subcategory = ''; t = `${t} teacher` }
  }
  if (subcategory === 'apartment-rental' || subcategory === 'house-rental' || subcategory === 'room-rental') {
    ;[t, on] = takeAny(t, ['fully furnished', 'furnished', 'full nội thất', 'đầy đủ nội thất', 'có nội thất'])
    if (on) filters.furnishing = 'fully'
  }
  if (cost.min !== undefined) filters.priceMin = String(Math.round(cost.min))
  if (cost.max !== undefined) filters.priceMax = String(Math.round(cost.max))

  if (!category || !['rentals', 'jobs', 'services', 'teachers'].includes(category)) {
    ;[t, on] = takeAny(t, category ? [...FREE, 'free'] : FREE)
    if (on) filters.type = 'free'
  }
  const words = searchWords(t)
  if (!category) {
    if (rent && !words) category = 'rentals'
    else if (!words && /services?|dịch vụ/iu.test(sentence)) category = 'services'
    else if (rent) filters.type = 'rent'
    else if (!filters.type && (buy || (!words && /products?|sản phẩm|đồ|hàng/iu.test(sentence)))) filters.type = 'sell'
  }
  return { category, subcategory, filters, words }
}

/* ─── the address, and what it says ───────────────────────────────────────────────────────────── */

const NOWHERE = { href: '/', kind: 'other', category: null, subcategory: null, filters: {}, search: '', total: null, cards: [], summary: '' } as const
const TOP = ['type', 'district', 'province', 'priceMin', 'priceMax', 'sort', 'condition'] as const

export function viewOf(r: Reading, lang: string): SearchView | null {
  let q: URLSearchParams
  if (r.category) {
    const a = resolveAction(
      { kind: 'browse', mode: 'replace', category: r.category, subcategory: r.subcategory, filters: Object.entries(r.filters).map(([key, value]) => ({ key, value })), search: '', target: '' },
      { ...NOWHERE, filters: {}, cards: [] }, { lang: 'en', listingIds: new Set() },
    )
    if (!a) return null
    q = new URL(a.href, 'https://eno.invalid').searchParams
  } else {
    q = new URLSearchParams()
    for (const k of TOP) if (r.filters[k]) q.set(k, r.filters[k])
  }
  if (r.words) q.set('q', r.words)
  if (![...q.keys()].length) return null
  const variant = variantOfLanguage((LANGS as readonly string[]).includes(lang) ? (lang as Language) : 'en')
  return { href: localizedHref(`/?${q}`, variant), said: sayView(readExplorerUrl(q)) }
}

/** Categories a person would not guess from the aisle's name alone ("Apartment", "Cleaning", "Teaching"). */
const NAMED_WITH_CATEGORY = new Set(['rentals', 'property', 'jobs', 'services', 'teachers'])
/** What an address shows, in words: the one line the mascot reads its result from. */
function sayView(s: ExplorerUrlState): Said[] {
  const out: Said[] = []
  const add = (en: string, vi: string) => { out.push({ en, vi }) }
  const type = LISTING_TYPES.find((x) => x.value === s.listingType)
  const category = s.category === 'all' ? undefined : CATEGORY_BY_SLUG[s.category]
  const sub = category && subcategoriesFor(category.slug).find((x) => x.slug === s.subcategory)
  if (category && (!sub || NAMED_WITH_CATEGORY.has(category.slug))) add(category.name, category.nameVi)
  // "office chair" says it better than its aisle, "Sofa".
  const own = sub && s.query ? bestClue(s.query, CLUES) : null
  if (sub && !(own?.leave && [own.clue.to, own.clue.buy].some((a) => a?.[0] === category.slug && a[1] === sub.slug))) add(sub.name, sub.nameVi)
  if (type) add(type.label, type.labelVi)
  // ⛔ Never a word eno.vn may not say in the mascot's own mouth (guards.ts); it stays in the search the person made.
  if (s.query && !EDITION_BANNED.test(s.query)) add(`“${s.query}”`, `“${s.query}”`)
  for (const [key, value] of Object.entries(s.customFilters)) {
    const f = category && facetsFor(category.slug, sub?.slug).find((x) => x.key === key)
    if (!f) continue
    if (key === 'bedrooms') { add(`${value} ${value === '1' ? 'bedroom' : 'bedrooms'}`, `${value} phòng ngủ`); continue }
    const o = f.options.find((x) => x.value === value)
    if (o) add(key === 'furnishing' ? 'fully furnished' : o.label, key === 'furnishing' ? 'đầy đủ nội thất' : o.labelVi)
  }
  if (s.condition === 'new') add('New', 'Mới')
  else if (s.condition === 'used') add('Used', 'Đã sử dụng')
  const district = DISTRICTS.find((x) => x.slug === s.district && x.slug !== 'all')
  if (district) add(district.nameEn.replace(/ \(.*\)$/, ''), district.name.replace(/ \(.*\)$/, ''))
  const province = VN_PROVINCES.find((p) => p.code === s.province)
  if (province) add(province.nameEn, province.name)
  const [min, max] = s.priceRange === 'all' ? ['', ''] : s.priceRange.split('-')
  const money = (n: string, l: 'en' | 'vi') => formatMoneyFull(Number(n), '₫', l)
  if (min && max) add(`${money(min, 'en')} to ${money(max, 'en')}`, `từ ${money(min, 'vi')} đến ${money(max, 'vi')}`)
  else if (max) add(`up to ${money(max, 'en')}`, `đến ${money(max, 'vi')}`)
  else if (min) add(`from ${money(min, 'en')}`, `từ ${money(min, 'vi')}`)
  if (s.sort === 'price-low') add('cheapest first', 'rẻ nhất trước')
  else if (s.sort === 'price-high') add('most expensive first', 'đắt nhất trước')
  else if (s.sort === 'recent') add('newest first', 'mới nhất trước')
  return out
}

/** The longest sentence read. */
export const SENTENCE_MAX = 200
const NO_NAMES: Readonly<Record<string, string>> = {}

/**
 * The view `sentence` asks for, and the wider ones to offer, nearest first, when it is empty: each lets one thing go (the extra
 * words, the bedrooms, the price, the place), and the last is the aisle alone. ⛔ They are offered, never opened unasked.
 * Null: nothing in it to search for.
 */
export function understandSearch(sentence: string, { lang, names = NO_NAMES }: { lang: string; names?: Readonly<Record<string, string>> }): (SearchView & { wider: SearchView[] }) | null {
  const said = sentence.normalize('NFC').replace(/[\p{Cc}\p{Cf}]+/gu, ' ').replace(/\s+/g, ' ').trim().slice(0, SENTENCE_MAX)
  if (!said) return null
  // ⛔ What eno.vn itself does not offer (a visa): the person's own words in the plain search, and no aisle opened for them.
  const r: Reading = EDITION_BANNED.test(said) ? { category: '', subcategory: '', filters: {}, words: searchWords(said) } : read(said, names)
  const view = viewOf(r, lang)
  if (!view) return null
  const less = (keys: string[], words = r.words): Reading => ({ ...r, words, filters: Object.fromEntries(Object.entries(r.filters).filter(([k]) => !keys.includes(k))) })
  const PRICE = ['priceMin', 'priceMax'], PLACE = ['district', 'province', 'workIn'], DETAIL = ['bedrooms', 'aptType', 'furnishing', 'native', 'ageGroup', 'jobtype']
  const looser = [...(r.category ? [less([], '')] : []), less(DETAIL), less(PRICE), less(PLACE), less([...PRICE, ...DETAIL]), ...(r.category ? [less([...PRICE, ...PLACE, ...DETAIL], '')] : [])]
  const seen = new Set([view.href])
  const wider = looser.map((x) => viewOf(x, lang)).filter((v): v is SearchView => !!v && !seen.has(v.href) && !!seen.add(v.href))
  return { ...view, wider }
}

/** Every aisle a rule can open, for the test that keeps them real. */
export const CLUE_AISLES: readonly Aisle[] = [...CLUES.flatMap((c) => (c.buy ? [c.to, c.buy] : [c.to])), ...JOB_AISLES.map(([s]): Aisle => ['jobs', s]), ...NAMED_AISLES]
