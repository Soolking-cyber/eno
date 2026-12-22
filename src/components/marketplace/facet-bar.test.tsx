// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'

import { CurrencyProvider } from '@/context/currency-context'
import { LanguageProvider, useLanguage, type Language } from '@/context/language-context'
import { FacetBar, allCount, chipCount, labelWithCount, railDimension, type FacetBarProps } from './facet-bar'
import type { FacetCounts } from '@/lib/facet-counts'

/**
 * LIVE CHIP COUNTS ON THE FACET BAR — the four things that are invisible in a screenshot:
 *
 *   1. ABSENT ≠ ZERO. `facets` is `{}` on a load-more page and with `?facets=0`; a rail that
 *      degraded to a row of zeros would state that every filter is empty.
 *   2. "All" IS `dim.all`, NOT THE SUM of the chips beside it — it counts the rows that fall in no
 *      bucket too, which is exactly what tapping it returns.
 *   3. THE CHIPS COME FROM THE TAXONOMY. `values` reports whatever the DATA carries, including
 *      values no category offers any more; indexing into it must never grow a chip.
 *   4. THE BAR'S OWN ROW DOES NOT WIDEN. That row is the horizontally-scrollable one coupled to the
 *      page gutter (`-mx-3 px-3`), and it clips at 390px — so the counts live in the menus and the
 *      panel, and this suite pins the row's text as payload-independent rather than measuring
 *      pixels jsdom does not have.
 *
 * ⚠️ EXPLICIT CLEANUP — this suite does not run with vitest `globals: true`, so Testing Library
 * never registers its own afterEach. Without it the second render in the file fails with
 * "Found multiple elements". (Same note as result-line.test.tsx; any new component test needs it.)
 */
afterEach(cleanup)

/**
 * ⚠️ THE LANGUAGE IS DRIVEN THROUGH `setLang`, NOT localStorage — see the long note in
 * result-line.test.tsx: under this vitest/jsdom combination `window.localStorage` has no setItem,
 * so a storage-seeded "vi" test would silently have run in English.
 */
function clearLangPref() {
  try {
    window.localStorage?.removeItem?.('lang')
  } catch {
    /* no usable storage in this environment — nothing to clear */
  }
}
// The pickers' menu loads on the first press (custom-select.tsx); loaded here, so a busy machine's import never outlasts a findBy's second.
beforeAll(async () => { await (await import('./custom-select')).loadPickerMenu() }, 60_000)
beforeEach(clearLangPref)
afterEach(clearLangPref)

function LangSwitch({ to }: { to: Language }) {
  const { lang, setLang } = useLanguage()
  React.useEffect(() => {
    if (lang !== to) setLang(to)
  }, [lang, to, setLang])
  return null
}

/**
 * ⚠️ <CurrencyProvider> IS REQUIRED, NOT SCENERY. <PriceRangeFilter> is one of the bar's own pills
 * and calls useCurrency(), which THROWS outside the provider — the bar cannot render at all without
 * it. Its mount effect prefetches /api/fx, hence the stub below; nothing in this suite reads a rate.
 */
function renderIn(lang: 'en' | 'vi', ui: React.ReactNode) {
  return render(
    <LanguageProvider>
      <CurrencyProvider>
        <LangSwitch to={lang} />
        {ui}
      </CurrencyProvider>
    </LanguageProvider>,
  )
}

// A relative URL is not fetchable in jsdom, and an unstubbed rejection here would surface as noise
// in an unrelated assertion. The bar's own fetches (histogram, /api/geo) are all gated on a popover
// being OPEN, so this only ever answers the currency provider's rate prefetch.
beforeEach(() => {
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve({}) } as unknown as Response)))
})
afterEach(() => {
  vi.unstubAllGlobals()
})

/**
 * `electronics` is the fixture category because it exercises every surface at once: two intents
 * (so the listing-type pill renders at all), a `condition` toggle group, seven subcategories, a
 * countless `warranty` toggle group and a `color` select.
 */
function props(over: Partial<FacetBarProps> = {}): FacetBarProps {
  return {
    activeCategory: 'electronics',
    activeSubcategory: 'all',
   
    province: null,
    setProvince: vi.fn(),
    ward: null,
    setWard: vi.fn(),
    nearby: null,
    setNearby: vi.fn(),
    priceRange: 'all',
    setPriceRange: vi.fn(),
    conditionFilter: 'all',
    setConditionFilter: vi.fn(),
    listingType: 'all',
    setListingType: vi.fn(),
    customFilters: {},
    setCustomFilters: vi.fn(),
    histogramQuery: 'category=electronics',
    ...over,
  }
}

/**
 * A payload shaped like the real one, and DEEP-FROZEN like the real one — `computeFacetCounts`
 * freezes what it memoizes, so any read path that sorted or assigned in place would throw here
 * instead of on production's second request.
 *
 * Three properties are deliberate:
 *   · `subcategory.all` (1200) is far larger than the sum of its buckets (899) — rows with no
 *     subcategorySlug are in "All" and in no chip.
 *   · `legacy-not-in-taxonomy` carries 99 → the payload reports it, the group must not render it.
 *   · `used` is 1200 so the COMPACT formatter has something to compact — the en/vi decimal
 *     separator split ("1.2k" vs "1,2k") is invisible below a thousand.
 *
 * ⚠️ THE PANEL COUNTS EXACTLY ONE GROUP NOW: `condition`. `facetDimension()` maps that key and no
 * other, and the subcategory rail — which had its own lookup, an "All" chip and seven chips — left
 * the panel on 2026-08-12 (owner: "filter shouldnt have subcategories as chip"; see the note on
 * `hasAdvanced` in facet-bar.tsx). So the component-level assertions below moved onto `condition`,
 * and the two behaviours it cannot show — `allCount` ("All" is `all`, never the sum) and the
 * compact "All" label — are covered where they always also were, in the `chipCount / allCount` and
 * `labelWithCount` unit blocks above. They are NOT dropped, they are just no longer reachable
 * through a rendered panel, and pretending otherwise would need a group the panel does not draw.
 *
 * `subcategory` STAYS in this fixture ON PURPOSE: it is what the route still sends, and the panel
 * must now ignore it completely — which the first test below asserts directly.
 */
const COUNTS: FacetCounts = Object.freeze({
  condition: Object.freeze({ all: 1400, values: Object.freeze({ new: 340, used: 1200, 'legacy-not-in-taxonomy': 99 }) }),
  type: Object.freeze({ all: 1200, values: Object.freeze({ sell: 1180, free: 20 }) }),
  subcategory: Object.freeze({
    all: 1200,
    values: Object.freeze({
      'phones-tablets': 500,
      'laptops-pcs': 300,
      'tv-monitors': 0,
      audio: 0,
      cameras: 0,
      gaming: 0,
      'legacy-not-in-taxonomy': 99,
    }),
  }),
}) as FacetCounts

/**
 * What a chip SHOWS, with the screen-reader-only phrase stripped.
 *
 * ⚠️ A CHIP NOW CARRIES TWO COUNTS: the compact one that is drawn ("1.2k", aria-hidden) and the
 * exact one that is announced (", 1,200 listings", `sr-only`). `textContent` returns BOTH glued
 * together, so every visible-text assertion has to say which one it means. jsdom applies no
 * stylesheet, so `sr-only` cannot be detected by computed style — the class is the marker.
 */
