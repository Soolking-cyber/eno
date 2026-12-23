import { describe, expect, it } from 'vitest'
import { homeHead, homeShort, isCut, ownWords, plainHead, titleApart } from './listing-head'
import { fitsTitle, titleWithPrice } from './meta-description'

const SITE = 'eno.vn'
/** The audit's pairs (Head-rewrites.csv, 14 Dec 2026), shortened: same shop, same price, one cut title. */
const GROUPS: [string, string, string[]][] = [
  ['a watch in two sizes', '10,090,000 đ', ['Apple Watch Series 10 46mm 4G Titanium Bezel Rubber Band Size S/M - Used', 'Apple Watch Series 10 46mm 4G Titanium Bezel Rubber Band Size M/L - Used']],
  ['a plan in three cities', '255,000 đ / month', ['FPT Home Internet GIGA 300 Mbps – fibre broadband in Ho Chi Minh City', 'FPT Home Internet GIGA 300 Mbps – fibre broadband in Hanoi', 'FPT Home Internet GIGA 300 Mbps – fibre broadband in Da Nang']],
  ['a flat in two developments', '34,680,000 đ', ['2-bedroom apartment, 79 m² · Vinhomes Golden River, District 1', '2-bedroom apartment, 79 m² · Vinhomes Central Park, Binh Thanh']],
]

describe.each(GROUPS)('%s', (_name, price, titles) => {
  const heads = titles.map((t, i) => titleApart(t, price, SITE, titles.filter((_, j) => j !== i)))
  it('names the colour, never the barcode or half a bracket (two POCO M7 of one shop, 2026-12)', () => {
    const a = 'Mobile phone (TEL) POCO M7 6.9"/SNAP 685/6G/128G/50MP+QVGA/8MP/7000mAh (25062PC34G)/Silver 6932554451929, Used, 90%)'
    const b = 'Mobile phone (TEL) POCO M7 6.9"/SNAP 685/6G/128G/50MP+QVGA/8MP/7000mAh (25062PC34G)/Blue 6932554452063, Used, 85%)'
    expect(ownWords(a, [b])).toBe('Silver 90%')
    expect(titleApart(b, '3,990,000 đ', 'eno.vn', [a])).toMatch(/^Mobile phone \(TEL\) POCO.*… · Blue 85% — 3,990,000 đ$/)
  })

  it('shared one title before', () => { expect(new Set(titles.map((t) => titleWithPrice(t, price, SITE))).size).toBe(1) })
  it('now each has its own, and it still fits a search result', () => {
    expect(new Set(heads).size).toBe(titles.length)
    for (const h of heads) expect(fitsTitle(h), h).toBe(true)
  })
})

it('keeps the size and the price', () => {
  const [a, b] = GROUPS[0][2]
  expect(titleApart(a, '10,090,000 đ', SITE, [b])).toMatch(/^Apple Watch Series 10 .*… · S\/M — 10,090,000 đ$/)
})
it('one item with an extra word, one without: only the first gains it', () => {
  const plain = 'MacBook Air M5 15 inch 2026 10CPU 10GPU 24GB 1TB Apple Vietnam'; const charger = `${plain} 70W charger`
  expect(titleApart(charger, '52,990,000 đ', SITE, [plain])).toContain('70W charger')
  expect(titleApart(plain, '52,990,000 đ', SITE, [charger])).toBe(titleWithPrice(plain, '52,990,000 đ', SITE))
})
it('identical titles stay as they were', () => {
  const t = 'Two-bedroom villa with garden and private parking in Victoria Village, Thu Duc City'
  expect(ownWords(t, [t])).toBe('')
  expect(titleApart(t, '90,000,000 đ', SITE, [t])).toBe(titleWithPrice(t, '90,000,000 đ', SITE))
})
it('words too long to fit give way rather than leave a stump', () => {
  const a = 'English teacher wanted in District 1 with a competitive monthly salary and housing allowance'; const b = 'English teacher wanted in District 1 with weekends off, flights paid, visa support and a bonus'
  expect(fitsTitle(titleApart(a, '45,000,000 đ / month', SITE, [b]))).toBe(true)
})
it('knows a cut title', () => {
  expect(isCut('Sofa — 1,000,000 đ | eno.vn', 'Sofa')).toBe(false)
  expect(isCut('Apple Watch Series 10… — 1 đ', 'Apple Watch Series 10 46mm')).toBe(true)
})

