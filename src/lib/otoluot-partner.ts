/**
 * Ô TÔ LƯỚT SÀI GÒN (otoluotsaigon.com): a used-car showroom in Ho Chi Minh City, eno's first partner that SELLS cars. Each
 * car is written ONCE on the showroom's own storefront (/otoluotsaigon), then it is the admin's to manage.
 *
 * Owner, 2026-12-07: "https://www.otoluotsaigon.com/ add them as a partner" ("it has 57 cars"). As every partner since
 * 2026-11-17: official badge, chat-only, home strip, an eno-managed login (support+<handle>@eno.vn).
 *
 * Pure — the I/O is scripts/import-otoluot.ts, after scripts/import-car-partners.ts.
 *
 * ⛔ EVERY FIGURE HERE IS THE SHOWROOM'S OWN, READ OFF ITS SITE ON 2026-12-07 (research kept in
 * ~/eno-otoluot-partner-2026-12-07/data.json; `key` is the car's key there, and the importer refuses a run whose research
 * disagrees with a price below). Each car page carries the figures twice — a spec table (schema.org Car) and the showroom's
 * own text — and where they disagree this file takes what is certain, never a guess:
 *  · KILOMETRES: two different figures → neither is printed ("ask the showroom", `kmNote` says which two). Two spec tables
 *    dropped the thousands (45 and 75 km on cars whose text says 45,000 and 75,000): the text's figure.
 *  · GEARBOX: all 57 spec tables say automatic, as published. Where the text names the gearbox it wins (two Xpander/Avanza
 *    manuals); where the text says both, or on the Transit van (sold in Vietnam only with a manual gearbox), none is printed.
 *  · BODY by MODEL, not by row: the spec table files one model under different shapes (Xpander as SUV and MPV, a Custin, a
 *    Sedona and a Wigo as sedans), and the Body filter must not split a model. Each model's shape is BODY_BY_MODEL below.
 *  · FUEL as the spec says, except where the text or the model says otherwise: the VF8 is electric (its spec says petrol,
 *    its text "điện"), the Carnival's text says "FULL DẦU" (spec: petrol), the Custin 2.0T is petrol (spec: diesel; Hyundai
 *    sells no diesel Custin), the Ertiga Hybrid is a hybrid (FUEL_FIX below).
 *  · YEAR / SEATS: the text where it states one plainly (an Avanza whose spec says 2026 and whose text says 2023 twice; a
 *    Carens the text calls a 7-seater). PRICE: always the page's current price (its text sometimes still has an older one).
 *  · NAMES as the cars are: the site files three MG5s under Mazda and Chevrolet and an XL7 under Toyota, and spells
 *    "everst", "turneo", "altits", "preminium" — the names below are the cars' real ones.
 *
 * ⛔ ONLY ENGLISH AND VIETNAMESE ARE WRITTEN HERE. The other languages come from Reach's translation of every live listing
 * text (EVERY_LANGUAGE_SELLERS in src/lib/mt-job.ts), run by hand once after the import.
 *
 * ⛔ EVERY ROW CARRIES WHAT THE UCP CATALOG MAPS (owner, 2026-12-07: "make sure all new imports follow ucp data structure";
 * src/lib/ucp/catalog.ts): condition 'used', the brand as a Brand row's slug (metadata.brand — eno has no MG row, so the
 * four MG5s carry none rather than an invented one), the model without the make (metadata.model), Vehicles › Car (Google
 * category 916), the district and city, a whole-đồng price. No GTIN (a car has none) and no return policy: the showroom
 * publishes warranty and sale terms but no returns page, and PARTNER_RETURN_POLICIES links only a shop's own one.
 *
 * ⛔ NO PHONE, LINK, EMAIL OR STREET ADDRESS IN A LISTING TEXT (assertCleanTexts refuses them): an official partner is
 * chat-only. The address is the storefront's (Seller.location), the pin the map's.
 */
import { buildSearchText } from './fold'
import { listingMoneyFor } from './taxonomy'
import { formatMoneyFull } from './vnd'

