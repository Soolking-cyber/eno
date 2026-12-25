#!/usr/bin/env bun
/**
 * ICON GENERATOR — official Solar v2 in, two weights per name out.
 *
 * Run from the project root:  `bun run icons`
 * Output:                     public/icons/rest/<slug>.svg        (category tiles, Outline)
 *                             public/icons/selected/<slug>.svg    (category tiles, Bold)
 *                             public/icons/ui/rest/<name>.svg     (UI glyphs, Outline)
 *                             public/icons/ui/selected/<name>.svg (UI glyphs, Bold)
 *
 * ── WHY THIS REPLACED gen-category-icons.mjs ─────────────────────────────────────────────────
 * The previous generator built the SELECTED state by hand: it took the Line Duotone glyph,
 * stripped the opacity that encodes the second tone, then drew the same paths twice — a tint
 * "body" layer under an ink layer — and painted the body with `--brand-100` from a stylesheet.
 * That machinery existed only because a line glyph has no filled form to switch to.
 *
 * It never shipped. Filling an OPEN path implicitly closes it, so paths that only read as an edge
 * turned into solid wedges: `food-drink`'s toque took a white trapezoid through its crown and
 * `property`'s side wings tinted a diagonal sliver. Both are the "half-filled glyph" that
 * docs/icon-language.md forbids outright, so the tint rule was never added to globals.css and the
 * selected artwork sat inert behind a ⛔ comment. `fillExclude` was the mitigation — a per-glyph
 * list of children to keep out of the tint, each pinned to a geometry prefix so a Solar reorder
 * would fail the build rather than tint the wrong path.
 *
 * ⚠️ ALL OF THAT IS DELETED, AND NOTHING REPLACES IT, BECAUSE SOLAR ALREADY DRAWS BOTH WEIGHTS.
 * Owner, 2026-08-12: *"with solar iconpack you can use bold and outline versions from official
 * source no need coloring individually"*. Bold is not a filled version of the line — it is a
 * separately drawn glyph — so there is no open path to close, no wedge, no exclusion list, no
 * tint layer and no CSS hook. The outline-idle / filled-active grammar the owner mandated on
 * 2026-08-07 now comes from the source instead of being reconstructed here.
 *
 * ── WHY NO RECOLOURING STEP ──────────────────────────────────────────────────────────────────
 * Measured across all 114 files this generator reads (57 names x 2 weights): every drawing
 * element is a `<path>` (one to seven of them, not one) on a `0 0 24 24` viewBox, painted
 * `fill="currentColor"`, with zero baked hex values, zero `opacity` carriers and zero stroke
 * paint. So the ink follows the element's own colour exactly like the lucide glyph it replaces,
 * and this script rewrites no colour at all.
 * It strips Solar's own `class="solar solar-<name>-<style>"` (ours should not carry it) and the
 * root `stroke-width`, which is inert on a shape that has no stroke.
 *
 * ── SOURCE ───────────────────────────────────────────────────────────────────────────────────
 * `@solar-icons/static`, a devDependency — the framework-agnostic distribution documented at
 * https://solar-icons.vercel.app/docs/v2/packages/static. 1,246 icons in six styles; we read two.
 * Icons are CC BY 4.0, the packaging MIT; public/icons/NOTICE.md carries the attribution.
 *
 * ⚠️ A WRONG GLYPH IS A PRODUCT BUG, NOT A STYLE NIT — a shopper who cannot find Vehicles does
 * not file a ticket, they leave. So the maps below are literal tables rather than a fuzzy name
 * search at build time: a search that silently resolves `travel` to a paper aeroplane is worse
 * than no artwork. `why` is not decoration either — rows marked ⚠️ are the ones where Solar has
 * no 1:1 equivalent, and those are exactly the rows a reviewer should argue with.
 */
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { BARE_MARKS, LUCIDE_TO_SOLAR } from './lucide-solar-map.mjs'
import { CRITICAL_GLYPHS } from './critical-icons.mjs'

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const SRC = join(ROOT, 'node_modules/@solar-icons/static/dist/icons')
const OUT = join(ROOT, 'public/icons')

const fail = (msg) => {
  console.error('\n✗ ' + msg + '\n')
  process.exit(1)
}

/**
 * CATEGORY TILES — the 15 taxonomy categories in TAXONOMY order, then the two tiles that are not
 * categories. The mapping and its rationales carry over unchanged from gen-category-icons.mjs;
 * only the STYLE this generator reads has changed, so a row argued over once stays settled.
 */
const CATEGORIES = [
  { slug: 'vehicles', icon: 'scooter', lucide: 'CarFront',
    why: '⚠️ SOLAR HAS NO CAR — the nearest are bus, garage, wheel-angle and traffic. `scooter` is ' +
         'a motorbike, which is not a compromise: "xe máy" is the single most posted item in ' +
         'Vietnam and category-icons.tsx already carries bespoke motorbike artwork.' },
  { slug: 'rentals', icon: 'key', lucide: 'KeyRound', why: 'Same idea as lucide KeyRound — a key.' },
  { slug: 'property', icon: 'buildings-2', lucide: 'Building2',
    why: 'Same idea as lucide Building2. Chosen over `home`/`home-angle`, whose pentagon reads as ' +
         'a generic "home" button rather than as property. ⚠️ Its side wings were the reason the ' +
         'old tint layer produced a diagonal sliver; Bold draws them solid, so the row is clean now.' },
  { slug: 'moving-sale', icon: 'box', lucide: 'PackageOpen',
    why: 'A packing box. Solar has no OPEN box; `box` and `box-minimalistic` are the closed and ' +
         'wireframe cubes. (The old note preferred `box` because it kept its lid seam once the ' +
         'duotone opacity was stripped — that reason is gone with the duotone, but the glyph stands.)' },
  { slug: 'furniture-appliances', icon: 'sofa', lucide: 'Sofa', why: 'Same idea as lucide Sofa.' },
  { slug: 'electronics', icon: 'smartphone', lucide: 'Smartphone',
    why: 'Same idea as lucide Smartphone. `devices` was the alternative and is two unlabelled ' +
         'rounded rectangles — it reads as a diagram, not as a phone.' },
  { slug: 'fashion-beauty', icon: 't-shirt', lucide: 'Shirt', why: 'Same idea as lucide Shirt.' },
  { slug: 'baby-kids', icon: 'balloon', lucide: 'Baby',
    why: '⚠️ THE ONE REAL GAP, STILL UNRESOLVED. Solar contains no baby, stroller, pram, cot, ' +
         'pacifier, teddy or toy. The category is "Mẹ & Bé" and `balloon` is the most child-coded ' +
         'mark the set has. This row is the one to overrule: it wants a bespoke first-party glyph ' +
         '(the MotorbikeIcon precedent) or lucide Baby kept for this tile alone.' },
  { slug: 'books-stationery', icon: 'book-2', lucide: 'BookOpen',
    why: 'A closed book (2026-09-13, the new Books aisle). `book-2` over `notebook`, which reads as ' +
         'stationery alone, and over `book-bookmark`, whose ribbon disappears at 44px.' },
  { slug: 'sports', icon: 'running', lucide: 'Volleyball',
    why: 'A runner (2026-09-17, the new Sports aisle). `running` over `dumbbell`, which is the ' +
         'HOBBIES tile and would make the two aisles identical at 44px, and over `basketball`/' +
         '`tennis`/`football`, each of which names ONE sport in an aisle spanning running, ' +
         'swimming, gym, football and golf.' },
  { slug: 'hobbies-sports', icon: 'dumbbell', lucide: 'Dumbbell', why: 'Same idea as lucide Dumbbell.' },
  { slug: 'pets', icon: 'paw', lucide: 'PawPrint', why: 'Same idea as lucide PawPrint.' },
  { slug: 'jobs', icon: 'case', lucide: 'Briefcase',
    why: 'A briefcase. Solar names it `case`; `suitcase` is the travel one and is deliberately NOT ' +
         'used here (see tickets-travel).' },
  { slug: 'teachers', icon: 'square-academic-cap', lucide: 'GraduationCap',
    why: 'A mortarboard — the universal teacher/education mark, and the same idea as lucide GraduationCap ' +
         '(2026-09-30). Distinct from jobs (a briefcase), which the teachers tile sits beside.' },
  { slug: 'services', icon: 'settings', lucide: 'Wrench',
    why: '⚠️ SOLAR HAS NO WRENCH, spanner, screwdriver or toolbox. A cog is the conventional ' +
         'stand-in and the only inclusive option — `broom`, `paint-roller`, `sledgehammer` and ' +
         '`whisk` each name ONE trade in a category spanning cleaning, repair, tutoring and ' +
         'beauty. ⚠️ A cog also means "settings" in UI language, so this tile must never sit next ' +
         'to an account-settings control.' },
  { slug: 'community-events', icon: 'users-group-two-rounded', lucide: 'UsersRound',
    why: 'Two heads with shoulders. ⚠️ Its flanking figures are bare arcs, which is why the old ' +
         'tint layer turned them into crescents; Bold draws whole figures, so the defect is gone.' },
  { slug: 'tickets-travel', icon: 'ticket', lucide: 'Plane',
    why: '⚠️ EVERY SOLAR "PLANE" IS A PAPER PLANE — `plane`, `plane-2` and `plane-3` are the ' +
         'send/telegram dart, not an airliner, so a 1:1 swap for lucide Plane would put a "send ' +
         'message" mark on the travel tile. `ticket` is unmistakable and is the first word of the ' +
         'slug. `suitcase-lines` was dropped: at 44px it is the same rounded rectangle with a ' +
         'handle as `case` on the Jobs tile beside it.' },
  { slug: 'food-drink', icon: 'chef-hat-minimalistic', lucide: 'UtensilsCrossed',
    why: 'Solar has no crossed cutlery. A chef\'s hat covers both halves of "Ẩm thực" better than ' +
         '`plate` or `cup-hot`, each of which names one. ⚠️ The `-minimalistic` cut was chosen ' +
         'because plain `chef-hat` drew its band as a hollow stripe that the tint layer left ' +
         'half-filled. That constraint died with the tint layer, so plain `chef-hat` is now a ' +
         'live option — a deliberate art-direction call, not a silent swap.' },
  { slug: 'free', icon: 'gift', lucide: 'Gift',
    why: 'The `free` INTENT SHORTCUT — same idea as lucide Gift. ⚠️ This note used to end "there ' +
         'is no `wanted` tile in the app; the spec that asked for one described something that ' +
         'does not exist." It exists now (2026-08-16) and is drawn below, along with wholesale.' },
  { slug: 'wanted', icon: 'cart-large-minimalistic', lucide: 'PackageSearch',
    why: 'The `wanted` INTENT SHORTCUT — a poster looking to BUY. Solar has no "wanted" idea, and ' +
         'the two obvious readings both mislead: `magnifer` is the search field\'s glyph and would ' +
         'make the tile look like a second search entry point, while `bag`/`bag-smile` is what a ' +
         'SELLER hands over. An empty cart is the buyer\'s own object and the one that says "I am ' +
         'here to acquire something", which is precisely what this intent reverses.' },
  { slug: 'wholesale', icon: 'box', lucide: 'Boxes',
    why: 'The `wholesale` INTENT SHORTCUT — quantity, not a single item. `box` over ' +
         '`box-minimalistic` because the minimal cut loses the lid seam that reads as a SEALED ' +
         'carton at 24px, and a carton is the whole idea. ⚠️ Not `layers`/`widget`: both are ' +
         'already taken by the browse rail\'s "all" tile and the app\'s grid affordances.' },
  { slug: 'all', icon: 'layers', lucide: 'Layers',
    why: 'The browse rail\'s leading tile (data-cat="all"), which renders lucide Layers today. ' +
         'Kept 1:1 so the swap changes the artwork source and nothing else.' },
]

