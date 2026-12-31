// @vitest-environment node
import { describe, expect, it, vi } from 'vitest'

vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
const { CLUE_AISLES, understandSearch } = await import('./understand')
const { isConciergeCategory } = await import('./categories')
const { subcategoriesFor, CATEGORY_BY_SLUG } = await import('@/lib/taxonomy')

/** The address in short: category/subcategory, then every other parameter in the order it came. */
const short = (text: string, lang = 'en', names?: Record<string, string>) => {
  const u = understandSearch(text, { lang, names })
  if (!u) return null
  const p = new URL(u.href, 'https://eno.vn').searchParams
  const aisle = [p.get('category'), p.get('subcategory')].filter(Boolean).join('/')
  return [aisle, ...[...p].filter(([k]) => k !== 'category' && k !== 'subcategory').map(([k, v]) => `${k}=${v}`)].filter(Boolean).join(' ')
}

const APT = 'rentals/apartment-rental'
const TABLE: [string, string][] = [
  // From the release's reviews: a price not to be passed, a home refused with its place, "outside" and "deposit" that refuse nothing.
  ['apartment without paying more than 10 million in district 7', `${APT} district=d7 priceMax=10000000`],
  ['I want a house, no apartments in district 1', 'rentals/house-rental'],
  ['căn hộ, không cần phòng ở quận 7', APT],
  ['house with outside space in district 7 under 20 million', 'rentals/house-rental district=d7 priceMax=20000000 q=outside space'],
  ['apartment outside district 1 under 9 million', `${APT} priceMax=9000000`],
  ['no deposit apartment in district 7', `${APT} district=d7`],
  ['no smoking room under 4 million', 'rentals/room-rental priceMax=4000000'],
  // The owner's own four.
  ['cheap apartment in district 1', `${APT} district=d1 sort=price-low`],
  ['thuê xe máy ở quận 7', 'rentals/motorbike-rental district=d7'],
  ['iphone 15 under 10 million', 'electronics/phones-tablets priceMax=10000000 q=iphone 15'],
  ['someone to clean my house', 'services/cleaning'],
  // Homes.
  ["I'm looking for a two bedroom apartment in Thao Dien under twenty five million", `${APT} priceMax=25000000 attr_bedrooms=2 q=Thao Dien`],
  ['2 bedroom apartment in D7 with a pool under 15 million a month', `${APT} district=d7 priceMax=15000000 attr_bedrooms=2 q=pool`],
  ['căn hộ 2 phòng ngủ quận Bình Thạnh dưới 15 triệu', `${APT} district=binh-thanh priceMax=15000000 attr_bedrooms=2`],
  ['căn hộ hai phòng ngủ quận bảy dưới mười lăm triệu', `${APT} district=d7 priceMax=15000000 attr_bedrooms=2`],
  ['can ho 2 phong ngu quan 2 duoi 20 trieu', `${APT} district=d2 priceMax=20000000 attr_bedrooms=2`],
  ['phòng trọ quận 7 dưới 4 triệu', 'rentals/room-rental district=d7 priceMax=4000000'],
  ['cần thuê phòng trọ giá rẻ ở Gò Vấp', 'rentals/room-rental district=go-vap sort=price-low'],
  ['room for rent around 5 million', 'rentals/room-rental priceMin=4000000 priceMax=6000000'],
  ['from 5 to 8 million room in district 10', 'rentals/room-rental district=d10 priceMin=5000000 priceMax=8000000'],
  ['apartment 10-15 million', `${APT} priceMin=10000000 priceMax=15000000`],
  ['nhà nguyên căn cho thuê quận Tân Bình từ 10 đến 20 triệu', 'rentals/house-rental district=tan-binh priceMin=10000000 priceMax=20000000'],
  ['studio near district 3', `${APT} district=d3 attr_aptType=studio`],
  ['furnished studio in Binh Thanh', `${APT} district=binh-thanh attr_aptType=studio attr_furnishing=fully`],
  ['villa for rent with pool in district 2', 'rentals/house-rental district=d2 q=villa pool'],
  ['apartment with washing machine in district 4', `${APT} district=d4 q=washing machine`],
  ['nhà có máy lạnh quận 10', 'rentals/house-rental district=d10 q=máy lạnh'],
  ['apartment in Da Nang', `${APT} province=48`],
  ['căn hộ ở Hà Nội', `${APT} province=01`],
  ['apartment in Nha Trang', `${APT} q=Nha Trang`],
  ['hotel in da lat', 'rentals/hotel-short-stay q=da lat'],
  ['serviced apartment district 3', 'rentals/homestay-serviced district=d3'],
  ['office for rent in district 1', 'rentals/office-rental district=d1'],
  ['mặt bằng kinh doanh quận 3 dưới 30 triệu', 'rentals/office-rental district=d3 priceMax=30000000'],
  ['pet friendly apartment', `${APT} q=pet friendly`],
  ['at least 3 bedrooms', 'rentals q=3 bedrooms'],
  // Bought, and the site links no shelf of homes for sale: the words, for sale, everywhere.
  ['house for sale in Thu Duc under 5 billion', 'type=sell district=thu-duc priceMax=5000000000 q=house'],
  ['nhà quận 9 3 tỷ', 'type=sell district=d9 priceMax=3000000000 q=nhà'],
  // Vehicles.
  ['thue xe may quan 7', 'rentals/motorbike-rental district=d7'],
  ['motorbike rental in Hanoi', 'rentals/motorbike-rental province=01'],
  ['bike for rent', 'rentals/motorbike-rental'],
  ['motorbike under 10 million', 'vehicles/motorbike priceMax=10000000'],
  ['xe máy cũ giá rẻ', 'vehicles/motorbike sort=price-low q=cũ'],
  ['honda vision 2022 dưới 30 triệu', 'vehicles/motorbike priceMax=30000000 q=honda vision 2022'],
  ['thuê ô tô tự lái đà nẵng', 'rentals/car-rental province=48'],
  ['cheapest e-bike', 'vehicles/ebike-scooter sort=price-low'],
  ['thuê xe đạp ở Hội An', 'rentals/bicycle-rental q=Hội An'],
  // Things.
  ['used macbook pro', 'electronics/laptops-pcs q=used macbook pro'],
  ['iphone 13 pro max 10 million', 'electronics/phones-tablets priceMax=10000000 q=iphone 13 pro max'],
  ['iphone case', 'electronics/phone-cases q=iphone'],
  ['ốp lưng iphone 15', 'electronics/phone-cases q=iphone 15'],
  ['máy tính bảng', 'electronics/phones-tablets q=máy tính bảng'],
  ['tủ lạnh dưới 3 triệu', 'furniture-appliances/white-goods priceMax=3000000 q=tủ lạnh'],
  ['sofa in district 2', 'furniture-appliances/sofa-seating district=d2 q=sofa'],
  ['office chair', 'furniture-appliances/sofa-seating q=office chair'],
  ['bàn làm việc giá rẻ', 'furniture-appliances/tables-desks sort=price-low q=bàn làm việc'],
  ['free furniture', 'furniture-appliances type=free'],
  ['cleaning supplies', 'furniture-appliances/household-supplies'],
  ['giày cho bé', 'baby-kids/kids-shoes'],
  // Services: what is to be done, over the thing it is done to.
  ['sửa máy lạnh quận 7', 'services/repair district=d7 q=máy lạnh'],
  ['someone to fix my air conditioner in district 7', 'services/repair district=d7 q=air conditioner'],
  ['dịch vụ chuyển nhà', 'services/moving-delivery'],
  ['nanny in thao dien', 'services/childcare q=thao dien'],
  ['airport pickup', 'services/airport-transfer'],
  ['learn vietnamese', 'services/language-lessons'],
  ['yoga teacher', 'services/fitness-pt q=yoga'],
  // Teachers and work.
  ['english teacher for my kids in district 7', 'teachers/english attr_workIn=d7 attr_ageGroup=kids'],
  ['native English teacher', 'teachers/english attr_native=native'],
  ['gia sư tiếng anh quận 1', 'teachers/english attr_workIn=d1'],
  ['math tutor', 'teachers/subjects q=math'],
  ['teaching job in Hanoi', 'jobs/teaching province=01'],
  ['việc làm part time quận 1', 'jobs district=d1 attr_jobtype=parttime'],
  ['barista job in district 1', 'jobs/hospitality district=d1 q=barista'],
  ['tìm việc kế toán', 'jobs/office-admin q=kế toán'],
  // One word, or a shelf.
  ['a rental', 'rentals'],
  ['a service', 'services'],
  ['something to buy', 'type=sell'],
  ['quận bảy', 'district=d7'],
  // ⛔ What is NOT wanted sets no filter; the rest of the sentence still does.
  ['apartment not in district 1', APT],
  ['căn hộ trừ quận 1 dưới 10 triệu', `${APT} priceMax=10000000`],
  ['tôi không muốn thuê, tôi muốn mua căn hộ', 'type=sell q=căn hộ'],
  ['not for rent, house for sale', 'type=sell q=house'],
  ["I don't want a studio, I want a house in district 2", 'rentals/house-rental district=d2'],
  ['partly furnished apartment', APT],
  ['non native english teacher', 'teachers/english'],
  ['not cheap apartment', APT],
  ['room not more than 4 million', 'rentals/room-rental priceMax=4000000'],
  ['cho thuê phòng không chung chủ', 'rentals/room-rental q=không chung chủ'],
  // ⛔ …and only its own thing goes: the place, the price and the rooms after it stay.
  ['Apartment without furniture in district 7 under 10 million', `${APT} district=d7 priceMax=10000000`],
  ['Căn hộ không cần cọc quận 7 dưới 10 triệu', `${APT} district=d7 priceMax=10000000`],
  ['can ho khong can coc quan 7 duoi 10 trieu', `${APT} district=d7 priceMax=10000000`],
  ['apartment with no deposit in district 7 2 bedrooms', `${APT} district=d7 attr_bedrooms=2`],
  ['apartment no agent fee under 12 million in Binh Thanh', `${APT} district=binh-thanh priceMax=12000000`],
  ['nhà không có ban công 2 phòng ngủ quận 10', 'rentals/house-rental district=d10 attr_bedrooms=2'],
  ['xe máy không cần đặt cọc ở quận 1', 'vehicles/motorbike district=d1'],
  ['motorbike rental without a deposit in Hanoi', 'rentals/motorbike-rental province=01'],
  ['laptop without charger under 8 million', 'electronics/laptops-pcs priceMax=8000000 q=laptop'],
  ["I don't want an apartment in district 7, I want a house in district 3", 'rentals/house-rental district=d3'],
  ['căn hộ không ở quận 7 dưới 10 triệu', `${APT} priceMax=10000000`],
  ['trừ quận 1 căn hộ', APT],
  // A city as a speech reader spells it.
  ...['Hochimin City', 'Ho Chi Min', 'Hochiminh', 'Ho Chi Ming City', 'Hoshimin', 'Ho Chi Minh City', 'Saigong', 'anywhere in Ho Chi Minh', 'the whole Ho Chi Minh City'].map((c): [string, string] => [`apartment in ${c}`, `${APT} province=79`]),
  ['apartment in Danang City', `${APT} province=48`], ['apartment in Ha Noy', `${APT} province=01`],
  ['apartment outside Binh Thanh', APT], ['apartment outside of Go Vap under 10 million', APT], ['house with outside space in district 7 under 20 million', 'rentals/house-rental district=d7 priceMax=20000000 q=outside space'],
  // ⛔ What is refused is never searched for.
  ["apartment, I don't want to live in district 1 or district 3", APT],
  ['căn hộ không muốn ở quận 1 hoặc quận 3', APT],
  ['apartment not in district 1, 3 or 5 under 12 million', `${APT} priceMax=12000000`],
  ["apartment, I don't want a place in district 7", APT],
  ['căn hộ, không muốn phòng ở quận 7', APT],
  ['apartment in district 7, not 2 bedrooms', `${APT} district=d7`],
  ['căn hộ quận 7 không cần 2 phòng ngủ', `${APT} district=d7`],
  ["I don't want an apartment under 5 million, I want a house", 'rentals/house-rental'],
  ["apartment in district 7, I don't want anything over 10 million", `${APT} district=d7`],
  ['căn hộ không muốn giá trên 10 triệu', APT],
  ["I want a house, I don't want anything under 5 million", 'rentals/house-rental'],
  ['căn hộ không cần ở gần quận 1', APT],
  ['nhà trừ quận 1, dưới 5 tỷ', 'type=sell priceMax=5000000000 q=nhà'],
  // "in…" and "at…" at the start of a word are no place.
  ['motorbike without insurance in district 1 under 5 million', 'vehicles/motorbike district=d1 priceMax=5000000'],
  ['apartment without internet in district 7 under 12 million', `${APT} district=d7 priceMax=12000000`],
  ["I don't want to pay more than 10 million for an apartment", `${APT} priceMax=10000000`],
  ['căn hộ không muốn trả quá 10 triệu', `${APT} priceMax=10000000`],
  // Prices as they are said.
  ['phòng quận 7 dưới 5tr5', 'rentals/room-rental district=d7 priceMax=5500000'],
  ['phòng trọ 3 triệu 5 một tháng', 'rentals/room-rental priceMax=3500000'],
  ['nhà 2 tỷ 5', 'type=sell priceMax=2500000000 q=nhà'],
  ['căn hộ 5 triệu 2 phòng ngủ', `${APT} priceMax=5000000 attr_bedrooms=2`],
  ['two million five hundred thousand for a room', 'rentals/room-rental priceMax=2500000'],
  ['room two and a half million', 'rentals/room-rental priceMax=2500000'],
  ['motorbike under half a million', 'vehicles/motorbike priceMax=500000'],
  ['phòng hai chục triệu', 'rentals/room-rental priceMax=20000000'],
  ['iphone 15 under 20 mil', 'electronics/phones-tablets priceMax=20000000 q=iphone 15'],
  // ⛔ An amount in other money, or a deposit, is no budget.
  ['bike under 500 usd', 'vehicles q=bike'],
  ['a room for one hundred dollars', 'rentals/room-rental'],
  ['apartment with 2 million deposit', APT],
  ['2-3 bedroom apartment', APT],
  // A shelf's word inside another thing's name.
  ['thuê người dọn nhà', 'services/cleaning'],
  ['sạc dự phòng', 'electronics/cables-chargers q=sạc dự phòng'],
  ['yoga studio', 'q=yoga studio'],
  ['vacuum cleaner', 'q=vacuum cleaner'],
  ['yamaha piano', 'q=yamaha piano'],
  ['free delivery sofa', 'furniture-appliances/sofa-seating q=sofa'],
  ['dịch thuật', 'q=dịch thuật'],
  ['nhà hàng quận 1', 'district=d1 q=nhà hàng'],
  ['vé xem phim', 'q=vé xem phim'],
  ['nồi chiên không dầu', 'furniture-appliances/kitchenware q=nồi chiên không dầu'],
  // ⛔ Not known: the words as they are, and nothing invented.
  ['guitar', 'q=guitar'],
  ['yonex racket under 1 million', 'priceMax=1000000 q=yonex racket'],
  ["levi's jeans", 'q=levis jeans'],
  ['sách tiếng anh', 'q=sách tiếng anh'],
  ['thuê bao di động', 'q=thuê bao di động'],
  ['xyzzy frobnicator', 'q=xyzzy frobnicator'],
  // ⛔ eno.vn offers no visa: the person's own words, and no aisle opened for them.
  ['visa extension', 'q=visa extension'],
]