type Lang = 'en' | 'vi'
type Text = Record<Lang, string>
export type Gearbox = 'automatic' | 'manual'
export type Fuel = 'petrol' | 'diesel' | 'hybrid' | 'electric'
export type Body = 'minivan-mpv' | 'suv-crossover' | 'sedan' | 'hatchback' | 'van'
export type Colour = 'white' | 'red' | 'grey' | 'black' | 'blue' | 'neutral' | 'other'

export type UsedCar = {
  /** The research's key (shop model slug + year + the page's id); the listing's externalId is `otoluotsaigon:<key>`. */
  key: string
  /** Make, model and variant as the car really is (see the header): the same in both languages. */
  name: string
  year: number
  /** Odometer in km; null when the showroom's page gives two figures (kmNote says which). */
  km: number | null
  kmNote?: string
  /** Đồng, the page's current price. */
  price: number
  gearbox: Gearbox | null
  fuel: Fuel
  seats: number | null
  body: Body
  color: Colour
  /** Litres, only where the name states it (Custin 2.0T, Altis 1.8G). */
  engineL?: number
  /** The showroom's text says the price includes the ownership transfer ("bao tên"). */
  transferIncluded: boolean
  /** The showroom's text invites an offer ("thương lượng"). */
  negotiable: boolean
  /** Why this car is not written (yet): the importer skips it and says so. */
  held?: string
}

/**
 * ⛔ HELD, from the photo check of 2026-12-07 (every photo looked at): a listing's photos must show THAT car, whole.
 * Four cars have no photo of the whole car (interior or close-ups only; two of those sets carry another dealer's plate or
 * were shot elsewhere); two Velozes of different years and prices share six photos, so neither set can be said to be its
 * car; and one Tucson is the other listed twice (same year, colour, 55,000 km and photos). Ask the showroom, then write them.
 */
const HELD: Record<string, string> = {
  'mazda-3-2024-7263': 'close-ups only, four of them with another dealer\'s plate ("Ô TÔ LƯỚT TÂY BẮC")',
  'vinfast-vf8-2023-5756': 'interior only, shot in a home garage; its exterior shots show readable plates and faces',
  'mitsubishi-xpander-cross-2023-7151': 'interior and a wheel only; its exterior shots show readable plates',
  'kia-carens-luxury-2024-9687': 'interior only',
  'toyota-veloz-2023-0613': 'six of its photos are also toyota-veloz-top-2024-2510\'s (another year and price)',
  'toyota-veloz-top-2024-2510': 'six of its photos are also toyota-veloz-2023-0613\'s (another year and price)',
  'hyundai-tucson-2021-8364': 'the same car as hyundai-tucson-2021-9102 (same year, colour, km and photos), listed twice',
}

export const OTOLUOT = {
  handle: 'otoluotsaigon',
  name: 'Ô Tô Lướt Sài Gòn',
  email: 'support+otoluotsaigon@eno.vn',
  address: '1060 Nguyễn Ảnh Thủ, Phường Trung Mỹ Tây, Thành phố Hồ Chí Minh',
  district: 'Quận 12',
  /** Street level (photon.komoot.io, Nguyễn Ảnh Thủ in Trung Mỹ Tây, read 2026-12-07), not a survey mark. */
  pin: { lat: 10.87104, lng: 106.6214 },
  site: 'https://www.otoluotsaigon.com',
} as const

const money = (n: number, lang: Lang) => formatMoneyFull(n, '₫', lang)
const km = (n: number, lang: Lang) => `${n.toLocaleString(lang === 'vi' ? 'vi-VN' : 'en-US')} km`
const SOURCE: Text = {
  en: 'Details as Ô Tô Lướt Sài Gòn publishes them, read 7 December 2026.',
  vi: 'Thông tin theo Ô Tô Lướt Sài Gòn công bố, cập nhật 07/12/2026.',
}