describe('a home is said shorter, never cut (2026-12-23)', () => {
  const head = (t: string, p: string) => titleWithPrice(homeHead(t, p).head, p, SITE)
  it('keeps the size, the building and the price', () => {
    expect(head('2-bedroom apartment, 90 m² · Celesta Rise, Nha Be', '21,330,000 đ')).toBe('2BR apartment 90 m² · Celesta Rise, Nha Be — 21,330,000 đ')
    expect(head('2-bedroom apartment, 70 m² · Masteri Centre Point, District 9', '19,280,000 đ')).toBe('2BR apartment 70 m² · Masteri Centre Point — 19,280,000 đ')
    expect(head('3-bedroom apartment, 110 m² · Vinhomes Golden River, District 1', '54,140,000 đ')).toBe('3BR 110 m² · Vinhomes Golden River — 54,140,000 đ | eno.vn')
    expect(head('Căn hộ 2 phòng ngủ 40 m² · Phường Chợ Lớn, Quận 5', '9.500.000 đ')).toBe('Căn hộ 2PN 40 m² · Phường Chợ Lớn, Quận 5 — 9.500.000 đ')
    expect(head('Duplex 20 m² · Gia Dinh Ward, Binh Thanh District', '5,400,000 đ')).toContain('Duplex 20 m² · Gia Dinh Ward — 5,400,000 đ')
  })
  it('never splits a decimal comma, and a numbered ward keeps its district', () => {
    expect(homeHead('Căn hộ 2PN · 72,5 m² · Vinhomes Grand Park, Quận 9', '15.000.000 đ').head).toContain('72,5 m² · Vinhomes Grand Park')
    expect(homeHead('2-bedroom apartment, 60 m² · Ward 5, Binh Thanh District', '12,000,000 đ').head).toContain('Ward 5, Binh Thanh')
    expect(homeHead('Nhà nguyên căn hẻm xe hơi · Phường Thảo Điền, 120 m²', '25.000.000 đ').dropped).toBe(false)
    expect(homeHead('Căn hộ 2 phòng ngủ 65 m² · Đường số 7, Thành phố Thủ Đức', '12.500.000 đ').head).toContain('Thủ Đức')
    expect(homeHead('Nhà 3 tầng, 120 m² · 12 Lê Lợi, Quận Gò Vấp, TP.HCM', '25.000.000 đ').head).toContain('Gò Vấp')
    expect(homeHead('3-bedroom apartment, 110 m² · Vinhomes Golden River, District 1', '54,140,000 đ').dropped).toBe(true)
  })
  it('a title that fits, and anything that is not a home, is left alone', () => {
    for (const t of ['Studio 20 m² · Ward 5, Go Vap', 'Apple Watch Series 10 46mm 4G Titanium Bezel Rubber Band Size S/M - Used', 'Sofa, 2 m · grey']) expect(homeHead(t, '1,000,000 đ')).toEqual({ head: t, dropped: false })
  })
})
it('drops Markdown marks, keeps the words', () => {
  expect(plainHead('# FULLY FURNISHED STUDIO')).toBe('FULLY FURNISHED STUDIO')
  expect(plainHead('🏡 **1-BEDROOM APARTMENT** near the airport')).toBe('🏡 1-BEDROOM APARTMENT near the airport')
  expect(plainHead('🔥 **STUDIO FULL NỘI THẤT')).toBe('🔥 STUDIO FULL NỘI THẤT')
  for (const t of ['#95637 Mobile phone', 'Rug 120*180', 'gi***', 'Khách sạn 3** Quận 1', '59X1-**345', 'Hotel 3** or 4** near beach', '59X1-**345 / 59X2-**678', 'iPhone 17']) expect(plainHead(t)).toBe(t)
})
it('a number keeps its unit', () => { expect(ownWords('Flat 90 m² · A', ['Flat 80 m² · A'])).toBe('90 m²') })
it('a shortened home is compared with shortened twins: "3BR" is never what tells them apart', () => {
  const [a, b] = ['3-bedroom house, 120 m² · Ward 12, Binh Thanh District', '3-bedroom house, 120 m² · Ward 14, Binh Thanh District']
  expect(ownWords(homeShort(a), [homeShort(b)])).toBe('12')
  expect(titleApart(homeShort(a), '25,000,000 đ', SITE, [homeShort(b)])).not.toMatch(/3BR.*3BR/)
})
