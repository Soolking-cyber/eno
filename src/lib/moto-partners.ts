/**
 * eno's MOTORBIKE RENTAL PARTNERS (owner, 2026-11-22): The Extra Mile and Saigon Scooter Centre, both in Ho Chi Minh City's
 * old District 2, written ONCE on each shop's own storefront, then the admin's to manage.
 *
 * Owner, 2026-11-22: "https://saigonscootercentre.com/ssc-rentals/ https://theextramile.co/premium-motorbike-rental/ import
 * these 2 as partners and their offering with clear prices and terms". Same shape as the car partners (car-partners.ts,
 * 2026-11-17): official partner, chat-only, an eno-held login (support+<handle>@eno.vn), the home strip and Partner inbox.
 * Blvck (blvck-listing.ts) stays eno's other motorbike partner; the 22 Extra Mile rows the vehicle importer fetched before
 * 2026-11-04 stay retired ('stale', seller vehicle-import-seller-theextramile) — these are new rows on a new storefront.
 *
 * …and HIMOTO (owner, 2026-11-30: "https://himoto.com.vn/ imort their offerings as a partner all properly with detailed
 * descriptions and full logos"), the first one in HÀ NỘI: six shops, Honda and VinFast scooters by the day or month, and a
 * rent-to-own plan. Its section below; its listings are pinned at its Old Quarter shop.
 *
 * …and DUNG MOTORBIKES (owner, 2026-12-25: "onboard one more partner https://dungmotorbikes.com/"), a District 4 mechanic's
 * shop renting by the day and the month, with one-way returns. Its section below.
 *
 * …and XE TỐT XUÂN HẠNH (owner, 2026-12-29: "https://chothuexemaysaigon.com/en/ … import 2 new partners properly"), a Phú Nhuận
 * shop ("Mr Hanh") with 17 models priced in đồng. Its section below.
 *
 * …and PHUONG NAM MOTOBIKE (owner, 2026-12-29: "add to partner and add all offerings"), Hà Nội's Old Quarter. ⚠️ Its storefront is
 * the shop's OWN account (it signed up itself that day), not an eno-held login: PartnerAccount below. Its section below.
 *
 * Pure — the I/O is scripts/import-moto-partners.ts.
 *
 * ⛔ EVERY PRICE AND TERM IS THE SHOP'S OWN, READ OFF ITS SITE ON 2026-11-22 (research kept in
 * ~/eno-moto-partners-2026-11-22/<research>/data.json; the importer refuses a run whose research disagrees with a price
 * below). Nothing is completed or guessed: a term the shop does not state is not printed.
 *
 * ⛔ THE EXTRA MILE CONTRADICTS ITSELF, SO ONLY WHAT AGREES IS PRINTED. Each bike's own page gives a first-day price, a
 * month and a deposit; the site's city and road-trip price TABLES give totals by length. Where a table's month (or first
 * day) equals the bike page's, its 2-day / week / fortnight figures are printed; where it does not (city: XR 150, ADV 150,
 * ADV 160 — 5.7–6.4 M in the table against 6–7 M on the page; road trip: every bike but the Versys and the CB500X, 1–3
 * USD a day lower in the table), only the bike page's own figures are, and the listing says longer rentals cost less.
 *
 * ⛔ SAIGON SCOOTER CENTRE IS ONE LISTING, NOT THREE: its rentals page shows ONE photo of each scooter, and a rental needs 3
 * distinct photos (publish-guard.ts minPhotosFor — an admin's edit re-checks it, so fewer would be uneditable). Its three
 * photos are one of each scooter; the title names all three, cheapest first, and the card's price is that one's.
 * Its Terms page is for its guided TOURS (a 950 USD deposit per person), not the rentals: none of it is printed here.
 *
 * ⛔ PRICES IN US DOLLARS STAY IN DOLLARS IN THE TEXT. A listing price is đồng (taxonomy.ts listingMoneyFor), so a listing
 * priced only in dollars (SSC, and The Extra Mile's three road-trip-only bikes) is converted at run time at the rate the
 * importer reads once (honeycomb-listing.ts usdToVnd / vndPerUsdFrom, as Saigon Cribs), and the text says so.
 *
 * ⛔ NO PHONE, LINK, EMAIL OR STREET ADDRESS IN A LISTING TEXT (assertCleanTexts, on an admin's later edit too): the
 * address is the storefront's (Seller.location). ⛔ A 'Label: value' table needs 3+ lines whose labels start with a LETTER
 * (rich-text-blocks.ts): "Two days", not "2 days".
 *
 * ⛔ ONLY ENGLISH AND VIETNAMESE ARE WRITTEN HERE; Reach's daily Haiku job writes the nine other languages.
 */
import { buildFacetTokens } from './facet-tokens'
import { buildSearchText } from './fold'
import { usdToVnd } from './honeycomb-listing'
import { listingMoneyFor } from './taxonomy'
import { formatMoneyFull } from './vnd'

export type MotoPartnerHandle = 'theextramile' | 'saigonscootercentre' | 'himoto' | 'dungmotorbikes' | 'xetotxuanhanh' | 'phuong-nam-motobike'
type Lang = 'en' | 'vi'

const READ_EN = '22 November 2026'
const READ_VI = '22/11/2026'
const dong = (n: number, lang: Lang) => formatMoneyFull(n, '₫', lang)
const section = (heading: string, lines: readonly string[]) => `# ${heading}\n${lines.join('\n')}`
const bullets = (items: readonly string[]) => items.map((i) => `- ${i}`)

/** The run's dollar rate (the importer reads it once) and the day it was read, for the text that names it. */
export type Fx = { vndPerUsd: number; dayEn: string; dayVi: string }

/**
 * ⛔ EVERY PRICE IS SHOWN IN ĐỒNG (owner, 2026-11-22: "same as saigon cribs vnd prices shown, use card price"): a figure
 * the shop sets in US dollars is converted at the run's one rate, to the nearest 10,000 đ — the same conversion as the
 * card price — and no dollar figure is printed. fxLine says so once on every listing that carries one.
 */
const fromUsd = (n: number, fx: Fx, lang: Lang) => dong(usdToVnd(n, fx.vndPerUsd), lang)

function fxLine(fx: Fx, lang: Lang): string {
  const rate = dong(fx.vndPerUsd, lang)
  return lang === 'en'
    ? `Prices the shop sets in US dollars are shown in đồng at ${rate} per US dollar (${fx.dayEn}), so they are approximate.`
    : `Giá cửa hàng niêm yết bằng đô la Mỹ được quy đổi sang đồng theo tỷ giá ${rate}/USD (${fx.dayVi}), chỉ mang tính tham khảo.`
}

// ── THE EXTRA MILE ─────────────────────────────────────────────────────────────────────────────────────────────────────────

export type ExtraMileBike = {
  /** The bike page's slug (theextramile.co/motorbikes/<slug>/) = its research and photo folder; externalId `theextramile:<slug>`. */
  slug: string
  /** As the shop names it, year range included. */
  name: string
  kind: 'motorbike' | 'ebike'
  transmission: 'automatic' | 'manual'
  /** Engine size or 'electric', as the bike page's specification. */
  engine: string
  /** The licence the bike page asks for ("A (old A2) or IDP 1968 with category A"); 'none' = it says none is needed. */
  licence: 'A' | 'A1' | 'none'
  /** City rental in đồng, off the bike page; `table` only where the site's city table agrees with that page's month. */
  city: { firstDay: number; month: number; deposit: number; table: { d2: number; d7: number; d14: number; waiver30: number } | null } | null
  /** Road trip in US dollars, off the bike page; `table` only where the road-trip table's first day agrees with it. */
  road: { firstDayUsd: number; table: { d7: number; d14: number; d30: number } | null } | null
}

const bike = (slug: string, name: string, kind: ExtraMileBike['kind'], transmission: ExtraMileBike['transmission'], engine: string,
  licence: ExtraMileBike['licence'], city: ExtraMileBike['city'], road: ExtraMileBike['road']): ExtraMileBike =>
  ({ slug, name, kind, transmission, engine, licence, city, road })

/** Cheapest first, as a renter compares them; the e-bikes last. Yamaha WR 155 is on the site with no price: left out. */
export const EXTRA_MILE_BIKES: readonly ExtraMileBike[] = [
  bike('honda-vision-v2-2019-2020', 'Honda Vision v2 (2019-2020)', 'motorbike', 'automatic', '110 cc', 'A1', { firstDay: 280_000, month: 2_800_000, deposit: 4_000_000, table: { d2: 560_000, d7: 1_360_000, d14: 1_960_000, waiver30: 3_394_000 } }, { firstDayUsd: 14, table: null }),
  bike('yamaha-janus-2022', 'Yamaha Janus (2021-2022)', 'motorbike', 'automatic', '125 cc', 'A1', { firstDay: 280_000, month: 2_800_000, deposit: 4_000_000, table: { d2: 560_000, d7: 1_360_000, d14: 1_960_000, waiver30: 3_394_000 } }, { firstDayUsd: 14, table: null }),
  bike('yamaha-freego-s-2021', 'Yamaha Freego S (2021)', 'motorbike', 'automatic', '125 cc', 'A1', { firstDay: 280_000, month: 2_800_000, deposit: 4_000_000, table: { d2: 560_000, d7: 1_360_000, d14: 1_960_000, waiver30: 3_394_000 } }, { firstDayUsd: 17, table: null }),
  bike('kymco-candy-50cc', 'Kymco Candy 50cc (2025-2026)', 'motorbike', 'automatic', '50 cc', 'none', { firstDay: 280_000, month: 2_800_000, deposit: 4_000_000, table: { d2: 560_000, d7: 1_360_000, d14: 1_960_000, waiver30: 3_394_000 } }, { firstDayUsd: 17, table: null }),
  bike('sym-shark-50cc', 'SYM Shark 50cc', 'motorbike', 'automatic', '49 cc', 'none', { firstDay: 280_000, month: 2_800_000, deposit: 4_000_000, table: null }, { firstDayUsd: 17, table: null }),
  bike('honda-lead-125-2017-2021', 'Honda Lead 125 (2017-2021)', 'motorbike', 'automatic', '125 cc', 'A1', { firstDay: 300_000, month: 3_000_000, deposit: 4_000_000, table: { d2: 600_000, d7: 1_460_000, d14: 2_090_000, waiver30: 3_636_000 } }, { firstDayUsd: 17, table: null }),
  bike('honda-pcx-125-2015-2018', 'Honda PCX 125 (2015-2018)', 'motorbike', 'automatic', '125 cc', 'A1', { firstDay: 350_000, month: 3_500_000, deposit: 4_000_000, table: { d2: 700_000, d7: 1_690_000, d14: 2_440_000, waiver30: 4_242_000 } }, { firstDayUsd: 23, table: null }),
  bike('yamaha-nvx-155-abs-version-1-2017-2018', 'Yamaha NVX 155 ABS v1 (2017-2018)', 'motorbike', 'automatic', '155 cc', 'A', { firstDay: 350_000, month: 3_500_000, deposit: 4_000_000, table: { d2: 700_000, d7: 1_690_000, d14: 2_440_000, waiver30: 4_242_000 } }, { firstDayUsd: 23, table: null }),
  bike('honda-winner-x-2022', 'Honda Winner X (2022)', 'motorbike', 'manual', '150 cc', 'A', { firstDay: 350_000, month: 3_500_000, deposit: 4_000_000, table: { d2: 700_000, d7: 1_690_000, d14: 2_440_000, waiver30: 4_242_000 } }, { firstDayUsd: 20, table: null }),
  bike('honda-pcx-150-2019-2020', 'Honda PCX 150 (2019-2020)', 'motorbike', 'automatic', '150 cc', 'A', { firstDay: 450_000, month: 4_500_000, deposit: 4_000_000, table: { d2: 900_000, d7: 2_190_000, d14: 3_130_000, waiver30: 5_454_000 } }, { firstDayUsd: 25, table: null }),
  bike('yamaha-nvx-155-abs-v2-2022', 'Yamaha NVX 155 ABS v2 (2022)', 'motorbike', 'automatic', '155 cc', 'A', { firstDay: 450_000, month: 4_500_000, deposit: 4_000_000, table: { d2: 900_000, d7: 2_190_000, d14: 3_130_000, waiver30: 5_454_000 } }, { firstDayUsd: 25, table: null }),
  bike('honda-vario-160', 'Honda Vario 160 (2023)', 'motorbike', 'automatic', '157 cc', 'A', { firstDay: 450_000, month: 4_500_000, deposit: 4_000_000, table: { d2: 900_000, d7: 2_190_000, d14: 3_130_000, waiver30: 5_454_000 } }, { firstDayUsd: 25, table: null }),
  bike('honda-pcx-160-2022', 'Honda PCX 160 (2022)', 'motorbike', 'automatic', '157 cc', 'A', { firstDay: 550_000, month: 5_500_000, deposit: 4_000_000, table: { d2: 1_100_000, d7: 2_670_000, d14: 3_830_000, waiver30: 6_666_000 } }, { firstDayUsd: 28, table: null }),
  bike('honda-sh-150i-abs-2021', 'Honda SH 150i ABS (2021)', 'motorbike', 'automatic', '150 cc', 'A', { firstDay: 550_000, month: 5_500_000, deposit: 4_000_000, table: { d2: 1_100_000, d7: 2_670_000, d14: 3_830_000, waiver30: 6_666_000 } }, { firstDayUsd: 28, table: null }),
  bike('yamaha-xsr-155-2020', 'Yamaha XSR 155 (2020-2022)', 'motorbike', 'manual', '155 cc', 'A', { firstDay: 550_000, month: 5_500_000, deposit: 4_000_000, table: { d2: 1_100_000, d7: 2_670_000, d14: 3_830_000, waiver30: 6_666_000 } }, { firstDayUsd: 28, table: null }),
  bike('honda-xr-150', 'Honda XR 150', 'motorbike', 'manual', '150 cc', 'A', { firstDay: 600_000, month: 6_000_000, deposit: 4_000_000, table: null }, { firstDayUsd: 25, table: null }),
  bike('honda-adv-150-abs-2021', 'Honda ADV 150 ABS (2021)', 'motorbike', 'automatic', '150 cc', 'A', { firstDay: 600_000, month: 6_000_000, deposit: 4_000_000, table: null }, { firstDayUsd: 28, table: null }),
  bike('adv-160-model-2026', 'Honda ADV 160 (2026)', 'motorbike', 'automatic', '160 cc', 'A', { firstDay: 700_000, month: 7_000_000, deposit: 4_000_000, table: null }, { firstDayUsd: 30, table: null }),
  // Road trips only: the site's city price is "NA". ⛔ The Honda CRF150L (35 USD a day, 150 USD deposit) is NOT here: of
  // its six photos five carry another rental shop's watermark or banners and the sixth is the same bike (photo review,
  // 2026-11-22) — none is The Extra Mile's own, and a rental needs 3. The admin adds it once the shop sends photos.
  bike('kawasaki-versys-x-300', 'Kawasaki Versys X 300', 'motorbike', 'manual', '296 cc', 'A', null, { firstDayUsd: 50, table: { d7: 335, d14: 601, d30: 850 } }),
  bike('honda-cb500x', 'Honda CB500X', 'motorbike', 'manual', '471 cc', 'A', null, { firstDayUsd: 60, table: { d7: 399, d14: 721, d30: 1150 } }),
  // City only: the site says "Not Available" for road trips on its e-bikes.
  bike('vinfast-klara-s-v1-2021-2023', 'VinFast Klara S V1 (2021-2023)', 'ebike', 'automatic', 'electric', 'none', { firstDay: 300_000, month: 3_000_000, deposit: 4_000_000, table: { d2: 600_000, d7: 1_460_000, d14: 2_090_000, waiver30: 3_636_000 } }, null),
  bike('dat-bike-quantum-s3-2024', 'Dat Bike Quantum S3 (2024)', 'ebike', 'automatic', 'electric, 6,000 W', 'A1', { firstDay: 350_000, month: 3_500_000, deposit: 4_000_000, table: { d2: 700_000, d7: 1_690_000, d14: 2_440_000, waiver30: 4_242_000 } }, null),
]

/** The road-trip table's "Start/Finish Different Office" column: 70 USD over the same-office price, on every bike it lists. */
const ONE_WAY_EXTRA_USD = 70

/**
 * The licence line, as each bike's page states it. ⚠️ Ternaries, not an `{ en, vi }` table: scripts/gen-ui-strings.mjs
 * harvests such pairs as interface copy, and these are listing text (commit-gate review, Opus 2026-11-22).
 */
