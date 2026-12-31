import { describe, expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { LIVE_FOLDERS, folderOf } from './lang-pinned'

vi.mock('server-only', () => ({}))
// The suite runs as the services edition, which has no folders: here a live folder is the marketplace's.
vi.mock('@/lib/lang-pinned', async (orig) => { const real = await orig<typeof import('./lang-pinned')>(); return { ...real, liveFolderOf: (s: string) => real.LIVE_FOLDERS.find((f) => real.folderOf(f) === s) ?? null } })
vi.mock('@/lib/translate', () => ({ cachedTranslations: async () => ({}) }))
vi.mock('@/lib/i18n/folder-copy.server', () => ({ primeFolderCopy: async () => {} }))
const dict = vi.hoisted(() => ({ value: {} as Record<string, string> }))
vi.mock('@/lib/i18n/folder-copy', () => ({
  folderText: (en: string, _folder: string, v: Record<string, string> = {}) => (dict.value[en] ?? en).replace(/\{(\w+)\}/g, (m, k) => v[k] ?? m),
}))
const { folderHead } = await import('./folder-metadata')

const md = { title: 'Homes in District 1 | eno.vn', description: '12 homes.' }
const values = { name: 'Rentals', place: 'District 1' }

/** Every live folder: its own words, read from src/content/i18n/<lang>/article-chrome/heads.json. */
describe.each(LIVE_FOLDERS)('the head of a %s page', (lang) => {
  const strings = JSON.parse(readFileSync(`src/content/i18n/${lang}/article-chrome/heads.json`, 'utf8')).strings as Record<string, string>

  it('rentals and vehicles carry a title of their own, in the folder\'s words; without a translation, the category\'s', async () => {
    dict.value = strings
    const title = async (kind: 'rentals' | 'vehicles' | 'category') => (await folderHead(folderOf(lang), md, kind, values)).title
    expect(await title('rentals')).not.toBe(await title('category'))
    expect(await title('vehicles')).not.toBe(await title('category'))
    dict.value = Object.fromEntries(Object.entries(strings).filter(([k]) => !/^(Homes and Apartments|Used Cars)/.test(k)))
    expect(await title('rentals')).toBe(await title('category'))
  })

  it.each(['category', 'rentals', 'vehicles', 'place', 'school', 'schoolJobs'] as const)('%s: the description is translated, and the title is the template’s', async (kind) => {
    dict.value = strings
    const out = await folderHead(folderOf(lang), md, kind, values)
    // A title that is only names ("{name}: {place}") reads the same in both, and must not send the page back to English.
    expect(out.title).not.toBe(md.title)
    expect(out.description).not.toBe(md.description)
    expect(`${out.title} ${out.description}`).not.toMatch(/\{\w+\}/)
  })

  it('stays English while the template has no translation', async () => {
    dict.value = {}
    expect(await folderHead(folderOf(lang), md, 'place', values)).toEqual(md)
  })
})

it('an English or Vietnamese page keeps its own head', async () => {
  expect(await folderHead('en', md, 'place', values)).toBe(md)
  expect(await folderHead('vi', md, 'place', values)).toBe(md)
})