function shown(el: HTMLElement): string {
  return [...el.querySelectorAll('.sr-only')].reduce(
    (text, srOnly) => text.replace(srOnly.textContent ?? '', ''),
    el.textContent ?? '',
  )
}

/** Open the advanced "Filter" panel and hand back a scope to query inside it. */
async function openPanel(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: /^Filter/ }))
  return await screen.findByRole('dialog', { name: 'Filters' })
}

describe('chipCount / allCount — absent is NOT zero', () => {
  it('an absent dimension returns null so the rail renders countless', () => {
    // `{}` is what the API returns for offset > 0 and for ?facets=0, and a dimension the active
    // category has no rail for is simply missing. Both must read as "no count", never as 0.
    expect(chipCount(undefined, 'new')).toBeNull()
    expect(allCount(undefined)).toBeNull()
  })

  it('a PRESENT dimension with no key for this option is an honest 0', () => {
    const dim = { all: 10, values: { new: 4 } }
    expect(chipCount(dim, 'new')).toBe(4)
    expect(chipCount(dim, 'used')).toBe(0)
  })

  it('railDimension hands the rail nothing when the payload is about another rail', () => {
    const electronics = { all: 9, values: { 'phones-tablets': 5, audio: 4 } }
    // One key in common is enough — the server seeds every static rail with zeros, so a payload
    // that really is about this rail carries its keys even when they are all 0.
    expect(railDimension(electronics, ['phones-tablets', 'gaming'])).toBe(electronics)
    expect(railDimension(electronics, ['audio'])).toBe(electronics)
    // No key in common: this payload answers a different question. Countless, not zeros.
    expect(railDimension(electronics, ['womens', 'mens'])).toBeUndefined()
    expect(railDimension(electronics, [])).toBeUndefined()
    expect(railDimension(undefined, ['audio'])).toBeUndefined()
    // Returns the SAME object, never a copy — the payload is deep-frozen and shared.
    expect(railDimension(electronics, ['audio'])).toBe(electronics)
  })

  it('allCount reports `all` verbatim — never the sum of the buckets', () => {
    // 40 is bigger than 4 + 6 on purpose: rows in no bucket (condition null, no brand set) come
    // back under "All", so `all >= sum(values)` is the normal case, not a corrupt payload.
    expect(allCount({ all: 40, values: { new: 4, used: 6 } })).toBe(40)
  })

  it('treats a corrupt number as countless, NOT as zero', () => {
    // ⚠️ THE ASYMMETRY THIS PINS. A key that is PRESENT but is not a finite number can only come
    // from a malformed payload, and rendering it as 0 would say "nothing matches this filter" on a
    // chip that may have hundreds of results — the same false statement a row of zeros makes. The
    // two guards must agree: `allCount` already suppresses a non-finite `all`.
    const bad = { all: Number.NaN, values: { new: 'lots' as unknown as number } }
    expect(allCount(bad)).toBeNull()
    expect(chipCount(bad, 'new')).toBeNull()
    // A dimension with no `values` object at all is malformed too — every chip goes countless
    // rather than every chip claiming zero.
    expect(chipCount({ all: 1, values: undefined as unknown as Record<string, number> }, 'new')).toBeNull()
    // …but a key that is simply ABSENT is still the documented honest zero, not corruption.
    expect(chipCount({ all: 1, values: {} }, 'new')).toBe(0)
  })

  it('rejects a NEGATIVE count as corruption too', () => {
    // A count is a row count. -1 is finite, so a `Number.isFinite` guard alone would happily render
    // "Free · -1" on a live chip; both helpers must agree that the floor is 0. (codex, round 2.)
    expect(chipCount({ all: 5, values: { new: -1 } }, 'new')).toBeNull()
    expect(allCount({ all: -1, values: {} })).toBeNull()
    // Zero itself is a perfectly good count and must survive the same guard.
    expect(chipCount({ all: 0, values: { new: 0 } }, 'new')).toBe(0)
    expect(allCount({ all: 0, values: {} })).toBe(0)
  })
})

describe('labelWithCount — the string-option path', () => {
  it('leaves the label untouched when the count is null', () => {
    expect(labelWithCount('For sale', null, 'en')).toBe('For sale')
  })

  it('appends the count through the repo formatter, in the reader’s locale', () => {
    // formatCount is the repo's compact count formatter: 1200 → "1.2k" (en) / "1,2k" (vi).
    // Vietnamese uses a COMMA as the decimal mark, which is the whole reason this cannot be a
    // hand-rolled `${n}`.
    expect(labelWithCount('For sale', 1200, 'en')).toBe('For sale · 1.2k')
    expect(labelWithCount('Cần bán', 1200, 'vi')).toBe('Cần bán · 1,2k')
    expect(labelWithCount('Free', 0, 'en')).toBe('Free · 0')
  })
})

