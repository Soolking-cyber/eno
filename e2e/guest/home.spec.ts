import { test, expect } from '../helpers'

// Guest homepage — loads and exposes its core surfaces. `test` (from ../helpers) pre-seeds the
// privacy-preserving consent choice so the first-visit modal never blocks interaction.
test.describe('Guest · homepage', () => {
  test.beforeEach(async ({ page }) => { await page.goto('/') })

  test('loads with title and hero', async ({ page, baseURL }) => {
    /**
     * ⚠️ THE BRAND IN THE TITLE IS THE EDITION'S, NOT A CONSTANT, AND IT IS READ FROM THE PAGE.
     * This asserted /eno\.vn/i and so failed against eno.forum — the SAME codebase deployed as the
     * services edition. Deriving it from `page.url()` instead was worse: it made the spec
     * impossible to pass on the one target the ship ritual actually points it at (a local preview
     * serves the marketplace bundle on `localhost`, so the expectation became /localhost/i against
     * "eno.vn - Trusted Expat Marketplace in Vietnam") and it broke on any subdomain too. The
     * canonical link is the edition's own declared identity, so it is right on eno.vn, on
     * eno.forum, and on any host either bundle happens to be served from.
     *
     * ⛔ AND THIS SPEC DOES NOT CARRY THE LICENSING CHECK. All four reviewers made the same point:
     * a page agreeing with itself proves nothing about WHICH edition was deployed — a services
     * bundle served by mistake on eno.vn would declare eno.forum and pass here. That check is real
     * and lives where it can actually be made, at the SOURCE level rather than over HTTP:
     * `scripts/edition-lint.mjs` runs in both `bun run build` and `bun run lint` and fails the
     * build if the marketplace tree can reach the visa/itinerary modules at all, and
     * `e2e/visa-authed.spec.ts` asserts the storefront 404s on the edition that must not serve it.
     * An earlier version of this comment credited an `e2e/fixtures` gate; there is no such gate —
     * that directory holds three JPEGs. All this spec honestly owns is "the homepage loaded, titled
     * as one of our two editions, with a hero".
     */
    const canonical = await page
      .locator('link[rel=canonical]')
      .first()
      .getAttribute('href', { timeout: 5000 })
      .catch(() => null)
    // A relative canonical must not throw — `new URL('/')` with no base is a TypeError, which would
    // crash the runner instead of failing an assertion.
    const declared = canonical
      ? (() => { try { return new URL(canonical, page.url()).hostname.replace(/^www\./, '') } catch { return null } })()
      : null
    // `expect(...).toContain` does not narrow, so assert on a local the compiler can follow.
    if (declared !== 'eno.vn' && declared !== 'eno.forum') {
      throw new Error(`page declared canonical host ${declared ?? '(none)'}, expected eno.vn or eno.forum`)
    }
    /**
     * ✅ AND ON A PRODUCTION HOST THE EXPECTATION IS INDEPENDENT OF THE PAGE. This is the half the
     * canonical alone cannot supply, and all four reviewers asked for it twice: a services bundle
     * misrouted onto eno.vn declares eno.forum and would otherwise agree with itself all the way
     * through. The request host is the one fact the page does not get to author, so when we are
     * pointed at an edition's own domain, the bundle it serves must be THAT edition's.
     * ⚠️ THE EXCEPTION IS DELIBERATE AND NARROW. A preview or staging host is not an edition
     * domain and cannot be held to one, which is the failure that started this whole rewrite; those
     * targets keep the weaker "one of our two editions" check above and nothing more.
     */
    /**
     * ⛔ THE TARGET IS THE CONFIGURED baseURL, NOT `page.url()` — A REDIRECT MUST NOT MOVE THE
     * GOALPOST. `beforeEach` does `goto('/')`, so by the time we read `page.url()` a 301 has already
     * rewritten it: point the suite at eno.vn, let eno.vn redirect to eno.forum, and host, canonical
     * and title would all agree on eno.forum while a buyer who typed the licensed marketplace domain
     * lands on the visa/itinerary edition. `baseURL` comes from playwright.config.ts (E2E_BASE) and
     * the page cannot touch it. No `?? page.url()` fallback: that quietly restores the very hole
     * this closes, and the config already throws when E2E_BASE is unset, so a missing baseURL is a
     * broken harness and must say so rather than silently weaken the assertion.
     */
    if (!baseURL) throw new Error('no baseURL — the edition assertion below cannot be trusted without one')
    const host = new URL(baseURL).hostname.replace(/^www\./, '')
    if (host === 'eno.vn' || host === 'eno.forum') {
      expect(declared, `${host} must declare itself as ${host}`).toBe(host)
      /**
       * ⛔ AND THE CANONICAL IS NOT PROOF OF THE EDITION, WHICH IS WHY THIS SECOND CHECK EXISTS.
       * A canonical is baked from NEXT_PUBLIC_APP_URL, so a SERVICES container misrouted behind
       * eno.vn but built with the marketplace's APP_URL declares eno.vn and satisfies the line
       * above. Three reviewers made that point across three rounds and they are right: the env var
       * is not the edition flag. `/itinerary` is, and it is guest-visible — measured today, 404 on
       * eno.vn and 200 on eno.forum. This asks the deployment which BUNDLE it is running, which is
       * the only thing the page cannot lie about.
       * ⚠️ `/visa` IS NOT A DISCRIMINATOR — it 404s on BOTH editions (the visa desk lives under
       * other routes, and eno.vn deliberately keeps the partner visa slot). Do not swap it in.
       */
      /**
       * ⚠️ FOLLOW REDIRECTS ON THIS PROBE — `maxRedirects: 0` MADE IT WRONG ON A REAL TARGET.
       * Measured: https://www.eno.vn/itinerary answers 308 to the apex, so a suite pointed at the
       * www host failed the 404 expectation on a perfectly healthy deployment. Following is also
       * the STRICTER reading, not a relaxation: if eno.vn ever redirected to the services edition,
       * this lands on its 200 and fails, which is precisely the misroute we are hunting.
       */
      /**
       * ⚠️ AND WHERE THE BROWSER ACTUALLY LANDED, because the probe below asks the CONFIGURED base
       * — so a `/` that redirects eno.vn onto a services deployment would leave the browser on the
       * wrong edition while eno.vn's own /itinerary still answers 404 and every other assertion
       * passes. Comparing www-stripped hosts keeps the legitimate www-to-apex normalization legal.
       */
      expect(new URL(page.url()).hostname.replace(/^www\./, ''), 'navigation left the edition domain')
        .toBe(host)
      // Cache-busted: a 404 cached at the edge would outlive a wrong-edition swap. See visa.spec.ts.
      const itinerary = await page.request.get(`/itinerary?e2e=${Date.now()}`, { failOnStatusCode: false })
      /**
       * ⚠️ THE STATUS IS THE WHOLE SIGNAL, AND THAT IS SAFE BECAUSE `itinerary` IS NOW A RESERVED
       * HANDLE — see the longer note in e2e/guest/visa.spec.ts. Before that, a seller holding the
       * word made eno.vn answer 200 here and this line reported a wrong-edition deploy over a
       * username; guarding it by grepping the body was worse, because the squatter controls the
       * body. `handle-format.ts` reserves every root page route now.
       */
      expect(
        itinerary.status(),
        `${host} served /itinerary ${itinerary.status()} — wrong edition bundle`,
      ).toBe(host === 'eno.forum' ? 200 : 404)
    }
    await expect(page).toHaveTitle(new RegExp(declared.replace(/\./g, '\\.'), 'i'))
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
  })

  test('shows the search box and primary CTAs', async ({ page }) => {
    // ⚠️ THE SEARCH BOX IS THE HEADER'S NOW (owner, 2026-08-03: "move main searchbar to top navbar").
    // The hero bar that carried `hero.searchPlaceholder` ("Search motorbikes, apartments…") was
    // deleted, so that string is no longer on any page — matching it here failed against a homepage
    // that was working perfectly. `:visible` + .first() because the header renders a mobile and a
    // desktop input and BOTH are in the DOM; a bare locator trips Playwright's strict mode.
    await expect(page.locator('input[placeholder*="Search eno"]:visible').first()).toBeVisible()
    // Post + Sign-in routes are wired; on desktop they're in the header, on mobile the bottom
    // nav. Assert a VISIBLE Post affordance (viewport-agnostic) and that a Sign-in link exists.
    await expect(page.locator('a[href="/post"]:visible').first()).toBeVisible()
    await expect(page.locator('a[href="/signin"]').first()).toBeAttached()
  })

  test('renders category navigation', async ({ page }) => {
    // Since E-TILES (2026-09-29) the tiles are crawlable LINKS (a plain click still filters in place),
    // scoped to the rail so the footer's Explore links cannot satisfy it. "Property" was renamed Rentals.
    // Pets is a retired shelf (second-hand focus, 2026-10-03): never a tile. Vehicles was one too until 2026-10-17,
    // when the owner brought it back for a person's motorbike for sale. Substring match, so an extra or reordered
    // query param cannot hide it.
    const rail = page.getByRole('group', { name: /^Categories$/ })
    await expect(rail.getByRole('link', { name: /Electronics/ }).first()).toBeVisible()
    await expect(rail.getByRole('link', { name: /Rentals/ }).first()).toBeVisible()
    await expect(rail.locator('a[href*="category=pets"], a[href*="/c/pets"]')).toHaveCount(0)
  })

  test('shows home rails', async ({ page }) => {
    // ⚠️ The feed's <h2> is always rendered (visible on the undirected home, sr-only once
    // directed), so heading-only assertions passed with EVERY rail removed — proven by deleting
    // them and watching this test stay green. A rail is its CARDS; assert those.
    // Since E-SORT (2026-09-29) that heading names the sort: "Recommended" in the default
    // (Relevance) order, "Latest listings" under Newest.
    const trending = page.getByRole('heading', { name: /Trending now/i })
    const latest = page.getByRole('heading', { name: /Recommended|Latest listings/i })
    await expect(trending.or(latest).first()).toBeVisible()
    await expect(page.getByRole('button', { name: 'Save listing' }).first()).toBeVisible()
  })

  test("the footer's link groups: never `hidden` (crawlers count them); a phone collapses them by CSS and a tap opens one", async ({ page }) => {
    /**
     * ⛔ 2026-11-25, Seobility crawl 7: it skipped every footer link under `hidden` / until-found, so /help sat at click depth 3.
     * ui/disclosure `collapse="below-sm"` keeps the panels free of `hidden`; globals.css collapses a closed one below 40rem.
     */
    const panels = page.locator('#app-footer [data-slot="disclosure-panel"]')
    expect(await panels.count()).toBeGreaterThan(0)
    expect(await panels.evaluateAll((els) => els.filter((el) => el.hasAttribute('hidden')).length)).toBe(0)
    const display = () => panels.evaluateAll((els) => els.map((el) => getComputedStyle(el).display))
    if ((page.viewportSize()?.width ?? 1280) < 640) {
      expect((await display()).every((d) => d === 'none')).toBe(true)
      const first = page.locator('#app-footer [data-slot="disclosure-header"] button').first()
      await first.scrollIntoViewIfNeeded()
      // A tap before hydration does nothing (no handler yet): tap again until it opens.
      await expect(async () => {
        if ((await first.getAttribute('aria-expanded')) !== 'true') await first.click()
        await expect(first).toHaveAttribute('aria-expanded', 'true', { timeout: 1000 })
      }).toPass({ timeout: 15_000 })
      await expect(panels.first()).toBeVisible()
      expect((await display()).slice(1).every((d) => d === 'none')).toBe(true)
    } else {
      expect((await display()).every((d) => d !== 'none')).toBe(true)
    }
  })

  test('the partner band holds still on a phone, drifts on desktop', async ({ page }) => {
    /**
     * ⛔ ON A PHONE THE BAND HOLDS STILL (owner, 2026-11-14: "8 still band"; partner-strip.tsx). Below `sm` the band is the
     * Partners LANE among the home page's phone lanes (owner-approved 2026-11-14, cook r04 home-b) and never loops: no
     * `data-loop`, no Pause toggle, no edge fade; it starts at its first partner on the 12px text edge (the viewport bleeds to
     * the screen edge, the track pads back by 12) and scrolls by hand. From `sm` up the band under the header still drifts with its Pause toggle, and the hidden feed
     * copy fetches nothing (its logos stay lazy). ⚠️ scrollLeft 0 is a FRESH load's: the still row keeps a hand scroll on
     * purpose. Branches on the project's viewport: guest-mobile (Pixel 5, 393 px) and guest-desktop (1280 px).
     */
    if ((page.viewportSize()?.width ?? 1280) < 640) {
      const band = page.locator('[data-partner-band]:visible')
      await band.scrollIntoViewIfNeeded()
      await expect(band).toBeVisible()
      // Hydrated: once the still row is on screen its logos are PRELOADED, and the <img>s stay lazy (2026-11-25, partner-strip.tsx:
      // flipping twenty `loading` attributes after hydration cost ~5 ms each at 4× CPU). So nothing below reads the server's row alone.
      // Matched on the <img>'s own srcset: a srcset preload carries no href (React drops it), and its files are the srcset's.
      const firstSet = await band.locator('img').first().getAttribute('srcset')
      expect(firstSet).toBeTruthy()
      await expect.poll(() => page.evaluate((set) => [...document.querySelectorAll('link[rel="preload"][as="image"]:not([media])')]
        .some((l) => l.getAttribute('imagesrcset') === set), firstSet!), { timeout: 15_000 }).toBe(true)
      await expect(band.locator('img').first()).toHaveAttribute('loading', 'lazy')
      await expect(band.locator('.partner-strip-track')).not.toHaveAttribute('data-loop')
      await expect(band.locator('.partner-strip-pause')).toHaveCount(0)
      const viewport = band.locator('.partner-strip-viewport')
      const read = () => viewport.evaluate((el) => {
        const cs = getComputedStyle(el)
        return {
          mask: cs.getPropertyValue('mask-image'),
          webkitMask: cs.getPropertyValue('-webkit-mask-image'),
          overflowX: cs.overflowX,
          scrollLeft: el.scrollLeft,
          left: el.getBoundingClientRect().left,
          first: el.querySelector('.partner-strip-item')!.getBoundingClientRect().left,
        }
      })
      const start = await read()
      expect(start).toMatchObject({ mask: 'none', webkitMask: 'none', overflowX: 'auto', scrollLeft: 0 })
      expect(Math.abs(start.first - start.left - 12), 'starts at the first partner, on the 12px text edge').toBeLessThanOrEqual(0.5)
      expect(Math.abs(start.left), 'the lane bleeds to the screen edge').toBeLessThanOrEqual(0.5)
      await page.waitForTimeout(1500)
      expect(Math.abs((await read()).first - start.first), 'the band does not move').toBeLessThanOrEqual(0.5)
      const end = await viewport.evaluate((el) => {
        el.scrollLeft = el.scrollWidth
        const links = el.querySelectorAll('a.partner-strip-link')
        return { last: links[links.length - 1].getBoundingClientRect().right, right: el.getBoundingClientRect().right }
      })
      expect(end.last, 'the last partner is reachable by hand').toBeLessThanOrEqual(end.right + 1)
    } else {
      const track = page.locator('section.partner-strip:not([data-partner-band]) .partner-strip-track')
      // It closes the page since 2026-12-23 (hub question 66), and wakes as the reader nears it.
      await track.scrollIntoViewIfNeeded()
      await expect(track).toHaveAttribute('data-loop', '', { timeout: 15_000 })
      expect(await track.evaluate((el) => getComputedStyle(el).animationName)).toBe('partner-strip-scroll')
      await expect(page.locator('.partner-strip-pause')).toBeVisible()
      const feed = await page.locator('[data-partner-band] img').evaluateAll((imgs) => imgs.map((img) => img.getAttribute('loading')))
      expect(feed.length, 'the feed copy is in the DOM at every width').toBeGreaterThan(0)
      expect(feed.every((loading) => loading === 'lazy'), "desktop's hidden feed copy stays lazy").toBe(true)
    }
  })

  test('content images decode (no broken cards)', async ({ page }) => {
    // Wait for a card to render, then measure the largest VISIBLE image — a broken image
    // reports naturalWidth === 0 even though the <img> exists.
    await expect(page.getByRole('button', { name: 'Save listing' }).first()).toBeVisible()
    const naturalWidth = await page.evaluate(() => {
      const vis = [...document.querySelectorAll('img')].filter((i) => { const r = i.getBoundingClientRect(); return r.width > 60 && r.height > 60 })
      if (!vis.length) return -1
      const big = vis.reduce((a, b) => { const ar = a.getBoundingClientRect(), br = b.getBoundingClientRect(); return br.width * br.height > ar.width * ar.height ? b : a })
      return big.naturalWidth
    })
    expect(naturalWidth, 'largest visible image should have decoded').toBeGreaterThan(0)
  })
})
