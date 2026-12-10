import { describe, expect, it } from 'vitest'
import { filtersFromParams, intentFilters, readIntent } from './agent-search-intent'

const r = (q: string) => {
  const i = readIntent(q)
  return { text: i.text, ...intentFilters(i) }
}

describe('readIntent — the AXIS vi-rent queries (2026-12-10) read as search_listings fields', () => {
  it.each([
    ['phòng trọ quận 7 dưới 6 triệu', { text: 'quận 7', category: 'rentals', price_max: 6_000_000 }],
    ['cho thuê phòng quận 7', { text: 'quận 7', type: 'rent', category: 'rentals' }],
    ['phòng trọ quận 7 giá rẻ', { text: 'quận 7', category: 'rentals', sort: 'price-low' }],
    ['phòng trọ quận 7, giá dưới 6.000.000 đồng/tháng', { text: 'quận 7', category: 'rentals', price_max: 6_000_000 }],
    ['room district 7 under 6 million', { text: 'room district 7', price_max: 6_000_000 }],
    ['room for rent district 7 under 6 million per month', { text: 'district 7', type: 'rent', category: 'rentals', price_max: 6_000_000 }],
    ['studio d7 under 6m', { text: 'studio d7', price_max: 6_000_000 }],
  ])('%s', (q, want) => expect(r(q)).toEqual(want))
})

describe('readIntent — prices', () => {
  it.each([
    ['căn hộ 2pn quận 2 từ 10 đến 15 triệu', { text: 'căn hộ 2pn quận 2', price_min: 10_000_000, price_max: 15_000_000 }],
    ['apartment between 5 and 8 million', { text: 'apartment', price_min: 5_000_000, price_max: 8_000_000 }],
    ['nhà từ 2 tỷ đến 3,5 tỷ', { text: 'nhà', price_min: 2e9, price_max: 3.5e9 }],
    ['laptop dưới 20tr', { text: 'laptop', price_max: 20_000_000 }],
    ['laptop below 20 million vnd', { text: 'laptop', price_max: 20_000_000 }],
    ['studio under 6 million a month', { text: 'studio', price_max: 6_000_000 }],
    ['căn hộ từ 1.5 đến 2.250 tỷ', { text: 'căn hộ', price_min: 1.5e9, price_max: 2.25e9 }],
    ['xe trên 5 triệu dưới 8 triệu', { text: 'xe', price_min: 5_000_000, price_max: 8_000_000 }],
    ['honda vision 2024 dưới 30tr', { text: 'honda vision 2024', price_max: 30_000_000 }],
  ])('%s', (q, want) => expect(r(q)).toEqual(want))

  it('a number with no money unit stays text (query-parse.ts guard 1)', () => {
    expect(r('iphone 13')).toEqual({ text: 'iphone 13' })
    expect(r('honda wave 110')).toEqual({ text: 'honda wave 110' })
    expect(r('sh-125 2020')).toEqual({ text: 'sh-125 2020' })
    expect(r('rtx 3060-4090')).toEqual({ text: 'rtx 3060-4090' })
  })

  it('a place named đồng keeps its name when a price is read beside it', () => {
    expect(r('nhà đồng nai dưới 2 tỷ')).toEqual({ text: 'nhà đồng nai', price_max: 2e9 })
  })

  it('a reversed range is not read (min above max)', () => {
    expect(r('xe từ 9 đến 5 triệu').price_min).toBeUndefined()
  })
})

