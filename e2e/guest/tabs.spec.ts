import { test, expect, waitForHydrated } from '../helpers'

// The explorer's sort strip (Liên quan / Mới nhất / Được quan tâm / Giá) was a row of plain
// <button>s until 2026-07-14. It LOOKED like tabs and reported nothing: no tablist, no
// aria-selected, and the keyboard could not traverse it. It is now ui/tabs (Base UI), and these
// tests exist so it cannot quietly regress to buttons — the pixels are identical either way, so
// nothing else in the suite would notice. Every assertion below is a property a <button> strip
// CANNOT satisfy.
//
// ⚠️ THE SURFACE MOVED ON 2026-09-05, AND AGAIN ON 2026-09-29 — THE TABLIST IS ON BOTH PAGES NOW.
// This file used to load /c/electronics. From 2026-09-05 that page was a PREVIEW (48 of thousands;
// review U01 found that sorting those 48 in memory reordered the same 48 ids while the heading
// announced the full count), so its strip became a row of LINKS into the explorer — and a sort LEFT
// the page, into a URL canonicalised to /. C1-DEADEND (2026-09-29) made every sort and Show-more on
// /c/<category> a scoped /api/listings query over the WHOLE category, in place, so the page holds a
// real tablist again and the links are gone. Both surfaces are asserted below: the category page's
// in-place tabs, and the explorer results view's.
// The strip only renders in RESULTS mode, not on the bare homepage — hence ?category=.
//
// ⚠️ Activation is MANUAL (Base UI's activateOnFocus defaults to false): arrows move focus,
// Enter commits. Asserting that an arrow key alone re-sorts would be asserting a bug — auto-
// activation would fire a product query on every keypress. Focus and selection are deliberately
// two different things here, and the test says so.
test.describe('Guest · sort tabs — a11y semantics', () => {
  // ⛔ A CATEGORY SORT IS A QUERY IN PLACE, NOT A WAY OUT (C1-DEADEND). If these become links again,
  // the reader is thrown into the explorer at `/?category=…` and loses the page; if the tabs sort the
  // rows already on screen instead of asking the server, "Price" reorders 48 of thousands and lies.
  // So: one tablist, exactly one price tab, no `?sort=` links anywhere, and choosing Price asks
  // /api/listings for this category's cheapest while the pathname stays put.
  test('a category page sorts the whole category in place', async ({ page }) => {
    // Phones sort /c through the home's sort pill since 2026-10-18 (owner) — the tablist is sm-up there (next-but-one).
    test.skip(test.info().project.name.includes('mobile'), 'phones sort /c via the sort pill (its own test below)')
    // ⚠️ /c/rentals, NOT /c/electronics, SINCE 2026-12-21: a goods category's tabs pick a SUBCATEGORY and its order is the
    // select after them (owner, hub question 47 — the next test). Rentals keeps the sort tabs.
    await page.goto('/c/rentals')
    // The strip is server-rendered and inert until React hydrates — a tap before then is swallowed
    // (seller-listings.tsx `data-listings-ready`). On a Pixel 5 that window was long enough to lose it.
    await expect(page.locator('[data-listings-ready="true"]').first()).toBeAttached()
    const tablist = page.getByRole('tablist').first()
    await expect(tablist).toBeVisible()
    await expect(page.getByRole('tablist')).toHaveCount(1)
    await expect(tablist.getByRole('tab', { name: /price|giá/i })).toHaveCount(1)
    await expect(page.locator('a[href*="sort="]')).toHaveCount(0)

    const sorted = page.waitForRequest((r) => {
      const u = new URL(r.url())
      return u.pathname === '/api/listings' && u.searchParams.get('category') === 'rentals' && u.searchParams.get('sort') === 'price-low'
    })
    await tablist.getByRole('tab', { name: /price|giá/i }).click()
    await sorted
    await expect(tablist.getByRole('tab', { name: /price|giá/i })).toHaveAttribute('aria-selected', 'true')
    expect(new URL(page.url()).pathname).toBe('/c/rentals')
  })

  // ⛔ A GOODS CATEGORY'S TABS PICK A SUBCATEGORY, IN PLACE (owner, 2026-12-21, hub question 47; SellerListings `subcats`):
  // All first and selected, no sort tab among them, and a pick asks /api/listings for that subcategory while the path stays.
  test('a goods category picks a subcategory in place', async ({ page }) => {
    test.skip(test.info().project.name.includes('mobile'), 'phones pick it with the chips after Filters')
    await page.goto('/c/electronics')
    await expect(page.locator('[data-listings-ready="true"]').first()).toBeAttached()
    const tablist = page.getByRole('tablist').first()
    const tabs = tablist.getByRole('tab')
    await expect(tabs.first()).toBeVisible()
    // Tabs need two subcategories with 5+ live listings (src/lib/subcat-tabs.ts): a thin database draws the sort tabs instead.
    if ((await tablist.getByRole('tab', { name: /^(All|Tất cả)$/ }).count()) === 0) test.skip(true, 'fewer than two subcategories with 5+ listings')
    await expect(tabs.first()).toHaveAttribute('aria-selected', 'true')
    expect(await tabs.count()).toBeGreaterThanOrEqual(3)
    await expect(tablist.getByRole('tab', { name: /price|giá|newest|mới nhất/i })).toHaveCount(0)
    const picked = page.waitForRequest((r) => {
      const u = new URL(r.url())
      return u.pathname === '/api/listings' && u.searchParams.get('category') === 'electronics' && !!u.searchParams.get('subcategory')
    })
    await tabs.nth(1).click()
    await picked
    await expect(tabs.nth(1)).toHaveAttribute('aria-selected', 'true')
    expect(new URL(page.url()).pathname).toBe('/c/electronics')
  })

  test('the sort strip is a real tablist, not a row of buttons', async ({ page }) => {
    // Phones sort through one pill in the single scrolling toolbar line (owner, 2026-09-30); the explorer's
    // tablist is desktop-only there — /c/* keeps its tabs on every width (the test above).
    test.skip(test.info().project.name.includes('mobile'), 'phones sort via the sort pill (next test)')
    await page.goto('/?category=electronics')

    const tablist = page.getByRole('tablist').first()
    await expect(tablist).toBeVisible()

    const tabs = tablist.getByRole('tab')
    await expect(tabs).toHaveCount(4)
    // Exactly one tab reports itself selected — a button strip reports none.
    await expect(tablist.getByRole('tab', { selected: true })).toHaveCount(1)
  })

  test('arrows move roving focus; Enter commits the sort', async ({ page }) => {
    // Phones sort through one pill in the single scrolling toolbar line (owner, 2026-09-30); the explorer's
    // tablist is desktop-only there — /c/* keeps its tabs on every width (the test above).
    test.skip(test.info().project.name.includes('mobile'), 'phones sort via the sort pill (next test)')
    await page.goto('/?category=electronics')

    const tablist = page.getByRole('tablist').first()
    const selected = tablist.getByRole('tab', { selected: true })
    // ⚠️ MOUNTED FIRST (2026-11-08: flaky against eno.vn, green locally): Base UI renders every tab tabindex=-1 on the
    // server and picks the roving stop on mount (helpers.ts says the same for axe), so a focus + arrow before hydration
    // moved nothing. The one tab stop appearing is the mount.
    await expect(tablist.locator('[role="tab"][tabindex="0"]')).toHaveCount(1)
    const before = (await selected.textContent())?.trim()

    // Roving focus: the selected tab is the strip's single tab stop.
    await selected.focus()
    await page.keyboard.press('ArrowRight')

    // Focus MOVED to a different tab — a button strip's arrow key does nothing at all.
    // (The tab IS the focused element, so ask the document, not for a focused descendant.)
    const focusedText = await page.evaluate(() => {
      const el = document.activeElement
      return el?.getAttribute('role') === 'tab' ? el.textContent?.trim() : null
    })
    expect(focusedText).not.toBeNull()
    expect(focusedText).not.toBe(before)

    // …but the SELECTION has not moved: activation is manual, so no re-sort has fired yet.
    await expect(tablist.getByRole('tab', { selected: true })).toHaveText(before ?? '')

    // Enter commits, and only now does the sort actually change.
    await page.keyboard.press('Enter')
    await expect(tablist.getByRole('tab', { selected: true })).not.toHaveText(before ?? '')
  })

  test('on a phone the explorer sorts through one pill in the toolbar line', async ({ page }) => {
    test.skip(!test.info().project.name.includes('mobile'), 'phone layout only')
    await page.goto('/?category=electronics')
    const pill = page.getByRole('combobox', { name: /sort|sắp xếp/i }).first()
    await expect(pill).toBeVisible()
    await expectChipHitArea(pill)
    const sorted = page.waitForRequest((r) => new URL(r.url()).searchParams.get('sort') === 'price-low')
    await openPicker(page, pill)
    await page.getByText(PRICE_LOW).filter({ visible: true }).first().click()
    await sorted
    await expect(page).toHaveURL(/sort=price-low/)
  })

  // ⛔ /c AND STOREFRONTS SORT LIKE THE HOME ON A PHONE (owner, 2026-10-18): the underline tabs scrolled under the Filters
  // link and cut "Most contacted"; the row is now the sort pill, the Filters chip and the count — and a sort is still the
  // same scoped query, in place.
  test('on a phone a category page sorts through the pill, in place', async ({ page }) => {
    test.skip(!test.info().project.name.includes('mobile'), 'phone layout only')
    await page.goto('/c/electronics')
    await expect(page.locator('[data-listings-ready="true"]').first()).toBeAttached()
    await expect(page.getByRole('tablist').first()).toBeHidden()
    const pill = page.getByRole('combobox', { name: /sort|sắp xếp/i }).first()
    await expect(pill).toBeVisible()
    await expectChipHitArea(pill)
    const sorted = page.waitForRequest((r) => {
      const u = new URL(r.url())
      return u.pathname === '/api/listings' && u.searchParams.get('category') === 'electronics' && u.searchParams.get('sort') === 'price-low'
    })
    await openPicker(page, pill)
    await page.getByText(PRICE_LOW).filter({ visible: true }).first().click()
    await sorted
    expect(new URL(page.url()).pathname).toBe('/c/electronics')
  })
})

