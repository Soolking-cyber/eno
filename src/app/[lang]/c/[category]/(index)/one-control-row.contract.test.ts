import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { HEADING_COUNT_TYPE } from '@/components/marketplace/heading-count'

/**
 * ⛔ /c/rentals ON A PHONE: ONE CONTROL ROW (UI climb batch 93, owner decision 5, 2026-11-14). The area chips join the
 * Relevance + Filters row, "By area:" and "All" go, and the count moves to the end of the heading line — below sm, on
 * /c/rentals only, and only while the sort strip renders. Server markup on a page that needs a database to render, so it is
 * pinned as a source contract, like first-screen-contract.test.ts: each rule names the line that carries it.
 *
 * ⚠️ THE LAYOUT NOW LEANS ON THE PAGE. On rentals the layout's H1 is `max-sm:sr-only` and its check line `max-sm:hidden`;
 * (index)/page.tsx paints the phone's heading line (with the count) and its check line. That holds only while the page is
 * the ONE route this layout wraps and nothing renders in its place: the first rule fails the day another route, a nested
 * segment or a boundary file (error / not-found / loading / template…) lands in (index)/.
 */
const IDX = join(process.cwd(), 'src/app/[lang]/c/[category]/(index)')
/** The source without comments, so a rule cannot be satisfied (or broken) by prose. */
const code = (f: string) =>
  readFileSync(join(IDX, f), 'utf8').replace(/\{\/\*[\s\S]*?\*\/\}/g, '').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '')
const layout = code('layout.tsx')
const page = code('page.tsx')
const at = (s: string, needle: string) => { const i = s.indexOf(needle); expect(i, needle).toBeGreaterThan(-1); return i }

describe('(index)/ holds one route, so the layout may lean on it', () => {
  const special = /^(?:page|layout|route|default|error|global-error|not-found|forbidden|unauthorized|loading|template)\.(?:tsx|ts|jsx|js|mdx)$/
  it('page.tsx and layout.tsx are its only route files, and its one nested segment is the page itself (`~p/[page]`)', () => {
    const entries = readdirSync(IDX, { withFileTypes: true })
    // ⚠️ `~p/[page]` (2026-12-10, src/lib/category-pages.ts) is this same page at `?page=N`: it re-exports page.tsx, so the
    // layout still wraps exactly one page component — the next test holds it to that.
    expect(entries.filter((e) => e.isDirectory()).map((e) => e.name)).toEqual(['~p'])
    expect(entries.filter((e) => special.test(e.name)).map((e) => e.name).sort()).toEqual(['layout.tsx', 'page.tsx'])
  })

  it('`~p/[page]` is page.tsx re-exported — its own component and its only route file, with no boundary', () => {
    expect(readdirSync(join(IDX, '~p'))).toEqual(['[page]'])
    expect(readdirSync(join(IDX, '~p/[page]')).filter((n) => special.test(n))).toEqual(['page.tsx'])
    const paged = code('~p/[page]/page.tsx')
    expect(paged).toMatch(/^import CategoryPage, \{ generateMetadata \} from '\.\.\/\.\.\/page'$/m)
    expect(paged).toMatch(/^export default CategoryPage$/m)
    expect(paged).not.toMatch(/<|Suspense/)
  })
})

