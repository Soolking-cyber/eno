import type { ReactNode } from 'react'
import { Header } from './header'
import { Footer } from './footer'
import { Tr } from '@/context/language-context'
import { ChevronDown } from '@/components/ui/icons'
import { Bilingual } from './bilingual'
import { ContentRail } from './content-rail'
import { cn } from '@/lib/utils'

// ── Content-page chunk system (help/safety/trust/privacy/terms/about/guide) ─────────
// One plug-and-play layout for every text page, at the SAME canonical width as the
// rest of the app (max-w-7xl px-3 sm:px-6 lg:px-8 — logo edge to Post-a-listing edge).
// The article hero is ONE treatment for the whole family: balanced title, measured
// lede, then a single hairline before the body — statement by type + spacing, never
// by a panel. lg+: a sticky "On this page" rail on the left, chunked content on the
// right; below lg it stacks. Chunks are BORDERLESS (one-canvas design language):
// separation is spacing + headings only, never boxes. Body copy inside a chunk stays
// capped at a readable measure (60ch — see ContentSection for why not 70) — wide layout,
// readable lines — while grids (tip tiles, step cards) may opt into the full column
// with `wide`. Server components, plain anchors; the one client island is the rail's
// scroll-spy (content-rail.tsx), which renders the same links the server did.