/**
 * UI GLYPHS — the app's chrome. Names on the left are ours and are what a call site asks for;
 * they stay stable if the Solar mapping is ever re-argued.
 *
 * ⚠️ Rows marked ⚠️ are where Solar has no exact equivalent and the owner's "pick the closest
 * looking one" applies. They are the rows to argue with.
 */
const UI = [
  { name: 'account', icon: 'user-circle' },
  { name: 'attach', icon: 'paperclip-rounded',
    why: '⚠️ NOT plain `paperclip`, AND NOT `paperclip-2` — those two are among the 55 Solar ' +
         'glyphs (measured) whose Outline and Bold are the SAME DRAWING, so a selected attach ' +
         'button would show no change at all. The IDENTICAL-PAIR check below fails the build on ' +
         'that now; this row is the one it caught.' },
  { name: 'back', icon: 'alt-arrow-left', why: 'The `alt-` cut is the chevron; bare `arrow-left` is a shafted arrow.' },
  { name: 'bell', icon: 'bell' },
  { name: 'calendar', icon: 'calendar' },
  { name: 'camera', icon: 'camera' },
  { name: 'chevron-down', icon: 'alt-arrow-down' },
  { name: 'close', icon: 'close-circle', why: '⚠️ Solar has no bare X — every close mark is enclosed. `close-square` is the alternative.' },
  { name: 'copy', icon: 'copy' },
  { name: 'edit', icon: 'pen-new-square' },
  { name: 'error', icon: 'danger-triangle', why: 'Reserved for faults. docs/icon-language.md: no mascot on a fault.' },
  { name: 'explore', icon: 'compass' },
  { name: 'filters', icon: 'filter' },
  { name: 'forward', icon: 'alt-arrow-right' },
  { name: 'gallery', icon: 'gallery' },
  { name: 'grid', icon: 'widget', why: 'A 2x2 grid — the view-mode toggle.' },
  { name: 'info', icon: 'info-circle' },
  { name: 'language', icon: 'global', why: '⚠️ `translation` is the alternative; a globe is the app\'s existing language mark.' },
  { name: 'map-pin', icon: 'map-point' },
  { name: 'menu', icon: 'hamburger-menu' },
  { name: 'messages', icon: 'chat-round-dots' },
  { name: 'more', icon: 'menu-dots' },
  { name: 'offer', icon: 'tag-price', why: '⚠️ Offers are price-led here, so a price tag beats `hand-money`.' },
  { name: 'phone', icon: 'phone' },
  { name: 'play', icon: 'play' },
  { name: 'post', icon: 'add-square', why: 'The compose/post action.' },
  { name: 'rating', icon: 'star' },
  { name: 'retry', icon: 'refresh' },
  { name: 'save-search', icon: 'bookmark', why: '⚠️ Solar has no saved-search glyph. Shares a family with `saved` on purpose — the two are the same idea at different scopes.' },
  { name: 'saved', icon: 'heart', why: 'Saved listings are hearts in this app, not bookmarks.' },
  { name: 'search', icon: 'magnifier' },
  { name: 'send', icon: 'plane', why: 'Solar\'s paper-plane dart. `send-square` is an enclosed arrow and reads as an upload.' },
  { name: 'share', icon: 'share' },
  { name: 'sort', icon: 'sort-vertical' },
  { name: 'success', icon: 'check-circle' },
  { name: 'theme-dark', icon: 'moon' },
  { name: 'theme-light', icon: 'sun' },
  { name: 'time', icon: 'clock-circle' },
  { name: 'verified', icon: 'verified-check' },

  // ── the shield family, for trust ──────────────────────────────────────────────────────────
  // Owner, 2026-08-12: "trust badge use solar pack minimalistic shield no custom icons across
  // the app ... for different types of shiel with tick or other shields seach from solar icon
  // pack already exists". Solar carries thirteen shields; these are the ones trust surfaces
  // need. `trust-shield` is the SCORE badge — the numeral is drawn over it, which is why it is
  // the plain minimalistic silhouette and not one that already has a mark in its centre.
  { name: 'trust-shield', icon: 'shield-minimalistic',
    why: 'The score badge. Deliberately EMPTY inside: trust-score.tsx draws the number at the ' +
         'optical centre, and any shield carrying its own tick/star/user would collide with it.' },
  { name: 'shield-verified', icon: 'shield-check', why: 'A verified/approved shield — the tick variant.' },
  { name: 'shield-warning', icon: 'shield-warning', why: 'A flagged or at-risk shield.' },
  { name: 'shield-star', icon: 'shield-star', why: 'A distinguished / top-tier shield.' },
  { name: 'shield-user', icon: 'shield-user', why: 'Identity-verified — a person inside the shield.' },
  { name: 'views', icon: 'eye' },

  // ── added for the NATIVE app (2026-09-06) ────────────────────────────────────────────────────
  // Owner: *"it doesnt use ... icon pack solar v2"* — the iOS app was drawing SF Symbols while the
  // web drew these. Six glyphs the app needs and the web had never had to name; they generate into
  // the same two weights and the same folder, so the web can use them the day it wants them.
  { name: 'business', icon: 'buildings-2',
    why: 'The business-seller marker (SF `building.2`). `buildings-2` is the two-tower cut, which ' +
         'is the same reading as the symbol it replaces; bare `buildings` is a single block.' },
  { name: 'money', icon: 'banknote-2', why: 'Payouts and wallet rows (SF `banknote`).' },
  { name: 'urgent', icon: 'bolt', why: 'The "Bán gấp" / fast-processing mark (SF `bolt.fill`).' },
  { name: 'settings', icon: 'settings', why: 'The account settings row (SF `gearshape`).' },
  { name: 'ai', icon: 'magic-wand-2',
    why: '⚠️ NOT `stars` or `hand-stars`: Solar v2 has no sparkle-cluster whose Outline and Bold ' +
         'differ enough to read as a state change, and `hand-stars` draws a hand. The wand is the ' +
         'AI affordance across the app (SF `sparkles`).' },
  { name: 'video-off', icon: 'videocamera',
    why: '⛔ SOLAR HAS NO `videocamera-slash`, checked against the package: the only camera-with-a-' +
         'strike glyphs are photo cameras. The video-unavailable state uses the plain camera and ' +
         'says so in words next to it, rather than borrowing a photo glyph that means something ' +
         'else. Revisit if Solar ships a struck video camera.' },
]

/** `rest` = the idle weight. `selected` = the active weight. */
const STYLE = { rest: 'outline', selected: 'bold' }

/**
 * DUOTONE REST LAYERS — an opt-in, keyed by SOLAR name, that swaps this glyph's RESTING weight
 * from Outline to Bold-Duotone. Owner, 2026-08-26, for the floating support control: *"use duotone
 * front one our gray back one our blue but 50% opacity and bold on press"*.
 *
 * ⚠️ IT IS A SET OF EXACTLY THE NAMES THAT ASKED FOR IT, NOT A NEW DEFAULT. Duotone costs a second
 * coloured shape on every glyph that uses it, and the app's whole icon grammar is Outline-at-rest /
 * Bold-when-selected; making this global would restate that grammar in colour on 200+ marks.
 *
 * ⚠️ THE SELECTED WEIGHT IS STILL PLAIN BOLD. Solar ships `bold-duotone` and `bold` as the same
 * drawing plus a second shape, so the pressed state stays exactly the mark the rest of the app
 * uses — only the idle weight gains the back plate.
 */
// Empty since 2026-12-25: its one member, the support mark's `dialog-2`, became the one-tone `chat-round-dots` (hub question 83).
const DUOTONE = new Set([])
const DUOTONE_STYLE = 'bold-duotone'

/**
 * Solar marks a duotone's BACK shape with its own two custom properties rather than with a class:
 * `style="color: var(--solar-secondary-color, currentColor); opacity: var(--solar-secondary-opacity, 0.5)"`.
 * ⚠️ THAT EXACT STRING IS THE CONTRACT, and matching it literally is deliberate — a loose match
 * (`/solar-secondary/`) would keep passing if upstream changed the fallback opacity or added a
 * third property, and the glyph would ship with an opacity we never chose. If a dependency bump
 * breaks this regex the build FAILS with the count check below, which is the correct outcome.
 */
const SOLAR_SECONDARY =
  /\s+style="color: var\(--solar-secondary-color, currentColor\); opacity: var\(--solar-secondary-opacity, 0\.5\)"/g

// ── read ─────────────────────────────────────────────────────────────────────────────────────

if (!existsSync(SRC)) {
  fail(
    `@solar-icons/static is not installed.\n\n  bun add -d @solar-icons/static\n\n` +
      `Expected the icon files at ${SRC}`
  )
}

const available = Object.fromEntries(
  [...Object.values(STYLE), DUOTONE_STYLE].map((style) => [
    style,
    new Set(
      readdirSync(join(SRC, style))
        .filter((f) => f.endsWith('.svg'))
        .map((f) => f.replace(/\.svg$/, ''))
    ),
  ])
)

// ── normalise ────────────────────────────────────────────────────────────────────────────────

