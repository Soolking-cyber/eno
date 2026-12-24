/**
 * PREMIER REALTY (premierrealty.vn, Ho Chi Minh City) — apartments for sale and FOR RENT, from the agency's own spreadsheets (owner,
 * 2026-12-24: "onboard a new partner, this is a high end real estate company … we upload their inventory after that through
 * the same workflow via xlsx file"). Pure: the I/O is scripts/import-premier-realty.ts.
 *
 * A sheet is all sales ("Giá bán (tỷ đồng)") or all rentals ("Giá thuê Net (triệu/tháng)"): its price column says which.
 * ⛔ WHERE THE SHEET AND THE AGENCY'S PAGE DISAGREE ON THE PRICE, THE SHEET WINS (owner, 2026-12-24: "follow sheet"): it is the
 * list they send, the page can be months old. The run prints each difference (sheetWarnings).
 *
 * ONE ROW OF THE SHEET IS ONE LISTING. The sheet gives the facts; the agency's page it links gives the photos, the code, the
 * bathrooms, the layout and the papers. The two or three sentences that sell the home are written per apartment (copy.json in
 * the research folder, never in this repo) and checked here against those facts.
 *
 * ⛔ NOTHING IS GUESSED. A row without a price, a size, a tower, a direction this module can read, or an agency page is held and
 * the run says why. A number in the written copy that is not one of the row's own facts holds it too (copyProblem).
 * ⛔ THE EXACT FLOOR IS NEVER PRINTED: with the tower and the layout it names one front door. The page says a band (floorBand).
 * ⛔ "ALL-IN" AND "NET" ARE THE AGENCY'S TERMS and decide who pays the taxes and fees, so the price section always says which
 * one it is and sends the buyer to the agency for the list. Never a claim of what is covered.
 * ⚠️ [en, vi] PAIRS, not `{ en, vi }` literals: gen-ui-strings.mjs harvests those as interface copy, and this is listing text.
 */
import { buildSearchText } from './fold'
import { REVER_BUILDINGS } from '../generated/rever-buildings'
import { listingMoneyFor, roomAttributes } from './taxonomy'

export const PREMIER = {
  handle: 'premierrealty',
  name: 'Premier Realty',
  email: 'support+premierrealty@eno.vn',
  site: 'https://premierrealty.vn',
  /** The office its contact page prints (read 2026-12-24): the storefront's address, never in a listing text. */
  address: 'Rainbow Office, 10-12 D8, Saigon Pearl Villas, 92 Nguyễn Hữu Cảnh, Bình Thạnh, Thành phố Hồ Chí Minh',
} as const

type Pair = readonly [en: string, vi: string]
const pick = (p: Pair, lang: Lang) => p[lang === 'en' ? 0 : 1]
export type Lang = 'en' | 'vi'

// ─── the buildings ──────────────────────────────────────────────────────────────────────────────

/** What a building's own section says: only what the agency's project page states (read 2026-12-24). */
type Building = { key: string; name: string; district: Pair; about: Pair; towers: Readonly<Record<string, string>> }
export const PREMIER_BUILDINGS: readonly Building[] = [{
  key: 'sunwah-pearl',
  name: 'Sunwah Pearl',
  district: ['Binh Thanh District', 'Quận Bình Thạnh'],
  towers: { white: 'White House', silver: 'Silver House', golden: 'Golden House' },
  about: [
    'Three towers on the Saigon River by Hong Kong’s Sunwah Group, completed in 2020, next to Thủ Thiêm Bridge and minutes from District 1. Residents share a pool, outdoor barbecue area and children’s playground on the podium, with a gym, yoga room and supermarket in the complex.',
    'Ba tòa tháp bên sông Sài Gòn do Tập đoàn Sunwah (Hồng Kông) phát triển, bàn giao năm 2020, ngay cạnh cầu Thủ Thiêm và cách Quận 1 vài phút di chuyển. Cư dân có hồ bơi, khu BBQ ngoài trời và sân chơi trẻ em trên khối đế, cùng phòng gym, yoga và siêu thị ngay trong khu.',
  ],
}]

// ─── the sheet ──────────────────────────────────────────────────────────────────────────────────

