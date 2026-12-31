// @vitest-environment node
import { describe, expect, it, vi } from 'vitest'
import type { Answer, Counts, Look, Question, Step, Talk } from './converse'

vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { converse, readingOf } = await import('./converse')
const { buildHistogram } = await import('@/lib/price-histogram')

/* ─── a small market: as many results as the filters leave, in the live site's proportions (read 2026-12-31) ─── */
const COUNTS: Counts = {
  facets: {
    category: { rentals: 5564, electronics: 3273, 'furniture-appliances': 100, vehicles: 55, services: 70, jobs: 41 },
    subcategory: {
      'apartment-rental': 5229, 'house-rental': 121, 'room-rental': 4, 'office-rental': 47, 'motorbike-rental': 80, 'car-rental': 74, 'visa-legal': 14, cleaning: 3, repair: 12, photography: 9, esim: 10,
      'phones-tablets': 1405, 'laptops-pcs': 517, smartwatch: 502, teaching: 38, 'office-admin': 2, english: 61, 'exam-prep': 121, motorbike: 20, car: 50,
    },
    area: { d1: 261, 'thu-duc': 774, d2: 774, d7: 112, 'binh-thanh': 1010, 'go-vap': 1019 }, province: { 'Ha Noi': 46, 'Ho Chi Minh': 5125 }, condition: { new: 29, used: 1376 },
  },
  attr: { bedrooms: { 1: 72, 2: 17, 3: 14 }, rentalPeriod: { daily: 79, monthly: 40 }, workIn: { 'ho-chi-minh-city': 60, 'ha-noi': 40, d7: 20 } },
  prices: buildHistogram([3, 4, 6, 7, 9, 12, 15, 25].map((m) => ({ price: m * 1e6, count: 100 }))),
}
const look = (totals: Record<string, number | null> = {}, counts: Counts | null = COUNTS): Look => ({
  total: async (href) => { for (const [part, n] of Object.entries(totals)) if (href.includes(part)) return n; return 1000 },
  counts: async () => counts,
})
const say = (talk: Talk, a: string | Answer, l = look(), lang = 'en') => converse(talk, typeof a === 'string' ? { text: a } : a, { lang, look: l })
const short = (href: string) => {
  const p = new URL(href, 'https://eno.vn').searchParams
  return [[p.get('category'), p.get('subcategory')].filter(Boolean).join('/'), ...[...p].filter(([k]) => k !== 'category' && k !== 'subcategory').map(([k, v]) => `${k}=${v}`)].filter(Boolean).join(' ')
}
const got = (s: Step) => ('end' in s ? 'END' : s.href === null ? '?' : short(s.href))

