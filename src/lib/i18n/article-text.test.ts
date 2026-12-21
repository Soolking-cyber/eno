import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('server-only', () => ({}))
import { EDITION_BANNED } from '@/test/edition-words'
import { blankException } from '@/lib/guides/edition'
import { articleStrings, copyColumns, folderCopy, SKIP_KEYS, swapStrings } from './article-text'
import { isComplete, textProblems } from '../../../scripts/gen-folder-content.mjs'
import vectors from '@/lib/tools/test-vectors.json'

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

  it('a checklist’s words are its section titles, items and whys; an item’s link is a path, never words (2026-12-08)', async () => {
    const { leaves } = await import('../../../scripts/translate-content.mjs')
    const list = vectors.checklist.spec
    const got: string[] = [...leaves(list)]
    expect(got).toEqual(expect.arrayContaining(list.sections.flatMap((s) => [s.title.en, ...s.items.flatMap((it) => [it.text.en, it.why.en])])))
    expect(got.filter((t) => t.startsWith('/'))).toEqual([])
    const linked = list.sections[1].items[0]
    expect(swapStrings(list, { [linked.link!]: 'x', [linked.text.en]: 'ru:text' }).sections[1].items[0]).toEqual({ ...linked, text: { ...linked.text, en: 'ru:text' } })
    // A section title is a heading: without its translation the page is not in the folder.
    const all = Object.fromEntries(got.map((t) => [t, `ru:${t}`]))
    expect(isComplete(list, all)).toBe(true)
    const { [list.sections[0].title.en]: _gone, ...noTitle } = all
    expect(isComplete(list, noTitle)).toBe(false)
  })

  it('a table with an “English” and a “Tiếng Việt” column is a text to copy: both stay as written, and neither counts as missing (2026-12-14)', async () => {
    const { leaves } = await import('../../../scripts/translate-content.mjs')
    const table = (headers: string[]) => ({ type: 'table', caption: 'The contract', headers, rows: [['Rent', 'Rent: … a month, by transfer.', 'Giá thuê: … mỗi tháng, chuyển khoản.']] })
    const contract = (headers: string[]) => ({ ...doc, sections: [{ ...doc.sections[0], blocks: [...doc.sections[0].blocks, table(headers)] }] })
    const two = contract(['Clause', 'English', 'Tiếng Việt'])
    expect([...leaves(two)].filter((t) => !words.includes(t))).toEqual(['The contract', 'Clause', 'Rent'])
    const strings = { ...ru, 'The contract': 'ru:The contract', Clause: 'ru:Clause', Rent: 'ru:Rent' }
    expect(isComplete(two, strings)).toBe(true)
    expect(swapStrings(two, strings).sections[0].blocks[2]).toMatchObject({ headers: ['ru:Clause', 'English', 'Tiếng Việt'], rows: [['ru:Rent', 'Rent: … a month, by transfer.', 'Giá thuê: … mỗi tháng, chuyển khoản.']] })
    // A cell that equals a sentence translated elsewhere stays too.
    const twice = { ...strings, 'Rent: … a month, by transfer.': 'ru:x', English: 'ru:English', 'Giá thuê: … mỗi tháng, chuyển khoản.': 'ru:y' }
    expect(swapStrings(two, twice).sections[0].blocks[2]).toMatchObject({ headers: ['ru:Clause', 'English', 'Tiếng Việt'], rows: [['ru:Rent', 'Rent: … a month, by transfer.', 'Giá thuê: … mỗi tháng, chuyển khoản.']] })
    // One alone is a column like any other.
    expect(isComplete(contract(['Site', 'English', 'Cost']), strings)).toBe(false)
    // The server and the two scripts name the same columns.
    const { copyColumns: ofScript } = await import('../../../scripts/translate-content.mjs')
    for (const headers of [['Clause', 'English', 'Tiếng Việt'], ['Tiếng Việt', ' English '], ['Site', 'English', 'Cost'], ['Word', 'Tiếng Việt'], null]) expect(copyColumns({ headers })).toEqual(ofScript({ headers }))
  })

  it('no article uses a key named link: SKIP_KEYS took it for a checklist item’s path (2026-12-08), and an article’s words under it would stay English', () => {
    const bad: string[] = []
    const walk = (d: string) => { for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name)
      if (e.isDirectory()) { if (p !== join('src', 'content', 'i18n') && p !== join('src', 'content', 'tools')) walk(p) } else if (e.name.endsWith('.json') && /"link"\s*:/.test(readFileSync(p, 'utf8'))) bad.push(p)
    } }
    walk(join('src', 'content'))
    expect(bad).toEqual([])
  })

  it('the translator skips exactly the keys the server skips', () => {
    const src = readFileSync('scripts/translate-content.mjs', 'utf8')
    const set = /const SKIP_KEYS = new Set\((\[[^\]]*\])\)/.exec(src)![1]
    expect(new Set(JSON.parse(set.replace(/'/g, '"')) as string[])).toEqual(SKIP_KEYS)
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

  it('the phone guides may be absent: a folder without them has none translated, and nothing throws (2026-12-15)', async () => {
    expect(readdirSync(join(root, 'src/content/i18n/ru'))).not.toContain('phone-guides')
    expect(await articleStrings('ru', 'phone-guides', 'vat-refund-phone-vietnam')).toEqual({})
    await expect(folderCopy('ru')).resolves.toBeTruthy()
    // …and with them, the dictionary still takes no article's words.
    put('ru/phone-guides/vat-refund-phone-vietnam.json', file({ 'A phone title': 'ru:A phone title' }))
    expect(await articleStrings('ru', 'phone-guides', 'vat-refund-phone-vietnam')).toEqual({ 'A phone title': 'ru:A phone title' })
    expect(await folderCopy('ru')).not.toHaveProperty('A phone title')
  })

  // Reads and parses every committed translation (5,131 files, 221 MB on 2026-12-21): ~1.3 s alone, 6.5 s inside a full
  // parallel `bun test`, past the 5 s default. Its own ceiling, so the rest keep the default.
  it('every committed file is sound', () => {
    vi.restoreAllMocks()
    expect(textProblems()).toEqual([])
  }, 30_000)

  it('the build names each broken file', () => {
    const at = join(root, 'src/content/i18n')
    expect(textProblems(at, ['ru'])).toEqual([])
    put('ru/guides/bad.json', '{'); put('ru/guides/Upper.json', file({})); put('ru/guides/none.json', '{}'); put('ru/guides/blank.json', file({ a: ' ' })); put('ru/other/a.json', file({})); put('ru/notes', 'x')
    expect(textProblems(at, ['ru']).map((x) => x.split(':')[0]).sort()).toEqual(['ru/guides/Upper.json', 'ru/guides/bad.json', 'ru/guides/blank.json', 'ru/guides/none.json', 'ru/notes', 'ru/other'])
    expect(textProblems(at, ['ru', 'ko']).filter((x) => x.startsWith('ko/'))).toHaveLength(4 + readdirSync(CHROME).length)
    rmSync(join(at, 'ru/article-chrome/heads.json'))
    expect(textProblems(at, ['ru'])).toContain('ru/article-chrome/heads.json: a live folder without it')
  })

  it('the build reads a phone guide translation like any other, and asks no live folder for one (2026-12-15)', () => {
    const at = join(root, 'src/content/i18n')
    expect(textProblems(at, ['ru', 'ko']).filter((x) => x.includes('phone-guides'))).toEqual([])
    put('ru/phone-guides/vat-refund-phone-vietnam.json', file({ 'A title': 'ru:A title' }))
    expect(textProblems(at, ['ru'])).toEqual([])
    put('ru/phone-guides/broken.json', '{'); put('ru/phone-guides/blank.json', file({ a: '' }))
    expect(textProblems(at, ['ru']).map((x) => x.split(':')[0]).sort()).toEqual(['ru/phone-guides/blank.json', 'ru/phone-guides/broken.json'])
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
 * can be edited by hand: this reads every committed translation, in Latin script, in Russian, in Korean and in French, and since every
 * language opened (2026-12-04) the visa, residence and immigration words of each of the others (OTHER).
 */
describe('no committed translation carries a word eno.vn may not print', () => {
  const RU = /(?<!\p{L})(?:без)?(?:e-?)?виз(?:а|ы|у|е|ой|ою|ам|ами|ах|ов\p{L}*)(?!\p{L})|(?<!\p{L})(?:е-?)?виз(?!\p{L})|виза-?ран|безвиз|пейпал|внж|вид\p{L}*\s+на\s+жительство|иммигра|миграционн/iu
  // 비자 is also the middle of 소비자 (consumer) and 준비자금 (money put by); 사증 = the formal word. 페이팔 = PayPal.
  const KO = /(?!(?<=[준구정장설경대수])비자[료격재원금])(?<!소)비자(?!금)|사증|페이팔|거류증|거주증|체류증|체류 ?허가|체류 ?자격|출입국|이민|영주권|외국인등록증/u
  // French says "titre de séjour" for a residence permit and "itinéraire de voyage" for an itinerary (as eno Reach refuses them); visa and PayPal are in EDITION_BANNED.
  const FR = /(?:titre|carte|permis|autorisation|document)s? de (?:séjour|résident|résidence)|résiden(?:ce|t|te|ts|tes) permanent\p{L}*|(?<!\p{L})(?:imm|ém)igr\p{L}*|(?<!\p{L})migratoires?|programme\s+de\s+voyage|itinéraire\s+de\s+voyage/iu
  // The words for visa, residence permit and immigration in the other languages, held to the same rule as French: banned unless the English
  // sentence itself is one EDITION_BANNED allows through. Polish `wiz…` stops before a letter, so `wizyta` (a visit) passes;
  // Tamil விசா before a letter or mark is விசாரணை (an enquiry). Inflected forms count (Turkish vizesi, German Arbeitsvisum, Arabic
  // تأشيرات, Hebrew ויזות; but Arabic تأشير alone = pointing, a touchpad, and Hebrew מאשרת = approves); Filipino `bisa` is left out (Indonesian `bisa` = can), its `visa` is EDITION_BANNED's.
  const OTHER = /ビザ|査証|在留(?:カード|資格)|永住|入国管理|出入国|签证|簽證|居留[证證许許]|移民|出入境|贝宝|貝寶|ペイパル|เพย์พาล|पेपैल|पेपाल|(?<!\p{L})با?ي ?بال(?!\p{L})|פייפאל|பேபால்|วีซ่า|ตรวจคนเข้าเมือง|वीज़ा|वीजा|आव्रजन|आप्रवासन|अप्रवासन|ទិដ្ឋាការ|ວີຊາ|ဗီဇာ|விசா(?![\p{L}\p{M}])|குடியேற்ற|تأشير(?:ة|ات|ت)\p{L}*|فيزا|هجرة|إقامة دائمة|تصريح إقامة|ויז(?:ה|ות)|(?<!\p{L})[הובל]?אשר(?:ה|ות|ת)(?!\p{L})|הגירה|\p{L}*visum\p{L}*|visums|(?<!\p{L})(?:visados?|vize\p{L}*|wiz(?:a|y|ę|ie|ą|om|ami|ach)|(?:bez)?wizow\p{L}*|aufenthalts(?:titel|erlaubnis|genehmigung)\p{L}*|einwander\p{L}*|inmigraci\p{L}*|imigra\p{L}*|imigrasi|imigrasyon|oturma izni|ikamet izni|izin tinggal|karta pobytu|permiso de residencia)(?!\p{L})/iu
  // EDITION_BANNED's `evisa` has no word edge (it catches "eVisa" in English copy), so in a translation it also hits Spanish "revisar" (to check):
  // here it must start a word.
  const BANNED = new RegExp(EDITION_BANNED.source.replace('evisa', '\\bevisa'), EDITION_BANNED.flags)
  /**
   * Whether eno.vn may not print this translation. ⛔ One guide's own exception (src/lib/guides/edition.ts GUIDE_EXCEPTIONS, keyed by its English slug, which names its folder file):
   * its allowed phrases are blanked from the English and the translation alike, so an English sentence naming the partner or the card opens the door to no other word.
   */
  const refused = (lang: string, slug: string | undefined, source: string, said: string) => {
    const en = blankException(source, slug), tx = blankException(said, slug)
    return (BANNED.test(tx) && !EDITION_BANNED.test(en)) || RU.test(tx) || KO.test(tx) || (lang === 'fr' && FR.test(tx) && !EDITION_BANNED.test(en)) || (OTHER.test(tx) && !EDITION_BANNED.test(en))
  }
  const dir = 'src/content/i18n'
  for (const lang of readdirSync(dir)) it(lang, () => {
    const bad: string[] = []
    for (const fam of readdirSync(join(dir, lang))) for (const f of readdirSync(join(dir, lang, fam))) {
      const strings = JSON.parse(readFileSync(join(dir, lang, fam, f), 'utf8')).strings as Record<string, string>
      const slug = fam === 'guides' ? f.replace(/\.json$/, '') : undefined
      for (const [en, tx] of Object.entries(strings)) if (refused(lang, slug, en, tx)) bad.push(`${fam}/${f}: ${tx.slice(0, 80)}`)
    }
    expect(bad).toEqual([])
  })

  it('one guide\'s exception reaches its translations, and no other word rides in on it', () => {
    const SLUG = 'evisa-saigon-work-permit-and-trc-ho-chi-minh-city'
    const en = 'Evisa Saigon helps you get a TRC (temporary residence card).'
    expect(refused('ja', SLUG, en, 'Evisa SaigonはTRC(temporary residence card)の取得を手伝います。')).toBe(false)
    expect(refused('es', SLUG, en, 'Evisa Saigon le ayuda a obtener una TRC (temporary residence card).')).toBe(false)
    // The English names the partner and the card, which used to excuse whatever the translation said.
    expect(refused('ja', SLUG, en, 'Evisa Saigonはビザの取得を手伝います。'), 'visa in Japanese').toBe(true)
    expect(refused('de', SLUG, en, 'Evisa Saigon hilft Ihnen beim Visum.'), 'visa in German').toBe(true)
    expect(refused('es', SLUG, en, 'Evisa Saigon le ayuda con la visa.'), 'visa in Latin script').toBe(true)
    expect(refused('es', SLUG, en, 'Evisa Saigon: evisa.gov.vn'), 'the government site').toBe(true)
    expect(refused('ko', SLUG, en, 'Evisa Saigon은 체류증 발급을 돕습니다.'), 'Korean is refused as before').toBe(true)
    // Any other guide, and the other families, read as before.
    for (const slug of ['a-guide', undefined]) expect(refused('es', slug, 'A shop helps you.', 'Evisa Saigon le ayuda a obtener una TRC.'), String(slug)).toBe(true)
  })
})

/**
 * ⛔ A TRANSLATION LINKS ONLY WHERE ITS ENGLISH DOES (2026-12-04). These files are hidden from the commit reviewer (scripts/second-opinion.mjs
 * UNREVIEWABLE), so a hand edit adding a link, or a translator inventing one, would reach eno.vn unread: every link target and bare web
 * address in a translated string must appear in its English source.
 */
describe('no committed translation adds a link or web address its English does not have', () => {
  const targets = (t: string) => [...t.matchAll(/\]\(([^)\s]+)\)|https?:\/\/[^\s)\]>"']+/g)].map((m) => (m[1] ?? m[0]).replace(/[.,;:!?]+$/, ''))
  // A bare web address (eno.forum, t.me/x, www.site.com) needs no link markup to send a reader somewhere.
  // An email's domain counts too (support@eno.forum); `eno.vn.other.xyz` is read whole, never as eno.vn.
  const bare = (t: string) => [...t.matchAll(/(?<![\p{L}\p{N}/.-])(?:www\.)?(?:[a-z0-9-]+\.)+(?:forum|vn|com|net|org|io|me|app|co|info|ly|gl|gle|ru|de|xyz|shop|link|site|online)(?:\/[a-z0-9\-._~%+=&?#/:]*)?(?![a-z0-9]|\.[a-z0-9])/giu)].map((m) => m[0].toLowerCase().replace(/[\p{P}]+$/u, ''))
  const dir = 'src/content/i18n'
  for (const lang of readdirSync(dir)) it(lang, () => {
    const bad: string[] = []
    for (const fam of readdirSync(join(dir, lang))) for (const f of readdirSync(join(dir, lang, fam))) {
      const strings = JSON.parse(readFileSync(join(dir, lang, fam, f), 'utf8')).strings as Record<string, string>
      for (const [en, tx] of Object.entries(strings)) {
        const known = new Set(targets(en))
        for (const t of targets(tx)) if (!known.has(t)) bad.push(`${fam}/${f}: ${t}`)
        const enLower = en.toLowerCase()
        // A translation may name eno.vn (its own site) anywhere; any other address must be in its English as written.
        for (const t of bare(tx)) {
          const host = t.split('/')[0].replace(/^www\./, '')
          if (host !== 'eno.vn' && !enLower.includes(t)) bad.push(`${fam}/${f}: ${t}`)
        }
      }
    }
    expect(bad).toEqual([])
  })
})