function licenceLine(kind: ExtraMileBike['licence'], lang: Lang): string {
  const en = lang === 'en'
  if (kind === 'none') return en ? 'The shop rents this one without a driving licence.' : 'Cửa hàng cho thuê xe này không cần bằng lái.'
  const cls = kind === 'A' ? (en ? 'class A (formerly A2)' : 'hạng A (trước đây là A2)') : (en ? 'class A1' : 'hạng A1')
  return en
    ? `Licence: ${cls}, or an international driving permit (1968 Convention) with category ${kind}, carried with your home licence.`
    : `Bằng lái: ${cls}, hoặc giấy phép lái xe quốc tế (Công ước 1968) có hạng ${kind}, mang kèm bằng lái gốc.`
}

/**
 * The deposits its site does not print, as the shop asked eno to say (owner, 2026-12-03): a road trip takes 10 to 20 million đồng, a big
 * bike used in the city 20 million. A scooter's city deposit (4 million) is on its own page: `city.deposit`.
 */
export const EXTRA_MILE_DEPOSITS = { road: [10_000_000, 20_000_000], bigBikeCity: 20_000_000 } as const

/** The Extra Mile's terms (FAQ page, read 2026-11-22), one bullet each; `city` / `road` only on a bike rented that way. */
function extraMileTerms(b: ExtraMileBike, fx: Fx, lang: Lang): string[] {
  const en = lang === 'en'
  const out = [
    en ? 'Rider 21 or older. To book: a photo of your passport (VNeID for Vietnamese citizens), your address in Vietnam (a hotel is fine) and a phone number.'
      : 'Người lái từ 21 tuổi. Để đặt xe: ảnh hộ chiếu (người Việt dùng VNeID), địa chỉ tại Việt Nam (khách sạn cũng được) và số điện thoại.',
    licenceLine(b.licence, lang),
    en ? `A pre-deposit of ${fromUsd(100, fx, 'en')} holds the bike and counts toward the rental; it is not refunded if you cancel (${fromUsd(200, fx, 'en')} when the rental starts in Đà Nẵng or Hà Nội).`
      : `Đặt trước ${fromUsd(100, fx, 'vi')} để giữ xe, được trừ vào tiền thuê; không hoàn lại nếu huỷ (${fromUsd(200, fx, 'vi')} nếu nhận xe ở Đà Nẵng hoặc Hà Nội).`,
    en ? 'The security deposit comes back at the end if the bike has no new damage. The shop never keeps a passport or other papers as a deposit.'
      : 'Tiền cọc được hoàn lại khi trả xe nếu xe không có hư hại mới. Cửa hàng không giữ hộ chiếu hay giấy tờ thay tiền cọc.',
    en ? 'Optional damage waiver: the shop pays for crash damage to the bike. It does not cover damage to others, injury, theft or lost accessories.'
      : 'Gói miễn trừ hư hại (tùy chọn): cửa hàng chịu chi phí sửa xe khi va chạm, té ngã. Không bao gồm thiệt hại cho người khác, thương tích, mất cắp hay mất phụ kiện.',
    en ? 'Included: up to 2 helmets, a raincoat, a phone holder, a copy of the registration and the compulsory insurance.'
      : 'Kèm theo: tối đa 2 mũ bảo hiểm, áo mưa, giá đỡ điện thoại, bản sao cà vẹt và bảo hiểm bắt buộc.',
  ]
  if (b.city) out.push(
    en ? `City rentals from 2 days, about 50 km a day (1,500 km a month); extra kilometres at the contract's rate, ${dong(2_000, 'en')} to ${dong(10_000, 'en')} a km.`
      : `Thuê trong thành phố từ 2 ngày, khoảng 50 km/ngày (1.500 km/tháng); km vượt tính theo hợp đồng, ${dong(2_000, 'vi')} đến ${dong(10_000, 'vi')}/km.`,
    en ? 'Free delivery for city rentals of 3 days or more to Thủ Đức (old Districts 2 and 9), Bình Thạnh, Phú Nhuận, Tân Bình and Districts 1, 3, 4 and 7, from 9:30 to 17:00, Monday to Saturday.'
      : 'Giao xe miễn phí cho thuê từ 3 ngày trở lên tại Thủ Đức (Quận 2, Quận 9 cũ), Bình Thạnh, Phú Nhuận, Tân Bình và Quận 1, 3, 4, 7, từ 9:30 đến 17:00, thứ Hai đến thứ Bảy.',
  )
  if (b.road) out.push(
    en ? 'Road trips: no kilometre limit, anywhere in Vietnam but not across the border; the bike is collected at the shop. Ending in another city by arrangement, at least 3 days ahead.'
      : 'Đi phượt: không giới hạn km, đi khắp Việt Nam nhưng không qua biên giới; nhận xe tại cửa hàng. Trả xe ở thành phố khác theo thỏa thuận, báo trước ít nhất 3 ngày.',
  )
  // ⛔ No fuel line on an e-bike: the FAQ's full-tank rule is for petrol bikes, and it states no charging rule
  // (commit-gate review, codex 2026-11-22).
  out.push(
    b.kind === 'ebike'
      ? (en ? 'Back early: half the value of the unused days is refunded, from 2 unused days.' : 'Trả sớm: hoàn 50% giá trị số ngày chưa dùng, từ 2 ngày trở lên.')
      : (en ? 'Return the tank full. Back early: half the value of the unused days is refunded, from 2 unused days.'
        : 'Trả xe đầy bình xăng. Trả sớm: hoàn 50% giá trị số ngày chưa dùng, từ 2 ngày trở lên.'),
    en ? 'Prices include VAT. Pay by card (3% fee), bank transfer or cash. Open 9:00 to 18:00, Monday to Saturday; Sundays by appointment.'
      : 'Giá đã gồm VAT. Thanh toán bằng thẻ (phí 3%), chuyển khoản hoặc tiền mặt. Mở cửa 9:00 đến 18:00, thứ Hai đến thứ Bảy; Chủ nhật theo lịch hẹn.',
  )
  return out
}

export function extraMileTitle(b: ExtraMileBike, lang: Lang): string {
  if (b.kind === 'ebike') return lang === 'en' ? `${b.name} e-scooter rental` : `Cho thuê xe máy điện ${b.name}`
  return lang === 'en' ? `${b.name} motorbike rental` : `Cho thuê xe máy ${b.name}`
}

/** The listing's own price: the city month in đồng, or — road trips only — the first day converted from dollars. */
export function extraMilePrice(b: ExtraMileBike, fx: Fx): { price: number; period: 'monthly' | 'daily'; convertedFromUsd: number | null } {
  if (b.city) return { price: b.city.month, period: 'monthly', convertedFromUsd: null }
  if (!b.road) throw new Error(`${b.slug}: neither a city nor a road-trip price`)
  return { price: usdToVnd(b.road.firstDayUsd, fx.vndPerUsd), period: 'daily', convertedFromUsd: b.road.firstDayUsd }
}

export function extraMileDescription(b: ExtraMileBike, fx: Fx, lang: Lang): string {
  const en = lang === 'en'
  const tx = en ? b.transmission : (b.transmission === 'automatic' ? 'tay ga / tự động' : 'côn tay / số')
  // Vietnamese groups thousands with a DOT: "6,000 W" would read as six watts (commit-gate review, Opus 2026-11-22).
  const engine = en ? b.engine : b.engine.replace('electric', 'điện').replace(/(\d),(\d{3})/g, '$1.$2')
  const ways = b.city && b.road
    ? (en ? 'by the day or month in the city, or for a road trip anywhere in Vietnam' : 'theo ngày hoặc tháng trong thành phố, hoặc đi phượt khắp Việt Nam')
    : b.city ? (en ? 'by the day or month in the city' : 'theo ngày hoặc tháng trong thành phố')
      : (en ? 'for road trips anywhere in Vietnam' : 'đi phượt khắp Việt Nam')
  const intro = en
    ? `${b.name} for rent from The Extra Mile in Ho Chi Minh City, ${ways}. ${engine[0].toUpperCase()}${engine.slice(1)}, ${tx}. Message the shop here on eno with your dates to check availability and book.`
    : `Cho thuê ${b.name} tại The Extra Mile, TP. Hồ Chí Minh, ${ways}. Xe ${engine}, ${tx}. Nhắn tin cho cửa hàng ngay trên eno kèm ngày thuê để kiểm tra lịch xe và đặt xe.`
  const parts = [intro]

  if (b.city) {
    const c = b.city
    const rows = c.table
      ? [
        en ? `Two days: ${dong(c.table.d2, 'en')}` : `Hai ngày: ${dong(c.table.d2, 'vi')}`,
        en ? `One week: ${dong(c.table.d7, 'en')}` : `Một tuần: ${dong(c.table.d7, 'vi')}`,
        en ? `Two weeks: ${dong(c.table.d14, 'en')}` : `Hai tuần: ${dong(c.table.d14, 'vi')}`,
        en ? `One month: ${dong(c.month, 'en')}` : `Một tháng: ${dong(c.month, 'vi')}`,
        en ? `With damage waiver: ${dong(c.table.waiver30, 'en')} a month` : `Kèm miễn trừ hư hại: ${dong(c.table.waiver30, 'vi')}/tháng`,
        en ? `Security deposit: ${dong(c.deposit, 'en')}` : `Tiền cọc: ${dong(c.deposit, 'vi')}`,
      ]
      : [
        en ? `First day: ${dong(c.firstDay, 'en')}` : `Ngày đầu: ${dong(c.firstDay, 'vi')}`,
        en ? `One month: ${dong(c.month, 'en')}` : `Một tháng: ${dong(c.month, 'vi')}`,
        en ? `Security deposit: ${dong(c.deposit, 'en')}` : `Tiền cọc: ${dong(c.deposit, 'vi')}`,
      ]
    const note = c.table
      ? (en ? 'Past a month, the same monthly rate. Totals for the whole period, VAT included.' : 'Trên một tháng: tính theo giá tháng. Giá trọn gói cho cả kỳ thuê, đã gồm VAT.')
      : (en ? 'The longer you rent, the lower the price a day: ask the shop for your dates.' : 'Thuê càng lâu giá mỗi ngày càng thấp: hỏi cửa hàng theo ngày thuê của bạn.')
    parts.push(section(en ? 'City rental' : 'Thuê trong thành phố', [...rows, '', note]))
  }

  if (b.road) {
    const r = b.road
    const [low, high] = EXTRA_MILE_DEPOSITS.road
    const range = en ? `${dong(low, 'en')} to ${dong(high, 'en')}` : `${dong(low, 'vi')} đến ${dong(high, 'vi')}`
    const rows = r.table
      ? [
        en ? `One day: ${fromUsd(r.firstDayUsd, fx, 'en')}` : `Một ngày: ${fromUsd(r.firstDayUsd, fx, 'vi')}`,
        en ? `One week: ${fromUsd(r.table.d7, fx, 'en')}` : `Một tuần: ${fromUsd(r.table.d7, fx, 'vi')}`,
        en ? `Two weeks: ${fromUsd(r.table.d14, fx, 'en')}` : `Hai tuần: ${fromUsd(r.table.d14, fx, 'vi')}`,
        en ? `One month: ${fromUsd(r.table.d30, fx, 'en')}` : `Một tháng: ${fromUsd(r.table.d30, fx, 'vi')}`,
        en ? `Ending in another city: +${fromUsd(ONE_WAY_EXTRA_USD, fx, 'en')}` : `Trả xe ở thành phố khác: +${fromUsd(ONE_WAY_EXTRA_USD, fx, 'vi')}`,
        en ? `Road-trip deposit: ${range}` : `Cọc đi phượt: ${range}`,
        ...(b.city ? [] : [en ? `City deposit: ${dong(EXTRA_MILE_DEPOSITS.bigBikeCity, 'en')}` : `Cọc đi trong thành phố: ${dong(EXTRA_MILE_DEPOSITS.bigBikeCity, 'vi')}`]),
      ]
      : null
    const lines = rows
      ? [...rows, '', en ? 'No kilometre limit. Totals for the whole trip, VAT included.' : 'Không giới hạn km. Giá trọn gói cho cả chuyến, đã gồm VAT.']
      : bullets([
        en ? `From ${fromUsd(r.firstDayUsd, fx, 'en')} a day, no kilometre limit; the longer the trip, the lower the price a day.`
          : `Từ ${fromUsd(r.firstDayUsd, fx, 'vi')}/ngày, không giới hạn km; đi càng lâu giá mỗi ngày càng thấp.`,
        en ? `Security deposit: ${range}; ask the shop for the exact amount.` : `Tiền cọc: ${range}; hỏi cửa hàng số tiền cụ thể.`,
      ])
    parts.push(section(en ? 'Road trip' : 'Thuê đi phượt', lines))
  }

  parts.push(section(en ? 'To rent' : 'Điều kiện thuê', bullets(extraMileTerms(b, fx, lang))))
  // Every bike carries a dollar-set figure (the pre-deposit at least), so every one says how it was converted.
  const told = !b.road ? '' : b.city
    ? (en ? 'Road-trip deposit from the shop, December 2026. ' : 'Tiền cọc đi phượt do cửa hàng cung cấp, tháng 12/2026. ')
    : (en ? 'Deposits from the shop, December 2026. ' : 'Tiền cọc do cửa hàng cung cấp, tháng 12/2026. ')
  parts.push(en ? `Prices and terms as The Extra Mile publishes them, read ${READ_EN}. ${told}${fxLine(fx, 'en')}` : `Giá và điều kiện theo The Extra Mile công bố, cập nhật ${READ_VI}. ${told}${fxLine(fx, 'vi')}`)
  return parts.join('\n\n')
}

// ── SAIGON SCOOTER CENTRE ──────────────────────────────────────────────────────────────────────────────────────────────────

/** Its rentals page, read 2026-11-22: three scooters, US dollars a day, a deposit "applicable" on each (amount not stated). */
export const SSC_SCOOTERS = [
  { key: 'airblade', name: 'Honda Air Blade 110cc', perDayUsd: 10 },
  { key: 'scomadi', name: 'Scomadi TT125i', perDayUsd: 45 },
  { key: 'vespa', name: 'Vintage Vespa', perDayUsd: 75 },
] as const

export const SSC_SLUG = 'scooter-rental'

export function sscTitle(lang: Lang): string {
  return lang === 'en' ? 'Scooter rental: Honda Air Blade, Scomadi TT125i or vintage Vespa' : 'Cho thuê xe tay ga: Honda Air Blade, Scomadi TT125i hoặc Vespa cổ'
}

export function sscDescription(fx: Fx, lang: Lang): string {
  const en = lang === 'en'
  const [ab, sc, ve] = SSC_SCOOTERS
  return [
    en ? 'Three scooters for rent by the day from Saigon Scooter Centre, the classic-scooter workshop in Thủ Đức (old District 2), Ho Chi Minh City. Message the shop here on eno with your dates and the scooter you want.'
      : 'Ba mẫu xe tay ga cho thuê theo ngày tại Saigon Scooter Centre, xưởng xe cổ ở Thủ Đức (Quận 2 cũ), TP. Hồ Chí Minh. Nhắn tin cho cửa hàng ngay trên eno kèm ngày thuê và mẫu xe bạn muốn.',
    section(en ? 'Price a day' : 'Giá thuê mỗi ngày', [
      `${ab.name}: ${fromUsd(ab.perDayUsd, fx, lang)}`,
      `${sc.name}: ${fromUsd(sc.perDayUsd, fx, lang)}`,
      `${en ? ve.name : 'Vespa cổ'}: ${fromUsd(ve.perDayUsd, fx, lang)}`,
      '',
      ...bullets([
        en ? 'The Air Blade and the Scomadi are twist-and-go automatics. The vintage Vespas are the PX150E and other 4-speed manual, kick-start models.'
          : 'Air Blade và Scomadi là xe tay ga tự động. Vespa cổ gồm PX150E và các mẫu số tay 4 cấp, đạp nổ.',
        en ? 'A deposit applies to every scooter: ask the shop for the amount.' : 'Mỗi xe đều có tiền đặt cọc: hỏi cửa hàng số tiền cụ thể.',
        en ? 'One-way rentals ending outside Ho Chi Minh City by arrangement; a collection fee may apply depending on where the scooter is left.'
          : 'Có thể trả xe ngoài TP. Hồ Chí Minh theo thỏa thuận; có thể tính phí thu hồi xe tùy nơi trả.',
        fxLine(fx, lang),
      ]),
    ]),
    section(en ? 'Included' : 'Bao gồm', bullets([
      en ? 'Rider and passenger helmets, a rear luggage rack and straps for your bags.' : 'Mũ bảo hiểm cho người lái và người ngồi sau, baga sau và dây chằng hành lý.',
      en ? 'Notarised copies of the ownership papers and the compulsory third-party insurance.' : 'Bản sao công chứng giấy tờ xe và bảo hiểm trách nhiệm dân sự bắt buộc.',
      en ? 'A workshop check before you collect, a short orientation, and route and riding advice.' : 'Xưởng kiểm tra xe trước khi giao, hướng dẫn sử dụng, tư vấn lộ trình và cách chạy xe.',
      en ? 'Phone and workshop support during the rental if the scooter has a mechanical problem.' : 'Hỗ trợ qua điện thoại và xưởng sửa chữa nếu xe gặp sự cố trong thời gian thuê.',
    ])),
    section(en ? 'To rent' : 'Điều kiện thuê', bullets([
      en ? 'A motorcycle licence from your home country for this size of scooter, and an international driving permit with a motorcycle category recognised in Vietnam, carried together. A car licence alone does not cover a scooter.'
        : 'Bằng lái xe mô tô của nước bạn phù hợp với loại xe, và giấy phép lái xe quốc tế có hạng mô tô được công nhận tại Việt Nam, mang theo cùng nhau. Bằng lái ô tô không thay được bằng lái xe máy.',
      en ? 'Riding experience is essential. If you are unsure whether your licence fits, send the shop a copy before booking.'
        : 'Cần có kinh nghiệm lái xe máy. Nếu chưa chắc bằng lái của bạn có phù hợp, hãy gửi bản sao cho cửa hàng trước khi đặt.',
      en ? 'Open Monday to Saturday, 8:00 to 12:00 and 13:30 to 17:30.' : 'Mở cửa thứ Hai đến thứ Bảy, 8:00 đến 12:00 và 13:30 đến 17:30.',
    ])),
    en ? `Prices and terms as Saigon Scooter Centre publishes them, read ${READ_EN}.` : `Giá và điều kiện theo Saigon Scooter Centre công bố, cập nhật ${READ_VI}.`,
  ].join('\n\n')
}