/**
 * Solar ships e.g.
 *   <svg … viewBox="0 0 24 24" fill="none" stroke-width="1.5" class="solar solar-home-bold"><path … fill="currentColor"/></svg>
 * We keep the geometry and the `currentColor` verbatim and drop two things that are ours to own:
 * the vendor class, and a root `stroke-width` that paints nothing on a fill-only glyph.
 */
function normalise(svg, { name, style }) {
  /**
   * ⚠️ THE BACK SHAPE IS MARKED BEFORE THE `class` STRIP TWO LINES DOWN, WHICH IS WHY THIS IS A
   * `data-back` MARKER AND NOT THE FINAL CLASS. That strip removes Solar's `class="solar …"` from
   * every glyph; writing `class="i-back"` here would be erased by it and the back shape would ship
   * unstyled — visible only as a second full-opacity silhouette. `layer()` turns the marker into
   * the real class (or className) once the sanitiser has run.
   * ⚠️ EXACTLY ONE, AND THE BUILD FAILS OTHERWISE. Zero means the regex above no longer matches
   * what Solar ships, so the glyph would render as two identical solid shapes with no duotone at
   * all; more than one means the drawing changed and the colour split needs re-deciding by a human.
   */
  let src = svg
  if (style === DUOTONE_STYLE) {
    /**
     * ⛔ PROVENANCE FIRST. The marker is stripped from the tag check below, so an occurrence that
     * arrived in VENDOR bytes would be trusted exactly as if this generator had written it — and
     * `layer()` then converts every occurrence into a paint-bearing inline style. Solar ships no
     * such attribute today; refusing the file if one ever appears is what keeps "the marker is
     * ours" a fact rather than an assumption. A reviewer pointed out that scoping the allowance to
     * the duotone style narrowed the hole without closing it.
     */
    if (/data-back/.test(svg)) {
      fail(`${style}/${name}: the source already contains \`data-back\`, which is this generator's ` +
           `own duotone marker. Refusing rather than trusting a vendor-supplied one.`)
    }
    let backs = 0
    src = src.replace(SOLAR_SECONDARY, () => { backs += 1; return ' data-back="1"' })
    if (backs !== 1) {
      fail(`${style}/${name}: expected exactly 1 duotone back shape, found ${backs}.\n` +
           `  Solar's secondary-shape contract changed — re-read the file and re-decide the split.`)
    }
  }
  const out = src
    .replace(/\s+class="[^"]*"/g, '')
    .replace(/\s+stroke-width="[^"]*"/g, '')
    .replace(/>\s+</g, '><')
    .trim()

  // Refuse anything that would need recolouring — the whole point is that nothing does.
  if (/#[0-9a-fA-F]{3,8}\b/.test(out)) fail(`${style}/${name}: a baked hex colour survived normalisation`)
  if (/\bopacity=/.test(out)) fail(`${style}/${name}: an opacity carrier survived normalisation`)
  if (/stroke="(?!none)[^"]+"/.test(out)) fail(`${style}/${name}: unexpected stroke paint`)
  for (const f of out.match(/fill="([^"]*)"/g) ?? []) {
    if (!['fill="currentColor"', 'fill="none"'].includes(f)) fail(`${style}/${name}: unexpected ${f}`)
  }
  if (!out.includes('viewBox="0 0 24 24"')) fail(`${style}/${name}: not on the 24 grid`)

  /**
   * ⚠️ SANITISE, BECAUSE THESE ARE MEANT TO BE INLINED AND THAT MAKES THEM MARKUP, NOT AN IMAGE.
   * `category-art.ts` says the artwork must be fetch-and-inlined so `currentColor` works, which
   * means a `<script>`, an `onload=`, a `<use href>` or a `url()` arriving from the dependency
   * would run with the PAGE's authority — not sandboxed the way an `<img>` would be. The set is
   * reputable and today's 114 files are clean, but "trusted upstream" is a supply-chain
   * assumption, not a property of the bytes, and a dependency bump is exactly when it changes.
   *
   * ⚠️ IT SUBTRACTS WHAT IS ALLOWED AND FAILS ON THE REMAINDER, RATHER THAN MATCHING ATTRIBUTES.
   * The first draft scanned for `/\s([a-zA-Z][\w:-]*)=/` and allow-listed the names it found —
   * which two reviewers walked straight through, because that pattern does not describe SVG:
   * `<path d="…" onload = "alert(1)">` has whitespace before the `=`, and `<path/onload=…>` has
   * no whitespace before the NAME. Both matched no rule and were therefore "allowed". Removing
   * the known-good spans and demanding nothing is left has no such gap: whatever syntax an
   * attacker uses, the bytes are still there afterwards.
   */
  // ⚠️ Bold DRAWS SOME GLYPHS WITH PRIMITIVES, NOT ONLY PATHS — `bold/user` carries a <circle>,
  // which the first draft rejected outright. The allow-list covers the shape elements SVG has;
  // anything outside it is still refused.
  const ELEMENTS = ['svg', 'path', 'g', 'circle', 'rect', 'ellipse', 'line', 'polyline', 'polygon']
  const ATTRS = ['xmlns', 'width', 'height', 'viewBox', 'fill', 'fill-rule', 'clip-rule', 'd', 'aria-hidden',
    'cx', 'cy', 'r', 'rx', 'ry', 'x', 'y', 'x1', 'y1', 'x2', 'y2', 'points', 'transform']
  for (const tag of out.match(/<[a-zA-Z][^>]*>/g) ?? []) {
    const el = tag.match(/^<([a-zA-Z][\w:-]*)/)?.[1] ?? ''
    if (!ELEMENTS.includes(el)) fail(`${style}/${name}: unexpected element <${el}>`)
    let rest = tag.slice(1 + el.length, -1)
    // ⚠️ THE LITERAL VALUE, NOT `data-back` AS A NAME. Adding it to ATTRS would allow
    // `data-back="<anything>"`; this allows the one marker normalise itself just wrote and leaves
    // every other data-* attribute to be refused as unexpected markup, which is the point of the
    // subtract-what-is-allowed design documented above.
    // ⚠️ AND ONLY IN THE DUOTONE STYLE. A reviewer pointed out the first version allowed the marker
    // for EVERY style, so a `data-back="1"` arriving in vendor bytes for an outline or bold glyph
    // would have been silently accepted and then converted into a paint-bearing inline style by
    // `layer()`. Solar ships no such attribute today — which is exactly why the allowance should
    // not outlive the one style that needs it.
    if (style === DUOTONE_STYLE) rest = rest.replace(/\s*data-back="1"/g, '')
    for (const a of ATTRS) rest = rest.replace(new RegExp(`\\s*${a}\\s*=\\s*"[^"]*"`, 'g'), '')
    rest = rest.replace(/[\s/]/g, '')
    if (rest) fail(`${style}/${name}: unexpected markup in <${el} …>: ${JSON.stringify(rest)}`)
  }
  if (/url\s*\(/i.test(out)) fail(`${style}/${name}: contains a url() reference`)

  /**
   * ⚠️ `aria-hidden="true"` IS PUT BACK, AND ITS ABSENCE WAS A REAL REGRESSION. Every file the
   * previous generator wrote carried it; the first draft of this one dropped it and the
   * allow-list above would then have REFUSED to let it return. These are decorative — the tile's
   * own text names the category — so inlined without it a screen reader gains one unlabelled
   * graphic per tile: seventeen on the home grid alone, forty more once the UI set is wired.
   * Caught by all three reviewers independently, which is the strongest signal this loop gives.
   */
  return quantise(out).replace(/^<svg /, '<svg aria-hidden="true" ') + '\n'
}

/**
 * ROUND EVERY COORDINATE TO TWO DECIMALS. This is the single biggest speed lever the icon set has,
 * and it is free: Solar ships coordinates like `12.4142` and `6.58579`, and on a 24-unit viewBox
 * the second decimal is 1/100th of a unit — 0.01px at the 24px these render at, 0.04px at 4× zoom.
 * Sub-pixel at any size this app draws, on any display.
 *
 * ⚠️ MEASURED, BECAUSE "GZIP WILL HANDLE IT" IS THE OBVIOUS OBJECTION AND IT IS WRONG. Shorter
 * numbers are less ENTROPY, not just more repetition, so the win survives compression almost
 * intact — on src/components/ui/icons.tsx: raw 928,400 → 724,477 (−22.0%), gzip 275,248 → 202,549
 * (−26.4%), brotli 175,971 → 130,188 (−26.0%).
 *
 * It matters because that module is ~90% path data by weight and it lands in a chunk EVERY route
 * loads: measured on the built app, /signin pulls the same 244kB of icon geometry to draw nine
 * icons that the home page pulls to draw forty-seven.
 *
 * ⚠️ IT RUNS ON THE WAY OUT OF `normalise`, WHICH IS THE ONE FUNNEL. Components, the standalone
 * .svg files and the icon-paths table are all built from this return value, so rounding here
 * cannot leave the three disagreeing — and the sanitiser above has already validated the markup,
 * so this only ever sees an allow-listed shape.
 */
function quantise(svg) {
  /**
   * ⚠️ TWO GUARDS, BECAUSE THE ROUNDING IS ONLY SAFE FOR THE SHAPE THIS DEPENDENCY SHIPS TODAY,
   * AND BOTH FAILURES WOULD BE SILENT. A reviewer (codex) raised both against an earlier draft
   * whose comment asserted they could not happen; measuring said one of the two assertions was
   * simply wrong, so neither is left as a claim now — they are assertions the build makes.
   *
   *   · RELATIVE COMMANDS (lowercase m/l/c/…). Rounding each coordinate independently is bounded
   *     only because every command here is ABSOLUTE: measured, 886 of 886 paths, zero relative
   *     commands. In a relative path the errors ACCUMULATE along the segment chain, so a long
   *     path could drift far past a pixel with nothing to show for it but a slightly wrong glyph.
   *   · SCIENTIFIC NOTATION. The number regex matches the mantissa of `1.234e-5` and would leave
   *     `1.23e-5` behind — a real rewrite, not the no-op the earlier comment claimed. There is
   *     none inside path data today (checked), which is exactly why it would go unnoticed.
   *
   * Both are `fail()`, not silent skips: a generator that quietly declines to optimise is how you
   * end up unable to explain why one glyph is heavier than its neighbours.
   */
  const geometry = [...svg.matchAll(/\s(?:d|cx|cy|rx|ry|r|x|y|x1|y1|x2|y2|width|height|points)="([^"]*)"/g)].map((m) => m[1])
  for (const g of geometry) {
    if (/\d[eE][-+]?\d/.test(g)) fail(`scientific notation in geometry (${g.slice(0, 40)}…) — quantise() would rewrite the mantissa`)
    if (/[mlhvcsqtaz]/.test(g)) fail(`relative path command in geometry (${g.slice(0, 40)}…) — rounding accumulates error along a relative chain`)
  }

  // ⚠️ ONLY INSIDE GEOMETRY ATTRIBUTES. A blanket pass over the markup would also rewrite the
  // viewBox and, worse, anything numeric that is an identifier rather than a measurement.
  // `parseFloat(toFixed())` is what drops a trailing zero, so 0.50 comes out "0.5" and not "0.50".
  const round = (v) => v.replace(/-?\d*\.\d+/g, (m) => String(parseFloat(Number(m).toFixed(2))))
  return svg
    .replace(/\sd="([^"]*)"/g, (_m, d) => ` d="${round(d)}"`)
    .replace(/\s(cx|cy|rx|ry|r|x|y|x1|y1|x2|y2|width|height|points)="([^"]*)"/g, (_m, a, v) => ` ${a}="${round(v)}"`)
}