/** The showroom's own sale, payment and warranty pages (/chinh-sach/*, /lien-he), one bullet each, nothing added. */
const TERMS: { en: readonly string[]; vi: readonly string[] } = {
  en: [
    'See the car and take it for a test drive before you decide.',
    'The showroom handles the transfer of ownership, the notarisation and the registration.',
    'Pay in cash, by bank transfer or with a loan through the showroom\'s partner banks; the bank sets the amount, rate and term.',
    'Once the price is agreed, a deposit holds the car; the rest is paid when the sale contract is signed, with a receipt for every payment.',
    'Each car is technically checked before handover, with free technical advice after the sale; faults the showroom committed to are fixed as the contract states.',
    'Open 7:30–19:00 every day.',
  ],
  vi: [
    'Xem xe và lái thử trước khi quyết định mua.',
    'Showroom hỗ trợ trọn gói thủ tục sang tên, công chứng, đăng ký xe.',
    'Thanh toán bằng tiền mặt, chuyển khoản hoặc trả góp qua ngân hàng liên kết; hạn mức, lãi suất và thời hạn do ngân hàng quyết định.',
    'Sau khi thống nhất giá, khách đặt cọc giữ xe và thanh toán phần còn lại khi ký hợp đồng mua bán; mọi khoản thanh toán đều có biên nhận.',
    'Xe được kiểm tra kỹ thuật trước khi bàn giao, tư vấn kỹ thuật miễn phí sau khi mua; lỗi kỹ thuật đã cam kết được khắc phục theo hợp đồng.',
    'Mở cửa 7:30–19:00 tất cả các ngày trong tuần.',
  ],
}

const GEARBOX: Record<Gearbox, Text> = { automatic: { en: 'automatic', vi: 'số tự động' }, manual: { en: 'manual', vi: 'số sàn' } }
const FUEL: Record<Fuel, Text> = { petrol: { en: 'petrol', vi: 'xăng' }, diesel: { en: 'diesel', vi: 'dầu (diesel)' }, hybrid: { en: 'hybrid (petrol)', vi: 'hybrid (xăng)' }, electric: { en: 'electric', vi: 'điện' } }
const BODY: Record<Body, Text> = {
  'minivan-mpv': { en: 'MPV', vi: 'MPV' }, 'suv-crossover': { en: 'SUV', vi: 'SUV' }, sedan: { en: 'sedan', vi: 'sedan' }, hatchback: { en: 'hatchback', vi: 'hatchback' }, van: { en: 'van', vi: 'xe van' },
}
const COLOUR: Record<Colour, Text> = {
  white: { en: 'white', vi: 'trắng' }, red: { en: 'red', vi: 'đỏ' }, grey: { en: 'silver', vi: 'bạc' }, black: { en: 'black', vi: 'đen' },
  blue: { en: 'blue', vi: 'xanh dương' }, neutral: { en: 'yellow', vi: 'vàng' }, other: { en: 'brown', vi: 'nâu' },
}

/** Each model's shape (first match by name prefix): the Body filter files a model once (header). */
const BODY_BY_MODEL: readonly (readonly [string, Body])[] = [
  ['Mitsubishi Xpander', 'minivan-mpv'], ['Hyundai Stargazer', 'minivan-mpv'], ['Hyundai Custin', 'minivan-mpv'], ['Kia Carnival', 'minivan-mpv'],
  ['Kia Sedona', 'minivan-mpv'], ['Kia Carens', 'minivan-mpv'], ['Toyota Veloz', 'minivan-mpv'], ['Toyota Avanza', 'minivan-mpv'],
  ['Toyota Innova', 'minivan-mpv'], ['Suzuki Ertiga', 'minivan-mpv'], ['Suzuki XL7', 'minivan-mpv'], ['VinFast Limo Green', 'minivan-mpv'],
  ['Ford Tourneo', 'minivan-mpv'], ['Ford Everest', 'suv-crossover'], ['Hyundai Tucson', 'suv-crossover'], ['Toyota Raize', 'suv-crossover'],
  ['VinFast VF8', 'suv-crossover'], ['Toyota Corolla Altis', 'sedan'], ['Kia Cerato', 'sedan'], ['MG5', 'sedan'], ['Mazda 3', 'sedan'],
  ['Toyota Wigo', 'hatchback'], ['Ford Transit Van', 'van'],
]
export function bodyOf(name: string): Body {
  const hit = BODY_BY_MODEL.find(([prefix]) => name === prefix || name.startsWith(`${prefix} `))
  if (!hit) throw new Error(`no body type for "${name}" — add the model to BODY_BY_MODEL`)
  return hit[1]
}
/** Fuel where the text or the model corrects the spec table (header). */
const FUEL_FIX: Record<string, Fuel> = {
  'vinfast-vf8-2023-0634': 'electric', 'vinfast-vf8-2023-5756': 'electric', 'kia-canival-signival-2022-3085': 'diesel',
  'hyundai-custin-2-0t-2023-5756': 'petrol', 'suzuki-ertiga-hybrid-2022-4288': 'hybrid',
}

