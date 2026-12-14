import type { Metadata, Viewport } from "next";
import { UCP_HOST_JS } from "@/lib/ucp-host";
import localFont from "next/font/local";
import "../globals.css";
import { AnalyticsTags } from "@/components/marketplace/analytics-tags";
import { PageVisitPing } from "@/components/marketplace/page-visit-ping";
import { OutsideConciergeFrame } from "@/components/concierge/outside-frame";
import { AttributionCapture } from "@/components/marketplace/attribution-capture";
import { AdBeacons } from "@/components/marketplace/ad-beacons";
import { Providers } from "./providers";
import { fxSeed } from "@/lib/fx-seed";
import { LANG_CURRENCY } from "@/lib/currencies";
import { notFound } from "next/navigation";
import { IMAGE_HOLD_JS } from "@/lib/image-hold";
import { LANG_VARIANTS } from "@/lib/lang-variant";
import { VI_PILOT, folderOf, languageOfSegment, liveFolderOf, type RenderLang } from "@/lib/lang-pinned";
import { primeUiDict } from "@/lib/i18n/ui-dict.server";

// The live language folders' `[lang]` values (lower case): the only other segments this layout renders.
const LIVE_FOLDER_SEGMENTS: readonly string[] = (VI_PILOT.folders ?? []).map(folderOf);
import { APP_HOME_TWIN_JS } from "@/lib/app-home-language";
import { NATIVE_SIWA_JS } from "@/lib/native-siwa-head";
import { NO_APPLE_WEB_JS } from "@/lib/apple-web-head";
import { HIDDEN_SELLERS_HEAD_JS } from "@/lib/hidden-sellers";
import { APP_SHEET_HEAD_JS } from "@/lib/app-sheet";
import { CONCIERGE_FRAME_HEAD_JS } from "@/lib/concierge/frame-head";
import { IS_SERVICES, SITE_NAME } from "@/lib/edition";
import { X_SITE } from "@/lib/socials";
import { COMPANY, OPERATOR_REGISTERED } from "@/lib/site-legal";
import { STORE_OS_HEAD_JS } from "@/lib/app-store-links";
import { NO_ADS_HEAD_JS } from "@/lib/adsense";
import { SESSION_COOKIE_NAME_JS } from "@/lib/supabase/session-cookie";
import { MARKETPLACE_TAGLINE, SITE_TITLE } from "@/lib/site-title";
import { SITE_ROBOTS } from "@/lib/site-robots";
// The Organization/WebSite JSON-LD's entity fields (@id, sameAs, legalName…) — see that block below.
import { marketplaceOrganizationFields, ogLocaleFor, organizationAliasNode, organizationBrandFields, ORGANIZATION_TYPE, organizationId, MARKETPLACE_DESCRIPTION, POSTING_IS_FREE, registeredOperatorFields, SHARE_CARD, SHARE_CARD_ALT, toE164VN, websiteId } from "@/lib/site-identity";
// The content-hashed sprite URL, from the generated shim — never a literal here, or a glyph edit
// would preload a file that no longer exists while every icon silently fetched the new one.
import { ICON_SPRITE_CORE } from "@/components/ui/icons";
/**
 * ⚠️ THE SERVICES-EDITION SENTENCES ARE IMPORTED, NOT WRITTEN HERE, AND THAT IS THE WHOLE POINT.
 * This file compiles on BOTH editions, so a services literal sitting in an `IS_SERVICES ? … : …`
 * ternary would stay in eno.vn's artifact even though it never renders — measured, and documented
 * at the head of src/lib/edition-services-copy.ts. next.config.ts aliases that module to a stub of
 * empty strings on a marketplace build, which is the only mechanism that removes the words.
 */
import {
  SERVICES_SITE_DESCRIPTION,
  SERVICES_SITE_KEYWORDS,
  SERVICES_SITE_TAGLINE,
} from "@/lib/edition-services-copy";

/**
 * This deployment's own identity, used by everything below that describes the site to a machine.
 *
 * ⚠️ THE FALLBACK IS A LAST RESORT, NOT A DEFAULT. next.config.ts refuses to build when
 * NEXT_PUBLIC_ENO_EDITION is set and NEXT_PUBLIC_APP_URL is absent or on the wrong host, so in any
 * real deployment this env var is present and correct. The literal survives only for the
 * transitional single-deployment build, where no edition is declared.
 */
const SITE_ORIGIN = process.env.NEXT_PUBLIC_APP_URL || "https://eno.vn";

/** The operator's phone as the Organization JSON-LD states it: E.164, or null (see toE164VN). */
const ORG_TELEPHONE = toE164VN(COMPANY.phone);

/* The Organization's own description: category SCOPE that has stock, plus two facts that hold whatever the shelf holds
   ("trusted" over a shelf mostly linked from partner portals was a claim, not a description, and came out on 2026-09-27,
   with motorbikes and moving sales while those had 0 live listings; motorbikes are back since the moto partners, 2026-11-22,
   and MARKETPLACE_DESCRIPTION — the meta description, WebSite and home WebPage sentence — names them). "Free" follows
   POSTING_IS_FREE, which cites the legal clauses it rests on. The services branch is the aliased constant, never a literal
   (the JSON-LD block says why). The Organization node AND its plain-typed alias carry it (organizationAliasNode). */
const ORG_DESCRIPTION = IS_SERVICES
  ? SERVICES_SITE_DESCRIPTION
  : `${SITE_NAME} is a classifieds marketplace for expats, internationals and locals in Vietnam — rentals, jobs, furniture, electronics and more.${POSTING_IS_FREE ? " Browsing and posting are currently free." : ""} Sellers who post here carry a public trust score or, for official partners, a partner badge, and there are no payments on the platform.`;

/** The support contact, as the Organization node and its alias both state it — only behind OPERATOR_REGISTERED (the node says why). */
const ORG_CONTACT_POINT = OPERATOR_REGISTERED
  ? [{
      "@type": "ContactPoint",
      contactType: "customer support",
      email: COMPANY.email,
      ...(ORG_TELEPHONE ? { telephone: ORG_TELEPHONE } : {}),
      areaServed: "VN",
      availableLanguage: ["vi", "en"],
    }]
  : null;

/** What the plain-typed alias repeats from the node: the same description, founding date and contact (organizationAliasNode). */
const ORG_FOUNDING_DATE = (registeredOperatorFields(COMPANY) as { foundingDate?: string }).foundingDate;
const ORG_ALIAS_DETAILS = {
  description: ORG_DESCRIPTION,
  ...(ORG_FOUNDING_DATE ? { foundingDate: ORG_FOUNDING_DATE } : {}),
  ...(ORG_CONTACT_POINT ? { contactPoint: ORG_CONTACT_POINT } : {}),
};

// The pre-paint `os-ios` / `os-android` class (the phone's own store): STORE_OS_HEAD_JS in src/lib/app-store-links.ts.