// ── write ────────────────────────────────────────────────────────────────────────────────────

/**
 * ⚠️ RESOLVE AND VALIDATE EVERYTHING BEFORE DELETING ANYTHING. An earlier draft wiped each
 * directory and then wrote into it row by row, so a single missing source name — or a disk error,
 * or a ^C — left `public/icons/rest/` empty or half-populated, which is a live site with missing
 * artwork rather than a failed build. Building the whole set in memory first means the only way to
 * reach the write phase is with all 114 files valid.
 */
const plan = []
const build = (rows, key, dirFor) => {
  for (const [state, style] of Object.entries(STYLE)) {
    const dir = dirFor(state)
    for (const row of rows) {
      if (!available[style].has(row.icon)) {
        fail(
          `${row[key]} -> solar "${row.icon}" does not exist in the ${style} style.\n` +
            `  Pick another name from node_modules/@solar-icons/static/dist/icons/${style}/`
        )
      }
      const svg = readFileSync(join(SRC, style, `${row.icon}.svg`), 'utf8')
      plan.push({ dir, file: `${row[key]}.svg`, name: row[key], state, body: normalise(svg, { name: row.icon, style }) })
    }
  }
}

build(CATEGORIES, 'slug', (state) => join(OUT, state))
build(UI, 'name', (state) => join(OUT, 'ui', state))

/**
 * ⚠️ THE TWO WEIGHTS MUST ACTUALLY DIFFER, AND FOR 55 SOLAR GLYPHS THEY DO NOT.
 *
 * Measured across the whole set: 55 of 1,246 names — every `link*`, `list*`, `undo*`, `repeat*`,
 * `paperclip`, `paperclip-2`, `forward`, `reply`, `maximize` — are drawn IDENTICALLY in Outline
 * and Bold. They are line-only marks with no interior to fill, so Bold has nothing to thicken.
 * Solar's own files differ by the `class="solar-<name>-<style>"` attribute alone, which this
 * generator strips, so the collision is invisible upstream and total downstream.
 *
 * A row that lands on one of them produces a control whose selected state looks exactly like its
 * resting state — the tap appears to do nothing. `attach` was mapped to `paperclip` and did
 * exactly that. Nothing else catches this: both files exist, both parse, both are valid.
 */
const byName = new Map()
for (const p of plan) {
  const key = `${p.dir.replace(/\/(rest|selected)$/, '')}::${p.name}`
  const seen = byName.get(key) ?? {}
  seen[p.state] = p.body
  byName.set(key, seen)
}
const collisions = [...byName.entries()].filter(([, v]) => v.rest && v.selected && v.rest === v.selected)
if (collisions.length) {
  fail(
    `these names render IDENTICALLY at rest and selected, so the active state is invisible:\n` +
      collisions.map(([k]) => `    ${k.split('::')[1]}`).join('\n') +
      `\n\n  Solar draws ~55 line-only glyphs the same in Outline and Bold. Map these to a name\n` +
      `  whose Bold actually differs (e.g. paperclip -> paperclip-rounded).`
  )
}

/**
 * ⚠️ WRITE FIRST, PRUNE AFTER — AND EACH FILE ATOMICALLY. The obvious order (empty the
 * directories, then fill them) has a window in which `public/icons/` is empty or half-populated,
 * and an interruption there does not fail a build: it ships a site with missing artwork, from
 * committed files that were fine a moment ago. So every file lands via a temp write + `rename`,
 * which is atomic within a filesystem, and orphans from a renamed row are removed only once all
 * 114 are on disk. The worst interruption can now do is leave a stale file beside a fresh one.
 */
for (const dir of new Set(plan.map((p) => p.dir))) mkdirSync(dir, { recursive: true })
for (const p of plan) {
  const dest = join(p.dir, p.file)
  const tmp = `${dest}.tmp`
  writeFileSync(tmp, p.body)
  renameSync(tmp, dest)
}
const keep = new Map()
for (const p of plan) keep.set(p.dir, (keep.get(p.dir) ?? new Set()).add(p.file))
keep.set(OUT, keep.get(OUT) ?? new Set())
for (const [dir, files] of keep) {
  for (const f of readdirSync(dir)) {
    // `.tmp` is ours and must never survive — everything under public/ is site-root-addressable.
    if (f.endsWith('.tmp') || (f.endsWith('.svg') && !files.has(f))) rmSync(join(dir, f))
  }
}
const written = plan.length

// ── the module the app actually renders ──────────────────────────────────────────────────────

/**
 * ⚠️ THE SVG FILES ARE NOT WHAT THE APP MOUNTS — THIS MODULE IS.
 *
 * `category-art.ts` has always said the artwork must be fetch-and-INLINED rather than `<img
 * src>`-ed, because an `<img>` isolates the file from the page's colour and `currentColor` stops
 * working: no hover, no selected, no dark mode. But "inline it" via 114 separate URLs is 114
 * requests on the chrome above the fold, which is worse than the lucide glyphs it replaces.
 *
 * So the same generator pass that writes the files also writes their path data here, from the
 * SAME normalised bytes — there is no second transcription to drift. A tile renders one inline
 * `<svg>` with no network at all, and `icon-paths.test.ts` re-parses the SVGs and asserts the
 * module still agrees with them path for path.
 */
const asPaths = (body) => {
  // ⚠️ FAIL ON A SHAPE THIS CANNOT REPRESENT, RATHER THAN DROPPING IT SILENTLY. This module
  // carries only `d` strings, but Solar's Bold weight draws some glyphs with <circle>/<rect>
  // (`bold/user` is one). Today all 57 category + UI glyphs are path-only — measured — so
  // nothing is lost; the moment a mapping change pulls in a primitive, a tile would render with
  // a piece missing and every "path for path" assertion would still pass. Three reviewers raised
  // this independently, which is why it is a build failure and not a comment.
  const shapes = [...body.matchAll(/<([a-z]+)\b/g)].map((m) => m[1]).filter((e) => e !== 'g' && e !== 'svg')
  const unsupported = [...new Set(shapes)].filter((e) => e !== 'path')
  if (unsupported.length) fail(`icon-paths.ts cannot carry <${unsupported.join('>, <')}> — extend the module contract or pick a path-only glyph`)
  if (/\stransform=/.test(body)) fail('icon-paths.ts cannot carry a transform — it would displace the geometry')
  return [...body.matchAll(/<path\b([^>]*?)\/?>/g)].map(([, a]) => {
    const d = a.match(/\sd="([^"]*)"/)?.[1]
    if (!d) fail('a <path> with no d= survived normalisation')
    return { d, evenOdd: /fill-rule="evenodd"/.test(a) }
  })
}

const CATEGORY_SLUGS = new Set(CATEGORIES.map((r) => r.slug))
const art = { category: {}, ui: {} }
for (const p of plan) {
  const bucket = CATEGORY_SLUGS.has(p.name) && !p.dir.includes('/ui/') ? 'category' : 'ui'
  ;(art[bucket][p.name] ??= {})[p.state] = asPaths(p.body)
}

/** One glyph's `{ rest, selected }` literal; `pad` is the indent of the line that opens it. */
const artLiteral = (states, pad = '') =>
  '{\n' +
  ['rest', 'selected']
    .map(
      (s) =>
        `${pad}  ${s}: [${states[s]
          .map((q) => `{ d: ${JSON.stringify(q.d)}${q.evenOdd ? ', evenOdd: true' : ''} }`)
          .join(', ')}],`
    )
    .join('\n') +
  `\n${pad}}`
const lit = (rows) =>
  Object.entries(rows)
    .map(([name, states]) => `  ${JSON.stringify(name)}: ${artLiteral(states, '  ')},`)
    .join('\n')

/**
 * ⛔ THE CATEGORY TILES' PATH DATA IS NO LONGER EMITTED — ONLY THEIR SLUGS (2026-09-25).
 *
 * The tiles have drawn the owner's raster pack since 2026-09-18 (category-art.tsx), so the ~71 KB of
 * Solar geometry this table held was DEAD: `CategoryTileGlyph` read it for one thing — "does this
 * slug have tile artwork?" — and shipped every path string to answer it. Measured on the first-load
 * chunk that carried it (together with UI_ART, below): 61 KB brotli / 186,553 B decoded, 100%
 * evaluated, the second-largest first-load chunk on both home and the PDP. A set of slugs answers
 * the same question in a few hundred bytes. The geometry is still generated — public/icons/rest|selected
 * and the `asPaths` shape check above still run over every tile — it just no longer reaches a bundle.
 */
const categorySlugs = Object.keys(art.category)
if (categorySlugs.length !== CATEGORIES.length) {
  fail(`icon-paths.ts: ${categorySlugs.length} category glyph slugs emitted, ${CATEGORIES.length} tiles declared`)
}

