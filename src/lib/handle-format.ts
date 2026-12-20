/**
 * ⛔ RELATIVE, NOT THE `@/` ALIAS — and the difference is a dev server that will not boot. This
 * module is pulled in by `next.config.ts` (through `root-segments.ts`), which Next transpiles with
 * its own loader BEFORE the tsconfig path aliases exist, so `@/lib/phone-guides` throws
 * MODULE_NOT_FOUND at config-compile time. ⚠️ tsc and eslint both pass on the alias, so nothing
 * catches this except actually starting the app. Note the neighbouring `./fold` import, which is
 * relative for exactly the same reason.
 */
import { PHONE_GUIDE_PATHS } from './phone-guides'
import { EXPAT_GUIDE_SLUGS, MARKETPLACE_GUIDE_SLUGS } from './expat-guides'
import { fold } from './fold'
import { RENT_TOOL_SLUGS } from './rent-tools/registry'

// Pure @handle rules — client-safe (no db / server-only), shared by the server lib
// (src/lib/handle.ts), the editor UI, the /@name route, and unit tests.

/** Canonical form: starts with a letter, then letters/digits/underscore, 3–30 chars. */
/**
 * ⛔ HYPHEN IS ALLOWED BECAUSE A HANDLE IS NOW ALSO A HOSTNAME. Owner, 2026-08-30: a shop's handle
 * answers as `<handle>.eno.vn`. RFC 1123 permits letters, digits and HYPHEN in a host label and
 * forbids UNDERSCORE, while this grammar was the exact inverse — so `slugifyHandle` turning every
 * space into `_` meant a shop called "Bob's Store" auto-claimed `bob_s_store` and could never have
 * a subdomain. That is not an edge case: it is every multi-word shop name on the marketplace.
 *
 * ⚠️ ADDITIVE IN PRACTICE, AND MEASURED RATHER THAN ASSERTED. `_` stays legal, so every handle
 * claimed before today keeps working exactly as it did — with one caveat a reviewer was right to
 * raise: the end-anchor below means a handle ENDING in `_` (`hoa_`), legal under the old grammar
 * and reachable by typing rather than by slugify, would now fail validation. Checked against
 * production on 2026-08-30: 12 handles exist and 0 of them fail the new regex. If that ever stops
 * being true the fix is a migration, not a loosening of the anchor — a trailing separator cannot
 * be a host label.
 * The rest of the guarantee is unchanged — `sdc_store` is still `sdc_store` and still resolves at
 * `eno.vn/sdc_store`. Its SUBDOMAIN drops the underscores (`sdcstore.eno.vn`, owner 2026-09-28,
 * `storefrontSubdomainLabel` in storefront-host.ts); the handle itself is never rewritten, since that
 * would break links people have shared and free names for squatters. Only NEW auto-claims take the
 * hyphen, and `claimHandle` refuses a name whose underscore-free form another handle already has.
 *
 * ⛔ THE END ANCHOR IS PART OF THE GRAMMAR, NOT LEFT TO `slugifyHandle`. The first version was
 * `[a-z][a-z0-9_-]{2,29}` and its own comment claimed the ends were alphanumeric; three reviewers
 * pointed out that `bob-` matches it. Auto-claimed handles were safe because slugify strips a
 * trailing separator — but a handle TYPED into the handle editor or POSTed to /api/handle is
 * validated by this regex alone, and `bob-` is a legal handle and an illegal host label. So the
 * shape is spelled out here: a leading letter, a trailing alphanumeric, 3–30 characters.
 */
export const HANDLE_RE = /^[a-z][a-z0-9_-]{1,28}[a-z0-9]$/