const APT = '/?category=rentals&subcategory=apartment-rental', APT_10 = `${APT}&priceMax=10000000`, APT_2 = `${APT}&attr_bedrooms=2`, PHONE = '/?category=electronics&subcategory=phones-tablets', BIKE = '/?category=rentals&subcategory=motorbike-rental'
const A = 'rentals/apartment-rental', P = 'electronics/phones-tablets', B = 'rentals/motorbike-rental'
const CAR = '/?category=vehicles&subcategory=car', C = 'vehicles/car', ENGLISH = '/?category=teachers&subcategory=english', T = 'teachers/english'
/** [the search so far, the question asked, the answer, the search after it] */
const TABLE: [string, Question, string, string][] = [
  // From the review: a district is never a number of rooms or millions, "I want a …" adds, "no" is no word, a refusal is not a wish.
  [APT, 'rooms', 'district 3', `${A} district=d3`], [APT, 'rooms', 'quận 3', `${A} district=d3`], [APT, 'price', 'district 7', `${A} district=d7`], [APT, 'price', 'd7', `${A} district=d7`], [PHONE, 'price', 'quận 7', `${P} district=d7`],
  [APT_10, 'area', 'I want a balcony', `${A} priceMax=10000000 q=balcony`], [APT_10, 'rooms', 'I need a big kitchen', `${A} priceMax=10000000 q=big kitchen`], [APT_10, 'rooms', 'actually two', `${A} priceMax=10000000 attr_bedrooms=2`],
  [PHONE, 'price', 'I want a used one', `${P} condition=used`], [BIKE, 'area', 'I want an automatic', `${B} q=automatic`], [APT_10, 'area', 'actually a guitar', 'q=guitar'], [APT_10, 'area', 'I want a motorbike', B],
  [APT, 'area', 'no', A], [APT, 'area', 'not really', A], [APT, 'area', 'nope', A], [APT, 'area', 'không', A], [APT, 'area', 'thôi được rồi', 'END'],
  [APT, 'rooms', 'two or three', '?'], [APT, 'rooms', 'hai hoặc ba', '?'], [APT, 'rooms', '2 or 3 bedrooms', '?'], [APT, 'rooms', '2 is enough', `${A} attr_bedrooms=2`],
  [PHONE, 'condition', 'not new', `${P} condition=used`], [PHONE, 'condition', 'không cần mới', `${P} condition=used`], [PHONE, 'condition', 'not used', `${P} condition=new`], [PHONE, 'condition', 'new or used', P], [PHONE, 'condition', 'mới hay cũ', P],
  [APT, 'price', 'nothing over 10 million', `${A} priceMax=10000000`], [APT, 'price', 'không trên 10 triệu', `${A} priceMax=10000000`], [APT, 'price', 'ten to fifteen million', `${A} priceMin=10000000 priceMax=15000000`],
  [APT, 'price', 'I can pay 10 million', `${A} priceMax=10000000`], [APT, 'price', 'dưới mười', `${A} priceMax=10000000`], [APT, 'price', 'up to ten', `${A} priceMax=10000000`], [APT, 'price', "I don't know yet", A], [APT, 'price', 'not sure yet', A],
  [BIKE, 'period', 'one day', `${B} attr_rentalPeriod=daily`], [BIKE, 'period', 'một tháng', `${B} attr_rentalPeriod=monthly`], ['/?category=teachers&subcategory=english', 'area', 'at my home', '?'], ['/?type=sell', 'what', 'a new bed', 'furniture-appliances/beds-mattresses condition=new q=bed'],
  // Which area?
  [APT, 'area', 'district 7', `${A} district=d7`], [APT, 'area', 'District 7.', `${A} district=d7`], [APT, 'area', 'seven', `${A} district=d7`], [APT, 'area', '7', `${A} district=d7`], [APT, 'area', 'in district seven please', `${A} district=d7`],
  [APT, 'area', 'maybe D7', `${A} district=d7`], [APT, 'area', 'quận 7', `${A} district=d7`], [APT, 'area', 'Quận bảy nhé', `${A} district=d7`], [APT, 'area', 'ở quận Bình Thạnh ạ', `${A} district=binh-thanh`], [APT, 'area', 'Binh Thanh', `${A} district=binh-thanh`],
  [APT, 'area', 'gò vấp', `${A} district=go-vap`], [APT, 'area', 'Hanoi', `${A} province=01`], [APT, 'area', 'ở Hà Nội', `${A} province=01`], [APT, 'area', 'Thao Dien', `${A} q=Thao Dien`], [APT, 'area', 'Nha Trang', `${A} q=Nha Trang`],
  [APT, 'area', 'any', A], [APT, 'area', 'anywhere', A], [APT, 'area', "it doesn't matter", A], [APT, 'area', "I don't care", A], [APT, 'area', 'sao cũng được', A], [APT, 'area', 'đâu cũng được', A], [APT, 'area', 'không quan trọng', A],
  [APT, 'area', 'district 7 under 10 million', `${A} district=d7 priceMax=10000000`], [APT, 'area', 'quận 7 dưới 10 triệu', `${A} district=d7 priceMax=10000000`], [APT, 'area', '99', '?'],
  [`${APT}&district=d1`, 'price', 'district 3 instead', `${A} district=d3`], [`${APT}&district=d1`, 'price', 'anywhere', A],
  // What is your budget a month?
  [APT, 'price', '10', `${A} priceMax=10000000`], [APT, 'price', 'ten', `${A} priceMax=10000000`], [APT, 'price', 'ten million', `${A} priceMax=10000000`], [APT, 'price', 'under 10 million', `${A} priceMax=10000000`], [APT, 'price', 'about 10 million', `${A} priceMax=10000000`],
  [APT, 'price', 'under 10', `${A} priceMax=10000000`], [APT, 'price', '10 to 15', `${A} priceMin=10000000 priceMax=15000000`], [APT, 'price', '10-15 million', `${A} priceMin=10000000 priceMax=15000000`], [APT, 'price', 'dưới 10 triệu', `${A} priceMax=10000000`],
  [APT, 'price', 'mười triệu', `${A} priceMax=10000000`], [APT, 'price', 'khoảng 5 triệu rưỡi', `${A} priceMax=5500000`], [APT, 'price', '5tr5', `${A} priceMax=5500000`], [APT, 'price', 'từ 5 đến 8 triệu', `${A} priceMin=5000000 priceMax=8000000`], [APT, 'price', 'trên 20', `${A} priceMin=20000000`],
  [APT, 'price', 'cheap', `${A} sort=price-low`], [APT, 'price', 'giá nào cũng được', A], [APT, 'price', 'no limit', A], [APT, 'price', '5000', '?'],
  [APT_10, 'rooms', 'cheaper', `${A} priceMax=7500000`], [APT_10, 'rooms', 'something cheaper', `${A} priceMax=7500000`], [APT_10, 'rooms', 'rẻ hơn', `${A} priceMax=7500000`], [APT_10, 'rooms', 'đắt quá', `${A} priceMax=7500000`], [APT, 'area', 'cheaper', `${A} sort=price-low`],
  [APT_10, 'rooms', 'more expensive', `${A} priceMin=10000000`], [APT_10, 'rooms', 'any price', A], [APT_10, 'rooms', 'under 8 million', `${A} priceMax=8000000`],
  // How many bedrooms?
  [APT, 'rooms', 'two bedrooms', `${A} attr_bedrooms=2`], [APT, 'rooms', 'two', `${A} attr_bedrooms=2`], [APT, 'rooms', '2', `${A} attr_bedrooms=2`], [APT, 'rooms', 'hai phòng', `${A} attr_bedrooms=2`], [APT, 'rooms', '3 phòng ngủ', `${A} attr_bedrooms=3`], [APT, 'rooms', 'hai', `${A} attr_bedrooms=2`],
  [APT, 'rooms', 'a studio', `${A} attr_aptType=studio`], [APT, 'rooms', 'nine', '?'], [APT_2, 'price', 'a bigger one', `${A} attr_bedrooms=3`], [APT_2, 'price', 'rộng hơn', `${A} attr_bedrooms=3`], [APT_2, 'price', 'smaller', `${A} attr_bedrooms=1`],
  // Which kind? What exactly?
  ['/?category=rentals', 'kind', 'an apartment', A], ['/?category=rentals', 'kind', 'căn hộ', A], ['/?category=rentals', 'kind', 'a motorbike', B], ['/?category=rentals', 'kind', 'xe máy', B], ['/?category=rentals', 'kind', 'house in district 2', 'rentals/house-rental district=d2'], ['/?category=rentals&district=d7', 'kind', 'căn hộ', `${A} district=d7`],
  ['/?category=services', 'kind', 'cleaning', 'services/cleaning'], ['/?category=services', 'kind', 'sửa chữa', 'services/repair'], ['/?category=services', 'kind', 'someone to fix my fridge', 'services/repair q=fridge'], ['/?category=jobs', 'kind', 'teaching', 'jobs/teaching'], ['/?type=sell', 'what', 'a phone', P], ['/?type=sell', 'what', 'iphone 15', `${P} q=iphone 15`],
  ['/?type=sell', 'what', 'điện thoại', P], ['/?type=sell', 'what', 'electronics', 'electronics'], ['/?type=sell', 'what', 'đồ điện tử', 'electronics'], ['/?type=sell', 'what', 'a guitar', 'type=sell q=guitar'],
  // New or used? What is your budget?
  [PHONE, 'condition', 'used', `${P} condition=used`], [PHONE, 'condition', 'second hand is fine', `${P} condition=used`], [PHONE, 'condition', 'cũ', `${P} condition=used`], [PHONE, 'condition', 'new', `${P} condition=new`], [PHONE, 'condition', 'đồ mới', `${P} condition=new`], [PHONE, 'condition', 'either', P], [PHONE, 'condition', 'cả hai', P],
  [PHONE, 'price', '5', `${P} priceMax=5000000`], [PHONE, 'price', '500', `${P} priceMax=500000`], [PHONE, 'price', 'used', `${P} condition=used`],
  // ⛔ A car's hundreds of millions are not thousands.
  [CAR, 'price', '500 million', `${C} priceMax=500000000`], [CAR, 'price', 'about 500 million', `${C} priceMax=500000000`], [CAR, 'price', '500 triệu', `${C} priceMax=500000000`], [CAR, 'price', '900 triệu', `${C} priceMax=900000000`],
  [CAR, 'price', '100 million', `${C} priceMax=100000000`], [CAR, 'price', '500', `${C} priceMax=500000000`], [CAR, 'price', 'under 500', `${C} priceMax=500000000`], [CAR, 'price', '300 to 500 million', `${C} priceMin=300000000 priceMax=500000000`],
  [CAR, 'price', '300 đến 500 triệu', `${C} priceMin=300000000 priceMax=500000000`], [CAR, 'price', 'under 1 billion', `${C} priceMax=1000000000`], [CAR, 'price', '1 tỷ', `${C} priceMax=1000000000`], [PHONE, 'price', '100 to 200 million', `${P} priceMin=100000000 priceMax=200000000`],
  // A teacher's area is where they teach, however it is said.
  [ENGLISH, 'area', 'district 7', `${T} attr_workIn=d7`], [ENGLISH, 'area', '7', `${T} attr_workIn=d7`], [ENGLISH, 'area', 'seven', `${T} attr_workIn=d7`], [ENGLISH, 'area', 'bảy', `${T} attr_workIn=d7`], [ENGLISH, 'area', 'Bình Thạnh', `${T} attr_workIn=binh-thanh`],
  // By the day or by the month?
  [BIKE, 'period', 'by the month', `${B} attr_rentalPeriod=monthly`], [BIKE, 'period', 'theo ngày', `${B} attr_rentalPeriod=daily`], [BIKE, 'period', 'monthly please', `${B} attr_rentalPeriod=monthly`],
  [BIKE, 'period', 'monthly in district 7 under 2 million', `${B} district=d7 priceMax=2000000 attr_rentalPeriod=monthly`], [BIKE, 'period', 'theo tháng ở quận 7', `${B} district=d7 attr_rentalPeriod=monthly`], [BIKE, 'period', 'by the month please', `${B} attr_rentalPeriod=monthly`],
  [APT_10, 'area', 'something cheaper in Binh Thanh', `${A} district=binh-thanh priceMax=7500000`], [APT, 'area', 'rẻ hơn ở quận Bình Thạnh', `${A} district=binh-thanh sort=price-low`],
  // Some sixty characters of Thai are 520 in the address: what was said before stays.
  [`${APT}&district=d7&priceMax=10000000&q=${encodeURIComponent('ก'.repeat(58))}`, 'rooms', '2', `${A} district=d7 priceMax=10000000 attr_bedrooms=2 q=${'ก'.repeat(58)}`],
  // "less than" is a number's, "too expensive" lowers a floor, an age is no condition.
  [APT, 'price', 'less than ten', `${A} priceMax=10000000`], [APT, 'price', 'less than ten million', `${A} priceMax=10000000`], [APT, 'price', 'cheaper than ten', `${A} priceMax=10000000`], [APT, 'price', 'thấp hơn mười', `${A} priceMax=10000000`], [APT, 'price', 'less than 10', `${A} priceMax=10000000`],
  [`${APT}&priceMin=20000000`, 'rooms', 'too expensive', `${A} priceMax=20000000`], [APT, 'area', 'dạ không ạ', A],
  ['/?type=sell', 'what', 'toys for 2 year old', 'baby-kids/toys q=2 year old'],
  // Not every "higher" and "less" is a price; a number of days is no search word.
  [APT_10, 'rooms', 'a higher floor', '?'], [APT_10, 'area', 'somewhere less noisy', `${A} priceMax=10000000 q=less noisy`], [APT_10, 'rooms', 'a lower floor', '?'], [APT_10, 'rooms', 'something less expensive', `${A} priceMax=7500000`], [APT_10, 'rooms', 'a cheaper one', `${A} priceMax=7500000`],
  [BIKE, 'period', '3 days', `${B} attr_rentalPeriod=daily`], [BIKE, 'period', 'for two weeks', `${B} attr_rentalPeriod=weekly`], [BIKE, 'period', 'ba ngày', `${B} attr_rentalPeriod=daily`], [BIKE, 'period', 'less than a month', `${B} attr_rentalPeriod=monthly`],
  [PHONE, 'area', 'tôi muốn thuê máy chiếu', 'type=rent q=máy chiếu'], [APT_10, 'area', 'thay vào đó xe máy', B],
  // The other languages it speaks.
  ...['상관없어요', 'どこでもいいです。', '都可以', 'peu importe', 'неважно', 'อะไรก็ได้', 'कहीं भी', 'tak kisah', '아니요'].map((w): [string, Question, string, string] => [APT, 'area', w, A]),
  ...['그만해요', 'もういいです', '够了', "C'est tout, merci.".slice(0, 10), 'хватит', 'พอแล้วค่ะ', 'बस', 'cukup'].map((w): [string, Question, string, string] => [APT, 'area', w, 'END']),
  [APT, 'area', '강아지', '?'], [APT, 'wider', '산책', '?'],
  // A thousand's mark is no half.
  [PHONE, 'price', '500.000', `${P} priceMax=500000`], [PHONE, 'price', '500,000', `${P} priceMax=500000`], [PHONE, 'price', 'under 800,000', `${P} priceMax=800000`], [PHONE, 'price', '2,5', `${P} priceMax=2500000`], [PHONE, 'price', '200.000 đến 500.000', `${P} priceMin=200000 priceMax=500000`], [PHONE, 'price', '1.500.000', `${P} priceMax=1500000`], [PHONE, 'price', '50.000', `${P} priceMax=50000`],
  // A brand is no condition.
  ['/?type=sell', 'what', 'New Balance shoes', 'fashion-beauty/shoes q=New Balance'], ['/?type=sell', 'what', 'Old Navy jacket', 'type=sell q=Old Navy jacket'],
  // A new wish starts afresh.
  [APT_10, 'rooms', 'actually a motorbike', B], [APT_10, 'rooms', 'xe máy', B], [APT_10, 'rooms', "no, I'm looking for a sofa", 'furniture-appliances/sofa-seating q=sofa'], [APT_10, 'rooms', 'tôi muốn mua laptop', 'electronics/laptops-pcs q=laptop'], [APT_10, 'rooms', 'a house instead', 'rentals/house-rental priceMax=10000000'], [PHONE, 'price', 'I need a cleaner', 'services/cleaning'],
  // It adds.
  [APT, 'price', 'with a pool', `${A} q=pool`], [APT, 'price', 'có ban công', `${A} q=ban công`],
  // Done, or not understood.
  [APT, 'area', 'stop', 'END'], [APT, 'price', "that's all", 'END'], [APT, 'rooms', 'No, thanks.', 'END'], [APT, 'area', 'thôi', 'END'], [APT, 'area', 'đủ rồi', 'END'], [APT, 'price', 'vậy là đủ nhé', 'END'], [APT, 'price', 'cảm ơn bạn', 'END'], [APT, 'wider', 'no', 'END'],
  [APT, 'price', 'the weather is lovely today over there', '?'], [APT, 'rooms', 'hmm', '?'], [APT, 'price', '...', '?'],
]

