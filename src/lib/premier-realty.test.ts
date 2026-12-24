import { describe, expect, it } from 'vitest'
import { copyProblem, floorBand, premierDescription, premierSellerRefusal, readUnit, sheetWarnings, stagePremier, type PremierCopy, type PremierPage, type PremierUnit } from './premier-realty'
import { parseAgencyPage, parseSheet } from './premier-realty-source'
import { partnerSourceUrlOk } from './partner-source-link'
import { assertCleanTexts } from './publish-guard'
import { richTextGroups } from './rich-text-blocks'

const ROW = {
  'STT gốc': '60', 'Tòa': 'Golden', 'Giá bán (tỷ đồng)': '9.1999999999999993', 'Loại giá': 'Net', 'Đơn giá (triệu/m²)': '94', 'Phòng ngủ': '3',
  'Diện tích (m²)': '131.6', 'Tầng': '34', 'Nội thất': 'Đầy đủ', 'View': 'Sông Saigon', 'Hướng cửa chính': 'Đông bắc', 'Hướng ban công': 'Tây nam',
}
const PAGE: PremierPage = { url: 'https://premierrealty.vn/x/', code: '35-06-48457', bathrooms: 2, bedroomsLabel: '3', priceVnd: 9_200_000_000, papers: 'sale-contract', leaseMonths: null, deal: 'sale', title: 'Bán căn hộ Sunwah Pearl 3PN' }
const COPY: PremierCopy = {
  basis: 'Golden | Sông Saigon |  | Between 30 and 39',
  en: { title: 'High-floor 3-bedroom, 131.6 m² · Golden House, Sunwah Pearl', lead: 'A family home by the river.', points: ['Island kitchen', 'Fully furnished'], view: 'Saigon River and District 1' },
  vi: { title: 'Căn hộ 3PN tầng cao, 131,6 m² · Golden House, Sunwah Pearl', lead: 'Tổ ấm bên sông.', points: ['Bếp đảo', 'Nội thất đầy đủ'], view: 'Sông Sài Gòn và Quận 1' },
}
const unit = (row: Record<string, string> = {}, page: Partial<PremierPage> = {}): PremierUnit => {
  const r = readUnit({ ...ROW, ...row }, { ...PAGE, ...page })
  if ('problems' in r) throw new Error(r.problems.join())
  return r.unit
}

describe('readUnit', () => {
  it('reads a row, with Excel\'s own rounding of a price', () => {
    expect(unit()).toMatchObject({ tower: 'Golden House', price: 9_200_000_000, priceKind: 'net', bedrooms: 3, plusOne: false, areaM2: 131.6, door: 'northeast', balcony: 'southwest', garden: false })
    expect(unit({ 'Phòng ngủ': '2', 'Đặc điểm khác': 'Có sân vườn', 'Tầng': '7' }, { bedroomsLabel: '2+1' })).toMatchObject({ bedrooms: 2, plusOne: true, garden: true })
  })
  it('⛔ holds what it cannot read, never guesses', () => {
    const why = (row: Record<string, string>, page: PremierPage | null = PAGE) => { const r = readUnit({ ...ROW, ...row }, page); return 'problems' in r ? r.problems.join(' | ') : 'ok' }
    expect(why({ 'Tòa': 'Ruby' })).toMatch(/tower/)
    expect(why({ 'Giá bán (tỷ đồng)': '' })).toMatch(/price/)
    expect(why({ 'Loại giá': 'TBD' })).toMatch(/price type/)
    expect(why({ 'Hướng ban công': '?' })).toMatch(/directions/)
    expect(why({ 'Tòa': 'constructor' })).toMatch(/tower/)
    expect(why({ 'Đặc điểm khác': 'Không có sân vườn' })).toMatch(/does not know/)
    expect(why({ 'Đặc điểm khác': 'Có sân vườn', 'Tầng': '34' })).toMatch(/not the pool deck/)
    expect(why({ 'Nội thất': 'Cơ bản' })).toMatch(/furnishing/)
    expect(why({}, null)).toMatch(/names no building/)
    expect(why({}, { ...PAGE, code: null })).toMatch(/no agency page/)
    expect(why({}, { ...PAGE, title: 'Bán căn hộ Saigon Pearl' })).toMatch(/names no building/)
    expect(why({}, { ...PAGE, papers: 'unclear' })).toMatch(/ownership papers/)
    expect(why({}, { ...PAGE, bedroomsLabel: '2+1' })).toMatch(/3 bedrooms/)
    const stated = readUnit(ROW, { ...PAGE, papers: 'unclear' }, 'red-pink-book')
    expect('unit' in stated && stated.unit.papers).toBe('red-pink-book')
  })
  it('⛔ the sheet\'s price wins over the page\'s (owner, 2026-12-24), and every difference is said', () => {
    expect(sheetWarnings(ROW, unit(), PAGE)).toEqual([expect.stringMatching(/94/)])
    const fine = { ...ROW, 'Đơn giá (triệu/m²)': '70' }
    expect(sheetWarnings(fine, unit(), PAGE)).toEqual([])
    expect(sheetWarnings(fine, unit(), { ...PAGE, priceVnd: 9_900_000_000 })).toEqual([expect.stringMatching(/9,900,000,000/)])
  })
})