/** A sheet row by its own column names, as text. */
export type SheetRow = Record<string, string>
/** What the agency's page adds (scripts/import-premier-realty.ts reads it). */
export type PremierPage = { url: string; code: string | null; bathrooms: number | null; bedroomsLabel: string | null; priceVnd: number | null; papers: 'sale-contract' | 'unclear' | null; leaseMonths: number | null; deal: 'sale' | 'rent' | null; title: string }

export type PremierDeal = 'sale' | 'rent'
export type PremierUnit = {
  deal: PremierDeal
  code: string
  url: string
  building: Building
  tower: string
  price: number
  priceKind: 'all-in' | 'net'
  bedrooms: number
  /** "2PN+1": a flexible extra room. */
  plusOne: boolean
  bathrooms: number | null
  areaM2: number
  floor: number
  garden: boolean
  door: Direction
  balcony: Direction
  papers: 'sale-contract' | 'red-pink-book' | null
  /** The lease the agency's page says its rent is for. */
  leaseMonths: number | null
  /** The cells the written copy describes: copy.json repeats it, so a home whose tower, view, garden or floor band changed is held for new text. */
  basis: string
}

const DIRECTIONS = {
  east: ['east', 'Đông'], west: ['west', 'Tây'], south: ['south', 'Nam'], north: ['north', 'Bắc'],
  northeast: ['northeast', 'Đông Bắc'], southeast: ['southeast', 'Đông Nam'], northwest: ['northwest', 'Tây Bắc'], southwest: ['southwest', 'Tây Nam'],
} as const satisfies Record<string, Pair>
export type Direction = keyof typeof DIRECTIONS

const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').replace(/đ/gi, 'd').toLowerCase().replace(/\s+/g, ' ').trim()
const DIRECTION_BY_VI = new Map(Object.entries(DIRECTIONS).map(([k, [, vi]]) => [fold(vi), k as Direction]))
/** A cell's number: Excel writes 9.2 as "9.1999999999999993". */
const num = (s: string | undefined): number | null => {
  const t = (s ?? '').trim().replace(',', '.')
  return /^\d+(?:\.\d+)?$/.test(t) ? Math.round(Number(t) * 1000) / 1000 : null
}

/** Each deal's price column, its unit in đồng, and the band outside which a figure is a slipped decimal, not a price. */
export const PRICE_COLUMNS = {
  sale: { column: 'Giá bán (tỷ đồng)', unit: 1_000_000_000, min: 1, max: 500 },
  rent: { column: 'Giá thuê Net (triệu/tháng)', unit: 1_000_000, min: 5, max: 500 },
} as const satisfies Record<PremierDeal, { column: string; unit: number; min: number; max: number }>
/** Sunwah Pearl's garden homes are on floor 7 of the sheet. */
const GARDEN_MAX_FLOOR = 10