// ── HIMOTO (HÀ NỘI) ────────────────────────────────────────────────────────────────────────────────────────────────────────

const HIMOTO_READ_EN = '30 November 2026'
const HIMOTO_READ_VI = '30/11/2026'

/**
 * One row of HIMOTO's price table (himoto.com.vn/bang-gia-thue-xe-may/, read 2026-11-30): a band of model years, its
 * deposit, the price A DAY for each total rental length (HIMOTO_DAY_BANDS), and the late fee an hour. The research file
 * (data.json `tables`, parsed from the page's own HTML by parse.py) must say the same, or the run stops.
 */
export type HimotoBand = { years: string; deposit: number; perDay: readonly [number, number, number, number, number, number]; latePerHour: number }
/** The table's columns: the price a day falls with the TOTAL length of the rental and applies to the whole period. */
export const HIMOTO_DAY_BANDS = ['1-4', '5-10', '11-14', '15-20', '21-25', '26-30'] as const

const band = (years: string, deposit: number, perDay: HimotoBand['perDay'], latePerHour: number): HimotoBand => ({ years, deposit, perDay, latePerHour })

/** The three tables a listed model uses, keyed as the page heads them. ⛔ "Xe tay côn" (clutch bikes) names no model: no listing. */
export const HIMOTO_TABLES = {
  'Xe số': [
    band('2017-2022', 1_000_000, [130_000, 100_000, 90_000, 80_000, 70_000, 60_000], 18_000),
    band('2023-2024', 1_000_000, [140_000, 120_000, 110_000, 100_000, 90_000, 80_000], 18_000),
    band('2025-2026', 1_000_000, [160_000, 140_000, 130_000, 120_000, 110_000, 100_000], 18_000),
  ],
  'Xe tay ga': [
    band('2017-2019', 2_000_000, [160_000, 140_000, 120_000, 110_000, 100_000, 90_000], 20_000),
    band('2020-2022', 2_000_000, [180_000, 160_000, 140_000, 130_000, 120_000, 110_000], 25_000),
    band('2023-2024', 2_000_000, [200_000, 180_000, 160_000, 150_000, 140_000, 130_000], 25_000),
    band('2025-2026', 3_000_000, [230_000, 210_000, 190_000, 180_000, 170_000, 160_000], 25_000),
  ],
  'Xe điện': [
    band('2023-2025', 2_000_000, [200_000, 180_000, 160_000, 150_000, 140_000, 130_000], 25_000),
    band('2026', 2_000_000, [230_000, 210_000, 190_000, 180_000, 170_000, 160_000], 25_000),
  ],
} as const satisfies Record<string, readonly HimotoBand[]>
export type HimotoTable = keyof typeof HIMOTO_TABLES

export type HimotoModel = {
  /** externalId `himoto:<slug>` = its research photo folder. */
  slug: string
  /** As the price page names it. */
  name: string
  table: HimotoTable
  /** Only the Evo 200 Lite: the shop's FAQ says it needs no licence, from 16. */
  noLicence?: true
}

/** The price page's six models, in its order (cheapest first). Its "from – to" range is each table's first column. */
export const HIMOTO_MODELS: readonly HimotoModel[] = [
  { slug: 'honda-wave-alpha', name: 'Honda Wave Alpha', table: 'Xe số' },
  { slug: 'honda-vision', name: 'Honda Vision', table: 'Xe tay ga' },
  { slug: 'honda-air-blade', name: 'Honda Air Blade', table: 'Xe tay ga' },
  { slug: 'vinfast-evo-200-lite', name: 'VinFast Evo 200 Lite', table: 'Xe điện', noLicence: true },
  { slug: 'vinfast-evo-grand', name: 'VinFast Evo Grand', table: 'Xe điện' },
  { slug: 'vinfast-feliz-2025', name: 'VinFast Feliz 2025', table: 'Xe điện' },
]

/**
 * The rent-to-own plan (himoto.com.vn/thue-so-huu/, read 2026-11-30): the price a day the page's FAQ gives for each kind of
 * bike (indicative, "tùy xe và gói"), the plan lengths, and the deposit's floor.
 * ⛔ PRICED BY THE MONTH, NOT THE DAY (commit gate, Opus 2026-11-30; owner: "show it with recommended way"): as a `rent` row
 * at 40,000 đ a day it sorted above every real daily rental (feed-query.ts sorts on the raw price, whatever its unit), while
 * it is a 6–24-month plan with a deposit and an approval step. So its card shows the cheapest plan's 30 days (a Wave at
 * 40,000 đ a day: 1,200,000 đ) per month, among the monthly rentals, and the text keeps the shop's own day figures.
 */
export const HIMOTO_OWN = {
  slug: 'rent-to-own',
  wave: [40_000, 70_000],
  vision: [70_000, 100_000],
  electric: [50_000, 70_000],
  months: [6, 9, 12, 18, 24],
  depositFrom: 2_000_000,
} as const

/** The card's month: the cheapest day the FAQ gives, for 30 days (the shop takes payment by the day, week or month). */
export const HIMOTO_OWN_MONTH = HIMOTO_OWN.wave[0] * 30

const himotoFrom = (m: HimotoModel) => HIMOTO_TABLES[m.table][0].perDay[0]
const himotoTo = (m: HimotoModel) => Math.max(...HIMOTO_TABLES[m.table].map((b) => b.perDay[0]))

/** "130,000 / 140,000 / 160,000 đ": one figure per model-year band, the unit once (on the last, as dong() prints it). */
function perBand(ns: readonly number[], lang: Lang): string {
  const bare = (n: number) => dong(n, lang).replace(/\s*[đ₫]$/u, '')
  return [...ns.slice(0, -1).map(bare), dong(ns[ns.length - 1], lang)].join(' / ')
}

export function himotoTitle(m: HimotoModel, lang: Lang): string {
  const en = lang === 'en'
  if (m.table === 'Xe điện') {
    return en ? `${m.name} e-scooter rental in Hanoi${m.noLicence ? ' (no licence needed)' : ''}`
      : `Cho thuê xe máy điện ${m.name} tại Hà Nội${m.noLicence ? ' (không cần bằng lái)' : ''}`
  }
  if (m.table === 'Xe tay ga') return en ? `${m.name} scooter rental in Hanoi` : `Cho thuê xe tay ga ${m.name} tại Hà Nội`
  return en ? `${m.name} motorbike rental in Hanoi` : `Cho thuê xe máy ${m.name} tại Hà Nội`
}

/** The six shops, by area only (⛔ no street address or phone in a listing text: the storefront carries the head office's). */
const SHOPS_EN = 'the Old Quarter (Hoàn Kiếm), Mỹ Đình, Đường Láng (Đống Đa), Giáp Bát (Hoàng Mai), Hà Đông and the An Sinh head office (Từ Liêm)'
const SHOPS_VI = 'Phố Cổ (Hoàn Kiếm), Mỹ Đình, Đường Láng (Đống Đa), Giáp Bát (Hoàng Mai), Hà Đông và trụ sở An Sinh (Từ Liêm)'

/** HIMOTO's rental terms (its policy and how-to-rent pages, read 2026-11-30), one bullet each. */
function himotoTerms(m: HimotoModel, lang: Lang): string[] {
  const en = lang === 'en'
  const ev = m.table === 'Xe điện'
  return [
    m.noLicence
      ? (en ? 'No driving licence needed for this one: riders from 16.' : 'Xe này không cần bằng lái: khách từ 16 tuổi.')
      : (en ? 'Bring a driving licence for this kind of bike.' : 'Mang theo giấy phép lái xe phù hợp với loại xe.'),
    en ? 'To book: your basic details for the contract, and the deposit. The contract is made in two copies, one for each side.'
      : 'Để thuê: thông tin cơ bản để làm hợp đồng và tiền cọc. Hợp đồng lập thành 2 bản, mỗi bên giữ 1 bản.',
    en ? 'Students and travellers with a return flight ticket pay half the deposit.'
      : 'Học sinh, sinh viên và khách có vé máy bay khứ hồi được giảm 50% tiền cọc.',
    en ? 'Each bike comes with 2 helmets and a raincoat; the staff check it with you before you ride off.'
      : 'Mỗi xe kèm 2 mũ bảo hiểm và 1 áo mưa; nhân viên kiểm tra xe cùng bạn trước khi giao.',
    en ? `Delivery: the first kilometre free, then ${dong(10_000, 'en')} a km; more at rush hour, in bad weather or outside opening hours (the shop says so first). The bike is delivered once the deposit is paid and your details confirmed.`
      : `Giao xe tận nơi: 1 km đầu miễn phí, sau đó ${dong(10_000, 'vi')}/km; giờ cao điểm, mưa nắng hoặc ngoài giờ mở cửa có thể cộng thêm (nhân viên báo trước). Chỉ giao xe sau khi đã đặt cọc và thông tin được xác nhận.`,
    en ? 'Return it at any of the six shops: the deposit comes back on the spot once the bike is checked. Sent back through a courier, the courier fee is yours and the deposit is refunded by bank transfer within 60 minutes of the check.'
      : 'Trả xe ở bất kỳ điểm nào trong 6 điểm: nhân viên kiểm tra xe và hoàn cọc ngay. Trả qua người giao: phí giao do khách trả, cửa hàng chuyển khoản hoàn cọc trong 60 phút sau khi kiểm tra.',
    en ? 'The deposit is refunded in full when the bike comes back on time with no damage beyond normal wear. Back early: part of the deposit is kept, as the contract sets. To extend, tell the shop at least a day ahead.'
      : 'Hoàn 100% tiền cọc khi trả xe đúng hạn, không hư hỏng ngoài hao mòn tự nhiên. Trả xe sớm: tiền cọc được khấu trừ một phần theo hợp đồng. Muốn gia hạn, báo trước ít nhất 1 ngày.',
    en ? 'Late return is charged by the hour (the table above); more than 8 hours late counts as a day.'
      : 'Trả xe quá hạn tính phí theo giờ (bảng trên); quá 8 giờ tính thành 1 ngày.',
    en ? 'Normal wear (tyres, brakes, scratches under 2 cm) costs you nothing. A fault of the bike itself (engine, battery, not starting) is the shop\'s to repair, with a replacement bike if needed (except on long rentals).'
      : 'Hao mòn tự nhiên (lốp, phanh, xước nhẹ dưới 2 cm): khách không phải bồi thường. Lỗi kỹ thuật của xe (động cơ, ắc quy, chết máy): cửa hàng chịu chi phí sửa, hỗ trợ xe thay thế nếu cần (trừ khách thuê dài ngày).',
    en ? 'Damage you cause (a fall, a crash, a big scratch, a broken mirror or light, a puncture, flooding) is paid at 100% of the repair invoice; a lost bike or accessory (helmet, raincoat, key) at its full listed value.'
      : 'Lỗi do khách (đổ xe, va chạm, xước lớn, vỡ gương, đèn, thủng lốp, ngập nước): khách trả 100% chi phí sửa theo hóa đơn. Mất xe, mất phụ kiện (mũ, áo mưa, chìa khóa): bồi thường 100% giá trị theo giá công bố.',
    en ? 'You answer for traffic fines and accidents during the rental. The bike may not be pawned, lent or sublet. If it breaks down or you have an accident, tell the shop at once and do not repair it yourself.'
      : 'Khách tự chịu trách nhiệm về vi phạm giao thông, tai nạn trong thời gian thuê. Không cầm cố, thế chấp, cho mượn hoặc cho thuê lại xe. Khi xe hỏng hoặc gặp tai nạn, báo ngay cho cửa hàng, không tự sửa hay thay phụ tùng.',
    ...(ev
      ? [en ? `Free charging 5 times a month for VinFast renters, with a ${dong(2_000_000, 'en')} battery deposit. Going far? Swap to a petrol bike for the day.`
        : `Sạc pin miễn phí 5 lần/tháng cho khách thuê xe điện VinFast, kèm cọc pin ${dong(2_000_000, 'vi')}. Cần đi xa: đổi tạm sang xe xăng trong ngày.`]
      : [en ? 'Renting by the month: a free oil change and check every month.' : 'Thuê theo tháng: miễn phí thay dầu, kiểm tra xe mỗi tháng.']),
    ...(m.table === 'Xe số'
      ? [en ? 'Not happy with it? Swap it within 3 days (newer Waves).' : 'Không hài lòng: đổi xe trong 3 ngày (áp dụng với Wave đời cao).']
      : []),
    // ⛔ "hóa đơn VAT" folds to a banned term (publish-guard: invoice trading), so the Vietnamese names the tax in full.
    en ? 'Pay by bank transfer to the company (preferred) or in cash at the shop; VAT invoices issued. Open 8:00 to 21:00 every day.'
      : 'Ưu tiên chuyển khoản vào tài khoản công ty; tiền mặt chỉ nhận tại cửa hàng. Có xuất hóa đơn giá trị gia tăng. Mở cửa 8:00 đến 21:00 tất cả các ngày.',
  ]
}

export function himotoDescription(m: HimotoModel, lang: Lang): string {
  const en = lang === 'en'
  const bands = HIMOTO_TABLES[m.table]
  const kind = m.table === 'Xe điện'
    ? (en ? 'a VinFast electric scooter' : 'xe máy điện VinFast')
    : m.table === 'Xe tay ga' ? (en ? 'an automatic scooter' : 'xe tay ga') : (en ? 'a gear motorbike (xe số)' : 'xe số')
  const intro = en
    ? `${m.name} for rent from HIMOTO in Hanoi, by the day or by the month: ${kind}. Pick it up at any of HIMOTO's six shops, ${SHOPS_EN}, and return it at any of them, or have it delivered. Message HIMOTO here on eno with your dates to check availability and book.`
    : `Cho thuê ${m.name} tại HIMOTO, Hà Nội, theo ngày hoặc theo tháng: ${kind}. Nhận xe ở bất kỳ cửa hàng nào trong 6 điểm của HIMOTO, ${SHOPS_VI}, trả xe ở điểm nào cũng được, hoặc giao xe tận nơi. Nhắn tin cho HIMOTO ngay trên eno kèm ngày thuê để kiểm tra xe và đặt xe.`
  const lengthLabel = (b: string) => (en ? `From ${b.replace('-', ' to ')} days` : `Thuê ${b} ngày`)
  const table = [
    `${en ? 'Model years' : 'Đời xe'}: ${bands.map((b) => b.years).join(' / ')}`,
    ...HIMOTO_DAY_BANDS.map((b, i) => `${lengthLabel(b)}: ${perBand(bands.map((x) => x.perDay[i]), lang)}`),
    `${en ? 'Deposit' : 'Tiền cọc'}: ${perBand(bands.map((x) => x.deposit), lang)}`,
    `${en ? 'Late fee per hour' : 'Phí quá hạn mỗi giờ'}: ${perBand(bands.map((x) => x.latePerHour), lang)}`,
  ]
  const notes = [
    en ? 'The price a day depends on the total length of the rental and applies to the whole period: from 5 days it is already cheaper than renting day by day. The newer the bike, the higher the price; the shop confirms the exact bike and price before you book. Weekends and public holidays may cost more.'
      : 'Giá mỗi ngày tính theo tổng số ngày thuê, áp cho cả kỳ: thuê từ 5 ngày đã rẻ hơn thuê lẻ. Đời xe càng mới giá càng cao; nhân viên báo giá đúng chiếc xe trước khi đặt. Ngày lễ, cuối tuần giá có thể cộng thêm.',
    ...(m.table === 'Xe tay ga' ? [en ? `Sport versions cost ${dong(20_000, 'en')} a day more.` : `Dòng xe sport tăng thêm ${dong(20_000, 'vi')}/xe so với dòng xe thường.`] : []),
  ]
  return [
    intro,
    section(en ? 'Price a day, by rental length' : 'Giá thuê mỗi ngày theo số ngày thuê', [...table, '', ...notes]),
    section(en ? 'To rent' : 'Điều kiện thuê', bullets(himotoTerms(m, lang))),
    en ? `Prices and terms as HIMOTO publishes them, read ${HIMOTO_READ_EN}; indicative, the shop confirms the price for your bike and dates.`
      : `Giá và điều kiện theo HIMOTO công bố, cập nhật ${HIMOTO_READ_VI}; giá tham khảo, nhân viên báo giá chính xác theo xe và ngày thuê.`,
  ].join('\n\n')
}

