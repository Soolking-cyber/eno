'use client'

import Link from 'next/link'
import { memo, startTransition, useEffect, useId, useRef, useState, type CSSProperties, type FocusEvent, type ReactNode } from 'react'
import { preload } from 'react-dom'
import { FrozenUntilNear } from '@/components/ui/frozen-until-near'
import { Pause, Play } from '@/components/ui/icons'
import { Toggle } from '@/components/ui/toggle'
import { useLanguage } from '@/context/language-context'
import { partnerLogoSrcSet, stripHref, stripPartners, type StripPartner } from '@/lib/partner-strip'
import { LANE_HEADER_ROW, LANE_TITLE } from './shelf'

/** The top band's page box: the home layout's max-w-7xl and gutters, so its row (and hairline) is as wide as the content under it. */
function Frame({ top, children }: { top: boolean; children: ReactNode }) {
  return top ? <div className="mx-auto h-full w-full max-w-7xl px-3 sm:px-6 lg:px-8">{children}</div> : <>{children}</>
}

/**
 * How many times the roster repeats inside each HALF of the looping track. ⛔ A SEAMLESS LOOP NEEDS ONE HALF AT LEAST AS WIDE
 * AS THE BAND: the track slides by -50%, so a half narrower than the viewport shows blank space before the restart (review,
 * 2026-11-09: one eno.vn roster measured ~944 px against ~1,100 px of band on a 1,280 px desktop; eno.forum's four partners
 * are narrower still). Three rosters per half is ~2,800 px on eno.vn and ~2,100 px on eno.forum — wider than `max-w-7xl`.
 */
const REPEAT = 3
/** Seconds per item in one half: the drift speed (~40 px/s on eno.vn), whatever the roster's length. */
const SECONDS_PER_ITEM = 3.8
/** `sm` and up, in rem like the classes that show and hide the two placements (a larger default font moves all of them together). */
const SM_UP = '(min-width: 40rem)'