/**
 * ⚠️ THE VARIABLE CLASS GOES ON <html>, NOT <body>. THIS IS THE WHOLE BUG THAT USED TO BE HERE.
 *
 * Tailwind v4's preflight styles `html,:host { font-family: var(--default-font-family, <system stack>) }`,
 * and our `@theme inline` compiles `--default-font-family` down to `var(--font-open-runde), …`.
 * next/font defines that variable on the class it hands back — so if the class sits on <body>, the
 * variable does not exist on <html>, `var()` is undefined there, the whole declaration is invalid at
 * computed-value time, and font-family falls back to the SYSTEM STACK. <body> then inherits that
 * already-resolved stack, so defining the variable on <body> changes nothing.
 *
 * That is exactly what shipped until 2026-08-05: Inter was downloaded and preloaded on every page and
 * NEVER APPLIED. Measured in headless Chrome — every Inter face reported `unloaded`, and computed
 * font-family on html/body/h1 was `-apple-system, …, Roboto, …`. Mac users saw SF, Android Roboto,
 * Windows Segoe: the marketplace had no typographic identity at all, only a wasted preload.
 *
 * TWO FACES, SPLIT BY UI LANGUAGE (owner, 2026-08-05). Inter is the default; Be Vietnam Pro is used
 * only when the interface language is Vietnamese, via `html[lang="vi"]` in globals.css. The split is
 * driven by measurement, not taste — same string, same size, versus the system stack people were
 * actually seeing while the webfont was dead:
 *
 *                     Vietnamese title      English title
 *   Inter                    +0.2%              +0.9%
 *   Be Vietnam Pro           +1.5%              +4.9%
 *
 * So Be Vietnam Pro is nearly free on the copy it was designed for and expensive on English, where it
 * cost noticeably more truncation in the feed. Inter is indistinguishable in width from the fallback,
 * which is why English goes back to it.
 *
 * Inter is a VARIABLE font (opsz + wght), so it ships one file per subset and every weight is free.
 * Be Vietnam Pro is STATIC, so its weights are enumerated: 400/500/600/700 cover 98% of call sites and
 * 800 carries the real display moments (promo-banner headline, trust score). 900 is omitted — its 3
 * call sites match down to 800 indistinguishably.
 */
/**
 * ⛔ THE OPTICAL-SIZE AXIS WAS SHIPPED, MEASURED, AND REMOVED — DO NOT RE-ADD `axes: ["opsz"]`
 * WITHOUT THE OWNER SAYING SO. The whole story is kept because the feature was CORRECT and the
 * reason it went is a priced trade-off, not a bug. Anyone reaching for it again needs the price.
 *
 * WHAT IT DID: next/font/google serves the WGHT-ONLY cut of a variable font unless the extra axes
 * are named, so a `font-variation-settings: "opsz" …` claim in globals.css had been a no-op for as
 * long as it was written. Naming the axis fixed it — one string at opsz 14 / 20 / 32 measured
 * 1209.7 / 1186.0 / 1138.5, monotonic and 5.9% end to end, where all three had been byte-identical.
 * A 40px hero and a 10px nav label stopped being drawn from the same cut.
 *
 * WHAT IT COST: +22.9 KB on the Inter latin file (48.4 → 71.3 KB built), 24.0 KB across the whole
 * preloaded set (57.3 → 81.3 KB) — two independent measurements, mine and the design session's.
 * ⚠️ And it lands on a `<link rel="preload" as="font">`, which the browser fetches at HIGHEST
 * priority, AHEAD of images. The tempting defence — "the LCP element is a photo, so fonts do not
 * gate LCP" — is exactly inverted.
 *
 * WHAT WE LEARNED AFTERWARDS, and it argues the cost was smaller than feared: on the home page at
 * 1.6 Mbps / 150 ms RTT / 4x CPU, fonts complete at ~955 ms while LCP lands at ~2956 ms. The photo
 * is ~2 s behind the fonts, so on THIS page type was not the thing gating LCP. One page, one
 * profile — but it is the honest reading.
 *
 * WHY IT IS GONE ANYWAY: owner, 2026-08-09, adjudicating the open question once the cost was on the
 * table — "need it to be fast save every byte so revert". A real 5.9% refinement in letterfit lost
 * to ~24 KB in front of the LCP image on a Vietnamese mobile connection. That is a judgement about
 * priorities, not about whether the feature worked.
 *
 * ⚠️ NOTHING ELSE UNWINDS WITH IT, AND NOTHING ELSE SHOULD. Do NOT "restore" a hand-written
 * `font-variation-settings` ladder to compensate: with no axis shipped it is a no-op, and with one
 * it PINS a single cut and defeats `font-optical-sizing: auto`, which maps opsz to computed
 * font-size continuously and for free. The ⛔ block in globals.css is still correct as written.
 */
/**
 * ONE FACE FOR THE WHOLE APP — Open Runde, self-hosted.
 *
 * Owner, 2026-08-12: *"try this font instead the current font is not good lets adapt universal
 * 1 font can it be this"*. It can, and the reason is coverage: Open Runde is a rounded cut of
 * Inter, so it inherits Inter's character set. VERIFIED rather than assumed — rendered through
 * Chrome's CDP `CSS.getPlatformFontsForNode`, which reports the font actually rasterised, every
 * Vietnamese diacritic (ệ ộ ỡ ữ ằ ẳ ẵ ặ ầ ẩ ẫ ậ đ Đ ơ Ơ ư Ư), the ₫ dong sign and plain Latin all
 * came back **Open Runde** with nothing falling through.
 *
 * ⚠️ THAT COVERAGE IS WHAT DELETES THREE FACES AND A WHOLE CLASS OF BUG. The app used to run
 * Blinker (latin) + a self-hosted Inter Vietnamese cut (unicode-range scoped) + Be Vietnam Pro
 * (under html[lang="vi"]). That arrangement is exactly what let an adjusted `local(Arial)`
 * companion face sit first in the stack and swallow every Latin glyph — the app rendered in
 * ARIAL for months and no weight written anywhere could change it. One family, no unicode-range,
 * no language split: there is no longer a stack for a fallback to win.
 *
 * ⚠️ TWO STATIC WEIGHTS — 400 AND 700 — AND THAT IS A PERFORMANCE DECISION, NOT A TASTE ONE.
 * Owner, 2026-08-13: *"drop font weights to 2 bold for prices and bold parts and normal else"*.
 * Open Runde is NOT variable ("Can you make it a variable font? -> Probably not" — the author), so
 * every weight is its own ~64 KB file. `preload: true` puts each one on a
 * `<link rel="preload" as="font">`, which the browser fetches at priority HIGH — the same band as
 * the LCP image, and issued earlier. Lighthouse against production caught exactly that: four fonts
 * (257 KB) occupying High while the promo banner's 33 KB webp — the LCP element — waited behind
 * them. Two weights halve that queue.
 *
 * ⚠️ 500 AND 600 DID NOT DISAPPEAR, THEY WERE REMAPPED. globals.css `@theme` retargets
 * `--font-weight-medium` to 400 and `--font-weight-semibold` to 700 (joining extrabold/black, which
 * were already 700 because the family has no cut above Bold). So all ~470 `font-semibold` and ~90
 * `font-medium` call sites keep their class — the class still names the TIER the author meant — and
 * the tier now spells itself with a weight that ships. The retarget is load-bearing rather than
 * cosmetic: the note in globals.css shows why CSS font-matching alone would have moved 500 down and
 * 600 up, i.e. by accident instead of by decision.
 *
 * ⚠️ SUBSET TO WHAT THE SCREEN DRAWS — 55 KB FOR THE TWO WEIGHTS. The upstream release ships the full
 * charset at ~155 KB per weight — 310 KB for two. Subset with pyftsubset to Latin-1, Vietnamese
 * (the precomposed vowels and the combining tone marks), punctuation, and the currency signs and
 * symbols the app and its listings use; scripts/gen-fonts.sh holds the exact ranges, the measurement
 * behind each, and a cmap check that proves nothing needed was dropped. It was 124 KB until speed plan
 * item 7 (2026-10-16) cut Latin Extended-A/B and the unused symbol ranges — one live listing of 2,121
 * used a letter from them, and it renders in the metric-matched fallback. Regenerate with
 * scripts/gen-fonts.sh if the upstream release moves.
 *
 * Licence: OFL-1.1, same as Inter (src/fonts/OFL-OpenRunde.txt).
 */