// Names that must never be claimable: every top-level route (so /@x can't shadow or
// impersonate an app page) + platform-identity words an impersonator would want.
// Keep lowercase. Route additions should be mirrored here.
const RESERVED = new Set([
  // app routes
  'about', 'account', 'account-deletion', 'admin', 'advertising-policy', 'api', 'appeal', 'auth', 'brands', 'c', 'dashboard',
  'developers', 'dispute', 'disputes', 'guide', 'help', 'listings', 'listing-images', 'messages', 'onboard', 'post', 'privacy',
  'prohibited', 'regulations', 'reports', 'returns', 'safety', 'saved', 'search', 'sellers',
  'register', 'signin', 'signup', 'sitemap', 'sitemaps', 'teachers', 'terms', 'trust',
  // Language folders (src/lib/lang-pinned.ts, 2026-12-02): `eno.vn/<code>` is a language's home page once its folder is live.
  // Only a three-letter code is handle-shaped (the rest are two letters or carry a hyphen); none was held on 2026-12-02.
  'fil',
  // teacher.eno.vn is the teacher sign-up form (2026-09-30); a seller holding `teacher` would own that host.
  'teacher',
  // ucp.eno.vn is "eno for business" (2026-12-09, src/lib/ucp-host.ts); eno.vn/ucp 308s there.
  'ucp',
  // /oauth/authorize is "Sign in with eno" (2026-11-13): a shop holding `oauth` would sit beside the consent screen.
  'oauth',
  // The MCP servers live at /api/mcp and /api/mcp/search; `/mcp` is the address an assistant or a person guesses first,
  // and a shop holding it would answer there instead (plan review, 2026-11-13).
  'mcp',
  // /sandbox serves the API sandbox page (2026-11-19, ora.ai checks /sandbox and /docs/sandbox): a shop holding it would sit there.
  'sandbox',
  // /schools is the teacher-ranked school directory and schools.eno.vn its name (2026-10-04): a seller
  // holding `schools` would own both. `school` too, so the singular cannot pose as the directory.
  'schools', 'school',
  // eno Classroom (2026-10-25): classroom.<base> is its address (src/lib/classroom/host.ts) and /classroom its pages.
  'classroom', 'classrooms',
  // The voice concierge's window page (2026-10-27).
  'concierge',
  // mta-sts.eno.vn serves the mail policy (2026-11-26, infra/cloudflare/eno-mta-sts.js): a shop holding `mta-sts` would own that host's
  // name and never be reachable there. Separator-free, so it covers mta-sts and mta_sts too.
  'mtasts',
  // /teach-in-vietnam is the teacher guide library (2026-10-10). Separator-free, so one entry also
  // covers teach-in-vietnam, teach_in_vietnam and teachinvietnam (isReservedHandle folds `-`/`_`).
  'teachinvietnam',
  // /guides and /huong-dan are the general guide library (2026-11-04, src/lib/guides).
  'guides', 'huongdan',
  // /gia/<slug> and /price/<slug> are the model price pages (2026-11-17, src/lib/model-pages.ts), and since 2026-11-27 /gia
  // and /price are their hubs. Pinned by name in handle-format.test.ts too (from before the hubs, when neither segment had a
  // page of its own and the route-tree test could not see them).
  'gia', 'price',
  // ⚠️ `docs` IS NOT AN app ROUTE — IT IS A REWRITE, WHICH IS EXACTLY WHY IT IS EASY TO MISS.
  // next.config.ts rewrites /docs -> /developers in `afterFiles`, which Next resolves BEFORE
  // dynamic routes, so it outranks src/app/[lang]/[handle]. A seller holding `docs` would have a
  // permanently unreachable storefront. If this list is ever regenerated from `src/app/*`
  // directories, a rewrite-only path is precisely what such a generator would drop — keep it.
  'docs',
  // ⚠️ SURFACED BY THE INVARIANT TEST, NOT BY REVIEW — it was already unsafe before /docs existed.
  // next.config.ts 307s /travel -> /vietnam-evisa on the SERVICES edition. Edition-gated and only
  // a 307, so milder than the cases above, but the shape is identical: config resolves before
  // dynamic routes, so a seller holding `travel` on eno.forum would have an unreachable
  // storefront. Unclaimed when reserved (measured 2026-08-24: eno.vn/travel 404).
  'travel',
  /**
   * ⛔ ROOT-LEVEL PAGE ROUTES — TWELVE OF THEM WERE CLAIMABLE, AND THE INVARIANT ABOVE COULD NOT SEE
   * THEM. That test reads next.config.ts, so it guarded rewrites and redirects while every real
   * `src/app/<seg>/page.tsx` sat unprotected: a static route always beats `src/app/[lang]/[handle]`, so a
   * seller holding any of these gets a storefront that resolves to somebody else's page for ever,
   * with nothing in the product telling them why. `handle-format.test.ts` now reads `src/app` too,
   * so adding a root page without reserving its name fails there instead of in production.
   * ⚠️ MEASURED BEFORE RESERVING (2026-09-07): none of the twelve was held — 14 handles exist in
   * total. Reserving a name somebody already owns would break their storefront, so re-run that
   * check before adding to this block.
   * ⚠️ THE SEO LANDING SLUGS ARE HERE FOR THE SAME REASON as the app pages: they are ordinary root
   * routes. ⛔ AND THEY MUST BE SPELLED EXACTLY, because the `-`/`_` fold runs in the direction
   * OPPOSITE to the one an earlier version of this note claimed. `validateHandle` is
   * `RESERVED.has(h) || RESERVED.has(h.replace(/[-_]/g, ''))`: it strips separators from the
   * ATTEMPT and looks that up, so an unhyphenated entry like `about` also catches `ab-out`, but a
   * hyphenated entry catches only itself. Measured 2026-09-07: `vietnam-evisa` → reserved,
   * `vietnamevisa` → claimable. That is fine for SHADOWING, which is all this block is for — only
   * the exact slug is a route — but do not assume one entry covers every spelling here. If these
   * ever need impersonation cover too, add the folded forms explicitly.
   */
  // ⚠️ `app` IS THE QR REDIRECT SHIPPED 2026-09-16 (src/app/app/route.ts) and it was claimable until
  // handle-format.test.ts caught it — the test reads the route tree, which is exactly why it exists.
  // A member holding @app would have shadowed the one URL the download QR encodes.
  'app',
  // NLWeb's POST /ask (src/app/ask/route.ts, 2026-11-16): a root route like `app`. Unclaimed when reserved (measured
  // 2026-11-16: eno.vn/ask 404 for GET and POST).
  'ask',
  // The crawl directory (src/app/[lang]/all-listings, 2026-11-29: plain links to every listing for link-following crawlers
  // like Exa's). Measured before reserving (read-only, prod, 2026-11-29): 0 handles fold to `alllistings`.
  'all-listings',
  // /how-we-make-guides (src/app/[lang]/how-we-make-guides, 2026-12-21: how the guides are made and who approves them). Separator-free,
  // so it covers every spelling. Measured before reserving (read-only, prod, 2026-12-21): 0 handles fold to `howwemakeguides`.
  'howwemakeguides',
  // ⚠️ `rentals` IS THE AVAILABILITY-CHECK PAGE (src/app/[lang]/rentals/check, 2026-09-25). Only the
  // nested /rentals/check is a route, but a member holding @rentals would own /rentals itself and
  // read as the rentals section of the site. The route-tree test cannot see it (`rentals/` has no
  // page of its own), so handle-format.test.ts pins it by name. MEASURED BEFORE RESERVING (read-only,
  // prod, 2026-09-25): 0 of 24 handles fold to `rentals` or start with `rental`.
  'rentals',
  'first-month-in-vietnam', 'forum', 'housing-vietnam-expats', 'iphone-18-vietnam',
  // The rent-index data page (2026-09-27). Its CSV sibling needs no entry: a handle cannot contain a dot.
  'hcmc-rent-index',
  // The HCMC Teacher Cost & Pay Index built on it (D1, 2026-10-21) — the same two reasons; its editions live under it.
  // Unclaimed when reserved (measured 2026-10-21: eno.vn/hcmc-teacher-cost-pay-index 404).
  'hcmc-teacher-cost-pay-index',
  // The four rent tools (2026-11-23), read from their registry like the guides below, so a fifth reserves itself.
  // Checked before reserving (prod, read-only, 2026-11-23): no live handle uses any of the four slugs (0 rows).
  ...RENT_TOOL_SLUGS,
  // The tools hub and the generated tools under it (2026-11-23, src/lib/tools/registry.ts). Checked against prod before
  // reserving (2026-11-23, read-only: `select count(*) from "Handle" where translate(lower(handle), '-_', '') = 'tools'` → 0),
  // so no shop loses its page to the hub.
  'tools',
  // ⚠️ THE PER-MODEL LANDING PAGES, ADDED 2026-09-19. A member holding @iphone-18-pro-vietnam
  // would shadow the route entirely — /[handle] renders the storefront in place, so the SEO page
  // simply stops existing with no error anywhere.
  'iphone-18-pro-vietnam', 'iphone-18-pro-max-vietnam', 'iphone-duo-vietnam', 'itinerary',
  /**
   * ⚠️ THE PHONE-GUIDE CLUSTER, READ FROM ITS OWN REGISTRY rather than retyped. Sixteen slugs is
   * sixteen chances to mistype one, and a mistyped reservation fails SILENTLY — the route keeps
   * working until the day a member claims the handle, and then `/[handle]` renders their storefront
   * in place of the article with no error anywhere.
   */
  ...PHONE_GUIDE_PATHS,
  /**
   * ⛔ FROM THE REGISTRY, NOT HAND-COPIED. `furnishing-a-home-in-vietnam` and
   * `selling-up-before-you-leave-vietnam` used to be typed into the literal above; when seven more
   * guides landed on 2026-09-23 nobody updated it and handle-format.test.ts failed on the first
   * new slug. Reading the registry means adding a guide reserves its handle in the same edit —
   * the same reason PHONE_GUIDE_PATHS is spread rather than transcribed.
   */
  ...MARKETPLACE_GUIDE_SLUGS,
  ...EXPAT_GUIDE_SLUGS,
  'jobs-vietnam-expats', 'motorbikes-for-sale-vietnam', 'moving-sales-vietnam',
  'google-favorites', 'moving-to-vietnam', 'partners', 'services-for-expats-vietnam', 'unsubscribe',
  'vietnam-evisa', 'wholesale-green-coffee-vietnam',
  // The green-coffee price list (2026-11-30). Unclaimed when reserved (measured 2026-11-30: eno.vn/robusta-coffee-price-vietnam
  // and /robustacoffeepricevietnam both 404).
  'robusta-coffee-price-vietnam',
  // platform identity / staff impersonation
  'eno', 'enovn', 'eno_vn', 'official', 'support', 'moderator', 'mod', 'staff',
  'team', 'security', 'verify', 'verified', 'system', 'notifications', 'billing',
  'payment', 'payments', 'root', 'www', 'mail', 'info', 'contact', 'login', 'logout',
  'settings', 'user', 'null', 'undefined', 'anonymous',
  // ⚠️ RETIRED HANDLE THAT IS NOW A PERMANENT REDIRECT. The e-Visa desk was @eno_vietnam until it
  // was renamed to @eno_visa (2026-07-23); next.config.ts now 308s the old path to the new one so
  // the indexed URL moves instead of 404ing. That redirect runs BEFORE routing, so if anyone were
  // allowed to register `eno_vietnam` their storefront would be permanently unreachable — and
  // because a 308 is cached by the browser, removing the rule later would not repair it for anyone
  // who had already followed it. Reserving the name is the only way to make the redirect safe.
  'eno_vietnam',
])

