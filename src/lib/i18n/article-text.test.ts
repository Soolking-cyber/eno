import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('server-only', () => ({}))
import { EDITION_BANNED } from '@/test/edition-words'
import { articleStrings, folderCopy, SKIP_KEYS, swapStrings } from './article-text'
import { isComplete, textProblems } from '../../../scripts/gen-folder-content.mjs'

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

const CHROME = join(process.cwd(), 'src/content/article-chrome')
describe('the text is read from disk, and a server without it says so', () => {
  let root = ''
  const put = (path: string, body: string) => { const p = join(root, 'src/content/i18n', path); mkdirSync(join(p, '..'), { recursive: true }); writeFileSync(p, body) }
  const file = (strings: object) => JSON.stringify({ source: 'x', strings })
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'folder-text-'))
    put('ru/article-chrome/chrome.json', file({ Sources: 'ru:Sources' }))
    for (const f of readdirSync(CHROME)) if (f !== 'chrome.json') put(`ru/article-chrome/${f}`, file({}))
    put('ru/guides/a-guide.json', file({ 'A title': 'ru:A title' }))
    put('ru/teach-in-vietnam/b.json', file({}))
    put('ru/tools/t.json', file({ 'One\n\nTwo': 'ru:One\n\nru:Two' }))
    vi.spyOn(process, 'cwd').mockReturnValue(root)
  })
  afterEach(() => { vi.restoreAllMocks(); rmSync(root, { recursive: true, force: true }) })

  it('reads one article, and {} for one with no translation', async () => {
    expect(await articleStrings('ru', 'guides', 'a-guide')).toEqual({ 'A title': 'ru:A title' })
    expect(await articleStrings('ru', 'guides', 'not-translated')).toEqual({})
  })

  it('an address never reaches another file', async () => {
    put('secret.json', file({ a: 'b' }))
    for (const slug of ['../../secret', '..%2f..%2fsecret', '../guides/a-guide', 'A-Guide', 'a-guide.json', '/etc/passwd', '']) expect(await articleStrings('ru', 'guides', slug), slug).toEqual({})
    for (const lang of ['..', 'RU', 'en', 'vi', 'ru/../ru']) await expect(articleStrings(lang, 'guides', 'a-guide'), lang).rejects.toThrow('not a folder language')
  })

  it('a broken file throws, so no English page is kept for it', async () => {
    put('ru/guides/a-guide.json', '{ "strings":')
    await expect(articleStrings('ru', 'guides', 'a-guide')).rejects.toThrow()
  })

  it('the dictionary takes the furniture and the tools, piece by piece, and no article', async () => {
    expect(await folderCopy('ru')).toEqual({ Sources: 'ru:Sources', 'One\n\nTwo': 'ru:One\n\nru:Two', One: 'ru:One', Two: 'ru:Two' })
  })

  it('no family may be missing or empty', async () => {
    for (const fam of ['article-chrome', 'tools', 'guides', 'teach-in-vietnam']) {
      const dir = join(root, 'src/content/i18n/ru', fam), names = readdirSync(dir).map((f) => [f, readFileSync(join(dir, f), 'utf8')] as const)
      rmSync(dir, { recursive: true })
      await expect(folderCopy('ru'), fam).rejects.toThrow()
      mkdirSync(dir)
      await expect(folderCopy('ru'), fam).rejects.toThrow('is empty')
      names.forEach(([f, body]) => writeFileSync(join(dir, f), body))
    }
  })

  it('every committed file is sound', () => {
    vi.restoreAllMocks()
    expect(textProblems()).toEqual([])
  })

  it('the build names each broken file', () => {
    const at = join(root, 'src/content/i18n')
    expect(textProblems(at, ['ru'])).toEqual([])
    put('ru/guides/bad.json', '{'); put('ru/guides/Upper.json', file({})); put('ru/guides/none.json', '{}'); put('ru/guides/blank.json', file({ a: ' ' })); put('ru/other/a.json', file({})); put('ru/notes', 'x')
    expect(textProblems(at, ['ru']).map((x) => x.split(':')[0]).sort()).toEqual(['ru/guides/Upper.json', 'ru/guides/bad.json', 'ru/guides/blank.json', 'ru/guides/none.json', 'ru/notes', 'ru/other'])
    expect(textProblems(at, ['ru', 'ko']).filter((x) => x.startsWith('ko/'))).toHaveLength(4 + readdirSync(CHROME).length)
    rmSync(join(at, 'ru/article-chrome/heads.json'))
    expect(textProblems(at, ['ru'])).toContain('ru/article-chrome/heads.json: a live folder without it')
  })
})

describe('the files reach the server, and never the bundler', () => {
  it('next.config and the Dockerfile carry them', () => {
    expect(readFileSync('next.config.ts', 'utf8')).toContain('"/*/guides": ["./src/content/i18n/**/*.json"]')
    expect(readFileSync('Dockerfile', 'utf8')).toMatch(/^COPY --from=builder --chown=nextjs:nodejs \/app\/src\/content\/i18n \.\/src\/content\/i18n$/m)
    expect(readFileSync('.dockerignore', 'utf8')).not.toMatch(/src|content|i18n|\.json/)
  })

  it('no code imports one', () => {
    const bad: string[] = []
    const walk = (d: string) => { for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name)
      if (e.isDirectory()) { if (p !== join('src', 'content', 'i18n')) walk(p) } else if (/\.[cm]?[jt]sx?$/.test(e.name) && !/\.test\.tsx?$/.test(e.name) && /(?:from|import|require)\s*\(?\s*['"`][^'"`]*content\/i18n/.test(readFileSync(p, 'utf8'))) bad.push(p)
    } }
    walk('src')
    expect(bad).toEqual([])
  })
})

/**
 * ⛔ eno.vn may not mention entry or stay documents (src/test/edition-words.ts). The translator refuses such a text when it writes it, but a file
 * can be edited by hand: this reads every committed translation, in Latin script, in Russian and in Korean.
 */
describe('no committed translation carries a word eno.vn may not print', () => {
  const RU = /(?<!\p{L})(?:без)?(?:e-?)?виз(?:а|ы|у|е|ой|ою|ам|ами|ах|ов\p{L}*)(?!\p{L})|(?<!\p{L})(?:е-?)?виз(?!\p{L})|виза-?ран|безвиз|пейпал|внж|вид\p{L}*\s+на\s+жительство|иммигра|миграционн/iu
  // 비자 is also the middle of 소비자 (consumer) and 준비자금 (money put by); 사증 = the formal word. 페이팔 = PayPal.
  const KO = /(?!(?<=[준구정장설경대수])비자[료격재원금])(?<!소)비자(?!금)|사증|페이팔|거류증|거주증|체류증|체류 ?허가|체류 ?자격|출입국|이민|영주권|외국인등록증/u
  const dir = 'src/content/i18n'
  for (const lang of readdirSync(dir)) it(lang, () => {
    const bad: string[] = []
    for (const fam of readdirSync(join(dir, lang))) for (const f of readdirSync(join(dir, lang, fam))) {
      const strings = JSON.parse(readFileSync(join(dir, lang, fam, f), 'utf8')).strings as Record<string, string>
      for (const [en, tx] of Object.entries(strings)) if ((EDITION_BANNED.test(tx) && !EDITION_BANNED.test(en)) || RU.test(tx) || KO.test(tx)) bad.push(`${fam}/${f}: ${tx.slice(0, 80)}`)
    }
    expect(bad).toEqual([])
  })
})