describe('an answer, in the context of its question', () => {
  it.each(TABLE)('%s · %s · “%s”', async (href, asking, text, want) => { expect(got(await say({ href, asked: [], asking }, text))).toBe(want) })
  it('eighty answers or more', () => expect(TABLE.length).toBeGreaterThanOrEqual(80))
  it('“a bigger one” with no number of rooms yet: asks how many', async () => {
    const s = await say({ href: APT, asked: ['rooms'], asking: 'price' }, 'a bigger one')
    expect(s).toMatchObject({ talk: { asking: 'rooms' }, ask: { line: 'ask-rooms' } })
  })
})

/* ─── ten whole conversations: what is said, the search after it, and the question that follows ─── */
type Turn = [answer: string | Answer, search: string, question: string | null]
const run = async (turns: Turn[], l = look(), lang = 'en') => {
  let talk: Talk = {}
  for (const [a, search, question] of turns) {
    const s = await say(talk, a, l, lang)
    const at = typeof a === 'string' ? a : JSON.stringify(a)
    expect(got(s), at).toBe(search)
    if ('end' in s) return
    if (s.href !== null) expect(s.ask?.line ?? null, at).toBe(question)
    talk = s.talk
  }
}
describe('whole conversations', () => {
  it('1 · Rentals, all by taps', () => run([
    [{ pick: 'category=rentals' }, 'rentals', 'ask-kind'], [{ pick: 'subcategory=apartment-rental' }, A, 'ask-area'], [{ pick: 'district=binh-thanh' }, `${A} district=binh-thanh`, 'ask-month'],
    [{ pick: 'price=5000000-10000000' }, `${A} district=binh-thanh priceMin=5000000 priceMax=10000000`, 'ask-rooms'], [{ pick: 'bedrooms=2' }, `${A} district=binh-thanh priceMin=5000000 priceMax=10000000 attr_bedrooms=2`, null],
  ]))
  it('2 · the same by voice, in Vietnamese', () => run([
    ['tôi muốn thuê căn hộ', A, 'ask-area'], ['quận 7', `${A} district=d7`, 'ask-month'], ['dưới 10 triệu', `${A} district=d7 priceMax=10000000`, 'ask-rooms'], ['hai phòng', `${A} district=d7 priceMax=10000000 attr_bedrooms=2`, null], ['đủ rồi', 'END', null],
  ], look(), 'vi'))
  it('3 · what was said first is not asked again', () => run([
    ['2 bedroom apartment in district 7 under 15 million', `${A} district=d7 priceMax=15000000 attr_bedrooms=2`, null], ['cheaper', `${A} district=d7 priceMax=11000000 attr_bedrooms=2`, null],
  ]))
  it('4 · nothing matters: each question once, then none', () => run([
    ['apartment', A, 'ask-area'], ['anywhere', A, 'ask-month'], ['any', A, 'ask-rooms'], ["doesn't matter", A, null],
  ]))
  it('5 · Products, then what, budget, condition', () => run([
    [{ pick: 'type=sell' }, 'type=sell', 'ask-what'], [{ pick: 'category=electronics' }, 'electronics', 'ask-kind'], ['phones', P, 'ask-budget'], ['5 million', `${P} priceMax=5000000`, 'ask-condition'], [{ pick: 'condition=used' }, `${P} condition=used priceMax=5000000`, null],
  ]))
  it('6 · a motorbike to rent', () => run([
    ['thuê xe máy', B, 'ask-area'], ['quận 1', `${B} district=d1`, 'ask-period'], ['theo tháng', `${B} district=d1 attr_rentalPeriod=monthly`, null],
  ], look(), 'vi'))
  it('7 · a change of mind starts afresh, with its own questions', () => run([
    ['apartment in district 7', `${A} district=d7`, 'ask-month'], ['actually a motorbike', B, 'ask-area'], ['district 2', `${B} district=d2`, 'ask-period'],
  ]))
  it('8 · nothing found: the area first, and “yes” takes it', () => run([
    ['apartment in district 7 under 3 million', `${A} district=d7 priceMax=3000000`, 'ask-wider'], ['yes', `${A} priceMax=3000000`, 'ask-rooms'],
  ], look({ 'district=d7&priceMax': 0 })))
  it('9 · a service, not understood once, then ended', () => run([
    [{ pick: 'category=services' }, 'services', 'ask-service'], ['blah blah blah blah blah blah', '?', null], ['cleaning', 'services/cleaning', 'ask-area'], [{ pick: 'end' }, 'END', null],
  ]))
  it('10 · teachers: where they teach', () => run([
    ['english teacher', 'teachers/english', 'ask-area'], [{ pick: 'workIn=d7' }, 'teachers/english attr_workIn=d7', null],
  ]))
})