describe('one sentence → the view it asks for', () => {
  it.each(TABLE)('%s', (text, want) => { expect(short(text)).toBe(want) })
  it('is a table of sixty real sentences or more', () => expect(TABLE.length).toBeGreaterThanOrEqual(60))
  it('the same with capitals, a full stop and spare spaces, as ears write it', () => {
    expect(short('  Cheap apartment in District 1. ')).toBe(short('cheap apartment in district 1'))
    expect(short('Thuê xe máy ở Quận 7.')).toBe(short('thuê xe máy ở quận 7'))
  })
  it.each(['hello', 'ừm', '...', '   ', 'I want to find something'])('nothing to search for: %s', (text) => { expect(understandSearch(text, { lang: 'en' })).toBeNull() })
  it('every aisle a rule names is on the site', () => {
    for (const [category, sub] of CLUE_AISLES) {
      if (!CATEGORY_BY_SLUG[category]) throw new Error(category)
      if (sub) expect(subcategoriesFor(category).map((s) => s.slug), category).toContain(sub)
    }
  })
})

describe('other languages', () => {
  it('Russian by the search\'s own synonyms', () => {
    expect(short('снять квартиру в хошимине', 'ru')).toBe(`${APT} province=79`)
    expect(short('купить ноутбук', 'ru')).toBe('electronics/laptops-pcs q=laptop')
  })
  it('the rest by the names the site has in them, places as the site spells them; else the plain words', () => {
    const ko = { Apartment: '아파트', Motorbike: '오토바이', Cleaning: '청소' }
    expect(short('District 1 아파트', 'ko', ko)).toBe(`${APT} district=d1`)
    expect(short('청소', 'ko', ko)).toBe('services/cleaning')
    expect(short('아이스크림', 'ko', ko)).toBe('q=아이스크림')
    expect(short('มอเตอร์ไซค์', 'th', { Motorbike: 'มอเตอร์ไซค์' })).toBe('vehicles/motorbike')
  })
  it('opens the page in the reader\'s language', () => {
    expect(understandSearch('căn hộ quận 1', { lang: 'vi' })!.href).toMatch(/^\/vi\?category=rentals/)
    expect(understandSearch('apartment', { lang: 'nonsense' })!.href).toMatch(/^\/\?category=rentals/)
  })
})

