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
