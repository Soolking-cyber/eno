import { describe, expect, it } from 'vitest'
import { homeFiledAsGoods, homeForRent } from './home-rental-title'

describe('a title that offers a home for rent', () => {
  it.each([
    ['FOR RENT: MINI VILLA HOUSE WITH THAI-STYLE ROOF, DISTRICT 7', 'house-rental'],
    ['CHO THUÊ NHÀ BIỆT THỰ MINI MÁI THÁI QUẬN 7', 'house-rental'],
    ['Cho thuê căn hộ 2PN Vinhomes', 'apartment-rental'],
    ['[Cho thuê] nguyên căn nhà 3 tầng', 'house-rental'],
    ['Cần cho thuê phòng trọ Bình Thạnh', 'room-rental'],
    ['2-bedroom apartment for rent in Thao Dien', 'apartment-rental'],
    ['For rent - bright studio near the park', 'apartment-rental'],
    ['🏠 House for rent, District 2', 'house-rental'],
  ])('%s → %s', (t, shelf) => { expect(homeForRent(t)).toBe(shelf) })
  it('reads the Vietnamese title when the English one does not say it', () => { expect(homeForRent('Mini villa, District 7', 'CHO THUÊ BIỆT THỰ MINI')).toBe('house-rental') })
})

describe('⛔ goods that only mention one', () => {
  it.each([
    'Sofa for a rented apartment', 'Bed and desk, moving out of my apartment', 'Cho thuê nhà bạt sự kiện', 'Cho thuê nhà phao cho bé', 'Bouncy house for rent',
    'Party room for rent decorations', 'Doll house for rent or sale', 'Cho thuê loa kéo', 'For rent: Honda Vision', 'Cho thuê máy chiếu phòng họp', 'Nhà búp bê gỗ', 'House plants, big pots', 'Room divider',
    'Chậu cây trang trí nhà cho thuê', '', null,
  ])('%s', (t) => { expect(homeForRent(t)).toBeNull() })
  // Commit gate, 2026-12-15: the publish guard refuses on these words, so equipment and workplaces must not read as homes.
  it.each([
    'For rent: studio lights', 'For rent – studio microphone', 'For rent: studio light kit', 'Photo studio for rent', 'Recording studio for rent', 'Karaoke room for rent',
    'Storage room for rent', 'Meeting room for rent', 'Cho thuê nhà kho 200m2', 'Cho thuê nhà xưởng Bình Dương', 'Cho thuê nhà hàng mặt tiền', 'Cho thuê nhà vệ sinh di động',
    'Cho thuê studio chụp ảnh Quận 3', 'Cho thuê nhà kính trồng rau',
  ])('equipment or a workplace: %s', (t) => { expect(homeForRent(t)).toBeNull() })
  it.each([
    ['For rent: Studio 30m2, District 1', 'apartment-rental'], ['Cho thuê studio full nội thất Quận 7', 'apartment-rental'], ['Smart room for rent near RMIT', 'room-rental'],
  ])('…while a home keeps its word: %s', (t, shelf) => { expect(homeForRent(t)).toBe(shelf) })
})

describe('⛔ a home that is itself for sale (review, 2026-12-15)', () => {
  it.each(['Sell house 10 rooms for rent', 'Villa for rent or sale', 'House for sale, 3 rooms for rent', 'Cho thuê nhà, bán gấp', 'Cho thuê nhà hoặc sang nhượng'])('%s', (t) => { expect(homeForRent(t)).toBeNull() })
  it.each(['Cho thuê nhà mặt tiền tiện buôn bán', 'Cho thuê nhà bán hàng online Quận 3'])('a house to let for trading is still to let: %s', (t) => { expect(homeForRent(t)).toBe('house-rental') })
  it('"bán" only as a word of its own', () => { expect(homeForRent('Cho thuê nhà Bánh Xèo')).toBe('house-rental') })
  it('the aisle where homes are sold is never read as goods', () => {
    expect(homeFiledAsGoods({ categorySlug: 'property', listingType: 'sell', title: 'House with ten rooms for rent, District 7' })).toBe(false)
  })
})

it('is a mistake only where goods are sold', () => {
  const title = 'FOR RENT: MINI VILLA HOUSE'
  expect(homeFiledAsGoods({ categorySlug: 'furniture-appliances', listingType: 'sell', title })).toBe(true)
  for (const [categorySlug, listingType] of [['rentals', 'rent'], ['rentals', 'sell'], ['services', 'service'], ['jobs', 'job'], ['rentals', 'wanted'], ['furniture-appliances', 'wanted']]) {
    expect(homeFiledAsGoods({ categorySlug, listingType, title }), `${categorySlug}/${listingType}`).toBe(false)
  }
})