export function isReservedHandle(h: string): boolean {
  /**
   * ⛔ SEPARATORS ARE STRIPPED BEFORE THE CHECK, AND THAT CLOSED A PHISHING HOLE THE HYPHEN OPENED.
   * A reviewer found it: the moment `-` became legal AND handles became hostnames, `sign-in` was
   * claimable and `sign-in.eno.vn` is a credible sign-in page on a product whose whole auth flow is
   * passwordless links. `signin` was reserved; `sign-in` was not, because the set is compared by
   * exact string. Folding `-` and `_` out first means one entry in RESERVED covers every spelling
   * of it — `sign-in`, `sign_in`, `s-i-g-n-i-n` — instead of the list needing a row per variant.
   * ⚠️ IT DOES NOT CATCH COMPOUNDS like `eno-support`, and no character rule would; that is what
   * the brand check in storefront.ts and human moderation are for. What this closes is the exact
   * class the grammar change created: an existing reserved word re-spelled with a separator.
   */
  return RESERVED.has(h) || RESERVED.has(h.replace(/[-_]/g, ''))
}

/** Validate an already-lowercased candidate. Returns an error code or null when OK. */
export function validateHandle(h: string): 'invalid' | 'reserved' | null {
  if (!HANDLE_RE.test(h)) return 'invalid'
  if (isReservedHandle(h)) return 'reserved'
  return null
}