describe('<FacetBar> — the panel chips carry their counts', () => {
  it('puts a count on every condition chip, and ignores the subcategory dimension entirely', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ facetCounts: COUNTS })} />)
    const panel = await openPanel(user)

    expect(shown(screen.getByRole('button', { name: /^New \/ Like new/ }))).toBe('New / Like new340')
    // Compact once it passes a thousand — a chip has room for four characters.
    expect(shown(screen.getByRole('button', { name: /^Used/ }))).toBe('Used1.2k')

    // …and what is ANNOUNCED is the exact figure with its noun, not the compact glyph ("1.2k"
    // comes out as "one point two k"). Measured: accessible names concatenate inline text with no
    // separator, hence the comma.
    expect(screen.getByRole('button', { name: 'Used, 1,200 listings' })).toBeDefined()

    // ⛔ AND THE SUBCATEGORY RAIL IS NOT IN THIS PANEL AT ALL. The payload still carries the
    // dimension — the route sends it and the CategoryRail draws it — so this is the assertion that
    // fails if the picker is ever quietly restored here. `1,4k` is `condition.all`, which no
    // rendered element in this panel shows: a toggle group has no "All" of its own.
    expect(panel.textContent).not.toContain('Phones')
    expect(panel.textContent).not.toContain('Laptops')
    expect(screen.queryByRole('group', { name: 'Type' })).toBeNull()
    expect(panel.textContent).not.toContain('1.4k')
  })

  it('renders the chips from the TAXONOMY and only indexes into `values`', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ facetCounts: COUNTS })} />)
    const panel = await openPanel(user)


    // …and a value the payload DOES carry but the taxonomy does not offer grows no chip at all.
    // (The payload reports it honestly — a legacy row that chip would genuinely return — but which
    // chips exist is a product decision that lives in taxonomy.ts.)
    //
    // Scoped to the CONDITION group, not to the whole panel: a bare `not.toContain('99')` over a
    // panel whose option labels are full of digits ("64 GB", "27–32\"") is one taxonomy edit away
    // from a false pass or a false failure. This asks the only question that matters — did the
    // group that indexes into `values` grow a chip from it — and pins the chip count while it is
    // there.
    const group = screen.getByRole('group', { name: 'Condition' })
    expect(group.textContent).not.toContain('legacy-not-in-taxonomy')
    expect(group.textContent).not.toContain('99')
    // The taxonomy offers exactly two condition options, and nothing the payload invented. A
    // toggle group has no "All" of its own, which is why this is 2 and not 3.
    expect(within(group).getAllByRole('button')).toHaveLength(2)
    // Plain DOM containment: this suite registers no jest-dom matchers (there is no vitest setup
    // file), so `toContainElement` would be undefined at runtime.
    expect(panel.contains(group)).toBe(true)
  })

  it('keeps the count readable on the SELECTED chip, which is a different colour', async () => {
    /**
     * ⚠️ THE STATE EVERY OTHER TEST IN THIS FILE MISSES, and a reviewer was right to say so: they
     * all render the released state ('all'), so the selected branch of <ChipCount> — the one that
     * has to survive `segBtn`'s selected fill — was never rendered. That fill is the selected grey
     * (`line-strong`, owner 2026-11-17: "Grey everywhere"; it was `bg-primary text-white` under a
     * `text-white/80` count), and `text-ink-4` would sink into it, so the counter steps to `text-ink-3`.
     */
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ conditionFilter: 'used', facetCounts: COUNTS })} />)
    await openPanel(user)

    const used = screen.getByRole('button', { name: /^Used/ })
    expect(used.getAttribute('aria-pressed')).toBe('true')
    expect(shown(used)).toBe('Used1.2k')
    // The selected chip: the selected grey under an ink label, its border kept but transparent — never the filled blue.
    const usedCls = used.className.split(/\s+/)
    expect(usedCls).toEqual(expect.arrayContaining(['border', 'border-transparent', 'bg-line-strong', 'text-foreground', 'hover:bg-line-strong']))
    for (const gone of ['border-brand', 'bg-primary', 'text-white']) expect(usedCls, gone).not.toContain(gone)
    const usedCount = used.querySelector('[aria-hidden="true"]')!.className.split(/\s+/)
    expect(usedCount).toContain('text-ink-3')
    expect(usedCount).not.toContain('text-white/80')

    // The unselected sibling keeps the muted ink, and its count is still there.
    const fresh = screen.getByRole('button', { name: /^New \/ Like new/ })
    expect(fresh.getAttribute('aria-pressed')).toBe('false')
    expect(fresh.querySelector('[aria-hidden="true"]')?.className).toContain('text-ink-4')
    expect(fresh.className.split(/\s+/)).toEqual(expect.arrayContaining(['border-line-strong', 'text-body']))
    expect(fresh.className.split(/\s+/)).not.toContain('bg-line-strong')

    // …and the picked chip carries its OWN bucket, never the group's total: `condition.all` is
    // 1400 here and nothing on this chip says so.
    expect(shown(used)).not.toContain('1.4k')
  })

  it('an applied Area or Filter pill and a picked panel select wear the selected grey, glyphs in ink — never the accent (owner 2026-11-17, "Grey everywhere")', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ province: { code: '01', name: 'Hà Nội', nameEn: 'Ha Noi' }, conditionFilter: 'used', customFilters: { color: 'black' } })} />)
    const tokens = (el: Element | null | undefined) => (el?.getAttribute('class') ?? '').split(/\s+/)

    // The Area pill, a place applied: PILL_ON's grey, and its pin the label's ink.
    const area = screen.getByRole('button', { name: /^Ha Noi$/ })
    expect(tokens(area)).toEqual(expect.arrayContaining(['bg-line-strong', 'text-foreground', 'border-transparent']))
    const pin = tokens(area.querySelector('svg'))
    expect(pin).toContain('text-foreground')
    for (const gone of ['text-accent-foreground', 'text-ink-4']) expect(pin, gone).not.toContain(gone)

    // The Filter pill, filters applied: the same, its sliders glyph in ink.
    const filter = screen.getByRole('button', { name: /^Filter/ })
    expect(tokens(filter)).toEqual(expect.arrayContaining(['bg-line-strong', 'text-foreground']))
    const sliders = tokens(filter.querySelector('svg'))
    expect(sliders).toContain('text-foreground')
    for (const gone of ['text-accent-foreground', 'text-ink-4']) expect(sliders, gone).not.toContain(gone)

    // A picked select in the panel (Color: Black): the selected grey with no edge, never the accent ink under an accent hairline.
    const panel = await openPanel(user)
    const color = within(panel).getByRole('combobox', { name: /Color/ })
    expect(tokens(color)).toEqual(expect.arrayContaining(['border-transparent', 'bg-line-strong', 'text-foreground']))
    for (const gone of ['text-accent-foreground', 'border-accent-foreground/35', 'bg-accent']) expect(tokens(color), gone).not.toContain(gone)
  })

  it('leaves a facet with no counted dimension exactly as countless as it was', async () => {
    const user = userEvent.setup()
    // `storage` is an attr_* facet src/lib/facet-counts.ts does not count, and it is gated behind a
    // subcategory — so this renders with one chosen. (The chooser is the CategoryRail now; the
    // panel still READS `activeSubcategory` to decide which facets it offers, which is exactly the
    // half that survived the picker's removal.) Showing 0 on these would claim, falsely, that the
    // category holds nothing at any capacity.
    renderIn('en', <FacetBar {...props({ activeSubcategory: 'phones-tablets', facetCounts: COUNTS })} />)
    await openPanel(user)

    expect(screen.getByRole('button', { name: '64 GB' }).textContent).toBe('64 GB')
    expect(screen.getByRole('button', { name: '256 GB' }).textContent).toBe('256 GB')
  })

  it('formats the counts for a Vietnamese reader (comma decimal, no plural)', async () => {
    const user = userEvent.setup()
    renderIn('vi', <FacetBar {...props({ facetCounts: COUNTS })} />)
    await user.click(await screen.findByRole('button', { name: /^Bộ lọc/ }))
    const panel = await screen.findByRole('dialog', { name: 'Bộ lọc' })

    // vi groups the decimal with a COMMA, which is the whole point of routing the compact
    // formatter through moneyLocale().
    expect(panel.textContent).toContain('1,2k')
    expect(panel.textContent).not.toContain('1.2k')
    expect(shown(screen.getByRole('button', { name: /^Đã dùng/ }))).toBe('Đã dùng1,2k')
    // "tin đăng" for one listing and for 1200 — Vietnamese takes no plural -s, which is exactly why
    // the spoken phrase goes through resultCountLabel instead of being built here. And the exact
    // figure groups its THOUSANDS with a dot in vi, the mirror of the decimal comma above.
    expect(screen.getByRole('button', { name: 'Đã dùng, 1.200 tin đăng' })).toBeDefined()
  })

  it('never writes to the deep-frozen payload', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ facetCounts: COUNTS })} />)
    await openPanel(user)
    // The fixture is frozen exactly as computeFacetCounts freezes its memo entry, so an in-place
    // sort/assign anywhere on the read path would already have thrown above. This pins the intent.
    expect(Object.isFrozen(COUNTS.subcategory)).toBe(true)
    expect(COUNTS.subcategory?.values['phones-tablets']).toBe(500)
  })
})

