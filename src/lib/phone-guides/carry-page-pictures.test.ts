import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import type { PhoneGuideReview } from '@/lib/phone-guide-reviews'
import { contentDigest } from '@/lib/teach-guides/digest'
import { planPictures, registryLine } from '../../../scripts/carry-page-pictures.mjs'
import { digestOf } from '../../../scripts/carry-guides.mjs'
import { checkPhoneGuideLedger } from './content'
import { phoneGuideSchema } from './schema'

/**
 * scripts/carry-page-pictures.mjs for the phone guides (2026-12-15, step 3 of the phone-guides plan): Reach's family 'phone-guides', one
 * row a page — a Vietnamese pair is its own slug and writes its own file — and the digest the loader checks is the LEDGER's
 * (src/lib/phone-guide-reviews.ts), so that is the line the carry moves; without it the next build would throw.
 *
 * On a TEMPORARY COPY of the real folder and ledger (nothing under src/ is written), with the fixture pages' pictures taken off first:
 * a carry that gives a real page pictures must never fail this test (the carry runs it, and would put every file back).
 */
const DIR = 'src/content/phone-guides'
const LEDGER = 'src/lib/phone-guide-reviews.ts'
const EN = 'vat-refund-phone-vietnam'
const VI = 'hoan-thue-vat-mua-dien-thoai'
const UNAPPROVED = 'best-value-phones-vietnam'

