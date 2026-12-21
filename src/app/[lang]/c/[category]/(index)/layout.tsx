import { notFound } from 'next/navigation'
import Link from 'next/link'
import { Breadcrumb, BreadcrumbItem, BreadcrumbLink, BreadcrumbList, BreadcrumbPage, BreadcrumbSeparator } from '@/components/ui/breadcrumb'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Tr } from '@/context/language-context'
import { getCategoryRow } from '../load-category'
import { loadRentalsHeadline } from '../category-data'
import { cn } from '@/lib/utils'
import { RentalsHeading } from '../category-text'
import { TeachersHeading } from '@/components/marketplace/category-lede'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { CategoryLedeBlock, CategoryLedeLinks } from './category-lede-block'
import { ledePlacementFor } from './lede-placement'
import { isGoodsCategory } from '@/lib/goods-surface'
import { categoryTileArtPath } from '@/lib/category-art'
import { CategoryArt } from '@/components/marketplace/category-art'
import { VI_PILOT, localizedHref } from '@/lib/lang-pinned'
import { SITE_NAME } from '@/lib/edition'
import { LangPilotSwitch } from '@/components/marketplace/lang-pilot-switch'
import { LangSuggestionBanner } from '@/components/marketplace/lang-suggestion-banner'
import { ViTwinLinkFromParams } from '@/components/marketplace/vi-twin-link'

/**
 * ⚠️ UX3 FAST-8 (2026-10-05): `(index)/loading.tsx` is gone, so the grid renders inline too (crawler contract
 * test). What follows is why the heading lives in this layout, which still holds.
 * ⛔ THE CATEGORY PAGE'S HEADER, BREADCRUMB, H1 AND LEDE RENDER HERE — above where `(index)/loading.tsx` was until UX3 FAST-8 — SO
 * THAT CRAWLERS CAN READ THEM. A loading file wraps its page in a Suspense boundary, and React moves a
 * finished boundary over 500 B into `<div hidden id="S:0">` at the end of the body whenever the shell's
 * bytes plus the boundary's pass 12,800 B — always, on this page, cached HTML and bots included (the
 * rule and its source lines are in src/app/[lang]/crawler-visible-html-contract.test.ts). Before SEO
 * wave B, H1b, the page rendered all of this itself, inside the boundary: Googlebot, OAI-SearchBot,
 * PerplexityBot and bingbot got the H1 under `[hidden]`, the header and `<main>` twice (the skeleton's
 * and the page's), and as visible text only the skeleton's header and footer. A loading file never
 * wraps the layout in its own folder, so what renders here is in place in the first chunk.
 * The grid keeps its skeleton (owner's hybrid, 2026-09-27); only the listing page lost its skeleton.
 *
 * ⛔ ITS OWN CODE AWAITS THE CATEGORY ROW AND, ON /c/rentals, THE CACHED HEADLINE VARIANT — NEVER A COUNT.
 * Whatever this layout awaits delays the whole first chunk (the Header, the CSS, the H1 and the
 * skeleton below it), and, because the `[category]` param changes, every soft navigation from one
 * category to another. The row is one `findUnique` on a unique column, shared with `../layout.tsx` by
 * `cache()`; the rentals variant comes from `loadRentalsHeadline` (category-data.ts), cached across
 * renders, and the `<title>` is built from the same value. The counts live in
 * `category-lede-block.tsx`; the contract test fails if this file awaits anything but the params, the
 * row and the headline.
 * ⚠️ THE LEDE IS THE ONE EXCEPTION, AND IT IS MEASURED. `LEDE_PLACEMENT` (lede-placement.ts, decision
 * H-c) says where it renders, and since H1b it says 'layout': `<CategoryLedeBlock>` renders under the H1
 * here, so crawlers read it too, and the shell waits on its COUNT (and on /c/rentals the three rentals
 * reads) on a cold render and on every category-to-category navigation. The H-gate measured that
 * against the build before H1b and found no regression (numbers in lede-placement.ts); the reads are
 * the same `cache()`d calls `generateMetadata` makes. Set it to 'page' and the lede goes back under
 * the skeleton, with its bars, in one line.
 *
 * ⛔ NOT IN `../layout.tsx`: that layout also wraps `[district]/page.tsx`, which renders its own Header,
 * `<main>`, breadcrumb, H1 and Footer. Anything here would be doubled on every district page.
 *
 * ⚠️ `notFound()` HERE IS THE SECOND LINE OF DEFENCE behind `../layout.tsx`'s guard. It is still a real
 * 404: this layout sits above the `(index)` loading boundary, so the status has not gone out yet.
 * ⚠️ NO `<Suspense>` in this file (contract test): around `{children}` it would hide the page again.
 */
