import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

/**
 * ⛔ `?page=N` ON THE CATEGORY AND DISTRICT PAGES (2026-12-10, src/lib/category-pages.ts) — read as source, because these are
 * async server pages over a live database (scope-parity-contract.test.ts's reason). The behaviour under each rule is unit-tested
 * where it lives: the rows (feed-window.test.ts feedPageAfterHead), the head (category-pages.test.ts), the proxy
 * (proxy.category-pages.test.ts), Show more (seller-listings.paging.test.tsx), the short-lived 404 (category-pages-server.test.ts).
 */
const DIR = join(process.cwd(), 'src/app/[lang]/c/[category]')
const code = (f: string) => readFileSync(join(DIR, f), 'utf8').replace(/\{\/\*[\s\S]*?\*\/\}/g, '').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '')
const PAGES = [
  { file: '(index)/page.tsx', size: 'PAGE_SIZE', revalidate: 21600 },
  { file: '[district]/page.tsx', size: 'DISTRICT_PAGE_SIZE', revalidate: 86400 },
]

describe.each(PAGES)('$file', ({ file, size, revalidate }) => {
  const src = code(file)

  it('page 1 is the dealt head\'s first rows; page N ≥ 2 is the API\'s own offset over the same head, order and scope', () => {
    const order = "[{ rankScore: 'desc' }, { id: 'desc' }]"
    // The window the head is dealt from reads that order…
    expect(src).toContain(`diverseFeedWindow(${file.startsWith('(index)') ? 'scopedWhere' : 'listed'}, ${order}, LISTING_CARD_SELECT`)
    // …and page N is cut from the head by feedPageAfterHead at (N−1)×size, in the same order, with the teacher decision.
    const call = new RegExp(String.raw`await feedPageAfterHead\((head|dealt), (scopedWhere|listed), ${order.replace(/[[\]{}]/g, '\\$&')}, LISTING_CARD_SELECT, \{ offset: \(page - 1\) \* ${size}, limit: ${size} \}, \{ teachers: true \}\)`)
    expect(src).toMatch(call)
    expect(src).toMatch(/page === 1\s*\?/)
  })

  it('page N ≥ 2 carries its category\'s tag, so a purge of the category reaches it (revalidate-lang.ts)', () => {
    expect(src).toMatch(/if \(page > 1\) await tagPagedRender\(cat\.slug\)/)
  })

  it('the grid knows its page: Show more continues from it and links the next one at the page\'s own address', () => {
    expect(src).toMatch(/paging: \{ page, base: localizedHref\(`\/c\/\$\{cat\.slug\}(?:\/\$\{district\})?`, (lang|seg)\) \}/)
  })

  it('the head is paged (rel=prev/next; canonical, hreflang and og:url from page 2), and a page past the last is a SHORT-LIVED 404', () => {
    // …then, last, the language-folder rule (src/lib/lang-alternates.ts folderIndexing: a folder Google may not index is noindex).
    expect(src).toMatch(/return folderIndexing\(lang, pagedCategoryHead\(head, page, lastPage, (pageLang\(lang\)|copyLang)\)\)/)
    expect(src).toMatch(/if \(page === null\) notFound\(\)/)
    // ⛔ Never a plain notFound() past the last page: that 404 would be stored for the page's whole ISR window.
    expect(src).toMatch(/if \(page > lastPage\) await pastLastPage\(\)/)
    expect(src).not.toMatch(/if \(page > lastPage\) notFound\(\)/)
    expect(src).toMatch(/import \{ pastLastPage, tagPagedRender \} from '@\/lib\/category-pages-server'/)
  })

  it('its `~p/[page]` route is this page, on this page\'s ISR window', () => {
    const dir = file.replace(/page\.tsx$/, '')
    const paged = readFileSync(join(DIR, dir, '~p/[page]/page.tsx'), 'utf8')
    expect(paged).toMatch(/^import \w+, \{ generateMetadata \} from '\.\.\/\.\.\/page'$/m)
    expect(paged).toMatch(/^export \{ generateMetadata \}$/m)
    expect(paged).toMatch(/^export default \w+$/m)
    expect(src).toContain(`export const revalidate = ${revalidate}`)
    expect(paged).toContain(`export const revalidate = ${revalidate}\n`)
    // On-demand ISR, never at build (the parents' own reason), and never `searchParams` (that would make page 1 dynamic).
    expect(paged).toMatch(/export function generateStaticParams\(\) \{\s*return \[\]\s*\}/)
    expect(src + paged).not.toMatch(/searchParams/)
  })
})
