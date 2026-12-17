import { z } from 'zod'
import { checkSourceUrl } from '@/lib/teach-guides/inline'
import { forEachImageText, guideImagesSchema, refineGuideImages, RESERVED_SECTION_IDS } from '@/lib/teach-guides/schema'
import { parsePhoneInline } from './inline'

/**
 * THE PHONE BUYING GUIDES' WORDS ARE DATA (src/content/phone-guides/<slug>.json) — and this is the contract that data meets.
 *
 * ⚠️ THE TEACH GUIDE SHAPE (src/lib/teach-guides/schema.ts), SO THE TRANSLATION MACHINERY NEEDS NOTHING NEW: title, description,
 * h1, eyebrow, intro, sections[{ id, title, blocks }], faqs, sources — the keys scripts/translate-content.mjs `leaves`,
 * src/lib/i18n/article-text.ts `swapStrings` and Reach's `readerStrings` already walk (or skip: `slug`, `id`, `type`, `sources`).
 * ⛔ A NEW KEY HOLDING WORDS IS A KEY THOSE THREE DO NOT KNOW: add one only together with them. Page-level choices that are not
 * words (where the listing rail goes, whether the Sources list is shown, the price list, the cite box, JSON-LD) stay in the
 * page's code, never here — a string here is sent to translation.
 *
 * Differences from the teach shape, all because these sixteen pages were hand-written JSX first (2026-12-15, step 1 of the
 * phone-guides plan: the move had to render exactly the same HTML):
 * - blocks are `p`, `ul` and `h3` only (all the pages use); `keyPoints` is optional (no page has one yet);
 * - title, description and intro may be as long as the pages' are today; typed money ("2,000,000 ₫"), no `{{vnd:…}}` token;
 * - inline markup is inline.ts's (the teach grammar plus literal "[placeholder]" brackets);
 * - `sources` are `{ name, url }`, the Article JSON-LD `citation` shape the pages already had, and optional (one pair has none).
 *
 * `images` (step 3 of the phone-guides plan, 2026-12-15) is the teach guides' field, the same shape and rules (guideImagesSchema,
 * refineGuideImages): pictures a person approved in Reach, added by scripts/carry-page-pictures.mjs. Alt texts and captions are
 * words (translated, swapped); the ids and `after` are not (SKIP_KEYS).
 */