export function ContentPage({ title, titleVi, meta, intro, introIsSummary = true, sections, children }: {
  // Pure-label kickers are banned (craft floor); the last caller's eyebrow was deleted
  // with the slot itself so it can't quietly come back.
  title: string
  /**
   * An AUTHORED Vietnamese h1 — same contract as ContentSection's `titleVi`. `title` is a string
   * prop rendered as `<Tr text={title}>`, which scripts/gen-ui-strings.mjs cannot harvest (it only
   * sees literals), so without this a Vietnamese reader's server HTML carried an English h1 until
   * client machine translation replaced it (L-CONTENT-VI, measured on /trust and /about 2026-09-29).
   */
  titleVi?: string
  /** Small line under the title (e.g. "Last updated …"). */
  meta?: ReactNode
  intro?: ReactNode
  /** false when the intro is not the page in brief (an archived version's notice), so no sr-only "In brief" sits over it. */
  introIsSummary?: boolean
  /** lg+ left-rail anchors; omit for single-section pages. `labelVi`: see ContentSection's `titleVi`. */
  sections?: { id: string; label: string; labelVi?: string }[]
  children: ReactNode
}) {
  const hasRail = !!sections?.length
  return (
    <div className="flex min-h-page flex-col blob-bg">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 sm:px-6 lg:px-8 pt-8 sm:pt-12 pb-16">
        <header className="border-b border-border pb-8">
          <h1 className="h-display max-w-4xl text-balance text-foreground">{titleVi ? <Bilingual en={title} vi={titleVi} /> : <Tr text={title} />}</h1>
          {meta}
          {/* The lede is the page in brief, and says so to a screen reader and a parser (aeo.js "Page Citability",
              2026-11-26: its Structure Quality gives a summary section 6 points where a short intro gets 3, and finds one
              only by a line that IS "In brief" / "Summary" / "Overview"). sr-only: the hero stays title + lede, no new line
              drawn. Only over an `intro` that summarises: /terms, /privacy and /regulations pass none (they open on their legal
              text), and the archived /regulations/v1–v4 pass `introIsSummary={false}` (theirs is the version notice). */}
          {intro && introIsSummary && <h2 className="sr-only"><Bilingual en="In brief" vi="Tóm tắt" /></h2>}
          {intro && <p className="mt-4 max-w-[70ch] text-base leading-relaxed text-body">{intro}</p>}
        </header>
        {/**
          * ⚠️ PHONES GET THE CONTENTS TOO, COLLAPSED (C-TOC). The rail below is lg-only, so below 1024px
          * a 14-section /terms or a 16-article /regulations (25,000px tall on a phone) had no way to
          * reach a section but scrolling. Three sections is the threshold (2026-11-07 audit; it was SeoArticle's four):
          * /guide's three — buyers, sellers, features — run four phone screens, and its desktop rail already lists them, so
          * the phone was the one width where the page had no way to its sections.
          * ⚠️ NATIVE <details>, NOT ui/collapsible (Base UI), ON PURPOSE: this is a SERVER component,
          * and <details> opens with zero JavaScript, keeps its links in the server HTML for a crawler
          * and a no-JS reader, and needs no client island for a disclosure the browser already draws.
          * Rows are 44px (py-3 on 20px lines) — full-width block links, so no tap-44 layer is needed.
          */}
        {sections && sections.length >= 3 && (
          // Straight under the hero's hairline, which is its top edge: a second rule 24px lower read
          // as a double line. The link text aligns with the summary; the hover wash bleeds past it.
          <details className="group border-b border-border lg:hidden">
            {/* 2026-11-06 audit: a grey "· 15" and a 16px grey chevron made the page's own navigation read as metadata, and a
                bare "15" beside the chevron then read as an unexplained number (two judges, info and guides). The row is the
                label and a 20px chevron at its end, like a disclosure row in Settings; it washes on press, its label on the
                links' left edge. */}
            <summary className="-mx-2 flex min-h-11 cursor-pointer list-none items-center justify-between gap-3 rounded-lg px-2 text-sm font-semibold text-foreground active:bg-muted [&::-webkit-details-marker]:hidden">
              {/* " · 15" stays in the text, hidden from sight: a screen reader still hears how many sections there are, and
                  /privacy's PRIVACY_TEXT_FINGERPRINT (which hashes the rendered page) does not move for a style change. */}
              <span><Tr text="On this page" /><span className="sr-only"> · {sections.length}</span></span>
              <ChevronDown className="size-5 shrink-0 text-foreground transition-transform duration-200 group-open:rotate-180 motion-reduce:transition-none" aria-hidden />
            </summary>
            <ul className="pb-3">
              {sections.map((s) => (
                <li key={s.id}>
                  <a href={`#${s.id}`} className="-mx-2 block rounded-lg px-2 py-3 text-sm text-body hover:bg-muted hover:text-foreground active:bg-muted">
                    {s.labelVi ? <Bilingual en={s.label} vi={s.labelVi} /> : <Tr text={s.label} />}
                  </a>
                </li>
              ))}
            </ul>
          </details>
        )}
        {/* 2026-11-06 audit: a 240px rail, not 210. /privacy's contents labels are its own section titles (its text is
            fingerprinted, so they cannot be shortened) and nine of its fourteen wrapped to two lines in the all10 capture;
            /terms and /regulations shortened theirs for 210 and only gain room. The prose keeps its 60ch measure, and the
            /safety and /regulations two-column grids still clear it (440px and 4fr:3fr of 928px at their breakpoints). */}
        <div className={cn('mt-10', hasRail && 'lg:grid lg:grid-cols-[240px_minmax(0,1fr)] lg:gap-12')}>
          {/* ⚠️ The rail names itself with aria-labelledBY, not aria-label. This is a SERVER
              component, so there is no `tr()` in scope for an attribute string — and the rail
              already renders those very words, translated, as its visible heading. Pointing the
              landmark at that heading gives it a name in the viewer's language for free and keeps
              the accessible name identical to the visible one, which a hardcoded English
              aria-label stopped doing the moment the heading swapped out of English.
              NOT a CSS/test hook: the one aria-label selector in the codebase is globals.css's
              `nav[aria-label="breadcrumb" i]` (it hides breadcrumbs in the native app) — read the
              note there before renaming any other nav. */}
          {hasRail && (
            <nav aria-labelledby="on-this-page" className="hidden lg:block">
              {/* max-h + its own scroll: /regulations' 16 entries must stay reachable on a short
                  laptop screen while the rail is pinned (7rem = the top-24 offset + breathing room). */}
              <div className="sticky top-24 max-h-[calc(100dvh-7rem)] space-y-0.5 overflow-y-auto overscroll-contain">
                <p id="on-this-page" className="eyebrow mb-2 text-ink-4"><Tr text="On this page" /></p>
                <ContentRail sections={sections!} />
              </div>
            </nav>
          )}
          <div className="min-w-0 space-y-14 lg:space-y-16">{children}</div>
        </div>
      </main>
      <Footer />
    </div>
  )
}