export function himotoOwnTitle(lang: Lang): string {
  return lang === 'en' ? 'Rent-to-own motorbike in Hanoi: Honda Wave, Vision or VinFast electric (6 to 24 months)'
    : 'Thuê sở hữu xe máy tại Hà Nội: Honda Wave, Vision hoặc xe điện VinFast (6 đến 24 tháng)'
}

export function himotoOwnDescription(lang: Lang): string {
  const en = lang === 'en'
  const o = HIMOTO_OWN
  const range = ([a, b]: readonly number[]) => (en ? `${dong(a, 'en')} to ${dong(b, 'en')}` : `${dong(a, 'vi')} đến ${dong(b, 'vi')}`)
  const months = en ? `${o.months.slice(0, -1).join(', ')} or ${o.months.at(-1)} months` : `${o.months.slice(0, -1).join(', ')} hoặc ${o.months.at(-1)} tháng`
  return [
    en ? `HIMOTO's rent-to-own plan in Hanoi: pay by the day, the week or the month for ${months}, and once the whole plan is paid on time the bike is yours, with nothing more to pay for it. For people who need their own bike to get to work or to drive for a delivery or ride app. Message HIMOTO here on eno with the bike you want; you can book a visit to see it at one of their six shops.`
      : `Gói thuê sở hữu của HIMOTO tại Hà Nội: đóng theo ngày, tuần hoặc tháng trong ${months}, đóng đủ gói, đúng hạn là xe thuộc về bạn, không phải trả thêm tiền mua xe. Dành cho người cần xe riêng để đi làm, chạy dịch vụ. Nhắn tin cho HIMOTO ngay trên eno kèm mẫu xe bạn muốn; có thể hẹn ngày qua xem xe tại một trong 6 cửa hàng.`,
    section(en ? 'Price a day (indicative)' : 'Giá mỗi ngày (tham khảo)', [
      `Honda Wave: ${range(o.wave)}`,
      `Honda Vision: ${range(o.vision)}`,
      `${en ? 'Electric' : 'Xe điện'} VinFast: ${range(o.electric)}`,
      '',
      en ? `The price depends on the bike and the plan; the deposit is separate. Paid by the month, the cheapest (a Wave at ${dong(o.wave[0], 'en')} a day) comes to ${dong(HIMOTO_OWN_MONTH, 'en')} for 30 days, the price on this listing.`
        : `Giá tùy xe và gói; tiền cọc tính riêng. Đóng theo tháng, gói rẻ nhất (xe Wave ${dong(o.wave[0], 'vi')}/ngày) là ${dong(HIMOTO_OWN_MONTH, 'vi')} cho 30 ngày, giá ghi trên tin này.`,
    ]),
    section(en ? 'Deposit' : 'Tiền cọc', bullets([
      en ? `From ${dong(o.depositFrom, 'en')}; more for a more expensive bike.` : `Từ ${dong(o.depositFrom, 'vi')}; xe giá cao hơn thì cọc nhiều hơn.`,
      en ? `${dong(o.depositFrom, 'en')} of it counts toward buying the bike. The rest comes back when you finish the plan or buy the bike early with every payment on time; a late payment loses that part.`
        : `${dong(o.depositFrom, 'vi')} trong cọc được tính vào tiền mua xe. Phần cọc còn lại được hoàn khi bạn xong gói hoặc mua lại xe và đóng đúng hạn; có kỳ chậm quá hạn thì mất phần này.`,
      en ? 'Hand the bike back midway without buying it, or have it taken back for breaking the contract, and the deposit is lost.'
        : 'Trả xe giữa chừng mà không mua, hoặc xe bị thu hồi do vi phạm hợp đồng, thì mất cọc.',
    ])),
    section(en ? 'Included' : 'Quyền lợi', bullets([
      en ? 'Petrol bikes (Wave, Vision, Air Blade): a free oil change every month and 10% off repairs at the six shops. Buy the bike at any time.'
        : 'Xe xăng (Wave, Vision, Air Blade): thay dầu miễn phí mỗi tháng, giảm 10% sửa chữa tại 6 cơ sở. Mua lại xe bất cứ lúc nào.',
      en ? 'Electric bikes (Evo, Feliz): free charging at the six shops, 30 free battery swaps a month, regular checks and 10% off repairs, a petrol bike for long trips, and free Green SM sign-up. On the 24-month plan the company helps transfer the registration to you.'
        : 'Xe điện (Evo, Feliz): sạc miễn phí tại 6 cơ sở, đổi pin miễn phí 30 lần/tháng, kiểm tra định kỳ, giảm 10% sửa chữa, đi xa thì đổi sang xe xăng, đăng ký Green SM miễn phí. Gói 24 tháng: công ty hỗ trợ sang tên.',
    ])),
    section(en ? 'How it works' : 'Cách thuê', bullets([
      en ? 'Leave your details and pick a day to see the bike. If your application is approved, you sign the contract and take the bike.'
        : 'Để lại thông tin và chọn ngày qua xem xe. Hồ sơ được duyệt thì ký hợp đồng và nhận xe.',
      en ? 'Pay by the day, the week or the month, whichever suits you.' : 'Đóng theo ngày, tuần hoặc tháng, cách nào tiện thì chọn.',
    ])),
    en ? `Prices and terms as HIMOTO publishes them, read ${HIMOTO_READ_EN}.` : `Giá và điều kiện theo HIMOTO công bố, cập nhật ${HIMOTO_READ_VI}.`,
  ].join('\n\n')
}

/** What HIMOTO's research file says (data.json, parsed from its own pages by parse.py). */
export type HimotoResearch = {
  tables?: Record<string, { years: string; deposit: number; perDay: number[]; latePerHour: number }[]>
  models?: { name: string; from: number; to: number }[]
  ownership?: { wave: number[]; vision: number[]; electric: number[]; months: number[]; depositFrom: number | null }
}

/**
 * Why HIMOTO's listings cannot be written from this read of the research, or null: every table this module prints must be
 * the page's own, each model's "from – to" must be its table's first column, and the rent-to-own figures the FAQ's.
 */
export function himotoResearchProblem(r: HimotoResearch | undefined): string | null {
  if (!r?.tables || !r.models || !r.ownership) return 'himoto: the research file has no tables, models or ownership'
  for (const [name, bands] of Object.entries(HIMOTO_TABLES)) {
    if (JSON.stringify(r.tables[name]) !== JSON.stringify(bands)) return `himoto: the "${name}" table — the research says ${JSON.stringify(r.tables[name] ?? null)}, this module says ${JSON.stringify(bands)}`
  }
  if (r.models.length !== HIMOTO_MODELS.length) return `himoto: the price page lists ${r.models.length} models, this module ${HIMOTO_MODELS.length}`
  for (const m of HIMOTO_MODELS) {
    const found = r.models.find((x) => x.name === m.name)
    if (!found) return `himoto: ${m.name} is not on the price page`
    if (found.from !== himotoFrom(m) || found.to !== himotoTo(m)) return `himoto: ${m.name} is ${found.from}–${found.to} a day on the page, ${himotoFrom(m)}–${himotoTo(m)} in its table`
  }
  const o = r.ownership
  const mine = { wave: [...HIMOTO_OWN.wave], vision: [...HIMOTO_OWN.vision], electric: [...HIMOTO_OWN.electric], months: [...HIMOTO_OWN.months], depositFrom: HIMOTO_OWN.depositFrom }
  if (JSON.stringify({ wave: o.wave, vision: o.vision, electric: o.electric, months: o.months, depositFrom: o.depositFrom }) !== JSON.stringify(mine)) {
    return `himoto: rent-to-own — the research says ${JSON.stringify(o)}, this module says ${JSON.stringify(mine)}`
  }
  return null
}

// ── DUNG MOTORBIKES ────────────────────────────────────────────────────────────────────────────────────────────────────────

const DUNG_READ_EN = '25 December 2026'
const DUNG_READ_VI = '25/12/2026'

export type DungBike = {
  /** The bike page's slug (dungmotorbikes.com/bike/<slug>/) = its research and photo folder; externalId `dungmotorbikes:<slug>`. */
  slug: string
  name: string
  gears: 'automatic' | 'semi' | 'manual'
  cc: number
  /** US dollars, off the bike's own page; the month is null where the page prints none. */
  dayUsd: number
  monthUsd: number | null
  /** The page prints that month as "Monthly rental (travel)": the listing says so, never as a plain city month. */
  monthTravel?: true
  /** The bike pages this listing stands for, when it is more than its own slug. */
  pages?: readonly string[]
}

/**
 * Cheapest first. Each price is the bike's OWN page's: the "related bikes" tiles still show older ones (Wave 7 against 6 on its
 * page, Nouvo 9 against 7). Detech Win (2 photos), CB500X (2) and Yamaha FZ (1) are here with fewer than a rental's three (owner,
 * 2026-12-26: "still post them with less photos"; publish-guard.ts ONE_PHOTO_IMPORT_PREFIXES, held equal by the test).
 * The Nouvo 5 SX is 125 cc (Yamaha, 2014-10-28 release); the shop's page and address say 135cc, the older Nouvo LX's size (125 confirmed by the owner, 2026-12-26).
 * The Wave RSX, the older Wave and the Blade have 1 to 2 photos each and ONE price, so they are one listing.
 */
export const DUNG_BIKES: readonly DungBike[] = [
  { slug: 'honda-wave-110cc-2023', name: 'Honda Wave 110', gears: 'semi', cc: 110, dayUsd: 6, monthUsd: 150, monthTravel: true },
  { slug: 'wave-rsx-blade-110', name: 'Honda Wave RSX, Wave or Blade 110', gears: 'semi', cc: 110, dayUsd: 6, monthUsd: 150, monthTravel: true, pages: ['honda-wave-rsx-110', 'honda-wave-110cc', 'honda-blade-110cc'] },
  { slug: 'white-black-kymco-candy-50cc-scooter-2023-2026', name: 'Kymco Candy 50 (2023-2026)', gears: 'automatic', cc: 50, dayUsd: 7, monthUsd: null },
  { slug: 'yamaha-nouvo-5-sx-135cc-fi', name: 'Yamaha Nouvo 5 SX 125', gears: 'automatic', cc: 125, dayUsd: 7, monthUsd: 150, monthTravel: true },
  { slug: 'honda-future-125cc', name: 'Honda Future 125', gears: 'semi', cc: 125, dayUsd: 7, monthUsd: 181, monthTravel: true },
  { slug: 'detech-win-120cc', name: 'Detech Win 120', gears: 'manual', cc: 120, dayUsd: 7, monthUsd: 150 },
  { slug: 'suzuki-gd-110cc', name: 'Suzuki GD 110', gears: 'manual', cc: 110, dayUsd: 8, monthUsd: 180 },
  { slug: 'honda-airblade-110cc', name: 'Honda Air Blade 110', gears: 'automatic', cc: 110, dayUsd: 9, monthUsd: 180, monthTravel: true },
  { slug: 'honda-winner-150cc-2020-model', name: 'Honda Winner 150 (2020)', gears: 'manual', cc: 150, dayUsd: 9, monthUsd: 200, monthTravel: true },
  { slug: 'honda-pcx-125cc-automatic', name: 'Honda PCX 125', gears: 'automatic', cc: 125, dayUsd: 9, monthUsd: 250 },
  { slug: 'yamaha-nvx-155cc', name: 'Yamaha NVX 155', gears: 'automatic', cc: 155, dayUsd: 9, monthUsd: 250 },
  { slug: 'yamaha-fz-150icc', name: 'Yamaha FZ 150', gears: 'manual', cc: 150, dayUsd: 10, monthUsd: 250, monthTravel: true },
  { slug: 'honda-vario-150cc', name: 'Honda Vario 150', gears: 'automatic', cc: 150, dayUsd: 10, monthUsd: 250, monthTravel: true },
  { slug: 'honda-xr-150cc-2018-2019', name: 'Honda XR 150 (2018-2023)', gears: 'manual', cc: 150, dayUsd: 13, monthUsd: 300, monthTravel: true },
  { slug: 'honda-cb150x-2024', name: 'Honda CB150X (2025)', gears: 'manual', cc: 150, dayUsd: 20, monthUsd: 450 },
  { slug: 'honda-cb300r-2', name: 'Honda CB300R', gears: 'manual', cc: 300, dayUsd: 28, monthUsd: 600 },
  { slug: 'honda-cb500x-3', name: 'Honda CB500X', gears: 'manual', cc: 500, dayUsd: 50, monthUsd: null },
]

export function dungTitle(b: DungBike, lang: Lang): string {
  return lang === 'en' ? `${b.name} motorbike rental` : `Cho thuê xe máy ${b.name.replace(' or ', ' hoặc ')}`
}

function dungGears(b: DungBike, lang: Lang): string {
  if (b.gears === 'automatic') return lang === 'en' ? 'automatic' : 'xe tay ga'
  if (b.gears === 'semi') return lang === 'en' ? 'semi-automatic (gears, no clutch lever)' : 'xe số, không có tay côn'
  return lang === 'en' ? 'manual, with a clutch' : 'xe côn tay'
}

export function dungDescription(b: DungBike, fx: Fx, lang: Lang): string {
  const en = lang === 'en'
  const name = en ? b.name : b.name.replace(' or ', ' hoặc ')
  return [
    en ? `${name} for rent from Dung Motorbikes, a mechanic's shop in District 4, Ho Chi Minh City, near the centre of District 1. ${b.cc} cc, ${dungGears(b, 'en')}. Message the shop here on eno with your dates to check the bike and book.`
      : `Cho thuê ${name} tại Dung Motorbikes, cửa hàng kiêm xưởng sửa xe ở Quận 4, TP. Hồ Chí Minh, gần trung tâm Quận 1. Xe ${b.cc} cc, ${dungGears(b, 'vi')}. Nhắn tin cho cửa hàng ngay trên eno kèm ngày thuê để hỏi xe và đặt xe.`,
    section(en ? 'Price' : 'Giá thuê', bullets([
      en ? `One day: ${fromUsd(b.dayUsd, fx, 'en')}.` : `Một ngày: ${fromUsd(b.dayUsd, fx, 'vi')}.`,
      ...(b.monthUsd ? [b.monthTravel
        ? (en ? `One month: ${fromUsd(b.monthUsd, fx, 'en')}, the shop's rate for travelling. Ask for its rate if you stay in the city.` : `Một tháng: ${fromUsd(b.monthUsd, fx, 'vi')}, giá cửa hàng ghi cho khách đi du lịch. Nếu chỉ đi trong thành phố, hãy hỏi giá riêng.`)
        : (en ? `One month: ${fromUsd(b.monthUsd, fx, 'en')}.` : `Một tháng: ${fromUsd(b.monthUsd, fx, 'vi')}.`)] : []),
      ...(b.pages ? [en ? 'All three models are the same price. Tell the shop which one you want.' : 'Cả ba mẫu cùng một giá. Hãy cho cửa hàng biết bạn muốn mẫu nào.'] : []),
      en ? 'A deposit applies: ask the shop how much it is and what it holds.' : 'Có đặt cọc: hỏi cửa hàng cọc bao nhiêu và giữ những gì.',
      fxLine(fx, lang),
    ])),
    section(en ? 'From the shop' : 'Cửa hàng cho biết', bullets([
      en ? 'One-way rental: pick up in Ho Chi Minh City and return in Nha Trang, Da Nang, Hoi An, Hue or Hanoi. Ask what it costs for your route.'
        : 'Thuê một chiều: nhận xe ở TP. Hồ Chí Minh, trả xe ở Nha Trang, Đà Nẵng, Hội An, Huế hoặc Hà Nội. Hỏi phí theo lộ trình của bạn.',
      en ? 'Bikes are serviced before each rental and every 1,500 km.' : 'Xe được bảo dưỡng trước mỗi lần cho thuê và sau mỗi 1.500 km.',
      en ? 'Breakdown warranty during the rental. Ask what it covers.' : 'Có bảo hành khi xe hỏng trong thời gian thuê. Hỏi cửa hàng phạm vi bảo hành.',
    ])),
    section(en ? 'To ride it' : 'Điều kiện lái xe', bullets([
      b.cc <= 50
        ? (en ? 'The shop says a 50 cc scooter can be ridden without a driving licence.' : 'Cửa hàng cho biết xe 50 cc không cần bằng lái.')
        : licenceLine(b.cc > 125 ? 'A' : 'A1', lang),
    ])),
    en ? `Prices and terms as Dung Motorbikes publishes them, read ${DUNG_READ_EN}.` : `Giá và điều kiện theo Dung Motorbikes công bố, cập nhật ${DUNG_READ_VI}.`,
  ].join('\n\n')
}