describe('the question', () => {
  const ask = async (href: string, l = look(), asked: Question[] = []) => { const s = await say({ href, asked, asking: 'wider' }, 'any price', l); if ('end' in s || s.href === null) throw new Error('no step'); return s }
  it('none where five or fewer are left, where the count is not known, or after four', async () => {
    for (const n of [5, 1, null]) expect((await ask(APT, look({ apartment: n }))).ask).toBeNull()
    expect((await ask(APT, look(), ['kind', 'area', 'rooms', 'condition'])).ask).toBeNull()
    expect((await ask(APT, look({}, null))).ask).toBeNull()
  })
  it('⛔ only answers that have results, five at most, and only while they split', async () => {
    const areas = (await say({ href: APT, asked: [], asking: 'price' }, 'any'))
    expect(areas).toMatchObject({ ask: { line: 'ask-area', options: [{ pick: 'district=go-vap', en: 'Go Vap', vi: 'Gò Vấp' }, { pick: 'district=binh-thanh' }, { pick: 'district=thu-duc' }, { pick: 'district=d1' }, { pick: 'district=d7' }] } })
    const same: Counts = { ...COUNTS, facets: { ...COUNTS.facets, area: { d7: 1000 }, province: {} }, attr: {}, prices: null }
    expect((await say({ href: APT, asked: [], asking: 'price' }, 'any', look({}, same)))).toMatchObject({ ask: null })
  })
  it('⛔ no hidden aisle among the services', async () => {
    const s = await say({}, { pick: 'category=services' })
    expect(JSON.stringify(s)).not.toMatch(/visa/i)
    expect(s).toMatchObject({ ask: { options: [{ pick: 'subcategory=repair' }, { pick: 'subcategory=esim' }, { pick: 'subcategory=photography' }, { pick: 'subcategory=cleaning' }] } })
  })
  it('prices are cut where this view\'s own prices lie; a home\'s are the site\'s buttons', async () => {
    const s = await say({ href: PHONE, asked: ['kind'], asking: 'kind' }, 'any')
    if ('end' in s || s.href === null) throw new Error('no step')
    expect(s.ask!.line).toBe('ask-budget')
    expect(s.ask!.options).toHaveLength(3)
    expect(s.ask!.options[0]).toMatchObject({ pick: expect.stringMatching(/^price=-\d+$/), en: expect.stringMatching(/^Under \d+M$/), vi: expect.stringMatching(/^Dưới \d+ tr$/), max: expect.any(Number) })
    const home = await say({ href: APT, asked: ['area'], asking: 'area' }, 'any')
    expect(home).toMatchObject({ ask: { line: 'ask-month', options: [{ en: 'Under 5M', vi: 'Dưới 5 tr', max: 5e6 }, { en: '5M–10M', min: 5e6, max: 1e7 }, { en: '10M–20M' }, { en: 'Over 20M', vi: 'Trên 20 tr', pick: 'price=20000000-' }] } })
  })
  it('with search words each answer is counted itself: one that finds nothing is not offered', async () => {
    const s = await say({ href: `${PHONE}&q=iphone+15`, asked: ['price', 'condition'], asking: 'price' }, 'any', look({ 'district=go-vap': 0, 'district=d1': 40 }))
    expect(JSON.stringify(s)).not.toContain('go-vap')
    expect(s).toMatchObject({ ask: { line: 'ask-area' } })
  })
  it('"Doesn\'t matter" by a tap: the next question, never the same one again', async () => {
    const one = await say({ href: APT }, { pick: 'district=d7' }) as { talk: Talk }
    expect(one).toMatchObject({ ask: { line: 'ask-month' } })
    expect(await say(one.talk, { pick: 'any' })).toMatchObject({ ask: { line: 'ask-rooms' }, talk: { asked: ['area', 'price'] } })
  })
  it('nothing found and nothing helps: no question', async () => {
    expect(await say({}, 'apartment in district 7', look({ apartment: 0 }))).toMatchObject({ total: 0, ask: null })
  })
})