/**
 * The home page's partner band (owner, 2026-11-09): eno's official partners' own logos, each with one word for what they do,
 * drifting right to left, from `sm` up (on a phone it holds still, below). The roster, the logos' provenance and the
 * edition rule live in src/lib/partner-strip.ts.
 *
 * ⛔ ON A PHONE THE BAND HOLDS STILL (owner, 2026-11-14, verbatim: "8 still band"; round 15 mock r15b, blind Opus
 * +0.13/+0.11, GPT +0.03). It reverses the 2026-11-09 "drifting right to left" ON PHONES ONLY: the feed copy (below `sm`)
 * never loops — no repeats, no `data-loop`, no Pause toggle (nothing moves, so WCAG 2.2.2 asks for none) and no edge fade
 * (globals.css). It starts at the first partner and scrolls by hand; the logos and their one word stay. It is the server's
 * one still row as before, so the first chunk, the crawler HTML and hydration are unchanged. Nothing resets its scroll: a
 * swipe made before hydration, a focus scroll and a restored page keep their offset, and a fresh view is at 0 because
 * nothing moves it. From `sm` up the top copy is unchanged: the CSS MARQUEE, IT CAN BE STOPPED and BACK TO 0 rulings below
 * are the top copy's.
 *
 * ⛔ UNDER THE HEADER, NOT ABOVE IT. Above, it would take the iPhone notch inset the sticky header keeps (header.tsx's
 * page-at-top dance exists for the prelaunch bar alone) and push eno's own wordmark off the top of the page. As the first
 * band of the page it reads as eno introducing its partners, and it scrolls away with the content.
 *
 * ⛔ A CSS MARQUEE (the top copy, from `sm` up; globals.css `.partner-strip-*`): the track holds two equal halves and
 * slides by exactly one half (-50%), so the loop is seamless and the motion runs on the compositor. THE REPEATS ARE
 * ADDED AFTER HYDRATION: this band sits in the home page's first chunk, whose bytes are budgeted
 * (crawler-visible-html-contract.test.ts, the 12.8 KB rule), and crawlers have no use for every partner link six times —
 * so the server sends ONE still row (complete and readable as it is) and the loop starts once the repeats exist (`data-loop`). Every repeat is `aria-hidden` with its links out of the tab
 * order, so a screen reader and a keyboard meet each partner once. Keyboard focus stops the loop at its start so the focused
 * link is in view (`:focus-visible` only — a mouse click must not move the link it is clicking; globals.css).
 *
 * ⛔ IT CAN BE STOPPED (WCAG 2.2.2, review 2026-11-09), wherever it moves (the top copy, from `sm` up): moving content that
 * runs longer than five seconds needs a pause a touch user can reach, not only hover or focus — the Pause toggle at the
 * band's end (a real `<button aria-pressed>`, ui/toggle). Paused, the band stops at its start and scrolls by hand, so a
 * touch screen reaches every partner; Play resets the scroll and resumes. Hover holds it in place. Under
 * `prefers-reduced-motion` it never moves: the repeats and the toggle are hidden and the row scrolls by hand.
 *
 * ⛔ NO LAYOUT SHIFT: every logo carries its intrinsic width/height and a fixed CSS height, and the band has a fixed height.
 *
 * ⛔ ON A PHONE IT IS IN THE FEED, NOT UNDER THE HEADER (owner, 2026-11-10: "1-6 1 by one go", item 5 of the decision
 * scorecard). Under the header it was the first thing on Home and on every search and category result, so a search for
 * "iphone" opened on Motorbikes and Moving, and it was one of five bands before the first listing. Blind A/B against that:
 * codex 6.85 to 7.03, Fable 7.09 to 7.34. Two placements of this one component, each shown at its own widths by a class:
 *   · `top`  (the home layout): from `sm` up, exactly as before; hidden below it;
 *   · `feed` (listings-explorer.tsx): below `sm` only — since 2026-11-14 the PARTNERS LANE among the home page's phone lanes
 *     (below). A search or a category result shows no band on a phone at all.
 * Both are in the server's HTML (a row inserted after hydration would push the feed down), so each sends its one still
 * row; only the top copy, from `sm` up, runs the loop and grows the repeats (the feed copy holds still, above).
 *
 * ⛔ THE PHONE'S COPY IS A LANE NOW, NOT A GRID ROW (owner-approved 2026-11-14, cook r04 home-b "lanes as rails": "after this
 * cook round build all best options and deploy"). It reverses 2026-11-10's "a full-width row after the second row of the
 * undirected home feed" and its hairline above and below: on a phone the home page's lanes lead (listings-explorer.tsx, the
 * `data-home-lanes` block), and Partners is one of them — a `t-h2` heading like every lane ("Partners" / "Đối tác", the word
 * the band always carried) over a still rail of tiles, one per partner, white with the chips' hairline at the photo radius.
 * The 2026-11-14 still band is kept whole: one roster, no loop, no Pause, no fade, scrolled by hand, its logos fetched once on
 * screen, `data-partner-band`.
 * ⛔ BEFORE THE SECOND CATEGORY LANE, THREE WHOLE TILES, THE MARK OVER ITS WORD (owner-approved 2026-11-15 (build 7), cook r07
 * home; it reverses r04's place after that lane and its 220×56 tiles with the logo beside the word): the lane splits
 * Outstanding businesses from Services, the two lanes of sellers' flyers. Each tile is a third of the row less the next
 * tile's 24px edge, 72 tall, the partner's mark in its own colours over its one word (14/18 bold), centred
 * (globals.css `.partner-strip-feed`).
 * ⛔ AFTER THE PRODUCT LANES, BEFORE OUTSTANDING BUSINESSES AND SERVICES; EXACT THIRDS, RAISED (owner-approved 2026-11-15
 * (build 8), cook r08 home — it reverses build 7's place before the second category lane and its 24px edge of the fourth
 * tile): the lane closes the product lanes and opens the flyer lanes (src/lib/home-lanes.ts LATE_LANE_SLUGS); its three
 * whole tiles fill the text column and nothing of the fourth shows (the blind critics marked that cut tile broken); each
 * tile is raised like the category pills (globals.css `.partner-strip-feed`). The still band itself is unchanged.
 */
