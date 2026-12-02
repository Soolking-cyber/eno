import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
vi.mock('server-only', () => ({}))
import { EDITION_BANNED } from '@/test/edition-words'
import { SKIP_KEYS, swapStrings } from './article-text'
import { isComplete } from '../../../scripts/gen-folder-content.mjs'

const doc = {
  slug: 'a-guide', title: 'A title', description: 'A description', h1: 'A heading', intro: 'An intro',
  sections: [{ id: 'one', title: 'Section one', blocks: [{ type: 'p', text: 'First sentence.' }, { type: 'p', text: 'Second sentence.' }] }],
  faqs: [{ q: 'Why?', a: 'Because.' }], sources: [{ title: 'A source', url: 'https://example.org' }], related: ['other-guide'],
}
const words = ['A title', 'A description', 'A heading', 'An intro', 'Section one', 'First sentence.', 'Second sentence.', 'Why?', 'Because.']
const ru = Object.fromEntries(words.map((s) => [s, `ru:${s}`]))

describe('a folder article is the English document with its strings swapped', () => {
  it('translates what a reader sees and nothing else', () => {
    const out = swapStrings(doc, { ...ru, 'other-guide': 'x', 'A source': 'x', one: 'x', p: 'x' })
    expect(out.title).toBe('ru:A title')
    expect(out.sections[0].blocks[1].text).toBe('ru:Second sentence.')
    expect([out.slug, out.related, out.sources, out.sections[0].id, out.sections[0].blocks[0].type]).toEqual([doc.slug, doc.related, doc.sources, 'one', 'p'])
    expect(SKIP_KEYS.has('sources')).toBe(true)
  })

  it('an edited English sentence shows in English, never as its old translation', () => {
    const edited = structuredClone(doc)
    edited.sections[0].blocks[0].text = 'First sentence, corrected.'
    expect(swapStrings(edited, ru).sections[0].blocks[0].text).toBe('First sentence, corrected.')
  })

  it('an edited title, or a twentieth of the text, takes the page out of the folder', () => {
    expect(isComplete(doc, ru)).toBe(true)
    expect(isComplete({ ...doc, title: 'A new title' }, ru)).toBe(false)
    const edited = structuredClone(doc)
    edited.sections[0].blocks[0].text = 'First sentence, corrected at some length.'
    expect(isComplete(edited, ru)).toBe(false)
  })
})

/**
 * ⛔ eno.vn may not mention entry or stay documents (src/test/edition-words.ts). The translator refuses such a text when it writes it, but a file
 * can be edited by hand: this reads every committed translation, in Latin script and in Russian.
 */
describe('no committed translation carries a word eno.vn may not print', () => {
  const RU = /(?<!\p{L})(?:без)?(?:e-?)?виз(?:а|ы|у|е|ой|ою|ам|ами|ах|ов\p{L}*)(?!\p{L})|(?<!\p{L})(?:е-?)?виз(?!\p{L})|виза-?ран|безвиз|пейпал|внж|вид\p{L}*\s+на\s+жительство|иммигра|миграционн/iu
  const dir = 'src/content/i18n'
  for (const lang of readdirSync(dir)) it(lang, () => {
    const bad: string[] = []
    for (const fam of readdirSync(join(dir, lang))) for (const f of readdirSync(join(dir, lang, fam))) {
      const strings = JSON.parse(readFileSync(join(dir, lang, fam, f), 'utf8')).strings as Record<string, string>
      for (const [en, tx] of Object.entries(strings)) if ((EDITION_BANNED.test(tx) && !EDITION_BANNED.test(en)) || RU.test(tx)) bad.push(`${fam}/${f}: ${tx.slice(0, 80)}`)
    }
    expect(bad).toEqual([])
  })
})