/** "Nguyễn Văn Ánh" → "nguyen_van_anh", "Apple Store" → "apple_store".
 *  Diacritics fold to ASCII; anything non-alphanumeric collapses to single "_".
 *  Guarantees a VALID base (letter-first, ≥3 chars) — pads/prefixes when the
 *  source name can't supply one (e.g. an all-digit or all-emoji name). */
export function slugifyHandle(name: string | null | undefined): string {
  /**
   * ⚠️ HYPHEN, NOT UNDERSCORE, AND THAT ONE CHARACTER IS WHY A NEW SHOP GETS A SUBDOMAIN. This
   * produced `_` for every run of punctuation, so "Bob's Store" became `bob_s_store` — a perfectly
   * good handle and an impossible hostname. See HANDLE_RE above.
   * ⚠️ TRAILING SEPARATORS ARE STRIPPED AFTER the 30-char cut as well as before it, because the
   * slice can leave one at the end; `bob-` matches HANDLE_RE and is not a legal host label.
   */
  let s = fold(String(name || ''))
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .replace(/-{2,}/g, '-')
    .slice(0, 30)
    .replace(/-+$/, '')
  if (!/^[a-z]/.test(s)) s = `u${s}`.slice(0, 30).replace(/-+$/, '')
  while (s.length < 3) s += String(Math.floor(Math.random() * 10))
  return s
}