/** Plain-text fields may not carry inline markup: it would render literally. */
const MARKUP_IN_PLAIN = /\*\*|\{\{|\]\(/

const slug = z.string().regex(/^[a-z0-9]+(?:-[a-z0-9]+)*$/, 'kebab-case slug')
const inline = z.string().trim().min(1)

export const phoneBlockSchema = z.discriminatedUnion('type', [
  z.object({ type: z.literal('p'), text: inline }).strict(),
  /** A sub-heading inside a section — plain text. */
  z.object({ type: z.literal('h3'), text: z.string().trim().min(1).max(90) }).strict(),
  z.object({ type: z.literal('ul'), items: z.array(inline).min(2) }).strict(),
])

export const phoneGuideSchema = z
  .object({
    slug,
    /** `<title>` WITHOUT the " | eno.vn" suffix; the page's metadata adds it (phone-guide.tsx phoneGuideMetadata). */
    title: z.string().trim().min(20).max(72),
    /** Meta description. (Max 260: the hand-written iphone-vs-samsung-vietnam description is 255 characters, live as such; words not changed by the move to JSON.) */
    description: z.string().trim().min(110).max(260),
    h1: z.string().trim().min(10).max(110),
    eyebrow: z.string().trim().min(2).max(40),
    /** The lede: PLAIN TEXT (it is also the Article JSON-LD description). */
    intro: z.string().trim().min(80).max(600),
    /** Optional "Key points" box under the lede. Inline. */
    keyPoints: z.array(inline).min(3).max(6).optional(),
    sections: z
      .array(
        z
          .object({
            id: slug,
            title: z.string().trim().min(3).max(100),
            blocks: z.array(phoneBlockSchema).min(1),
          })
          .strict(),
      )
      .min(3),
    /** Visible FAQ + FAQPage JSON-LD. PLAIN TEXT. */
    faqs: z.array(z.object({ q: z.string().trim().min(8).max(160), a: z.string().trim().min(20).max(700) }).strict()).max(10),
    /**
     * What the guide cites: the Article JSON-LD `citation`, and the "Sources" list the page renders as its last section (unless the
     * page's code turns the list off — phone-guide.tsx `listSources`). Not translated (`sources` is a SKIP_KEY).
     */
    sources: z
      .array(z.object({ name: z.string().trim().min(3).max(200), url: z.string().url().startsWith('https://') }).strict())
      .min(1)
      .max(25)
      .optional(),
    /**
     * Optional pictures, approved by a person in Reach and carried by scripts/carry-page-pictures.mjs: the hero in the lede row,
     * each figure after the section it names (phone-guide.tsx). Never the share card or the JSON-LD image: those stay the guide's card.
     */
    images: guideImagesSchema.optional(),
  })
  .strict()
  .superRefine((g, ctx) => {
    const ids = new Set<string>()
    for (const s of g.sections) {
      if (ids.has(s.id)) ctx.addIssue({ code: 'custom', message: `duplicate section id "${s.id}"`, path: ['sections'] })
      // `sources` is the id of the Sources list the page appends; the rest are ids the page gives elements around the sections.
      if (RESERVED_SECTION_IDS.includes(s.id)) ctx.addIssue({ code: 'custom', message: `section id "${s.id}" is reserved by the page`, path: ['sections'] })
      ids.add(s.id)
    }
    refineGuideImages(g.images, ids, ctx)
    const urls = new Set<string>()
    for (const [i, s] of (g.sources ?? []).entries()) {
      if (urls.has(s.url)) ctx.addIssue({ code: 'custom', message: `duplicate source ${s.url}`, path: ['sources'] })
      urls.add(s.url)
      try {
        checkSourceUrl(s.url)
      } catch (e) {
        ctx.addIssue({ code: 'custom', message: e instanceof Error ? e.message : String(e), path: ['sources', i, 'url'] })
      }
    }
    forEachPhoneInline(g, (src, path) => {
      try {
        parsePhoneInline(src)
      } catch (e) {
        ctx.addIssue({ code: 'custom', message: e instanceof Error ? e.message : String(e), path })
      }
    })
    forEachPhonePlain(g, (text, path) => {
      if (MARKUP_IN_PLAIN.test(text)) ctx.addIssue({ code: 'custom', message: `inline markup in a plain-text field: ${JSON.stringify(text.slice(0, 80))}`, path })
    })
  })

export type PhoneBlock = z.infer<typeof phoneBlockSchema>
export type PhoneGuideDoc = z.infer<typeof phoneGuideSchema>

type Walkable = { keyPoints?: string[]; sections: { blocks: PhoneBlock[] }[] }

/** Every INLINE-markup string of a guide, with its path, in reading order. */
export function forEachPhoneInline(g: Walkable, fn: (src: string, path: (string | number)[]) => void): void {
  ;(g.keyPoints ?? []).forEach((k, i) => fn(k, ['keyPoints', i]))
  g.sections.forEach((s, si) =>
    s.blocks.forEach((b, bi) => {
      const at = ['sections', si, 'blocks', bi]
      if (b.type === 'p') fn(b.text, [...at, 'text'])
      else if (b.type === 'ul') b.items.forEach((t, i) => fn(t, [...at, 'items', i]))
    }),
  )
}

type PlainWalkable = Pick<PhoneGuideDoc, 'title' | 'description' | 'h1' | 'eyebrow' | 'intro' | 'faqs' | 'images'> & { sections: { title: string; blocks: PhoneBlock[] }[] }

/** Every PLAIN-text string a reader sees (titles, lede, pictures' alt texts and captions, headings, FAQ). */
export function forEachPhonePlain(g: PlainWalkable, fn: (text: string, path: (string | number)[]) => void): void {
  for (const k of ['title', 'description', 'h1', 'eyebrow', 'intro'] as const) fn(g[k], [k])
  forEachImageText(g.images, fn)
  g.faqs.forEach((f, i) => {
    fn(f.q, ['faqs', i, 'q'])
    fn(f.a, ['faqs', i, 'a'])
  })
  g.sections.forEach((s, si) => {
    fn(s.title, ['sections', si, 'title'])
    s.blocks.forEach((b, bi) => {
      if (b.type === 'h3') fn(b.text, ['sections', si, 'blocks', bi, 'text'])
    })
  })
}