/** What data.json says a bike page charges. */
export type DungResearch = { bikes?: { slug: string; dayUsd: number; monthUsd: number | null; monthTravel?: boolean }[] }

/** Every price a listing prints against every page it stands for, or the run stops. */
export function dungResearchProblem(r: DungResearch | undefined): string | null {
  for (const b of DUNG_BIKES) {
    for (const slug of b.pages ?? [b.slug]) {
      const found = r?.bikes?.find((x) => x.slug === slug)
      if (!found) return `dungmotorbikes: ${slug} is not in the research file`
      if (found.dayUsd !== b.dayUsd || found.monthUsd !== b.monthUsd) return `dungmotorbikes: the research says ${found.dayUsd} USD a day and ${found.monthUsd} a month for ${slug}, this module says ${b.dayUsd} and ${b.monthUsd}`
      if (!!found.monthTravel !== !!b.monthTravel) return `dungmotorbikes: ${slug}'s month is ${found.monthTravel ? '' : 'not '}a travel rate in the research`
    }
  }
  return null
}

// ── XE TỐT XUÂN HẠNH ───────────────────────────────────────────────────────────────────────────────────────────────────────

const XUANHANH_READ_EN = '29 December 2026'
const XUANHANH_READ_VI = '29/12/2026'

/** One model on the shop's site: its page (chothuexemaysaigon.com/en/<page>) and that page's four figures, in đồng. */
export type XuanHanhModel = {
  page: string
  name: string
  /** A day when you rent 1-2 days, 3-25 days, and by the month (also a price per day). */
  day: number
  days3: number
  monthDay: number
  /** "Deposit from". */
  deposit: number
}

export type XuanHanhListing = {
  /** externalId `xetotxuanhanh:<slug>` = its research photo folder. */
  slug: string
  gears: 'automatic' | 'semi' | 'manual'
  /** The licence every model here needs; 'size' = the site does not give the engine size, so the text says how to tell. */
  licence: 'none' | 'A1' | 'A' | 'size'
  models: readonly XuanHanhModel[]
}

/**
 * Cheapest first. The shop's 17 models in 11 listings: a rental needs 3 distinct photos (publish-guard.ts minPhotosFor), and nine
 * models have one or two, so like stands with like (as SSC's three scooters): the first model named is the cheapest and sets the
 * card's price, and the text gives every model its own prices.
 */
export const XUANHANH_LISTINGS: readonly XuanHanhListing[] = [
  { slug: 'honda-wave', gears: 'semi', licence: 'A1', models: [
    { page: 'honda-wave-rental', name: 'Honda Wave 110', day: 100_000, days3: 80_000, monthDay: 50_000, deposit: 500_000 }] },
  { slug: 'yamaha-sirius', gears: 'semi', licence: 'A1', models: [
    { page: 'yamaha-sirius-rental', name: 'Yamaha Sirius 110', day: 100_000, days3: 80_000, monthDay: 50_000, deposit: 500_000 }] },
  { slug: 'yamaha-nouvo', gears: 'automatic', licence: 'size', models: [
    { page: 'yamaha-nouvo-4-rental', name: 'Yamaha Nouvo 4', day: 140_000, days3: 120_000, monthDay: 60_000, deposit: 1_000_000 },
    { page: 'yamaha-nouvo-5-rental', name: 'Yamaha Nouvo 5', day: 200_000, days3: 150_000, monthDay: 100_000, deposit: 1_000_000 },
    { page: 'yamaha-nouvo-6-rental', name: 'Yamaha Nouvo 6', day: 250_000, days3: 200_000, monthDay: 120_000, deposit: 2_000_000 }] },
  { slug: 'candy-50', gears: 'automatic', licence: 'none', models: [
    { page: 'candy-50cc-scooter-rental', name: 'Kymco Candy 50', day: 150_000, days3: 120_000, monthDay: 80_000, deposit: 500_000 }] },
  { slug: 'levia-50', gears: 'automatic', licence: 'none', models: [
    { page: 'levia-50cc-scooter-rental', name: 'Levia 50', day: 150_000, days3: 120_000, monthDay: 80_000, deposit: 500_000 }] },
  { slug: 'honda-vision-lead', gears: 'automatic', licence: 'A1', models: [
    { page: 'honda-vision-rental', name: 'Honda Vision', day: 200_000, days3: 150_000, monthDay: 100_000, deposit: 1_000_000 },
    { page: 'honda-lead-rental', name: 'Honda Lead 125', day: 200_000, days3: 150_000, monthDay: 100_000, deposit: 1_000_000 }] },
  { slug: 'honda-air-blade', gears: 'automatic', licence: 'size', models: [
    { page: 'honda-air-blade-rental', name: 'Honda Air Blade', day: 250_000, days3: 200_000, monthDay: 120_000, deposit: 1_000_000 }] },
  { slug: 'exciter-raider', gears: 'manual', licence: 'A', models: [
    { page: 'yamaha-exciter-150-rental', name: 'Yamaha Exciter 135-150', day: 250_000, days3: 200_000, monthDay: 120_000, deposit: 3_000_000 },
    { page: 'suzuki-raider-rental', name: 'Suzuki Raider', day: 300_000, days3: 250_000, monthDay: 200_000, deposit: 3_000_000 }] },
  { slug: 'honda-vario', gears: 'automatic', licence: 'size', models: [
    { page: 'honda-vario-rental', name: 'Honda Vario', day: 300_000, days3: 250_000, monthDay: 150_000, deposit: 3_000_000 }] },
  { slug: 'vespa-liberty-sh-mode', gears: 'automatic', licence: 'size', models: [
    { page: 'vespa-primavera-rental', name: 'Vespa Primavera', day: 300_000, days3: 250_000, monthDay: 150_000, deposit: 3_000_000 },
    { page: 'piaggio-liberty-rental', name: 'Piaggio Liberty', day: 300_000, days3: 250_000, monthDay: 150_000, deposit: 3_000_000 },
    { page: 'honda-sh-mode-rental', name: 'Honda SH Mode', day: 350_000, days3: 300_000, monthDay: 175_000, deposit: 3_000_000 }] },
  { slug: 'honda-sh-150i', gears: 'automatic', licence: 'A', models: [
    { page: 'honda-sh-150i-rental', name: 'Honda SH 150i', day: 500_000, days3: 400_000, monthDay: 250_000, deposit: 5_000_000 }] },
]

/** "A, B or C" ("A, B hoặc C"), the words every name starts with said once: "Yamaha Nouvo 4, 5 or 6", "Honda Vision or Lead 125". */
function oneOf(names: readonly string[], lang: Lang): string {
  const words = names.map((n) => n.split(' '))
  let same = 0
  while (words.every((w) => w.length > same + 1 && w[same] === words[0][same])) same++
  const said = words.map((w, i) => (i ? w.slice(same) : w).join(' '))
  return said.length < 2 ? said.join('') : `${said.slice(0, -1).join(', ')} ${lang === 'en' ? 'or' : 'hoặc'} ${said[said.length - 1]}`
}

export function xuanhanhTitle(l: XuanHanhListing, lang: Lang): string {
  const names = oneOf(l.models.map((m) => m.name), lang)
  return lang === 'en' ? `${names} ${l.gears === 'automatic' ? 'scooter' : 'motorbike'} rental` : `Cho thuê xe máy ${names}`
}

function xuanhanhLicence(l: XuanHanhListing, lang: Lang): string {
  const en = lang === 'en'
  if (l.licence === 'none') return en ? 'The shop says a 50 cc scooter can be ridden without a driving licence.' : 'Cửa hàng cho biết xe 50 cc không cần bằng lái.'
  if (l.licence !== 'size') return licenceLine(l.licence, lang)
  return en ? 'Licence: class A1 up to 125 cc, class A (formerly A2) above it. Ask the shop the engine size of your bike.'
    : 'Bằng lái: hạng A1 cho xe đến 125 cc, hạng A (trước đây là A2) cho xe trên 125 cc. Hãy hỏi cửa hàng dung tích của xe bạn chọn.'
}

export function xuanhanhDescription(l: XuanHanhListing, lang: Lang): string {
  const en = lang === 'en'
  const names = oneOf(l.models.map((m) => m.name), lang)
  const gears = l.gears === 'automatic' ? (en ? 'automatic' : 'xe tay ga') : l.gears === 'semi' ? (en ? 'semi-automatic (gears, no clutch lever)' : 'xe số, không có tay côn') : (en ? 'manual, with a clutch' : 'xe côn tay')
  const price = (m: XuanHanhModel) => bullets([
    en ? `One or two days: ${dong(m.day, 'en')} a day.` : `Một đến hai ngày: ${dong(m.day, 'vi')} một ngày.`,
    en ? `From 3 to 25 days: ${dong(m.days3, 'en')} a day.` : `Từ 3 đến 25 ngày: ${dong(m.days3, 'vi')} một ngày.`,
    en ? `By the month: ${dong(m.monthDay, 'en')} a day.` : `Thuê theo tháng: ${dong(m.monthDay, 'vi')} một ngày.`,
    en ? `Deposit: from ${dong(m.deposit, 'en')}.` : `Đặt cọc: từ ${dong(m.deposit, 'vi')}.`,
  ])
  const many = l.models.length > 1
  return [
    en ? `${names} for rent from Xe Tốt Xuân Hạnh, a motorbike rental shop in Phú Nhuận, Ho Chi Minh City, near Tân Sơn Nhất airport, renting since 2017. ${gears[0].toUpperCase()}${gears.slice(1)}. Message the shop here on eno with your dates${many ? ' and the model you want' : ''} to check the bike and book.`
      : `Cho thuê ${names} tại Xe Tốt Xuân Hạnh, cửa hàng cho thuê xe máy ở Phú Nhuận, TP. Hồ Chí Minh, gần sân bay Tân Sơn Nhất, hoạt động từ năm 2017. Loại xe: ${gears}. Nhắn tin cho cửa hàng ngay trên eno kèm ngày thuê${many ? ' và mẫu xe bạn muốn' : ''} để hỏi xe và đặt xe.`,
    ...l.models.map((m) => section(many ? (en ? `${m.name} price` : `Giá thuê ${m.name}`) : (en ? 'Price' : 'Giá thuê'), price(m))),
    section(en ? 'Good to know' : 'Cần biết', bullets([
      en ? 'You pay the rent when you take the bike. The deposit comes back in full when the bike comes back in the same condition.' : 'Trả tiền thuê khi nhận xe. Tiền cọc được hoàn đủ khi trả xe đúng tình trạng ban đầu.',
      en ? 'Included: one helmet, or two if you carry a passenger. Ask for a raincoat or a phone holder if you need one.' : 'Đã gồm một mũ bảo hiểm, hai mũ nếu đi hai người. Cần áo mưa hoặc giá đỡ điện thoại thì báo trước.',
      en ? 'Delivery on request. The shop tells you the fee before you confirm.' : 'Giao xe tận nơi theo yêu cầu. Cửa hàng báo phí trước khi bạn xác nhận.',
      en ? 'Returning more than 4 hours late counts as one more day.' : 'Trả xe trễ quá 4 giờ tính thêm một ngày.',
      en ? 'If the bike breaks down in Ho Chi Minh City, the shop swaps it at no extra cost. Outside the city, ask the shop before any repair: take its hotline number when you pick up the bike.' : 'Xe hỏng trong TP. Hồ Chí Minh được đổi xe, không tính thêm tiền. Ngoài thành phố, hãy hỏi cửa hàng trước khi sửa: nhớ xin số hotline khi nhận xe.',
      en ? 'No extra charge at Tết or on public holidays.' : 'Không tăng giá dịp Tết và ngày lễ.',
    ])),
    section(en ? 'To rent it' : 'Điều kiện thuê', bullets([
      en ? 'You must be 18 or older and show an original photo ID. Ask which document the shop keeps during the rental.' : 'Từ 18 tuổi trở lên và có giấy tờ tùy thân bản gốc. Hãy hỏi cửa hàng giữ giấy tờ nào trong thời gian thuê.',
      xuanhanhLicence(l, lang),
    ])),
    en ? `Prices and terms as Xe Tốt Xuân Hạnh publishes them, read ${XUANHANH_READ_EN}.` : `Giá và điều kiện theo Xe Tốt Xuân Hạnh công bố, cập nhật ${XUANHANH_READ_VI}.`,
  ].join('\n\n')
}

/** What data.json says each model's page charges. */
export type XuanHanhResearch = { models?: { page: string; day: number; days3: number; monthDay: number; deposit: number }[] }

/** Every figure a listing prints against its model's own page, and every page in a listing, or the run stops. */
export function xuanhanhResearchProblem(r: XuanHanhResearch | undefined): string | null {
  const mine = XUANHANH_LISTINGS.flatMap((l) => l.models)
  for (const m of mine) {
    const found = r?.models?.find((x) => x.page === m.page)
    if (!found) return `xetotxuanhanh: ${m.page} is not in the research file`
    for (const k of ['day', 'days3', 'monthDay', 'deposit'] as const) {
      if (found[k] !== m[k]) return `xetotxuanhanh: ${m.page} ${k} — the research says ${found[k]}, this module says ${m[k]}`
    }
  }
  const extra = r!.models!.find((x) => !mine.some((m) => m.page === x.page))
  return extra ? `xetotxuanhanh: ${extra.page} is in the research and in no listing` : null
}

// ── PHUONG NAM MOTOBIKE ────────────────────────────────────────────────────────────────────────────────────────────────────

const PHUONGNAM_READ_EN = '29 December 2026'
const PHUONGNAM_READ_VI = '29/12/2026'

export type PhuongNamBike = {
  /** The bike page's slug (phuongnammotobike.com/<slug>) = its research and photo folder; externalId `phuong-nam-motobike:<slug>`. */
  slug: string
  name: string
  gears: 'automatic' | 'semi' | 'manual'
  cc: number
  /** US dollars, off the bike's own page. Where the page shows two day prices this is the HIGHER and `dayLow` the other. */
  day: number
  dayLow?: number
  /** A day when you rent by the week, and by the month; `month` = a month's total, where the page prints that instead. */
  week?: number
  monthDay?: number
  month?: number
  /** Only where the page prints ONE amount. */
  deposit?: number
  /** 'full' = two helmets, raincoat, rope, phone holder, rack, tools, lock, map, roadside help; 'basic' = one helmet, lock, phone holder, rack, map. */
  kit?: 'full' | 'basic'
  /** Extra to return the bike in the south, in Da Nang, in Ha Giang. */
  oneWay?: readonly [south: number, daNang: number, haGiang: number]
}

/**
 * Cheapest first, one listing a bike page (the two NVX 155 pages say the same day price, so they are one).
 * ⛔ SEVEN OF THESE PAGES SHOW TWO DAY PRICES (the headline and the table disagree, or two tables do): the card takes the higher, the text names
 * both and prints no week or month from such a page. A renter is never quoted less here than the shop then asks.
 * ⚠️ The 50 cc and Sirius pages print "10đ" and "11đ": dollars like every other page of the site (10 đồng is no price).
 * ⛔ NOT HERE: Honda Air Blade 125, Honda Vario 160 and Yamaha XSR155. Their pages' only photos carry autodaily's, VnExpress's and
 * another dealer's (Minh Long) watermark; they come in once the shop sends its own.
 * One or two photos a page (owner, 2026-12-29: "add all offerings"): publish-guard.ts ONE_PHOTO_IMPORT_PREFIXES.
 */
