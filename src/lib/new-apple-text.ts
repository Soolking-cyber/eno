import { decodeEntities } from '@/lib/feed-text'
import type { NewAppleLine, NewAppleShop } from '@/lib/new-apple'
import { homeLineOf, screenCm, tvFacts } from '@/lib/new-home-lines'

/**
 * ── THE WORDS OF A NEW-APPLE LISTING, WRITTEN BY CODE ───────────────────────────────────────────────────────────────
 *
 * No machine translation and no model (src/lib/new-apple.ts): the English and Vietnamese text is built here from the shop's
 * product name and the facts the site can stand behind — new, which shop lists it, how buying works, that we may earn.
 * ⛔ NO SITE NAME: the row is shared by both editions (one database), so the text never says "eno.vn" (commit gate, opus).
 * ⛔ NO PRICE IN THE TEXT. The nightly changes the price; a sentence quoting one would go stale the first night.
 * ⛔ "CHÍNH HÃNG" ONLY WHEN THE SHOP SAYS IT. CellphoneS writes "| Chính hãng Apple Việt Nam" on its Macs; ShopDunk and Hoàng Hà's
 * iPhone 18 names say nothing, and the listing does not claim for them what their own title does not.
 * ⚠️ Long enough to be indexed: an import under 200 characters of description is noindexed (src/lib/thin-import.ts), and every
 * row's text differs by its own title (src/lib/duplicate-import.ts compares within a storefront).
 */

const clean = (s: string) => decodeEntities(s).normalize('NFC').replace(/[‐-―]/g, '-').replace(/\s+/g, ' ').trim()

/** The shop says it is Apple Vietnam stock (the VN/A distribution). */
const saysGenuine = (name: string) => /chính\s*hãng|(?<![\p{L}])VN\/A(?![\p{L}])/iu.test(name)

const VI_LETTER = /[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ]/iu

/**
 * The English title: the shop's name without its Vietnamese parts. "| Chính hãng Apple Việt Nam" goes (the claim moves to the
 * description, in words); "Sạc 70W" becomes "70W charger". Anything still Vietnamese is cut at its " | " / " - " separator, and
 * a title that would still carry a Vietnamese letter falls back to the model and the tiers it names.
 */
function englishTitle(rawName: string): string {
  let t = clean(rawName)
    .replace(/\s*[|\-–]\s*chính\s*hãng(?:\s*apple)?(?:\s*việt\s*nam)?(?:\s*\(?VN\/A\)?)?\s*$/iu, '')
    .replace(/(?<![\p{L}])sạc\s*nhanh\s*(\d+\s*W)(?![\p{L}])/giu, '$1 fast charger')
    .replace(/(?<![\p{L}])sạc\s*(\d+\s*W)(?![\p{L}])/giu, '$1 charger')
    .replace(/(?<![\p{L}])(?:màn|mặt kính)\s*nano(?![\p{L}])/giu, 'Nano-texture')
    .replace(/(?<![\p{L}])macbook(?![\p{L}])/giu, 'MacBook')
    .replace(/(?<![\p{L}])imac(?![\p{L}])/giu, 'iMac')
    .replace(/(?<![\p{L}])iphone(?![\p{L}])/giu, 'iPhone')
    .trim()
  if (VI_LETTER.test(t)) t = t.split(/\s+[|]\s+|\s+-\s+/).filter((p) => !VI_LETTER.test(p)).join(' - ').trim()
  if (!t || VI_LETTER.test(t)) return clean(rawName).replace(VI_LETTER, '').replace(/\s+/g, ' ').trim()
  return t
}

const EARS = {
  over: { en: 'headphones', vi: 'tai nghe chụp tai' }, buds: { en: 'wireless earbuds', vi: 'tai nghe không dây' }, open: { en: 'open-ear headphones', vi: 'tai nghe mở' },
} as const

/**
 * A TV's or headphones' English title, and the one sentence of our own beside the shop's facts. ⛔ ONLY WHAT THE SHOP'S NAME STATES, plus the
 * picture's size in cm, which is geometry: no sound, battery or picture claim nobody here has checked.
 */
function homeWords(name: string, line: NewAppleLine): { title: string; en: string; vi: string } | null {
  if (line.kind === 'headphones') {
    const h = homeLineOf(line.model).headphones
    if (!h) return null
    const what = EARS[h.type]
    // "Bose Ultra Open Earbuds" already says what it is.
    const title = /earbuds/i.test(h.model) ? `${h.name} ${h.model}` : `${h.name} ${h.model} ${what.en}`
    return { title, en: `Brand: ${h.name}. Model: ${h.model}. Type: ${what.en}.`, vi: `Hãng: ${h.name}. Mẫu: ${h.model}. Loại: ${what.vi}.` }
  }
  const t = homeLineOf(line.model).tv
  const f = tvFacts(name)
  if (!t || !f) return null
  const cm = screenCm(f.inches)
  return {
    title: `${t.name} ${f.inches}-inch ${f.panel} ${f.os}${f.year ? ` ${f.year}` : ''} (${t.model})`,
    en: `The ${f.inches}-inch picture is about ${cm.w} cm wide and ${cm.h} cm high. The frame and the stand add to that, so check the full size on the shop's page and measure your wall or cabinet first.`,
    vi: `Phần hình ${f.inches} inch rộng khoảng ${cm.w} cm và cao khoảng ${cm.h} cm. Viền và chân đế chiếm thêm chỗ, vì vậy hãy xem kích thước đầy đủ trên trang của cửa hàng và đo tường hoặc kệ trước.`,
  }
}