/** One sheet row and its page → the apartment, or every reason it cannot be listed. `statedPapers`: what a person read (copy.json). */
export function readUnit(row: SheetRow, page: PremierPage | null, statedPapers?: PremierUnit['papers']): { unit: PremierUnit } | { problems: string[] } {
  const problems: string[] = []
  // The sheet does not name its building, so the agency's page must: a home in one this table lacks is held, never filed here.
  const building = PREMIER_BUILDINGS.find((b) => fold(page?.title ?? '').includes(fold(b.name)))
  if (!building) return { problems: [`the agency's page "${page?.title ?? '(none)'}" names no building PREMIER_BUILDINGS knows — add it first`] }
  const cell = (k: string) => (row[k] ?? '').trim()
  const tower = Object.hasOwn(building.towers, fold(cell('Tòa'))) ? building.towers[fold(cell('Tòa'))] : null
  if (!tower) problems.push(`tower "${cell('Tòa')}" is not one of ${Object.values(building.towers).join(', ')}`)
  const deal: PremierDeal = Object.hasOwn(row, PRICE_COLUMNS.rent.column) ? 'rent' : 'sale'
  const col = PRICE_COLUMNS[deal]
  const price = num(cell(col.column))
  if (price === null || price < col.min || price > col.max) problems.push(`price "${cell(col.column)}" (${col.column})`)
  const kind = fold(cell('Loại giá'))
  const priceKind = kind === 'all-in' ? 'all-in' as const : kind === 'net' ? 'net' as const : null
  if (!priceKind || (deal === 'rent' && priceKind !== 'net')) problems.push(`price type "${cell('Loại giá')}" is not one a ${deal} uses`)
  const areaM2 = num(cell('Diện tích (m²)'))
  if (areaM2 === null || areaM2 < 20 || areaM2 > 1000) problems.push(`size "${cell('Diện tích (m²)')}" m²`)
  const bedrooms = num(cell('Phòng ngủ').replace(/\+1$/, ''))
  if (bedrooms === null || !Number.isInteger(bedrooms) || bedrooms < 1 || bedrooms > 6) problems.push(`bedrooms "${cell('Phòng ngủ')}"`)
  const floor = num(cell('Tầng'))
  if (floor === null || !Number.isInteger(floor) || floor < 1 || floor > 90) problems.push(`floor "${cell('Tầng')}"`)
  const door = DIRECTION_BY_VI.get(fold(cell('Hướng cửa chính')))
  const balcony = DIRECTION_BY_VI.get(fold(cell('Hướng ban công')))
  if (!door || !balcony) problems.push(`directions "${cell('Hướng cửa chính')}" / "${cell('Hướng ban công')}"`)
  // Every home so far is "Đầy đủ" (fully furnished); any other word is mapped here first, never published as furnished.
  if (fold(cell('Nội thất')) !== 'day du') problems.push(`furnishing "${cell('Nội thất')}" is not mapped yet`)
  // A garden home stands on the pool deck; "không có sân vườn", or a garden high up, is not one, and its floor band would be wrong.
  const extra = fold(cell('Đặc điểm khác'))
  const garden = extra === 'co san vuon'
  if (extra && !garden) problems.push(`"${cell('Đặc điểm khác')}" is a feature this module does not know yet`)
  if (garden && floor !== null && floor > GARDEN_MAX_FLOOR) problems.push(`a garden on floor ${floor}: not the pool deck, read the page`)
  const papers = deal === 'rent' ? null : statedPapers ?? page?.papers ?? null // a tenant is told no title
  if (papers === 'unclear') problems.push('the page\'s ownership papers are not a plain sale contract: read it and state "papers" in copy.json')
  const pageBeds = /^\d/.exec(page?.bedroomsLabel ?? '')?.[0]
  if (pageBeds && bedrooms !== null && Number(pageBeds) !== bedrooms) problems.push(`the sheet says ${bedrooms} bedrooms, the agency's page ${page!.bedroomsLabel}`)
  if (page && page.deal !== deal) problems.push(`the sheet is a ${deal} list, the agency's page is ${page.deal ? `a ${page.deal}` : 'neither'}: wrong link?`)
  const ratio = page?.priceVnd && price !== null ? (price * col.unit) / page.priceVnd : 1
  if (ratio > 2 || ratio < 0.5) problems.push(`the sheet's price is ${ratio.toFixed(1)}× the agency's page: a slipped decimal?`)
  if (!page?.code) problems.push('no agency page with a listing code')
  if (problems.length) return { problems }
  return {
    unit: {
      deal, code: page!.code!, url: page!.url, building, tower: tower!, price: Math.round(price! * col.unit), priceKind: priceKind!,
      bedrooms: bedrooms!, plusOne: /\+\s?1/.test(`${cell('Phòng ngủ')} ${page!.bedroomsLabel ?? ''}`), bathrooms: page!.bathrooms,
      areaM2: areaM2!, floor: floor!, garden,
      door: door!, balcony: balcony!, papers: papers === 'unclear' ? null : papers, // The page's lease goes with the page's rent: beside another rent it is not a term anyone stated.
      leaseMonths: deal === 'rent' && page!.priceVnd === Math.round(price! * col.unit) ? page!.leaseMonths : null,
      basis: [cell('Tòa'), cell('View'), cell('Đặc điểm khác'), floorBand({ floor: floor!, garden }, 'en')].map((s) => s.normalize('NFC').replace(/\s+/g, ' ')).join(' | '),
    },
  }
}