describe('<FacetBar> — degradation when the dimension is absent', () => {
  it('renders the panel IDENTICALLY for `{}` and for a payload of rails it does not draw', async () => {
    /**
     * The load-more / ?facets=0 case.
     *
     * ⚠️ THE BASELINE IS NOT `props()` WITH THE PROP OMITTED — that would be a tautology, because
     * `facetCounts = {}` is the default and the two renders would receive the identical value. A
     * reviewer caught exactly that. The meaningful baseline is a payload that is NON-empty but
     * carries only dimensions this component does not render (`brand` and `year` are real rails,
     * drawn elsewhere), which must produce the same countless panel as `{}`.
     */
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ facetCounts: {} })} />)
    const empty = (await openPanel(user)).textContent
    cleanup()

    const elsewhere = Object.freeze({
      brand: Object.freeze({ all: 77, values: Object.freeze({ honda: 41 }) }),
      year: Object.freeze({ all: 77, values: Object.freeze({ '2022-2027': 12 }) }),
    }) as FacetCounts
    renderIn('en', <FacetBar {...props({ facetCounts: elsewhere })} />)
    const none = (await openPanel(userEvent.setup())).textContent

    expect(empty).toBe(none)
    // …and neither rail leaked a number into the panel on the way past.
    expect(empty).not.toContain('77')
    expect(empty).not.toContain('41')
    // …and it really is countless: no bare digits on the chips (the option labels themselves carry
    // digits — "64 GB", "27–32"" — so this asks about the two groups that DO get counts).
    expect(empty).toContain('New / Like new')
    expect(empty).not.toMatch(/New \/ Like new\d/)
    expect(empty).not.toMatch(/All\d/)
  })

  it('degrades to countless when the payload belongs to the PREVIOUS category', async () => {
    /**
     * ⚠️ THE WINDOW WHERE THE HONEST-ZERO RULE INVERTS. The chips are drawn synchronously from
     * `activeCategory`; the counts arrive with the next feed response. Between the tap and that
     * response the panel is asking a Fashion rail about an Electronics payload — every key misses,
     * and without `railDimension()` every chip would render a confident `0`, stating that the whole
     * category is empty. Countless is the only honest answer while the payload is in flight.
     */
    const user = userEvent.setup()
    // `fashion-beauty` is the destination because it shares a `condition` facet with the fixture
    // category and shares NOT ONE per-category facet key with it.
    renderIn('en', <FacetBar {...props({ activeCategory: 'fashion-beauty', facetCounts: COUNTS })} />)
    await openPanel(user)

    // `gender` ("For") is fashion-beauty's own ungated toggle group, and the Electronics payload
    // shares NOT ONE of its keys — which is exactly the split being tested: one group is stale,
    // the other is not.
    const group = screen.getByRole('group', { name: 'For' })
    expect(group.textContent).toContain('Women')
    // Not one digit on the rail — neither a bucket count nor the group's "All".
    expect(group.textContent).not.toMatch(/\d/)

    /**
     * ⚠️ AND HERE IS THE GUARD'S KNOWN LIMIT, PINNED RATHER THAN HIDDEN. `condition` is seeded
     * new/used in EVERY category, so its keys still match and the rail still renders — with
     * Electronics numbers on a Fashion panel until the next response lands. That is a stale count,
     * not a correct one; this assertion records the behaviour so nobody reads railDimension() as a
     * complete defence. It cannot be one: no key comparison can tell a right 1200 from a stale one.
     * Closing it needs a query identity the payload does not carry, which is why the `facetCounts`
     * prop doc puts that half of the contract on the producer. (opus, round 5.)
     */
    expect(shown(screen.getByRole('button', { name: /^Used/ }))).toBe('Used1.2k')
  })

  it('shows counts for the dimensions it HAS and nothing for the ones it lacks', async () => {
    // A real partial payload: the route omits `subcategory` unless a category is selected, and
    // omits `year`/`brand` unless the category has that rail. One present dimension must not
    // fabricate the others.
    const user = userEvent.setup()
    const partial = Object.freeze({ condition: Object.freeze({ all: 12, values: Object.freeze({ new: 5 }) }) }) as FacetCounts
    renderIn('en', <FacetBar {...props({ facetCounts: partial })} />)
    await openPanel(user)

    expect(shown(screen.getByRole('button', { name: /^New \/ Like new/ }))).toBe('New / Like new5')
    // ⛔ `used` is missing from a dimension that IS present — "genuinely none" — so since 2026-09-25
    // the chip is not drawn at all (owner: "show only available filter options"). Before, it drew a 0.
    expect(screen.queryByRole('button', { name: /^Used/ })).toBeNull()
    // The warranty group has no dimension AT ALL in this payload → countless, not zeroed.
    expect(screen.getByRole('button', { name: 'In warranty' }).textContent).toBe('In warranty')
    expect(screen.getByRole('button', { name: 'No warranty' }).textContent).toBe('No warranty')
  })
})

describe('<FacetBar> — the scrollable chip row does not widen', () => {
  /**
   * ⚠️ THIS IS THE 390px TEST, and it is a text-identity test on purpose. jsdom has no layout, so
   * asking it for a width would return 0 and prove nothing. What actually has to hold is stronger
   * and checkable: the row that bleeds to the screen edges (`-mx-3 px-3`, `overflow-x-auto`) must
   * render the SAME TEXT whether or not counts arrived — then its measured width at any viewport,
   * 390px included, is unchanged by definition. The counts ride in the portaled menu and in the
   * Filter panel instead, neither of which is inside that row.
   */
  /**
   * The row itself, selected by the two classes that MAKE it that row: `overflow-x-auto` (it
   * scrolls) and `-mx-3` (it bleeds to the screen edges, coupled to the page gutter
   * `max-w-7xl px-3 sm:px-6 lg:px-8`). Selecting on them is deliberate — if either is ever
   * dropped, this test fails and points at the coupling that has to be re-thought.
   */
  function scrollRow(container: HTMLElement): HTMLElement {
    const row = container.querySelector<HTMLElement>('.overflow-x-auto')
    expect(row).not.toBeNull()
    expect(row!.className).toContain('-mx-3')
    return row!
  }

  /**
   * ⚠️ React's `useId` COUNTER, NOT THE MARKUP. Two renders in the same process get different ids
   * (`_r_4a_` vs `_r_4k_`) — the counter is per-root and advances across mounts, so it moves even
   * for two structurally identical trees. Measured: with the ids normalised the two rows below are
   * byte-identical; the ids were the ONLY difference. They are also the one thing in that markup
   * that provably cannot affect layout, which is what this comparison is about.
   */
  const stripIds = (html: string) => html.replace(/_r_[0-9a-z]+_/g, '_rID_')

  it('the ENTIRE row renders identical MARKUP with and without counts', () => {
    /**
     * Every count this component adds lives either in a portaled menu or in the Filter panel, so
     * the row that clips at 390px cannot gain a single glyph from the payload.
     *
     * ⚠️ innerHTML, NOT textContent — text equality alone would not settle this and a reviewer was
     * right to say so: identical text with a different class could still lay out differently.
     * Comparing the markup pins the classes and the element structure as well, which together with
     * one stylesheet is the whole input to layout. That is as close to a width measurement as this
     * environment can honestly get; jsdom computes no layout, so asking for a rect would return 0
     * and prove nothing — and it does NOT prove that the row is usable at 390px, only that this
     * feature cannot have changed it. See `stripIds` above for the one difference that is expected.
     */
    const bare = renderIn('en', <FacetBar {...props()} />)
    const before = stripIds(scrollRow(bare.container).innerHTML)
    cleanup()

    const counted = renderIn('en', <FacetBar {...props({ facetCounts: COUNTS })} />)
    expect(stripIds(scrollRow(counted.container).innerHTML)).toBe(before)
    // Guard against the comparison passing because both sides are empty.
    expect(before).toContain('Any type')
  })

  it('the listing-type pill reads the same with and without counts', () => {
    renderIn('en', <FacetBar {...props({ listingType: 'sell' })} />)
    const bare = screen.getByRole('combobox', { name: /Listing type/ }).textContent
    cleanup()

    renderIn('en', <FacetBar {...props({ listingType: 'sell', facetCounts: COUNTS })} />)
    const counted = screen.getByRole('combobox', { name: /Listing type/ }).textContent

    expect(counted).toBe(bare)
    expect(counted).toContain('For sale')
    // 1180 formats to "1.2k"; neither spelling may reach the trigger.
    expect(counted).not.toContain('1.2k')
    expect(counted).not.toContain('1180')
  })

  it('but the OPTIONS in its menu do carry them', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ facetCounts: COUNTS })} />)
    await user.click(screen.getByRole('combobox', { name: /Listing type/ }))

    const listbox = await screen.findByRole('listbox')
    // 1180 → "1.2k" through the repo's compact count formatter, not a hand-written number.
    expect(listbox.textContent).toContain('For sale · 1.2k')
    expect(listbox.textContent).toContain('Free · 20')
    // The group's own All row: `type.all`, not the sum of the two above.
    expect(listbox.textContent).toContain('Any type · 1.2k')
  })
})