export function ContentSection({ id, title, titleVi, wide = false, children }: {
  id?: string
  title?: string
  /**
   * An AUTHORED Vietnamese heading, rendered as written through <Bilingual> instead of sending
   * `title` to the translation layer. For a heading whose Vietnamese the owner approved on a copy
   * sheet: `<Tr>` would machine-translate new English, and the curated dictionary it reads first
   * (src/generated/vi-overrides.ts) is generated, never hand-edited.
   */
  titleVi?: string
  /** true → children (grids/tiles) span the full column; default caps text at 60ch. */
  wide?: boolean
  children: ReactNode
}) {
  return (
    <section id={id} className="scroll-mt-24">
      {/* h-title (20→24px), not h-section (18px): a prose heading over 16px body copy needs a real
          step above it, and h-section is the dense-UI step (C-TYPO). */}
      {title && <h2 className="h-title h-phone-section text-foreground">{titleVi ? <Bilingual en={title} vi={titleVi} /> : <Tr text={title} />}</h2>}
      {/**
        * ⛔ THE CAP IS ON THE CHILDREN, NOT ON THIS WRAPPER, BECAUSE `ch` RESOLVES AGAINST THE
        * ELEMENT THAT DECLARES IT. On the wrapper it inherited 16px (1ch = 10px), so
        * `max-w-[70ch]` computed to a flat 700px — and the copy inside is smaller: `text-sm`
        * (1ch = 8.75px) rendered 80ch and `text-xs` (1ch = 7.5px) rendered 93ch, against the
        * 65–75ch measure this cap exists to hold. Measured across 10 content routes: 79 of 215
        * text blocks were over 75ch, the longest line 106 characters.
        * ✅ On the children it resolves per element: 612px for 14px copy, 525px for 12px copy —
        * both exactly 70ch, which is what the class always claimed.
        * ⛔ `[&_p]` (DESCENDANT), NOT `[&>p]` (CHILD) — I shipped the child version first and it was
        * WORSE than the bug: most paragraphs on these pages are nested inside sub-wrappers, so they
        * matched nothing and lost the cap altogether. Measured on /regulations: 107 of 109 blocks
        * over 75ch, longest 109ch, against 79 of 215 before the change. The scope has to be every
        * descendant — the same reach the wrapper cap had; the only thing changing is WHERE `ch`
        * resolves.
        * ⚠️ THE WRAPPER CAP STAYS TOO, and dropping it was a regression a reviewer caught: every
        * block that is not a `p` or an `li` — tables, callouts, figures — lost its only bound and
        * ran the full container width. Keeping both means text resolves `ch` against its own size
        * (612px at 14px, 525px at 12px) while everything else keeps the 700px it always had.
        * ⚠️ `/terms` already did it this way; this brings the shared component in line.
        * ⚠️ 60ch ON THE TEXT, NOT 70 (C-TYPO, 2026-09-29). `ch` is the width of "0", and this face's
        * average glyph is ~14% narrower, so a 70ch box set lines of 77–82 characters on /terms
        * (measured median at 1440) — past the 75 the cap exists to hold. 60ch lands at ~65–70. The
        * wrapper keeps its 70ch: it bounds tables and callouts, which have no line length.
        */}
      <div className={cn('space-y-3', title && 'mt-4', !wide && 'max-w-[70ch] [&_p]:max-w-[60ch] [&_li]:max-w-[60ch]')}>{children}</div>
    </section>
  )
}