// The feed copy's preload key (see its effect): any string; `sizes` does nothing for an x-descriptor srcset.
const FEED_PRELOAD_SIZES = '1px'
// ⚡ Memoized (phone home, 2026-11-25): its one prop is a constant, and it re-rendered its 20 logos with every explorer render.
export const PartnerStrip = memo(function PartnerStrip({ placement = 'top' }: { placement?: 'top' | 'feed' }) {
  const { tr } = useLanguage()
  const headingId = useId()
  const feed = placement === 'feed'
  const partners = stripPartners()
  // From `sm` up only, and ahead of the stylesheets (why and what was measured: PartnerItem).
  // ⚠️ React keys an image preload by its srcset (by its href when it has none) and the first one wins: a plain eager `<img>`
  // with this srcset rendered earlier on the page would preload it for every width. Nothing else on the page draws them.
  // ⚠️ The preload carries the image's own srcset (partnerLogoSrcSet): with the href alone a 1x desktop would fetch the 96 px
  // original here and its 1x file again for the <img>.
  if (placement === 'top') for (const p of partners) preload(p.logo.src, { as: 'image', media: SM_UP, fetchPriority: 'high', imageSrcSet: partnerLogoSrcSet(p) })
  const [looping, setLooping] = useState(false)
  const [paused, setPaused] = useState(false)
  const viewport = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const mq = typeof window.matchMedia === 'function' ? window.matchMedia(SM_UP) : null
    let warmed = false
    let unwatch: (() => void) | null = null
    let first = true
    const sync = () => {
      // Whether this copy is on screen at this width.
      const shown = mq ? (placement === 'feed') !== mq.matches : true
      // ⛔ The feed copy never loops (owner, 2026-11-14: "8 still band"), and its scroll is the visitor's: never reset.
      // A desktop's hidden feed copy is never shown, so it stays lazy and fetches nothing.
      // ⚡ ON SCREEN, ITS LOGOS ARE PRELOADED, NOT TURNED EAGER (2026-11-25, phone home profile). Switching 20 <img>s from
      // `loading="lazy"` to "eager" after hydration cost ~5 ms per image at 4× CPU (100 ms), measured per setAttribute, all
      // inside the commit right after hydration, plus a re-render of every PartnerItem. A preload per logo (its own srcset,
      // so it is the file the <img> picks) fetches the same bytes with no attribute change. A logo scrolled in by hand is then
      // read from the cache. Once per mount.
      // ⛔ `imageSizes` IS WHAT MAKES IT A SECOND PRELOAD (found 2026-11-25 by the e2e): React keys an image preload by its
      // srcset (+ imagesizes when it is a string), and the top copy has already preloaded these very srcsets with
      // `media="(min-width: 40rem)"`, so without it this call was deduplicated into that one and a phone fetched nothing.
      // The srcsets are x-descriptors, which a browser picks by pixel density and for which `sizes` has no effect, so the
      // value changes the key and nothing else.
      // ⚡ WARMED WHEN THE STRIP IS ACTUALLY ON SCREEN (2026-11-29, phone home), not when the feed copy is merely the one shown at
      // this width: `shown` is true for every phone from mount, so all 23 logos (~133 KB) were preloaded at ~1.4 s, right after
      // hydration, racing the first card photo on a phone link. Scrolling the strip into view still warms them before a hand
      // drags the row; the logos that start inside the viewport are fetched by their own lazy <img>s as before.
      if (placement === 'feed') {
        // Widened to a desktop with the strip not yet seen: the hidden copy must fetch nothing, so the pending watch goes.
        if (!shown) { unwatch?.(); unwatch = null; return }
        if (warmed || unwatch) return
        const warm = () => { warmed = true; for (const p of stripPartners()) preload(p.logo.src, { as: 'image', imageSrcSet: partnerLogoSrcSet(p), imageSizes: FEED_PRELOAD_SIZES }) }
        const el = viewport.current
        if (!el || typeof IntersectionObserver !== 'function') { warm(); return }
        const io = new IntersectionObserver((entries) => {
          if (!entries.some((e) => e.isIntersecting)) return
          io.disconnect(); unwatch = null
          warm()
        })
        io.observe(el)
        unwatch = () => io.disconnect()
        return
      }
      // Back to 0 before the loop runs again, as after a pause: a scroll left behind by hand while this copy was the
      // still row would offset the resumed -50% loop (commit review).
      // ⚡ Not on the first call (desktop speed, 2026-11-30): the row starts at 0, and the write forced a layout in the middle of
      // the post-hydration effects (the same reason as the resume reset below).
      if (shown && !first && viewport.current) viewport.current.scrollLeft = 0
      first = false
      // ⚡ The loop's second copy (~600 elements on a desktop) renders in a transition: time-sliced, after the urgent work.
      startTransition(() => setLooping(shown))
    }
    sync()
    // `?.` on the method too: a media query list without addEventListener (WebKit before 14) keeps its first answer.
    mq?.addEventListener?.('change', sync)
    return () => { mq?.removeEventListener?.('change', sync); unwatch?.() }
  }, [placement])
  // ⛔ BACK TO 0 BEFORE THE LOOP RUNS AGAIN (the top copy, the only one that loops). Keyboard focus and the paused state
  // both stop the animation and let the row scroll (globals.css); a scroll left behind would offset the resumed -50% loop
  // and show a gap at its end (review). The still feed copy keeps the visitor's hand scroll (owner, 2026-11-14).
  // ⚡ Not on mount (phone home, 2026-11-25): the row starts at 0, and writing scrollLeft forces a layout, which here landed in
  // the middle of the page's post-hydration effects. A resume (paused → playing) still resets it.
  const resumedOnce = useRef(false)
  useEffect(() => {
    if (!resumedOnce.current) { resumedOnce.current = true; return }
    if (placement === 'top' && !paused && viewport.current) viewport.current.scrollLeft = 0
  }, [paused, placement])
  const onBlur = (e: FocusEvent<HTMLDivElement>) => {
    if (looping && !paused && !e.currentTarget.contains(e.relatedTarget as Node | null)) e.currentTarget.scrollLeft = 0
  }
  if (!partners.length) return null
  const label = (p: StripPartner) => tr(p.label.en, p.label.vi)
  // Server, and the feed copy always: the roster once. The looping top copy: two halves of REPEAT rosters each; only the
  // very first roster is the real one.
  const copies = looping ? REPEAT * 2 : 1
  const items = Array.from({ length: copies }, (_, copy) =>
    partners.map((p) => <PartnerItem key={`${copy}-${p.handle}`} partner={p} repeat={copy > 0} label={label(p)} tile={feed} />))
  const duration = { '--partner-strip-duration': `${Math.round(partners.length * REPEAT * SECONDS_PER_ITEM)}s` } as CSSProperties
  const inner = (
    <>
      {feed ? (
        // The lane's heading row, the same as every other lane's (shelf.tsx LANE_*).
        <div className={LANE_HEADER_ROW}>
          <h2 id={headingId} className={LANE_TITLE}>{tr('Partners', 'Đối tác')}</h2>
        </div>
      ) : null}
      {/* The lane's viewport bleeds to the screen edges itself (globals.css), so its wrapper adds no gutter. The top band sits in the
          page's own box (the home layout's max-w-7xl and gutters), and its row draws the hairline at that width. */}
      <Frame top={!feed}>
        <div className={feed ? undefined : 'partner-strip-row flex h-full w-full items-center gap-3 sm:gap-4'}>
          {feed ? null : <span className="shrink-0 text-2xs font-semibold text-ink-4">{tr('Partners', 'Đối tác')}</span>}
          <div ref={viewport} className="partner-strip-viewport" onBlur={onBlur}>
            <ul className="partner-strip-track" data-loop={looping ? '' : undefined} data-paused={paused ? '' : undefined} style={duration}>
              {items}
            </ul>
          </div>
          {looping && (
            <Toggle
              pressed={paused}
              onPressedChange={setPaused}
              aria-label={paused ? tr('Play the partner logos', 'Chạy logo đối tác') : tr('Pause the partner logos', 'Dừng logo đối tác')}
              className="partner-strip-pause inline-flex size-7 shrink-0 items-center justify-center rounded-full text-ink-4 transition-colors hover:bg-tint hover:text-ink"
            >
              {paused ? <Play size={14} aria-hidden /> : <Pause size={14} aria-hidden />}
            </Toggle>
          )}
        </div>
      </Frame>
    </>
  )
  // The lane is named by its own heading; the top band, which has only the small word, by a label.
  if (feed) return <section aria-labelledby={headingId} data-partner-band="" className="partner-strip-feed sm:hidden">{inner}</section>
  // ⚡ The top band is display:none on a phone, yet a phone hydrated it (~50 components, measured 2026-11-30): frozen there
  // (ui/frozen-until-near.tsx `frozenWhen`), so React never renders it at that width; from `sm` it hydrates as before.
  return (
    <FrozenUntilNear as="section" aria-label={tr('eno partners', 'Đối tác của eno')} className="partner-strip max-sm:hidden" frozenWhen="(max-width: 39.99rem)">
      {inner}
    </FrozenUntilNear>
  )
})