const openRunde = localFont({
  src: [
    { path: "../../fonts/open-runde-regular.woff2", weight: "400", style: "normal" },
    { path: "../../fonts/open-runde-bold.woff2", weight: "700", style: "normal" },
  ],
  variable: "--font-open-runde",
  display: "swap",
  // ⛔ NOT PRELOADED (phone LCP round, 2026-11-30). A font preload is fetched at HIGH from the head, alongside the 44 KB
  // render-blocking stylesheet: on the 1.6 Mbps / 4x profile the two faces (55 KB) held the stylesheet to 2.2 s and nothing
  // painted before 2.7-3.0 s. Unpreloaded, a face is requested when the first layout needs it, after the stylesheet: first
  // paint 2.4 s (live HTML A/B, applied throttling), CLS 0 — `display: swap` + the metric-matched fallbacks below draw the
  // first frame in the adjusted fallback and swap in place, without moving a line. The cost is that swap on a first visit;
  // the faces are cached for a year after it.
  preload: false,
  // next/font puts its own adjusted "openRunde Fallback" (local(Arial)) first and this list after it. Android has no face
  // named Arial for local(), so the swap there fell through to unadjusted Roboto; "openRunde Fallback Android" (globals.css)
  // is Roboto with Open Runde's metrics. Where Arial exists the Arial face still wins. ⛔ After the web face, never before
  // it — see the @font-face.
  // ⛔ SINGLE QUOTES AROUND THE FAMILY NAME. Turbopack writes this list into a double-quoted JS string (the font
  // module's style.fontFamily) without escaping it: a double quote in here is a syntax error and the build fails.
  fallback: ["'openRunde Fallback Android'", "ui-sans-serif", "system-ui", "sans-serif"],
});

/**
 * THE LINK-PREVIEW CARD, ON BOTH EDITIONS.
 *
 * This was `/listings/hero-market.png` — a seed listing photo of motorbikes in traffic, 1344x768.
 * Every time anyone pasted eno.vn or eno.forum into a chat, that is what the recipient saw: a
 * stock street scene with no wordmark, no proposition and nothing identifying the product.
 *
 * ⚠️ 1200x630 IS THE SHAPE, AND THE SOURCE BANNER IS NOT THAT SHAPE. Facebook, Twitter/X, Slack,
 * Zalo and iMessage all render `summary_large_image` at 1.91:1. The brand banner is 1942x809 —
 * 2.40:1, WIDER — so every platform would crop it, each differently, and the crop is horizontal:
 * reaching 1.91:1 takes ~200px off each side, which cuts into the `eno` wordmark on the left and
 * the right-hand photo column. Handing scrapers an unshaped image means accepting whichever crop
 * each one picks; `scripts/gen-share-card.mjs` fits the whole banner instead and fills the 65px
 * bars with a blurred copy of itself, so nothing is lost and the letterbox reads as design. The
 * blur matters because the background is a GRADIENT — flat brand-blue bars would band visibly.
 *
 * ⚠️ RELATIVE ON PURPOSE. `metadataBase` above is built from NEXT_PUBLIC_APP_URL, so this resolves
 * to the right absolute origin per edition. An absolute url here would pin both cards to one host.
 *
 * ⚠️ SHARED BY BOTH EDITIONS, WHICH IS THE DEFAULT AND IS SAFE IN THE DIRECTION THAT MATTERS: the
 * card carries no visa, itinerary or PayPal content, so it cannot leak a services surface onto the
 * licensed marketplace. It does read "The trusted marketplace for expats living in Vietnam", which
 * is eno.vn's positioning — eno.forum's own tagline leads with e-visa services via a licensed
 * partner. Gate this on IS_SERVICES the day a forum-specific card exists; do not gate it on the
 * strength of that mismatch alone, because a motorbike photo served both worse.
 */
// The file, dimensions and alt come from SHARE_CARD / SHARE_CARD_ALT (src/lib/site-identity.ts), which
// every page that sets its own `openGraph` also gets through pageOpenGraph() — one literal, so they
// cannot drift.
const OG_IMAGE = { ...SHARE_CARD, alt: SHARE_CARD_ALT };

/**
 * THE SITEWIDE DESCRIPTION, PER EDITION.
 *
 * ⚠️ IT USED TO BE ONE HARDCODED SENTENCE STARTING "eno.vn is …", ON BOTH DEPLOYMENTS. That is the
 * same class of defect as the Organization JSON-LD below, and it reached further: `description`
 * feeds the <meta name="description"> on EVERY eno.forum page, so the licensed marketplace's name
 * and self-description were the snippet Google had for every services URL — including the e-visa
 * ones. Title, applicationName and appleWebApp were already edition-aware; this was not.
 */
/*
 * ⚠️ NO MOTORBIKES AND NO MOVING SALES ON THE MARKETPLACE (2026-09-27): both shelves held 0 live
 * listings (/c/moving-sale and /motorbikes-for-sale-vietnam are noindex), and this sentence is the
 * default meta description of every page that sets none. The category list is the one the
 * Organization JSON-LD below uses — shelves with stock — and the trust clause is scoped to sellers who
 * post here, because most of the shelf is linked from partner portals and shops. "Free" follows
 * POSTING_IS_FREE (src/lib/site-identity.ts), which cites the legal clauses it rests on.
 * ⛔ NOT "THE COMMUNITY KEEPS LISTINGS HONEST" (SEO wave B, V2; CS-3 claim 7, owner 2026-10-01): an outcome
 * no code measures. What the code does is let a signed-in member report a listing (api/report/route.ts).
 * ⛔ AND NO TRUST-SCORE CLAUSE (owner 2026-10-04): "sellers who post here build public trust scores" left
 * out the official partners, who show a partner badge instead. Until 2026-11-17 it ended on the owner's approved
 * report sentence, verbatim — the one the category pages still close on (category-copy.ts REPORT_SENTENCE).
 * ⛔ 160 CHARACTERS AT MOST, SO THE REPORT SENTENCE STAYS ON THE CATEGORY PAGES, NOT HERE (owner 2026-11-17, "ok … go", after
 * Framer's AEO check "Meta description (50–160 chars)" and search snippets cutting at ~155): this was 210. layout-description.test.ts.
 */
const SITE_DESCRIPTION = IS_SERVICES ? SERVICES_SITE_DESCRIPTION : MARKETPLACE_DESCRIPTION;

/** The short form, for the OG and Twitter cards. */
const SITE_TAGLINE = IS_SERVICES ? SERVICES_SITE_TAGLINE : MARKETPLACE_TAGLINE;

// Both schemes are supported (real dark theme in globals.css `.dark`, toggled System/Light/Dark).
// viewportFit:"cover" activates env(safe-area-inset-*) so the safe-area padding the header/nav/body
// declare is honored (notch + home bar).
//
// ⛔ NO `themeColor` HERE — THE ONE <meta name="theme-color"> IS WRITTEN BY THE PRE-PAINT SCRIPT BELOW.
// This used to be a pair media-matched to the OS scheme, `#ffffff` light / `#1b1b1b` dark, and it was
// wrong three ways: it followed the OS, not the app's own toggle (OS light + app Dark painted a white
// status bar over rgb(28,29,31)); neither colour was the canvas even when they agreed (#ffffff was not
// the #f8fbfe page then); and no media query can see a choice stored in localStorage anyway.
// ⚠️ WHY IT CANNOT STAY A NEXT TAG THAT THE SCRIPT EDITS: React 19 manages a rendered <meta> as a
// "hoistable" and re-finds it by its `content` attribute (react-dom's getHydratableHoistableCache).
// Rewrite that content before hydration and React no longer recognises the node — it APPENDS a fresh
// copy with the static colour, and a later client navigation can remove the edited one. So the tag is
// owned by the script and theme-context.tsx alone; React never renders one. Its content is the
// computed `--background` (the canvas, by the rule in globals.css), falling back to the same two
// values — #ffffff / #1c1d1f (the white ground since 2026-11-14) — if the stylesheet could not be read.
// theme-color.test.tsx checks both literals against globals.css's canvas.
export const viewport: Viewport = {
  colorScheme: "light dark",
  viewportFit: "cover",
  // Android/Chromium: shrink the LAYOUT viewport when the keyboard opens so 100dvh +
  // fixed bottom bars fit above it with zero JS. iOS Safari ignores this (it overlays
  // the keyboard — handled via VisualViewport in use-virtual-keyboard.ts), so it's a
  // free correctness win on Android and a harmless no-op on iOS.
  interactiveWidget: "resizes-content",
};