describe('the text', () => {
  it('⛔ refuses a number that is not a fact, and sales noise', () => {
    expect(copyProblem(unit(), COPY)).toBeNull()
    expect(copyProblem(unit(), { ...COPY, en: { ...COPY.en, view: 'Landmark 81' } })).toBeNull()
    for (const [lead, why] of [['A bright 2-bedroom home.', /this home has 3/], ['A home on floor 3.', /names the floor/]] as const) expect(copyProblem(unit(), { ...COPY, en: { ...COPY.en, lead } })).toMatch(why)
    expect(copyProblem(unit({ 'Tầng': '8' }), COPY)).toMatch(/read it again/)
    expect(copyProblem(unit({ View: 'Quận 1' }), COPY)).toMatch(/read it again/)
    expect(copyProblem(unit(), undefined)).toMatch(/no written copy/)
    expect(copyProblem(unit(), { ...COPY, en: { ...COPY.en, lead: 'Only 5 minutes from the centre.' } })).toMatch(/"5"/)
    expect(copyProblem(unit(), { ...COPY, vi: { ...COPY.vi, lead: 'Siêu phẩm bên sông.' } })).toMatch(/sales noise/)
  })
  it('⛔ never prints the exact floor', () => {
    expect(floorBand({ floor: 34, garden: false }, 'en')).toBe('Between 30 and 39')
    expect(floorBand({ floor: 7, garden: true }, 'vi')).toBe('Tầng sân vườn')
    for (const lang of ['en', 'vi'] as const) expect(premierDescription(unit(), COPY, lang)).not.toMatch(/\b34\b/)
  })
  it('says which price it is, passes the publish screen, and its facts are one table', () => {
    const all = premierDescription(unit({ 'Loại giá': 'All-in' }), COPY, 'en')
    expect(all).toMatch(/All-in price/)
    expect(premierDescription(unit(), COPY, 'vi')).toMatch(/Giá net/)
    for (const lang of ['en', 'vi'] as const) {
      const text = premierDescription(unit(), COPY, lang)
      expect(() => assertCleanTexts([text])).not.toThrow()
      expect(richTextGroups(text).filter((g) => g.kind === 'dl').map((g) => (g.kind === 'dl' ? g.rows.length : 0))).toEqual([6])
    }
  })
})

it('the row carries what the filters and the shopping agents read', () => {
  const r = stagePremier(unit(), COPY)
  expect(r).toMatchObject({ externalId: 'premierrealty:35-06-48457', listingType: 'sell', subcategorySlug: 'apartment', priceUnit: 'VND', negotiable: false, city: 'Hồ Chí Minh', district: 'Quận Bình Thạnh', buildingKey: 'sunwah-pearl', areaM2: 131.6 })
  expect(JSON.parse(r.attributes)).toEqual({ bedrooms: '3', bathrooms: '2', furnishing: 'fully', direction: 'northeast', legalStatus: 'sale-contract' })
  expect(partnerSourceUrlOk('premierrealty', PAGE.url)).toBe(true)
})