/**
 * ⛔ A PHONE NEVER FETCHES THE TOP COPY'S LOGOS, AND A DESKTOP HAS THEM IN ITS FIRST PAINTED FRAME (speed plan R26,
 * 2026-11-10; third version 2026-11-11, each one measured in real browsers against the live build).
 * React puts a `<link rel="preload" as="image">` in `<head>` for every plain eager `<img>` it server-renders, so all
 * five logos were fetched with the CSS and fonts on every phone home view, ahead of the first paint, though the top
 * copy is hidden there (FCP −132 ms without them on the 1.6 Mbps phone profile).
 *   · `top`, the server's row: `<img loading="lazy">`. React preloads no lazy image, and a lazy image in a
 *     `display: none` band (below `sm`) is never fetched (a browser with no lazy loading, iOS before 15.4, or with
 *     scripting off fetches them, as every phone did before). From `sm` up a lazy image alone is late (requests at 140 ms,
 *     0 of 5 logos in the first painted frame), so PartnerStrip preloads each logo itself, with the band's own media
 *     query and ⛔ `fetchPriority: 'high'`: that is what makes React write the link AHEAD of the stylesheets, where the
 *     old automatic preloads sat. Without it the link lands after the CSS and ~47 script tags and the logos still miss
 *     the first frame (0 of 5 in 21 of 21 loads); with it 5 of 5, at full speed and at 1.6 Mbps (the live build: 5 and
 *     3 of 5). A preload whose media does not match is not fetched (Firefox notes each one in the console).
 *     (2026-11-24: 20 logos, 171 KB at full size; with each screen's own copy, partnerLogoSrcSet, 29 KB at 1x, 71 KB at 2x.)
 *     ⚠️ THE PRICE, MEASURED: high priority puts 35 KB of logos ahead of the CSS, so a desktop's first paint is a
 *     little later than the live build's (median +8 ms unthrottled, +24 ms at 10 Mbps, +84 ms at 1.6 Mbps, n=3 each);
 *     with the logos left to arrive late it was 140 ms EARLIER at 1.6 Mbps but the band painted empty. Chosen: a
 *     complete first frame on desktop. On a phone at 1.6 Mbps first paint is 100–190 ms earlier than the live build's.
 *     WebKit: each logo reaches the server once per view (checked with a persistent profile and production's
 *     Cache-Control; a throwaway profile shows a second, cache-less fetch that visitors do not make).
 *     ⛔ NOT A `<picture>` over a blank image (the first version): WebKit then downloaded every logo twice.
 *   · `top`, the repeats: they exist only while this copy loops, which is only from `sm` up: plain eager `<img>`s.
 *   · `feed` (phones only, display:none from `sm` up so a desktop never fetches it): `loading="lazy"`, always, and no
 *     server preload. It has no repeats since it holds still (owner, 2026-11-14: "8 still band"); instead, once hydrated
 *     with the copy on screen, PartnerStrip PRELOADS every logo from the client (its own srcset, so the file each <img>
 *     picks). That fetches every logo right after hydration, as the eager repeats did, so a logo the visitor scrolls in
 *     by hand is not an empty tile in a browser that lazy-loads a scroller's clipped part with no margin. Until 2026-11-25
 *     the row itself turned eager instead, which cost ~5 ms per <img> attribute switch on a phone (PartnerStrip's
 *     effect). A desktop's hidden feed copy is never on screen, so it preloads nothing and fetches nothing.
 */
function PartnerItem({ partner: p, repeat, label, tile }: { partner: StripPartner; repeat: boolean; label: string; /** The phone lane's tile: its word 14/18 bold in body ink under the mark (build 7), never cut. */ tile: boolean }) {
  const fit = p.size === 'wide' ? 'partner-strip-logo-wide' : 'partner-strip-logo'
  return (
    <li className="partner-strip-item" aria-hidden={repeat || undefined} data-copy={repeat ? '1' : '0'}>
      {/* Accessible name = the logo's alt (the partner's name) + the visible word: "GoPlus Apartments". */}
      <Link href={stripHref(p)} prefetch={false} tabIndex={repeat ? -1 : undefined} className="partner-strip-link">
        <span className={p.dark ? 'partner-strip-tile partner-strip-tile-dark' : 'partner-strip-tile'}>
          <img src={p.logo.src} srcSet={partnerLogoSrcSet(p)} loading={repeat ? undefined : 'lazy'} alt={p.name} width={p.logo.width} height={p.logo.height} className={fit} />
        </span>
        <span className={tile ? 'whitespace-nowrap text-sm leading-4.5 font-bold text-body' : 'text-xs font-medium text-ink-4'}>{label}</span>
      </Link>
    </li>
  )
}