it('⛔ the state is the caller\'s: nothing in it is opened as given, nor an unknown quick answer taken', async () => {
  for (const href of ['//evil.example/?q=x', 'https://evil.example/?category=rentals', 'javascript:alert(1)', '/admin?category=rentals', '/?category=visa&subcategory=visa-legal', `/?q=${'x'.repeat(1_300)}`]) expect(readingOf(href), href).toMatchObject({ category: '', filters: {} })
  expect(readingOf('/?category=services&subcategory=visa-legal').subcategory).toBe('')
  expect(readingOf('/?category=rentals&district=nowhere&priceMax=1e9&attr_evil=1&sort=x&province=zz').filters).toEqual({})
  for (const pick of ['', 'x', 'district=nowhere', 'category=visa', 'subcategory=visa-legal', 'price=-', 'price=1;drop-2', 'bedrooms=99', 'wide=x', '__proto__=1', 'category=constructor']) expect(await say({ href: APT, asking: 'area' }, { pick }), pick).toMatchObject({ href: null })
  const s = await say({ href: APT, asking: 'area' }, 'visa extension')
  expect(s).toMatchObject({ said: [] })
})
it('no answer runs away', async () => {
  const t = performance.now()
  for (const text of ['um '.repeat(66), 'a '.repeat(100), 'không '.repeat(33), 'any '.repeat(50), '7 '.repeat(100), 'please '.repeat(28), 'bigger '.repeat(28), ', '.repeat(100), '1.'.repeat(100)]) for (const asking of ['area', 'price', 'rooms', 'kind'] as const) await say({ href: APT, asking }, text)
  expect(performance.now() - t).toBeLessThan(2_500)
})
it('"Shall I look wider?": a polite yes is a yes, a polite no the end', async () => {
  const none = look({ 'priceMax=1000000': 0 }), talk: Talk = { href: `${APT}&district=d7&priceMax=1000000`, asked: [], asking: 'wider' }
  for (const yes of ['yes', 'Yes, please.', 'ok sure', 'có ạ', 'vâng ạ', 'dạ được', "it doesn't matter", 'sao cũng được']) { const s = await say(talk, yes, none); expect(got(s), yes).not.toMatch(/\?|END|priceMax=1000000(?!0)/) }
  for (const no of ['no', 'No, thanks.', 'dạ không', 'không ạ']) expect(got(await say(talk, no, none)), no).toBe('END')
})
it('nothing asked any more: a name is something else, "with …" adds, and an area said by its name is not asked for twice', async () => {
  const done: Talk = { href: `${APT}&district=d7`, asked: ['area', 'price', 'rooms'], asking: null }
  expect(got(await say(done, 'a guitar'))).toBe('q=guitar')
  expect(got(await say(done, 'with a balcony'))).toBe(`${A} district=d7 q=balcony`)
  expect(got(await say(done, 'under 10 million'))).toBe(`${A} district=d7 priceMax=10000000`)
  const s = await say({ href: APT, asked: [], asking: 'area' }, 'Thao Dien')
  expect('talk' in s && s.talk.asked).toEqual(['area'])
  expect('ask' in s && s.ask?.line).not.toBe('ask-area')
})
it('⛔ asks nothing on about what eno.vn does not offer', async () => {
  for (const words of ['visa extension', 'gia hạn visa']) expect(await say({}, words), words).toMatchObject({ said: [], ask: null, talk: { asking: null } })
})
it('"Shall I look wider?" in the other languages it speaks', async () => {
  const none = look({ 'priceMax=1000000': 0 }), talk: Talk = { href: `${APT}&district=d7&priceMax=1000000`, asked: [], asking: 'wider' }
  for (const yes of ['네', 'はい、お願いします', '好的', 'Oui.', 'да', 'ได้ค่ะ', 'जी हाँ', 'boleh']) expect(got(await say(talk, yes, none)), yes).not.toMatch(/\?|END|priceMax=1000000(?!0)/)
  for (const no of ['아니요', 'いいえ', '不用', 'non', 'нет', 'ไม่ครับ', 'नहीं', 'tidak']) expect(got(await say(talk, no, none)), no).toBe('END')
})
it('a slow question never holds back what was found', async () => {
  const from = Date.now()
  const s = await converse({}, { text: 'apartment' }, { lang: 'en', look: { total: async () => 50, counts: () => new Promise(() => {}) } })
  expect(s).toMatchObject({ href: APT, total: 50, ask: null })
  expect(Date.now() - from).toBeLessThan(4_000)
})
it('motorbikes in "Hochimin City" after District 1, half misheard: the city, and not the noise (owner, 2026-12-31)', async () => {
  const d1: Talk = { href: `${BIKE}&district=d1`, asked: ['area'], asking: null }
  for (const text of ['As youre inside Hochimin City', 'motorbikes in Hochimin City', 'look for motorbikes in Ho Chi Min', 'um you are in Saigon', 'ở thành phố Hồ Chí Minh nhé']) {
    const s = await say(d1, text, look({ 'q=': 0 }))
    expect(got(s), text).toBe(`${B} province=79`)
    expect('total' in s && s.total, text).toBe(1000)
  }
  expect(got(await say({ href: `${BIKE}&district=d1&q=Vespa`, asked: ['area'], asking: null }, 'um you are in Hanoi', look()))).toBe(`${B} province=01 q=Vespa`)
  // What was meant and is not there is still said: nothing else was named.
  expect(await say(d1, 'with a sidecar', look({ 'q=': 0 }))).toMatchObject({ total: 0 })
})
it('a motorbike, neither to buy nor to rent: the shelf that has them', async () => {
  const few = look({ 'category=vehicles': 1 })
  expect(got(await say({}, 'motorbikes in Ho Chi Minh City', few))).toBe(`${B} province=79`)
  expect(got(await say({}, 'buy a motorbike in Ho Chi Minh City', few))).toBe('vehicles/motorbike province=79')
  expect(got(await say({}, 'motorbikes in Ho Chi Minh City'))).toBe('vehicles/motorbike province=79')
})
it('⛔ the noise is let go only beside a place of this answer, never for a banned word, a wish of its own or a new one', async () => {
  const none = look({ 'q=': 0 })
  expect(await say({}, 'apartment in district 7 with visa service', none)).toMatchObject({ total: 0, ask: null })
  expect(await say({ href: `${APT}&district=d1`, asked: [], asking: null }, 'motorbikes with a sidecar', none)).toMatchObject({ total: 0 })
  const few = look({ 'category=vehicles': 1 })
  for (const buy of ['Any motorbikes in Ho Chi Minh City for sale?', 'motorbikes in Ho Chi Minh City up to 20 million', 'bán xe máy ở Hồ Chí Minh.']) expect(got(await say({}, buy, few)), buy).toContain('vehicles/motorbike')
  expect(got(await say({ href: `${APT}&district=d1`, asked: [], asking: null }, 'actually a car in Hanoi', few))).not.toContain('d1')
})
it('⛔ a wish nobody has is not dropped as noise; a slow second count keeps the first', async () => {
  const none = look({ 'q=': 0 })
  for (const wish of ['apartment in district 7 with a swimming pool', 'motorbike with a sidecar in Hanoi', 'swimming pool apartment in district 7', 'pet friendly apartment in district 7', 'căn hộ hồ bơi quận 7', 'motorbike Vespa in Hanoi', 'mèo cái ở quận 7']) expect(await say({}, wish, none), wish).toMatchObject({ total: 0 })
  const few = look({ 'category=vehicles': 1 })
  for (const buy of ['pre-owned motorbike in Hanoi', 'motorbike Vespa in Hanoi']) expect(got(await say({}, buy, few)), buy).toContain('vehicles/')
  // The rentals' count comes late: the first one stands.
  const slow: Look = { total: (href) => (href.includes('category=vehicles') ? Promise.resolve(1) : new Promise((done) => { setTimeout(() => done(50), 1_200) })), counts: async () => null }
  expect(got(await say({}, 'motorbikes in Ho Chi Minh City', slow))).toBe('vehicles/motorbike province=79')
})
it('said twice, the same misheard place is no search word either; "Kia" is a name', async () => {
  const none = look({ 'q=': 0 })
  const first = await say({ href: `${BIKE}&district=d1`, asked: ['area'], asking: null }, 'As youre inside Hochimin City', none)
  expect(got(await say((first as { talk: Talk }).talk, 'As youre inside Hochimin City', none))).toBe(`${B} province=79`)
  expect(got(await say({}, 'Kia car in Hanoi'))).toMatch(/Kia/i)
})