// Meta Business domain verification (Business settings → Brand safety → Domains). Meta fetches the
// domain root's HTML and looks for this exact tag, so it belongs in the ROOT layout — Meta's own
// instructions warn that a tag outside <head>, or injected by client JS, does not count.
//
// ⛔ THE TOKEN IS PER DOMAIN, NOT PER BUSINESS ACCOUNT. Both domains sit in the same "eno.vn"
// business portfolio and each still carries its own hash; shipping one domain's token to the other
// fails verification silently — nothing in this repo, in CI or in the served HTML looks wrong, and
// the only symptom is "Not verified" staying put in Business settings. Read the value off each
// domain's own "Add a meta-tag" panel, never copy one across.
const FACEBOOK_DOMAIN_VERIFICATION = IS_SERVICES
  ? "wnisdnwkny81xfc3kvrk57sqe48ydz" // eno.forum — domain id 1411665247722044
  : "vsntngz30tke7wuhj0w6zeg21cnj3i"; // eno.vn — domain id 1784442246037978

/**
 * MyLead traffic-source verification (owner, 2026-09-16 — their panel offers a meta tag, an HTML
 * comment or a bare token, and the meta tag is the one that cannot be stripped by a cache or an
 * optimiser). Their crawler fetches the homepage and looks for this exact tag in the source.
 *
 * ⛔ eno.vn ONLY. The panel that issued this hash names https://eno.vn as the traffic source, and a
 * verification token is per SITE — the same reasoning the Facebook block above spells out. eno.forum
 * is a different operator and has no MyLead source registered; shipping this hash there would claim
 * ownership of a site this token was not issued for.
 * ⚠️ IT IS A PUBLIC OWNERSHIP PROOF, NOT A SECRET: it only means "whoever controls this HTML controls
 * the domain", which is why it belongs in the repo rather than in an env var.
 */
const MYLEAD_VERIFICATION = IS_SERVICES ? null : "0278b78162cad9a93d0071ce2c5cc83a";

/**
 * Pinterest "Claim your website" (owner, 2026-09-28 — Settings → Link to Pinterest → Websites, the
 * HTML-tag option). ⛔ eno.vn ONLY, for the same per-site reason as the MyLead tag above: the claim
 * was issued for https://eno.vn and a public ownership proof, not a secret.
 */
const PINTEREST_VERIFICATION = IS_SERVICES ? null : "eb401aba4319c3406a643d5aff061606";

/**
 * Seobility project verification (owner, 2026-11-25: "max out crawl settings in seobility to crawl as fast as possible" —
 * parallel crawlers need a verified project; Project settings → Verification, option B). ⛔ eno.vn ONLY, per site like the
 * tags above; a public ownership proof, not a secret.
 */
const SEOBILITY_VERIFICATION = IS_SERVICES ? null : "e35970af5979c8fa2b1410606defbeb0";

/**
 * Google AdSense site ownership (owner, 2026-11-27: "help to configure adsense" — AdSense › Sites › eno.vn, the "Meta tag"
 * option). ⛔ eno.vn ONLY, per site like the tags above; a public ownership proof, not a secret. It loads no ad script:
 * with /ads.txt (src/app/ads.txt/route.ts) it is what AdSense's site review reads. Showing ads is a separate step.
 */
const ADSENSE_ACCOUNT = IS_SERVICES ? null : "ca-pub-8024177228787683";

/**
 * Naver Search Advisor site ownership (owner, 2026-12-07: Naver for the Korean folder /ko). Registered as https://eno.vn,
 * the "HTML 태그" option. ⛔ eno.vn ONLY, per site like the tags above; a public ownership proof, not a secret.
 */
const NAVER_VERIFICATION = IS_SERVICES ? null : "798c8817f1fc4ab88447110078ffc7744248e9ee";

// The sitewide <title> (SITE_TITLE) and the marketplace's card line live in src/lib/site-title.ts.
export const metadata: Metadata = {
  metadataBase: new URL(process.env.NEXT_PUBLIC_APP_URL || "https://eno.vn"),
  // Google Search Console / Merchant Center domain verification.
  verification: {
    google: "alQ9GmeeCLxBtPVZM8CEvEDmieP7JuS4wGTrYHW5hCY",
    other: {
      "facebook-domain-verification": FACEBOOK_DOMAIN_VERIFICATION,
      ...(MYLEAD_VERIFICATION ? { "mylead-verification": MYLEAD_VERIFICATION } : {}),
      ...(PINTEREST_VERIFICATION ? { "p:domain_verify": PINTEREST_VERIFICATION } : {}),
      ...(SEOBILITY_VERIFICATION ? { seobility: SEOBILITY_VERIFICATION } : {}),
      ...(ADSENSE_ACCOUNT ? { "google-adsense-account": ADSENSE_ACCOUNT } : {}),
      ...(NAVER_VERIFICATION ? { "naver-site-verification": NAVER_VERIFICATION } : {}),
    },
  },
  title: SITE_TITLE,
  description: SITE_DESCRIPTION,
  applicationName: SITE_NAME,
  // Large image previews on every page that sets no robots of its own (src/lib/site-robots.ts): the preview key only, never
  // index/follow — a page's own `robots` replaces this one, so every noindex page stays exactly as it is.
  robots: SITE_ROBOTS,
  appleWebApp: { capable: true, title: SITE_NAME, statusBarStyle: "default" },
  // ⛔ NO `itunes` (Safari's Smart App Banner), DELIBERATELY (review 2026-11-08, codex): Safari paints it on the FIRST page of a
  // visit, beside the cookie bar, and no page code can delay or count it — the owner's "one per visit" (2026-10-18) rule
  // that InstallHint keeps through src/lib/page-asks.ts. The card asks iOS Safari instead, after engagement.
  // ⚠️ THE BRAND KEYWORD IS SITE_NAME, AND IT USED TO BE "eno.vn" TWICE — a duplicate that was
  // also the licensed company's name on the services build. Keywords are near-worthless as a
  // signal; being wrong about who the site IS is not.
  keywords: [
    SITE_NAME,
    ...SERVICES_SITE_KEYWORDS,
    "expat marketplace Vietnam",
    "Vietnam expats",
    "Viet Kieu",
    "housing Vietnam expats",
    "motorbike rental Saigon",
    "house rental Thao Dien",
    "moving sale Vietnam",
    "jobs Vietnam expats",
    "classifieds Vietnam",
  ],
  authors: [{ name: SITE_NAME }],
  // ⚠️ `email=no` ONLY. telephone=no stays off on purpose (it would stop iOS tap-to-call on numbers people type in chats —
  // commit gate, see twitter below); emails on eno are explicit mailto links, which this never touches.
  formatDetection: { email: false },
  openGraph: {
    title: SITE_TITLE,
    description: SITE_TAGLINE,
    siteName: SITE_NAME,
    type: "website",
    // The language of THESE words (English), not of the reader's variant — see ogLocaleFor.
    locale: ogLocaleFor(SITE_TITLE, SITE_TAGLINE),
    images: [OG_IMAGE],
  },
  twitter: {
    card: "summary_large_image",
    // eno.vn's X account (src/lib/socials.ts, the Organization's sameAs; owner 2026-11-19 scan). `site` only — never `creator`:
    // a listing or a shop page is its seller's content, not eno.vn's (the home page adds `creator`: home-metadata.ts).
    site: X_SITE,
    title: SITE_TITLE,
    description: SITE_TAGLINE,
    images: [OG_IMAGE],
  },
};

/**
 * ⛔ THE ROOT LAYOUT LIVES UNDER `[lang]` SO THE FIRST HTML IS IN THE VISITOR'S LANGUAGE.
 * src/proxy.ts rewrites every page request to `/en/…` or `/vi/…` (public URLs unchanged); this segment
 * turns that into `<html lang>` and the provider's starting language, and ISR keeps one copy per
 * variant. Only `en` and `vi` exist — the proxy never emits anything else, and a public `/en/…` or
 * `/vi/…` 404s there — so anything else reaching here is a bug and 404s too.
 */