export default async function CategoryIndexLayout({
  children,
  params,
}: {
  children: React.ReactNode
  params: Promise<{ lang: string; category: string }>
}) {
  const { category, lang } = await params
  const cat = await getCategoryRow(category)
  if (!cat) notFound()
  const headline = cat.slug === 'rentals' ? await loadRentalsHeadline(cat.id) : null
  // ⛔ THE `/vi` PILOT (SEO wave B, V3b): the switcher and the banner mount only on a live pilot category
  // (none until V5), and the Home crumb points a Vietnamese page at `/vi` once `/` is piloted — so this
  // layout's HTML is unchanged while the lists are empty.
  const piloted = VI_PILOT.live.includes(`/c/${cat.slug}`)
  /** The page's H1 (the notes on its classes are at its place in the JSX below). A const, because it is drawn either alone or
   *  beside the category's picture (`headArt`). */
  const heading = (
    <h1 className={cn(cat.slug === TEACHERS_CATEGORY_SLUG || isGoodsCategory(cat.slug) ? 'h-display text-balance text-foreground' : 'h-display text-foreground max-sm:truncate max-sm:py-0.5 max-sm:[--text-display:var(--text-title)]', cat.slug === 'rentals' && 'max-sm:sr-only', cat.slug === 'jobs' && 'max-sm:sr-only')}>
      {headline ? <RentalsHeading headline={headline} />
        : cat.slug === TEACHERS_CATEGORY_SLUG ? <TeachersHeading />
        : <><Bilingual en={cat.name} vi={cat.nameVi || cat.name} /> <Tr text="in Vietnam" />
          {/* The site's name for crawlers and screen readers, not on screen: the approved one-line heading stays as it is
              (Seobility, 2026-11-23: "Jobs in Vietnam" was under the 20 characters an h1 should have). A literal template
              (Google audit 2026-12-21: /fr/c/jobs read "Emploi au Vietnam on eno.vn" — a built string the harvester never saw). */}
          <span className="sr-only"> <Bilingual en="on {site}" vi="trên {site}" values={{ site: SITE_NAME }} /></span></>}
    </h1>
  )
  /** ⛔ The category's picture beside the title: goods categories only (owner 2026-12-21; the note at its place below). */
  const headArt = isGoodsCategory(cat.slug) && !!categoryTileArtPath(cat.slug)

  return (
    <div className="flex min-h-page flex-col blob-bg">
      {/* The first paint waits for the feed's second row at most: see the note in (home)/layout.tsx. Not the footer: on a live category page that is 560 KB of HTML to parse first. */}
      <link rel="expect" href="#first-screen-end" blocking="render" />
      <Header />
      {/* `pt-4`, the home page's and the PDP's top (owner, 2026-10-18: one top padding; this was pt-6). */}
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-4 pb-12">
        {/* ⛔ NOT ON A PHONE (batch 64, 2026-11-11), the owner's 2026-10-18 rule for this page: the products are the first
            screen's job. Below sm the trail was "eno.vn / Rentals" over an H1 that names the same page, under a header whose
            logo is the way home: 40px of the first screen saying nothing to act on. Blind A/B on four category pages: codex
            7.17 to 7.32, Opus 7.16 to 7.26 (the listings start that much higher). Still in the HTML for crawlers (CSS only,
            never [hidden]: crawler-html.spec.ts) with the BreadcrumbList JSON-LD; from sm it is the trail it was. A district
            page keeps its three-step trail at every width — there it is the way back up to the category. */}
        <Breadcrumb className="mb-4 max-sm:hidden">
          <BreadcrumbList>
            <BreadcrumbItem>
              {/* Base UI render prop (never asChild) — keeps the Next.js client-side nav. */}
              {/* `relative tap-44`: a 44px touch target around the short crumb, no layout change (home-06). */}
              {/* ⛔ THE ROOT IS SITE_NAME, NOT "Home" (NAV-10): on /c/furniture-appliances in English the trail
                  read "Home / Home". The JSON-LD's root name follows it (crumbNames, category-copy.ts). */}
              {/* prefetch={false}, the PDP crumbs' rule: above the fold on every category page, so auto prefetch fired a
                  home request per category view for a link few take (speed plan item 7, measured 2026-10-16). */}
              <BreadcrumbLink render={<Link href={localizedHref('/', lang)} prefetch={false} />} className="relative tap-44 hover:text-accent-foreground">{SITE_NAME}</BreadcrumbLink>
            </BreadcrumbItem>
            {/* Literal "/" separator, and the colour stays pinned to --line-strong: the
                primitive's default is a chevron in text-muted-foreground. */}
            <BreadcrumbSeparator className="text-line-strong">/</BreadcrumbSeparator>
            <BreadcrumbItem>
              <BreadcrumbPage className="font-medium"><Bilingual en={cat.name} vi={cat.nameVi || cat.name} /></BreadcrumbPage>
            </BreadcrumbItem>
          </BreadcrumbList>
        </Breadcrumb>

        {/* ⛔ ONE LINE ON A PHONE (owner, 2026-10-18: the products are the first screen's job). Below sm the H1
            takes the title step of the ramp — `--text-display` re-pointed at `--text-title` on this element, so
            the class (and design-lint's heading ramp) stays `.h-display`; an unlayered `.h-display` would beat a
            `text-*` utility outright (globals.css) — and holds one line, the rest of a long rentals headline
            truncated with an ellipsis (the whole H1 stays in the HTML). From sm it is the display heading it was.
            `max-sm:py-0.5`: `truncate` clips at the padding box, and the display cut's 1.12 line box sits tight on a
            Vietnamese stacked accent or a descender — 2px each side keeps them whole.
            The phone exception is written into docs/design-language.md §1.
            /c/teachers says what the people hiring look for — "Find English teachers in Vietnam" (plan B3, approved in the
            plan, 2026-10-18; category-copy.ts TEACHERS_H1, which its <title> is built from and which says why its Vietnamese
            is an interim) — from the row it already has, awaiting nothing. category-copy.test.ts pins this branch.
            ⚠️ /c/rentals BELOW sm: THE PAGE DRAWS THE LINE (UI climb batch 93, owner decision 5, 2026-11-14). The count sits at
            the heading line's right end there (heading-count.tsx), and the count is the page's to know: this layout awaits none.
            So on rentals the H1 is `max-sm:sr-only` (whole, in the HTML, read first) and (index)/page.tsx paints the one line
            (RentalsPhoneHeading: the short form, or the H1's own words) with the count and the check line after it, as the
            first thing in its fragment; the check line here is `max-sm:hidden`. From sm this is all exactly as it was. The page
            is the only route under this layout (one-control-row.contract.test.ts fails if another one, or a boundary, lands).
            ⛔ EXCEPT /c/teachers (owner-approved 2026-11-14, cook r04 teachers — it reverses the one-line rule for this page only):
            the page's one display line, two balanced lines at the display size (~28px at 390), never truncated — so a Vietnamese
            stacked mark is never clipped either. The cover door under it is one line, the controls follow, and the first
            teachers still start in the first screen. From sm the same heading as before (one line there).
            ⛔ /c/jobs BELOW sm TOO (owner-approved 2026-11-14, cook r06 jobs — it reverses "ONE LINE ON A PHONE" there): the H1 is
            `max-sm:sr-only` (whole, in the HTML, read first) and the page paints its words as the one display line (28/34, two lines
            in Vietnamese, never truncated) with the list's sort and Filters at its end — SellerListings `phoneHead`, or the page's
            own line over an empty state. From sm unchanged.
            ⛔ EVERY GOODS CATEGORY TOO (owner-approved 2026-11-14, cook r06 goods — src/lib/goods-surface.ts: /c/electronics,
            /c/fashion, … — it reverses "ONE LINE ON A PHONE" there): the page's one display line at the display size, the
            teachers' string — it wraps (balanced), never truncated, so a Vietnamese stacked mark is never clipped. Its words are
            short ("Electronics in Vietnam"), so it is one line at 390 in both languages; the grid still starts in the first
            screen (the masthead hairline leaves the phone, page.tsx). From sm the same heading as before. */}
        {/* ⛔ THE CATEGORY'S PICTURE BESIDE THE TITLE, ON A GREY CIRCLE (owner, 2026-12-21: "i dont see glyphs you were showing",
            after the 10/10 hub's question 47 build, whose mock-up had it): goods categories only, where question 47's tabs are.
            48px on a phone, 64px from sm, the art at two thirds; circles, not squares (owner 2026-11-24, "squircles out"). On the
            title's own line, so no row is added; decoration, hidden from screen readers (the H1 says the name).
            ⛔ ON PHONES TOO, KNOWINGLY (owner, 2026-12-21, "yes", asked with the measurement in front of them): at 360–375px it
            takes "Electronics", "Moving Sale" and "Community in Vietnam" to a second, balanced line — a deliberate exception to
            the one-line goods title of 2026-11-14. Do not hide it on phones to win that line back without asking. */}
        {headArt ? (
          <div className="flex items-center gap-3 sm:gap-4">
            <span aria-hidden className="flex size-12 shrink-0 items-center justify-center rounded-full bg-muted sm:size-16">
              <CategoryArt slug={cat.slug} className="size-8 sm:size-11" sizes="(max-width: 639px) 32px, 44px" />
            </span>
            {heading}
          </div>
        ) : heading}
        {/* The schools' cover-lessons door (teachers only; the rentals' free-check line went with the feature, 2026-11-25). */}
        <CategoryLedeLinks slug={cat.slug} />
        {children}
        {/* ⚠️ THE LEDE COMES AFTER THE GRID IN THE DOM, NOT ONLY ON SCREEN: the products come first (owner, 2026-10-18; Facebook and Airbnb open on
            goods), and it holds links, so painting it low with `order` would send a keyboard user below the listings and back (WCAG 2.4.3).
            No Suspense boundary sits between, so it is still in the first HTML for crawlers. */}
        {/* ⛔ …AND ON A GOODS CATEGORY THE PAGE RENDERS IT, right under the grid, before Guides (owner-approved 2026-11-14, cook r06
            goods — lede-placement.ts `ledePlacementFor`) — or under the empty state, with no grid: here only where the placement
            is still this layout's. */}
        {ledePlacementFor(cat.slug) === 'layout' && <CategoryLedeBlock slug={cat.slug} />}
        {/* ⛔ THE `/vi` PILOT'S SWITCHER LEFT THE FIRST SCREEN (owner, 2026-10-18: products first on a phone). It was
            a row of its own above the breadcrumb. It stays a server-rendered `<a hreflang>` to the twin (crawlers and
            readers without JavaScript keep the link, CS-3 V3b-4), now at the end of the page; on a phone the
            Account sheet's Language row, on a desktop the header's language button (owner, same day), and the footer's
            picker switch to the twin as well (setLang → pinnedPair). */}
        {piloted && <div className="mt-8 flex justify-end"><LangPilotSwitch path={`/c/${cat.slug}`} params={params} name={{ en: cat.name, vi: cat.nameVi || cat.name }} /></div>}
        {/* Every other category with a /vi twin: English → Vietnamese only, hidden below sm (vi-twin-link.tsx; owner, 2026-11-24). */}
        {!piloted && <ViTwinLinkFromParams path={`/c/${cat.slug}`} params={params} name={cat.nameVi || cat.name} />}
      </main>
      {piloted && <LangSuggestionBanner />}
      <Footer />
    </div>
  )
}