export const OTOLUOT_CARS: readonly UsedCar[] = ([
  { key: 'ford-transit-van-2019-0793', name: 'Ford Transit Van', year: 2019, km: 160000, price: 319_000_000, gearbox: null, fuel: 'diesel', seats: null, body: 'van', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'hyundai-stargazer-2024-3225', name: 'Hyundai Stargazer', year: 2024, km: 45000, price: 379_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: true },
  { key: 'mitsubishi-xpander-cross-2024-4698', name: 'Mitsubishi Xpander Cross', year: 2024, km: 66000, price: 499_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: false, negotiable: false },
  { key: 'toyota-veloz-cross-top-2022-4541', name: 'Toyota Veloz Cross Top', year: 2022, km: 55000, price: 469_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'ford-everst-2018-6673', name: 'Ford Everest', year: 2018, km: 85000, price: 569_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'ford-everst-titanium-2018-3652', name: 'Ford Everest Titanium', year: 2018, km: 80000, price: 569_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'ford-turneo-2019-9094', name: 'Ford Tourneo', year: 2019, km: 85000, price: 489_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: false, negotiable: false },
  { key: 'hyundai-custin-2-0t-2023-5756', name: 'Hyundai Custin 2.0T', year: 2023, km: 46000, price: 699_000_000, gearbox: 'automatic', fuel: 'diesel', seats: 7, body: 'sedan', color: 'white', transferIncluded: true, negotiable: false, engineL: 2.0 },
  { key: 'hyundai-stargazer-x-2025-3446', name: 'Hyundai Stargazer X', year: 2025, km: 40000, price: 448_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'hyundai-stargazer-x-2024-5955', name: 'Hyundai Stargazer X', year: 2024, km: 55000, price: 439_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'hyundai-stargazer-x-2024-3500', name: 'Hyundai Stargazer X', year: 2024, km: 35000, price: 439_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'hyundai-tucson-2021-9102', name: 'Hyundai Tucson', year: 2021, km: 55000, price: 679_000_000, gearbox: 'automatic', fuel: 'diesel', seats: 5, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'hyundai-tucson-2021-8364', name: 'Hyundai Tucson', year: 2021, km: 55000, price: 676_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'kia-carens-luxury-2024-9687', name: 'Kia Carens Luxury', year: 2024, km: null, price: 495_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'black', transferIncluded: true, negotiable: false, kmNote: '55,000 in its specs, 50,000 in its text' },
  { key: 'kia-carens-2024-9221', name: 'Kia Carens SX', year: 2024, km: 41000, price: 499_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'kia-canival-signival-2022-3085', name: 'Kia Carnival Signature', year: 2022, km: 80000, price: 839_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'kia-cerato-pre-2021-5362', name: 'Kia Cerato Premium', year: 2021, km: 60000, price: 399_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'kia-sedona-2016-9280', name: 'Kia Sedona', year: 2016, km: 110000, price: 429_000_000, gearbox: 'automatic', fuel: 'diesel', seats: 7, body: 'sedan', color: 'white', transferIncluded: false, negotiable: false },
  { key: 'vinfast-limo-green-2026-1900', name: 'VinFast Limo Green', year: 2026, km: null, price: 569_000_000, gearbox: 'automatic', fuel: 'electric', seats: 7, body: 'minivan-mpv', color: 'black', transferIncluded: true, negotiable: false, kmNote: '30,000 in its specs, 3,000 in its headline' },
  { key: 'mazda-mg5-2023-3773', name: 'MG5', year: 2023, km: 45000, price: 359_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'neutral', transferIncluded: true, negotiable: false },
  { key: 'mazda-mg5-2024-2556', name: 'MG5', year: 2024, km: 63000, price: 325_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'black', transferIncluded: true, negotiable: false },
  { key: 'mazda-mg5-luxury-2022-8668', name: 'MG5 Luxury', year: 2022, km: 40000, price: 345_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'chevrolet-mg5-2022-9141', name: 'MG5 Luxury', year: 2022, km: 45000, price: 346_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'red', transferIncluded: false, negotiable: false },
  { key: 'mitsubishi-xpander-2021-1117', name: 'Mitsubishi Xpander', year: 2021, km: 85000, price: 345_000_000, gearbox: 'manual', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: false, negotiable: false },
  { key: 'mitsubishi-xpander-2022-8330', name: 'Mitsubishi Xpander', year: 2022, km: 65000, price: 399_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: false, negotiable: false },
  { key: 'mitsubishi-xpander-preminium-2024-3025', name: 'Mitsubishi Xpander Premium', year: 2024, km: 50000, price: 499_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-cross-2026-8789', name: 'Mitsubishi Xpander Cross', year: 2026, km: 15000, price: 575_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-2026-0487', name: 'Mitsubishi Xpander', year: 2026, km: 14000, price: 569_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: false, negotiable: false },
  { key: 'mitsubishi-xpander-preminium-2023-7105', name: 'Mitsubishi Xpander Premium', year: 2023, km: 58000, price: 459_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-preminium-2023-1563', name: 'Mitsubishi Xpander Premium', year: 2023, km: 55000, price: 489_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: true },
  { key: 'mitsubishi-xpander-preminium-2022-9282', name: 'Mitsubishi Xpander Premium', year: 2022, km: null, price: 479_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: false, negotiable: false, kmNote: '55,000 in its specs, 50,000 in its text' },
  { key: 'mitsubishi-xpander-preminium-2025-2893', name: 'Mitsubishi Xpander Premium', year: 2025, km: 20000, price: 495_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-2020-0276', name: 'Mitsubishi Xpander', year: 2020, km: 70000, price: 389_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'vinfast-limo-green-2026-9365', name: 'VinFast Limo Green', year: 2026, km: 20000, price: 575_000_000, gearbox: 'automatic', fuel: 'electric', seats: 7, body: 'minivan-mpv', color: 'black', transferIncluded: true, negotiable: true },
  { key: 'mazda-3-2024-7263', name: 'Mazda 3', year: 2024, km: 25000, price: 479_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-preminium-2024-6697', name: 'Mitsubishi Xpander Premium', year: 2024, km: 50000, price: 495_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'suzuki-ertiga-2019-1438', name: 'Suzuki Ertiga', year: 2019, km: 91000, price: 319_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'suzuki-ertiga-hybrid-2022-4288', name: 'Suzuki Ertiga Hybrid', year: 2022, km: 45000, price: 369_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'other', transferIncluded: true, negotiable: false },
  { key: 'suzuki-xl7-2022-5270', name: 'Suzuki XL7', year: 2022, km: 70000, price: 379_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'other', transferIncluded: false, negotiable: false },
  { key: 'toyota-xl7-2022-8534', name: 'Suzuki XL7', year: 2022, km: 70000, price: 389_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'toyota-altits-2018-6609', name: 'Toyota Corolla Altis 1.8G', year: 2018, km: 70000, price: 439_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'white', transferIncluded: true, negotiable: false, engineL: 1.8 },
  { key: 'toyota-avanza-2022-1542', name: 'Toyota Avanza', year: 2022, km: 75000, price: 339_000_000, gearbox: 'manual', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'toyota-avanza-2026-5354', name: 'Toyota Avanza', year: 2023, km: 65000, price: 409_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'toyota-avanza-2023-2389', name: 'Toyota Avanza', year: 2023, km: 65000, price: 425_000_000, gearbox: null, fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'toyota-avanza-2023-5168', name: 'Toyota Avanza', year: 2023, km: 90000, price: 425_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'toyota-innova-2018-9454', name: 'Toyota Innova', year: 2018, km: 80000, price: 329_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'grey', transferIncluded: false, negotiable: false },
  { key: 'toyota-raize-2025-4367', name: 'Toyota Raize', year: 2025, km: 36000, price: 439_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'suv-crossover', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'toyota-veloz-2022-0364', name: 'Toyota Veloz', year: 2022, km: 65000, price: 439_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'toyota-veloz-cross-top-2024-1762', name: 'Toyota Veloz Cross Top', year: 2024, km: 40000, price: 495_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'toyota-veloz-top-2022-4319', name: 'Toyota Veloz Top', year: 2022, km: 60000, price: 439_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'grey', transferIncluded: true, negotiable: false },
  { key: 'toyota-veloz-2023-0613', name: 'Toyota Veloz', year: 2023, km: 50000, price: 489_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'toyota-veloz-top-2024-2510', name: 'Toyota Veloz Top', year: 2024, km: null, price: 494_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'minivan-mpv', color: 'white', transferIncluded: true, negotiable: false, kmNote: '35,000 in its specs, 50,000 in its text' },
  { key: 'toyota-wigo-2023-7212', name: 'Toyota Wigo', year: 2023, km: 60000, price: 329_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'sedan', color: 'red', transferIncluded: true, negotiable: false },
  { key: 'vinfast-vf8-2023-0634', name: 'VinFast VF8', year: 2023, km: 90000, price: 549_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'suv-crossover', color: 'blue', transferIncluded: true, negotiable: false },
  { key: 'vinfast-vf8-2023-5756', name: 'VinFast VF8', year: 2023, km: 90000, price: 559_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 5, body: 'suv-crossover', color: 'blue', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-cross-2023-7151', name: 'Mitsubishi Xpander Cross', year: 2023, km: 80000, price: 499_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
  { key: 'mitsubishi-xpander-cross-2023-4839', name: 'Mitsubishi Xpander Cross', year: 2023, km: 50000, price: 495_000_000, gearbox: 'automatic', fuel: 'petrol', seats: 7, body: 'suv-crossover', color: 'white', transferIncluded: true, negotiable: false },
] satisfies UsedCar[]).map((c): UsedCar => ({
  ...c,
  body: bodyOf(c.name),
  ...(Object.hasOwn(FUEL_FIX, c.key) ? { fuel: FUEL_FIX[c.key] } : {}),
  ...(Object.hasOwn(HELD, c.key) ? { held: HELD[c.key] } : {}),
}))

export function usedCarTitle(c: UsedCar, lang: Lang): string {
  if (lang === 'vi') return `${c.name} ${c.year} cũ${c.km !== null ? `, đã đi ${km(c.km, 'vi')}` : ''}`
  return `Used ${c.name} ${c.year}${c.km !== null ? `, ${km(c.km, 'en')}` : ''}`
}

const section = (heading: string, lines: readonly string[]) => `# ${heading}\n${lines.join('\n')}`
const bullets = (items: readonly string[]) => items.map((i) => `- ${i}`)

/** One car's description: what it is, its figures, its price, how buying from the showroom works, and whose figures they are. */
export function usedCarDescription(c: UsedCar, lang: Lang): string {
  const en = lang === 'en'
  const intro = en
    ? `${c.name} ${c.year} for sale at ${OTOLUOT.name}, a used-car showroom in Ho Chi Minh City. Message the showroom here on eno to ask about the car or book a viewing and a test drive.`
    : `Bán ${c.name} ${c.year} tại ${OTOLUOT.name}, showroom ô tô lướt, xe cũ tại TP. Hồ Chí Minh. Nhắn tin cho showroom ngay trên eno để hỏi về xe hoặc hẹn xem xe, lái thử.`
  const facts = [
    en ? `Year: ${c.year}` : `Năm sản xuất: ${c.year}`,
    c.km !== null ? (en ? `Odometer: ${km(c.km, 'en')}` : `Số km đã đi: ${km(c.km, 'vi')}`) : (en ? 'Odometer: ask the showroom' : 'Số km đã đi: hỏi showroom'),
    c.gearbox ? (en ? `Gearbox: ${GEARBOX[c.gearbox].en}` : `Hộp số: ${GEARBOX[c.gearbox].vi}`) : (en ? 'Gearbox: ask the showroom' : 'Hộp số: hỏi showroom'),
    en ? `Fuel: ${FUEL[c.fuel].en}` : `Nhiên liệu: ${FUEL[c.fuel].vi}`,
    ...(c.engineL ? [en ? `Engine: ${c.engineL.toFixed(1)} L` : `Động cơ: ${c.engineL.toFixed(1).replace('.', ',')} L`] : []),
    ...(c.seats ? [en ? `Seats: ${c.seats}` : `Số chỗ: ${c.seats}`] : []),
    en ? `Body: ${BODY[c.body].en}` : `Kiểu dáng: ${BODY[c.body].vi}`,
    en ? `Colour: ${COLOUR[c.color].en}` : `Màu xe: ${COLOUR[c.color].vi}`,
    en ? 'Checked by the showroom before it was listed ("Đã kiểm định"): ask to see what was checked.' : 'Xe được showroom gắn nhãn "Đã kiểm định": hỏi showroom phạm vi kiểm tra và hồ sơ thực tế.',
  ]
  const price = [
    money(c.price, lang),
    ...(c.transferIncluded ? [en ? 'The price includes the transfer of ownership ("bao tên").' : 'Giá đã bao tên (bao gồm thủ tục sang tên).'] : []),
    ...(c.negotiable ? [en ? 'The showroom invites offers.' : 'Showroom sẵn sàng thương lượng.'] : []),
  ]
  return [
    intro,
    section(en ? 'The car' : 'Thông tin xe', bullets(facts)),
    section(en ? 'Price' : 'Giá bán', bullets(price)),
    section(en ? `Buying from ${OTOLUOT.name}` : `Mua xe tại ${OTOLUOT.name}`, bullets(TERMS[lang])),
    SOURCE[lang],
  ].join('\n\n')
}

export type UsedCarRow = {
  externalId: string
  title: string
  titleVi: string
  description: string
  descriptionVi: string
  price: number
  priceUnit: string
  currency: string
  negotiable: boolean
  listingType: 'sell'
  subcategorySlug: 'car'
  condition: 'used'
  brandSlug: string | null
  year: number
  mileageKm: number | null
  engineL: number | null
  model: string
  city: string
  district: string
  location: string
  lat: number
  lng: number
  attributes: string
  facetTokens: null
  searchText: string
}

/**
 * The make's Brand row (slug) and the model without it, for the UCP catalog's metadata. Only makes eno's Brand table has
 * (read 2026-12-07: ford, hyundai, kia, mazda, mitsubishi, suzuki, toyota, vinfast); any other is no brand, never a guess.
 */
const MAKES: Record<string, string> = {
  Ford: 'ford', Hyundai: 'hyundai', Kia: 'kia', Mazda: 'mazda', Mitsubishi: 'mitsubishi', Suzuki: 'suzuki', Toyota: 'toyota', VinFast: 'vinfast',
}
export function makeAndModel(name: string): { brandSlug: string | null; model: string } {
  const [make, ...rest] = name.split(' ')
  const slug = Object.hasOwn(MAKES, make) ? MAKES[make] : null
  return slug && rest.length ? { brandSlug: slug, model: rest.join(' ') } : { brandSlug: null, model: name }
}

/** The listing row of one car (the storefront, category, photos, rank and publish state are the script's). */
export function stageUsedCar(c: UsedCar): UsedCarRow {
  const unit = listingMoneyFor({ categorySlug: 'vehicles', subcategorySlug: 'car', listingType: 'sell' })
  const title = usedCarTitle(c, 'en')
  const titleVi = usedCarTitle(c, 'vi')
  // The Vehicles › Car filters (taxonomy.ts): toggles in `attributes`, year / mileage / engine in their columns.
  const attrs: Record<string, string> = { fuel: c.fuel, bodyType: c.body, color: c.color }
  if (c.gearbox) attrs.transmission = c.gearbox
  return {
    externalId: `${OTOLUOT.handle}:${c.key}`,
    title, titleVi,
    description: usedCarDescription(c, 'en'),
    descriptionVi: usedCarDescription(c, 'vi'),
    price: c.price,
    priceUnit: unit.priceUnit,
    currency: '₫',
    negotiable: false, // big-ticket: no offer button (owner, 2026-12-22); the text still says when the showroom invites offers
    listingType: 'sell',
    subcategorySlug: 'car',
    condition: 'used',
    ...makeAndModel(c.name),
    year: c.year,
    mileageKm: c.km,
    engineL: c.engineL ?? null,
    city: 'Hồ Chí Minh',
    district: OTOLUOT.district,
    location: `${OTOLUOT.district}, Hồ Chí Minh`,
    ...OTOLUOT.pin,
    attributes: JSON.stringify(attrs),
    facetTokens: null,
    searchText: buildSearchText([title, titleVi, c.name, OTOLUOT.name, 'otoluotsaigon', OTOLUOT.district, 'ô tô cũ xe cũ ô tô lướt used car for sale mua bán ô tô']),
  }
}

/** What the research file says about one car, for the run's consistency check (data.json `cars`). */
export type ResearchUsedCar = { key: string; price: number | null; url: string; availability?: string | null; photoFiles?: string[] | null }

/**
 * Why a car cannot be written from this read of the research, or null: a car the site no longer lists, one marked sold, or
 * a moved price means the figures here are stale. The key carries the page's own id, so a reorder cannot swap PHOTOS.
 */
export function usedCarResearchProblem(c: UsedCar, r: ResearchUsedCar | undefined): string | null {
  if (!r) return `${c.key}: not in the research file — the showroom no longer lists it, or the research is another read`
  if (r.price !== c.price) return `${c.key}: the research says ${r.price} đ, this module says ${c.price}`
  if (r.availability && !/InStock$/.test(r.availability)) return `${c.key}: the showroom marks it ${r.availability}`
  return null
}

export type UsedCarSeller = { id: string; ownerId: string | null; ownerEmail: string | null; officialPartner: boolean; trustScore: number; location: string | null }

/** Why these rows must not go on this storefront, or null. Handle AND owner email AND official partner, as the car partners. */
export function otoluotSellerRefusal(seller: UsedCarSeller | null): string | null {
  const h = OTOLUOT.handle
  if (!seller) return `no storefront with the handle "${h}" — register it first: bun --env-file=.env scripts/register-partner-seller.mjs ${h} --apply`
  if (!seller.ownerId) return `the "${h}" storefront (${seller.id}) has no owning account — a buyer's message would reach nobody`
  if ((seller.ownerEmail ?? '').toLowerCase() !== OTOLUOT.email) return `the "${h}" storefront (${seller.id}) is owned by ${seller.ownerEmail ?? 'an account with no email'}, not ${OTOLUOT.email}`
  if (!seller.officialPartner) return `the "${h}" storefront (${seller.id}) is not an official partner yet — run scripts/set-official-partner.mjs ${h} --apply first`
  return null
}