/** The one place a line's English title is made: the importer compares it before it reads a page. */
const titleOf = (name: string, line: NewAppleLine) => homeWords(clean(name), line)?.title ?? englishTitle(name)

export type NewAppleText = { title: string; titleVi: string; description: string; descriptionVi: string }

function describe(input: { name: string; line: NewAppleLine; shop: Pick<NewAppleShop, 'name'> }): NewAppleText {
  const { line, shop } = input
  const name = clean(input.name)
  const home = homeWords(name, line)
  const title = titleOf(name, line).slice(0, 180)
  const titleVi = name.slice(0, 180)
  const genuine = saysGenuine(name)
  const thing = ({ iphone: 'phone', galaxy: 'phone', mac: 'Mac', tv: 'TV', headphones: 'product' } as const)[line.kind]
  const stock = line.kind !== 'iphone' && line.kind !== 'mac' ? { en: '', vi: ', hàng chính hãng' } : { en: ', Apple Vietnam (VN/A) stock', vi: ', chính hãng Apple Việt Nam (VN/A)' }
  const thingVi = line.kind === 'tv' ? 'tivi' : line.kind === 'headphones' ? 'sản phẩm' : 'máy'
  const description = [
    `${title}: new${genuine ? stock.en : ''}, listed by ${shop.name}.${home ? ` ${home.en}` : ''}`,
    `To buy it, use the Buy button on this page: it opens ${shop.name}'s own page for this ${thing}. You can also message ${shop.name} here to ask about colours, stock and delivery.`,
    `The price is the shop's and it can change: the shop's page shows the current one. We may earn a commission when you buy through that button.`,
  ].join('\n\n')
  const descriptionVi = [
    `${titleVi}: hàng mới${genuine ? stock.vi : ''}, do ${shop.name} đăng bán.${home ? ` ${home.vi}` : ''}`,
    `Để mua, hãy bấm nút Mua trên trang này: nút mở trang của ${shop.name} cho ${thingVi} này. Bạn cũng có thể nhắn tin cho ${shop.name} tại đây để hỏi về màu, tồn kho và giao hàng.`,
    `Giá do cửa hàng đặt và có thể thay đổi: giá hiện tại có trên trang của cửa hàng. Chúng tôi có thể nhận hoa hồng khi bạn mua qua nút đó.`,
  ].join('\n\n')
  return { title, titleVi, description, descriptionVi }
}

export const newAppleText = { englishTitle, titleOf, describe, saysGenuine }

/**
 * Apple Vietnam's entry price per iPhone line (src/app/[lang]/iphone-18-vietnam/price-guard.ts APPLE_VN_FROM_PRICE — a test
 * holds the two equal). A shop row outside [0.8×, 3×] of it is a typo, a deposit or an accessory, never a phone.
 */
export const APPLE_VN_FROM: Readonly<Record<string, number>> = {
  'iPhone 18 Pro': 38_999_000,
  'iPhone 18 Pro Max': 41_999_000,
  'iPhone Duo': 64_999_000,
}

/** Macs: the cheapest current Mac is the MacBook Neo (18,490,000 ₫ at Hoàng Hà), the dearest a Mac Studio M5 Ultra (158,990,000 ₫). */
const MAC_BAND = { min: 12_000_000, max: 250_000_000 }

/**
 * Samsung: CellphoneS' own price for the smallest tier in stock on 2026-12-24 (its feed). A row outside [0.6×, 2×] is a typo, a deposit or an
 * accessory. ⚠️ A line reads UNKNOWN, never wrong, once a real price leaves its band: refresh the figure then.
 */
export const GALAXY_FROM: Readonly<Record<string, number>> = {
  'Galaxy S26 Ultra': 31_990_000, 'Galaxy S26 Plus': 24_490_000, 'Galaxy S26': 24_120_000, 'Galaxy S26 FE': 16_490_000,
  'Galaxy S25 Ultra': 29_990_000, 'Galaxy S25 Plus': 19_990_000, 'Galaxy S25 FE': 13_590_000,
  'Galaxy Z Fold8 Ultra': 47_490_000, 'Galaxy Z Fold8': 41_190_000, 'Galaxy Z Fold7': 39_990_000, 'Galaxy Z Flip8': 26_490_000,
  'Galaxy A57': 11_490_000, 'Galaxy A27': 8_490_000, 'Galaxy A17': 7_290_000,
}

export function plausibleNewPrice(line: NewAppleLine, price: number): boolean {
  if (!Number.isFinite(price) || price <= 0) return false
  if (line.kind === 'mac') return price >= MAC_BAND.min && price <= MAC_BAND.max
  if (line.kind === 'galaxy') {
    const g = GALAXY_FROM[line.model]
    return !!g && price >= g * 0.6 && price <= g * 2
  }
  if (line.kind === 'tv' || line.kind === 'headphones') {
    const h = homeLineOf(line.model)[line.kind]
    return !!h && price >= h.from * 0.5 && price <= h.from * 2
  }
  const from = APPLE_VN_FROM[line.model]
  return !!from && price >= from * 0.8 && price <= from * 3
}

/** A night's new price against the stored one: a move of more than 40 % either way is read as UNKNOWN, never written. */
export const plausibleMove = (stored: number, next: number) => stored > 0 && next >= stored * 0.6 && next <= stored * 1.4

export { VI_LETTER as NEW_APPLE_VI_LETTER }