/**
 * ⛔ OWNER, 2026-09-25: "some chips dont filter anything shows 0 show only available filter options".
 * An option is drawn only while tapping it would NARROW the feed — not at 0, not when it already
 * covers every row in view — except the one the reader has selected, which stays to be cleared.
 * With no counts at all the bar keeps its countless taxonomy appearance (no evidence, no hiding).
 */
describe('<FacetBar> — only options that narrow are drawn', () => {
  const RENTAL_COUNTS = Object.freeze({
    attrScope: 'rentals/apartment-rental',
    attr: {
      bedrooms: { all: 50, values: { 0: 0, 1: 20, 2: 30, 3: 0, 4: 0, 5: 0, 6: 0 } },
      bathrooms: { all: 50, values: { 1: 50, 2: 0, 3: 0, 4: 0, 5: 0, 6: 0 } },
      rentalPeriod: { all: 50, values: { hourly: 0, daily: 0, weekly: 0, monthly: 0, 'long-term': 0 } },
      furnishing: { all: 50, values: { premium: 0, fully: 0, partly: 0 } },
    },
    rangePresent: { areaM2: 0 },
  }) as unknown as FacetCounts
  const rentalProps = (over: Partial<FacetBarProps> = {}) =>
    props({ activeCategory: 'rentals', activeSubcategory: 'apartment-rental', histogramQuery: 'category=rentals', facetCounts: RENTAL_COUNTS, ...over })

  it('drops the empty options, the no-op options, and a facet left with none', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...rentalProps()} />)
    const panel = await openPanel(user)
    const beds = within(panel).getByRole('group', { name: 'Bedrooms' })
    expect(within(beds).getAllByRole('button').map((b) => shown(b))).toEqual(['1 BR20', '2 BR30'])
    // Bathrooms: "1" is every row in view (50 of 50) — a tap narrows nothing — and the rest are 0.
    expect(within(panel).queryByRole('group', { name: 'Bathrooms' })).toBeNull()
    expect(within(panel).queryByRole('group', { name: 'Rental period' })).toBeNull()
    // A slider over a column no row in view fills can only empty the feed. (The size facet reads "Size"
    // since E-FILTER-SHEET — "Area" is the location pill's word.)
    expect(within(panel).queryByText('Size')).toBeNull()
  })

  it('keeps a SELECTED option even at 0, so it can be cleared', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...rentalProps({ customFilters: { bedrooms: '4' } })} />)
    const panel = await openPanel(user)
    const beds = within(panel).getByRole('group', { name: 'Bedrooms' })
    expect(within(beds).getByRole('button', { name: /^4 BR/ }).getAttribute('aria-pressed')).toBe('true')
  })

  it('ignores counts for ANOTHER view — the taxonomy options stay, countless, until the new ones land', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...rentalProps({ activeSubcategory: 'house-rental' })} />)
    const panel = await openPanel(user)
    const beds = within(panel).getByRole('group', { name: 'Bedrooms' })
    expect(within(beds).getAllByRole('button').map((b) => b.textContent)).toEqual(['Studio', '1 BR', '2 BR', '3 BR', '4 BR', '5 BR', '6+ BR'])
    expect(within(panel).getByText('Size')).toBeTruthy()
    // The unit rides the empty boxes' placeholders (E-FILTER-SHEET).
    expect(within(panel).getByPlaceholderText('Min m²')).toBeTruthy()
    expect(within(panel).getByPlaceholderText('Max m²')).toBeTruthy()
  })

  it('draws no intent menu when every intent is either empty or all of the rows', () => {
    renderIn('en', <FacetBar {...props({ facetCounts: { type: { all: 100, values: { sell: 100, free: 0, wanted: 0, wholesale: 0 } } } })} />)
    expect(screen.queryByText('Any type')).toBeNull()
  })

  it('still draws the intent menu with no counts at all', () => {
    renderIn('en', <FacetBar {...props({ facetCounts: {} })} />)
    expect(screen.getByText('Any type')).toBeTruthy()
  })
})

