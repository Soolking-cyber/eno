import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { renderSharedHeads } from '../../scripts/gen-folder-content.mjs'
import { LIVE_FOLDERS } from './lang-pinned'
import { fitsTitle } from './meta-description'
import { sharesTitleHead } from './shared-title-heads'
import { SITE_NAME } from './edition'
import { withinResult } from './site-identity'

/** A15 (2026-12-15): in the language folders 16 guides shared 8 titles, each translated whole and cut back to the same words. */
const FAMILIES: [string, string][] = [['guides', '/guides'], ['teach-in-vietnam', '/teach-in-vietnam']]
const titles = (folder: string) => FAMILIES.flatMap(([fam, base]) => {
  const dir = `src/content/i18n/${folder}/${fam}`
  return (existsSync(dir) ? readdirSync(dir) : []).filter((f) => f.endsWith('.json') && existsSync(`src/content/${fam}/${f}`)).flatMap((f) => {
    const full = (JSON.parse(readFileSync(`${dir}/${f}`, 'utf8')) as { strings?: Record<string, string> }).strings?.[(JSON.parse(readFileSync(`src/content/${fam}/${f}`, 'utf8')) as { title: string }).title]
    return full ? [{ path: `${base}/${f.slice(0, -5)}`, full }] : []
  })
})

it('the generated list is up to date (node scripts/gen-folder-content.mjs)', () => {
  expect(readFileSync('src/generated/shared-title-heads.ts', 'utf8')).toBe(renderSharedHeads())
}, 60_000)

describe.each([...LIVE_FOLDERS])('/%s', (folder) => {
  it('no two guides share a <title>, and each one still fits', () => {
    const all = titles(folder)
    expect(all.length).toBeGreaterThan(50)
    const by = new Map<string, string[]>()
    for (const { path, full } of all) {
      const t = withinResult(`${full} | ${SITE_NAME}`, '', { keepTail: sharesTitleHead(folder, path) }).title
      by.set(t, [...(by.get(t) ?? []), path])
      if (sharesTitleHead(folder, path)) expect(fitsTitle(t), t).toBe(true)
    }
    expect([...by].filter(([, v]) => v.length > 1)).toEqual([])
  })
})