export const PHUONGNAM_BIKES: readonly PhuongNamBike[] = [
  { slug: 'honda-vision-rental-hanoi', name: 'Honda Vision 110', gears: 'automatic', cc: 110, day: 10 },
  { slug: 'honda-lead-110cc', name: 'Honda Lead 110', gears: 'automatic', cc: 110, day: 10, dayLow: 6 },
  { slug: 'honda-wave-100cc', name: 'Honda Wave 100', gears: 'semi', cc: 100, day: 10, month: 190, deposit: 300, kit: 'basic' },
  { slug: 'honda-wave-110cc-2017', name: 'Honda Wave 110 (2017)', gears: 'semi', cc: 110, day: 10, dayLow: 8, deposit: 400, kit: 'basic' },
  { slug: 'new-honda-wave-110cc-2019', name: 'Honda Wave 110 (2019)', gears: 'semi', cc: 110, day: 10, month: 220, deposit: 300, kit: 'basic' },
  { slug: 'yamaha-jupiter', name: 'Yamaha Jupiter', gears: 'semi', cc: 110, day: 10, week: 8, monthDay: 6, deposit: 400, kit: 'basic', oneWay: [58, 80, 68] },
  { slug: '50cc-motorbikes-for-rent-in-hanoi-174866', name: '50 cc scooter', gears: 'automatic', cc: 50, day: 10 },
  { slug: 'honda-future-125cc', name: 'Honda Future 125', gears: 'semi', cc: 125, day: 11, week: 9, monthDay: 7, deposit: 400, kit: 'basic', oneWay: [58, 80, 68] },
  { slug: 'new-honda-blade', name: 'Honda Blade 110', gears: 'semi', cc: 110, day: 11, week: 9, monthDay: 7, deposit: 400, kit: 'basic', oneWay: [58, 80, 68] },
  { slug: 'honda-wave-rsx-fi-2018', name: 'Honda Wave RSX FI (2018)', gears: 'semi', cc: 110, day: 11, month: 200, deposit: 400, kit: 'basic' },
  { slug: 'yamaha-sirius-fi-115cc-2019', name: 'Yamaha Sirius FI 115 (2019)', gears: 'semi', cc: 115, day: 11 },
  { slug: 'honda-lead-125cc-for-rent', name: 'Honda Lead 125', gears: 'automatic', cc: 125, day: 12, week: 11, monthDay: 9, deposit: 800, oneWay: [58, 58, 50] },
  { slug: 'new-yamaha-freegos-125cc', name: 'Yamaha FreeGo S 125 ABS', gears: 'automatic', cc: 125, day: 13, week: 12, monthDay: 10, deposit: 800, kit: 'full', oneWay: [70, 70, 75] },
  { slug: 'yamaha-nvx-155', name: 'Yamaha NVX 155', gears: 'automatic', cc: 155, day: 20 },
  { slug: 'yamaha-pg1', name: 'Yamaha PG-1', gears: 'semi', cc: 115, day: 20, dayLow: 15, deposit: 800 },
  { slug: 'honda-xr150-mode-2022', name: 'Honda XR150 (2022)', gears: 'manual', cc: 150, day: 25, week: 20, monthDay: 20, oneWay: [80, 80, 65] },
  { slug: 'honda-xr190l-27', name: 'Honda XR190L', gears: 'manual', cc: 190, day: 27, week: 25, monthDay: 25, deposit: 1000, kit: 'full', oneWay: [100, 95, 75] },
  { slug: 'honda-cb150x', name: 'Honda CB150X', gears: 'manual', cc: 150, day: 35, dayLow: 29, kit: 'full', oneWay: [100, 95, 75] },
  { slug: 'yamaha-wr155r-mode-2023', name: 'Yamaha WR155R (2023)', gears: 'manual', cc: 155, day: 35, week: 30, monthDay: 28, deposit: 1000, kit: 'full', oneWay: [80, 100, 85] },
  { slug: 'yamaha-xmax-300cc', name: 'Yamaha XMAX 300', gears: 'automatic', cc: 300, day: 45, week: 40, monthDay: 30, kit: 'full', oneWay: [100, 95, 75] },
  { slug: 'honda-cb500x-for-rent-mode-2021', name: 'Honda CB500X (2021)', gears: 'manual', cc: 500, day: 60, dayLow: 55, deposit: 1000, kit: 'full', oneWay: [100, 95, 75] },
  { slug: 'honda-crf-250cc', name: 'Honda CRF 250', gears: 'manual', cc: 250, day: 60, dayLow: 55, deposit: 1000, kit: 'full' },
  { slug: 'honda-crf-300l', name: 'Honda CRF 300L', gears: 'manual', cc: 300, day: 60, week: 55, monthDay: 45, kit: 'full', oneWay: [80, 100, 85] },
  { slug: 'honda-nx500', name: 'Honda NX500', gears: 'manual', cc: 500, day: 60, week: 55, monthDay: 44, deposit: 1500, kit: 'full', oneWay: [100, 95, 75] },
  { slug: 'honda-cb500x-2023', name: 'Honda CB500X (2023)', gears: 'manual', cc: 500, day: 65, dayLow: 55, deposit: 1500, kit: 'full', oneWay: [100, 95, 75] },
]

export function phuongnamTitle(b: PhuongNamBike, lang: Lang): string {
  if (b.cc <= 50) return lang === 'en' ? '50 cc scooter rental in Hanoi' : 'Cho thuê xe máy 50 cc tại Hà Nội'
  return lang === 'en' ? `${b.name} ${b.gears === 'automatic' ? 'scooter' : 'motorbike'} rental in Hanoi` : `Cho thuê xe máy ${b.name} tại Hà Nội`
}

export function phuongnamDescription(b: PhuongNamBike, fx: Fx, lang: Lang): string {
  const en = lang === 'en'
  const name = b.cc <= 50 ? (en ? '50 cc scooter' : 'xe máy 50 cc') : b.name
  const gears = b.gears === 'automatic' ? (en ? 'automatic' : 'xe tay ga') : b.gears === 'semi' ? (en ? 'semi-automatic (gears, no clutch lever)' : 'xe số, không có tay côn') : (en ? 'manual, with a clutch' : 'xe côn tay')
  const usd = (n: number) => fromUsd(n, fx, lang)
  return [
    en ? `${name} for rent from Phuong Nam Motobike in Hoàn Kiếm, Hanoi's Old Quarter. ${b.cc} cc, ${gears}. Message the shop here on eno with your dates to check the bike and book.`
      : `Cho thuê ${name} tại Phuong Nam Motobike, Hoàn Kiếm, khu phố cổ Hà Nội. Xe ${b.cc} cc, ${gears}. Nhắn tin cho cửa hàng ngay trên eno kèm ngày thuê để hỏi xe và đặt xe.`,
    section(en ? 'Price' : 'Giá thuê', bullets([
      en ? `One day: ${usd(b.day)}.` : `Một ngày: ${usd(b.day)}.`,
      ...(b.dayLow ? [en ? `The shop's page also shows ${usd(b.dayLow)} a day. Ask which price applies to your dates, and for its weekly and monthly prices.` : `Trang của cửa hàng cũng ghi ${usd(b.dayLow)} một ngày. Hãy hỏi giá áp dụng cho ngày thuê của bạn, và giá thuê tuần, thuê tháng.`] : []),
      ...(b.week ? [en ? `By the week: ${usd(b.week)} a day.` : `Thuê theo tuần: ${usd(b.week)} một ngày.`] : []),
      ...(b.monthDay ? [en ? `By the month: ${usd(b.monthDay)} a day.` : `Thuê theo tháng: ${usd(b.monthDay)} một ngày.`] : []),
      ...(b.month ? [en ? `One month: ${usd(b.month)} in all.` : `Một tháng: trọn gói ${usd(b.month)}.`] : []),
      b.deposit ? (en ? `Deposit: ${usd(b.deposit)}. Ask what else the shop accepts.` : `Đặt cọc: ${usd(b.deposit)}. Hãy hỏi cửa hàng còn nhận hình thức nào khác.`)
        : (en ? 'A deposit applies: ask the shop how much it is and what it holds.' : 'Có đặt cọc: hỏi cửa hàng cọc bao nhiêu và giữ những gì.'),
      fxLine(fx, lang),
    ])),
    ...(b.kit || b.oneWay ? [section(en ? 'From the shop' : 'Cửa hàng cho biết', bullets([
      ...(b.kit === 'full' ? [
        en ? 'Included: two helmets, a raincoat, a phone holder, a luggage rack with rope, basic tools, a lock and a map.' : 'Đã gồm hai mũ bảo hiểm, áo mưa, giá đỡ điện thoại, giá chở đồ kèm dây buộc, bộ dụng cụ cơ bản, khóa và bản đồ.',
        en ? 'Roadside assistance, servicing and maintenance are included too.' : 'Đã gồm cả cứu hộ trên đường và bảo dưỡng xe.',
      ] : []),
      ...(b.kit === 'basic' ? [en ? 'Included: a helmet, a lock, a phone holder, a luggage rack and a map, and a riding lesson if you need one.' : 'Đã gồm mũ bảo hiểm, khóa, giá đỡ điện thoại, giá chở đồ và bản đồ, hướng dẫn chạy xe nếu cần.'] : []),
      ...(b.oneWay ? [en ? `One way from Hanoi: ${usd(b.oneWay[0])} more to return the bike in the south, ${usd(b.oneWay[1])} in Da Nang, ${usd(b.oneWay[2])} in Ha Giang.`
        : `Thuê một chiều từ Hà Nội: thêm ${usd(b.oneWay[0])} nếu trả xe ở miền Nam, ${usd(b.oneWay[1])} ở Đà Nẵng, ${usd(b.oneWay[2])} ở Hà Giang.`] : []),
    ]))] : []),
    section(en ? 'To ride it' : 'Điều kiện lái xe', bullets([
      b.cc <= 50 ? (en ? 'Ask the shop whether this scooter needs a driving licence.' : 'Hãy hỏi cửa hàng xe này có cần bằng lái không.') : licenceLine(b.cc > 125 ? 'A' : 'A1', lang),
    ])),
    en ? `Prices and terms as Phuong Nam Motobike publishes them, read ${PHUONGNAM_READ_EN}.` : `Giá và điều kiện theo Phuong Nam Motobike công bố, cập nhật ${PHUONGNAM_READ_VI}.`,
  ].join('\n\n')
}

/** data.json: every figure each page prints, so a page with two prices shows both. */
export type PhuongNamResearch = { bikes?: { slug: string; head: number[]; day: number[]; week: number[]; monthDay: number[]; monthTotal: number[]; deposit: number[]; south: number[]; danang: number[]; hagiang: number[]; kit: string | null }[] }

/** Every figure a listing prints against its own page, or the run stops. */
export function phuongnamResearchProblem(r: PhuongNamResearch | undefined): string | null {
  for (const b of PHUONGNAM_BIKES) {
    const found = r?.bikes?.find((x) => x.slug === b.slug)
    if (!found) return `phuong-nam-motobike: ${b.slug} is not in the research file`
    const days = [...new Set([...found.head, ...found.day])].sort((x, y) => x - y)
    // The two pages that print "10đ" and "11đ" give the research no dollar figure (PHUONGNAM_BIKES).
    const mine = [...(b.dayLow ? [b.dayLow] : []), b.day]
    if (days.length ? JSON.stringify(days) !== JSON.stringify(mine) : !['50cc-motorbikes-for-rent-in-hanoi-174866', 'yamaha-sirius-fi-115cc-2019'].includes(b.slug)) return `phuong-nam-motobike: ${b.slug} — the page shows ${days.join(' and ') || 'no price'} USD a day, this module says ${mine.join(' and ')}`
    const one: [string, number | undefined, number[]][] = [['week', b.week, found.week], ['month (a day)', b.monthDay, found.monthDay], ['month', b.month, found.monthTotal], ['deposit', b.deposit, found.deposit.filter((n) => n >= 100)],
      ['south', b.oneWay?.[0], found.south], ['Da Nang', b.oneWay?.[1], found.danang], ['Ha Giang', b.oneWay?.[2], found.hagiang]]
    for (const [what, m, page] of one) if (m !== undefined && (page.length !== 1 || page[0] !== m)) return `phuong-nam-motobike: ${b.slug} ${what} — the page shows ${page.join(' and ') || 'none'}, this module says ${m}`
    if (b.kit && b.kit !== found.kit) return `phuong-nam-motobike: ${b.slug} — what is included differs from the page`
  }
  return null
}

/** One guided tour of Phuong Nam Motobike (owner, 2026-12-29: "add tours too if with prices"). */
export type PhuongNamTour = {
  /** The tour page's slug; externalId `phuong-nam-motobike:tour-<slug>`, research photo folder `tour-<slug>`. */
  slug: string
  name: string
  nameVi: string
  days: number
  /**
   * US dollars a person. 'headline' = one price; 'group' = by group size, [from, to, price], ONE PERSON first; 'bike' = [trail bike, big bike].
   * ⛔ The card shows what ONE person pays: on a 'group' page the headline is a bigger group's price, on the two 'bike' pages (185 and 550)
   * it is lower than any price in the page's own list. A 'headline' page prints one price and no group sizes, so whether one person
   * pays more is unknown: its text says "From" and to ask the shop.
   */
  price: { kind: 'headline'; usd: number } | { kind: 'group'; tiers: readonly (readonly [number, number, number])[] } | { kind: 'bike'; usd: readonly [number, number] }
  route: string
  routeVi: string
  /** What the page says is included: 'group' and 'bike' pages share one list each; null = the page has no list. */
  included: 'pg1' | 'city' | 'group-day' | 'group-night' | 'bike' | null
}

const ONE_DAY = [[1, 1, 135], [2, 2, 120], [3, 6, 100], [7, 10, 80], [11, 16, 75]] as const