describe('the cover-area pill on the teachers cover browse (preview check, 2026-10-07)', () => {
  const teachers = (customFilters: Record<string, string>) => props({ activeCategory: 'teachers', histogramQuery: 'category=teachers', customFilters })

  it('puts a "Cover area" pill before Area once "Available for cover" is on — Area still filters where they live', () => {
    renderIn('en', <FacetBar {...teachers({ cover: 'open' })} />)
    const coverArea = screen.getByRole('combobox', { name: /cover area/i })
    // On /c/teachers the Area pill is where the teacher LIVES (2026-10-08) — it says so.
    const area = screen.getByRole('button', { name: /^lives in$/i })
    expect(coverArea.compareDocumentPosition(area) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('shows the picked area as "Cover area: <place>", in the page language, never machine-translated', () => {
    renderIn('vi', <FacetBar {...teachers({ cover: 'open', coverArea: 'd1' })} />)
    expect(screen.getByRole('combobox', { name: /khu vực dạy thay/i }).textContent).toContain('Khu vực dạy thay: Quận 1')
  })

  it('stays off the bar without the cover filter', () => {
    renderIn('en', <FacetBar {...teachers({})} />)
    expect(screen.queryByRole('combobox', { name: /cover area/i })).toBeNull()
  })
})

/**
 * ⛔ "CAN TEACH IN", "LIVES IN" AND "IN VIETNAM NOW" ON /c/teachers (teacher onboarding redesign, owner, 2026-10-08). The
 * "Can teach in" filter has 65 places (12 cities, HCMC's 24 districts, 27 provinces, Online, "Will move anywhere"), so
 * its pill draws only the ones that narrow, grouped under headings and searchable; the Area pill beside it is where the
 * teacher lives; "In Vietnam now" is a toggle in Filter. Place names are never machine-translated; Online is a word.
 */
describe('the teachers browse — "Can teach in", "Lives in", "In Vietnam now"', () => {
  const teachers = (customFilters: Record<string, string> = {}, over: Partial<FacetBarProps> = {}) =>
    props({ activeCategory: 'teachers', histogramQuery: 'category=teachers', customFilters, ...over })
  // Ten teachers in view. Da Nang is every one of them (a tap narrows nothing); Hai Phong none.
  const COUNTS = Object.freeze({
    attrScope: 'teachers/all',
    attr: Object.freeze({
      workIn: Object.freeze({ all: 10, values: Object.freeze({ online: 4, anywhere: 2, 'ho-chi-minh-city': 6, 'ha-noi': 3, 'da-nang': 10, 'hai-phong': 0, d7: 2, 'p-52': 1 }) }),
      inVietnam: Object.freeze({ all: 10, values: Object.freeze({ yes: 6 }) }),
    }),
  }) as unknown as FacetCounts

  it('puts "Can teach in" before the Area pill, which reads "Lives in" — and the Area pill stays "Area" elsewhere', () => {
    renderIn('en', <FacetBar {...teachers()} />)
    const teachIn = screen.getByRole('combobox', { name: /can teach in/i })
    const livesIn = screen.getByRole('button', { name: /^lives in$/i })
    expect(teachIn.compareDocumentPosition(livesIn) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    cleanup()
    renderIn('en', <FacetBar {...props()} />)
    expect(screen.getByRole('button', { name: /^area$/i })).toBeTruthy()
    expect(screen.queryByRole('combobox', { name: /can teach in/i })).toBeNull()
  })

  it('draws only the places that narrow, each with its count — the wide picks first, then a heading per kind of place', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    const listbox = await screen.findByRole('listbox')
    const rows = within(listbox).getAllByRole('option').map((o) => o.textContent)
    expect(rows).toEqual(['All · 10', 'Online · 4', 'Will move anywhere · 2', 'Ho Chi Minh City · 6', 'Hanoi · 3', 'District 7 (Phu My Hung) · 2', 'Gia Lai · 1'])
    // Da Nang is all ten (a tap narrows nothing), Hai Phong none: neither is offered.
    expect(listbox.textContent).not.toMatch(/Da Nang|Hai Phong/)
    expect(within(listbox).getAllByRole('group').map((g) => g.getAttribute('aria-labelledby') && document.getElementById(g.getAttribute('aria-labelledby')!)?.textContent))
      .toEqual(['Cities', 'Ho Chi Minh City districts', 'Other provinces'])
  })

  it('is searchable — typing keeps only the matching places, with their headings', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    // The popup's own search field (the trigger is a combobox of the same name, so it is found by its placeholder).
    await user.type(await screen.findByPlaceholderText('Search'), 'gia')
    await waitFor(() => {
      const listbox = screen.getByRole('listbox')
      expect(within(listbox).getAllByRole('option').map((o) => o.textContent)).toEqual(['Gia Lai · 1'])
      // The heading of the one group that still matches stays; the others go with their rows.
      expect(within(listbox).getAllByRole('group').map((g) => g.textContent?.startsWith('Other provinces'))).toEqual([true])
    })
  })

  it('⛔ its search matches a place\'s NAME, never its count — "1" finds District 1 and 10, not every place counted 1 (gate review, 2026-10-08)', async () => {
    const user = userEvent.setup()
    const numbered = { attrScope: 'teachers/all', attr: { workIn: { all: 11, values: { online: 1, 'ha-noi': 1, 'da-nang': 1, d1: 3, d10: 1, d7: 1, 'p-52': 1 } } } } as unknown as FacetCounts
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: numbered })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    await user.type(await screen.findByPlaceholderText('Search'), '1')
    await waitFor(() => {
      expect(within(screen.getByRole('listbox')).getAllByRole('option').map((o) => o.textContent)).toEqual(['District 1 · 3', 'District 10 · 1'])
    })
  })

  it('a pick is the workIn filter — the same value the Filter panel sets', async () => {
    const user = userEvent.setup()
    const setCustomFilters = vi.fn()
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS, setCustomFilters })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    await user.click(within(await screen.findByRole('listbox')).getByRole('option', { name: /^District 7/ }))
    const update = setCustomFilters.mock.calls.at(-1)![0] as (prev: Record<string, string>) => Record<string, string>
    expect(update({})).toEqual({ workIn: 'd7' })
  })

  it('names the picked place in the page language, never machine-translated — and Online as a word', () => {
    renderIn('vi', <FacetBar {...teachers({ workIn: 'd7' })} />)
    expect(screen.getByRole('combobox', { name: /có thể dạy tại/i }).textContent).toContain('Có thể dạy tại: Quận 7 (Phú Mỹ Hưng)')
    cleanup()
    renderIn('vi', <FacetBar {...teachers({ workIn: 'online' })} />)
    expect(screen.getByRole('combobox', { name: /có thể dạy tại/i }).textContent).toContain('Có thể dạy tại: Trực tuyến')
  })

  it('a short list is a plain menu, still under its headings', async () => {
    const user = userEvent.setup()
    const few = { attrScope: 'teachers/all', attr: { workIn: { all: 10, values: { online: 4, 'ha-noi': 3 } } } } as unknown as FacetCounts
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: few })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    const listbox = await screen.findByRole('listbox')
    expect(within(listbox).getAllByRole('option').map((o) => o.textContent)).toEqual(['All · 10', 'Online · 4', 'Hanoi · 3'])
    expect(within(listbox).getByRole('group', { name: 'Cities' })).toBeTruthy()
  })

  it('while "Available for cover" is on, the Cover-area pill takes its slot — unless a place is already picked here', () => {
    renderIn('en', <FacetBar {...teachers({ cover: 'open' })} />)
    expect(screen.queryByRole('combobox', { name: /can teach in/i })).toBeNull()
    expect(screen.getByRole('combobox', { name: /cover area/i })).toBeTruthy()
    cleanup()
    // A set filter keeps its pill, so it can be read and cleared: Can teach in · Cover area · Lives in.
    renderIn('en', <FacetBar {...teachers({ cover: 'open', workIn: 'ha-noi' })} />)
    const teachIn = screen.getByRole('combobox', { name: /can teach in/i })
    const coverArea = screen.getByRole('combobox', { name: /cover area/i })
    const livesIn = screen.getByRole('button', { name: /^lives in$/i })
    expect(teachIn.textContent).toContain('Can teach in: Hanoi')
    expect(teachIn.compareDocumentPosition(coverArea) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(coverArea.compareDocumentPosition(livesIn) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('⛔ the "Lives in" panel offers no "near me" — a teacher row has no coordinates, so a radius finds no one (gate review, 2026-10-08)', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...teachers()} />)
    await user.click(screen.getByRole('button', { name: /^lives in$/i }))
    const panel = await screen.findByRole('dialog', { name: 'Lives in' })
    expect(within(panel).queryByRole('button', { name: 'Use my current location' })).toBeNull()
    expect(within(panel).queryByText('Search area')).toBeNull()
    cleanup()
    // Every other browse keeps it.
    renderIn('en', <FacetBar {...props()} />)
    await user.click(screen.getByRole('button', { name: /^area$/i }))
    expect(within(await screen.findByRole('dialog', { name: 'Choose area' })).getByRole('button', { name: 'Use my current location' })).toBeTruthy()
  })

  it('…and a radius carried in from another browse is dropped by its Apply, never re-applied unseen', async () => {
    const user = userEvent.setup()
    const setNearby = vi.fn()
    renderIn('en', <FacetBar {...teachers({}, { nearby: { lat: 10.73, lng: 106.72, radiusKm: 3 }, setNearby })} />)
    await user.click(screen.getByRole('button', { name: /^within 3 km$/i }))
    await user.click(within(await screen.findByRole('dialog', { name: 'Lives in' })).getByRole('button', { name: 'Apply' }))
    expect(setNearby).toHaveBeenCalledWith(null)
  })

  it('"Lives in: <place>" once a place is picked — never a bare city beside "Can teach in"', () => {
    renderIn('vi', <FacetBar {...teachers({}, { province: { code: '01', name: 'Hà Nội', nameEn: 'Ha Noi' } })} />)
    expect(screen.getByRole('button', { name: /^sống tại: hà nội$/i })).toBeTruthy()
    cleanup()
    renderIn('en', <FacetBar {...teachers({}, { district: 'd7' })} />)
    expect(screen.getByRole('button', { name: /^lives in: district 7/i })).toBeTruthy()
  })

  it('"In Vietnam now" is a toggle in Filter, with its count — and gone when every teacher in view is in Vietnam', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS })} />)
    const panel = await openPanel(user)
    const toggle = within(panel).getByRole('group', { name: 'In Vietnam now' })
    const chip = within(toggle).getByRole('button', { name: /^In Vietnam now, 6 /i })
    expect(chip.getAttribute('aria-pressed')).toBe('false')
    cleanup()
    const everyone = { attrScope: 'teachers/all', attr: { inVietnam: { all: 10, values: { yes: 10 } } } } as unknown as FacetCounts
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: everyone })} />)
    expect(within(await openPanel(userEvent.setup())).queryByRole('group', { name: 'In Vietnam now' })).toBeNull()
  })

  it('Filter\'s own "Can teach in" field draws the same grouped menu as the pill', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS })} />)
    const panel = await openPanel(user)
    await user.click(within(panel).getByRole('combobox', { name: /can teach in/i }))
    const listbox = (await screen.findAllByRole('listbox')).at(-1)!
    expect(within(listbox).getAllByRole('option').map((o) => o.textContent)).toEqual(['All · 10', 'Online · 4', 'Will move anywhere · 2', 'Ho Chi Minh City · 6', 'Hanoi · 3', 'District 7 (Phu My Hung) · 2', 'Gia Lai · 1'])
  })
})