describe('what it says it searched', () => {
  const said = (text: string, l: 'en' | 'vi' = 'en') => understandSearch(text, { lang: l })!.said.map((s) => s[l]).join(', ')
  it('is read back from the address, in English and Vietnamese', () => {
    expect(said('cheap apartment in district 1')).toBe('Rentals, Apartment, District 1, cheapest first')
    expect(said('2 bedroom apartment in district 7 under 15 million')).toBe('Rentals, Apartment, 2 bedrooms, District 7, up to 15,000,000 đ')
    expect(said('căn hộ 2 phòng ngủ quận 7 dưới 15 triệu', 'vi')).toBe('Cho thuê, Căn hộ, 2 phòng ngủ, Quận 7, đến 15.000.000 đ')
    expect(said('office chair')).toBe('“office chair”') // not its aisle, "Sofa"
    expect(said('room for rent around 5 million')).toContain('4,000,000 đ to 6,000,000 đ')
  })
  it('⛔ never a word eno.vn may not say: that search is the person\'s, the sentence about it is not', () => {
    expect(understandSearch('visa extension', { lang: 'en' })!.said).toEqual([])
  })
})

describe('nothing found: what to offer', () => {
  it('lets one thing go at a time, nearest first, the aisle alone at the end; never the same view twice', () => {
    const u = understandSearch('2 bedroom apartment in district 7 with pool under 15 million', { lang: 'en' })!
    const params = u.wider.map((v) => [...new URL(v.href, 'https://eno.vn').searchParams.keys()].filter((k) => !k.endsWith('category')))
    expect(params).toEqual([
      ['district', 'priceMax', 'attr_bedrooms'], ['district', 'priceMax', 'q'], ['district', 'attr_bedrooms', 'q'], ['priceMax', 'attr_bedrooms', 'q'], ['district', 'q'], [],
    ])
    expect(new Set([u.href, ...u.wider.map((v) => v.href)]).size).toBe(u.wider.length + 1)
    expect(understandSearch('xyzzy', { lang: 'en' })!.wider).toEqual([])
  })
})

