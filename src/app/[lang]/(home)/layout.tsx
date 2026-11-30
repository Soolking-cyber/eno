import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { SITE_NAME } from '@/lib/edition'
import { Bilingual } from '@/components/marketplace/bilingual'
import { PREPAINT_SCRIPT } from '@/lib/explorer-url'
import { VI_PILOT } from '@/lib/lang-pinned'
import { LangPilotSwitch } from '@/components/marketplace/lang-pilot-switch'
import { LangSuggestionBanner } from '@/components/marketplace/lang-suggestion-banner'
import { PartnerStrip } from '@/components/marketplace/partner-strip'
import { POSTING_IS_FREE } from '@/lib/site-identity'

/** The home page's name in each language, after the pilot switch's label (lang-pilot-switch.tsx). ⚠️ Not "Home": that is the
 *  furniture category's English name, so "English: Home" was one anchor for / and /c/furniture-appliances (Seobility crawl 10). */
const HOME_TWIN_NAME = { en: 'Home page', vi: 'Trang chủ' }

/**
 * ⛔ THE `/vi` PILOT'S SWITCHER AND BANNER (SEO wave B, V3b) MOUNT ONLY WHILE `/` IS A LIVE PILOT PATH —
 * never today (VI_PREFIX_PATHS is empty until V5), so this layout's HTML is unchanged. The switcher reads
 * `params` itself (lang-pilot-switch.tsx), which keeps this file free of any await.
 */
const PILOTED = VI_PILOT.live.includes('/')

/**
 * ⚠️ UX3 FAST-8 (2026-10-05): `(home)/loading.tsx` is gone — the feed and its LCP photo render inline, not in
 * `<div hidden id="S:0">` (phone LCP 1,556 → 1,020 ms, measured A/B). The note below is why the heading lives here.
 * ⛔ THE HOME PAGE'S HEADER, `<main>` AND H1 RENDER HERE — above where `(home)/loading.tsx` was until UX3 FAST-8 — SO THAT CRAWLERS
 * CAN READ THEM. A loading file wraps its page in a Suspense boundary, and React moves a finished
 * boundary over 500 B into `<div hidden id="S:0">` at the end of the body whenever the shell's bytes plus
 * the boundary's pass 12,800 B — always, on this page, cached HTML and bots included (the rule and its
 * source lines are in src/app/[lang]/crawler-visible-html-contract.test.ts). Before SEO wave B, H1c, the
 * page rendered all of this itself, inside the boundary: crawlers got the header and `<main>` twice (the
 * skeleton's and the page's) and the H1 under `[hidden]`. A loading file never wraps the layout in its
 * own folder, so what renders here is in place in the first chunk.
 * The feed keeps its skeleton (owner's hybrid, 2026-09-27); only the listing page lost its skeleton.
 *
 * ⛔ NO DATA. The H1 is the site's title opening on the constant `SITE_NAME` (2026-11-17; before, the bare name), sr-only as it has been since 2026-08-02 (owner), and
 * nothing here awaits anything: whatever a layout awaits delays the whole first chunk.
 * ⚠️ THE ONE H1 IS THIS ONE. `<ListingsExplorer>` renders the same sr-only heading by default when it is
 * not seller-scoped; `(home)/page.tsx` turns it off with `siteHeading={false}`. Both at once is two H1s
 * once `S:0` is revealed. (On `/s/[handle]` the explorer's default is off: the shop's name is the H1.)
 * ⚠️ NO `<Suspense>` in this file (contract test): around `{children}` it would hide the page again.
 *
 * ⛔ THE ONE SCRIPT HERE IS STATIC, AND THIS IS THE ONLY PLACE IT WORKS (E-SSR phase 1, 2026-09-29).
 * `PREPAINT_SCRIPT` (src/lib/explorer-url.ts) marks `<html>` when the URL directs the feed, so the ISR
 * seed — the unfiltered home, served for every query string — is masked from the first paint instead of
 * posing as the answer to /?q=honda for the seconds hydration takes. It must run BEFORE the seed can
 * paint, i.e. in the first chunk: in the page it would sit inside `S:0`, parsed after the skeleton has
 * already been shown. It is a constant string — no data, no await — so the first-chunk rules above hold.
 */