writeFileSync(
  join(ROOT, 'src/generated/icon-paths.ts'),
  `// GENERATED by scripts/gen-icons.mjs — do not edit. Run \`bun run icons\`.
//
// Path data for the official Solar v2 artwork, emitted from the same pass that writes
// public/icons/**. Inlined rather than fetched so \`currentColor\` drives the ink: a tile's own
// hover / selected / dark-mode colour reaches the glyph, which an <img> or a CSS mask cannot do.
//
// \`evenOdd\` carries Solar's \`fill-rule="evenodd"\`, which is load-bearing: without it every
// counter (the hole in a keyhole, the gap in a padlock) fills solid and the glyph becomes a blob.
//
// ⚠️ DO NOT IMPORT \`UI_ART\` FROM A COMPONENT. It is one object holding every UI glyph (~118 KB of
// path data), so a route that imports it to draw ONE glyph ships all of them on first load — which
// is how two shields cost the home page a 61 KB-brotli chunk. Emit the glyph you need into its own
// small module instead (see ui-art-shields.ts, written by the same generator).

/** One filled subpath. \`evenOdd\` means it needs \`fillRule="evenodd"\` to keep its holes. */
export type IconPath = { readonly d: string; readonly evenOdd?: boolean }

/** \`rest\` = Solar Outline, \`selected\` = Solar Bold. Both are separately drawn glyphs. */
export type IconArt = { readonly rest: readonly IconPath[]; readonly selected: readonly IconPath[] }

/**
 * The ${categorySlugs.length} category tiles that have artwork, keyed by taxonomy slug — a REGISTRY, not path
 * data: the tiles draw the raster pack (category-art.tsx), so only membership is needed here.
 */
export const CATEGORY_GLYPH_SLUGS: ReadonlySet<string> = new Set(${JSON.stringify(categorySlugs)})

/** The ${Object.keys(art.ui).length} UI glyphs, keyed by the app-facing name in \`src/lib/ui-icons.ts\`. ⚠️ See the header. */
export const UI_ART: Readonly<Record<string, IconArt>> = {
${lit(art.ui)}
}
`
)

/**
 * ⛔ THE TRUST SHIELDS GET THEIR OWN MODULE, SO THE CARDS THAT DRAW THEM DO NOT SHIP THE WHOLE SET.
 *
 * trust-score.tsx and partner-badge.tsx render on every listing card and inline these two glyphs as
 * <path>s (a gradient fill and a numeral over the shield cannot ride a sprite \`<use>\`). They used
 * to read them out of UI_ART, which put all ~51 UI glyphs on the hydration path of every page with
 * a card. This module holds exactly the two they draw.
 *
 * ⚠️ COMMITTED, UNLIKE icon-paths.ts: it is a few KB of human-checkable output, and every build
 * rewrites it byte-for-byte from the same pinned @solar-icons/static — so a diff here after a build
 * means the SOURCE changed (a dependency bump), which is exactly what a reviewer should see.
 */
const SHIELDS = [
  { name: 'shield-verified', ident: 'SHIELD_VERIFIED' },
  { name: 'trust-shield', ident: 'TRUST_SHIELD' },
]
for (const { name } of SHIELDS) {
  if (!art.ui[name]?.rest || !art.ui[name]?.selected) fail(`ui-art-shields.ts: UI row "${name}" is missing — the trust badges draw it`)
}
writeFileSync(
  join(ROOT, 'src/generated/ui-art-shields.ts'),
  `// GENERATED by scripts/gen-icons.mjs — do not edit. Run \`bun run icons\`.
//
// The two Solar shields the trust badges inline (trust-score.tsx, partner-badge.tsx), and nothing
// else — see the note above SHIELDS in the generator for why they do not come from UI_ART.

/** One filled subpath. \`evenOdd\` means it needs \`fillRule="evenodd"\` to keep its holes. */
export type ShieldPath = { readonly d: string; readonly evenOdd?: boolean }

/** \`rest\` = Solar Outline, \`selected\` = Solar Bold. */
export type ShieldArt = { readonly rest: readonly ShieldPath[]; readonly selected: readonly ShieldPath[] }

${SHIELDS.map(({ name, ident }) =>
  `/** Solar \`${UI.find((r) => r.name === name).icon}\` — the \`${name}\` row. */\n` +
  `export const ${ident}: ShieldArt = ${artLiteral(art.ui[name])}\n`).join('\n')}`
)

// ── the lucide drop-in shim ──────────────────────────────────────────────────────────────────

/**
 * ⚠️ 155 FILES IMPORT lucide-react. THIS IS WHAT LETS THEM ALL SWAP IN ONE LINE EACH.
 *
 * `src/components/ui/icons.tsx` exports one component per lucide name the app uses, drawn with
 * Solar geometry. A call site keeps writing `<Search className="h-4 w-4" />` and changes only its
 * import path. The alternative — rewriting 235 distinct icon names across 155 files by hand — is
 * a diff nobody can review and a migration that half-lands.
 *
 * ⚠️ ONE EXPORTED CONST PER ICON, EACH CARRYING ITS OWN PATH DATA, SO THE BUNDLER CAN DROP THE
 * REST. A single `Record<name, paths>` object would pull all 235 glyphs into every route that
 * imports any one of them. Separate top-level consts with no side effects are tree-shakeable, so
 * a route that imports `<Search/>` ships one path string.
 *
 * ⚠️ EVERY ICON SHIPS BOTH WEIGHTS AND CSS PICKS ONE — Outline at rest, Bold while pressed.
 * Owner, 2026-08-12: *"all across the app with new icons the button pressed state is bold and
 * unpressed outline version"*, which is the same grammar the category tiles already use.
 *
 * ⚠️ IT IS CSS RATHER THAN A PROP, AND THAT IS THE ONLY REASON IT COULD LAND AT ALL. Threading an
 * `active` prop would mean editing every one of ~800 icon call sites and knowing, at each, which
 * boolean means "pressed" — a migration nobody finishes. Two <g> layers and one rule in
 * globals.css cover every button, link, tab and toggle in the app without touching a call site,
 * and a component that has no pressed state simply never matches the selector.
 *
 * ⚠️ THE COST IS HONEST: two path sets per icon instead of one. Each icon is still its own
 * tree-shakeable const, so a route pays only for the icons it renders.
 *
 * ⚠️ THE PROPS CONTRACT IS LUCIDE'S, INCLUDING THE PARTS THAT DO NOTHING HERE. `strokeWidth` and
 * `absoluteStrokeWidth` are accepted and IGNORED: Solar's Outline weight is a filled outline, not
 * a stroke, so there is nothing to widen. Dropping them from the type instead would break ~30
 * call sites that pass `strokeWidth={STROKE_UI}` and force this migration to touch their bodies.
 */
const shimRows = Object.entries(LUCIDE_TO_SOLAR).sort(([a], [b]) => a.localeCompare(b))
/**
 * The inner markup of one weight, with SVG attribute names rewritten to their JSX spellings.
 * ⚠️ NOT `asPaths` — that only sees <path>, and Bold uses <circle> and <rect> in places. Emitting
 * the sanitised markup verbatim keeps every shape; the allow-list above is what makes that safe.
 */
const JSX_ATTR = { 'fill-rule': 'fillRule', 'clip-rule': 'clipRule', 'stroke-width': 'strokeWidth',
  'stroke-linecap': 'strokeLinecap', 'stroke-linejoin': 'strokeLinejoin' }
/**
 * ⚠️ `jsx: false` FOR THE SPRITE, AND THE DISTINCTION IS NOT COSMETIC. The shim used to inline this
 * markup into TSX, where React demands `fillRule`; the sprite is a real `.svg` document parsed by
 * the SVG parser, where `fillRule` is an unknown attribute and the shape renders with the WRONG
 * fill rule — a glyph with a counter (the `0` in a zero, the hole in a `p`) fills solid instead of
 * showing its hole. Same bytes, two grammars, and only one of them is checked by a compiler.
 */
const layer = (solar, style, { jsx = true } = {}) => {
  const svg = normalise(readFileSync(join(SRC, style, `${solar}.svg`), 'utf8'), { name: solar, style })
  let inner = svg.replace(/^<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '')
  if (jsx) for (const [a, j] of Object.entries(JSX_ATTR)) inner = inner.split(a + '=').join(j + '=')
  /**
   * The duotone marker becomes an INLINE STYLE reading two custom properties, and that shape is
   * forced by where this markup ends up rather than chosen for elegance.
   *
   * ⛔ A CLASS CANNOT STYLE THIS SHAPE. THE FIRST VERSION USED ONE AND DID NOTHING. Every app glyph
   * is drawn as `<use href="…#Name-r">`, and a `<use>` clones its symbol into a SHADOW TREE — so a
   * stylesheet rule like `.i-back { color: … }` in globals.css never matches, the selector cannot
   * cross the boundary. Measured on the built page, not reasoned about: `querySelector('.i-back')`
   * returned null while the class was plainly present in glyphs-rest.svg. ⚠️ Grepping the sprite
   * "verified" it and was worthless — the bytes shipped and the rule was inert.
   *
   * ✅ CUSTOM PROPERTIES DO INHERIT THROUGH A SHADOW BOUNDARY, which is the one channel that works
   * and is exactly how Solar's own duotone files are built (`--solar-secondary-color/-opacity`).
   * This keeps their mechanism under our names, so the values live in the design system: any
   * ancestor sets `--i-back-color` / `--i-back-opacity` and it reaches inside the sprite.
   * ⚠️ `color` + `fill="currentColor"`, NOT `fill:` directly — it keeps the sanitiser's guarantee
   * that no paint value other than currentColor/none exists anywhere in the icon set.
   * ⚠️ BOTH FALLBACKS ARE REAL DEFAULTS, so an unstyled call site renders Solar's intended duotone
   * (secondary at 50% of the inherited colour) instead of a solid silhouette over the front shape.
   * The class rides along unused by CSS — it is how you find this shape when reading the sprite.
   */
  const BACK_STYLE = 'color:var(--i-back-color,currentColor);opacity:var(--i-back-opacity,0.5)'
  inner = inner.split('data-back="1"').join(jsx
    ? `className="i-back" style={{ color: 'var(--i-back-color, currentColor)', opacity: 'var(--i-back-opacity, 0.5)' }}`
    : `class="i-back" style="${BACK_STYLE}"`)
  return inner
}

/**
 * ⛔ A BARE LINE MARK (`line` on a BARE_MARKS row): Solar's own CENTRELINE, from its LINEAR weight, drawn at a reach and a
 * weight of our choosing. Introduced 2026-11-16 for the tab bar's Post plus (owner, hub Q14; cook r12 H6, "16x2 round-capped
 * bars at the 40px disc"): the OUTLINE weight's plus is a filled outline 7.5 units across with a 1.5 stroke — 5:1, too short
 * and too heavy for the mock's 8:1 — and a filled outline can only be fattened (`bold`), never thinned or lengthened. A
 * centreline can be both, and stays Solar's drawing: same arms, same round caps, only scaled about the grid centre and
 * re-stroked.
 * ⚠️ IT REBUILDS THE TAG FROM NUMBERS ALONE. normalise() refuses stroke paint (an Outline/Bold glyph has none), so a linear
 * shape cannot go through it; instead the sha (bareMark) pins the whole source tag, the exact shape below is required, and the
 * `d` must be absolute M/L pairs only — so nothing from the vendor's bytes but those numbers reaches the sprite. The emitted
 * paint is `currentColor` / `none`, the sanitiser's own guarantee.
 */
