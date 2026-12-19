# eno.vn design language — the canon

This is the single source of truth for UI styling. `scripts/design-lint.mjs`
(runs in `npm run lint` and at the head of `npm run build`) enforces the banned patterns
below — a violation fails the build. When a rule here conflicts with older code,
this document wins.

Some rules are **ratchets** rather than bans: the lint counts a pattern the canon has moved
past (hand-built button spinners, hand-sized ✕ glyphs, off-ladder icon sizes, page `<h1>`s off
the heading ramp, the arbitrary `var()` spelling of a house easing curve, type under 13px,
tracked capitals) and fails only when the count **rises**. The existing sites are debt with a
number on it; migrate one when you are in its file, then lower the baseline in `RATCHETS` in the
same change.

Identity in one line: **flat white marketplace — one white canvas (#ffffff) on every surface,
an ink ladder (#141414 / #3d3d3d / #5e5e5e), ONE accent (#0060df, press #004bb0) for actions,
links, active and focus, prices in ink, grey fields (#f3f3f3) instead of tints, a closed type
scale, 8/12/16 corners and 16px photos, sentence case, spring motion — framed by a white header (in a phone browser, the post
flow's task bar instead — §1) with
a 40px grey search tile beside the 40px mark and a docked white tab bar of five labelled tabs, one primary + one secondary button, white
hairline chips — field-grey filled in a phone feed's control strip, selected grey (`line-strong`), never ink or blue — (a clipped one at the edge says the row swipes).**

⚠️ **The 2026-11-14 redesign is owner-approved** (cook r05: *"after this cook round build all best
options and deploy"*). It reversed, in one change: the blue wash floor (09-18 / 09-19) → white; the
FINN brand blue #0a66c2 → #0060df; the commerce orange on price and Post (09-18) → ink price and the
accent; the resting wells (`tint` / `muted`) → field grey (the blue selection tints follow once selection is ink — reversed
2026-11-17, owner: "Grey everywhere": selection went grey, not ink, §2); muted
#595959 (11-12) → #5e5e5e; 12px card meta (11-05) → the 13px meta role; tiers `lg` 10 → 8 and `2xl`
18 → 16; the photo corner 8/14 (10-18) → 16/20; tracked capitals → sentence case; and the CHROME: the floating
pill tab bar + its tinted capsule + the orange-plated Post coin (09-26 / 09-18) → a docked white bar, muted glyphs, the
accent bold cut, an ink add-circle; the phone header's bare tint field (10-18) → a 44px raised white pill beside a 36px
mark (itself reversed in round 13, 2026-11-17: a flat 40px grey tile beside a 40px mark — §4, "The header is 56px"); the tinted chip with a brand-tint selection (10-18) → white + hairline, ink fill selected (itself reversed 2026-11-17, owner:
"Grey everywhere" — selected is the grey `line-strong`, §2) (the clipped tile / pill
stays the swipe cue, 11-05 / 11-12: a whole-chip fit was tried and dropped in review); the grey `secondary` button → the ink
outline. Kept: the flat
canvas (07-24), popover = canvas (07-13), header = page (09-19), two weights (08-13), no slashed
zero (08-12), uncompensated tiers with only the photo corner compensated (08-09 / 10-18), pills
never squircled, the SEO topic · place lines (08-05), the z ladder, Base UI.

---

## 1. Type scale

**Typeface: Open Runde, for English AND Vietnamese** (confirmed against `src/app/globals.css`
and `src/app/[lang]/layout.tsx`, 2026-09-30 — owner decision O-01). It is self-hosted as four
static cuts behind `--font-open-runde`; `html[lang="vi"] body` keeps the same family because
Open Runde draws every Vietnamese glyph (verified per-glyph). Inter and Be Vietnam Pro are
**retired** — any brief, plan or DESIGN.md that names them is stale. One family, both languages.

**A CLOSED SCALE OF ROLES (owner-approved 2026-11-14).** One class is the whole role — size, line
height, and for headings and prices the tracking and the 700 weight (`@theme { --text-t-* }` in
globals.css; a caller's `leading-*` / `tracking-*` / `font-*` still wins). Nothing in between.

| Role | Utility | Size / line | Tracking · weight | Use for |
|---|---|---|---|---|
| display | `text-t-display` | 28 / 34 | -0.025em · 700 | the one big line of a screen; page titles keep the fluid `.h-display` (28 → 40) |
| title | `text-t-title` | 26 / 32 | -0.02em · 700 | no surface since build 7 (2026-11-15): the rental sheet's H1 is `t-h2` now and its price the `t-figure`; kept registered |
| figure | `text-t-figure` | 32 / 40 | -0.03em · 700 | a listing's price on a phone — the page's one display element on the goods sheet (`src/lib/goods-sheet.ts`) and the rental sheet (`src/lib/rental-sheet.ts`) |
| h2 | `text-t-h2` | 22 / 28 | -0.02em · 700 | section headings (through `SECTION_TITLE`) |
| h3 | `text-t-h3` | 17 / 24 | 700 | sub-headings, a card group's title |
| price | `text-t-price` | 17 / 22 | -0.015em · 700 | a price, in ink |
| card | `text-t-card` | 15 / 20 | — | a card's title line |
| body | `text-base` | 16 / 24 | — | running text, PDP description; the long-form guides' prose steps to `text-lg` from `lg` (2026-11-07) |
| small | `text-sm` | 14 / 20 | — | UI default — inputs, list rows |
| label | `text-sm font-bold` | 14 / 20 | 700 | field labels, row titles |
| button | `text-base/5 font-bold` | 16 / 20 | 700 | buttons |
| meta | `text-t-meta` | 13 / 18 | — | meta, captions, chip labels, the SEO topic · place line — **the smallest type in the UI** |

- **Nothing smaller than 13px.** `text-xs` (12), `text-2xs` (11) and `text-3xs` (10) are not on the
  scale; design-lint ratchets them (`sub13Type`, 1,002 sites outside admin on 2026-11-14), so the count
  only falls as each area moves its surfaces to `text-t-meta`. Admin is EN staff chrome and exempt.
- **The `t-` prefix is load-bearing:** `text-price`, `text-card` and `text-body` are COLOUR utilities.
  `lib/utils.ts` teaches tailwind-merge the six names and design-lint's `NON_COLOR` lists them; a
  seventh role joins both.
- **Vietnamese:** the roles read their values through `var()`, so if the 22/28 or 17/22 line box ever
  clips a stacked mark (Ổ, Ấ, Ẫ) under `overflow: hidden`, the fix is one `html[lang="vi"]`
  line-height override for that role alone.
- **No tabular figures:** Open Runde ships no `tnum` (its GSUB is `aalt case frac locl ordn zero`), so
  `font-variant-numeric: tabular-nums` would do nothing; the fallback faces are tabular already.

**Sentence case.** No `uppercase` transform and no `tracking-wide/-wider/-widest` on a UI label: the
EN and VI copy is already sentence case, and capitals were what clipped Vietnamese marks (ĐỐI TÁC).
`first-letter:uppercase` is sentence case and stays. Exempt: admin, the OG cards, the wallet's
token ticker. design-lint ratchets the rest (`trackedCaps`).

**Banned:** arbitrary font sizes (`text-[9px]`, `text-[10px]`, `text-[11px]`,
`text-[12px]`, `text-[13px]`, `text-[15px]`, …) — pick a role.

**D-TYPE — two size rules (owner, 2026-09-30: "do what's recommended", plan row O-39):**

- ⚠️ **Card meta is the meta role since 2026-11-14** (`text-t-meta`, 13/18 in `muted-foreground`; owner-approved,
  reversing the 11-05 12px `ink-4` below — `CARD_META` in `src/lib/card-text.ts`; from `lg` it stays 14/20 in `body`, the
  2026-11-07 desk-distance bump). History: **card meta was 12px at every width from 2026-11-05, in `ink-4`** (UI climb: 11px `muted-foreground` read as tiny and faint on a desktop, three judges' rounds running). Until then the row was `text-xs sm:text-2xs`:
  12px below `sm`, 11px from `sm` up, where the row carries four facts instead of two. It is a
  single truncating line, so it never wraps — measured on the dev feed at 360/390, 0 wrapped rows
  in EN and VI, light and dark. Truncation does rise (home at 390: 4 → 21 of 28 rows;
  `/c/rentals` at 390: 19 → 27 of 48; 360 was already truncating 22/28 and moved by one); what
  gets clipped is the city tail (", Hồ Chí Minh"), not the ward. Buy width back with a shorter
  location string, not by shrinking the type again.
- **A section heading is always larger than the card price.** `SECTION_TITLE` (section-title.ts —
  shared by every Shelf, category-rails and the home feed heading) is `text-xl sm:text-2xl max-sm:text-t-h2`,
  against the card `<Price>`'s `text-t-price` (17/22 at every width since 2026-11-14; it was
  `text-base sm:text-lg`): 22 > 17 on phones (20 until 2026-12-19), 24 > 17 from `sm` (raised 2026-11-05). Raise the price
  and you raise the heading in the same change. A listing page's own sections (`PDP_SECTION_TITLE`, 17 below `md`) head
  text, not cards, so they sit outside this rule.
  The listing page's own section `<h2>`s (Description, Details, Location, a rental's Costs and
  Amenities, Buyer reviews) took the same `SECTION_TITLE` from 2026-11-09 to 2026-12-19.
- ⛔ **TWO SECTION SIZES ON A PHONE (owner, 2026-12-19: "do all" — the near-miss audit, hub #r22 / q41).** A rendered
  audit of 13 live pages found five phone section sizes (17, 18, 20, 22, 28) and pairs two pixels apart on one page (the
  home lanes at 22 over "Recommended" at 20; a rental's 22px title over its 20px sections). Now, below `sm`:
  · **a page section is `t-h2` (22/28)** — `SECTION_TITLE` carries `max-sm:text-t-h2` itself (shelves, the home feed
    heading, category rails; the lead lane keeps its `t-display` through `SECTION_TITLE_FROM_SM`), and a content page's
    `h-section` / `h-title` h2 takes the `h-phone-section` class (globals.css; Help, the Rent Index, category text, landing
    pages, guides). A utility cannot do it there: both heading classes are unlayered.
  · **a listing page's own sections are `t-h3` (17/24)** — `PDP_SECTION_TITLE` (section-title.ts; the goods sheet's
    since 2026-11-14), every listing type; 24px semibold from `md`. The shelves under them keep `SECTION_TITLE`.
  From `sm` (`md` for the listing sections) every size is what it was. App screens (dashboard, developers, the post flow)
  keep their `h-section` 18: their titles are 20, and a 22px section would outrank them.
- **No figure at 30 (2026-12-19, q41.5).** A listing's price and the Rent Index figures are `text-t-figure` (32/40) at every
  width; `text-3xl` sat between the 28 and 32 steps. A small label beside a figure resets `tracking-normal` —
  the "≈ $" in price.tsx, a shrunk unit in its caller's class (`SHEET_PRICE_UNIT`, `WIDE_UNIT`): letter-spacing inherits as
  a length, so the figure's −0.03em reached a 16px "/ month" at −0.96px. A unit at the figure's own size keeps its tracking.

**The card text block (owner-approved 2026-11-14, cook r05) — `src/lib/card-text.ts`, ONE set of strings for
`<ListingCard>`, the SEO tile and `<ListingCardSkeleton>`.** 10px under the photo, 2px between lines, inset onto the 12px
gutter on a phone: the **price** `text-t-price` (17/22, −0.015em, 700, ink) at every width — 17 is the ceiling, 18 wraps
"65,000,000 đ ≈ $2,535" in a 189px card; the **≈ $** `text-t-meta` (13/18) muted, 4px after it (`body` from `lg`); the
**title** `text-t-card` (15/20) regular in `ink-3`, one truncating line; the **meta** line `text-t-meta` muted, 2px above
it; a struck **"was"** price the meta role, regular, muted. A phone body is 76px (10 + 22 + 2 + 20 + 2 + 2 + 18), and the
skeleton's bars are those line boxes (`CARD_LINE_PX`; card-text.test.ts ties them). Over the photo nothing but white plates
(§3, *The photo plate*); no "Just in" chip.

**Teacher cards lead with the name (owner, 2026-11-12, "go all").** A teacher `<ListingCard>` reads
name → rate → proof → info line, in DOM order. Since the teachers part of the redesign (owner-approved 2026-11-14, cook r04;
`src/lib/card-text.ts`) and build 7 (owner-approved 2026-11-15, cook r07): the name the h3 role, `text-t-h3` 17/24 bold ink
(`tracking-tight` on a phone; 18/24.75 from sm), its tick 16px in the success green; the rate the name's lockup —
`TEACHER_RATE` 16/22 bold ink on a phone (16/20 from sm), its unit a 13 muted regular label (`TEACHER_RATE_UNIT`), "Rate on
request" 14 muted regular in the same 22px slot (`TEACHER_NO_RATE`; 16/20 bold muted from sm); the **proof line** ("build 2",
2026-11-12: the teacher's 1–2 strongest self-stated facts, "CELTA · 5–10 yrs", ≤ 22 characters — `src/lib/teachers/card-proof.ts`,
never a tick) `TEACHER_PROOF` 14/20 ink-2 in ONE fixed slot: a card with no proof holds its reserve there (a no-break space,
`aria-hidden`), so the place lines of a row sit at one height; the info line top-aligned (no `mt-auto`, no top padding). Every
teacher body is one height — 100px on a phone (10 + 24 + 2 + 22 + 2 + 20 + 2 + 18) — and `<ListingCardSkeleton teacher>`
draws name 24 · rate 22 · one 20px line · meta 18. On a phone the text keeps the 8px left inset onto the 12px gutter and runs
to its photo's right edge (`TEACHER_BODY`). /c/teachers' grid keeps 24px between rows on a phone, and its title block has no
hairline of its own there. The info line's facts are unchanged. Every other card keeps the 09-13 price → title → info line
format.

**The teacher profile (owner-approved 2026-11-14, cook r04).** Below lg the header is one grid: a 96px portrait (72 under
360px) | the name, the page's one display object (`text-t-figure` 32/36 since build 7, 2026-11-15; balanced) over its "Identity verified" tick (a BadgeCheck in
the success green, the label 700 14 ink, no pill) | the share glyph on a 44px target; then at the full width the headline, the
facts, and the rate (24/28 bold since build 7, "/ hour" a 15 muted label) with "Contact teacher" on one row — the profile's one primary on a phone,
pinned once it scrolls away. Then the video (its heading for screen readers only; since build 7 a poster with a white play disc
and its length on a white plate until the first tap, never autoplay), Teaching (label | value rows on hairlines, 7rem labels,
16px values; subjects as wrapped chips since build 7 — `bg-tint`, 32px, `rounded-lg`, 14 ink — every other row words), the cover week (free = `bg-success/10` with a check, closed = the field's well,
32px slots in 44px rows) with "Can travel to" as a row and the cover ask as a link under it, About, Experience (row titles the
h3 role), Qualifications, and last the counsel panel (the field `bg-tint`, `rounded-xl`, `p-4`, 14px ink-2: the identity sentence
behind a success-green shield, how contact details are shared behind a lock — 20px glyphs, 12px before the words, since build 7
— then "Message teacher" as the panel's full-width cta; the pinned bar stands down while the panel is in view). Section heads are the h2 role at every width. From lg the two columns, the sticky contact
column with both buttons and the identity sentence under the header are as they were.

**Question lines** — "Need a cover teacher? See who is free", "Looking for a teaching job? Jobs › Teaching", the guide, the
teacher-profile and post-job lines, "Post your service": the question `text-sm text-muted-foreground`, the answer an inline
link `font-bold text-accent-foreground underline decoration-1 underline-offset-3`, no arrow (owner-approved 2026-11-14; all six
change together).

**Page titles sit on the heading ramp.** A page's `<h1>` is `.h-display` (28→40px — landing,
category, SEO, /post; the phone exceptions below) or `.h-title` (20→24px — app screens) — `.h-greeting` for the dashboard's
display-size greeting — or `sr-only` where a mobile SectionHeader carries the visible title. Reach for `<PageHeader>` (ui/page-header: title +
meta line + actions) rather than hand-typing `text-xl font-bold`; that is how eight different
h1 styles happened. The PDP headline is the one owner exception (price-first). design-lint
ratchets the rest (`h1-off-ramp`).

**Phone exception — the category page's H1 is one line (owner, 2026-10-18: products first on a
phone's first screen).** Below `sm` the `/c/*` H1 keeps `.h-display` but takes the title step's
size — `--text-display` re-pointed at `--text-title` on the element (`(index)/layout.tsx`), never a
`text-*` utility, which the unlayered class would beat — and holds one line, a long headline
truncated (the whole H1 stays in the HTML). Its lede is one line there too, with "Show more".

**Phone exception — the post flow's task bar (owner-approved 2026-11-16, hub Q22; cook r12 post-r12c).** On `/post` and
`/listings/<id>/edit`, below `sm` in a browser (the `post-bar` variant in globals.css: never the store apps, never the
success screen), the white header stands down and the wizard's own 56px task bar frames the page: a bare ✕ (Exit) at the
start and the H1 centred on one line at 17px, truncated. The H1 keeps `.h-display` and takes its size the `/c/*` way —
`--text-display` re-pointed at `--text-t-h3` on the element (`post-wizard.tsx`), no `text-*` utility — and keeps its own
700 (the stills' 600 has no cut: the family ships 400 and 700, so `font-semibold` is 700 here). Its 56px line and −0.01em
tracking stay `!` utilities: `.h-display` writes both as literal values, so there is no variable to re-point, and a
layered utility cannot otherwise beat the unlayered class.

**No kicker eyebrows.** A small uppercase label that restates the heading under it ("Error
404", "New") is retired (owner, 2026-08-05). The survivors are the SEO *topic · place* lines
("Housing · Vietnam"), which carry the place the heading does not; design-lint allowlists
those files (`EYEBROW_ALLOW`) and refuses the class anywhere else. Since 2026-11-14 `.eyebrow` is
the meta role in sentence case (13/18, regular, no tracking) and its colour is `muted-foreground`
— the accent is never a label.

The `:root` vars `--text-display/title/section/body/small/caption` are the
**prose scale** for long-form content pages (guide/terms/privacy). They are
consumed by CSS rules in `globals.css` only — never as utilities in markup
(`text-body` in markup is the *color* utility, neutral-600).

## 2. Radius

⛔ **NO SQUIRCLES, NO ROUNDED-SQUARE TILES (owner, 2026-11-24, hub round 16 Q24 "yes": "move away from squircle since
its cliche and tells ai slop", YouTube's November 2026 app as the reference).** Photos are square-cut (4px on cards that
swipe; 0 in every phone card grid, which runs edge to edge — Q27, listing-grid.ts `edge-grid`), cards and panels 6px, **every button a capsule** (`ui/button.tsx`
base `rounded-full`; a caller that is a row or a tile names its own corner), icon discs circles. `corner-shape` is
gone from globals.css; do not bring it back.

Tiers: **6 / 6 / 6 / full, photos 4** — every box 6px, every control a capsule. Pick by element role, not by taste.

| Utility | Value | Use for |
|---|---|---|
| `rounded-full` | pill | **every button (the Button base)**, circles, pills, chips, badges, avatars, icon buttons, rail tiles, the phone search field |
| `rounded-media` | 4px | **EVERY photo, at every size** — `<ListingCard>`'s photo (and its root + card link, so press and focus follow it), its skeleton, the SEO tile, the post wizard's Preview, the map-mode list, the dashboard grid cover (`rounded-t-media`, with its frame), the native shell's `.ph`. ⏳ The PDP gallery and banners move onto it in the redesign's next step (cards and photos), so a 16px squircle never sits beside the 20px one |
| `rounded-2xl` | 6px | cards, panels, dialogs, popovers, menus, sheets' tops, non-photo surfaces ≥ ~96px, and a Button that is a row |
| `rounded-xl` | 6px | inputs, selects, textareas, a tile a caller names (buttons are capsules) |
| `rounded-lg` | 6px | small non-photo boxes ≤ ~64px, tiny nested boxes, compact controls ≤ ~28px tall in dense surfaces (admin tables, menu items). (The phone header's search field is a CAPSULE since 2026-11-24 — `search-tile`, hub round 16 Q24; it was this tier.) |

**Banned:** bare `rounded`, `rounded-sm`, `rounded-md` (map: tiny element →
`lg`, control → `xl`). Directional variants (`rounded-t-*` for sheets/drawers)
follow the same tiers.

⚠️ **This table contradicted itself until 2026-08-09** and the contradiction had a
consequence, so it is worth naming. `2xl` said "images ≥ ~96px" while `xl` carved out
"listing-card media" by name — and the card image is 179px, so the two rules gave
opposite answers about the single most-repeated surface in the product. The carve-out
won in code, which is how the app's most-seen photo ended up at the same 9px corner as a
menu item. **The size rule is the rule; there is no per-component exception.** If a
component ever needs one, it needs a reason written next to it, not a second row here.

⚠️ **`rounded-media` is a ROLE row, not a per-component exception — and it reverses the
2026-08-09 placement of the card photo on the 2xl tier, on the owner's word** (2026-10-18:
"the product cards should have minimal squircle corners … facebook marketplace style").
Facebook's mobile grid clips its photos at 8px; at 18px eno's tile read soft and app-like.
It is the one corner every listing/product photo tile wears, whatever its size, so a tile
never changes shape between its skeleton, its loaded card, its preview and its offline shell.
It is also the one **compensated** radius: an `@theme static` token (never `@theme inline`,
which would bake the value in), 16px round everywhere and raised to a 20px squircle inside
globals.css's `@supports (corner-shape: squircle)` block (it was 8 / 14 until 2026-11-14, measured
≤ 0.16px apart), so Safari/iOS show 16px round today and switch to the squircle by themselves when
WebKit ships `corner-shape`. Floating panels stay on their tiers. `lib/utils.ts` teaches
tailwind-merge the name.

⚠️ **The values are authored, not derived, and `xl` has a measured ceiling.** They were
`--radius ± 1/2/4/8` (5/6/7/9/11/15px) until 2026-08-09 — a scale 10px wide that shipped
as two shapes. `xl` cannot simply be raised: it is the overloaded tier (113 live
elements, from a 24×24 icon button to full-width panels), and CSS clamps a radius to a
pill once 2R passes the shorter side. Measured on `/`: 12px pills 4 elements, 14px pills
7, 18px pills 13. Re-measure before changing it — see the note in `globals.css @theme`.
The 2026-11-14 move (`lg` 10 → 8, `2xl` 18 → 16) only shrinks, so it cannot create a pill;
radius is paint, so nothing moves.

## 3. Color

Tokens only — never raw hex in `className` or `style`. The palette is 60/30/10:
the white canvas (`--wash-tail`, #ffffff since 2026-11-14), the ink ladder and the field grey, ONE
accent #0060df. A colour class must name a real token: Tailwind emits nothing for an unknown one
(`text-danger`, `bg-surface`), silently, so design-lint refuses it.

- **One accent (owner-approved 2026-11-14):** `brand`, `primary`, `ring`, `cta`, `info`, `verified`
  and `accent-foreground` are all #0060df in light (white on it 5.62:1, on the field 5.06:1);
  `brand-dark` / `cta-dark` #004bb0 is the press (white 7.97:1 in BOTH themes — the hover for any
  white-label accent button, `hover:bg-cta-dark`). In dark the FILLS (`primary`, `cta`) keep #0060df
  for white labels, and accent TEXT is `text-brand` (#3b8ee6, 4.98:1 on the canvas) — never
  `text-primary`, which is 3.00:1 as text there.
- **The field grey:** `tint` and `muted` are #f3f3f3 in light (the dark `tint` #262626 in dark);
  `secondary` stays #e5e5e5. **⛔ SELECTION IS GREY, NEVER INK OR BLUE (owner, 2026-11-17: "the black pressed state was
  replaced by gray all experience should follow across the app", then "Grey everywhere", /post included).** One ladder for
  every chip: rest `muted` (filled strips) or white + hairline, pressed or open one step deeper (`muted` on white, `secondary`
  in a filled strip), selected or applied `line-strong` (#d6d6d6; dark #414141), the label ink throughout (ui/chip-style
  `PILL_ON`, ui/chip, ui/badge `removable`). A WELL (the category plate's subcategories, the brand and model panels) is
  `muted`, its pick ui/segmented's: the canvas white with `shadow-sm` (dark: `line-strong`, no shadow; on a phone sheet the
  selected grey) — chip-style `WELL_*`, never the same grey as resting (WCAG 1.4.1). `accent` / `brand-50` stay defined for what is not a
  selection (links, the accent bold cut of the tab bar's current tab). Lines: `border` #ebebeb (the hairline), `input` /
  `line-strong` #d6d6d6.
- Brand ramp beyond the accent (not in the redesign, unchanged): `brand-light`, `brand-100`,
  `brand-150`, `brand-deep(er)` (fixed dark marketing panels)
- Semantic: `primary`, `accent` (+`-foreground`), `muted`, `card`, `popover`,
  `background`, `foreground`, `border`, `input`, `ring`, `destructive`,
  `success`, `warning`, `info`, `saved` (#d92d4a, a saved heart and nothing else — 4.75:1 on its
  white plate, the same in both themes)
- Neutral ramp: `ink` (headings) · `ink-2` · `ink-3` · `ink-4`
  (placeholder/meta — AA on the field) · `body` (running secondary text) ·
  `tint` (the field grey) · `line-strong` (the stronger line)
- **D-GREYS — the text greys are ONE monotonic ramp, in the same order in both themes** (owner,
  2026-09-30: "do what's recommended", plan row O-39; muted moved by the owner 2026-11-12, "go
  all"; the 2026-11-14 redesign tied it into three stops). Strongest to quietest:
  **`ink` ≥ `ink-2` ≥ `ink-3` ≥ `body` ≥ `muted-foreground` ≥ `ink-4`** — never an inversion. In
  light it is three tied stops, the redesign's ink #141414 (`ink`, `ink-2`), ink-2 #3d3d3d (`ink-3`,
  `body`) and muted #5e5e5e (`muted-foreground`, `ink-4`); dark keeps its six. `ink-4` —
  placeholder, disabled and icon ink — is never louder than real text. Measured contrast (WCAG;
  `tokens-contrast.test.ts` checks every ink on every ground, both themes):

  | Token | Light | canvas = white / field | Dark | canvas / tint / popover |
  |---|---|---|---|---|
  | `ink` | `#141414` | 18.42 / 16.60 | `#f0f0f0` | 14.80 / 13.28 / 12.60 |
  | `ink-2` | `#141414` | 18.42 / 16.60 | `#e0e0e0` | 12.78 / 11.46 / 10.87 |
  | `ink-3` | `#3d3d3d` | 10.86 / 9.79 | `#d4d4d4` | 11.38 / 10.21 / 9.68 |
  | `body` | `#3d3d3d` | 10.86 / 9.79 | `#cccccc` | 10.50 / 9.42 / 8.94 |
  | `muted-foreground` | `#5e5e5e` | 6.48 / 5.84 | `#b8b8b8` | 8.50 / 7.63 / 7.24 |
  | `ink-4` | `#5e5e5e` | 6.48 / 5.84 | `#a0a0a0` | 6.45 / 5.79 / 5.49 |

  What moved on 2026-11-14 (owner-approved): the light ramp to the three stops above (it was
  #171717 / #262626 / #404040 / #525252 / #595959 / #616161) and the grounds to white + #f3f3f3.
  What moved on 2026-11-12: light `muted-foreground` `#737373` → `#595959` (it was 4.57 / 4.74 /
  4.35, under AA on tint); dark unchanged.
  What moved on 2026-09-30: light `ink-3` `#737373` → `#404040` (it was LIGHTER than `ink-4`, identical to
  `muted-foreground`, and 4.35:1 on tint where it inks icons — under AA); dark `ink-2` `#d6d6d6`
  → `#e0e0e0` and `ink-3` `#b8b8b8` → `#d4d4d4` (dark `ink-3` sat BELOW `body` while light put it
  above). Today every stop clears AA 4.5:1 on canvas, white/popover and tint in both themes.
  No known exceptions since 2026-11-12: the two this section recorded are gone. Light
  `muted-foreground` was 4.35:1 on `tint` (the rule was "use `ink-4` for text on a tint well");
  it is 6.42:1 now, so either ink passes there. Dark `muted-foreground` (#b8b8b8) brighter than
  `ink-4` (#a0a0a0) was the one inversion; it is the order in both themes now. Move a stop and
  you re-measure and keep the order.
- **Money is ink (owner-approved 2026-11-14; the 09-18 commerce orange is retired).** `price` is
  #141414 (dark #f0f0f0), equal to `foreground`, and a price is set apart by weight and size
  (`text-t-price`, 17/22 bold), not by hue. The token stays so `text-price` still marks a price in
  markup; `cta-ink` (commerce text) is ink too and `cta-50` (the commerce tint) is transparent.
  The listing page's sticky bar price is ink too (`text-lg leading-6`, 18/24, through the token).
  An error keeps its icon or label — hue alone never carries a meaning.
- **The photo plate — one language for everything over a photo (owner-approved 2026-11-14, cook r05; it reverses
  the 2026-08-29 dark plate in light / light plate in dark).** 95% white (`--plate-fill`, solid `--plate-fill-hover` on
  a hovering pointer), an INK glyph or label (`text-on-plate`, #141414, ≥ 15:1 over any photo) and a soft shadow
  (`--shadow-plate` 0 1 4 / 18%; `--shadow-photo-badge` 0 1 3 / 14% for text pills) — the SAME in both themes: a plate
  sits on a photo, not on the canvas. Three ways in, one definition in globals.css: `<IconButton variant="overlay">`
  (`.plate-host`: the card heart and hover row, the listing page's Back/Share/Save, the lightbox, the map popup, every
  `<CloseButton variant="overlay">`), `.icon-plate` on a bare glyph (carousel and rail arrows, back-to-top), and
  `.photo-badge` for a word or count on a photo (26px, 700 13/16, tabular: Urgent, the price drop, video, "N saved",
  the listing page's photo counter and Video chip). The glyph pad is 3px (`--plate-pad`) so "glyph + 6 = button"
  holds everywhere; `.plate-lg` makes it 6px only on the card photo box (18px glyphs, `ICON_SIZE.plate`, on 30px
  plates) and the listing page's hero controls (20px on 32px). ⛔ A plate host never carries `text-white`, its own
  padding, `[&_svg]:bg-*` or a drop-shadow filter (ui/plate.contract.test.ts). The one sanctioned ink override is the
  saved heart's `text-saved` (#d92d4a, 4.75:1 on the plate). A plated control once SELECTED (the card's availability
  check once added) is `bg-plate-selected` (#d6d6d6, theme-invariant like the plate; `on-plate` #141414 on it 12.7:1) under the
  same ink — the selected grey, never the ink fill (owner, 2026-11-17: "Grey everywhere").
- **Links in running text are underlined**: a link (or a `text-brand` action) inside a `<p>` under
  `<main>` gets a 1px underline, 3px below the baseline, from globals.css's base layer — the accent
  against body text is 1.93:1, so colour alone does not mark it. A block, flex or icon-only link
  that sits inside a `<p>` takes `no-underline` at source.
- **Focus** is the accent (`ring` #0060df light, #4f97ee dark); each component keeps its own ring classes.
- `destructive` is tuned against the surface it is hardest on, not the canvas: dark
  `#f7737b` is set by the PDP safety strip (`bg-warning/10` over the canvas, 5.02:1). Text on a
  solid destructive fill is `destructive-foreground` (white light / near-black dark) — never
  `text-white`, which is 2.73:1 on the dark red. That includes the white ink a variant carries:
  a red delete is `<Button variant="destructive">`, not `variant="cta"` repainted `bg-destructive`.
  design-lint refuses both shapes (class string or Button/Badge tag).
- `popover` MATCHES the canvas in light (it is `var(--wash-tail)`, white since 2026-11-14; owner,
  2026-07-13) and lifts to `#2a2a2a` in dark. A floating surface's edge is its border + `shadow-pop`/`shadow-overlay`.
- Trust ladder: `verified`, `pending` + the tier colors on `/trust`

Every token has a `.dark` counterpart — using tokens is what keeps dark mode
free. **Allowlisted raw hex:** third-party brand marks (Google logo, payment
logos), map/canvas drawing code, `theme-color`/OG meta, email templates. The
allowlist lives in `scripts/design-lint.mjs`.

## 3b. Flat surfaces — lines, not boxes

Owner, 2026-07-24: *"minimal boxes as much as open borders with lines between elements … adapt
it to all pages … background color as uniform as possible almost no boxes."* Planned and
CONFIRMED by both external reviewers; migration plan in `docs/flat-surface-plan.md`.

**ONE canvas.** `--card` is deliberately IDENTICAL to `--background` in both themes. A panel is
not a lighter rectangle — it is content on the same surface, separated by a hairline.

- Related rows → `divide-y divide-border` (use the `ui/rows` primitive).
- Sections → a single `border-t border-border` + vertical rhythm (`RowsSection`).
- Wells and chips that genuinely need to sit apart → `tint`, never a restored card.
- ⚠️ **Never add a second general-purpose panel colour** to get depth back. A fill that is
  nearly the canvas colour is precisely the faint-box look this replaced.

**Elevation must mean something.** Surface + shadow survive ONLY where the element floats above
the page and the boundary carries information: dialog, popover/menu, toast, sticky bar, media
lightbox. Those use `popover`, not `card`. Everything in normal flow is flat.
The sticky action bar (`ui/sticky-action-bar`) is the exception that keeps the canvas: since 2026-11-14 (owner-approved,
cook r05: "the tab bar's twin … white, top hairline, soft lift") it is OPAQUE `bg-background` with its top hairline and
`shadow-bar` (0 −2 12 / 4%, the one upward shadow) — no translucency, no backdrop blur.

- **The mobile tab bar is DOCKED** (owner-approved 2026-11-14, cook r05; it was the floating pill of
  2026-09-26): full width at bottom 0, 56px + the home-indicator band it pads by (`--tabbar-inset`), opaque
  `bg-background`, `border-t border-border` and the `shadow-bar` lift — the sticky action bar's twin, no blur, no radius.
  On a touch tablet the five tabs sit centred in a `max-w-md` row. **All five labelled since 2026-11-16** (owner, hub Q12;
  it was icon-only from 09-26): each tab prints its own `aria-label` words, 11/16 (500; 600 in the accent when current)
  under its glyph, one line ending in an ellipsis (each tab `min-w-0`) — the label aria-hidden, so the name is said once.
  The 16px line is what Open Runde's stacked capitals (Ẫ Ổ Ữ) need inside `truncate`'s overflow box (a 12px one clipped
  them, and every descender); the text sits where a 2px gap over a 12px line put it. Glyph and label are BOTTOM-anchored
  (`pb-1`), so the five labels share one baseline under the 24px glyphs and the taller Post disc. Location = the accent
  bold cut (the sprite's `.i-on` on `aria-current`); idle glyphs `text-muted-foreground`. **Post = a 32px grey disc
  (`bg-tint`, `line-strong` pressed) with the bare ink + (`BarePlus`, a line mark: the mock's 16x2 round-capped bars at
  40, scaled — 12.8 x 1.6) over its "Post" label** (owner, 2026-11-16, hub Q14 — YouTube's centre slot; it was the 26px
  outline add-circle of build 8; 32, not the mock's 40, so disc + label stand in the bar). Its footprint stays inside the
  4.5rem + safe area every bottom-anchored surface clears. It retracts on scroll as before (07-16).
- ⚠️ **Edge a floating surface with `border`, not `ring-1`, when it also wears `shadow-pop`/
  `shadow-overlay`.** Those are unlayered `box-shadow` rules and a Tailwind ring is a box-shadow,
  so the ring is silently overwritten (measured on the tab bar: no line in either theme).

**Forced colors (Windows High Contrast) drop fills and box-shadows**, so a state carried only by
those vanishes. globals.css restates selection in system colours under
`@media (forced-colors: active)`: a selected tab gets a `Highlight` underline and bold weight, a
pressed/checked/selected control a `Highlight` fill with `HighlightText` ink, and every Button a
`ButtonText` border. A new selected state rides `aria-selected` / `aria-pressed` / `aria-checked`
and inherits this for free; one expressed only in a class does not.

**Structure has to be real, not painted.** Removing a fill removes a *visual* group, so the
semantic one must exist: headings, `<section>`, list markup. Hairlines that identify a control
keep non-text contrast (WCAG 1.4.11), and focus rings must stay obvious on the flat canvas.

**The rental sheet** (owner-approved 2026-11-14, cook r05 "rental-c"; reworked owner-approved 2026-11-15 (build 7), cook r07
"rental"; `src/lib/rental-sheet.ts` holds every class). On a phone, a home to rent (every rentals listing but vehicle hire,
with a photo) opens on its photo under a 16px white sheet edge (`shadow-sheet`); the title (`t-h2`), then the PRICE as the
page's one display element (`t-figure`), a quiet 14px line and the key facts as a row of figures between hairlines (the same
facts the md+ facts line prints, each once); then the seller as a flat host row (no box since build 7: the r05 raised host
card is gone). Its sections all open the same way — Costs, Location (the place over a 384px map card whose footer row is
"Open map"), Details, Description, Amenities (two columns, a glyph beside its name): a hairline, 32, the heading, 16, the
content; their tables drop their rules (one row style, 16/24, 44px rows). The safety well is the panel recipe in the quietest
voice. Where the action is Chat now alone it is pinned as the goods sheet's one bottom tier, the price beside it. md and up
paint as every other listing page does.

**Job cards — the second approved box, on a phone** (owner-approved 2026-11-14, cook r06 jobs; it reverses batch 78's "a job
row is text between hairlines … the list is ruled" on these surfaces only). /c/jobs below `sm` and the two rails under a job
page draw each job as ONE white card (`job-card-row.tsx`): 1px `line-strong`, 16 radius, 16 inside (4 on the right, where one
44px action column holds the heart over the chat), 8px between cards (`JOB_CARD_LIST`) — Indeed's list. No tile; the role an
h3 at `t-h3`, whole; the employer 15px body ink, or a stated pay as a field-grey tag (8 radius, 14 bold ink), "Negotiable" the
same tag in regular; "Urgent hiring" in words; place · posted · type 13/18 muted, a posting under a day old in bold ink. The
explorer's `/?category=jobs` rows keep the ruled list. /c/jobs' phone heading line is the display role with the sort and
Filters as 44px round icon buttons at its end (the count is announced, not printed), the cities one row of whole chips under
it, the question lines after the list. A linked job's page below `md` (`src/lib/job-sheet.ts`): the role as the display line
with Share on it, the employer once under it, the pay at `t-h2`, Details as field-grey "Label: value" tags, Save beside
Apply, Seller information and the safety advice as ONE field panel, the rails 32px apart, the question lines last.

⚠️ **The marketplace GRID is not flattened yet — deliberately.** The two reviewers split on it:
a product card's boundary is what says *this is one item*, and getting that wrong in a feed
costs conversions. It stays a separate, owner-reviewed decision.

## 4. Spacing & layout

- 8pt rhythm: the steps are `1 / 2 / 3 / 4 / 6 / 8 / 12` (4 · 8 · 12 · 16 · 24 · 32 · 48px) — the
  2026-11-14 redesign's seven spacing steps exactly, so there is no spacing token: Tailwind's steps ARE
  the scale. The text edge (the redesign's 12px gutter) is `px-3`.
- **The page end on a phone** (owner-approved 2026-11-14): 24px from the last section to the footer's hairline — the
  footer has no top padding below 640px and globals.css sets `main#main` 24px of bottom padding wherever the footer
  follows it; the grid under the hairline starts 24px down, the 36px mark sits BESIDE the 13px tagline, and the social
  marks are one full row of 44px taps (5 + 4). Links inside the footer's legal sentences are underlined. From sm up the
  page's own `pb-*` and the 2026-11-06 footer stand.
- Arbitrary px values are acceptable for **geometry** (safe-area calc, precise
  overlay offsets, media aspect boxes) — never for font size, radius, or color.
- Page frame: `max-w-7xl` (fluid 1280–1360px here: `--container-7xl`, clear of the support mark, 316–318px cards from 1440 on the 360w/640w image rungs) `px-3 sm:px-6 lg:px-8` (header/footer edge-aligned);
  explorer fills parent `main` — no double containers.
- Listing grid (`LISTING_GRID`, listing-grid.ts) — Facebook-Marketplace spacing (owner, 2026-10-18:
  "minimal wasted space around cards and a bit larger"): on a phone it **bleeds 8px out of the
  page gutter** (`-mx-2`), so photos sit 4px from the screen edge, 4px apart, 12px between rows
  (189px cards at 390); the card's text is inset back onto the 12px gutter (`px-2 sm:px-0.5`).
  From `sm` the grid keeps the gutter: 8px apart, 16px between rows, 2 / 3 / 4 columns (never 5 —
  a page is 12 cards). Rails match it card for card (`RAIL_CARD_W` / `RAIL_SCROLLER` in shelf.tsx;
  listing-grid.test.ts checks the arithmetic). The bleed needs the `px-3` frame and no clip at the
  content box: the explorer's `#listings` moves its `overflow-x-clip` to the screen edge, and the
  feed grid pads a full-width row (teacher shelf, guest capture) back onto the gutter.
- **Goods results on a phone are a strict grid of cards that end on their price** (owner-approved 2026-11-14, cook r06
  goods; since build 8, owner-approved 2026-11-15, cook r08 goods — StockX's grid; `src/lib/goods-surface.ts` — a search
  with no category and every category but rentals, jobs, teachers and services): the two-up grid with rows 40px apart
  (build 8; 20 in build 7, 32 in r06), of `<ListingCard look="goods">` (card-text.ts `GOODS_*`) in ONE order on every
  card: the photo, the title (15/20, in ink), the info line — which carries the posted time below `sm` too ("Used · HCM ·
  2h ago", build 7; the brand/model tail stays off the phone) — then the price LAST at the card's foot, a SALE price at the
  section-heading role (`t-h2`, 22/28; a per-unit, salary or word price keeps `t-price` in the same 28px row), 6px under
  the info line: 10 + 20 + 2 + 18 + 6 + 28 = 84px. Real DOM order on a phone (the price row renders twice, a class picking
  one per width). "Ad" is the photo's white `.photo-badge` at its lower-left edge below `sm` (the info line's chip from
  `sm`); the photo multiplied onto the grey tile (light mode only) with no ring; no fade-in on scroll. A search with no
  category opens on ONE title line (since build 7: the count at the h3 role, `t-h3` 17/24, then "Save search" in words —
  accent label text after its 20px bookmark, no fill) and ONE control row led by the view pick (a 36px circle) and the
  "All categories" scope chip (the ladder opens under it) — **and since 2026-11-16 (owner, hub Q17) so does every bare
  category feed, and since 2026-11-17 EVERY folded phone feed but a storefront's** (owner: "make sure mobile top navigation
  is consistent" — words inside a category, a brand, a model, Teachers and Jobs, whose teacher door follows the chip in the
  row): the chip names the deepest rung ("Electronics ⌄", "Apple ⌄"), the ladder it opens holds the subcategories and the
  brands, each panel THREE rows in a 100px box on a phone (owner, 2026-11-17: "3 rows for subcats and models"). The control row
  — the search's and a goods category's — STAYS
  PINNED when the header leaves (build 8), is opaque with no rule while it sits in place and one hairline once it is stuck,
  and its pills are FILLED (build 8: field grey, no edge, `--secondary` pressed or open, `line-strong` when applied since
  2026-11-17 (it was ink) —
  `data-pills="filled"`, ui/chip-style.ts); the sort pill prints its order ("Relevance", build 8) with no glyph at the
  default, and the pills read Price, Condition, Type, Area. **Since 2026-11-16 (owner, hub Q15) the filled pills, the
  "Relevance" sort pill and the hairline-only-once-stuck are EVERY phone feed strip's** (the explorer's SortStrip on every
  feed and shop, and every pinned /c strip), not the goods strips' alone. The guest capture row in that grid is one calm row in a field
  panel on the gutter (build 8: the title and "Join free", no bullets). A thin search's "More in …" continues the grid. A
  goods category page wraps its display H1, drops the masthead rule, keeps its strip's count, puts its lede (whole, 14/20
  muted) right after the grid, and lists Guides as plain 48px rows (no blurb below `sm`). Reversed for goods: the
  card-price/section-heading step (D-TYPE), the 09-13 price-first card order, the 2026-10-18 media hairline and one chip
  style, the 08-12 strip that leaves with the header, the one-line category H1 and lede clamp, the frosted strip, the count
  caption over the grid.
- **Rental results on a phone are one column** (owner-approved 2026-11-14, cook r06 rentals-a): /c/rentals and the rentals
  feed (`/?category=rentals`, its grid view) use `LISTING_GRID_WIDE` below `sm` — one column on the 12px gutter, no bleed,
  24px between cards, so the square photo is 366px at 390 (bigger than the 189px two-up card, never smaller; `WIDE_CARD_SIZES`
  asks for that width). Each card is `<ListingCard wide>` (card-text.ts `WIDE_*`): the text flush under the photo, 12px down,
  **three lines in one order on every card** (owner-approved 2026-11-15, build 8 — cook r08 rentals): the price row (28px,
  `WIDE_PRICE_ROW`), the title 16/24 ink, the info line 14/20 muted with the age ("place · 1d ago"). A one-line body is
  88px (`<ListingCardSkeleton wide>`; 96 while the price row held a slot, build 7). On the photo: a 36px heart plate, the
  pips shown, and ONE top band (`data-photo-top`, a grid): **status top-left, actions top-right**. Status is the Urgent /
  price-drop badge and the trust fact, the white "Official partner" plate beside the green shield (`PartnerBadge onPhoto`,
  28px, build 7), 10px under the badge; the action is the availability check as the labelled white plate (36px, 14/20
  bold ink, no rim; once added the selected grey plate, `plate-selected` #d6d6d6 under the same ink — owner, 2026-11-17:
  "Grey everywhere"; it was the ink fill) 12px left of the heart, on every card it applies to. On a card with both, the
  partner plate takes the band's second row, 58px down; the badge's column gives way to the check (its label ellipsises
  below ~375px in Vietnamese rather than meet it). The figure is the card's one loud object, 22/28 bold ink (`WIDE_PRICE`),
  its unit 16 regular ink-3 (`WIDE_UNIT`), the ≈ $ 14/20 muted. /c/rentals' heading line is the display role with the
  scope's total after it ("5,344 listings", 13/18 muted — not "48 of 5,344"), and its one control row bleeds to the screen
  edges and stays pinned when the header leaves, as does the feed's toolbar; the free-check line is the list's own header
  12px under that row. **The Map floats once the head is gone** (build 8; `map-float.ts`): the page's own one-tap Map
  control — /c/rentals' strip link, the feed's "Map view" toggle — leaves its row for ONE ink pill (48px, 16 bold, the page
  colour on `bg-foreground`, `shadow-search`) bottom centre, 16px over the tab bar, and rides the bar: shown while the bar
  shows, faded away while the reader scrolls down the cards, never over an open sheet's scrim (`z-sticky`), 5rem higher over
  the rental-check basket's pill. The feed's guest row is one line with the outline button. From `sm` all of it is the
  grid above.
- **The home page's phone lanes** (owner-approved 2026-11-14, cook r04 home-b "lanes as rails"): below `sm` the undirected
  home reads category tiles → lanes → toolbar → Recommended → grid. A lane is a home shelf's phone look (`look="lane"`,
  shelf.tsx `LANE_*`): a `text-t-h2` heading (22/28 bold ink, no icon) with See all in the accent and an 18px chevron, then
  a rail of **same-size 220px square cards** (`max-sm:w-55` — larger than the 189px feed column, never smaller), 12px
  apart, bled to the screen edges with the 12px text edge as its padding; the card's text is flush with its photo
  (`<ListingCard lane>`). Order: Trending, the first category lane, Outstanding businesses, **Partners**, the second, the
  other category lanes; the teacher shelf keeps its place after card 12 in the lane look. From `sm` the block is hidden and
  the shelves sit under the feed as before (where they are `max-sm:hidden`).
  **Build 7 (owner-approved 2026-11-15, cook r07 home):** the category row above the lanes is one row of **40px pills**, the
  28px art beside the 14/20 bold word, raised (`search-edge` rim, `shadow-chip`; the header's search pill wore that rim until round 13), 8px apart,
  bled to the edges (`<CategoryRail pills>`; the More disc comes back over a pill the edge cuts through its art). The first
  lane **leads**: its heading is the page's one `text-t-display` (28/34). No swipe beam on a lane; cards hold their own
  height; lane card text 8px under the photo, 4 between price, title and info line (still a 76px body); no video / saved
  plate on a lane photo. **Partners** moves before the second category lane, in the DOM: three whole 72px tiles (the mark
  over its 14/18 word) and the fourth's 24px edge. Rhythm: pills 6px under the header and 12 over the first lane, 8 heading
  → rail, 24 between lanes, 48 to the toolbar — so at 390×844 Trending shows whole, info line included, and the second
  lane's price and title sit above the tab bar.
  **Build 8 (owner-approved 2026-11-15, cook r08 home):** the home route's phone header **stays put** while the lanes are drawn
  (use-header-pin.ts; it still slides on a directed feed and from `sm`) with no hairline under it. (Its own search pill —
  46px, `shadow-search`, a centred bold ink "Search" beside its own magnifier, the ✨ muted — gave way in round 13,
  2026-11-17, to the one search tile every route wears: "The header is 56px", below. Its quiet 22px muted bell stays, on the
  home route only.) (The download glyph beside the bell
  left the phone header on every route 2026-11-16 — owner, hub Q12.) The category pills **pin under it** while the lanes scroll (sticky inside
  the ladder's head, so they let go with the last lane, before the feed's strip) with one hairline once pinned: **one flex
  line, pills 8px apart** (2026-11-15: pages bunched them mid-swipe), ending 8px before the 40px grey More disc on the
  12px edge; 26px art. Pinned chrome 56 + 52 = 108px. Every lane: the heading and a **32px round
  grey arrow disc** for See all (its words its accessible name), 16 heading → photos, 40 between lanes. Order: Trending, the
  product category lanes, **Partners** (three whole raised tiles across the text column, nothing of the fourth),
  Outstanding businesses, then **Services** (by slug). (The tab bar's Post was the 26px outline add-circle until 2026-11-16 —
  now the labelled 32px grey disc above, hub Q14.)

**Layers — the z ladder.** One ordered scale, named by role (`@theme { --z-index-* }` in
globals.css, so `z-overlay` etc. are real utilities and tailwind-merge knows them):

| Utility | z | Who |
|---|---|---|
| `z-raised` | 10 | a sibling lifted inside its own section |
| `z-sticky` | 30 | in-flow sticky chrome (facet/sort toolbar, PDP action bar) |
| `z-nav` | 40 | header, docked tab bar (popup scrims also sit at 40) |
| `z-fab` | 45 | the back-to-top / support cluster — over the page, **under every overlay** |
| `z-overlay` | 50 | dialog, sheet, drawer, alert-dialog, every popup positioner |
| `z-tooltip` | 70 | a hint over the overlay that owns its trigger |
| `z-splash` / `z-consent` | 90 / 200 | the app splash; the cookie bar |
| `z-map-overlay` / `z-nested-popover` | 1100 / 1201 | inside a map (panes top out near 1000) |

A new floating thing picks its row; it does not invent a number between two.

**The header is 56px** (`h-14`, owner 2026-10-18: "slimmer + calm"): a 40px logo mark the same
height as the 40px search field beside it (the owner's 2026-08-02 rule — the match, not the number),
and no glow on the field. **On a phone the field is a second tile of the mark's shape** (round 13, owner 2026-11-17:
"mobile top search bar is not in harmony with logo on left lets make sure it looks part of app"): 40px on the mark's
top and bottom lines (y 8–48), the mark's corner (`rounded-lg`), flat field grey (`--tint`; dark `--secondary`, one step
up from the bar) with no rim and no shadow, painted by `search-tile` inside a 44px tap box the input fills. Its ends are
40px squares — the 20px magnifier (a label for the input) and the ✨ flush right — and everything in it is one muted grey
until typed; empty, it says the one word ("Search" / "Tìm kiếm", 16/24 regular) where typed text starts. A 2px `--ring`
outline while it types, none at rest; typing, the tile fills its whole 44px box (the open search, where the mark has
stepped out), so the Clear ✕ keeps 5px of grey all round. One search field on every route. **The bell is unchanged by round
13** — build 8's quiet 22px muted bell on the home route, r05's 24px ink bell on every other (owner-approved 2026-11-15 /
2026-11-14) — and aligned by paint: its row overhangs the 12px gutter by 11px / 10px, so either glyph's painted right edge
is ~12px from the screen edge as the mark's left edge is 12px, its 44px hit area ending exactly on the screen edge (the
quiet bell's nudged 1px back to do so) and its keyboard ring drawn inside its box. It reverses r05's 44px raised white pill
beside a 36px mark (2026-11-14), build 8's home pill (2026-11-15) and, below `sm`, the 11-14 ink ✨ off the home route.
Everything that sticks under it offsets by `3.5rem` + the safe-area inset
(the explorer's filter strip, the dashboard's SectionHeader, the desktop map's `--map-top`); the phone
search panel hangs from its measured bottom, falling back to `3.25rem`. Move them with it.

**The desktop header carries a language button** (owner, 2026-10-18): first in its actions row, one tap —
"Tiếng Việt" on an English page, "English" on a Vietnamese or machine-translated one (back to the source; the full
picker stays in the footer) — `hidden pc:flex`, exactly where the tab bar's Account › Language is not, and on BROWSE
pages only (home, /c/*, a listing, a seller, a storefront, /brands): a switch reloads the page, so it never sits above
a form, a chat composer or the post flow. The `/vi` pilot's "Tiếng Việt" link left the first screen for the end of
`<main>` the same day.

## 5. Primitives — reuse, don't re-roll

All in `src/components/ui/` unless noted. Hand-rolling one of these in a page
component is a defect.

**Library policy (owner, 2026-07-15): Base UI is the primary UI library, in a fixed
order of preference.** For any new interactive/structural element: **(1)** a Base UI
component (`@base-ui/react`); **(2)** if Base UI has no equivalent, the best purpose-built
library (embla for carousel, `input-otp`, `sonner` — Base UI ships no carousel/OTP/toast);
**(3)** hand-rolled only as a last resort, with a comment naming which of (1)/(2) was ruled
out and why. Check `node_modules/@base-ui/react/` before hand-rolling anything — a widget
built from `<Button>`s + `createPortal` is still a hand-roll (and `design-lint` fails the
build on `createPortal` outside `ui/`). When a call site seems to need a hand-roll, suspect
the primitive first. The one deliberate opt-out is `ui/avatar` (Base UI hides the `<img>`
until load → strips it from SSR → costs the LCP; reason in the file).

| Need | Use |
|---|---|
| Any button | `<Button>` — ONE primary (`default` / `cta`: accent fill, white bold label, `cta-dark` press) and ONE secondary (`outline` / `secondary`: white, 1px ink edge, ink bold label, field-grey press); no third look (owner-approved 2026-11-14). On a phone a FULL-WIDTH primary or secondary (`w-full` / `max-sm:w-full`, default or lg size) is 48px with a 16px label, over a caller's own height; a sub-14px label or `rounded-full` opts it out, and inline buttons keep their size: ui/button's `phoneSize`. `variant="cta"` is THE brand CTA; `size="none"` preserves bespoke sizing during migration; `loading` for an async action (label kept at opacity 0 so the width holds, spinner centred, `aria-busy`, focus kept) — never a hand-built `<Loader2>` |
| Icon-only button | `<IconButton>` (44px tap target) |
| Close / dismiss / remove ✕ | `<CloseButton>` (ui/close-button) — sizes `2xs`–`lg`, `variant="overlay"` over media; the glyph is derived from the button (`CLOSE_GLYPH`), never hand-typed; `label` when the action is not "Close" |
| Static chip / badge / status pill | `<Badge>` — variants: `neutral` (tint), `brand`, `success`, `warning`, `destructive`, `outline`; sizes `sm` (2xs) / `md` (xs) |
| Interactive chip | `<Chip>` (ui/chip) — an action chip, or a filter toggle when `pressed` is passed (Base UI Toggle, `aria-pressed`); sizes `xs` 28 / `sm` 32 / `md` 36, tones `ghost` / `neutral` / `warning`; `chipVariants()` on a `<Link>`. The `md` neutral chip is THE browse chip (owner-approved 2026-11-14): white, 1px `line-strong`, ink bold 14/20, pressed = the selected grey `line-strong` (owner, 2026-11-17; it was the ink fill); controls that cannot be a `<Chip>` wear ui/chip-style's `PILL_*`. A phone chip strip keeps the clipped chip at its edge as the swipe cue. |
| Page title row | `<PageHeader>` (ui/page-header) — the h1 on the ramp + meta line + actions |
| Text input | `<Input>` — filled tint idiom with a hairline (`rounded-xl bg-tint shadow-[inset_0_0_0_1px_var(--color-line-strong)] px-4 py-3 text-sm`: tint alone on the canvas is 1.02:1 and read as disabled; a shadow so the line takes no layout; line-strong since 2026-11-07, when the divider grey still read as inactive); `variant="outline"` for bordered forms |
| Multiline | `<Textarea>` — same idioms as Input |
| Checkbox | `<Checkbox>` |
| On/off toggle | `<Switch>` (has haptics); `<SwitchRow>` (ui/switch) when its words must be in view — a VISIBLE label plus a description (a consent notice) that is read with it and is not a tap target |
| Chips answering one question | `<ToggleGroup>` + `<ToggleGroupItem>` (ui/toggle-group, Base UI ToggleGroup — one tab stop, arrow keys) — several choices (`multiple`), or one choice that clears on a second tap (what a radio cannot do) |
| A question answered by a group of controls | `<Fieldset>` (ui/fieldset, Base UI Fieldset) — a visible legend names the group; the hint and the error join its `aria-describedby`; the error is `role="alert"` and the group carries `data-invalid` for a form's error reveal |
| Avatar | `<Avatar>` |
| Empty / error states | `<EmptyState>` (mascot or coin + title + hint + action) — flat (`tone="bare"`) by default; `variant="fault"` for a failure (neutral coin, destructive ink, no mascot); `titleAs="h1"` when the state IS the page (the route error screen) |
| Horizontal shelf | `<Shelf>` (marketplace) |
| Loading | `<Skeleton>` / `<Spinner>` |
| Modal | `ui/dialog` (Base UI); destructive confirms → `ui/alert-dialog` |
| Menus | `ui/dropdown-menu` (never a hand-rolled absolute-positioned div) — an action sheet on a phone (below) |
| Floating panels | `ui/popover`; a panel that is a dropdown (the bell, Share) passes `mobileSheet` + `sheetTitle` |
| Hover/focus hint | `ui/tooltip` (Base UI; `TooltipProvider` in layout — never native `title=`) |
| Side panels / mobile filters | `ui/sheet` (side) / `ui/drawer` (bottom, Base UI Drawer) |
| Select (consumer) | `CustomSelect` (marketplace) — the anchored popover from `sm`, a bottom sheet below; searchable past 5 options |
| Select (admin) | `ui/select` |
| **Every phone picker / menu** | **A bottom sheet, the filter card's (owner, 2026-10-18: "also mobile all dropdowns should be bottom up card style like the filter card").** Below `sm` (`useIsPhone`), CustomSelect, `ui/dropdown-menu`, `ui/combobox` and `ui/popover mobileSheet` open in `ui/picker-sheet` — ui/drawer with the filter card's header, ✕, scrolling body, 48px rows with a ✓ on the current one, the search field on top of a long list, swipe-down / scrim / Escape / Back to close. The trigger stays the same element at every width (never swap it on the viewport — it renders on the server). There is no native `<select>` on mobile. Exceptions: native date/month inputs, the header search typeahead (keyboard-attached), the chat long-press reaction bar (a toolbar), and admin (`sheet={false}`). |
| Tabs | `ui/tabs` — every tab strip, including the explorer's 4-tab sort model, the dashboard's listing filters and the sign-in phone/email switch. A strip of `<Button>`s is NOT a tab strip: it reports no `role="tablist"`, no `aria-selected`, and the arrow keys do nothing. |
| Tables (dashboard/admin) | `ui/table` + TanStack `@tanstack/react-table` (data-table pattern); mobile gets stacked cards or an `overflow-x-auto` container |
| Content panel | `ui/card` (rounded-2xl surface tier) |
| Callouts | `ui/alert` |
| Listing display | `<ListingCard>` (marketplace) — never a bespoke card |
| Seller identity | `<SellerCard>` (marketplace) |

shadcn components arrive with `rounded-md`/`rounded-sm`/`rounded-xs` stock
classes — restyle to the tiers above on arrival (design-lint enforces): floating
content panels → `2xl`, input-like triggers/controls → `xl`, menu items and
compact sidebar controls → `lg`.

**The table above is the whole layer — there is no shelf of spare parts behind it.**
`chart` (+`recharts`), `command` (+`cmdk`), `sidebar`, `collapsible`,
`pagination`, `scroll-area`, `toggle`, `toggle-group` and `input-group` were deleted on
2026-07-14: they were shadcn defaults that shipped with the scaffold and that nothing ever
imported. An unused primitive is not free — it is a decoy. `ui/alert` sat here with ZERO
importers while ten hand-rolled callouts existed elsewhere in the app, because nobody knew
to look for it. If you need one of these back, `npx shadcn@latest add <name>` takes
seconds — but add it *with* its first real call site, never ahead of one. (`toggle` and
`toggle-group` have since come back that way — ui/toggle with the chip filters, ui/toggle-group
with the teacher form's chip questions, 2026-10-08 — and `collapsible` with the feed's ladder.)

## 6. Motion

- Springs: `--ease-spring` (default, 220–340ms), `--ease-spring-snappy`
  (toggles/chips/press, 160–220ms), `--ease-bounce` (success moments only), and
  `--ease-out-strong` for the overlay family. They are theme tokens, so write the named
  utility — `ease-spring-snappy`, not the arbitrary `var()` form (design-lint ratchets it).
- `.press` utility for press feedback; `hapticTap` / `hapticConfirm` /
  `hapticError` (`src/lib/haptics.ts`) on key taps; `.bubble-in`,
  `.reveal-on-scroll` for entrances.
- Everything respects `prefers-reduced-motion` via the global kill switch.
  Haptics deliberately do **not** — reduced *motion* is an animation preference,
  and the OS already owns the haptic setting (reasoning in `haptics.ts`).

**The press-scale contract.** `.press` shrinks to `0.96` using the standalone
`scale` property, emitted from `@layer components`. Two consequences that decide
how you write a call site:

- **One scale wins, they never compound.** Tailwind v4's `scale-*` utilities set
  `scale` too (not `transform`), and utilities outrank the components layer — so
  any `active:scale-*` on the element simply replaces the `.press` value.
  `active:scale-100` is therefore a real opt-out: it removes the press entirely.
  Until 2026-07-21 `.press` used `transform: scale()`, an *independent* property
  that multiplied with `scale` instead of losing to it — `.press` +
  `active:scale-90` pressed to 0.864, and four call sites shipped an
  `active:scale-100` that did nothing at all.
- **`<Button className="press">` presses once, at ui/button's own `0.97`.** Don't
  add `active:scale-100` to "stop the double-scale" — there is no double-scale,
  and the class now genuinely kills the press feel. Only pass `active:scale-100`
  when you actually want a control that does not move: a popover *anchor*
  (floating-ui reads its rect mid-press), or a button wrapping media.

Only `.press`'s `scale` is layered; its `transition` is not, so it keeps the
spring even on a call site that also carries `transition-colors`.

## 7. Copy & formatting

- Every user-facing string through `t()` / `tr(en, vi)` / `<Tr>`; regenerate
  `src/generated/ui-strings.ts` after adding copy.
- Money: locale-aware via `src/lib/vnd.ts` formatters — vi renders
  `12.000.000 đ`. Never hand-format numbers. A card's per-unit price of a million or more reads in
  millions (`RATE_COMPACT_VND`): `8.5M đ / month`, and in Vietnamese `8,5 triệu / tháng` — no `đ` after
  `triệu`, the owner's explicit exception to the mark (2026-10-18). The tỷ words (`1,2 tỷ đ`), every full
  figure (the PDP keeps every digit) and every other language keep `đ`.
  Since 2026-11-14 (owner-approved, decision 4) a card's or row's SALE price of a million or more that is a whole
  thousand reads in millions too — `12.8M đ ≈ $499`, `12,8 triệu ≈ $499` (`cardCompactAbove`). An odd sale figure,
  anything under a million, the listing page and its sticky bar (`rateCompactAbove`) keep every digit, and the `≈ $`
  stays. In English and the MT languages a screen reader hears the full figure (sr-only); Vietnamese hears what it reads.