/** Shortest and cheapest first. ⚠️ Mai Chau prints "US$ 20" for 7 to 10 people, between 230 and 170: a slip, so that line is left out. */
export const PHUONGNAM_TOURS: readonly PhuongNamTour[] = [
  { slug: 'ha-noi-city-tour', name: 'Hanoi city day tour with a local guide', nameVi: 'Tour Hà Nội trong ngày cùng hướng dẫn viên', days: 1, price: { kind: 'headline', usd: 55 }, included: 'city',
    route: 'Hoan Kiem Lake and the Old Quarter, the Ho Chi Minh Complex, the Temple of Literature, West Lake and Tran Quoc Pagoda, Train Street and a local market.',
    routeVi: 'Hồ Hoàn Kiếm và phố cổ, khu di tích Chủ tịch Hồ Chí Minh, Văn Miếu, Hồ Tây và chùa Trấn Quốc, phố đường tàu và một khu chợ.' },
  { slug: 'ha-noi-pg-1-motobike', name: 'Hanoi and Bat Trang by Yamaha PG-1, 1-day motorbike tour', nameVi: 'Tour xe máy Yamaha PG-1 Hà Nội và Bát Tràng, 1 ngày', days: 1, price: { kind: 'headline', usd: 65 }, included: 'pg1',
    route: 'The Old Quarter and Hoan Kiem Lake, the Imperial Citadel of Thang Long, West Lake, Bat Trang pottery village and country roads.',
    routeVi: 'Phố cổ và hồ Hoàn Kiếm, Hoàng thành Thăng Long, Hồ Tây, làng gốm Bát Tràng và đường làng ngoại thành.' },
  { slug: '1-day-hanoi-city-tour-traditional-village', name: 'Hanoi and Bat Trang pottery village, 1-day motorbike tour', nameVi: 'Tour xe máy Hà Nội và làng gốm Bát Tràng, 1 ngày', days: 1, price: { kind: 'group', tiers: ONE_DAY }, included: 'group-day',
    route: 'Bat Trang pottery village with a pottery class, the Museum of Ethnology, Tran Quoc Pagoda and Long Bien Bridge.',
    routeVi: 'Làng gốm Bát Tràng và tự tay làm gốm, Bảo tàng Dân tộc học, chùa Trấn Quốc và cầu Long Biên.' },
  { slug: 'motorbike-tour-1day-cuc-phuong-national-park-and-bai-dinh-pagoda', name: 'Cuc Phuong National Park and Bai Dinh Pagoda, 1-day motorbike tour', nameVi: 'Tour xe máy Vườn quốc gia Cúc Phương và chùa Bái Đính, 1 ngày', days: 1, price: { kind: 'group', tiers: ONE_DAY }, included: 'group-day',
    route: 'Hanoi to Cuc Phuong National Park, Bai Dinh Pagoda, and back to Hanoi in the evening.',
    routeVi: 'Từ Hà Nội đi Vườn quốc gia Cúc Phương, chùa Bái Đính, tối về lại Hà Nội.' },
  { slug: 'motorbike-adventure-tour-mai-chau-2-day-1-night', name: 'Mai Chau motorbike tour, 2 days and 1 night', nameVi: 'Tour xe máy Mai Châu 2 ngày 1 đêm', days: 2, price: { kind: 'group', tiers: [[1, 1, 290], [2, 2, 260], [3, 6, 230], [11, 16, 170]] }, included: 'group-night',
    route: 'Hanoi to Mai Chau and back, with one night on the way.', routeVi: 'Từ Hà Nội đi Mai Châu và về lại, nghỉ một đêm.' },
  { slug: 'ninh-binh-motorbike-tour-2days-1-night', name: 'Ninh Binh motorbike tour, 2 days and 1 night', nameVi: 'Tour xe máy Ninh Bình 2 ngày 1 đêm', days: 2, price: { kind: 'group', tiers: [[1, 1, 290], [2, 2, 260], [3, 6, 230], [7, 10, 220], [11, 16, 170]] }, included: 'group-night',
    route: 'Trang An, Am Tien Cave, Van Long and Cuc Phuong on day 1; Bai Dinh Pagoda, Mua Cave and Tam Coc on day 2.',
    routeVi: 'Ngày 1: Tràng An, động Am Tiên, Vân Long và Cúc Phương. Ngày 2: chùa Bái Đính, hang Múa và Tam Cốc.' },
  { slug: 'pu-luong-motorbike-tour-2-day-1-night', name: 'Pu Luong motorbike tour, 2 days and 1 night', nameVi: 'Tour xe máy Pù Luông 2 ngày 1 đêm', days: 2, price: { kind: 'group', tiers: [[1, 1, 290], [2, 2, 260], [3, 6, 230], [7, 10, 200], [11, 16, 170]] }, included: 'group-night',
    route: 'Hanoi to Pu Luong through local villages, and back the next day.', routeVi: 'Từ Hà Nội đi Pù Luông qua các bản làng, hôm sau về lại.' },
  { slug: 'ha-giang-loop-motorbike-3days-from-hanoi-185sd-person', name: 'Ha Giang Loop motorbike tour from Hanoi, 3 days', nameVi: 'Tour xe máy vòng cung Hà Giang từ Hà Nội, 3 ngày', days: 3, price: { kind: 'bike', usd: [360, 460] }, included: 'bike',
    route: 'Hanoi to Quan Ba (330 km), then Yen Minh, Dong Van and the Ma Pi Leng Pass (about 200 km), then back to Hanoi (370 km).',
    routeVi: 'Hà Nội đi Quản Bạ (330 km), tiếp theo Yên Minh, Đồng Văn và đèo Mã Pì Lèng (khoảng 200 km), rồi về Hà Nội (370 km).' },
  { slug: 'honda-cb500x-motorbike-tour-7-days-6-nights-from-hanoi', name: 'Honda CB500X tour of Ha Giang, Cao Bang and Ba Be Lake, 7 days', nameVi: 'Tour Honda CB500X Hà Giang, Cao Bằng và hồ Ba Bể, 7 ngày', days: 7, price: { kind: 'headline', usd: 1330 }, included: null,
    route: 'Hanoi, Ha Giang, Dong Van, the Ma Pi Leng Pass, Bao Lac, Cao Bang, Ban Gioc Waterfall, Ba Be Lake and back to Hanoi.',
    routeVi: 'Hà Nội, Hà Giang, Đồng Văn, đèo Mã Pì Lèng, Bảo Lạc, Cao Bằng, thác Bản Giốc, hồ Ba Bể và về lại Hà Nội.' },
  { slug: 'motorbike-tour-ha-giang-loop-cao-bang-loop-8-days-750-usdperson', name: 'Ha Giang and Cao Bang motorbike tour from Hanoi, 8 days', nameVi: 'Tour xe máy Hà Giang và Cao Bằng từ Hà Nội, 8 ngày', days: 8, price: { kind: 'bike', usd: [750, 1050] }, included: 'bike',
    route: 'Hanoi, Vu Linh on Thac Ba Lake, Hoang Su Phi, Quan Ba, Lung Cu and Dong Van, the Ma Pi Leng Pass, Bao Lac, Trung Khanh, Ban Gioc Waterfall, Cao Bang and back to Hanoi.',
    routeVi: 'Hà Nội, Vũ Linh bên hồ Thác Bà, Hoàng Su Phì, Quản Bạ, Lũng Cú và Đồng Văn, đèo Mã Pì Lèng, Bảo Lạc, Trùng Khánh, thác Bản Giốc, Cao Bằng và về lại Hà Nội.' },
]

/** What one person pays, in dollars: the card's price. */
export const phuongnamTourUsd = (t: PhuongNamTour): number => (t.price.kind === 'headline' ? t.price.usd : t.price.kind === 'group' ? t.price.tiers[0][2] : t.price.usd[0])

/** What the page lists as included and not, as each page prints it. */
function phuongnamTourTerms(kind: NonNullable<PhuongNamTour['included']>, lang: Lang): [string, string] {
  const en = lang === 'en'
  switch (kind) {
    case 'city': return en ? ['Included: an English-speaking guide, pick-up and drop-off in the Old Quarter, transport, lunch, water, coffee and the entrance tickets.', 'Not included: other drinks, tips, insurance and personal expenses.']
      : ['Đã gồm hướng dẫn viên nói tiếng Anh, đón và trả khách ở phố cổ, xe đi lại, bữa trưa, nước uống, cà phê và vé tham quan.', 'Chưa gồm đồ uống khác, tiền tip, bảo hiểm và chi phí cá nhân.']
    case 'pg1': return en ? ['Included: the Yamaha PG-1, helmet, fuel, an English-speaking guide or rider, lunch, water, coffee, the entrance tickets and basic travel insurance.', 'Not included: other drinks, tips, personal accident insurance and personal expenses.']
      : ['Đã gồm xe Yamaha PG-1, mũ bảo hiểm, xăng, hướng dẫn viên hoặc người lái nói tiếng Anh, bữa trưa, nước uống, cà phê, vé tham quan và bảo hiểm du lịch cơ bản.', 'Chưa gồm đồ uống khác, tiền tip, bảo hiểm tai nạn cá nhân và chi phí cá nhân.']
    case 'group-day': return en ? ['Included: a motorbike each, fuel, helmet, pads and gloves, an English-speaking guide, the meals in the plan and the entrance tickets.', 'Not included: insurance, drinks, tips and other transport.']
      : ['Đã gồm mỗi người một xe máy, xăng, mũ bảo hiểm, đồ bảo hộ và găng tay, hướng dẫn viên nói tiếng Anh, các bữa ăn trong chương trình và vé tham quan.', 'Chưa gồm bảo hiểm, đồ uống, tiền tip và phương tiện khác.']
    case 'group-night': return en ? ['Included: a motorbike each, fuel, helmet, pads and gloves, one night in a homestay or hotel (two to a room), an English-speaking guide, the meals in the plan and the entrance tickets.', 'Not included: insurance, drinks, tips and other transport.']
      : ['Đã gồm mỗi người một xe máy, xăng, mũ bảo hiểm, đồ bảo hộ và găng tay, một đêm ở homestay hoặc khách sạn (hai người một phòng), hướng dẫn viên nói tiếng Anh, các bữa ăn trong chương trình và vé tham quan.', 'Chưa gồm bảo hiểm, đồ uống, tiền tip và phương tiện khác.']
    case 'bike': return en ? ['Included: a guide on a motorbike, your bike, fuel and spare parts, shared rooms in hotels or homestays, meals on the road, and the entrance fees and permits.', 'Not included: helmet and protective gear (for rent), medical insurance, a single room, a support vehicle, tips, breakfast on the first day and dinner on the last.']
      : ['Đã gồm hướng dẫn viên đi xe máy, xe của bạn, xăng và phụ tùng, phòng ở chung tại khách sạn hoặc homestay, các bữa ăn trên đường, vé tham quan và giấy phép.', 'Chưa gồm mũ bảo hiểm và đồ bảo hộ (có cho thuê), bảo hiểm y tế, phòng riêng, xe hỗ trợ, tiền tip, bữa sáng ngày đầu và bữa tối ngày cuối.']
  }
}

export function phuongnamTourDescription(t: PhuongNamTour, fx: Fx, lang: Lang): string {
  const en = lang === 'en'
  const usd = (n: number) => fromUsd(n, fx, lang)
  const people = (a: number, b: number) => (a === b ? (en ? (a === 1 ? 'One person' : 'Two people') : a === 1 ? 'Một người' : 'Hai người') : en ? `Group of ${a} to ${b}` : `Nhóm ${a} đến ${b} người`)
  const price = t.price.kind === 'headline'
    ? [en ? `From ${usd(t.price.usd)}. Ask the shop the price for the number of people in your group.` : `Từ ${usd(t.price.usd)}. Hãy hỏi cửa hàng giá theo số người trong nhóm.`]
    : t.price.kind === 'group'
      ? [...t.price.tiers.map(([a, b, p]) => (a === 1 ? `${people(a, b)}: ${usd(p)}.` : en ? `${people(a, b)}: ${usd(p)} each.` : `${people(a, b)}: ${usd(p)} mỗi người.`)),
        en ? 'These prices are with a Honda Wave 110 or a 125 cc scooter. Bigger bikes cost more: ask the shop.' : 'Giá áp dụng khi đi Honda Wave 110 hoặc xe tay ga 125 cc. Xe lớn hơn tính thêm tiền, hãy hỏi cửa hàng.']
      : [en ? `With a trail bike (Honda XR150L, CRF150L or Yamaha WR155): ${usd(t.price.usd[0])} each.` : `Đi xe địa hình (Honda XR150L, CRF150L hoặc Yamaha WR155): ${usd(t.price.usd[0])} mỗi người.`,
        en ? `With a big bike (Kawasaki 300X or Honda CB500X): ${usd(t.price.usd[1])} each.` : `Đi xe phân khối lớn (Kawasaki 300X hoặc Honda CB500X): ${usd(t.price.usd[1])} mỗi người.`]
  return [
    en ? `${t.name}, run by Phuong Nam Motobike in Hoàn Kiếm, Hanoi. Message the shop here on eno with your dates and the number of people.`
      : `${t.nameVi}, do Phuong Nam Motobike ở Hoàn Kiếm, Hà Nội tổ chức. Nhắn tin cho cửa hàng ngay trên eno kèm ngày đi và số người.`,
    section(en ? 'Price' : 'Giá tour', bullets([...price, fxLine(fx, lang)])),
    section(en ? 'Route' : 'Lịch trình', bullets([en ? t.route : t.routeVi])),
    ...(t.included ? [section(en ? 'What you get' : 'Tour gồm gì', bullets(phuongnamTourTerms(t.included, lang)))] : []),
    section(en ? 'Before you book' : 'Trước khi đặt', bullets([
      ...(t.included ? [] : [en ? 'Ask what the price includes: rooms, meals, fuel and a guide.' : 'Hãy hỏi giá đã gồm những gì: phòng nghỉ, bữa ăn, xăng và hướng dẫn viên.']),
      ...(t.included === 'city' ? [] : [en ? 'If you ride yourself, you need a licence valid in Vietnam for that bike.' : 'Nếu tự lái, bạn cần bằng lái có hiệu lực tại Việt Nam cho loại xe đó.']),
      en ? 'Ask how cancelling and changing dates work.' : 'Hãy hỏi cách huỷ tour và đổi ngày.',
    ])),
    en ? `Prices and plan as Phuong Nam Motobike publishes them, read ${PHUONGNAM_READ_EN}.` : `Giá và chương trình theo Phuong Nam Motobike công bố, cập nhật ${PHUONGNAM_READ_VI}.`,
  ].join('\n\n')
}

/** data.json `tours`: the headline, the group prices and the two bike prices each page prints. */
export type PhuongNamTourResearch = { tours?: { slug: string; head: number | null; tiers: number[][]; byBike: number[] }[] }

export function phuongnamToursResearchProblem(r: PhuongNamTourResearch | undefined): string | null {
  for (const t of PHUONGNAM_TOURS) {
    const found = r?.tours?.find((x) => x.slug === t.slug)
    if (!found) return `phuong-nam-motobike: the tour ${t.slug} is not in the research file`
    const ok = t.price.kind === 'headline' ? found.head === t.price.usd && !found.tiers.length && !found.byBike.length
      : t.price.kind === 'bike' ? JSON.stringify(found.byBike) === JSON.stringify(t.price.usd)
        // The one line left out on purpose is Mai Chau's "US$ 20" (PHUONGNAM_TOURS).
        : JSON.stringify(found.tiers.filter(([, , p]) => p !== 20)) === JSON.stringify(t.price.tiers)
    if (!ok) return `phuong-nam-motobike: the tour ${t.slug} — the page's prices ${JSON.stringify(found)} are not this module's ${JSON.stringify(t.price)}`
  }
  return null
}

// ── THE PARTNERS AND THEIR ROWS ────────────────────────────────────────────────────────────────────────────────────────────

export type MotoPartner = {
  handle: MotoPartnerHandle
  name: string
  /** eno-held login (support+<handle>@eno.vn); Cloudflare Email Routing sends it to eno's inbox. Null = the shop's OWN account (`sellerId`). */
  email: string | null
  /** The storefront itself, where the shop holds the account: a handle can be renamed and re-claimed, this id cannot. */
  sellerId?: string
  /** The storefront's address (Seller.location), as the shop's site prints it. Never in a listing text. */
  address: string
  /** Where its listings are: the city (as eno's rows spell it) and district of the pin below. */
  city: 'Hồ Chí Minh' | 'Hà Nội'
  district: string
  /** Street level (photon.komoot.io, read 2026-11-22), not a survey mark. */
  pin: { lat: number; lng: number }
  /** ~/eno-moto-partners-2026-11-22/<research>/ */
  research: string
}

export const MOTO_PARTNERS: readonly MotoPartner[] = [
  {
    handle: 'theextramile',
    name: 'The Extra Mile',
    email: 'support+theextramile@eno.vn',
    address: 'LK 3-8 Saigon Mystery Villas, 2 Đường N1, Phường Bình Trưng Tây, Thành phố Thủ Đức, Thành phố Hồ Chí Minh',
    city: 'Hồ Chí Minh',
    district: 'Quận 2',
    // Đường N1-2 in the Saigon Mystery Villas compound, Bình Trưng (photon) — the street their shop sign names.
    pin: { lat: 10.77855, lng: 106.75063 },
    research: 'extramile',
  },
  {
    handle: 'saigonscootercentre',
    name: 'Saigon Scooter Centre',
    email: 'support+saigonscootercentre@eno.vn',
    address: '89 Trịnh Khắc Lập, Khu phố 1, Phường Thạnh Mỹ Lợi, Thành phố Thủ Đức, Thành phố Hồ Chí Minh',
    city: 'Hồ Chí Minh',
    district: 'Quận 2',
    // Trịnh Khắc Lập street, Cát Lái (formerly Thạnh Mỹ Lợi).
    pin: { lat: 10.78071, lng: 106.75804 },
    research: 'ssc',
  },
  {
    handle: 'himoto',
    name: 'HIMOTO',
    email: 'support+himoto@eno.vn',
    // Its head office, as every page's footer prints it ("Trụ sở chính"). Its listings are pinned at the Old Quarter shop.
    address: 'BT1-01 Khu đô thị An Sinh, phường Từ Liêm, Hà Nội',
    city: 'Hà Nội',
    district: 'Hoàn Kiếm',
    // Phố Hàng Bút, Hoàn Kiếm (photon, read 2026-11-30): its Old Quarter shop, one of its six pick-up points.
    pin: { lat: 21.03497, lng: 105.84783 },
    // ~/eno-moto-partners-2026-11-22/himoto → ~/eno-himoto-partner-2026-11-30 (data.json, photos/, photo-verdicts.json, raw/).
    research: 'himoto',
  },
  {
    handle: 'dungmotorbikes',
    name: 'Dung Motorbikes',
    email: 'support+dungmotorbikes@eno.vn',
    // Its footer, as printed: "01 Nguyen Huu Hao Street, Ward 9, District 4, Ho Chi Minh city" (read 2026-12-25).
    address: '1 Nguyễn Hữu Hào, Phường 9, Quận 4, Thành phố Hồ Chí Minh',
    city: 'Hồ Chí Minh',
    district: 'Quận 4',
    // Nguyễn Hữu Hào street, Khánh Hội (photon, read 2026-12-25).
    pin: { lat: 10.76125, lng: 106.70126 },
    research: 'dung',
  },
  {
    handle: 'xetotxuanhanh',
    name: 'Xe Tốt Xuân Hạnh',
    email: 'support+xetotxuanhanh@eno.vn',
    // Its Contact page: "95/38 Nguyễn Văn Trỗi, phường Phú Nhuận, TP. Hồ Chí Minh" (read 2026-12-29). Its second shop is in Nha Trang.
    address: '95/38 Nguyễn Văn Trỗi, Phường Phú Nhuận, Thành phố Hồ Chí Minh',
    city: 'Hồ Chí Minh',
    district: 'Phú Nhuận',
    // Nguyễn Văn Trỗi street, Phú Nhuận (photon, read 2026-12-29).
    pin: { lat: 10.7952, lng: 106.67602 },
    research: 'xuanhanh',
  },
  {
    handle: 'phuong-nam-motobike',
    name: 'Phuong Nam Motobike',
    // ⛔ The shop's own account (it signed up on 2026-12-29); its email stays out of this public repository.
    email: null,
    sellerId: 'cmy8dbsdh000901md4ls55o0t',
    // Every page's footer: "70 Hang Ga, Hoan Kiem, Ha Noi" (read 2026-12-29).
    address: '70 Hàng Gà, Hoàn Kiếm, Hà Nội',
    city: 'Hà Nội',
    district: 'Hoàn Kiếm',
    // Phố Hàng Gà (photon, read 2026-12-29).
    pin: { lat: 21.03407, lng: 105.84701 },
    research: 'phuongnam',
  },
]