describe('a rental sheet', () => {
  const { 'Giá bán (tỷ đồng)': _sale, 'Đơn giá (triệu/m²)': _perM2, ...rest } = ROW
  const RENT = { ...rest, 'Giá thuê Net (triệu/tháng)': '54' }
  const page: PremierPage = { ...PAGE, papers: null, leaseMonths: 12, priceVnd: 53_500_000, deal: 'rent' }
  const read = (row: Record<string, string> = {}) => readUnit({ ...RENT, ...row }, page)
  const copy: PremierCopy = { ...COPY, en: { ...COPY.en, title: 'Corner 3-bedroom for rent · Sunwah Pearl' }, vi: { ...COPY.vi, title: 'Cho thuê căn hộ 3PN góc · Sunwah Pearl' } }
  it('is filed as a monthly rental, at the sheet\'s rent, with no sale words', () => {
    const r = read()
    if ('problems' in r) throw new Error(r.problems.join())
    expect(copyProblem(r.unit, COPY)).toMatch(/for rent/)
    expect(copyProblem(r.unit, copy)).toBeNull()
    const row = stagePremier(r.unit, copy)
    expect(row).toMatchObject({ price: 54_000_000, priceUnit: 'VND/month', listingType: 'rent', subcategorySlug: 'apartment-rental', negotiable: false })
    expect(JSON.parse(row.attributes)).toEqual({ bedrooms: '3', bathrooms: '2', furnishing: 'fully' })
    expect(row.description).not.toMatch(/12-month/) // the page's lease is for the page's rent, 53.5 triệu
    const same = readUnit(RENT, { ...page, priceVnd: 54_000_000 })
    expect('unit' in same && premierDescription(same.unit, copy, 'en')).toMatch(/12-month lease/)
    expect(readUnit(RENT, { ...page, priceVnd: 5_400_000 })).toHaveProperty('problems')
    expect(row.description).not.toMatch(/Buying|Ownership|owner receives/)
    expect(() => assertCleanTexts([row.description, row.descriptionVi])).not.toThrow()
  })
  it('⛔ holds a rental row whose link is a sale page', () => {
    const r = readUnit(RENT, PAGE)
    expect('problems' in r && r.problems.join()).toMatch(/wrong link/)
  })
  it('⛔ holds an empty rent, a slipped decimal and a rent that is not net', () => {
    for (const row of [{ 'Giá thuê Net (triệu/tháng)': '' }, { 'Giá thuê Net (triệu/tháng)': '5400' }, { 'Loại giá': 'All-in' }] as Record<string, string>[]) expect(read(row)).toHaveProperty('problems')
  })
})

it('⛔ only its own official storefront takes the rows', () => {
  const s = { id: 's', ownerId: 'o', ownerEmail: 'support+premierrealty@eno.vn', officialPartner: true, trustScore: 60 }
  expect(premierSellerRefusal(s)).toBeNull()
  expect(premierSellerRefusal(null)).toMatch(/no storefront/)
  expect(premierSellerRefusal({ ...s, ownerEmail: 'x@y.z' })).toMatch(/owned by/)
  expect(premierSellerRefusal({ ...s, officialPartner: false })).toMatch(/not an official/)
})