describe('readIntent — rent, rooms and cheap', () => {
  it('"thuế" is tax and a bare unaccented "thue" is left alone', () => {
    expect(r('dịch vụ khai thuế')).toEqual({ text: 'dịch vụ khai thuế' })
    expect(r('khai thue')).toEqual({ text: 'khai thue' })
  })

  it('a room of the home is not the thing rented', () => {
    expect(r('cho thuê căn hộ 2 phòng ngủ quận 7')).toEqual({ text: 'căn hộ 2 phòng ngủ quận 7', type: 'rent' })
    expect(r('thuê nhà 3 phòng quận 2')).toEqual({ text: 'nhà 3 phòng quận 2', type: 'rent' })
    expect(r('phòng khách sofa')).toEqual({ text: 'phòng khách sofa' })
  })

  it('"phòng" alone is a room to rent only beside a for-rent word', () => {
    expect(r('văn phòng phẩm')).toEqual({ text: 'văn phòng phẩm' })
    expect(r('thuê văn phòng quận 1')).toEqual({ text: 'văn phòng quận 1', type: 'rent' })
    expect(r('cho thue phong nha')).toEqual({ text: 'phong nha', type: 'rent' })
    expect(r('cho thue phong quan 7')).toEqual({ text: 'quan 7', type: 'rent', category: 'rentals' })
  })

  it('cheap, and a bare unaccented "re" stays text', () => {
    expect(r('iphone 15 giá rẻ')).toEqual({ text: 'iphone 15', sort: 'price-low' })
    expect(r('cheapest studio thao dien')).toEqual({ text: 'studio thao dien', sort: 'price-low' })
    expect(r('re quan 7')).toEqual({ text: 're quan 7' })
  })

  it('lead-ins at the start only; "Cần Thơ" is a city', () => {
    expect(r('tìm phòng trọ quận 7')).toEqual({ text: 'quận 7', category: 'rentals' })
    expect(r('looking for a cheap room for rent in district 7')).toEqual({ text: 'a in district 7', type: 'rent', category: 'rentals', sort: 'price-low' })
    expect(r('cần thơ nhà trọ')).toEqual({ text: 'cần thơ', category: 'rentals' })
  })

  it('a vehicle to rent is its own rentals aisle; without a for-rent word it stays text', () => {
    expect(r('thuê xe máy quận 1')).toEqual({ text: 'quận 1', type: 'rent', category: 'rentals', subcategory: 'motorbike-rental' })
    expect(r('cheap motorbike rental district 1')).toEqual({ text: 'district 1', type: 'rent', category: 'rentals', subcategory: 'motorbike-rental', sort: 'price-low' })
    expect(r('cho thuê xe máy điện quận 7')).toEqual({ text: 'quận 7', type: 'rent', category: 'rentals', subcategory: 'ebike-rental' })
    expect(r('self-drive car rental đà nẵng')).toEqual({ text: 'đà nẵng', type: 'rent', category: 'rentals', subcategory: 'car-rental' })
    expect(r('thuê xe đạp hội an')).toEqual({ text: 'hội an', type: 'rent', category: 'rentals', subcategory: 'bicycle-rental' })
    expect(r('xe máy honda dưới 15 triệu')).toEqual({ text: 'xe máy honda', price_max: 15_000_000 })
    expect(r('bike rental district 2')).toEqual({ text: 'bike district 2', type: 'rent' })
    expect(r('thuê xe máy nha trang')).toEqual({ text: 'nha trang', type: 'rent', category: 'rentals', subcategory: 'motorbike-rental' })
    expect(r('motorbike rental phong nha')).toEqual({ text: 'phong nha', type: 'rent', category: 'rentals', subcategory: 'motorbike-rental' })
    expect(r('apartment for rent with car parking district 2')).toEqual({ text: 'apartment with car parking district 2', type: 'rent' })
    expect(r('cho thuê căn hộ có chỗ đậu ô tô quận 7')).toEqual({ text: 'căn hộ có chỗ đậu ô tô quận 7', type: 'rent' })
  })
})