describe('the layout: the H1 and the check line stand down on a rentals phone', () => {
  it('the H1 is sr-only below sm on rentals (the pinned first argument unchanged)', () => {
    expect(layout).toContain(
      // A goods category takes the teachers' wrapping display H1 (owner-approved 2026-11-14, cook r06 goods); rentals keeps the pin.
      "<h1 className={cn(cat.slug === TEACHERS_CATEGORY_SLUG || isGoodsCategory(cat.slug) ? 'h-display text-balance text-foreground' : 'h-display text-foreground max-sm:truncate max-sm:py-0.5 max-sm:[--text-display:var(--text-title)]', cat.slug === 'rentals' && 'max-sm:sr-only', cat.slug === 'jobs' && 'max-sm:sr-only')}>",
    )
  })

  // The rentals' free-check line (max-sm:hidden in a box-less wrapper here) went with the availability check, 2026-11-25.
  it('it no longer paints the short phone line, and the lede links are the teachers\' door alone', () => {
    expect(layout).not.toMatch(/RentalsHeadingShort|rentalsHeadlineHasShortForm/)
    expect(layout).toContain('        <CategoryLedeLinks slug={cat.slug} />\n')
    expect(layout).not.toContain("cat.slug === 'rentals' ? <div className=\"max-sm:hidden\"><CategoryLedeLinks")
  })

  it('it still awaits no count (crawler contract) and knows nothing of the heading count', () => {
    expect(layout).not.toMatch(/\b(?:loadCategory|loadRentalsFacts|loadLinkedCount|loadDistrictChips)\s*\(|\.(?:count|groupBy|findMany|aggregate)\s*\(|\bdb\.|HeadingCount/)
  })
})

describe('the page: the phone heading line, the gates, the strip', () => {
  it('the two gates: the strip exactly when `sortable` draws it over a grid, the areas when there are some', () => {
    expect(page).toContain("const rentalsStrip = cat.slug === 'rentals' && listings.length > 0 && (homes?.total ?? total) > 1")
    expect(page).toContain('const rentalsAreas = rentalsStrip && districts.length > 0')
    // The same expression the grid's `sortable` reads, so the strip and the gate cannot part.
    expect(page).toContain('sortable={(homes?.total ?? total) > 1}')
  })

  // ⛔ ONE DISPLAY LINE since 2026-11-14 (owner-approved, cook r06 rentals-a): the heading at the display role, then the count
  // as a flex sibling on its baseline — DOM order = visual order (it was a float BEFORE the heading, at the title step).
  it('the phone block is the FIRST thing the page returns, inside the count provider only where the count moves', () => {
    expect(page).toContain('const CountScope = rentalsStrip ? HeadingCountProvider : Fragment')
    expect(page).toMatch(new RegExp([
      String.raw`return \(\s*<CountScope>\s*`,
      String.raw`\{cat\.slug === 'rentals' && \(\s*<div className="sm:hidden">\s*`,
      String.raw`<div className="flex items-baseline gap-2">\s*`,
      String.raw`<RentalsPhoneHeading headline=\{headline\} name=\{cat\.name\} nameVi=\{cat\.nameVi\} className="rentals-heading-line min-w-0 flex-1 truncate py-0\.5 text-foreground" \/>\s*`,
      String.raw`\{rentalsStrip && <HeadingCount seed=\{\{ total: ([^}]+) \}\} \/>\}\s*`,
      String.raw`<\/div>\s*`,
      // (The free-check line under the heading went with the availability check, 2026-11-25.)
      String.raw`<\/div>\s*\)\}\s*`,
      String.raw`\{LEDE_PLACEMENT === 'page' && `,
    ].join('')))
    expect(page).toMatch(/<\/CountScope>\s*\)\s*\}\s*$/)
  })

  // ⛔ THE NAME WHOLE, ON THE COUNT'S LINE (owner-approved 2026-12-20, the 10/10 hub's question 43: "the count sits at the end of
  // the heading line"). Pure CSS: a flex row that never wraps (no flex-wrap), the count never shrinking and uncapped, the name
  // 24/30 −0.02em, 22/28 from 360 to 389px, 18/26 under 360 (globals.css) — sized from measured widths so the live name and its
  // count fit on one line from 320 up. Nothing measured in the browser.
  it('the heading never wraps the count off its line: one nowrap flex row, the count whole at its end, the name sized by CSS steps', () => {
    const row = page.slice(page.indexOf("{cat.slug === 'rentals' && (\n        <div className=\"sm:hidden\">"), page.indexOf('{LEDE_PLACEMENT === \'page\''))
    expect(row).toContain('<div className="flex items-baseline gap-2">')
    expect(row).not.toMatch(/flex-wrap|flex-col|whitespace-normal|line-clamp/)
    // The name: the one truncating flex item (it gives way, never the count), no other size than the named rule's.
    const name = row.match(/<RentalsPhoneHeading [^\n]*className="([^"]+)"/)![1].split(' ')
    expect(name).toEqual(['rentals-heading-line', 'min-w-0', 'flex-1', 'truncate', 'py-0.5', 'text-foreground'])
    expect(name.filter((c) => /^text-(?:t-|xs|sm|base|lg|xl|\d)/.test(c))).toEqual([])
    // The count: after the name in the DOM, never shrinking, never capped.
    expect(HEADING_COUNT_TYPE.split(' ')).toEqual(expect.arrayContaining(['shrink-0', 'truncate']))
    expect(HEADING_COUNT_TYPE).not.toMatch(/max-w-|flex-1|grow/)
    // The steps, as written in globals.css (rem: 24/30, 22/28 under 390px, 18/26 under 360px).
    const css = readFileSync(join(process.cwd(), 'src/app/globals.css'), 'utf8')
    const block = css.slice(css.indexOf('.rentals-heading-line {'), css.indexOf('}\n}\n', css.lastIndexOf('.rentals-heading-line {')))
    expect(block).toMatch(/^\.rentals-heading-line \{\s*font-size: 1\.5rem;\s*line-height: 1\.875rem;\s*letter-spacing: -0\.02em;\s*font-weight: 700;\s*\}/)
    expect(block).toMatch(/@media \(width < 24\.375rem\) \{\s*\.rentals-heading-line \{\s*font-size: 1\.375rem;\s*line-height: 1\.75rem;\s*\}/)
    expect(block).toMatch(/@media \(width < 22\.5rem\) \{\s*\.rentals-heading-line \{\s*font-size: 1\.125rem;\s*line-height: 1\.625rem;\s*\}/)
    expect(block).not.toMatch(/white-space: normal|flex-wrap/)
  })

  it('/c/rentals asks SellerListings for the one-column phone grid, and only rentals does', () => {
    expect(page.match(/phoneWide=/g)).toHaveLength(1)
    expect(page).toContain("phoneWide={cat.slug === 'rentals'}")
    // `sortable` stays the LAST prop (teaching-links.test reads the call by it).
    expect(at(page, "phoneWide={cat.slug === 'rentals'}")).toBeLessThan(at(page, 'sortable={(homes?.total ?? total) > 1}'))
  })

  it('the seed total IS serverScope.total, the same expression (SSR = the first client render)', () => {
    // The seed is the total alone since build 7 (the heading line says "5,344 listings", heading-count.tsx headingCountText).
    const seed = page.match(/<HeadingCount seed=\{\{ total: ([^}]+) \}\} \/>/)?.[1]
    const scope = page.match(/serverScope=\{\{[\s\S]*?\n\s*total: ([^,\n]+),/)?.[1]
    expect(seed).toBe('homes?.total ?? rentals?.total ?? total')
    expect(scope).toBe(seed)
  })

  it('the headline is the cached loader the layout and the title read, beside the other reads', () => {
    expect(page).toMatch(/const \[raw, otherCatRows, chips, rentals, jobCities, teachingJobs, teacherRows, headline, cityChips, pricePages, subcatCountRows\] = await Promise\.all\(\[/)
    expect(page).toContain("cat.slug === 'rentals' ? loadRentalsHeadline(cat.id) : null,\n")
    // The city pages' chips (rental-cities.ts) ride the same read, ahead of the district chips in the row and the phone strip.
    expect(page).toContain('loadRentalCityChips(cat.id, cat.slug),\n')
    expect(page).toContain('const districts = [...cityChips, ...byAreaChips(chips, DISTRICT_CHIPS)]')
  })

  it('on rentals the "By area" row stands down at every width: its Map and every place open the one pinned strip (25 Dec 2026)', () => {
    expect(page).toContain('{districts.length > 0 && !rentalsAreas && (')
    // The same links, all of them, in the strip from sm: the cities, the prices, then the districts.
    const lead = page.slice(at(page, 'deskLead={'), at(page, "stayStrip={rentalsAreas || isTeachers || goods || cat.slug === 'jobs'}"))
    expect(lead).toMatch(/<CategoryMapChip [^>]*className=\{STRIP_CHIP\} \/>\s*\{districts\.slice\(0, cityChips\.length\)\.map\(placeChip\)\}\s*\{homes && <><StripRule \/><RentalPriceLinks query=\{homesQuery\} \/><\/>\}\s*\{districts\.length > cityChips\.length && <StripRule \/>\}\s*\{districts\.slice\(cityChips\.length\)\.map\(placeChip\)\}/)
    expect(page).toContain(
      // …and on /c/jobs over a grid (owner-approved 2026-11-14, cook r06 jobs: its heading line opens the list on a phone), and on
      // every goods category (owner-approved 2026-11-14, cook r06 goods: the wrapping H1 opens the list there).
      // …and on /c/teachers over a grid (owner-approved 2026-11-15, build 7 — cook r07 teachers).
      // …and rentals, goods and teachers draw none at any width either: the control row's own hairline is the one (lap 3, 26 Dec 2026).
      // …and /c/jobs over a grid draws none: its strip carries the cities and the one hairline (owner-approved 2026-12-24, hub question 70).
      '{jobsPhoneHead && jobCities.length > 1 ? null : rentalsStrip || ((goods || isTeachers) && total > 1) ? null : jobsPhoneHead || goods || (isTeachers && listings.length > 0) ? <div aria-hidden className="mt-4 border-t border-border max-sm:hidden sm:mt-5" /> : <div aria-hidden className="mt-4 border-t border-border sm:mt-5" />}',
    )
    // "By area:" and "All" stay in the row (from sm), and nowhere else.
    expect(page.match(/<Tr text="By area:" \/>/g)).toHaveLength(1)
    expect(page.match(/<Tr text="All" \/>/g)).toHaveLength(1)
  })

  it('the strip gets Map + every district as server <a> chips, only under rentalsStrip, before the last `sortable` prop', () => {
    const open = at(page, 'phoneOneRow={rentalsStrip ? {')
    expect(page.match(/phoneOneRow=/g)).toHaveLength(1)
    const sortable = at(page, 'sortable={(homes?.total ?? total) > 1}')
    expect(open).toBeLessThan(sortable)
    const block = page.slice(open, sortable)
    expect(block).toMatch(/chips: rentalsAreas \? \(/)
    // ⛔ Build 8 (owner-approved 2026-11-15, cook r08 rentals): the Map chip also carries the float look (map-float.ts MAP_FLOAT).
    expect(block).toContain('<CategoryMapChip slug={cat.slug} homesOnly={!!homes} lang={pageLang(lang)} className={STRIP_MAP_CHIP} glyphClassName="size-4.5" />')
    // Phone: the cities follow Filters, then the prices, then the districts — every place, once.
    expect(block).toMatch(/lead: homes \? \([^]*?\{districts\.slice\(0, cityChips\.length\)\.map\(placeChip\)\}[^]*?chips: rentalsAreas \? \([^]*?<RentalPriceLinks[^]*?\{\(homes \? districts\.slice\(cityChips\.length\) : districts\)\.map\(placeChip\)\}/)
    expect(page).toContain('<Badge key={d.slug} size="md" interactive render={<Link href={localizedHref(`/c/${cat.slug}/${d.slug}`, lang)} prefetch={false} />} className={STRIP_PLACE_CHIP}>')
    // `relative` contains the chip's sr-only category inside the scroller (Seobility crawl 7 anchor fix).
    expect(page).toContain("const STRIP_PLACE_CHIP = cn(STRIP_CHIP, 'relative')")
    expect(page).toContain('<PlaceName en={d.label.en} vi={d.label.vi} />')
    // (/c/jobs' `phoneHead` sits between `phoneWide` and `sortable` since 2026-11-14, owner-approved, cook r06 jobs.)
    // (The free-check line that followed as the list's own header, `listHead`, went with the availability check, 2026-11-25.)
    // (/c/jobs' `deskLead` follows `phoneHead` since 2026-12-24, hub question 70.)
    // (A goods category's `subcats` follows them since 2026-12-21, owner, hub question 47.)
    expect(block).toMatch(/\) : null,\s*\} : undefined\}\s*(?:\/\/[^\n]*\n\s*)*phoneWide=\{cat\.slug === 'rentals'\}\s*(?:\/\/[^\n]*\n\s*)*phoneHead=\{jobsPhoneHead \? \{[^]*?\} : undefined\}\s*(?:\/\/[^\n]*\n\s*)*deskLead=\{[^]*?: undefined\}\s*(?:\/\/[^\n]*\n\s*)*stayStrip=\{rentalsAreas \|\| isTeachers \|\| goods \|\| cat\.slug === 'jobs'\}\s*employerLogos=\{employerLogos\}\s*countTeachers=\{isTeachers\}\s*phoneChips=\{isTeachers \? <TeacherChoiceLinks \/> : undefined\}\s*(?:\/\/[^\n]*\n\s*)*subcats=\{subcatTabs\(cat\.slug, subcatCountRows\)\}\s*$/)
    expect(page).not.toMatch(/<CategoryLedeLinks |listHead/)
    // The strip chip is the browse chip with Filters' resting look (one chip style, owner 2026-10-18).
    expect(page).toContain("const STRIP_CHIP = cn(PILL_BOX, PILL_REST, 'gap-1.5 py-0 hover:bg-accent hover:text-accent-foreground')")
    expect(page).toContain('const STRIP_MAP_CHIP = cn(STRIP_CHIP, MAP_FLOAT)')
    expect(page).toContain("import { MAP_FLOAT } from '@/components/marketplace/map-float'")
  })
})