/**
 * ⛔ MULTI-SELECT AMENITIES (GoPlus partnership, 2026-10-19 — src/lib/multi-facet.ts): "No live-in landlord" AND
 * "Car access" are two pressed chips of ONE facet, the value is their canonical comma list, and the last one out
 * clears the facet. Every chip is its own aria-pressed toggle.
 */
describe('<FacetBar> — the multi-select amenities group', () => {
  const COUNTS = Object.freeze({
    attrScope: 'rentals/apartment-rental',
    attr: {
      // The tap-would-leave counts facet-counts.ts computes with no-landlord picked: `all` is that current result.
      amenities: { all: 8, values: { 'no-landlord': 8, 'car-alley': 3, aircon: 8, pets: 0 } },
    },
  }) as unknown as FacetCounts
  const apt = (over: Partial<FacetBarProps> = {}) =>
    props({ activeCategory: 'rentals', activeSubcategory: 'apartment-rental', histogramQuery: 'category=rentals', facetCounts: COUNTS, ...over })
  /** Applies the updater the bar handed to setCustomFilters to `prev`. */
  const applied = (set: ReturnType<typeof vi.fn>, prev: Record<string, string>) => {
    const arg = set.mock.calls.at(-1)![0]
    return typeof arg === 'function' ? arg(prev) : arg
  }

  it('leads with GoPlus\'s two headline chips, drops the empty and the no-op ones, and keeps every pick pressed', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...apt({ customFilters: { amenities: 'no-landlord' } })} />)
    const panel = await openPanel(user)
    const group = within(panel).getByRole('group', { name: 'Amenities' })
    // pets = 0 (empties the feed); aircon = 8 = all (every row in view has it — narrows nothing). no-landlord is picked.
    expect(within(group).getAllByRole('button').map((b) => shown(b))).toEqual(['No live-in landlord8', 'Car access3'])
    expect(within(group).getByRole('button', { name: /^No live-in landlord/ }).getAttribute('aria-pressed')).toBe('true')
    expect(within(group).getByRole('button', { name: /^Car access/ }).getAttribute('aria-pressed')).toBe('false')
  })

  it('adds a second pick to the list — AND, canonical order — and takes one back out', async () => {
    const user = userEvent.setup()
    const set = vi.fn()
    renderIn('en', <FacetBar {...apt({ customFilters: { amenities: 'no-landlord' }, setCustomFilters: set })} />)
    const panel = await openPanel(user)
    await user.click(within(panel).getByRole('button', { name: /^Car access/ }))
    expect(applied(set, { amenities: 'no-landlord' })).toEqual({ amenities: 'no-landlord,car-alley' })
    await user.click(within(panel).getByRole('button', { name: /^No live-in landlord/ }))
    // The last pick out clears the facet entirely — no `amenities: ''` left behind as a dead filter.
    expect(applied(set, { amenities: 'no-landlord' })).toEqual({})
  })

  // Live QA, 2026-10-20: centred against ~20 rows of chips, the label sat ~350px below the group's top at desktop width.
  it('⛔ pins the group\'s label to its FIRST row of chips from `sm` up — every single-pick row stays centred', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...apt({ customFilters: { amenities: 'no-landlord' } })} />)
    const panel = await openPanel(user)
    const group = within(panel).getByRole('group', { name: 'Amenities' })
    const row = group.parentElement!
    const label = document.getElementById(group.getAttribute('aria-labelledby')!)!
    expect(row.className).toContain('sm:items-start')
    expect(row.className).not.toContain('sm:items-center')
    expect(label.className).toContain('sm:pt-2.5')
    const others = [...panel.querySelectorAll('label[id$="-label"]')].filter((l) => l !== label)
    // Never a vacuous pass: the panel must show other rows to compare against (posted, size, the single-pick toggles).
    expect(others.length).toBeGreaterThan(0)
    for (const other of others) {
      expect(other.parentElement!.className, other.textContent ?? '').toContain('sm:items-center')
      expect(other.className, other.textContent ?? '').not.toContain('sm:pt-2.5')
    }
  })

  it('counts each pick on the Filter badge', () => {
    renderIn('en', <FacetBar {...apt({ customFilters: { amenities: 'no-landlord,car-alley', bedrooms: '1' } })} />)
    const filter = screen.getByRole('button', { name: /^Filter/ })
    expect(shown(filter)).toContain('3')
  })

  it('counts nothing on the badge for a list with no valid pick in it — no chip draws it and the feed ignores it', () => {
    renderIn('en', <FacetBar {...apt({ customFilters: { amenities: 'jacuzzi' } })} />)
    expect(shown(screen.getByRole('button', { name: /^Filter/ }))).not.toMatch(/\d/)
  })

  // A reviewer's catch (2026-10-19): the mocked setter above never re-renders, so it cannot show that taking ONE of
  // two picks out keeps the other. Real state does.
  it('takes one pick out of two and keeps the other — through real state, as the explorer holds it', async () => {
    const user = userEvent.setup()
    function Harness() {
      const [filters, setFilters] = React.useState<Record<string, string>>({ amenities: 'no-landlord' })
      return (
        <>
          <FacetBar {...apt({ customFilters: filters, setCustomFilters: setFilters })} />
          <output data-testid="filters">{JSON.stringify(filters)}</output>
        </>
      )
    }
    renderIn('en', <Harness />)
    const panel = await openPanel(user)
    await user.click(within(panel).getByRole('button', { name: /^Car access/ }))
    expect(screen.getByTestId('filters').textContent).toBe('{"amenities":"no-landlord,car-alley"}')
    await user.click(within(panel).getByRole('button', { name: /^No live-in landlord/ }))
    expect(screen.getByTestId('filters').textContent).toBe('{"amenities":"car-alley"}')
  })
})