type Doc = Record<string, unknown> & { sections: { id: string }[]; images?: unknown }
const bare = (slug: string): Doc => {
  const { images: _, ...doc } = JSON.parse(readFileSync(`${DIR}/${slug}.json`, 'utf8')) as Doc
  return doc as Doc
}
const id = (c: string) => c.repeat(64)
const pictures = (doc: Doc, alt: string) => ({
  hero: { id: id('a'), w: 1600, h: 900, alt: '', caption: 'A refund counter at the airport.' },
  figures: [{ id: id('b'), w: 1600, h: 1200, after: doc.sections[1].id, alt }],
})
const LINE = /\{ slug: '([^']+)', lang: '(en|vi)', pair: '([^']+)', reviewedDigest: '([0-9a-f]{16})' \}/g
/** The ledger's lines as the loader reads them, parsed from the file's text. */
const ledgerOf = (text: string): PhoneGuideReview[] => [...text.matchAll(LINE)].map(([, slug, lang, pair, reviewedDigest]) => ({ slug, lang: lang as 'en' | 'vi', pair, reviewedDigest }))

let root = ''
const read = (p: string) => readFileSync(join(root, p), 'utf8')
const docs: Record<string, Doc> = {}
const imgs: Record<string, ReturnType<typeof pictures>> = {}
const row = (slug: string, extra: Record<string, unknown> = {}) => ({
  family: 'phone-guides', slug, lang: slug === VI ? 'vi' : 'en', sourceDigest: digestOf(docs[slug]), images: JSON.stringify(imgs[slug]), imagesDigest: digestOf(imgs[slug]), approved: true, ...extra,
})

beforeAll(() => {
  root = mkdtempSync(join(tmpdir(), 'phone-pictures-'))
  cpSync(DIR, join(root, DIR), { recursive: true })
  mkdirSync(join(root, 'src/lib'), { recursive: true })
  let ledger = readFileSync(LEDGER, 'utf8')
  for (const slug of [EN, VI, UNAPPROVED]) {
    docs[slug] = bare(slug)
    imgs[slug] = pictures(docs[slug], slug === VI ? 'Hóa đơn hoàn thuế VAT đặt cạnh hộ chiếu trên bàn' : 'A VAT refund invoice lying beside a passport on a desk')
    writeFileSync(join(root, DIR, `${slug}.json`), `${JSON.stringify(docs[slug], null, 2)}\n`)
    const was = registryLine(ledger, slug, "'")!
    ledger = ledger.replace(was.line, was.line.replace(/reviewedDigest: '[0-9a-f]{16}'/, `reviewedDigest: '${contentDigest(docs[slug])}'`))
  }
  writeFileSync(join(root, LEDGER), ledger)
})
afterAll(() => rmSync(root, { recursive: true, force: true }))

describe('carry-page-pictures — the phone guides', () => {
  it('every ledger line is one the carry can move: one whole line, its digest on it', () => {
    const text = readFileSync(LEDGER, 'utf8')
    const lines = ledgerOf(text)
    expect(lines.map((l) => l.slug).sort()).toEqual(readdirSync(DIR).map((f) => f.replace(/\.json$/, '')).sort())
    for (const l of lines) expect(registryLine(text, l.slug, "'"), l.slug).toEqual({ line: expect.stringContaining(`slug: '${l.slug}'`), digest: l.reviewedDigest })
  })

  it('writes each approved row to its own slug\'s file — the English guide and its Vietnamese pair — moves both ledger lines, and skips the row no person approved', () => {
    const before = { ledger: read(LEDGER), unapproved: read(`${DIR}/${UNAPPROVED}.json`), en: read(`${DIR}/${EN}.json`) }
    // The temp copy is the folder's own formatting, so a carry adds `images` and changes nothing else.
    expect(before.en).toBe(`${JSON.stringify(docs[EN], null, 2)}\n`)

    const plan = planPictures([row(EN), row(VI), row(UNAPPROVED, { approved: false })], read)
    expect(plan.skipped).toEqual([`phone-guides/${UNAPPROVED}: no person approved these pictures`])
    expect(plan.carry.map((c) => c.file)).toEqual([`${DIR}/${EN}.json`, `${DIR}/${VI}.json`])
    expect(plan.registries.map(([f]) => f)).toEqual([LEDGER])
    // What main() does with the plan, into the temp copy.
    for (const c of plan.carry) writeFileSync(join(root, c.file), c.text)
    for (const [f, text] of plan.registries) writeFileSync(join(root, f), text)

    for (const slug of [EN, VI]) {
      const now = JSON.parse(read(`${DIR}/${slug}.json`))
      expect(read(`${DIR}/${slug}.json`)).toBe(`${JSON.stringify({ ...docs[slug], images: imgs[slug] }, null, 2)}\n`)
      expect(phoneGuideSchema.parse(now).images, slug).toEqual(imgs[slug]) // eno.vn's schema keeps them, every field
    }
    expect(JSON.parse(read(`${DIR}/${VI}.json`)).images.figures[0].alt).toMatch(/^Hóa đơn/) // the pair's own words, in its own file
    expect(read(`${DIR}/${UNAPPROVED}.json`)).toBe(before.unapproved)

    // The ledger: the two lines carry the new content's digest; every other line, and every other character, stays.
    const after = ledgerOf(read(LEDGER))
    const want = ledgerOf(before.ledger).map((l) => ([EN, VI].includes(l.slug) ? { ...l, reviewedDigest: contentDigest(JSON.parse(read(`${DIR}/${l.slug}.json`))) } : l))
    expect(after).toEqual(want)
    expect(read(LEDGER).replace(LINE, '')).toBe(before.ledger.replace(LINE, ''))

    // ⛔ The build's check (content.ts checkPhoneGuideLedger) passes on the carried files — and would throw had the digest stayed.
    const raws = Object.fromEntries(readdirSync(join(root, DIR)).map((f) => [f.replace(/\.json$/, ''), JSON.parse(read(`${DIR}/${f}`))]))
    expect(() => checkPhoneGuideLedger(raws, after)).not.toThrow()
    expect(() => checkPhoneGuideLedger(raws, ledgerOf(before.ledger))).toThrow(/(hoan-thue-vat-mua-dien-thoai|vat-refund-phone-vietnam)\.json changed after its ledger line/)

    // A second run carries nothing over them.
    expect(planPictures([row(EN)], read).skipped).toEqual([`phone-guides/${EN}: the page has pictures already`])
  })

  it('⛔ refuses pictures other than the approved ones, a page changed since they were drawn, and a phone guide that is not data', () => {
    const why = (r: object) => planPictures([r], read).skipped[0]
    expect(planPictures([row(UNAPPROVED)], read).carry.map((c) => c.slug)).toEqual([UNAPPROVED]) // the control: approved, it would carry
    expect(why(row(UNAPPROVED, { imagesDigest: '0'.repeat(16) }))).toMatch(/not the pictures the person approved/)
    expect(why(row(UNAPPROVED, { sourceDigest: '0'.repeat(16) }))).toMatch(/changed after its pictures were drawn/)
    expect(why(row(UNAPPROVED, { slug: 'iphone-vs-samsung-vietnam' }))).toMatch(/eno\.vn has no such page/)
    // The contract with Reach is the family name 'phone-guides', exactly.
    expect(why(row(UNAPPROVED, { family: 'phone-guide' }))).toMatch(/not a page this carries/)
  })
})
