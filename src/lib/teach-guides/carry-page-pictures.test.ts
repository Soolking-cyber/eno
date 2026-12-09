import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import { contentDigest } from '@/lib/teach-guides/digest'
import { teachGuideSchema } from '@/lib/teach-guides/schema'
import { missingAdded, planPictures, registryLine } from '../../../scripts/carry-page-pictures.mjs'
import { digestOf } from '../../../scripts/carry-guides.mjs'

// scripts/carry-page-pictures.mjs: pictures approved in Reach for the pages Reach never wrote (owner, 2026-12-09).
// Fixtures are real pages with any pictures taken off, in a registry of their own: a carry that gives a real page pictures must
// never fail this test (review, 2026-12-09: the carry runs it, and would put every file back).
const bare = (file: string) => { const { images: _, ...doc } = JSON.parse(readFileSync(file, 'utf8')); return doc }
const TEACH = bare('src/content/teach-in-vietnam/teaching-english-in-ho-chi-minh-city.json')
const GUIDE = bare('src/content/guides/muaban-net-alternative.json')
const T_FILE = 'src/content/teach-in-vietnam/t.json', G_FILE = 'src/content/guides/g.json'
const T_REG = 'src/lib/teach-guides/registry.ts', G_REG = 'src/lib/guides/registry.ts'
const T_LINE = `  { slug: "t", cluster: "decide", label: "T", blurb: "B", published: "2026-10-11", reviewed: "2026-10-21", reviewedDigest: "${contentDigest({ ...TEACH, slug: 't' })}", released: "2026-10-11", rail: "jobs" },`
const G_LINE = `  { slug: 'g', lang: 'en', published: '2026-11-19', reviewed: '2026-11-19', reviewedDigest: '${contentDigest({ ...GUIDE, slug: 'g' })}', pair: 'h' },`
const FILES: Record<string, string> = {
  [T_FILE]: `${JSON.stringify({ ...TEACH, slug: 't' }, null, 1)}\n`,
  [G_FILE]: `${JSON.stringify({ ...GUIDE, slug: 'g' }, null, 2)}\n`,
  [T_REG]: `export const TEACH_GUIDES = [\n  { slug: "other", reviewedDigest: "0000000000000000" },\n${T_LINE}\n]\n`,
  [G_REG]: `export const GUIDES = [\n${G_LINE}\n]\n`,
}
const read = (p: string) => { if (!(p in FILES)) throw new Error(`no ${p}`); return FILES[p] }
const id = (c: string) => c.repeat(64)
const images = (sections: { id: string }[]) => ({ hero: { id: id('a'), w: 1600, h: 900, alt: 'A teacher at a whiteboard in a bright classroom.', caption: 'A classroom in the city.' }, figures: [{ id: id('b'), w: 1600, h: 900, after: sections[1].id, alt: 'Students at desks with notebooks open.' }] })
const T_IMAGES = images(TEACH.sections), G_IMAGES = images(GUIDE.sections)
const row = (extra: Record<string, unknown> = {}) => ({ family: 'teach-in-vietnam', slug: 't', lang: 'en', sourceDigest: digestOf({ ...TEACH, slug: 't' }), images: JSON.stringify(T_IMAGES), imagesDigest: digestOf(T_IMAGES), approved: true, ...extra })
const gRow = (extra: Record<string, unknown> = {}) => row({ family: 'guides', slug: 'g', sourceDigest: digestOf({ ...GUIDE, slug: 'g' }), images: JSON.stringify(G_IMAGES), imagesDigest: digestOf(G_IMAGES), ...extra })

describe('carry-page-pictures', () => {
  it('adds the approved pictures, in the folder\'s own formatting, and moves the review digest to the new content', () => {
    const plan = planPictures([row()], read)
    expect(plan.skipped).toEqual([])
    const [c] = plan.carry
    expect(c.file).toBe(T_FILE)
    expect(c.text).toBe(`${JSON.stringify({ ...TEACH, slug: 't', images: T_IMAGES }, null, 1)}\n`)
    expect(teachGuideSchema.parse(c.doc).images).toEqual(T_IMAGES) // eno.vn's schema keeps them, every field
    const [[file, text]] = plan.registries
    expect(file).toBe(T_REG)
    const now = registryLine(text, 't', '"')!
    expect(now.digest).toBe(contentDigest(c.doc))
    expect(text).toBe(FILES[T_REG].replace(T_LINE, T_LINE.replace(/reviewedDigest: "[0-9a-f]+"/, `reviewedDigest: "${now.digest}"`))) // the dates and every other line stay
  })

  it('carries a hand-written library guide too: two-space file, single-quoted registry', () => {
    const plan = planPictures([gRow()], read)
    expect(plan.skipped).toEqual([])
    expect(plan.carry[0].text).toBe(`${JSON.stringify({ ...GUIDE, slug: 'g', images: G_IMAGES }, null, 2)}\n`)
    expect(teachGuideSchema.parse(plan.carry[0].doc).images).toEqual(G_IMAGES) // library guides share the schema (guides/content.ts)
    expect(registryLine(plan.registries[0][1], 'g', "'")!.digest).toBe(contentDigest(plan.carry[0].doc))
  })

  it('⛔ refuses rows no person approved, pictures other than the ones approved, pages changed since they were drawn, and a page twice', () => {
    const why = (r: object) => planPictures([r], read).skipped[0]
    expect(why(row({ approved: false }))).toMatch(/no person approved/)
    expect(why(row({ imagesDigest: '0'.repeat(16) }))).toMatch(/not the pictures the person approved/)
    expect(why(row({ sourceDigest: '0'.repeat(16) }))).toMatch(/changed after its pictures were drawn/)
    expect(why(row({ family: 'tools' }))).toMatch(/not a page this carries/)
    expect(why(row({ slug: '../x' }))).toMatch(/not a page this carries/)
    const twice = planPictures([row(), row()], read)
    expect([twice.carry.length, twice.skipped]).toEqual([0, ['teach-in-vietnam/t: approved more than once in Reach; none carried']])
    expect(planPictures([row()], (p) => (p === T_FILE ? '{ not json' : read(p))).skipped[0]).toMatch(/not JSON/)
    expect(planPictures([row(), gRow()], read, { max: 1 }).carry).toHaveLength(1)
  })

  it('a registry entry over several lines, or reviewed with no digest on its line, is refused rather than read as never reviewed', () => {
    const split = (text: string) => (p: string) => (p === T_REG ? text : read(p))
    expect(registryLine(`  { slug: "t", reviewed: "2026-10-21",\n    reviewedDigest: "${'1'.repeat(16)}" },\n`, 't', '"')).toBeNull()
    expect(planPictures([row()], split(`  { slug: "t", reviewed: "2026-10-21",\n    reviewedDigest: "${'1'.repeat(16)}" },\n`)).skipped[0]).toMatch(/not one whole line/)
    expect(registryLine(`  { slug: "t", published: "2026-10-11" },\n`, 't', '"')).toEqual({ line: '  { slug: "t", published: "2026-10-11" },', digest: undefined })
  })

  it('names the language pages a carry leaves waiting for their translation', () => {
    const now = readFileSync('src/generated/folder-missing.ts', 'utf8')
    expect(missingAdded(now, now)).toEqual([])
    const was = 'export const FOLDER_MISSING: Readonly<Record<string, readonly string[]>> = {"ru":["/a"],"ko":[]}\n'
    expect(missingAdded(was, was.replace('"ko":[]', '"ko":["/teach-in-vietnam/t"]').replace('["/a"]', '["/a","/b"]'))).toEqual(['ru /b', 'ko /teach-in-vietnam/t'])
  })
})