const lineMark = (lucide, { line, dx }, tag) => {
  const { scale, stroke } = line ?? {}
  if (!(scale > 0) || !(stroke > 0)) fail(`bare line mark ${lucide}: \`line\` needs a positive scale and stroke, got ${JSON.stringify(line)}`)
  // Either attribute order (Solar 2.8 writes stroke-linecap first); still exactly these two attributes and nothing else.
  const m = tag.match(/^<path d="([^"]+)" (?:stroke="currentColor" stroke-linecap="round"|stroke-linecap="round" stroke="currentColor")\/>$/)
  if (!m) fail(`bare line mark ${lucide}: the source shape is not a plain round-capped stroked <path>: ${tag.slice(0, 80)}`)
  const pairs = [...m[1].matchAll(/([ML])\s*(\d+(?:\.\d+)?)[\s,]+(\d+(?:\.\d+)?)\s*/g)]
  if (pairs.map((p) => p[0]).join('') !== m[1]) fail(`bare line mark ${lucide}: \`d\` is not absolute M/L pairs only: ${m[1]}`)
  // About the 24-unit grid's centre, so a mark that was centred stays centred (dx still applies after).
  const at = (v) => String(parseFloat((12 + (Number(v) - 12) * scale).toFixed(2)))
  const d = pairs.map(([, c, x, y]) => `${c}${at(x)} ${at(y)}`).join('')
  const path = `<path d="${d}" fill="none" stroke="currentColor" stroke-width="${stroke}" stroke-linecap="round"/>`
  return dx === 0 ? path : `<g transform="translate(${dx},0)">${path}</g>`
}

/**
 * LENGTHENS A HORIZONTAL BAR WITHOUT TOUCHING ITS ENDS — the `stretch` of a BARE_MARKS row. Every point left of the box's
 * centre line (x = 12) moves `by` further left and every point right of it `by` further right, so the two round caps keep
 * their exact Solar curves and only the straight run between them grows. A scale() would do neither: it would thicken
 * the bar with its length (Solar's 1.5 becomes 3+ at the ✕'s size) and stretch the caps into ovals.
 * ⚠️ IT ONLY UNDERSTANDS A BAR, AND REFUSES ANYTHING ELSE. A point ON the centre line has no side to move to; a shape
 * taller than 2 units is not a bar; an arc (A) carries flags among its numbers. Each fails the build rather than
 * producing a mark nobody drew. Commands are absolute (quantise() already refuses relative ones).
 */
function stretchBar(lucide, tag, by) {
  const m = tag.match(/\sd="([^"]*)"/)
  if (!m) fail(`bare mark ${lucide}: \`stretch\` needs a <path d>, got ${tag.slice(0, 60)}`)
  const round = (n) => String(parseFloat(n.toFixed(2)))
  const ys = []
  const d = m[1].replace(/([MLHVCSQTAZ])([^MLHVCSQTAZ]*)/g, (_all, cmd, args) => {
    if (cmd === 'A') fail(`bare mark ${lucide}: \`stretch\` cannot move an arc's end point safely`)
    const nums = (args.match(/-?\d*\.?\d+/g) ?? []).map(Number)
    // Which of a command's numbers are x: every one for H, none for V/Z, the even ones (x y pairs) otherwise.
    const isX = (i) => (cmd === 'H' ? true : cmd === 'V' || cmd === 'Z' ? false : i % 2 === 0)
    const out = nums.map((n, i) => {
      if (!isX(i)) { ys.push(n); return round(n) }
      if (n === 12) fail(`bare mark ${lucide}: a point on the centre line (x = 12) has no side to stretch to`)
      return round(n < 12 ? n - by : n + by)
    })
    return cmd + out.join(' ')
  })
  if (ys.length && Math.max(...ys) - Math.min(...ys) > 2) fail(`bare mark ${lucide}: \`stretch\` source is not a horizontal bar (y spans ${Math.max(...ys) - Math.min(...ys)})`)
  return tag.replace(m[0], ` d="${d}"`)
}

/**
 * One BARE MARK: a single shape lifted out of an enclosed glyph, centred, and used for BOTH
 * weights. See `BARE_MARKS` in lucide-solar-map.mjs for why the set exists and how `dx` was
 * measured — this function is only the extraction, and every guard below protects `dx`.
 */
const bareMark = (lucide, spec, { jsx = true } = {}) => {
  const { from, shape, shapes, dx, sha } = spec
  // A LINE mark (`line`, lineMark below) is read from Solar's LINEAR weight — a stroked centreline — and every other bare mark
  // from the OUTLINE weight, a filled outline.
  const style = spec.line ? 'linear' : 'outline'
  const file = join(SRC, style, `${from}.svg`)
  if (spec.line ? !existsSync(file) : !available.outline.has(from)) fail(`bare mark ${lucide} -> solar "${from}" is not in the ${style} style`)

  // Guard on the RAW file, before normalise/quantise rewrites the numbers: `sha` was taken from
  // Solar's own bytes, and comparing anything else would drift the moment the generator changes.
  const raw = readFileSync(file, 'utf8')
  const rawShapes = raw.match(/<(?:path|circle|rect|ellipse|line|polyline|polygon)\b[^>]*>/g) ?? []
  if (rawShapes.length !== shapes) {
    fail(`bare mark ${lucide}: solar ${style}/${from} now has ${rawShapes.length} shapes, expected ${shapes}.\n` +
         `  The shape index and dx were measured against the old drawing — re-measure both.`)
  }
  /**
   * ⚠️ THE WHOLE TAG, NOT JUST `d`. Hashing the path data alone leaves the rest of the shape
   * unpinned — the element type, `fillRule`/`clipRule`, any attribute Solar adds — so a redraw
   * that changed how the mark FILLS while keeping its outline would sail past the guard. Both
   * reviewers found this independently. It also drops the assumption that a bare mark is a
   * `<path>`: a future `<circle>` or `<rect>` row hashes the same way instead of failing on a
   * missing `d`.
   */
  const raw0 = rawShapes[shape]
  if (!raw0) fail(`bare mark ${lucide}: solar ${style}/${from} has no shape at index ${shape}`)
  const got = createHash('sha256').update(raw0).digest('hex').slice(0, 16)
  if (got !== sha) {
    fail(`bare mark ${lucide}: solar ${style}/${from} shape ${shape} was redrawn (sha ${got}, expected ${sha}).\n` +
         `  dx=${dx} was measured against the OLD geometry and is now meaningless. Re-measure the\n` +
         `  shape's getBBox() centre in a browser, then update dx AND sha together — never sha alone.`)
  }
  if (spec.line) {
    const mark = lineMark(lucide, spec, raw0)
    return { rest: mark, on: mark, why: `Solar \`${from}\` (linear) #${shape} — a BARE LINE mark, re-reached x${spec.line.scale} and re-stroked ${spec.line.stroke} (${spec.why}) Same drawing at rest and pressed.` }
  }

  // Take the SANITISED shape, so a bare mark gets the same colour/markup checks as every other
  // glyph — matched by index against the raw list the guards above just verified.
  const inner = layer(from, 'outline', { jsx })
  const clean = inner.match(/<(?:path|circle|rect|ellipse|line|polyline|polygon)\b[^>]*>/g) ?? []
  if (clean.length !== shapes) fail(`bare mark ${lucide}: normalise() changed the shape count of outline/${from}`)
  /**
   * ⚠️ `bold` FATTENS THE MARK BY STROKING ITS OWN OUTLINE, which is the only way to add weight
   * to Solar geometry — the shim's `strokeWidth` prop is INERT (these are filled outlines, not
   * strokes), and there is no heavier bare tick in the set to swap to. Owner, 2026-08-13: the
   * tick is "very thin make it bold much bolder so it will be seen inside the blue box" — at
   * h-3/4 of a 16px checkbox the mark renders 12px wide, where Solar's Outline weight is a
   * hairline against a saturated fill.
   * Stroking a FILLED path grows it evenly on both sides of its edge, so the letterform keeps its
   * shape and only gains mass; round join/cap keep the tick's corner from spiking. Measured at
   * 12px against 0 / 0.75 / 1.25 / 2.0: 1.25 is the first weight that reads as bold rather than
   * as a hairline, and 2.0 starts to close the tick's inner angle into a blob.
   */
  // ⚠️ FAIL RATHER THAN SILENTLY SKIP THE WEIGHT. This rewrite assumes a self-closing tag; a
  // `<path …>` with a separate closing tag would leave `.replace` a no-op and ship a hairline
  // mark that looks like nobody applied the setting. Every other invariant in this function
  // calls fail(); this one used to degrade quietly, which reviewers caught.
  let stroked = clean[shape]
  if (spec.stretch) stroked = stretchBar(lucide, stroked, spec.stretch)
  if (spec.bold) {
    if (!stroked.endsWith('/>')) fail(`bare mark ${lucide}: shape ${shape} is not self-closing, so \`bold\` cannot be applied: ${stroked.slice(0, 80)}`)
    stroked = stroked.replace(/\/>$/, ` stroke="currentColor" stroke-width="${spec.bold}" stroke-linejoin="round" stroke-linecap="round"/>`)
  }
  // `turns`: one copy of the (stretched, weighted) shape per angle, each rotated about the box centre — two bars at ±45°
  // are the bare ✕ (XBare in lucide-solar-map.mjs). One layer, one fill, so the overlap at the crossing never darkens.
  if (spec.turns && (!Array.isArray(spec.turns) || !spec.turns.length || spec.turns.some((a) => !Number.isFinite(a)))) {
    fail(`bare mark ${lucide}: \`turns\` must be a non-empty list of angles in degrees`)
  }
  const turned = spec.turns ? spec.turns.map((a) => `<g transform="rotate(${a} 12 12)">${stroked}</g>`).join('') : stroked
  const mark = dx === 0 ? turned : `<g transform="translate(${dx},0)">${turned}</g>`

  // ⚠️ THE SAME DRAWING FOR BOTH WEIGHTS — that is what "bare mark" means. The two symbols are
  // still emitted separately so every glyph in the sprite has the identical `-r` / `-o` pair and
  // the shim never needs to know which kind it is rendering.
  return { rest: mark, on: mark, why: `Solar \`${from}\` #${shape} — a BARE mark (${spec.why}) Same drawing at rest and pressed.` }
}