it('⛔ what somebody sends cannot be anything but a search on this site', () => {
  for (const bad of ['//evil.example', 'https://evil.example/x', '"><script>alert(1)</script>', '../../admin', 'a&category=teachers&x=', '%2F%2Fevil', '‮evil\u0000', 'x'.repeat(5_000), 'one '.repeat(500), 'district '.repeat(60)]) {
    const u = understandSearch(bad, { lang: 'en' })
    if (!u) continue
    expect(u.href).toMatch(/^\/\?/)
    const p = new URL(u.href, 'https://eno.vn').searchParams
    expect(p.getAll('category').length).toBeLessThanOrEqual(1)
    expect((p.get('q') ?? '').length).toBeLessThanOrEqual(60)
    expect(p.get('q') ?? '').not.toMatch(/[<>"/&%]/)
  }
})
it('reads the longest sentence in a moment (no pattern runs away)', () => {
  const t = performance.now()
  for (const s of ['1'.repeat(200), 'a '.repeat(100), 'two '.repeat(50), 'một '.repeat(50), '1.'.repeat(100), 'from 5 '.repeat(28), 'quận '.repeat(40), 'not '.repeat(50), 'không muốn '.repeat(18), 'half a million '.repeat(13), '5tr5 '.repeat(40), 'no a '.repeat(40), 'under 5 '.repeat(25), '$'.repeat(200)]) understandSearch(s, { lang: 'en' })
  expect(performance.now() - t).toBeLessThan(1_500)
})
it('the shelves it opens are the ones the site links', () => {
  for (const [text] of TABLE) { const c = new URL(understandSearch(text, { lang: 'en' })!.href, 'https://eno.vn').searchParams.get('category'); if (c) expect(isConciergeCategory(c), text).toBe(true) }
})
