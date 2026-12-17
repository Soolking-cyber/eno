import { PHONE_GUIDES } from '@/lib/phone-guides'
import { PHONE_GUIDE_REVIEWS } from '@/lib/phone-guide-reviews'
import { contentDigest } from '@/lib/teach-guides/digest'
import { phoneGuideSchema, type PhoneGuideDoc } from './schema'
import g0 from '@/content/phone-guides/vat-refund-phone-vietnam.json'
import g1 from '@/content/phone-guides/hoan-thue-vat-mua-dien-thoai.json'
import g2 from '@/content/phone-guides/best-place-to-buy-iphone-vietnam.json'
import g3 from '@/content/phone-guides/mua-iphone-o-dau-uy-tin.json'
import g4 from '@/content/phone-guides/samsung-galaxy-buying-guide-vietnam.json'
import g5 from '@/content/phone-guides/mua-samsung-galaxy-dong-nao.json'
import g6 from '@/content/phone-guides/phone-instalments-vietnam.json'
import g7 from '@/content/phone-guides/mua-dien-thoai-tra-gop.json'
import g8 from '@/content/phone-guides/buying-a-used-iphone-vietnam.json'
import g9 from '@/content/phone-guides/kinh-nghiem-mua-iphone-cu.json'
import g10 from '@/content/phone-guides/phones-under-10-million-vietnam.json'
import g11 from '@/content/phone-guides/dien-thoai-duoi-10-trieu.json'
import g12 from '@/content/phone-guides/budget-5g-phones-vietnam.json'
import g13 from '@/content/phone-guides/dien-thoai-5g-gia-re.json'
import g14 from '@/content/phone-guides/best-value-phones-vietnam.json'
import g15 from '@/content/phone-guides/dien-thoai-tam-trung-dang-mua.json'
import g16 from '@/content/phone-guides/chinh-hang-vs-xach-tay-vietnam.json'
import g17 from '@/content/phone-guides/iphone-chinh-hang-va-xach-tay.json'
import g18 from '@/content/phone-guides/iphone-18-vs-iphone-17-vietnam.json'
import g19 from '@/content/phone-guides/co-nen-len-doi-iphone-18.json'
import g20 from '@/content/phone-guides/iphone-vs-samsung-vietnam.json'
import g21 from '@/content/phone-guides/nen-mua-iphone-hay-samsung.json'
import g22 from '@/content/phone-guides/foldable-phones-vietnam.json'
import g23 from '@/content/phone-guides/dien-thoai-gap-nen-mua-loai-nao.json'
import g24 from '@/content/phone-guides/esim-vietnam-guide.json'
import g25 from '@/content/phone-guides/esim-viettel-vinaphone-mobifone.json'
import g26 from '@/content/phone-guides/ipad-buying-guide-vietnam.json'
import g27 from '@/content/phone-guides/mua-ipad-loai-nao-tot.json'
import g28 from '@/content/phone-guides/phone-warranty-repair-vietnam.json'
import g29 from '@/content/phone-guides/bao-hanh-sua-chua-dien-thoai.json'
import g30 from '@/content/phone-guides/selling-your-phone-vietnam.json'
import g31 from '@/content/phone-guides/ban-dien-thoai-cu-duoc-gia.json'
import g32 from '@/content/phone-guides/iphone-battery-replacement-vietnam.json'
import g33 from '@/content/phone-guides/thay-pin-iphone-o-dau.json'
import g34 from '@/content/phone-guides/phone-accessories-vietnam.json'
import g35 from '@/content/phone-guides/phu-kien-dien-thoai-nen-mua.json'

/**
 * THE PHONE GUIDES' WORDS, PARSED AT MODULE LOAD (the Teach in Vietnam library's rule, src/lib/teach-guides/content.ts): every
 * page imports this through phone-guide.tsx, so `next build` evaluates it and a malformed guide fails the build, never a request.
 *
 * Static imports, not fs reads: an import is in the server bundle always; a file read only when output tracing finds it.
 * ⚠️ A NEW GUIDE IS THREE LINES: its JSON here, its line in the ledger (src/lib/phone-guide-reviews.ts), and its registry entry
 * (src/lib/phone-guides.ts). phone-guides-content.test.ts fails while the folder and this list disagree.
 */
