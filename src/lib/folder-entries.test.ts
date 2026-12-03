import { describe, expect, it } from 'vitest'
import { LIVE_FOLDERS, VI_PILOT_MARKETPLACE, folderOf, type ViPilot } from './lang-pinned'
import { FOLDER_MISSING } from '@/generated/folder-missing'
import { articleFolderEntries } from './sitemap'
import { RENT_FROZEN_PATHS } from '@/app/sitemaps/pages.xml/build'

/** Owner 2026-12-02: the Russian pages are found through the sitemap. */
describe('a language folder in the sitemap', () => {
  const at = (path: string, lists: ViPilot = VI_PILOT_MARKETPLACE) => articleFolderEntries('https://eno.vn', path, '', lists)

  it('submits an English article once per live folder that has its translation', () => {
    expect(at('/guides/rent-prices')).toEqual(LIVE_FOLDERS.map((l) => `  <url><loc>https://eno.vn/${folderOf(l)}/guides/rent-prices</loc></url>\n`))
    expect(at('/guides')).toEqual(LIVE_FOLDERS.map((l) => `  <url><loc>https://eno.vn/${folderOf(l)}/guides</loc></url>\n`))
    for (const l of LIVE_FOLDERS) for (const p of FOLDER_MISSING[l] ?? []) if (p.startsWith('/guides/')) expect(at(p).join(''), `${l} ${p}`).not.toContain(`/${folderOf(l)}/`)
    expect(at('/teach-in-vietnam')).toEqual([]) // the hub has no copy
    expect(at('/guides/rent-prices', { ...VI_PILOT_MARKETPLACE, folders: [] })).toEqual([])
  })

  it('an unknown rent snapshot freezes every language of the rent pages', () => {
    for (const l of LIVE_FOLDERS) for (const p of ['/c/rentals/', '/hcmc-rent-index']) expect(RENT_FROZEN_PATHS).toContain(`/${folderOf(l)}${p}`)
  })
})