export function generateStaticParams() {
  return LANG_VARIANTS.map((lang) => ({ lang }));
}

export default async function RootLayout({
  children,
  params,
}: Readonly<{
  children: React.ReactNode;
  params: Promise<{ lang: string }>;
}>) {
  const { lang: raw } = await params;
  // A live language folder (src/lib/lang-pinned.ts LIVE_FOLDERS: the proxy rewrites `/ko/c/x` to `/ko/c/x`) renders too; a
  // folder that is not live never reaches here from the proxy, and 404s if anything else sends it.
  if (!(LANG_VARIANTS as readonly string[]).includes(raw) && !LIVE_FOLDER_SEGMENTS.includes(raw)) notFound();
  const seg = raw as RenderLang;
  const lang = languageOfSegment(seg);
  // ⛔ A language folder's page renders its interface in its language on the server: its UI dictionary is primed here, BEFORE
  // the providers render, and a failure fails the render (Next keeps the last good copy) — never an English page cached
  // under `/ko/` (src/lib/i18n/ui-dict.server.ts; the provider's MtDictGate reads it).
  const folder = liveFolderOf(seg);
  if (folder) await primeUiDict(folder);
  return (
    <html lang={lang} className={`${openRunde.variable}`} suppressHydrationWarning>
      <head>
        {/* The no-JavaScript theme-color. With scripting ON the parser reads a <noscript> in <head> as
            raw text, so this creates NO element and the script below owns the one live tag; with
            scripting OFF it is the tag. #ffffff, not a light/dark pair: without JS nothing ever
            adds `.dark`, so the canvas is the light one whatever the OS prefers. */}
        <noscript>
          <meta name="theme-color" content="#ffffff" />
        </noscript>
        {/* Set the theme class BEFORE paint to avoid a flash of the wrong scheme —
            reads the persisted System/Light/Dark choice + the OS preference. Kept
            in sync with ThemeProvider. It then writes the page's ONE theme-color meta from
            the resolved canvas colour (see the note on `viewport` above) — this inline
            script runs after the stylesheets it follows have loaded, so `--background` is
            readable here; the literal fallbacks cover the case where it is not. Also sets the native + native-<platform>
            classes pre-paint (Capacitor injects window.Capacitor at documentStart
            in remote-server mode): the html.native-ios overscroll rule (iOS
            pull-to-refresh reachability) must hold from first paint, not from
            hydration. native-bootstrap re-adds the same classes later —
            idempotent, kept as the fallback.

            ⚠️ `<html lang>` IS OVERRIDDEN HERE ONLY FOR A MACHINE-TRANSLATED LANGUAGE (SEO wave B, V1), AND ONLY OVER AN
            ENGLISH DOCUMENT (`=== 'en'`, which for en|vi is the old `!== 'vi'`): a language folder's page (`/ko/…`) is
            already rendered in its language for everyone, so a stored `fr` must not relabel it.
            English and Vietnamese are server-rendered, so the server's `lang` is already the truth for
            them — and on a fixed-language guide (src/lib/lang-pinned.ts) it is the truth EVEN WHEN the
            stored choice is the other one: a Vietnamese guide read by an English visitor is Vietnamese,
            and stamping `lang="en"` on it before paint told screen readers and crawlers otherwise.
            Nor over a Vietnamese document at all: a machine-translated choice renders the English
            variant, so a `vi` document with one stored is a pinned Vietnamese guide — or a visitor
            whose cookie cannot be written, whom the provider corrects at hydration (the stamp used to
            do it before paint; that brief window is the accepted cost). An English guide
            read in a machine-translated language still gets that language's stamp, as every English
            page does: the pin is en | vi, and the machine-translated layer sits on the English variant.

            ⚠️ THE SPLASH HIDE LIVES HERE NOW, AND THAT IS WHY THE APP FELT SLOW.
            The only other `SplashScreen.hide()` is in native-bootstrap.tsx, inside a useEffect —
            so it cannot run until React hydrates, and on a phone it never won the race against
            the 3s `launchAutoHide` floor. Measured on a real bridge shim (iPhone 13, 4x CPU,
            slow-4G): warm launch painted at 856ms and the cover did not lift until 5541ms; cold
            painted at 2652ms and lifted at 8128ms. Every reveal was therefore a flat 3.0s, with a
            fully painted page sitting behind a static image. Android was worse than a wasted wait:
            its OnPreDrawListener returns false for the whole duration, so it draws no frame at all.

            Three details that make this safe rather than just early:
            · It fires ON FIRST CONTENTFUL PAINT, not at document start. Render-blocking CSS has
              landed by then, so the SSR page is styled and laid out; CLS is 0, so nothing shifts
              as images stream in. Revealing at document start would show an empty WebView, which
              is the one failure mode worth fearing here.
              ⚠️ A PerformanceObserver on `paint`, NOT DOMContentLoaded — and the difference is
              1.5 seconds. DOMContentLoaded waits for the whole 349 KB document to finish parsing:
              measured on the real artifact under 4x CPU, paint at 688 ms but DCL-driven hide at
              2259 ms. FCP is the moment there is something worth revealing, so that is the
              moment to reveal it. `buffered: true` covers an FCP that already happened before the
              observer was installed.
              ⚠️ DOMContentLoaded is registered ONLY when PerformanceObserver is unavailable, and
              that exclusivity is the point. Registering both looks like belt-and-braces but is a
              race: DCL does NOT wait for stylesheets while FCP does, so on a slow-CSS load the
              DCL path could fire FIRST and reveal an unpainted WebView — the exact failure this
              whole approach exists to avoid. codex caught it.
            · `done` is set only AFTER the bridge call is actually issued, and is released again if
              the returned promise rejects, so a failed hide leaves the 4s backstop and the
              native-bootstrap fallback able to retry. Latching it up front would have turned one
              failed call into a permanently stuck splash.
            · It calls `C.nativePromise(...)` — the RAW bridge — not `Capacitor.Plugins`, which is
              only populated when a bundle imports @capacitor/core's registerPlugin. Same trap
              already documented in capacitor/www/index.html. This also drops the dynamic
              `import('@capacitor/splash-screen')` chunk fetch the old path waited on (273ms of it).
            · The 4s belt-and-braces timeout covers a document that paints but never fires
              DOMContentLoaded. It is longer than the native 3s floor on purpose: it must never be
              the thing that reveals a blank WebView, only a last resort if the floor is raised.
            native-bootstrap's hide stays as an idempotent fallback — both platforms no-op when the
            splash is already hidden.

            ⛔ The apps' start-page language follow runs in the native branch, BEFORE the splash lift, which it
            skips in a `/` document it is already replacing with `/vi` — see APP_HOME_TWIN_JS in
            src/lib/app-home-language.ts for why it lives here and not in NativeBootstrap.

            More <html> classes ride along, each for a first-frame reason:
            · `native-ads` — inside the native branch, after `native-siwa` and the home twin: this app build registered its
              main web view with Google's WebView API for Ads and says so in its user agent (`EnoAds/1`), so Google's ad
              slots may paint (globals.css `native-noads-hidden`; src/lib/adsense.ts appShowsAds). Owner, 2026-11-30.
            · `native-siwa` — inside the native branch, right after `native-ios`: this iOS binary carries the
              `EnoSignIn` plugin and the build's NEXT_PUBLIC_APPLE_SIGNIN names `ios`, so the sign-in form's
              Google and Apple buttons may paint (globals.css `ios-nosiwa-hidden` / `apple-native-only`). ''
              without `ios` — see NATIVE_SIWA_JS in src/lib/native-siwa-head.ts. ⚠️ ITS OWN try BLOCK, after the
              two classes it depends on, so a throw costs only itself (the email form shows — the safe side).
            · `os-ios` / `os-android` — the phone's own store, outside the app only; see STORE_OS_HEAD_JS in src/lib/app-store-links.ts.
            · `app-sheet` (+ the app's `native` classes) — this page is INSIDE the app's page sheet, a frame the
              Capacitor bridge never reaches; see APP_SHEET_HEAD_JS in src/lib/app-sheet.ts. ITS OWN try BLOCK, before
              the native one, which then takes its web branch in the frame (no Capacitor there).
            · `no-session` — the document started with NO `sb-` cookie (clause 1 of shouldBootAuth in
              auth-context.tsx, as a string search: this is a template literal, so no regex). It lets
              /messages paint its guest gate before hydration instead of skeletons that turn into a
              gate a second later. ⚠️ ITS OWN try BLOCK, so a throw there cannot cost the native or
              page-at-top classes above, and a throw means no class — today's behaviour.
            · `rail-hint` — the document started with a session THIS build's browser client returns from
              getSession() WITHOUT a network call, so auth will settle signed in. From 73rem the signed-in desktop
              rail's gutters are reserved under it from the first frame (account-panel.tsx, which drops it again
              and says what a wrong hint costs). The cookie: the one name in SESSION_COOKIE_NAME_JS
              (src/lib/supabase/session-cookie.ts — `sb-<first label of NEXT_PUBLIC_SUPABASE_URL's host>-auth-token`,
              supabase-js's own rule; `sb-sb-auth-token` in production), read the way the client reads it:
              document.cookie split once into a map, the first of two same-named cookies winning (the `cookie`
              package's parse), then the whole cookie, else `.0`, `.1`, … joined while present (@supabase/ssr's
              combineChunks) — one pass, linear in the jar. The value must carry the `base64-` prefix (@supabase/ssr's
              default encoding), hold no `+` or `/` (atob takes them, @supabase/ssr's base64url decoder refuses them)
              and decode — base64url → atob → strict UTF-8 (decodeURIComponent(escape(…)) throws on every byte
              sequence @supabase/ssr's decoder refuses, so a corrupt payload gets no class while a Vietnamese name or an
              emoji decodes as it should) → JSON.parse — to an access_token, a refresh_token and a user.id whose user
              is not auth-js's `__isUserNotAvailableProxy` marker (auth-js would fetch that user first), and expire at
              least 90 s from now: auth-js's EXPIRY_MARGIN_MS. Nearer than that, getSession() refreshes over the
              network first, so such a load gets no class and behaves as before (the gutters arrive when auth settles).
              So whatever this accepts, the client reads too and returns without a request — unless the cookie changes
              or nears expiry before the client's own read, after hydration (account-panel.tsx). Anything else sets nothing
              (today's behaviour): another project's cookie, a lone or broken chunk set, an expired session, the PKCE
              verifier, a `null` name (an unset or invalid URL). String operations only — no regex, no backslash: this
              is a template literal. ITS OWN try BLOCK; any throw means no class. Measured in Chromium: 641 bytes;
              with a 4 KB two-chunk session ~0.055 ms per run warm and ~1.6 ms on a fresh page's first call, against
              ~1.3 ms for a name-only check (a heavily loaded machine); a pathological jar of 150 chunks (450 KB)
              ~3.7 ms warm. */}
        <script
          dangerouslySetInnerHTML={{
            __html: `(function(){try{var m=matchMedia('(prefers-reduced-transparency: reduce)');var a=function(){document.documentElement.classList.toggle('reduce-transparency',m.matches)};a();if(m.addEventListener)m.addEventListener('change',a);}catch(e){}try{var t=localStorage.getItem('eno-theme');if(location.hostname!==${UCP_HOST_JS}&&(t==='dark'||((!t||t==='system')&&matchMedia('(prefers-color-scheme: dark)').matches)))document.documentElement.classList.add('dark');var l=localStorage.getItem('lang');if(l&&l!=='en'&&l!=='vi'&&document.documentElement.lang==='en')document.documentElement.lang=l;}catch(e){}try{var de=document.documentElement,tc=document.querySelector('meta[name="theme-color"]');if(!tc){tc=document.createElement('meta');tc.name='theme-color';document.head.appendChild(tc);}tc.content=getComputedStyle(de).getPropertyValue('--background').trim()||(de.classList.contains('dark')?'#1c1d1f':'#ffffff');}catch(e){}${APP_SHEET_HEAD_JS}${CONCIERGE_FRAME_HEAD_JS}try{var dc=document.documentElement.classList;var C=window.Capacitor;if(C&&C.isNativePlatform&&C.isNativePlatform()){dc.add('native');dc.add('native-'+(C.getPlatform?C.getPlatform():'ios'));${NATIVE_SIWA_JS}${APP_HOME_TWIN_JS}if(/\\bEnoAds\\/\\d/.test(navigator.userAgent))dc.add('native-ads');var ES=window.__enoShell;if(ES){if(ES.tabs)dc.add('native-tabbar');if(ES.menus)dc.add('native-menus');}if(!window.__enoLeaving)(function(){var done=false;var lift=function(){if(done)return;try{var r=C.nativePromise('SplashScreen','hide',{fadeOutDuration:200});done=true;try{if(window.__enoShell)window.webkit.messageHandlers.enoPainted.postMessage(1)}catch(_){}if(r&&typeof r.catch==='function')r.catch(function(){done=false;});}catch(e){}};var po=null;try{po=new PerformanceObserver(function(list){for(var i=0,e=list.getEntries();i<e.length;i++){if(e[i].name==='first-contentful-paint'){po.disconnect();requestAnimationFrame(lift);return;}}});po.observe({type:'paint',buffered:true});}catch(e){po=null;}if(!po){var dcl=function(){requestAnimationFrame(function(){requestAnimationFrame(lift);});};if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',dcl,{once:true});else dcl();}setTimeout(lift,4000);})();}else if(navigator.userAgent.indexOf('EnoNativeTabs')>-1){dc.add('native');dc.add('native-ios');dc.add('native-tabs');}else{${STORE_OS_HEAD_JS}if(!window.scrollY)dc.add('page-at-top');}}catch(e){}try{var hd=document.documentElement.classList;if(!hd.contains('native')&&('; '+document.cookie).indexOf('; sb-')<0)hd.add('no-session');}catch(e){}${NO_ADS_HEAD_JS}try{var rn=${SESSION_COOKIE_NAME_JS},ra=document.cookie.split('; '),rm={},ri=0,rq,rk,rv,rs;for(;ri<ra.length;ri++){rq=ra[ri].indexOf('=');rk=ra[ri].slice(0,rq);if(rq>0&&!(rk in rm))rm[rk]=ra[ri].slice(rq+1)}rv=rn&&rm[rn]||'';if(rn&&!rv)for(ri=0;rm[rn+'.'+ri];ri++)rv+=rm[rn+'.'+ri];if(rv.indexOf('base64-')===0&&rv.indexOf('+')<0&&rv.indexOf('/')<0){rs=JSON.parse(decodeURIComponent(escape(atob(rv.slice(7).split('-').join('+').split('_').join('/')))));if(rs.access_token&&rs.refresh_token&&rs.user&&rs.user.id&&!rs.user.__isUserNotAvailableProxy&&rs.expires_at*1000-Date.now()>=90000)document.documentElement.classList.add('rail-hint')}}catch(e){}})();`,
          }}
        />
        {/* ⛔ OFF-SCREEN CARD PHOTOS WAIT FOR THE PAGE'S SCRIPTS ON A PHONE (src/lib/image-hold.ts): before the first <img>, so it is here. */}
        <script dangerouslySetInnerHTML={{ __html: IMAGE_HOLD_JS }} />
        {/* ⛔ THE WEB APPLE BUTTON'S FIRST FRAME (src/lib/apple-web-head.ts): with `web` in NEXT_PUBLIC_APPLE_SIGNIN,
            `no-apple-web` on <html> where the web Sign in with Apple flow cannot run (in-app browsers, an iOS
            home-screen web app, the shelved tabs, the app's in-app sheet) — globals.css hides `.apple-web` there, so
            the server-rendered button never flashes before the mount effect removes it. Its own <script>, not a
            splice into the template above: it needs real regexes. Not emitted at all without `web`. */}
        {NO_APPLE_WEB_JS ? <script dangerouslySetInnerHTML={{ __html: NO_APPLE_WEB_JS }} /> : null}
        {/* ⛔ A BLOCKED SHOP'S CONTENT NEVER PAINTS (src/lib/hidden-sellers.ts, App Store 1.2): the blocker's stored list of
            hidden shops, applied as one stylesheet before the first frame, so a reload shows no card, listing page or
            storefront of a shop they blocked. AuthProvider then syncs it with the server. Not emitted without `ugc-safety`. */}
        {HIDDEN_SELLERS_HEAD_JS ? <script dangerouslySetInnerHTML={{ __html: HIDDEN_SELLERS_HEAD_JS }} /> : null}
        {/* ⚠️ THE ICON SPRITE — ONE REQUEST THAT EVERY PAGE NEEDS, AND THE ONLY THING THE PRELOAD
            SCANNER CANNOT FIND ON ITS OWN. Every glyph in the app renders as two `<use href>` into
            this file (see scripts/gen-icons.mjs), and a `<use>` reference is invisible to the
            scanner — it is discovered only when React paints the first icon, which on a cold cache
            is a visible pop-in across the whole header and tab bar at once.
            ⚠️ `as="image"` and no `crossOrigin`. Do not "fix" this to `as="fetch"`: that mismatches the
            real fetch and earns the "preloaded but not used" warning this shape avoids.
            ⚠️ BUT NO PRELOAD TYPE IS REUSED BY THE `<use>` FETCH ITSELF (re-measured 2026-11-30, live, CDP):
            Chrome loads a `<use>` target as an SVG DOCUMENT (DevTools type Other, Low), and the image
            preload is a different resource — so the only thing the preload buys is the HTTP cache, and
            only if it FINISHED before the first render asks. When it has not, both download: on live,
            fast network, 52 KB twice (preload, then the `<use>` fetch at +128 ms); at 1.6 Mbps the
            preload finished at 1.47 s, the `<use>` fetch had already started at 1.17 s and drew the
            icons at 5.15 s. (The 2026-08 measurement here saw transferSize 0 on the second entry: the
            preload had finished first.) A real fix is the critical glyphs inline or a same-document
            sprite; until then this preload only warms the cache early.
            ⛔ THE CORE FILE ONLY — 27.6 KB gzip of the 39 glyphs the busiest routes paint on
            arrival, NOT the 185 KB of all 243. The single-file version of this was a regression:
            an external <use> target loads at Low priority, so on a 1.6 Mbps phone it finished at
            5.9-7.3s and at 2.2s there were 310 <use> elements with a zero-size box — the tab bar
            was five bare labels while text and photos were fully painted.
            ⛔ DEFAULT PRIORITY SINCE 2026-11-30 (phone LCP round), NOT `fetchPriority="high"`. High was
            right when it went in: the file sat behind ~1.2 MB of higher-priority work (four fonts, High
            images) and finished at 6,471 ms. That queue is gone (two fonts, ~200 KB of CSS + LCP photos
            + logos), and the file has doubled (69 glyphs, 51 KB gzip). At High it was the largest request
            racing the render-blocking stylesheet: on the 1.6 Mbps / 4x profile the 44 KB CSS finished at
            2.2 s instead of ~1.2 s, so nothing painted before 2.7-3.0 s — and Lighthouse's LCP estimate
            is the last High request to finish before the paint, i.e. this file. At the default (Low) it
            still starts from the head, ahead of the JS chunks (Low, requested later), and the server
            sends it after the CSS and the photos. Measured (live HTML A/B, applied 1.6 Mbps / 4x): it
            finished at 1.9 s, before the 2.4 s first paint. Re-measure the tab bar's glyphs before
            raising it again.
            ⚠️ DO NOT ADD A PRELOAD FOR THE DEFERRED FILE. The browser fetches it on demand when a
            glyph from it first renders, which on most pages is never; preloading it "to be safe"
            puts the whole 185 KB back on the critical path and undoes this entirely.
            ⚠️ THE PATH IS STABLE AND THE HASH RIDES IN A QUERY (`glyphs.svg?v=<hash>`), which is
            neither an oversight nor belt-and-braces — each half closes a different hole. A hashed
            FILENAME 404s out of edge-cached HTML after a deploy, and a `<use>` whose target 404s
            draws nothing; a bare stable name is held in the BROWSER cache past a deploy, so a glyph
            added in this build would resolve against yesterday's sprite and render empty. A query
            is not part of the path, so the file always answers, while a changed query is a new
            browser cache key. (Three surfaces disagreed about this URL mid-change and a reviewer
            caught it — gen-icons.mjs is the source of truth.) */}
        <link rel="preload" as="image" type="image/svg+xml" href={ICON_SPRITE_CORE} />
        {/* Supabase preconnect REMOVED (perf Phase 1, measured): every above-the-fold
            image is served through same-origin /_next/image (the optimizer fetches
            Supabase server-side), auth is lazy and realtime is authed-only — nothing
            hits the origin directly before LCP. Listing VIDEOS do connect directly,
            but only well after LCP when a card's clip mounts. */}
        {/* NB: the hero-wordmark preload (/logo-dotvn.svg) lives on the HOME page only.
            ⚠️ THE ORIGINAL REASON EXPIRED ON 2026-08-02 and the conclusion survives on a new one.
            It used to be "unused elsewhere", which earned a "preloaded but not used" warning on
            every non-home route; since the header adopted the same lockup, the file is now used on
            EVERY page and that warning can no longer fire. It still belongs on home alone because
            elsewhere it is pointless, not harmful: the header <img> sits at the very top of the
            initial markup, so the preload scanner finds it immediately and a <link> would only
            duplicate a request the parser is already about to make. Home is different — there the
            LCP element is the larger hero lockup further down the document, which is worth
            announcing early. */}
        {/* Organization entity — ties the brand to its official social profiles (sameAs) so Google
            can recognise it as a distinct brand and attribute the brand query to this site.

            ⚠️ EVERY FIELD HERE WAS HARDCODED TO eno.vn, AND ON eno.forum THAT IS A LEGAL LEAK, NOT A
            COSMETIC ONE. Caught by curling the first real services-edition build: its
            /vietnam-evisa page told Google `"@type":"Organization","name":"eno.vn",
            "url":"https://eno.vn"` — the LICENSED company declaring itself the publisher of the
            e-visa service it is not licensed to sell, in machine-readable structured data, on the
            one page where that claim is most damaging. The canonical was already correct; this was
            not, because it never read the environment at all.

            Everything now derives from SITE_ORIGIN (NEXT_PUBLIC_APP_URL, which next.config.ts
            asserts matches the edition), so each deployment describes itself and only itself.

            ⚠️ THE NODE HAS AN @id ON THE MARKETPLACE (`${SITE_ORIGIN}/#organization`), and pages
            point at it rather than restating the entity: /about's AboutPage `mainEntity` and the
            WebSite `publisher` below. The id, sameAs, areaServed and knowsLanguage come from
            src/lib/site-identity.ts so a referring page cannot spell the id differently. */}
        <script
          type="application/ld+json"
          dangerouslySetInnerHTML={{
            __html: JSON.stringify({
              "@context": "https://schema.org",
              /* OnlineBusiness on the marketplace, the most specific subtype that is true (a classifieds
                 site that sells nothing itself); plain Organization on eno.forum. Why, and why not
                 OnlineStore: ORGANIZATION_TYPE in src/lib/site-identity.ts. */
              "@type": IS_SERVICES ? "Organization" : ORGANIZATION_TYPE,
              /* ⚠️ MARKETPLACE ONLY, and deliberately so pending a decision that is not an
                 engineer's to make. `@id`, `sameAs` (every src/lib/socials.ts profile marked
                 `me: true` — seven, where three were hand-copied here), `areaServed` and
                 `knowsLanguage` are the eno.vn brand's identity; asserting them from eno.forum would
                 tell Google the two sites are one entity, which is the opposite of the separation
                 this split exists to create. If eno.forum is a distinct registered business it needs
                 its own profiles here; if it is the same business trading under two domains, counsel
                 should say so before we re-link them. Omitting is the reversible choice. */
              ...(IS_SERVICES ? {} : marketplaceOrganizationFields(SITE_ORIGIN)),
              ...organizationBrandFields(SITE_ORIGIN),
              alternateName: ["ENO"],
              /* ⚠️ THE SERVICES BRANCH IS THE ALIASED CONSTANT, NEVER A LITERAL. It used to be an
                 inline string here, and it was wrong twice over. (1) LEAK: this file is shared, so
                 the literal compiled into the marketplace build and "Vietnam e-visa assistance"
                 was measurably present in eno.vn's own artifact — a runtime `IS_SERVICES ?` picks
                 which branch RENDERS, it does not remove the other one from the bundle. The same
                 file already imports SERVICES_SITE_DESCRIPTION from the module next.config.ts
                 aliases to a stub, and the <meta name="description"> above already used it; only
                 this JSON-LD copy was left behind. (2) STALE: it advertised trip planning, which
                 the owner dropped on 2026-08-01 — the constant's own header records that. One
                 source for the sitewide self-description means the next such change lands once. */
              /* Why this sentence and nothing more: ORG_DESCRIPTION, above. */
              description: ORG_DESCRIPTION,
              /* legalName + registration number + foundingDate (the ERC's issue date): behind the operator's OWN `registered` flag, the same
                 gate as the address below and for the same reason (site-identity.ts). */
              ...registeredOperatorFields(COMPANY),
              /* ⛔ GATED ON OPERATOR_REGISTERED, AND THAT GATE IS THE WHOLE POINT. COMPANY is
                 OPERATORS[EDITION], so on a deployment whose operating entity is still being
                 registered these fields are the PENDING placeholder — emitting
                 `"address": "Đang đăng ký"` as schema.org PostalAddress would publish a false
                 business identity in machine-readable form, on the pages where agents and search
                 engines go specifically to verify legitimacy. Absent structured data is a missing
                 answer; wrong structured data is a claim. Only assert what the registry backs.

                 ⚠️ THE WHOLE ADDRESS GOES IN streetAddress ON PURPOSE. COMPANY.address is one
                 Vietnamese string ("Số 03-05 đường số 7, Phường An Khánh, Thành phố Hồ Chí Minh,
                 Việt Nam"). Splitting it into streetAddress/addressLocality here would mean
                 parsing it, and a parser that silently mis-splits when the constant is edited
                 produces a subtly wrong address rather than an obviously missing one. Redundant
                 beats parsed for a field this consequential.

                 The phone is E.164 (+84…), which Google asks for, at the top level and on the
                 contactPoint; COMPANY.phone keeps the certificate's local form. Dropped, not
                 guessed, when it is not a Vietnamese number (toE164VN). No taxID until the owner
                 confirms the MST number; `identifier` carries the registration number. */
              ...(OPERATOR_REGISTERED ? {
                ...(ORG_TELEPHONE ? { telephone: ORG_TELEPHONE } : {}),
                address: {
                  "@type": "PostalAddress",
                  streetAddress: COMPANY.address,
                  addressCountry: "VN",
                },
                ...(ORG_CONTACT_POINT ? { contactPoint: ORG_CONTACT_POINT } : {}),
              } : {}),
            }).replace(/</g, "\\u003c"),
          }}
        />
        {/* The same node typed plain Organization, for readers that match the type string (organizationAliasNode). */}
        {!IS_SERVICES && (
          <script
            type="application/ld+json"
            dangerouslySetInnerHTML={{ __html: JSON.stringify(organizationAliasNode(SITE_ORIGIN, ORG_ALIAS_DETAILS)).replace(/</g, "\\u003c") }}
          />
        )}
        {/* WebSite entity + SearchAction → eligible for Google's sitelinks search box. Target is the
            real ?q= search on THIS origin — pointing it at the other domain would hand the sitelinks
            box, and the query, to the wrong site. */}
        <script
          type="application/ld+json"
          dangerouslySetInnerHTML={{
            __html: JSON.stringify({
              "@context": "https://schema.org",
              "@type": "WebSite",
              /* The publisher is the Organization node above, by @id — marketplace only, because
                 that is the only edition whose Organization carries one. */
              ...(IS_SERVICES ? {} : { "@id": websiteId(SITE_ORIGIN), publisher: { "@id": organizationId(SITE_ORIGIN) } }),
              name: SITE_NAME,
              url: SITE_ORIGIN,
              /* The site's own sentence, the default meta description (Geordy 2026-11-30: "WebSite · Description" missing). */
              description: SITE_DESCRIPTION,
              potentialAction: {
                "@type": "SearchAction",
                target: {
                  "@type": "EntryPoint",
                  urlTemplate: `${SITE_ORIGIN}/?q={search_term_string}`,
                },
                "query-input": "required name=search_term_string",
              },
            }).replace(/</g, "\\u003c"),
          }}
        />
      </head>
      {/* ⛔ NO `bg-background` HERE — THE FLOOR IS SET IN globals.css AND A UTILITY ON THIS ELEMENT
          SILENTLY BEAT IT. `body { background-color: var(--wash-tail) }` lives in `@layer base`, and
          a utility class always outranks the base layer, so with `bg-background` still on the tag the
          page floor stayed #fafafa and every surface the wash does not cover kept reading white —
          which is the bug the floor was added to fix (owner: "make sure blue all page"). Measured on
          the built preview: body computed rgb(250,250,250) with the class, the tail without it.
          ⚠️ `antialiased` and `text-foreground` stay as classes; only the background moved. */}
      {/* ⛔ data-clarity-mask ON <body>: Microsoft Clarity hides ALL text on every page — page copy, dialogs and popovers
          portaled to <body>, OTP slots, chosen values — not only form fields. Fail-closed in code: the attribute overrides
          the dashboard's masking mode (Microsoft's masking docs), so nobody can widen it from a web console
          (src/lib/clarity.ts). Clarity still sees layout, clicks, taps, scrolling and the page address. */}
      <body data-clarity-mask="true" className="antialiased text-foreground">
        {/* The provider pyramid + persistent chrome live in ./providers.tsx (audit §E) —
            this file keeps only document concerns (fonts, metadata, viewport, head). */}
        {/* ⛔ NO DICTIONARY PROP. It used to ride here on the vi variant — 171 KB (53 KB gz) serialized
            into every Vietnamese document's RSC payload, 66% of a static page (audit #1). The provider
            now loads it as a cacheable chunk and suspends on it (context/language-context.tsx). */}
        <Providers lang={lang} fxSeed={await fxSeed(LANG_CURRENCY[lang])}>{children}</Providers>
        {/* The concierge's window is a page of this app in a frame: no second page view, no attribution from it. */}
        <OutsideConciergeFrame>
          <AnalyticsTags />
          <AttributionCapture />
          {/* Paid ads seen and tapped (src/lib/ads): idle-started, renders nothing, counts only cards carrying data-ad-id. */}
          <AdBeacons />
          {/* One signal per page opened, for the count in the footer (src/lib/page-visits). */}
          <PageVisitPing />
          {/* WebMCP: the public search tools, plus save-a-listing and message-a-seller on the visitor's own session, for a
              browser agent; does nothing without `modelContext`, nor in a frame. ⛔ A PLAIN
              <script src>, not a client component: agent-readiness checkers read only the scripts the HTML names. The
              script is built from the search server's own tool list (src/lib/webmcp-script.ts says why it is written out). */}
          <script src="/webmcp.js" async />
        </OutsideConciergeFrame>
      </body>
    </html>
  );
}