for (const name of Object.keys(BARE_MARKS)) {
  if (!(name in LUCIDE_TO_SOLAR)) fail(`BARE_MARKS has "${name}", which is not a row in LUCIDE_TO_SOLAR`)
}

/**
 * ══════════════════════════════════════════════════════════════════════════════════════════════
 * ⚠️ THE GLYPHS ARE A SPRITE NOW, NOT 243 INLINED COMPONENTS — AND EVERY NUMBER BELOW WAS
 * MEASURED ON A CLEAN MARKETPLACE BUILD (2026-08-14), NOT REASONED ABOUT.
 *
 * What the inlined shim actually cost, measured rather than assumed:
 *   · ONE chunk, `.next/static/chunks/28_*.js`, **626,434 bytes raw / 169,651 encoded** — the
 *     largest on the site by 2.3x, and `<script async>` on EVERY prerendered route.
 *   · The home page paints **43 distinct glyphs**. The PDP paints 27. `/about` paints **13**.
 *     All three download all **243**. So 82% of that chunk is waste on the busiest page and 95%
 *     on the quietest.
 *   · And the app pays for icons TWICE: 154 glyph bodies are ALSO server-rendered inline into
 *     `index.html` (874KB raw / 115KB gzip), because these are leaf components inside client
 *     components. The JS copy exists only so React can hydrate what the HTML already drew.
 *
 * ⚠️ THREE STRUCTURAL FIXES WERE TRIED FIRST AND ALL THREE FAILED, WHICH IS WHY THIS IS A SPRITE
 * AND NOT A CLEVERER MODULE LAYOUT. Splitting the file into 243 per-glyph modules behind a
 * re-export barrel: still one chunk, 630,855 bytes (+4KB). Adding the barrel to
 * `optimizePackageImports`: byte-identical. Tree shaking removes unused EXPORTS; it does not
 * decide CHUNK boundaries, and the chunker put this shared dependency in one common chunk every
 * time. The lever does not exist at the module level. Do not spend another day looking for it.
 *
 * ⚠️ WHY `<use>` KEEPS THE WEIGHT GRAMMAR WORKING, which is the thing that had to be true before
 * any of this was possible. The two weights are switched by `.i-rest` / `.i-on` rules in
 * globals.css, keyed off the ANCESTOR control's aria/data state. Host-document CSS cannot reach
 * inside a `<use>` shadow tree — so the classes go on the two `<use>` ELEMENTS themselves, which
 * are ordinary nodes in the host DOM. Every existing selector matches unchanged, `opacity`
 * animates on them exactly as before, and `currentColor` inherits THROUGH the shadow boundary so
 * `fill="currentColor"` in the symbol still follows the control's ink. Nothing in globals.css
 * needed editing.
 *
 * ⚠️ THE FILENAME IS STABLE AND THE HASH RIDES IN A QUERY STRING — see the block above the write
 * for why a hashed FILENAME blanks the site after a deploy. (This paragraph said the opposite
 * until 2026-08-14; a reviewer caught the generated file arguing with its own code.) `public/` is
 * served with a revalidating
 * cache header, and this file is fetched by every page on the site; an immutable name is what
 * lets the edge and the browser keep it forever and makes the second page view free. It also
 * means a glyph edit busts the URL — a stale sprite would silently draw the OLD icon set with no
 * error anywhere.
 * ══════════════════════════════════════════════════════════════════════════════════════════════
 */
const spriteGlyphs = shimRows.map(([lucide, solar]) => {
  if (BARE_MARKS[lucide]) {
    const { rest, on, why } = bareMark(lucide, BARE_MARKS[lucide], { jsx: false })
    return { name: lucide, rest, on, why }
  }
  const restStyle = DUOTONE.has(solar) ? DUOTONE_STYLE : 'outline'
  for (const style of [restStyle, 'bold']) {
    if (!available[style].has(solar)) fail(`lucide ${lucide} -> solar "${solar}" is not in the ${style} style`)
  }
  return {
    name: lucide,
    rest: layer(solar, restStyle, { jsx: false }),
    on: layer(solar, 'bold', { jsx: false }),
    why: restStyle === DUOTONE_STYLE
      ? `Solar \`${solar}\` — Bold-Duotone at rest (back shape carries .i-back), Bold while pressed.`
      : `Solar \`${solar}\` — Outline at rest, Bold while pressed.`,
  }
})

/**
 * ⚠️ `<symbol>` CARRIES ITS OWN `viewBox`, AND OMITTING IT IS THE CLASSIC SPRITE BUG. A `<use>`
 * of a symbol without one inherits the HOST svg's coordinate system, which happens to be the same
 * `0 0 24 24` here — so it would look correct today and silently break the first time a call site
 * renders at a different box. Stated because "it works" is not evidence in a generated file.
 */
const symbolsFor = (glyphs) => glyphs
  .map((g) =>
    `<symbol id="${g.name}-r" viewBox="0 0 24 24">${g.rest}</symbol>` +
    `<symbol id="${g.name}-o" viewBox="0 0 24 24">${g.on}</symbol>`)
  .join('')

/**
 * ⛔ TWO SPRITES, AND THE SPLIT IS THE WHOLE POINT — ONE FILE WAS A REGRESSION I SHIPPED.
 *
 * The first cut of this put all 486 symbols in one 185 KB file. An external `<use>` target is
 * fetched at Chrome's `Low` priority, so on the 1.6 Mbps / 4x-CPU profile this audience actually
 * has, that file did not finish until 5.9–7.3 s — and at 2.2 s there were 310 `<use>` elements
 * with a ZERO-SIZE BOX. The bottom nav rendered as five bare text labels and cards had no heart or
 * location glyph, while the text and photographs were fully painted. Measured, not theorised.
 *
 * The four highest-traffic routes reference 39 of the 243 glyphs on first paint
 * (scripts/critical-icons.mjs, and that list is measured from the DOM, not curated). So the core
 * file carries those and the rest defer. Measured saving: ~155 KB off every page load, home `load`
 * 8,138 → 5,722 ms.
 *
 * ⚠️ EACH COMPONENT CARRIES ITS OWN SPRITE URL, so a MIS-PARTITIONED GLYPH COSTS ONE EXTRA REQUEST
 * AND NEVER A BLANK ICON. There is no lookup to miss and no fallback to fail. That property is what
 * makes it safe for the critical list to be slightly wrong, and it must survive any refactor here —
 * do not collapse it into a shared default sprite.
 */
const CRITICAL = new Set(CRITICAL_GLYPHS)
for (const name of CRITICAL) {
  if (!spriteGlyphs.some((g) => g.name === name)) {
    fail(`critical-icons.mjs lists "${name}", which is not a glyph this generator emits`)
  }
}
const coreGlyphs = spriteGlyphs.filter((g) => CRITICAL.has(g.name))
/**
 * ⛔ `rest` IS EVERY GLYPH, NOT THE COMPLEMENT — AND THE OVERLAP IS THE WHOLE POINT.
 *
 * It was the complement until 2026-09-06, and that made PROMOTING a glyph to the critical list a
 * silent, delayed way to blank an icon. The path `/icons/glyphs-rest.svg` is stable by design (the
 * note below explains why a hashed FILENAME is worse), so HTML that still asks for
 * `glyphs-rest.svg?v=<old>#Pause-r` is answered from the NEW file — which, under a complement
 * partition, no longer contains `Pause` because this build just moved it into core. A `<use>` whose
 * target id is missing draws NOTHING.
 *
 * ⚠️ AND A CLOUDFLARE PURGE CANNOT SAVE IT. The 6-hour edge TTL is only half the exposure: the
 * other half is every browser and every Capacitor WebView already holding that HTML, including an
 * app a user has had open across the deploy. A purge does not reach those. The 2026-08-14 rename
 * nearly blanked the site through the same hole and needed two reviewers to catch.
 *
 * Making `rest` a SUPERSET closes it permanently: no future edit to critical-icons.mjs can remove a
 * symbol from the file that older markup points at. The cost is ~33 KB gzip on pages that fetch the
 * deferred sprite at all — never on the home page, which since this change fetches only core.
 */
// ⚠️ A COPY, NOT AN ALIAS. `restGlyphs = spriteGlyphs` would hand two names to one array, so any
// later in-place sort or splice on either would silently reshape the other (external review).
const restGlyphs = [...spriteGlyphs]

const wrap = (glyphs, hash) =>
  `<svg xmlns="http://www.w3.org/2000/svg"><!-- content ${hash} -->` +
  `<!-- GENERATED by scripts/gen-icons.mjs — do not edit. Solar Icons by 480 Design, CC BY 4.0; see NOTICE.md. -->` +
  symbolsFor(glyphs) + `</svg>`

const hashOf = (glyphs) => createHash('sha256').update(symbolsFor(glyphs)).digest('hex').slice(0, 12)
const coreHash = hashOf(coreGlyphs)
const restHash = hashOf(restGlyphs)

/**
 * ⚠️ STABLE PATH + A HASH IN THE QUERY, which is what makes both failure modes impossible at once.
 *   · A hashed FILENAME 404s out of edge-cached HTML after a deploy → `<use>` draws NOTHING.
 *   · A bare stable name is cached by the BROWSER for up to max-age, so fresh HTML naming a glyph
 *     added in this build would resolve against yesterday's sprite and that ONE icon would be blank.
 *     A Cloudflare purge does not reach a browser cache.
 * A query string is not part of the file path, so the server answers it from the same file — cached
 * HTML asking for `?v=<old>` still gets a real sprite — while a CHANGED query is a different cache
 * key in the browser, so a new glyph is fetched immediately. Neither hole is open.
 * ⚠️ The two files hash INDEPENDENTLY: editing a deferred glyph must not bust the core file that
 * every page preloads.
 */
const coreUrl = `/icons/glyphs-core.svg?v=${coreHash}`
const restUrl = `/icons/glyphs-rest.svg?v=${restHash}`