/** "Price: low to high", by its words, not its role: the picker's phone surface is the select's to choose (a menu or a sheet). */
const PRICE_LOW = /^(Price: low to high|Giá: thấp đến cao)$/

/**
 * Open the sort picker and wait for its VISIBLE "Price: low to high" (2026-11-08, both measured on eno.vn):
 * · each option carries its words twice, a 0x0 copy first, so `.first()` alone waited on the hidden one until the test
 *   timed out, on every phone run;
 * · a tap that lands before the page has hydrated focuses the server-rendered pill and opens nothing (the failure's page
 *   snapshot: the combobox [active], no listbox), so the pill is tapped once React has hydrated it (helpers.ts).
 */
async function openPicker(page: import('@playwright/test').Page, pill: import('@playwright/test').Locator) {
  await waitForHydrated(pill)
  await pill.click()
  await expect(page.getByText(PRICE_LOW).filter({ visible: true }).first()).toBeVisible()
}

/**
 * The browse chip's geometry (owner, 2026-10-18: one chip style): a 36px pill whose 44px tap target is the invisible
 * `tap-44` ::before around it — the pill's own box is 36, so its bounding box alone no longer says "44".
 */
async function expectChipHitArea(pill: import('@playwright/test').Locator) {
  const box = await pill.boundingBox()
  expect(box?.height ?? 0).toBeGreaterThanOrEqual(35.5)
  const hit = await pill.evaluate((el) => {
    const s = getComputedStyle(el, '::before')
    return { minHeight: s.minHeight, position: getComputedStyle(el).position }
  })
  expect(hit.minHeight).toBe('44px')
  expect(hit.position).not.toBe('static') // tap-44's ::before needs a positioned host
}