/**
 * HÀ NỘI'S DISTRICTS (owner, 2026-10-28: "inside dropdown like the hcm district selector" — never a row of their own):
 * in the "Can teach in" menu, under their own heading after HCMC's, each with its count, and picked like any place.
 */
describe('the teachers browse — Hà Nội districts in the "Can teach in" menu', () => {
  const teachers = (customFilters: Record<string, string> = {}, over: Partial<FacetBarProps> = {}) =>
    props({ activeCategory: 'teachers', histogramQuery: 'category=teachers', customFilters, ...over })
  const COUNTS = { attrScope: 'teachers/all', attr: { workIn: { all: 10, values: { 'ha-noi': 6, d7: 2, 'hn-cau-giay': 4, 'hn-tay-ho': 3 } } } } as unknown as FacetCounts

  it('lists them under "Hanoi districts", after HCMC\'s, and a pick is the workIn value', async () => {
    const user = userEvent.setup()
    const setCustomFilters = vi.fn()
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS, setCustomFilters })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    const listbox = await screen.findByRole('listbox')
    const groups = within(listbox).getAllByRole('group').map((g) => document.getElementById(g.getAttribute('aria-labelledby')!)?.textContent)
    expect(groups).toEqual(['Cities', 'Ho Chi Minh City districts', 'Hanoi districts'])
    expect(within(listbox).getByRole('option', { name: /^Cau Giay/ }).textContent).toBe('Cau Giay · 4')
    await user.click(within(listbox).getByRole('option', { name: /^Tay Ho/ }))
    const update = setCustomFilters.mock.calls.at(-1)![0] as (prev: Record<string, string>) => Record<string, string>
    expect(update({})).toEqual({ workIn: 'hn-tay-ho' })
  })

  it('drops a Hà Nội district with no teacher in view, like every place in the menu', async () => {
    const user = userEvent.setup()
    const counts = { attrScope: 'teachers/all', attr: { workIn: { all: 10, values: { 'ha-noi': 6, 'hn-cau-giay': 4 } } } } as unknown as FacetCounts
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: counts })} />)
    await user.click(screen.getByRole('combobox', { name: /can teach in/i }))
    const listbox = await screen.findByRole('listbox')
    expect(within(listbox).queryByRole('option', { name: /^Tay Ho/ })).toBeNull()
    expect(within(listbox).getByRole('option', { name: /^Cau Giay/ })).toBeTruthy()
  })

  it('with "Available for cover" on, the Cover-area menu lists them too, in Vietnamese on the Vietnamese page', async () => {
    const user = userEvent.setup()
    const setCustomFilters = vi.fn()
    renderIn('vi', <FacetBar {...teachers({ cover: 'open' }, { setCustomFilters })} />)
    await user.click(screen.getByRole('combobox', { name: /khu vực dạy thay/i }))
    const listbox = await screen.findByRole('listbox')
    await user.click(within(listbox).getByRole('option', { name: /^Cầu Giấy/ }))
    const update = setCustomFilters.mock.calls.at(-1)![0] as (prev: Record<string, string>) => Record<string, string>
    expect(update({ cover: 'open' })).toEqual({ cover: 'open', coverArea: 'hn-cau-giay' })
  })

  it('no row of district chips of its own (owner: "who asked you to put another row there")', () => {
    renderIn('en', <FacetBar {...teachers({}, { facetCounts: COUNTS })} />)
    expect(screen.queryByRole('group', { name: /hanoi districts/i })).toBeNull()
  })
})

/**
 * ⛔ THE GOODS ORDER (owner-approved 2026-11-14, cook r06 goods: "after this cook round build all best options and deploy"): on a
 * phone over a goods surface the explorer passes `order="goods"` — Price, Condition, Type, then Area, in DOM order (so the tab
 * order is the order on screen). Without it the row is the intent-first order it always was.
 */
describe('<FacetBar order="goods">', () => {
  afterEach(cleanup)
  /** The four quick pills, each as the row's direct child that holds it, in DOM order. */
  function pillOrder(container: HTMLElement): string[] {
    const row = container.querySelector<HTMLElement>('.overflow-x-auto')!
    const named: [string, Element][] = [
      ['type', screen.getByRole('combobox', { name: /Listing type/ })],
      ['condition', screen.getByRole('combobox', { name: /Condition/ })],
      ['area', screen.getByRole('button', { name: /^Area/ })],
      ['price', within(row).getAllByRole('button').find((b) => /Price/.test(b.textContent ?? ''))!],
    ]
    const top = (el: Element) => { let n: Element = el; while (n.parentElement !== row) n = n.parentElement!; return n }
    const kids = Array.from(row.children)
    return named.map(([k, el]) => [k, kids.indexOf(top(el))] as const).sort((a, b) => a[1] - b[1]).map(([k]) => k)
  }

  it('Price, Condition, Type, Area', () => {
    const { container } = renderIn('en', <FacetBar {...props({ activeCategory: 'all', histogramQuery: '' })} order="goods" />)
    expect(pillOrder(container)).toEqual(['price', 'condition', 'type', 'area'])
  })

  it('the default order is unchanged: Type, Price, Area, Condition', () => {
    const { container } = renderIn('en', <FacetBar {...props({ activeCategory: 'all', histogramQuery: '' })} />)
    expect(pillOrder(container)).toEqual(['type', 'price', 'area', 'condition'])
  })
})

describe('<FacetBar> — the Filters panel draws on the page-level dropdown layers (owner 2026-11-19)', () => {
  it('scrims and draws above the header, on the panel layers just under the selects', async () => {
    const user = userEvent.setup()
    renderIn('en', <FacetBar {...props({ facetCounts: COUNTS })} />)
    const panel = await openPanel(user)
    expect(panel.closest('[class*="z-[1151]"]')).toBeTruthy()
    const scrim = document.querySelector('.overlay-scrim')
    expect(scrim?.className).toContain('z-[1150]')
    expect(scrim?.className).not.toMatch(/\bz-40\b/)
  })
})