describe('readIntent — the commit gate\'s REFUTED round (2026-12-10): each a false reading, now refused', () => {
  it.each([
    // 1. a bare "A - B triệu" is no range: the number before the dash is the district's or the model's (and since round 2
    //    a bare amount is no price at all: the words stay as typed)
    ['phòng trọ quận 2 - 6 triệu', { text: 'quận 2 - 6 triệu', category: 'rentals' }],
    ['ipad pro 11 - 15tr', { text: 'ipad pro 11 - 15tr' }],
    ['iphone 8 - 10 triệu', { text: 'iphone 8 - 10 triệu' }],
    // 2. "1.200" is twelve hundred
    ['căn hộ từ 1.200 đến 1.500 triệu', { text: 'căn hộ', price_min: 1.2e9, price_max: 1.5e9 }],
    // 3. "max" is the model
    ['iphone 15 pro max 25 triệu', { text: 'iphone 15 pro max 25 triệu' }],
    ['iphone 15 pro max dưới 25 triệu', { text: 'iphone 15 pro max', price_max: 25_000_000 }],
    // 4. a number with no money unit is not a price, and nothing is rewritten when no price is read
    ['apartment within 500m of the metro', { text: 'apartment within 500m of the metro' }],
    ['up to 4 people room for rent', { text: 'up to 4 people', type: 'rent', category: 'rentals' }],
    ['at least 2 bedrooms apartment for rent', { text: 'at least 2 bedrooms apartment', type: 'rent' }],
    ['giá 3 tầng gỗ', { text: 'giá 3 tầng gỗ' }],
    // 5. "thuê" is rent only before a home or a vehicle
    ['sim thuê bao trả sau', { text: 'sim thuê bao trả sau' }],
    ['thuê thợ sửa xe máy quận 7', { text: 'thuê thợ sửa xe máy quận 7' }],
    ['thuê gia sư tiếng anh', { text: 'thuê gia sư tiếng anh' }],
    // 6. ranges in full digits, and with a unit on each side
    ['phòng trọ 3.000.000 - 5.000.000 đ', { text: '', category: 'rentals', price_min: 3_000_000, price_max: 5_000_000 }],
    ['between 500k and 1 million', { text: '', price_min: 500_000, price_max: 1_000_000 }],
    // 7. Đồng places after the price
    ['phòng trọ dưới 3 triệu đồng nai', { text: 'đồng nai', category: 'rentals', price_max: 3_000_000 }],
    ['thuê nhà dưới 5 triệu đồng tháp', { text: 'nhà đồng tháp', type: 'rent', price_max: 5_000_000 }],
    ['đồng hồ dưới 5 triệu', { text: 'đồng hồ', price_max: 5_000_000 }],
  ])('%s', (q, want) => expect(r(q)).toEqual(want))

  // Round 2 (same day): new false readings in the price code → only a NAMED bound is read now.
  it.each([
    // a floor, an approximation, a ceiling word query-parse.ts does not name: no price is read, the words stay
    ['studio more than 5 million', { text: 'studio more than 5 million' }],
    ['apartment minimum of 10 million', { text: 'apartment minimum of 10 million' }],
    ['apartment no less than 10 million', { text: 'apartment no less than 10 million' }],
    ['căn hộ tối thiểu là 10 triệu', { text: 'căn hộ tối thiểu là 10 triệu' }],
    ['apartment approximately 6 million', { text: 'apartment approximately 6 million' }],
    ['phòng trọ chừng 3 triệu', { text: 'chừng 3 triệu', category: 'rentals' }],
    ['laptop giá tối đa 20 triệu', { text: 'laptop giá tối đa 20 triệu' }],
    ['xe máy tối đa 15 triệu', { text: 'xe máy tối đa 15 triệu' }],
    ['laptop max 20tr', { text: 'laptop max 20tr' }],
    // the currency "đồng" before the next place: only Nai/Tháp/Khởi/Xoài are held
    ['căn hộ dưới 3 tỷ đồng phú nhuận', { text: 'căn hộ phú nhuận', price_max: 3e9 }],
    ['nhà dưới 5 tỷ đồng hồ chí minh', { text: 'nhà hồ chí minh', price_max: 5e9 }],
    // a bare "thuê xe" may be a car with a driver or a moving truck (services): not rent
    ['thuê xe 7 chỗ có tài xế', { text: 'thuê xe 7 chỗ có tài xế' }],
    ['thuê xe tải chuyển nhà', { text: 'thuê xe tải chuyển nhà' }],
  ])('%s', (q, want) => expect(r(q)).toEqual(want))

  it('an unspaced dash range is left as words, never read as a decimal', () => {
    const i = r('1.200-1.500tr')
    expect(i.price_min).toBeUndefined()
    expect(i.price_max === 1_500_000 || i.price_max === 1_200_000).toBe(false)
  })

  it('decomposed (NFD) input reads as composed', () => {
    expect(r('cho thuê phòng quận 7'.normalize('NFD'))).toEqual({ text: 'quận 7', type: 'rent', category: 'rentals' })
  })
})

describe('readIntent — what it says', () => {
  it('reads out every filter, and nothing for a plain query', () => {
    expect(readIntent('phòng trọ quận 7 dưới 6 triệu giá rẻ').read).toEqual(['rentals', 'up to 6,000,000 đ', 'cheapest first'])
    expect(readIntent('căn hộ từ 10 đến 15 triệu').read).toEqual(['10,000,000 đ to 15,000,000 đ'])
    expect(readIntent('iPhone 15 Pro').read).toEqual([])
  })
})

describe('filtersFromParams — the fields an agent passes itself', () => {
  it('takes search_listings\' names, prices as numbers; none → null', () => {
    expect(filtersFromParams(new URLSearchParams('q=x&type=rent&category=rentals&price_max=6000000&sort=price-low'))).toEqual({ type: 'rent', category: 'rentals', price_max: 6_000_000, sort: 'price-low' })
    expect(filtersFromParams(new URLSearchParams('q=x&page=2'))).toBeNull()
  })
})