export const motoPartner = (handle: string): MotoPartner | undefined => MOTO_PARTNERS.find((p) => p.handle === handle)

export type MotoPartnerRow = {
  externalId: string
  title: string
  titleVi: string
  description: string
  descriptionVi: string
  price: number
  priceUnit: string
  currency: string
  negotiable: false
  listingType: 'rent' | 'sell'
  subcategorySlug: 'motorbike-rental' | 'ebike-rental' | 'tours'
  city: string
  district: string
  location: string
  lat: number
  lng: number
  attributes: string
  facetTokens: string | null
  searchText: string
}

function row(p: MotoPartner, o: {
  slug: string; title: string; titleVi: string; description: string; descriptionVi: string; price: number; period: 'monthly' | 'daily'
  periods: ('daily' | 'monthly')[]; subcategorySlug: 'motorbike-rental' | 'ebike-rental'; transmission: 'automatic' | 'manual' | null; words: string[]
  /** The day price the shop lists for a bike whose card is priced by the month (the hub's day figures read it). */
  dayPrice?: number
}): MotoPartnerRow {
  const unit = listingMoneyFor({ categorySlug: 'rentals', listingType: 'rent', rentalPeriod: o.period })
  const attrs: Record<string, string> = { rentalPeriod: o.period }
  if (o.transmission) attrs.transmission = o.transmission
  if (o.period === 'monthly' && o.dayPrice && o.dayPrice > 0) attrs.dayPrice = String(o.dayPrice)
  return {
    externalId: `${p.handle}:${o.slug}`,
    title: o.title, titleVi: o.titleVi,
    description: o.description, descriptionVi: o.descriptionVi,
    price: o.price, priceUnit: unit.priceUnit, currency: '₫', negotiable: false,
    listingType: 'rent', subcategorySlug: o.subcategorySlug,
    city: p.city, district: p.district, location: `${p.district}, ${p.city}`, ...p.pin,
    attributes: JSON.stringify(attrs),
    facetTokens: buildFacetTokens({ rentalPeriod: o.periods }),
    searchText: buildSearchText([o.title, o.titleVi, p.name, p.district, ...o.words]),
  }
}

/** One Extra Mile bike's listing row (the storefront, category, photos, rank and publish state are the script's). */
export function stageExtraMileBike(b: ExtraMileBike, fx: Fx): MotoPartnerRow {
  const p = motoPartner('theextramile')!
  const { price, period } = extraMilePrice(b, fx)
  return row(p, {
    slug: b.slug, title: extraMileTitle(b, 'en'), titleVi: extraMileTitle(b, 'vi'),
    description: extraMileDescription(b, fx, 'en'), descriptionVi: extraMileDescription(b, fx, 'vi'),
    price, period, periods: b.city ? ['daily', 'monthly'] : ['daily'],
    // The bike page's own first-day price (in đồng, as the shop states it), for the hub's day figures (OpenSEO audit 2026-11-26).
    ...(b.city ? { dayPrice: b.city.firstDay } : {}),
    subcategorySlug: b.kind === 'ebike' ? 'ebike-rental' : 'motorbike-rental', transmission: b.transmission,
    words: [b.name, b.kind === 'ebike' ? 'thuê xe điện e-scooter electric rental' : 'thuê xe máy motorbike scooter rental', ...(b.road ? ['road trip phượt'] : [])],
  })
}

/** Saigon Scooter Centre's one listing row: priced at its cheapest scooter, the one its title names first. */
export function stageSscListing(fx: Fx): MotoPartnerRow {
  const p = motoPartner('saigonscootercentre')!
  return row(p, {
    slug: SSC_SLUG, title: sscTitle('en'), titleVi: sscTitle('vi'),
    description: sscDescription(fx, 'en'), descriptionVi: sscDescription(fx, 'vi'),
    price: usdToVnd(SSC_SCOOTERS[0].perDayUsd, fx.vndPerUsd), period: 'daily', periods: ['daily'],
    subcategorySlug: 'motorbike-rental', transmission: null,
    words: [...SSC_SCOOTERS.map((s) => s.name), 'vespa lambretta classic scooter thuê xe máy xe tay ga motorbike rental'],
  })
}

/** One HIMOTO model's listing row: priced at its cheapest day (oldest model years, 1–4 days), as the shop's own "from". */
export function stageHimotoModel(m: HimotoModel): MotoPartnerRow {
  const p = motoPartner('himoto')!
  const ev = m.table === 'Xe điện'
  return row(p, {
    slug: m.slug, title: himotoTitle(m, 'en'), titleVi: himotoTitle(m, 'vi'),
    description: himotoDescription(m, 'en'), descriptionVi: himotoDescription(m, 'vi'),
    price: himotoFrom(m), period: 'daily', periods: ['daily', 'monthly'],
    subcategorySlug: ev ? 'ebike-rental' : 'motorbike-rental',
    // A Wave is a gear bike (xe số); the scooters and the e-scooters are twist-and-go.
    transmission: m.table === 'Xe số' ? 'manual' : 'automatic',
    words: [m.name, 'Hanoi Hà Nội Hoàn Kiếm phố cổ old quarter', ev ? 'thuê xe điện e-scooter electric rental' : 'thuê xe máy motorbike scooter rental', ...(m.noLicence ? ['không cần bằng lái no licence'] : [])],
  })
}

/** HIMOTO's rent-to-own listing: priced BY THE MONTH (HIMOTO_OWN_MONTH — why on HIMOTO_OWN), its day price kept beside it. */
export function stageHimotoOwn(): MotoPartnerRow {
  const p = motoPartner('himoto')!
  return row(p, {
    slug: HIMOTO_OWN.slug, title: himotoOwnTitle('en'), titleVi: himotoOwnTitle('vi'),
    description: himotoOwnDescription('en'), descriptionVi: himotoOwnDescription('vi'),
    price: HIMOTO_OWN_MONTH, period: 'monthly', periods: ['monthly'], dayPrice: HIMOTO_OWN.wave[0],
    subcategorySlug: 'motorbike-rental', transmission: null,
    words: ['thuê sở hữu thuê mua rent to own lease Honda Wave Vision VinFast Evo Feliz', 'Hanoi Hà Nội xe máy motorbike'],
  })
}

/** One Dung Motorbikes listing row, priced by the day; its month, a travel rate on most pages, stays in the text with that label. */
export function stageDungBike(b: DungBike, fx: Fx): MotoPartnerRow {
  const p = motoPartner('dungmotorbikes')!
  return row(p, {
    slug: b.slug, title: dungTitle(b, 'en'), titleVi: dungTitle(b, 'vi'),
    description: dungDescription(b, fx, 'en'), descriptionVi: dungDescription(b, fx, 'vi'),
    price: usdToVnd(b.dayUsd, fx.vndPerUsd), period: 'daily', periods: b.monthUsd ? ['daily', 'monthly'] : ['daily'],
    subcategorySlug: 'motorbike-rental', transmission: b.gears === 'automatic' ? 'automatic' : 'manual',
    words: [b.name, 'thuê xe máy motorbike scooter rental one way một chiều phượt', ...(b.cc <= 50 ? ['không cần bằng lái no licence'] : [])],
  })
}

/** One Xe Tốt Xuân Hạnh listing row, priced at its first model's day (the 1-2 day price, the cheapest model's). */
export function stageXuanHanhListing(l: XuanHanhListing): MotoPartnerRow {
  const p = motoPartner('xetotxuanhanh')!
  return row(p, {
    slug: l.slug, title: xuanhanhTitle(l, 'en'), titleVi: xuanhanhTitle(l, 'vi'),
    description: xuanhanhDescription(l, 'en'), descriptionVi: xuanhanhDescription(l, 'vi'),
    price: l.models[0].day, period: 'daily', periods: ['daily', 'monthly'],
    subcategorySlug: 'motorbike-rental', transmission: l.gears === 'automatic' ? 'automatic' : 'manual',
    words: [...l.models.map((m) => m.name), 'thuê xe máy motorbike scooter rental sân bay Tân Sơn Nhất airport', ...(l.licence === 'none' ? ['không cần bằng lái no licence'] : [])],
  })
}

/** One Phuong Nam Motobike listing row, priced by the day at the higher of its page's prices. */
export function stagePhuongNamBike(b: PhuongNamBike, fx: Fx): MotoPartnerRow {
  const p = motoPartner('phuong-nam-motobike')!
  return row(p, {
    slug: b.slug, title: phuongnamTitle(b, 'en'), titleVi: phuongnamTitle(b, 'vi'),
    description: phuongnamDescription(b, fx, 'en'), descriptionVi: phuongnamDescription(b, fx, 'vi'),
    price: usdToVnd(b.day, fx.vndPerUsd), period: 'daily', periods: b.monthDay || b.month ? ['daily', 'monthly'] : ['daily'],
    subcategorySlug: 'motorbike-rental', transmission: b.gears === 'automatic' ? 'automatic' : 'manual',
    words: [b.name, 'Hanoi Hà Nội Hoàn Kiếm phố cổ old quarter thuê xe máy motorbike scooter rental', ...(b.oneWay ? ['one way một chiều phượt Hà Giang'] : [])],
  })
}

/** One guided tour's row: filed under Travel › Tours, not Rentals (motoRowCategory), at what one person pays. */
export function stagePhuongNamTour(t: PhuongNamTour, fx: Fx): MotoPartnerRow {
  const p = motoPartner('phuong-nam-motobike')!
  const unit = listingMoneyFor({ categorySlug: 'tickets-travel', listingType: 'sell' })
  const tourDuration = t.days === 1 ? 'day-trip' : t.days <= 3 ? '2-3-days' : '4-plus-days'
  return {
    externalId: `${p.handle}:tour-${t.slug}`,
    title: t.name, titleVi: t.nameVi,
    description: phuongnamTourDescription(t, fx, 'en'), descriptionVi: phuongnamTourDescription(t, fx, 'vi'),
    price: usdToVnd(phuongnamTourUsd(t), fx.vndPerUsd), priceUnit: unit.priceUnit, currency: '₫', negotiable: false,
    listingType: 'sell', subcategorySlug: 'tours',
    city: p.city, district: p.district, location: `${p.district}, ${p.city}`, ...p.pin,
    attributes: JSON.stringify({ tourDuration }), facetTokens: buildFacetTokens({ tourDuration }),
    searchText: buildSearchText([t.name, t.nameVi, p.name, p.district, 'tour xe máy motorbike tour Hanoi Hà Nội phượt']),
  }
}

/** The category a row is filed under: a tour is Travel, everything else here is a rental. */
export const motoRowCategory = (r: Pick<MotoPartnerRow, 'subcategorySlug'>): 'rentals' | 'tickets-travel' => (r.subcategorySlug === 'tours' ? 'tickets-travel' : 'rentals')

/** What the research file says about a bike (data.json `bikes`), for the run's consistency check. */
export type ResearchBike = {
  slug: string
  cityFirst: number | null
  cityMonth: number | null
  /** "4,000,000 VND" / "150 USD" / "NA", as the bike page prints it. */
  deposit: string | null
  roadFirstUsd: number | null
  cityTable?: { month: number; d2: number; d7: number; d14: number; waiver30: number } | null
  roadTable?: { d1: number; d7: number; d14: number; d30: number; oneWayExtra: number } | null
}

/**
 * Why a bike cannot be written from this read of the research, or null. EVERY figure the listing prints is compared, not
 * only its card price (commit-gate review, codex 2026-11-22): the first day, the month, the deposit, and each table row —
 * and a table this module prints must be the research's table for a month that agrees with the bike page.
 */
export function extraMileResearchProblem(b: ExtraMileBike, r: ResearchBike | undefined): string | null {
  const id = `theextramile:${b.slug}`
  if (!r) return `${id}: not in the research file`
  const differs = (what: string, mine: unknown, theirs: unknown) => (JSON.stringify(mine ?? null) === JSON.stringify(theirs ?? null) ? null : `${id}: ${what} — the research says ${JSON.stringify(theirs ?? null)}, this module says ${JSON.stringify(mine ?? null)}`)
  const depositVnd = r.deposit && /VND/.test(r.deposit) ? Number(r.deposit.replace(/\D/g, '')) : null
  const c = b.city
  const cityTable = r.cityTable && r.cityTable.month === r.cityMonth ? { d2: r.cityTable.d2, d7: r.cityTable.d7, d14: r.cityTable.d14, waiver30: r.cityTable.waiver30 } : null
  const roadTable = r.roadTable && r.roadTable.d1 === r.roadFirstUsd ? { d7: r.roadTable.d7, d14: r.roadTable.d14, d30: r.roadTable.d30 } : null
  return differs('a month', c?.month, r.cityMonth)
    ?? differs('the first day', c?.firstDay, r.cityFirst)
    ?? (c ? differs('the deposit', c.deposit, depositVnd) : null)
    ?? (c ? differs('the city table', c.table, cityTable) : null)
    ?? differs('a road-trip day (USD)', b.road?.firstDayUsd, r.roadFirstUsd)
    ?? (b.road ? differs('the road-trip table', b.road.table, roadTable) : null)
    ?? (b.road?.table ? differs('the one-way extra (USD)', ONE_WAY_EXTRA_USD, r.roadTable?.oneWayExtra) : null)
}

/** SSC's research (data.json `scooters`): the same three prices, or the run stops. */
export function sscResearchProblem(r: { key: string; perDayUsd: number }[] | undefined): string | null {
  for (const s of SSC_SCOOTERS) {
    const found = r?.find((x) => x.key === s.key)
    if (!found) return `saigonscootercentre: ${s.key} is not in the research file`
    if (found.perDayUsd !== s.perDayUsd) return `saigonscootercentre: the research says ${found.perDayUsd} USD a day for ${s.key}, this module says ${s.perDayUsd}`
  }
  return null
}

export type MotoPartnerSeller = { id: string; ownerId: string | null; ownerEmail: string | null; officialPartner: boolean; trustScore: number; location: string | null }

/** Why these rows must not go on this storefront, or null. Handle AND owner email AND official partner, as the car partners. */
export function motoPartnerSellerRefusal(p: MotoPartner, seller: MotoPartnerSeller | null): string | null {
  if (!seller) return `no storefront with the handle "${p.handle}" — register it first: bun --env-file=.env scripts/register-partner-seller.mjs ${p.handle} --apply`
  if (!seller.ownerId) return `the "${p.handle}" storefront (${seller.id}) has no owning account — a renter's message would reach nobody`
  if (p.sellerId && seller.id !== p.sellerId) return `the "${p.handle}" handle now belongs to another storefront (${seller.id}), not ${p.sellerId}`
  if (!p.email && !p.sellerId) return `"${p.handle}" names neither an email nor a storefront`
  if (p.email && (seller.ownerEmail ?? '').toLowerCase() !== p.email) return `the "${p.handle}" storefront (${seller.id}) is owned by ${seller.ownerEmail ?? 'an account with no email'}, not ${p.email}`
  if (!seller.officialPartner) return `the "${p.handle}" storefront (${seller.id}) is not an official partner yet — run scripts/set-official-partner.mjs ${p.handle} --apply first`
  return null
}