/** What the agency should be asked, but is no reason to hold: its page's price, and the sheet's own price per m². */
export function sheetWarnings(row: SheetRow, u: PremierUnit, page: PremierPage | null): string[] {
  const vnd = (n: number) => n.toLocaleString('en-US')
  const out = page?.priceVnd != null && Math.abs(page.priceVnd - u.price) > 1 ? [`the sheet says ${vnd(u.price)} đ, the agency's page ${vnd(page.priceVnd)} đ (the sheet is used)`] : []
  const stated = num(row['Đơn giá (triệu/m²)'])
  const real = u.price / u.areaM2 / 1_000_000
  if (u.deal === 'sale' && stated !== null && Math.abs(stated - real) > 1) out.push(`the sheet says ${stated} triệu/m², price ÷ size is ${real.toFixed(1)}`)
  return out
}

// ─── the text ───────────────────────────────────────────────────────────────────────────────────

/** The written part of one listing, per language (copy.json, keyed by code). */
export type PremierCopy = Record<Lang, { title: string; lead: string; points: string[]; view: string }> & { basis: string; papers?: PremierUnit['papers'] }

/** Sales noise a premium page does without, and claims nobody can check. */
const HYPE = /\b(?:best|cheapest|super|unbeatable|guaranteed?|million[- ]dollar|once[- ]in[- ]a[- ]lifetime|don['’]t miss|hot deal|perfect investment)\b|siêu phẩm|siêu hot|rẻ nhất|đẹp nhất|có một không hai|triệu đô|sinh lời|cam kết|duy nhất|!/iu
const numbersIn = (s: string) => (s.match(/\d+(?:[.,]\d+)*/g) ?? []).map((n) => n.replace(',', '.'))

/** Why this copy may not be published for this apartment, or null. */
export function copyProblem(u: PremierUnit, c: PremierCopy | undefined): string | null {
  if (!c) return 'no written copy yet (copy.json)'
  if (c.basis !== u.basis) return `the text was written for "${c.basis}", the sheet now says "${u.basis}" — read it again`
  const facts = new Set([String(u.areaM2), String(u.bedrooms), String(u.bathrooms ?? ''), '1'])
  for (const lang of ['en', 'vi'] as const) {
    const t = c[lang]
    if (!t?.title || !t.lead || !t.view || !Array.isArray(t.points) || t.points.length < 2) return `${lang}: the title, lead, view and at least two points are all needed`
    const all = [t.title, t.lead, t.view, ...t.points]
    const hype = all.map((s) => HYPE.exec(s)?.[0]).find(Boolean)
    if (hype) return `${lang}: "${hype}" is sales noise`
    // "Quận 1" / "District 1" is a place, "+1" the flexible room, "Metro 1" the line: all are the fact '1'. Landmark 81 is a tower's name.
    const odd = all.map((s) => s.replace(/Landmark 81/g, 'Landmark')).flatMap(numbersIn).find((n) => !facts.has(n))
    if (odd) return `${lang}: "${odd}" is not one of this apartment's facts`
    // A fact in the wrong place is still wrong: the bathroom count as bedrooms, or any floor number (header).
    const beds = all.flatMap((s) => [...s.matchAll(/(\d+)(?:\s?\+\s?1)?[\s-]?(?:bed(?:room)?s?(?!\p{L})|PN(?!\p{L})|phòng ngủ)/giu)]).find((m) => Number(m[1]) !== u.bedrooms)
    if (beds) return `${lang}: "${beds[0]}", but this home has ${u.bedrooms}`
    const onFloor = all.map((s) => /(?<![-\p{L}])(?:floor|tầng|lầu)\s*\d+(?![\d.,]*[\s-]?bed)|\d+(?:st|nd|rd|th)[\s-]floor/iu.exec(s)?.[0]).find(Boolean)
    if (onFloor) return `${lang}: "${onFloor}" names the floor`
    if (t.title.length > 75) return `${lang}: the title is ${t.title.length} characters, over 75`
    if (u.deal === 'rent' && !/for rent|cho thuê/iu.test(t.title)) return `${lang}: the title does not say the home is for rent`
    if (!t.title.includes(u.building.name)) return `${lang}: the title does not name ${u.building.name}`
  }
  return null
}

/** The floor as a band (header). A home on the pool deck says so. */
export function floorBand(u: Pick<PremierUnit, 'floor' | 'garden'>, lang: Lang): string {
  if (u.garden) return lang === 'en' ? 'Garden level' : 'Tầng sân vườn'
  if (u.floor < 10) return lang === 'en' ? 'Below 10' : 'Dưới tầng 10'
  const low = Math.floor(u.floor / 10) * 10
  return lang === 'en' ? `Between ${low} and ${low + 9}` : `Từ ${low} đến ${low + 9}`
}

const PAPERS: Record<'sale-contract' | 'red-pink-book', Pair> = {
  'sale-contract': ['Sale and purchase contract', 'Hợp đồng mua bán'],
  'red-pink-book': ['Title deed (pink book)', 'Sổ hồng'],
}
const PRICE_TERMS: Record<PremierUnit['priceKind'], Pair> = {
  'all-in': [
    'All-in price. Ask Premier Realty for the list of taxes and fees it covers.',
    'Giá all-in. Hãy hỏi Premier Realty danh sách thuế, phí đã bao gồm trong giá.',
  ],
  net: [
    'Net price: the amount the owner receives. Ask Premier Realty for the full cost with transfer taxes and fees.',
    'Giá net: số tiền chủ nhà thực nhận. Hãy hỏi Premier Realty tổng chi phí gồm thuế, phí sang tên.',
  ],
}

const NET_RENT: Pair = [
  'Net rent per month. Ask Premier Realty which taxes and fees, such as the management fee, come on top.',
  'Giá thuê net mỗi tháng. Hãy hỏi Premier Realty những khoản thuế, phí tính thêm, chẳng hạn phí quản lý.',
]

export function premierDescription(u: PremierUnit, c: PremierCopy, lang: Lang): string {
  const en = lang === 'en'
  const t = c[lang]
  // ⚠️ The view is a point, not a table row: beside a value this long a phone breaks the one-word label ("Vie / w", 2026-12-24).
  const facts: Pair[] = [
    ['Tower', 'Tòa'], ['Floor', 'Tầng'], ['Balcony faces', 'Hướng ban công'], ['Front door faces', 'Hướng cửa chính'],
    ['Ownership papers', 'Pháp lý'], ['Listing code', 'Mã tin'],
  ]
  const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)
  const values = [u.tower, floorBand(u, lang), cap(pick(DIRECTIONS[u.balcony], lang)), cap(pick(DIRECTIONS[u.door], lang)), u.papers ? pick(PAPERS[u.papers], lang) : null, u.code]
  return [
    t.lead,
    `# ${en ? 'What makes it special' : 'Điểm nổi bật'}\n${[`${en ? 'View' : 'Tầm nhìn'}: ${t.view}`, ...t.points].map((p) => `- ${p}`).join('\n')}`,
    `# ${en ? 'The details' : 'Thông tin căn hộ'}\n${facts.flatMap((f, i) => (values[i] ? [`${pick(f, lang)}: ${values[i]}`] : [])).join('\n')}`,
    `# ${u.deal === 'rent' ? (en ? 'Rent' : 'Giá thuê') : en ? 'Price' : 'Giá bán'}\n${pick(u.deal === 'rent' ? NET_RENT : PRICE_TERMS[u.priceKind], lang)}${u.leaseMonths ? (en ? ` The rent is for a ${u.leaseMonths}-month lease.` : ` Giá áp dụng cho hợp đồng thuê ${u.leaseMonths} tháng.`) : ''}`,
    `# ${en ? `Life at ${u.building.name}` : `Cuộc sống tại ${u.building.name}`}\n${pick(u.building.about, lang)}`,
    u.deal === 'rent' ? `# ${en ? 'Before you sign' : 'Trước khi ký hợp đồng'}\n${en
      ? 'Ask Premier Realty to confirm the deposit, the lease length, the move-in date and the furniture list in writing.'
      : 'Hãy nhờ Premier Realty xác nhận bằng văn bản tiền cọc, thời hạn thuê, ngày nhận nhà và danh sách nội thất.'}` : `# ${en ? 'Buying as a foreigner' : 'Người nước ngoài mua nhà'}\n${en
      ? 'Foreign buyers can own an apartment in Vietnam for 50 years, within a limit for each building. Ask Premier Realty whether this home is open to foreign buyers.'
      : 'Người nước ngoài được sở hữu căn hộ tại Việt Nam trong 50 năm, trong giới hạn của từng tòa nhà. Hãy hỏi Premier Realty căn này có bán cho người nước ngoài hay không.'}`,
    `# ${en ? 'See it in person' : 'Hẹn xem nhà'}\n${en
      ? 'Message Premier Realty here on eno with a day that suits you to arrange a private viewing.'
      : 'Nhắn tin cho Premier Realty ngay trên eno ngày bạn thuận tiện để hẹn buổi xem nhà riêng.'}`,
  ].join('\n\n')
}

export type PremierRow = {
  externalId: string; title: string; titleVi: string; description: string; descriptionVi: string
  price: number; priceUnit: string; currency: '₫'; negotiable: false; listingType: 'sell' | 'rent'; subcategorySlug: 'apartment' | 'apartment-rental'
  city: string; district: string; location: string; lat: number; lng: number; buildingKey: string
  areaM2: number; attributes: string; facetTokens: null; searchText: string
}
/** The category each deal is filed in (the script looks its id up). */
export const PREMIER_CATEGORY = { sale: 'property', rent: 'rentals' } as const satisfies Record<PremierDeal, string>
export const premierExternalId = (code: string) => `${PREMIER.handle}:${code}`

/** The listing row (storefront, category, photos, rank and publish state are the script's). */
export function stagePremier(u: PremierUnit, c: PremierCopy): PremierRow {
  const pin = REVER_BUILDINGS[u.building.key as keyof typeof REVER_BUILDINGS]
  const district = u.building.district[1]
  const rent = u.deal === 'rent'
  const kind = rent ? { listingType: 'rent', subcategorySlug: 'apartment-rental' } as const : { listingType: 'sell', subcategorySlug: 'apartment' } as const
  /** ⛔ ALL STRINGS — attr-match.ts filters with a substring `"key":"value"`. */
  const attrs: Record<string, string> = {
    ...(JSON.parse(roomAttributes({ bedrooms: u.bedrooms, bathrooms: u.bathrooms }) ?? '{}') as Record<string, string>),
    furnishing: 'fully', ...(rent ? {} : { direction: u.door }), // a rental has no direction filter
     ...(u.papers ? { legalStatus: u.papers } : {}),
  }
  return {
    externalId: premierExternalId(u.code),
    title: c.en.title, titleVi: c.vi.title,
    description: premierDescription(u, c, 'en'), descriptionVi: premierDescription(u, c, 'vi'),
    price: u.price, priceUnit: listingMoneyFor({ categorySlug: PREMIER_CATEGORY[u.deal], ...kind }).priceUnit,
    currency: '₫', negotiable: false, // big-ticket: no offer button (owner, 2026-12-22)
    ...kind,
    city: 'Hồ Chí Minh', district, location: `${u.building.name}, ${district}`,
    lat: pin.lat, lng: pin.lng, buildingKey: pin.slug,
    areaM2: u.areaM2, attributes: JSON.stringify(attrs), facetTokens: null,
    /** ⚠️ title and titleVi FIRST, as every importer writes it (import-i18n.ts rebaseSearchText relies on it). */
    searchText: buildSearchText([c.en.title, c.vi.title, u.building.name, u.tower, district, u.building.district[0], PREMIER.name,
      rent ? 'apartment condo for rent cho thuê căn hộ chung cư cao cấp' : 'apartment condo for sale bán căn hộ chung cư cao cấp']),
  }
}

export type PremierSeller = { id: string; ownerId: string | null; ownerEmail: string | null; officialPartner: boolean; trustScore: number }
/** Why these rows must not go on this storefront, or null: handle AND owner email AND official partner. */
export function premierSellerRefusal(s: PremierSeller | null): string | null {
  if (!s) return `no storefront "${PREMIER.handle}" yet — scripts/register-partner-seller.mjs ${PREMIER.handle} --apply`
  if (!s.ownerId || (s.ownerEmail ?? '').toLowerCase() !== PREMIER.email) return `the "${PREMIER.handle}" storefront (${s.id}) is owned by ${s.ownerEmail ?? 'nobody'}, not ${PREMIER.email}`
  return s.officialPartner ? null : `the "${PREMIER.handle}" storefront (${s.id}) is not an official partner yet`
}