describe('reading the files', () => {
  it('a sheet: the columns by name, and the link behind the shown text', () => {
    const files: Record<string, string> = {
      'xl/sharedStrings.xml': '<sst><si><t>Giá bán (tỷ đồng)</t></si><si><t>Link website Premier Realty</t></si><si><r><t>Xem </t></r><r><t xml:space="preserve">bài &amp; ảnh</t></r></si></sst>',
      'xl/worksheets/sheet1.xml': '<sheetData><row r="1"><c r="A1"/></row><row r="3"><c r="C3" t="s"><v>0</v></c><c r="N3" t="s"><v>1</v></c></row><row r="4"><c r="C4" s="1"><v>11</v></c><c r="N4" t="s"><v>2</v></c></row></sheetData><hyperlinks><hyperlink ref="N4" r:id="rId4"/></hyperlinks>',
      'xl/worksheets/_rels/sheet1.xml.rels': '<Relationships><Relationship Id="rId4" Type="x" Target="https://premierrealty.vn/a/" TargetMode="External"/></Relationships>',
    }
    expect(parseSheet((n) => files[n] ?? null)).toEqual([{ row: { 'Giá bán (tỷ đồng)': '11', 'Link website Premier Realty': 'Xem bài & ảnh' }, link: 'https://premierrealty.vn/a/' }])
    files['xl/worksheets/sheet1.xml'] = files['xl/worksheets/sheet1.xml'].replace('<v>11</v>', '')
    expect(parseSheet((n) => files[n] ?? null)).toHaveLength(1)
    files['xl/sharedStrings.xml'] = files['xl/sharedStrings.xml'].replace('Giá bán (tỷ đồng)', 'Giá thuê Net\n(triệu/tháng)')
    expect(parseSheet((n) => files[n] ?? null)[0].row).toHaveProperty('Giá thuê Net (triệu/tháng)', '')
    expect(() => parseSheet(() => '<sheetData></sheetData>')).toThrow(/header row/)
  })
  it('a page: its own facts and full-size photos, never the other homes under it', () => {
    const img = (n: string) => `<img src="https://premierrealty.vn/wp-content/uploads/2026/07/${n}-855x641.jpg">`
    const html = `<title>Bán căn hộ &#8211; Sunwah Pearl</title><b>Loại:</b><i>Căn hộ</i><b>Mã căn:</b><i>35-07-48524</i><b>Phòng ngủ:</b><i>2+1</i><b>Phòng tắm:</b><i>2</i><b>Giá bán</b><i>21.5 tỷ</i><p>Pháp lý: Hợp đồng mua bán</p>${img('a')}${img('a')}${img('b')}<h2>THUỘC DỰ ÁN</h2>${img('other')}`
    const r = parseAgencyPage(html, 'https://premierrealty.vn/a/')
    expect(r.page).toEqual({ url: 'https://premierrealty.vn/a/', code: '35-07-48524', bathrooms: 2, bedroomsLabel: '2+1', priceVnd: 21_500_000_000, papers: 'sale-contract', leaseMonths: null, deal: 'sale', title: 'Bán căn hộ – Sunwah Pearl' })
    const papers = (t: string) => parseAgencyPage(html.replace('Hợp đồng mua bán', t), 'https://premierrealty.vn/a/').page.papers
    expect(papers('Hợp đồng mua bán (HĐMB)')).toBe('sale-contract')
    for (const t of ['Sổ hồng', 'Hợp đồng mua bán, chưa có sổ hồng', 'Sổ hồng: đang chờ cấp', 'Chưa có hợp đồng mua bán', 'Hợp đồng mua bán, đã có sổ']) expect(papers(t)).toBe('unclear')
    expect(parseAgencyPage(html.replace('THUỘC DỰ ÁN', 'Khác'), 'https://premierrealty.vn/a/')).toMatchObject({ page: { code: null }, photos: [] })
    const rental = parseAgencyPage(html.replace('Giá bán', 'Giá thuê').replace('21.5 tỷ', '53.5 triệu').replace('Pháp lý: Hợp đồng mua bán', 'Giá thuê áp dụng cho hợp đồng thuê 12 tháng'), 'https://premierrealty.vn/b/').page
    expect(rental).toMatchObject({ deal: 'rent', priceVnd: 53_500_000, leaseMonths: 12, papers: null })
    expect(r.photos.map((p) => p.full)).toEqual(['https://premierrealty.vn/wp-content/uploads/2026/07/a.jpg', 'https://premierrealty.vn/wp-content/uploads/2026/07/b.jpg'])
  })
})