// Sweep CONTENT-HASHED sprites left by an older revision of this script. ⚠️ Deliberately NOT
// `glyphs.svg` — see the transitional write below.
for (const f of readdirSync(OUT)) {
  if (/^glyphs\.[0-9a-f]+\.svg$/.test(f)) rmSync(join(OUT, f))
}
writeFileSync(join(OUT, 'glyphs-core.svg'), wrap(coreGlyphs, coreHash))
writeFileSync(join(OUT, 'glyphs-rest.svg'), wrap(restGlyphs, restHash))

/**
 * ⛔⛔ THE TRANSITIONAL FULL SPRITE — DO NOT DELETE THIS UNTIL THE HTML CACHE HAS TURNED OVER.
 *
 * The single-file sprite shipped at `/icons/glyphs.svg?v=<hash>`, and eno.vn edge-caches its HTML
 * for six hours (`s-maxage=21600`). So for six hours after this deploy, real visitors are served
 * HTML that references THAT path. Splitting the file without leaving it behind removes it from the
 * image, every `<use>` 404s, and a `<use>` whose target 404s draws NOTHING — blank icons across the
 * entire site, with a green build and no error anywhere.
 *
 * ⚠️ I WROTE THE COMMENT WARNING ABOUT THIS AND THEN DID IT ANYWAY. The rule at the head of the URL
 * block — "a stable name cannot 404" — was written for exactly this hazard, and the first cut of
 * the split changed the name regardless; the sweep regex above even deleted the old file. Two
 * independent reviewers caught it. This write is the fix: old HTML keeps resolving, new HTML uses
 * the split pair.
 *
 * ⚠️ REMOVING IT IS A SEPARATE, LATER COMMIT. Safe once no cached HTML references it — i.e. at
 * least 6 hours after the deploy that ships the split, and after a Cloudflare tag purge of eno-public.
 * Until then it costs 185 KB of disk in the image and ZERO bytes to any visitor, because nothing
 * in the current build points at it.
 */
writeFileSync(join(OUT, 'glyphs.svg'), wrap(spriteGlyphs, hashOf(spriteGlyphs)))

const shimBody = spriteGlyphs
  .map((g) => `/** ${g.why} */\nexport const ${g.name} = (p: IconProps) => ` +
    `<Glyph {...p} n="${g.name}" s={${CRITICAL.has(g.name) ? 'C' : 'R'}} />`)
  .join('\n')

writeFileSync(
  join(ROOT, 'src/components/ui/icons.tsx'),
  `// GENERATED by scripts/gen-icons.mjs — do not edit. Run \`bun run icons\`.
//
// A drop-in replacement for the lucide-react imports this app used to make, drawn with official
// Solar v2 (Outline). Call sites are unchanged except for the import path; the name -> glyph
// mapping, and every judgement call behind it, lives in scripts/lucide-solar-map.mjs.
import type { SVGProps } from 'react'

/**
 * lucide's prop shape. \`size\`, \`strokeWidth\` and \`absoluteStrokeWidth\` are accepted for source
 * compatibility; the first sets the box, the other two are INERT because Solar's Outline weight is
 * a filled outline with no stroke to widen. They are kept so a call site passing
 * \`strokeWidth={STROKE_UI}\` still compiles.
 */
export type IconProps = Omit<SVGProps<SVGSVGElement>, 'ref'> & {
  size?: number | string
  strokeWidth?: number | string
  absoluteStrokeWidth?: boolean
}

/**
 * "A component that renders an icon", used wherever icons are passed around.
 *
 * ⚠️ NAMED IconComponent SINCE 2026-08-16, NOT LucideIcon. It never rendered a lucide glyph —
 * this app moved to official Solar v2 on 2026-08-12 and lucide-react is not a dependency — but the
 * type kept the old vendor's name, so every signature in the app claimed a library that is not
 * installed. Owner: "remove all lucide icons we use solar only". There were none left to remove;
 * this is the vocabulary catching up with the drawings.
 *
 * ⛔ RENAMED HERE, IN THE GENERATOR, BECAUSE src/components/ui/icons.tsx IS GENERATED AND
 * GITIGNORED. Editing the emitted file renames it only until the next build regenerates the old
 * name and breaks tsc across every file that imports it. A generated file can only be changed
 * through its generator — this repo has been bitten by exactly that before.
 *
 * ⚠️ NO BACKTICKS ANYWHERE IN THIS COMMENT. It lives INSIDE the template literal that emits the
 * shim, so one backtick ends the literal and the generator dies with "missing ) after argument
 * list" — which is precisely how the first version of this note failed.
 */
export type IconComponent = (props: IconProps) => React.ReactElement

/**
 * The two sprites every glyph draws from. Both content-stamped, both safe to cache for a year.
 *
 * ⛔ \`ICON_SPRITE_CORE\` CARRIES THE 39 GLYPHS THE FOUR BUSIEST ROUTES PAINT ON ARRIVAL, and it is
 * the ONLY one \`src/app/layout.tsx\` preloads. The deferred file is fetched lazily by the browser
 * when a \`<use>\` in it is first rendered — which for most pages is never.
 * ⚠️ Do NOT preload the deferred file "to be safe": that reinstates exactly the 185 KB on the
 * critical path this split exists to remove.
 */
export const ICON_SPRITE_CORE = '${coreUrl}'
export const ICON_SPRITE_REST = '${restUrl}'

/** Back-compat alias — the core file is what any single-sprite caller wants. */
export const ICON_SPRITE_URL = ICON_SPRITE_CORE

const C = ICON_SPRITE_CORE
const R = ICON_SPRITE_REST

/**
 * ⚠️ TWO \`<use>\` ELEMENTS, NOT ONE, AND THE CLASSES MUST STAY ON THEM.
 *
 * \`.i-rest\` / \`.i-on\` are switched by globals.css from the ANCESTOR control's aria/data state.
 * Host CSS cannot cross into a \`<use>\` shadow tree, so the two weights have to be two real nodes
 * in the host document — which these are. Collapsing this to a single \`<use>\` and swapping
 * \`href\` would need JavaScript per state change and would lose the opacity crossfade entirely.
 *
 * ⚠️ \`s\` IS THE GLYPH'S OWN SPRITE URL, PASSED PER COMPONENT RATHER THAN READ FROM A SHARED
 * CONSTANT. That is what makes the critical/deferred partition fail safe: a glyph placed in the
 * wrong file still resolves, it just arrives with the other request. There is no lookup to miss.
 *
 * \`fill="none"\` on the host \`<svg>\` and \`fill="currentColor"\` inside each symbol: colour
 * inherits through the shadow boundary, so an icon still takes its ink from the control.
 */
function Glyph({ size = 24, strokeWidth: _sw, absoluteStrokeWidth: _asw, n, s, ...rest }: IconProps & { n: string; s: string }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      {...rest}
    >
      <use className="i-rest" href={\`\${s}#\${n}-r\`} />
      <use className="i-on" href={\`\${s}#\${n}-o\`} />
    </svg>
  )
}

${shimBody}
`
)

// ── attribution ──────────────────────────────────────────────────────────────────────────────

const pkg = JSON.parse(readFileSync(join(ROOT, 'node_modules/@solar-icons/static/package.json'), 'utf8'))

/**
 * ⚠️ THE LICENCE OBLIGATION IS PART OF THE ARTEFACT. Solar is CC BY 4.0: we may ship it
 * commercially and modify it, in exchange for crediting the creator, linking the licence, and
 * saying that we changed it. A NOTICE that loses any of those three makes the SVGs beside it
 * unlicensed, so `category-art.test.ts` asserts on this text rather than trusting a habit.
 *
 * The digest is over the exact source bytes this run read — the only thing tying the files here
 * to the release they claim to come from.
 */
const digest = createHash('sha256')
for (const style of Object.values(STYLE)) {
  for (const icon of [...CATEGORIES.map((r) => r.icon), ...UI.map((r) => r.icon)].sort()) {
    digest.update(readFileSync(join(SRC, style, `${icon}.svg`)))
  }
}

// Atomic for the same reason as the SVGs: CC BY 4.0 obliges the attribution to travel WITH
// the artwork, so a truncated NOTICE beside 114 fresh icons is a licensing problem rather
// than a cosmetic one. ⚠️ This removes the TORN-WRITE case only: the SVGs are written first, so
// an interruption between the two phases still leaves fresh icons beside the previous notice.
// That window is one process tick and self-heals on the next run; a torn file does not.
const noticePath = join(OUT, 'NOTICE.md')
writeFileSync(
  noticePath + '.tmp',
  `# Icon attribution

The SVGs under \`public/icons/\` are GENERATED — do not hand-edit them, run \`bun run icons\`.

## Credit

**[Solar Icons](https://solar-icons.vercel.app/)** by **480 Design**, licensed
**CC BY 4.0** — https://creativecommons.org/licenses/by/4.0/
Obtained through the \`@solar-icons/static\` package (version ${pkg.version}), whose packaging
code is MIT. The icon artwork itself is CC BY 4.0 and that is the licence these files carry.

## Changes made

These files are **modified** copies of the originals. \`scripts/gen-icons.mjs\` renames each
glyph to an app-facing name, removes Solar's own \`class="solar solar-<name>-<style>"\` and the
inert root \`stroke-width\`, and collapses whitespace between elements. No geometry and no colour
is altered — every path keeps its original \`d\` and its \`fill="currentColor"\`.

## What is used

Two of Solar's six styles, carrying the app's idle/active grammar:

| directory | Solar style | used for |
|---|---|---|
| \`rest/\` | Outline | a category tile at rest |
| \`selected/\` | Bold | a category tile selected |
| \`ui/rest/\` | Outline | a UI control at rest |
| \`ui/selected/\` | Bold | a UI control active |

Every file paints with \`currentColor\` and carries no baked colour, so the ink follows the
element's own colour in both themes. \`scripts/gen-icons.mjs\` holds the name mapping and the
reasoning behind each choice.

<!-- provenance:begin -->
    source   @solar-icons/static@${pkg.version}
    styles   ${Object.values(STYLE).join(', ')}
    glyphs   ${CATEGORIES.length} category tiles + ${UI.length} UI glyphs
    sha256   ${digest.digest('hex')}
<!-- provenance:end -->
`
)
renameSync(noticePath + '.tmp', noticePath)

console.log(`✓ wrote ${written} SVGs (${CATEGORIES.length} category tiles + ${UI.length} UI glyphs, x2 weights)`)
console.log(`  ${OUT}/{rest,selected}/            category tiles`)
console.log(`  ${OUT}/ui/{rest,selected}/         UI glyphs`)