export const PHONE_GUIDE_RAW: Readonly<Record<string, unknown>> = {
  'vat-refund-phone-vietnam': g0,
  'hoan-thue-vat-mua-dien-thoai': g1,
  'best-place-to-buy-iphone-vietnam': g2,
  'mua-iphone-o-dau-uy-tin': g3,
  'samsung-galaxy-buying-guide-vietnam': g4,
  'mua-samsung-galaxy-dong-nao': g5,
  'phone-instalments-vietnam': g6,
  'mua-dien-thoai-tra-gop': g7,
  'buying-a-used-iphone-vietnam': g8,
  'kinh-nghiem-mua-iphone-cu': g9,
  'phones-under-10-million-vietnam': g10,
  'dien-thoai-duoi-10-trieu': g11,
  'budget-5g-phones-vietnam': g12,
  'dien-thoai-5g-gia-re': g13,
  'best-value-phones-vietnam': g14,
  'dien-thoai-tam-trung-dang-mua': g15,
  'chinh-hang-vs-xach-tay-vietnam': g16,
  'iphone-chinh-hang-va-xach-tay': g17,
  'iphone-18-vs-iphone-17-vietnam': g18,
  'co-nen-len-doi-iphone-18': g19,
  'iphone-vs-samsung-vietnam': g20,
  'nen-mua-iphone-hay-samsung': g21,
  'foldable-phones-vietnam': g22,
  'dien-thoai-gap-nen-mua-loai-nao': g23,
  'esim-vietnam-guide': g24,
  'esim-viettel-vinaphone-mobifone': g25,
  'ipad-buying-guide-vietnam': g26,
  'mua-ipad-loai-nao-tot': g27,
  'phone-warranty-repair-vietnam': g28,
  'bao-hanh-sua-chua-dien-thoai': g29,
  'selling-your-phone-vietnam': g30,
  'ban-dien-thoai-cu-duoc-gia': g31,
  'iphone-battery-replacement-vietnam': g32,
  'thay-pin-iphone-o-dau': g33,
  'phone-accessories-vietnam': g34,
  'phu-kien-dien-thoai-nen-mua': g35,
}

const PARSED: ReadonlyMap<string, PhoneGuideDoc> = new Map(
  Object.entries(PHONE_GUIDE_RAW).map(([slug, raw]) => {
    const parsed = phoneGuideSchema.safeParse(raw)
    if (!parsed.success) throw new Error(`phone-guides: src/content/phone-guides/${slug}.json is invalid: ${parsed.error.message}`)
    if (parsed.data.slug !== slug) throw new Error(`phone-guides: ${slug}.json declares slug "${parsed.data.slug}"`)
    if (!PHONE_GUIDES.some((g) => g.slug === slug)) throw new Error(`phone-guides: ${slug}.json has no entry in src/lib/phone-guides.ts`)
    return [slug, parsed.data] as const
  }),
)

/**
 * ⛔ THE LEDGER IS OF THIS TEXT, NOT OF A SLUG (src/lib/phone-guide-reviews.ts): every JSON has one line, the line's digest is
 * the JSON's, and its language and pair are the registry's. An edit to a guide's JSON fails the build until its line is
 * updated in the same change — so nothing can later stand over words that differ from the ones on record.
 */
export function checkPhoneGuideLedger(raws: Readonly<Record<string, unknown>> = PHONE_GUIDE_RAW, ledger = PHONE_GUIDE_REVIEWS): void {
  for (const slug of Object.keys(raws)) {
    const lines = ledger.filter((l) => l.slug === slug)
    if (lines.length !== 1) throw new Error(`phone-guides: ${slug} has ${lines.length} lines in src/lib/phone-guide-reviews.ts (want 1)`)
    const [line] = lines
    const digest = contentDigest(raws[slug])
    if (line.reviewedDigest !== digest) throw new Error(`phone-guides: ${slug}.json changed after its ledger line (${line.reviewedDigest}, now ${digest}) — record the new text in src/lib/phone-guide-reviews.ts`)
    const reg = PHONE_GUIDES.find((g) => g.slug === slug)
    if (!reg || reg.lang !== line.lang || reg.pair !== line.pair) throw new Error(`phone-guides: ${slug}'s ledger line (${line.lang}, pair ${line.pair}) disagrees with src/lib/phone-guides.ts`)
  }
  for (const line of ledger) if (!(line.slug in raws)) throw new Error(`phone-guides: the ledger names ${line.slug}, which has no JSON`)
}
checkPhoneGuideLedger()

export function phoneGuideContent(slug: string): PhoneGuideDoc | null {
  return PARSED.get(slug) ?? null
}

export function allPhoneGuideContent(): PhoneGuideDoc[] {
  return [...PARSED.values()]
}