export default function HomeLayout({ children, params }: { children: React.ReactNode; params: Promise<{ lang: string }> }) {
  return (
    <div className="flex min-h-page flex-col home-wash">
      {/* ⛔ PULL-TO-REFRESH WAS REMOVED HERE ON 2026-09-19 — owner: "pull down to refresh is too
          sensitive remove it for now". It fired on ordinary downward flicks near the top of the feed,
          which on a browse surface costs a scroll every time it misreads one.
          ⚠️ "FOR NOW". The whole thing is one commit in history (`src/lib/pull-to-refresh.ts`, its
          test and `pull-to-refresh.tsx`) and comes back by reverting this. What to change before it
          does: PULL_THRESHOLD was 64px of PULL — 128px of finger after the half-resistance — and the
          gesture became live on the first downward pixel at scrollY 0. A slop distance before the
          gesture engages at all, and a higher threshold, are the two dials; the arithmetic module
          existed precisely so they could be tuned and tested without a touchscreen. */}
      {/* NO hero-wordmark preload any more: the hero heading is sr-only on both editions as of
          2026-08-02 (owner), so there is no hero image left to preload and <LogoWordmark> is gone.
          The wordmark that remains is the HEADER's, which sits at the very top of the initial
          markup — the preload scanner finds it immediately, and a <link rel=preload> would only
          duplicate a request the parser is already about to make. Do not add one back.

          The history is worth keeping because it cost real debugging: the preload used to live in
          the page's Server Component, was hoisted to <head>, and was NOT cleaned up on soft
          navigation, so it leaked onto every non-home route and warned "preloaded but not used".
          Moving it into the client component fixed that; deleting the hero image removed the need
          entirely. */}
      <Header />
      {/* The partner band (owner, 2026-11-09): official partners' logos drifting right to left, under the header so the
          header keeps the top and its notch inset (why: partner-strip.tsx). Static roster, no data — this layout awaits nothing. */}
      <PartnerStrip />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-4">
        {/* The site in words, not the bare name (owner 2026-11-17: "Single H1 with reasonable length — only 6 characters … worth
            it?"). It still opens on SITE_NAME, the name Google's brand review reads ("free" follows POSTING_IS_FREE). Its own words,
            not the footer's tagline (Seobility, 2026-11-23: the h1 and the footer's h2 were the same sentence on every crawl of the
            home page); both languages inline. Static: nothing awaited. */}
        <h1 className="sr-only">{POSTING_IS_FREE
          ? <Bilingual en={`${SITE_NAME} — free classifieds in Vietnam: homes, cars, jobs and used goods for expats and locals`} vi={`${SITE_NAME} — rao vặt miễn phí tại Việt Nam: nhà, xe, việc làm và đồ cũ cho người nước ngoài và người Việt`} />
          : <Bilingual en={`${SITE_NAME} — classifieds in Vietnam: homes, cars, jobs and used goods for expats and locals`} vi={`${SITE_NAME} — rao vặt tại Việt Nam: nhà, xe, việc làm và đồ cũ cho người nước ngoài và người Việt`} />}</h1>
        {/* The site in one paragraph, for a screen reader and a parser, sr-only like the H1 above (aeo.js "Page Citability",
            2026-11-26: Answer Blocks scored the home 0 of 25, since nothing in its first 8,000 characters of text is a sentence
            of 20+ words — the feed is titles and prices). ⛔ NOT DRAWN: the owner dropped a visible intro here on 2026-11-24
            ("why so ugly, do we really need it?") — products first. Static, nothing awaited (first-chunk rules above); "free"
            follows POSTING_IS_FREE like the H1. It opens on a capitalised word, not SITE_NAME: the scorer only counts a
            paragraph that starts /^[A-Z][a-z]/, and "eno.vn" does not. */}
        <div className="sr-only">
          <h2><Bilingual en="In brief" vi="Tóm tắt" /></h2>
          <p>{POSTING_IS_FREE
            ? <Bilingual en="Vietnam’s classifieds for expats and locals: apartments and rooms to rent, jobs, teachers and everyday services, cars and motorbikes, furniture, electronics and second-hand goods. Browsing and posting are free, and listings and chat are translated into your language." vi="Rao vặt tại Việt Nam cho người nước ngoài và người Việt: căn hộ và phòng cho thuê, việc làm, giáo viên và dịch vụ hằng ngày, ô tô và xe máy, nội thất, đồ điện tử và đồ cũ. Xem tin và đăng tin đều miễn phí, tin đăng và tin nhắn được dịch sang ngôn ngữ của bạn." />
            : <Bilingual en="Vietnam’s classifieds for expats and locals: apartments and rooms to rent, jobs, teachers and everyday services, cars and motorbikes, furniture, electronics and second-hand goods. Listings and chat are translated into your language." vi="Rao vặt tại Việt Nam cho người nước ngoài và người Việt: căn hộ và phòng cho thuê, việc làm, giáo viên và dịch vụ hằng ngày, ô tô và xe máy, nội thất, đồ điện tử và đồ cũ. Tin đăng và tin nhắn được dịch sang ngôn ngữ của bạn." />}</p>
        </div>
        <script dangerouslySetInnerHTML={{ __html: PREPAINT_SCRIPT }} />
        {/* ⛔ THE FIRST PAINT WAITS FOR THE RESULTS ROW (speed audit, 2026-11-03). A 40 KB page arrives over several packets and the browser paints between them, so a
            phone watched the header's icons slide over, a filter chip grow from 14 px to 91 px and rows appear one by one. Everything above the feed is the first 9 KB:
            ~50 ms on a slow phone. Chromium; elsewhere the attribute does nothing and the page paints as it did. Parsing finished also releases it.
            ⚡ SPLIT BY WIDTH (phone LCP round, 2026-11-30). "The first 9 KB" stopped being true: #results now sits ~230 KB into
            the HTML (the category rail and every phone lane come first), and the hold lasts until it is FULLY parsed. From sm the
            feed IS the first screen, so the results row stays the target there. Below sm the first screen is Trending + the
            first product lane, and #results is ~3,800 px down: the phone waits for #home-first-screen-end instead
            (listings-explorer.tsx, after that lane). A `media` that does not match makes the link not render-blocking; range syntax, so
            the two queries meet exactly at 40rem with no fractional width matching neither. Measured (proxy, live HTML, 4x CPU,
            390-412 px): first paint 936 -> 660 ms, the same whole first screen in its first frame. A directed phone link (/?category=…,
            lanes display:none, the same ISR document) paints its header ~60 ms sooner and its feed placeholders ~100 ms after
            that, in one frame, where they used to come with the header. */}
        <link rel="expect" href="#results" blocking="render" media="(width >= 40rem)" />
        <link rel="expect" href="#home-first-screen-end" blocking="render" media="(width < 40rem)" />
        {children}
        {/* ⛔ THE `/vi` PILOT'S SWITCHER LEFT THE FIRST SCREEN (owner, 2026-10-18: products first on a phone) — it was a
            16px row of its own above the category tiles. It stays a server-rendered `<a hreflang>` to the twin (CS-3
            V3b-4: crawlers and readers without JavaScript keep the link), now at the end of the page; on a phone the
            Account sheet's Language row, on a desktop the header's language button (owner, same day), and the footer's
            picker go to the twin as well (setLang → pinnedPair).
            ⚠️ NOT DRAWN ON A PHONE (batch 66, 2026-11-11): there it stood alone in a 48px row between a thin answer and the
            footer, whose own language picker sits right under it. `max-sm:sr-only` keeps the server-rendered <a hreflang> in the
            HTML and the accessibility tree (crawlers, screen readers), and `focus-within:not-sr-only` draws it again while a keyboard
            is on it (WCAG 2.4.7: no invisible focus) — on an OUTER wrapper, because `not-sr-only` also zeroes padding and the row keeps
            its own on the inner one; from sm it is drawn where it was. */}
        {PILOTED && <div className="max-sm:sr-only max-sm:focus-within:not-sr-only"><div className="flex justify-end pb-6 pt-2"><LangPilotSwitch path="/" params={params} name={HOME_TWIN_NAME} /></div></div>}
      </main>
      {PILOTED && <LangSuggestionBanner />}
      {/* The operator's full disclosure lives on the home page only (owner, 2026-11-26 — footer.tsx `companyDetails`). */}
      <Footer companyDetails />
    </div>
  )
}
