import { availableParallelism } from "node:os";
import { join } from "node:path";
import { appRootSegments, markdown404Source } from "./src/lib/root-segments";
import { TWIN_DENY } from "./src/lib/markdown-twin";

/** The root pages that get a `.md` twin: this edition's root pages outside TWIN_DENY (src/lib/markdown-twin.ts).
 * ONE list for both guards — the rewrite's source below and the route's own check (env ENO_TWIN_ROOTS). */
function twinRoots(roots: string[]): string[] {
  // `sellers` and `listings` have no page of their own (only /<root>/<id>), so appRootSegments does not list them; a
  // storefront's twin is allowed since 2026-11-16 and a listing's since 2026-11-18 (owner) — /<root>/<id> exactly, never a
  // teacher's (src/app/md/twin/route.ts checks it all).
  // A model's price page (/price/<slug>, Vietnamese /gia/<slug>) has no root page of its own either, so it is named here too
  // (2026-11-19, ora sampled /price/<slug>.md): content — a model's prices with the listings behind them — like a guide.
  return [...new Set([...roots, "sellers", "listings", "price", "gia"])].filter((s) => /^[a-z0-9-]+$/.test(s) && !TWIN_DENY.has(s))
}
/** The twin rewrite's source: `/<allowed root page>[/<slug>…].md`. Lower-case slugs only. */
function twinSource(allowed: string[]): string {
  return `/:p((?:${allowed.join("|")})(?:/[a-z0-9-]+)*)\\.md`
}
import { HTML_LIMITED_BOTS } from "./src/lib/html-limited-bots";
import { INDEXNOW_KEY_REWRITE } from "./src/lib/indexnow-key";
import { retiredCategoryRedirects } from "./src/lib/retired-categories";
import { mergedGuideRedirects } from "./src/lib/guides/merged";
import { forumTeacherRedirects } from "./src/lib/teachers/surface-redirects";
import { unknownAppReviewGates } from "./src/lib/app-review-gates";
import { unknownAppleSignInTokens } from "./src/lib/apple-signin";
import type { NextConfig } from "next";
import { createRequire } from "node:module";

/**
 * ⚠️ EDITION GUARD — fails the build rather than shipping the wrong app.
 *
 * eno.vn (the licensed sàn TMĐT) and eno.forum are built from this one codebase, and
 * NEXT_PUBLIC_ENO_EDITION decides which. src/lib/edition.ts folds that variable down to a boolean
 * with a plain ternary, because the ternary is what lets the minifier delete the dead branches — and
 * a ternary cannot tell a typo from a deliberate value: anything unrecognised falls through to
 * 'services', which is the DANGEROUS direction once two services exist. A misspelled value on the
 * eno.vn deployment would make the licensed domain serve visa, itinerary and PayPal.
 *
 * So the validation lives here, where it costs nothing at runtime and fails loudly: a value that is
 * neither literal stops the build. Absent is still allowed and still means 'services' — that is the
 * transitional default while only one deployment exists, and Phase 1 removes it by setting the
 * variable explicitly on BOTH services. (Found by an adversarial review of the phase-0 diff, which
 * pointed out the flag was fail-safe only during the transition.)
 */
/**
 * ⚠️ APP STORE REVIEW GATES ARE OWNER SWITCHES, AND A TYPO MUST NOT BUILD GREEN. The variable is a comma
 * list read by src/lib/app-review-gates.ts, which ignores unknown tokens at runtime — so
 * `ios-hide-walet` would ship the iOS app WITH the wallet it was meant to hide, and nothing would say so
 * until App Review did. Refuse the build instead.
 */
const UNKNOWN_GATES = unknownAppReviewGates(process.env.NEXT_PUBLIC_APP_REVIEW_GATES);
if (UNKNOWN_GATES.length) {
  throw new Error(
    `NEXT_PUBLIC_APP_REVIEW_GATES names no such gate: ${UNKNOWN_GATES.join(", ")}. ` +
      "Valid tokens are listed at the top of src/lib/app-review-gates.ts. Refusing to build.",
  );
}

/**
 * ⚠️ THE SIGN IN WITH APPLE ROLLOUT FLAG IS AN OWNER SWITCH TOO, AND ON iOS IT ALSO DECIDES GOOGLE. The comma
 * list (`ios`, `web-test`, `web`) is read by src/lib/apple-signin.ts, which ignores unknown tokens at runtime —
 * so `iso` or `web_test` would build green with Apple silently off, and in the iOS app Google with it (Google
 * shows there only beside Apple). Refuse the build instead, exactly like the review gates above.
 */
const UNKNOWN_APPLE_TOKENS = unknownAppleSignInTokens(process.env.NEXT_PUBLIC_APPLE_SIGNIN);
if (UNKNOWN_APPLE_TOKENS.length) {
  throw new Error(
    `NEXT_PUBLIC_APPLE_SIGNIN names no such token: ${UNKNOWN_APPLE_TOKENS.join(", ")}. ` +
      "Valid tokens are ios, web-test and web (src/lib/apple-signin.ts). Refusing to build.",
  );
}

const EDITION_ENV = process.env.NEXT_PUBLIC_ENO_EDITION;
if (EDITION_ENV !== undefined && EDITION_ENV !== "marketplace" && EDITION_ENV !== "services") {
  throw new Error(
    `NEXT_PUBLIC_ENO_EDITION must be exactly "marketplace" or "services" (got ${JSON.stringify(EDITION_ENV)}). ` +
      "An unrecognised value silently builds the SERVICES edition, which on eno.vn means the licensed " +
      "company serves visa, itinerary and PayPal. Refusing to build.",
  );
}

/**
 * ⚠️ THE HOST MUST MATCH THE EDITION, AND A MISSING VALUE IS THE DANGEROUS CASE.
 *
 * Every consumer of NEXT_PUBLIC_APP_URL falls back to the literal "https://eno.vn" —
 * src/app/[lang]/layout.tsx (metadataBase), src/app/sitemap.xml/route.ts, src/lib/visa/payments.ts (the
 * PayPal return origin). So forgetting the variable on the eno.forum deployment does NOT error. It
 * silently brands eno.forum as eno.vn: the e-visa pages canonicalise to the licensed company,
 * eno.vn's name goes on the sitemap that submits them to Google, and eno.vn appears on the PayPal
 * transaction. An empty env var is a silent success today, and this converts it into a red build.
 *
 * Only enforced once the edition is declared, so the transitional single deployment (no edition set,
 * no APP_URL set) still builds exactly as it does now.
 */
if (EDITION_ENV !== undefined) {
  const expectedHost = EDITION_ENV === "marketplace" ? "eno.vn" : "www.eno.forum";
  const appUrl = process.env.NEXT_PUBLIC_APP_URL;
  if (!appUrl) {
    throw new Error(
      `NEXT_PUBLIC_APP_URL is required when NEXT_PUBLIC_ENO_EDITION is set (edition "${EDITION_ENV}" expects host ${expectedHost}). ` +
        'Every consumer silently falls back to "https://eno.vn", which would brand this build as the ' +
        "licensed marketplace regardless of which domain serves it. Refusing to build.",
    );
  }
  let host: string;
  try {
    host = new URL(appUrl).host;
  } catch {
    throw new Error(`NEXT_PUBLIC_APP_URL is not a valid absolute URL: ${JSON.stringify(appUrl)}. Refusing to build.`);
  }
  // www-insensitive: the LB serves both apex and www for each domain, and failing a build over a
  // prefix would be a false alarm rather than a caught leak.
  const norm = (h: string) => h.replace(/^www\./, "");
  if (norm(host) !== norm(expectedHost)) {
    throw new Error(
      `NEXT_PUBLIC_ENO_EDITION="${EDITION_ENV}" expects NEXT_PUBLIC_APP_URL on ${expectedHost}, got ${host}. ` +
        "A mismatch puts one domain's identity on the other's pages — canonicals, OG urls, sitemap " +
        "entries and the PayPal return origin all derive from this. Refusing to build.",
    );
  }
}

/**
 * ⚠️ THIS IS THE DEFAULT-DENY, AND IT IS THE WHOLE REASON THE SPLIT CAN BE TRUSTED OVER TIME.
 *
 * Services-only routes live under src/app/(services)/ and every Next special file in there is named
 * with a `.svc.` infix — page.svc.tsx, route.svc.ts, layout.svc.tsx. Next resolves special files as
 * `${name}.${ext}`, so on a MARKETPLACE build, where "svc.tsx" is not an extension, those files match
 * nothing: never compiled, never prerendered into the image, absent from the route manifest, and
 * given no client chunk. The route does not exist rather than being blocked.
 *
 * Why it is worth the odd filenames: the alternative is a hand-maintained list of blocked paths, and
 * that list WILL rot. Someone adds a visa route next month, puts it beside its siblings because that
 * is where visa routes live, names it like its neighbours because that is what every file in the
 * directory looks like — and it is absent from the licensed image without anyone remembering a rule.
 * The convention enforces itself, and scripts/edition-lint.mjs Rule B enforces the convention.
 *
 * ⚠️ ORDER MATTERS: the plain extensions come FIRST. Next matches in array order, so a directory
 * holding both page.tsx and page.svc.tsx resolves to the plain one on a services build too — which
 * is what you want if a route is ever deliberately shared.
 */
/**
 * ⚠️ THE MARKETPLACE CAN NOW OPT IN TO THE SERVICES ROUTES, AND THE REASON IS A CHANGE IN WHO SELLS
 * THE SERVICE — not a relaxation of the rule above.
 *
 * The default-deny exists because eno.vn, a licensed sàn TMĐT, may not offer e-visa or itinerary
 * services ITSELF. That is still true and this flag does not touch it. What changed (owner,
 * 2026-08-13) is that those services on eno.vn are sold by LICENSED THIRD PARTIES with their own
 * storefronts — VietKite for visa, GMBR for itineraries — with eno.vn in its actual role as the
 * intermediary. Asked directly whether eno.vn should host the chat flow for them, the owner's
 * answer was "intended, do it same as eno.forum for Vietkite".
 *
 * ⛔ IT IS OFF BY DEFAULT AND MUST BE SET DELIBERATELY, PER DEPLOYMENT. Unset, a marketplace build
 * is byte-identical to before: the routes match nothing, ship nothing, and do not exist.
 *
 * ⚠️ THIS FLAG IS ALL-OR-NOTHING ACROSS BOTH SERVICES, AND THAT IS A PROPERTY OF THE `.svc.` MARKER,
 * not a decision. One infix marks every services route (32 visa, 22 trip, 3 shared), so extensions
 * cannot admit one service and refuse the other; per-service control would mean renaming 54 files
 * to per-service infixes.
 *
 * ⛔ AND THE THREAD FLAGS DO NOT MAKE UP THE DIFFERENCE — AN EARLIER VERSION OF THIS NOTE CLAIMED
 * THEY DID, AND ALL THREE REVIEWERS REFUTED IT. VISA_THREADS_ENABLED / ITINERARY_THREADS_ENABLED
 * (src/lib/thread-kind.ts) decide whether a conversation is ever LABELLED visa/itinerary, so they
 * govern what the CHAT offers. They do not gate HTTP. With this flag on, all 57 `.svc.` routes are
 * compiled and reachable by URL on the licensed marketplace — including the PayPal checkout path —
 * whatever the thread flags say. Anyone turning this on is turning on BOTH services' endpoints and
 * must be able to defend that, not rely on a chat surface staying quiet.
 *
 * ⚠️ WHAT THIS FLAG DOES COST, STATED PLAINLY: with it on, the e-visa and itinerary VOCABULARY is in
 * the eno.vn artifact — the routes, their copy, and (with the aliases below correspondingly
 * relaxed) the card components. The thread flags decide what a visitor can reach; they do not
 * decide what the image contains. Do not turn this on expecting the words to stay out.
 * ⚠️ VERIFY IN THE ARTIFACT, NEVER IN THE SOURCE. `rm -rf .next`, build both ways, and grep
 * `.next/static` — a passing tsc/lint/test run has never once caught an edition leak here.
 */
const MARKETPLACE_HOSTS_SERVICES =
  EDITION_ENV === "marketplace" && process.env.MARKETPLACE_HOSTS_SERVICES === "true";

const SVC_EXTENSIONS = ["svc.ts", "svc.tsx", "svc.js", "svc.jsx"];

/**
 * ⛔ FORUM-ONLY, AT ANY FLAG SETTING — THE SECOND TIER, AND PAYMENTS ARE WHY IT EXISTS.
 *
 * `.forum.svc.` marks a services route that eno.vn must NEVER compile, not even with
 * MARKETPLACE_HOSTS_SERVICES on. Owner, 2026-08-13: "remove paypal checkout from eno.vn only on
 * eno.forum". Taking money for the service is the one thing the licensed marketplace genuinely
 * cannot do — hosting a partner's chat flow is intermediation, but running the CHECKOUT makes eno.vn
 * the merchant of record for a service it is not licensed to sell. So the two PayPal routes
 * (visa checkout, payment confirm) get an infix that no marketplace build lists, and the guarantee
 * is the same build-time one as the original `.svc.` fold: the route does not exist rather than
 * being blocked at runtime.
 *
 * ⚠️ THE INFIX DELIBERATELY STILL CONTAINS `.svc.` so scripts/edition-lint.mjs Rule B and Rule C,
 * which match that substring, keep recognising these as services files. A cleverer name like
 * `.fsvc.` would have quietly dropped them out of both rules — the failure being that the guard
 * stops watching the most sensitive routes in the tree.
 *
 * ⚠️ NEXT MATCHES `${name}.${ext}`, so `route.forum.svc.ts` is name `route` + ext `forum.svc.ts`.
 * It does NOT also match ext `svc.ts` (that would need a file called literally `route.svc.ts`), so
 * listing the plain SVC extensions on a marketplace build cannot pull these in by accident.
 */
const FORUM_ONLY_EXTENSIONS = [
  "forum.svc.ts", "forum.svc.tsx", "forum.svc.js", "forum.svc.jsx",
];

const PAGE_EXTENSIONS =
  EDITION_ENV === "marketplace"
    ? MARKETPLACE_HOSTS_SERVICES
      ? ["ts", "tsx", "js", "jsx", ...SVC_EXTENSIONS] // partner-hosted services, but never payments
      : ["ts", "tsx", "js", "jsx"]
    : ["ts", "tsx", "js", "jsx", ...SVC_EXTENSIONS, ...FORUM_ONLY_EXTENSIONS];

// ⛔ THE SUPABASE ORIGIN IS DERIVED, NOT LITERAL — AND A REBUILD IS WHAT MOVES IT.
// Both the CSP below and `images.remotePatterns` used to hardcode the hosted project
// host. That is invisible until the app is pointed at a different Supabase, and then
// it is total: a 2026-08-22 pre-cutover audit measured the VN box serving a CSP whose
// connect-src/img-src/media-src allowed ONLY xihiryllwmjoouipkyhw.supabase.co while
// its own client called sb.eno.vn. The page renders; sign-in, realtime chat, uploads
// and every photo are blocked by the browser. Three independent auditors found it.
// ⚠️ These are BUILD-TIME values baked into the route manifest — changing the env on a
// running container does nothing. The image must be rebuilt.
// ⚠️ STILL PINNED TO ONE EXACT HOST, never *.supabase.co: connect-src is the main
// post-XSS exfiltration brake, and a wildcard would let stolen data POST to any
// attacker-owned Supabase project. Deriving it keeps that property.
// ⛔ THE FALLBACK USED TO BE A LITERAL `https://xihiryllwmjoouipkyhw.supabase.co` — THE RETIRED
// SUPABASE **CLOUD** PROJECT. Production has run a SELF-HOSTED Supabase on the VN box since the
// 2026-08-22 cutover (sb.eno.vn: postgres, gotrue, storage, realtime, rest, pooler); the Cloud
// project no longer serves this app at all. So the old fallback did not merely point somewhere
// stale, it pinned the CSP to a host that can never answer — silently, and only when
// NEXT_PUBLIC_SUPABASE_URL was missing, which is exactly the case nobody tests.
// The comment directly above records what that costs: a build whose connect-src/img-src/media-src
// allow only the wrong origin renders a page where sign-in, realtime chat, uploads and every photo
// are blocked by the browser, with no server-side error to notice.
// ⚠️ SO IT FAILS LOUDLY INSTEAD. There is no correct value to guess here: the Supabase origin is
// deployment state, not a constant, and a wrong guess is indistinguishable from success until a
// user tries to log in. A build with no NEXT_PUBLIC_SUPABASE_URL is misconfigured, and the right
// moment to say so is the build, not the first sign-in attempt in production.
const SUPABASE_ORIGIN = (() => {
  const raw = process.env.NEXT_PUBLIC_SUPABASE_URL
  try { return new URL(raw || '').origin }
  catch {
    throw new Error(
      `next.config.ts: NEXT_PUBLIC_SUPABASE_URL is missing or unparseable (got ${JSON.stringify(raw)}). ` +
      'It is baked into the CSP and images.remotePatterns at BUILD time, so a build without it ships ' +
      'a page whose sign-in, chat, uploads and photos are all blocked by the browser. ' +
      'Set it to this deployment\'s Supabase origin (production: https://sb.eno.vn).',
    )
  }
})()
const SUPABASE_WS = SUPABASE_ORIGIN.replace(/^https:/, 'wss:')
const SUPABASE_HOST = SUPABASE_ORIGIN.replace(/^https?:\/\//, '')

/**
 * Parsed form of NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN (e.g. `http://supabase-envoy:8000`), or null.
 * ⚠️ A malformed value must not take the build down — it degrades to "no internal route", which
 * is the pre-2026-09-20 behaviour (slow, but working), not a broken one.
 */
const IMAGE_INTERNAL_ORIGIN = (() => {
  const raw = process.env.NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN
  if (!raw) return null
  try {
    return new URL(raw)
  } catch {
    console.warn(`next.config: ignoring malformed NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN=${raw}`)
    return null
  }
})()

/**
 * ── ACCEPT: text/markdown — CONTENT NEGOTIATION FOR AGENTS (acceptmarkdown.com) ─────────────────
 *
 * WHAT IT BUYS: an agent asking for `/` gets ~4KB of markdown instead of a React shell it has to
 * strip tags out of. Measured by the acceptmarkdown scanner before this existed: "Accept:
 * text/markdown returned text/html; charset=utf-8; Vary header missing Accept" — an ESSENTIAL
 * FAILURE on both zones, and the single biggest remaining item on each (~8.9 points).
 *
 * ⛔ THE ONE THING THAT MUST NOT HAPPEN IS A BROWSER BEING SERVED MARKDOWN, so read how this
 * matches before touching it. Next compiles `has.value` as `new RegExp('^' + value + '$')` in
 * node_modules/next/dist/shared/lib/router/utils/prepare-destination.js — ANCHORED, and with NO `i`
 * flag. Two consequences that are easy to get wrong:
 *
 *   1. Case-insensitivity has to be spelled out as character classes. `(?i)` is not JavaScript, and
 *      the ES2025 inline-modifier syntax is not something to bet a home page on.
 *   2. The pattern must cover the whole header value, hence the leading and trailing `.*`.
 *
 * Chrome sends `text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,` +
 * `*\/*;q=0.8`, and curl and almost every generic client send `*\/*`. Neither contains a markdown
 * media type, so neither matches — the matcher keys on the token "markdown" being present, not on
 * html being absent, which is what makes `*\/*` safe.
 *
 * ⚠️ `q=0` IS A REFUSAL, NOT A REQUEST. `text/html, text/markdown;q=0` explicitly says "not
 * markdown", so the negative lookahead declines it. The `(?![0-9.])` tail is the part that took two
 * attempts: without it, `0` matched the leading zero of `q=0.9` and a client that ASKED for
 * markdown at q=0.9 was refused it. `q=0.00` is still a refusal; `q=0.000001` is not.
 *
 * Verified against Next's own matcher — MATCH: `text/markdown`, `text/markdown, text/html;q=0.9`,
 * `TEXT/MARKDOWN`, `text/markdown; charset=utf-8`, `text/x-markdown`, `text/html;q=0.8,
 * text/markdown;q=0.9`. NO MATCH: the Chrome string above, `*\/*`, `text/html`, the Safari string,
 * `text/markdown;q=0`, an absent header.
 */
const ACCEPT_MARKDOWN_VALUE = [
  // Anything may precede the token — Accept is a comma-separated list and markdown is rarely
  // first — but whatever precedes it MUST end at a comma, because a media range begins only at the
  // start of the header or after one.
  //
  // ⛔ A BARE `.*` HERE MATCHED ANY SUBSTRING, and codex caught it: `Accept: application/nottext/markdown`
  // is not a request for markdown, and it was served markdown. Harmless in practice, wrong as a
  // parser, and the kind of looseness that stops being harmless the moment someone reuses this
  // pattern for something that is not a cache bypass.
  "(?:.*,\\s*)?",
  // `text/markdown` (RFC 7763), `text/x-markdown` (pre-RFC, still emitted by older tools), and
  // `application/markdown` (non-standard but in the wild). Spelled per-character because the
  // matcher is case-sensitive; media types are case-insensitive by RFC 9110.
  "(?:[Tt][Ee][Xx][Tt]/(?:[Xx]-)?|[Aa][Pp][Pp][Ll][Ii][Cc][Aa][Tt][Ii][Oo][Nn]/)",
  "[Mm][Aa][Rr][Kk][Dd][Oo][Ww][Nn]",
  // ⛔ AND THE TOKEN MUST END HERE. Without this, `Accept: text/markdown-preview` and
  // `text/markdownextra` matched and were served markdown — they are not requests for any media
  // type we serve. codex caught the leading edge of this first (a bare `.*` matched
  // `application/nottext/markdown`); this is the same defect on the other side of the token.
  // A media type ends at a parameter (`;`), at the next range (`,`), at whitespace, or at the end
  // of the header — nothing else may follow.
  "(?=$|[;,\\s])",
  // ...but not if this media range is refused with q=0. `[^,]*` scans the range's OWN parameters
  // and stops at the comma that starts the next range, so it catches a q=0 that other params are
  // sitting in front of.
  //
  // ⛔ THE FIRST VERSION ONLY LOOKED IMMEDIATELY AFTER THE TOKEN, and codex caught it:
  // `Accept: text/markdown; charset=utf-8; q=0, text/html` is an explicit REFUSAL of markdown, and
  // it was served markdown anyway because the lookahead saw `; charset` where it demanded `; q`.
  // ⚠️ `[^,]*` is deliberately not `.*` — with `.*` a q=0 on a LATER range (`text/markdown,
  // text/html;q=0`) would be read as refusing markdown, which is the opposite error.
  // ⚠️ `q=0.9` is NOT a refusal: `0(?:\.0*)?` then `(?![0-9.])` rejects `0.9` on both backtracks.
  // Only `0`, `0.`, `0.0`, `0.00`… qualify, which is what RFC 9110 §12.4.2 means by q=0.
  // Backtracking still lets an acceptable markdown token elsewhere in the header win.
  "(?![^,]*;\\s*[Qq]\\s*=\\s*0(?:\\.0*)?(?![0-9.]))",
  ".*",
].join("");

/**
 * The `has` clause, duplicated across the three negotiated paths.
 *
 * ⚠️ IT IS A FUNCTION, NOT A SHARED OBJECT LITERAL. Next mutates nothing here today, but three
 * rewrite entries holding the same object reference is the kind of aliasing that turns one future
 * `.push()` into three, and the manifest is generated from these objects.
 */
const acceptsMarkdown = () => [
  { type: "header" as const, key: "accept", value: ACCEPT_MARKDOWN_VALUE },
];

/**
 * THE PUBLIC-ASSET PATHS THAT ARE ALLOWED TO EARN A ONE-YEAR CACHE, shared verbatim by the two
 * header rules that split on whether the request carries a content stamp. One constant, because the
 * two lanes MUST match the same set — a path in only one of them either loses its long edge TTL or
 * silently gets no Cache-Control at all, and both failures are invisible in a green build.
 *
 * ⚠️ THE NESTED-PATH FORM IS PROVEN LIVE, not assumed: `/banners/vietkite-mobile.avif` already
 * receives this rule's headers in production, so `banners/.*` inside a single `:path(...)` group
 * really does match across a slash.
 */
// ⛔ `logo\.svg` IS DELIBERATELY ABSENT, AND IT WAS IN THE FIRST DRAFT OF THIS CONSTANT.
// Every path here earns a 30-day s-maxage (and, once stamped, a 1-year immutable browser TTL), and
// that is only safe because a content stamp in the URL makes a changed file a changed cache key.
// `/logo.svg` has NO stamp and cannot cheaply get one: its only reference is
// `src/app/globals.css` `.skeleton-photo::before`, plain CSS with no build-time hash hook (contrast
// `scripts/gen-icons.mjs`, which emits `?v=<hash>` into a generated TS file). Listing it here would
// have taken it from "no origin Cache-Control at all" to a 30-day edge TTL on an asset nobody can
// bust — a redraw invisible for a month. It stays in the short lane until it earns a stamp; that is
// ~1.5 KiB of the ~36 KiB this rule recovers, and the cheap half is not worth the trap.
// ⚠️ `icons/categories/.*` JOINED THE LIST ON 2026-08-28, when the category tile artwork earned a
// stamp. scripts/gen-category-art.mjs hashes every generated file and `categoryTileArtPath()` emits
// `?v=<hash>`, which is the entry fee this rule charges — 100 KB of webp that would otherwise sit in
// the four-hour lane, re-fetched by every returning visitor on the busiest page in the app.
// ⚠️ `icons/services/.*` IS LISTED TOO even though a marketplace image prunes those files: the rule
// is shared by both editions, and eno.forum is where they ship and where the four-hour lane would
// be paid. Listing a path here grants nothing on an edition that has no such file.
// ⚠️ THE INSTALL-HINT ICON PAIR JOINED ON 2026-09-27, by exact name (not `brand/.*`: the rest of
// public/brand/ is unstamped). It used to reach phones through /_next/image with the optimizer's
// 30-day max-age; served as a file it got max-age=0 → Cloudflare's 4h floor. install-hint.tsx stamps
// it and src/lib/asset-stamps.test.ts pins the stamp to both files' bytes.
// ⚠️ `schools/logos/.*` JOINED ON 2026-10-05 with the /schools logo tiles: every reference is built from
// src/generated/school-logos.ts, whose per-school stamp hashes both files (scripts/build-school-logos.mjs), and
// src/lib/schools/logos.test.ts pins each stamp to the bytes on disk.
// ⚠️ THE PARTNER-LOGO WEBPS JOINED ON 2026-11-29, by exact name: ui/avatar draws them only through src/lib/avatar-src.ts, whose
// stamps src/lib/avatar-src.test.ts pins to the bytes.
// ⚠️ `avatar/.*` AND `headaudio/.*` JOINED ON 2026-10-28 with the concierge's own face (src/lib/concierge/guide-assets.ts —
// a 1.8 MB model every window downloads, its portrait, HeadAudio's worklet and model): each URL carries its sha256 stamp
// there, and src/lib/asset-stamps.test.ts pins each stamp to the bytes.
const STAMPABLE_STATIC =
  "/:path(banners/.*|mascots/.*|icons/categories/.*|icons/services/.*|icons/nav/.*|icons/ui/.*|schools/logos/.*|avatar/.*|headaudio/.*|logo-mark\\.svg|logo-mark-40\\.svg|logo-dotvn\\.svg|logo-dotforum\\.svg|watermark\\.svg|vietkite-logo\\.png|vietkite-logo\\.webp|goplus-logo\\.webp|gmbr-logo\\.webp|brand/app-icon-120\\.avif|brand/app-icon-120\\.webp)";

/**
 * ⛔ A BUILD ON A MAC IS A LOAD ON THE PRODUCTION DATABASE (2026-11-02). The tunnel's 127.0.0.1:5433 is prod Postgres, and each prerender worker holds up to 3
 * connections (db-pool-config.ts): 15 workers on a 16-core Mac = 45, on top of ~60 from live traffic, against a limit of ~97. Past that Postgres REFUSES, and
 * the live apps logged TooManyConnections for a few requests during the builds of that day. Capped, the peak measured 12 and the build took 157 s. Every Mac
 * build, not "when the URL looks like the tunnel": a check that misses a URL form would fail open, in silence. The box's own deploy build has BOX_BUILD_CPUS
 * (its connection budget is the note in db-pool-config.ts). ⚠️ PER BUILD: two at once are double, so don't stack them.
 */
const MAC_BUILD_CPUS = 4

/**
 * The box builds while it serves: 11 page workers (cores − 1) and the type check took it down to 609 MB available on 2026-12-02. Four workers measured
 * ~5 GB on a Mac, so the box gets four too, never more than cores − 1. Fewer workers also hold fewer database connections (3 each).
 */
const BOX_BUILD_CPUS = 4

const nextConfig: NextConfig = {
  pageExtensions: PAGE_EXTENSIONS,
  // The `.md` twins' allowlist, inlined at build for the route's own check (src/app/md/twin/route.ts): a direct
  // /md/twin?p=<handle> request must be refused as surely as the rewrite never sends one (commit gate, opus).
  // ⛔ THE THREE GROWTH RELEASE CONTROLS ARE PINNED HERE, FOR THE SERVER TOO. Next inlines a NEXT_PUBLIC_ variable only when it is SET at
  // build; unset, server code (and the server render of a client component) reads the RUNNING container's env while the browser bundle
  // reads nothing. A flag present only at runtime (added to the env file and picked up by a restart, or an image rollback run under the
  // current env file) would then render the server half of a feature on and its browser half off. Defined here as '1' or '', every bundle
  // carries the value it was BUILT with: switching one on or off is a rebuild, and an image rollback rolls the feature back with it.
  env: {
    ENO_TWIN_ROOTS: twinRoots(appRootSegments(PAGE_EXTENSIONS)).join(","),
    NEXT_PUBLIC_RENT_CHECK_JOURNEY: process.env.NEXT_PUBLIC_RENT_CHECK_JOURNEY === '1' ? '1' : '',
    NEXT_PUBLIC_SELLER_PRICE_HANDOFF: process.env.NEXT_PUBLIC_SELLER_PRICE_HANDOFF === '1' ? '1' : '',
    NEXT_PUBLIC_OUTCOME_SESSIONS: process.env.NEXT_PUBLIC_OUTCOME_SESSIONS === '1' ? '1' : '',
  },
  /**
   * ⚠️ OPT-IN BUILD-DIRECTORY ISOLATION, SO TWO SERVERS CAN SHARE ONE CHECKOUT.
   *
   * `next dev`, `next build` and `next start` all read and write `.next`. Start a dev server while
   * a production preview is being served from the same tree and the dev compiler rewrites BUILD_ID
   * and the server chunks underneath it — the preview then 500s on the next request for a route it
   * has not already cached, which looks like a broken build rather than a clobbered directory.
   * `scripts/preview.mjs` says as much about the two EDITIONS ("one edition at a time, by
   * construction"); this is the same collision between two PROCESSES.
   *
   * ⚠️ UNSET IS THE DEFAULT AND CHANGES NOTHING. Cloud Build never sets this, so production
   * resolves `.next` exactly as before and the Dockerfile's `.next/standalone` + `.next/static`
   * COPY lines are untouched. Only a developer who opts in gets a separate directory:
   *
   *   NEXT_DIST_DIR=.next-dev bun run dev:vn      # dev on :3000, leaves .next alone
   *
   * ⚠️ PREFIX THE NAME `.next-` — that is the part that matters. Only the `.next` and `.next-`
   * prefixed directory patterns are gitignored, so a name like `.nextfoo` WOULD be committable.
   * Route types take care of themselves: Next appends `tsconfig.json` include paths for whatever
   * dist dir it is given, so a new name self-registers on first run. (An earlier version of this
   * comment claimed other values "silently lose generated types". A colleague running a different
   * name disproved it within the hour — Next simply added theirs. Kept as a note because two
   * reviewers and I all reasoned our way to the same wrong answer about a behaviour that took one
   * observation to settle.)
   *
   * ⚠️ DEV ONLY. `scripts/preview.mjs` still copies from `.next` unconditionally, so the production
   * preview is NOT isolated by this — which is fine, because the collision it was added for is a
   * dev server clobbering a preview, and moving the dev server is enough to prevent it.
   */
  distDir: process.env.NEXT_DIST_DIR || ".next",
  // Dev-only: hide the floating Next.js devtools badge. It renders bottom-left —
  // exactly over the bottom nav's first tab on mobile — and pollutes every design
  // screenshot taken against `next dev`. No effect on production builds.
  devIndicators: false,
  // Standalone server output for local `npm start` / self-hosting. NOT on Vercel:
  // standalone targets a Node server and makes Vercel bundle Edge middleware with
  // Node globals (`__dirname`), crashing it (MIDDLEWARE_INVOCATION_FAILED). Vercel
  // handles output natively, so disable standalone there.
  output: process.env.VERCEL ? undefined : "standalone",
  // Cross-instance ISR: cache-handler.cjs replaces the per-instance filesystem
  // cache so revalidatePath purges EVERY Cloud Run instance — the correctness
  // gate for max-instances > 1 (a sold/moderated listing must vanish everywhere).
  // The handler is DUAL-MODE internally (Postgres on Cloud Run, in-process only
  // elsewhere) because the standalone server embeds this config at build time.
  // cacheMaxMemorySize 0 kills Next's own L1, which would otherwise serve stale
  // entries without consulting the shared tombstones. ⚠️ This is NOT "no memory
  // cache": the handler runs its own tombstone-aware L1, which is the thing Next's
  // cannot be. Raising this value would re-introduce an unchecked layer ABOVE ours
  // and resurrect purged pages — leave it at 0.
  ...(process.env.VERCEL ? {} : { cacheHandler: join(__dirname, "cache-handler.cjs"), cacheMaxMemorySize: 0 }),
  // Don't advertise the framework (`x-powered-by: Next.js`) on every response.
  poweredByHeader: false,
  // Crawlers wait for the title and canonical instead of getting them in the body (src/lib/html-limited-bots.ts).
  htmlLimitedBots: HTML_LIMITED_BOTS,
  // inlineCss DISABLED (perf Phase 1 A/B, 2026-07-19): with RSC payloads the
  // inlined stylesheet was embedded ~3x — homepage HTML measured 876KB decoded /
  // 126KB gzip WITH inlining vs 314KB / 35KB with a normal cacheable <link>.
  // Cost: +~0.3s FCP on cold Slow-4G (the link round-trip); LCP unchanged and
  // every SUBSEQUENT navigation stops re-downloading the whole stylesheet.
  experimental: {
    cpus: process.platform === 'darwin' ? MAC_BUILD_CPUS : Math.max(1, Math.min(BOX_BUILD_CPUS, availableParallelism() - 1)),
    inlineCss: false,
    /**
     * ⛔ OFF: OPTIMISTIC ROUTING LEARNS `/[lang]` FROM THE `/vi` PILOT AND THEN CALLS EVERY ONE-SEGMENT PATH THE HOME PAGE.
     * Next 16.3 (default on) remembers each route tree it prefetches as a pattern and predicts later URLs from it,
     * without asking the server (segment-cache/optimistic-routes.ts). A Vietnamese page links the `/vi` twins
     * (lang-pinned.ts: the logo, the brand cards, "Map view"), and `/vi`'s tree — `[lang]=vi` → (home) → page — fits
     * its URL exactly, so it is stored as the pattern "one segment = the home page, lang = that segment". From then on
     * `/post`, `/saved`, `/messages`, a guide, a shop's handle… are "known" to be home: the router never fetches their
     * real tree, prefetches the home page's segment under the wrong URL (a 404 on the origin each time — measured
     * 2026-10-22 on /brands in Vietnamese: `/post?_rsc=…` with `Next-Router-Segment-Prefetch: /$d$lang/(home)/__PAGE__`
     * → 404), and every such tap waits on a full server round trip instead of its prefetch. English pages never link a
     * `/en` URL, so they never learn it — which is why only Vietnamese visitors were hit. Off = each route's tree is
     * asked for once (what every English visitor already gets; the edge Worker caches `_tree` answers).
     */
    optimisticRouting: false,
    /**
     * ⛔ `optimizePackageImports: ["lucide-react"]` WAS DELETED HERE (2026-08-17) BECAUSE THE
     * PACKAGE IS NOT INSTALLED. Its comment claimed "lucide-react is imported across ~68 files";
     * the real count is ZERO — the icons moved to an external `<use>` sprite (see
     * src/components/ui/icons.tsx and scripts/gen-icons.mjs), and the option outlived the
     * dependency it optimised. It cost nothing at runtime, which is exactly why it survived: dead
     * config is invisible until someone reads it and believes it.
     * ⚠️ Do not re-add it for `@base-ui/react`. That is a real dependency, but the option's win is
     * on BARREL files, and this app imports Base UI through per-component paths already.
     */
    /**
     * ⛔ TURBOPACK'S BUILD CACHE IS WRITTEN AND NEVER READ IN OUR CONTAINER, so it is pure cost.
     * 16.3 flipped this default to `true`, and Next's own docs name this exact case: "If your build
     * environment never preserves `.next/cache`, set turbopackFileSystemCacheForBuild: false."
     * Our Dockerfile builder is `FROM node:24-slim` + `COPY . .` with no BuildKit cache mount and
     * no restored `.next/cache`, so every Cloud Build run would serialise a cache that the next run
     * starts without.
     * ⚠️ THE ALTERNATIVE IS BETTER IF SOMEONE WANTS IT: add
     * `--mount=type=cache,target=/app/.next/cache` to the builder's RUN and flip this back to true —
     * Vercel measures 1.4x–5.5x on repeat builds. That is a Dockerfile change with its own cache-key
     * semantics, so it is a deliberate follow-up rather than something to bundle into a version bump.
     */
    turbopackFileSystemCacheForBuild: false,
    /**
     * ⛔ OFF, AND THIS IS THE LINE THAT BROKE THE FIRST 16.3.1 DEPLOY — both editions' Cloud Builds
     * failed on it. 16.3 flips `useTypeScriptCli` to `true`, which makes `next build` shell out to
     * the project's own `tsc` and check EVERYTHING the tsconfig selects, TEST FILES INCLUDED. The
     * previous checker only walked the app/pages graph.
     *
     * The file that fails is `src/lib/forum-safe-next.test.ts`, which imports
     * `../../apps/forum/src/lib/safe-next` on purpose — the forum has no unit runner, so the root
     * suite covers its sync-critical security helper. `.dockerignore` line 6 excludes `apps`,
     * because the forum is a separate image with its own context. So the import resolves locally
     * and CANNOT resolve in the container: `error TS2307: Cannot find module`.
     *
     * ⚠️ AND `npx tsc --noEmit` IS GREEN LOCALLY, which is exactly why this reached Cloud Build.
     * The type error is not in the code; it is in the CONTAINER'S VIEW of the code. No local gate
     * can see it — the same shape as the repo's standing warning that a green build is not a green
     * runtime.
     *
     * ⚠️ THIS DOES NOT WEAKEN TYPE SAFETY. The app graph is still fully checked at build time (by
     * `bun run build`'s TypeScript 7 pass since 2026-12-22, or by Next itself; `typescript` below), and `npx tsc --noEmit` over the WHOLE project
     * (tests and scripts included) still runs in CI and in every local gate. What is turned off is
     * only 16.3's new habit of type-checking files that are not part of the deployed artifact.
     *
     * ⚠️ THE ALTERNATIVES WERE WORSE: excluding tests from tsconfig would stop checking them
     * anywhere, and copying `apps/` into the marketplace image would put the forum's source into
     * the licensed marketplace's build context for one test file.
     */
    useTypeScriptCli: false,
    // ⚠️ NO `staleTimes` here, and that is a DECISION, not an omission (2026-07-21) — the
    // obvious "make navigation instant" lever is the wrong one for this app:
    //   · It does NOT affect back/forward. Browser back/forward always replays the client
    //     Router Cache; that path is already instant and staleTimes cannot make it faster.
    //     (What actually broke back-nav here was React state, fixed in listings-explorer's
    //     sessionStorage feed snapshot — not the router cache.)
    //   · `dynamic` (default 0) only widens FORWARD navigations. Raising it means a tab tap
    //     can re-serve a cached page: a sold listing still showing as available, or a stale
    //     price, on a marketplace. That is a correctness bug traded for a few hundred ms.
    //   · `static` already defaults to 300s and covers our prefetched/prerendered routes, so
    //     there is nothing to gain by restating it (and lowering it only costs refetches).
    // The latency win we DO take is prefetch: the bottom-nav tabs dropped `prefetch={false}`
    // (see mobile-nav.tsx), which warms the shell without ever serving stale data.
    // ⚠️ SINCE 2026-10-18 (speed plan item 10c) A FORWARD NAVIGATION TO `/`, `/c/*` OR A LEGAL PAGE CAN BE
    // ANSWERED BY THE EDGE: infra/cloudflare/eno-html-edge-cache.js caches those payloads like their documents,
    // never older than FRESH_TTL (5 min) and never served stale — the bound a hard load of the same page
    // already has, and the one the takedown/hide code counts on. That is not this lever: staleTimes keeps a
    // copy per device with no bound a takedown can reach. router.refresh() always reaches the origin.
  },
  // ffmpeg-static must NOT be bundled: its exported binary path is `path.join(__dirname,
  // 'ffmpeg')`, so if Next bundles it into the route chunk, __dirname resolves to the compiled
  // chunk dir (wrong) and spawn ENOENTs → every transcode fails on Vercel (works in `next dev`
  // where __dirname is the real node_modules — so it can ship green and be broken in prod).
  // Externalizing keeps __dirname = node_modules/ffmpeg-static; outputFileTracingIncludes then
  // guarantees the ~80MB binary is actually placed in that one route's Lambda.
  // undici (src/lib/ssrf.ts — the SSRF guard's connect-time DNS check) is a Node-only HTTP client: loaded from
  // node_modules as published rather than run through the bundler; the standalone trace copies it in.
  serverExternalPackages: ["ffmpeg-static", "undici"],
  outputFileTracingIncludes: {
    "/api/upload/video/transcode": ["./node_modules/ffmpeg-static/ffmpeg"],
    // The silent-video re-upload ask measures each clip's sound with the same binary (src/lib/core/video-audio-level.ts).
    "/api/cron/video-reupload-ask": ["./node_modules/ffmpeg-static/ffmpeg"],
    // The teach share cards read their face at RUNTIME too — the cache handler keeps no build-time prerender, so a new
    // container draws each card again on its first request (src/app/og/teach-in-vietnam/[...card]/route.tsx). The
    // trace already follows the route's literal `process.cwd()` read into the bundle (measured on a minimal Turbopack
    // standalone build with the same read, 2026-10-21); this names the file outright so a refactor of that read cannot
    // leave the image without it.
    // A glob key: Next matches it against the route's path (`[...card]` would be a character class).
    "/og/teach-in-vietnam/**": ["./src/fonts/open-runde-bold.woff2"],
    "/og/guide/**": ["./src/fonts/open-runde-bold.woff2"],
    // The data pages' charts (src/app/og/charts/[file]/route.tsx) read both weights at runtime, the same way.
    "/og/charts/**": ["./src/fonts/open-runde-bold.woff2", "./src/fonts/open-runde-regular.woff2"],
    // The language folders' text, read from disk at runtime by every folder page (src/lib/i18n/article-text.ts). One route is
    // enough to carry the files into .next/standalone; a key that matched every page would list them hundreds of times.
    "/*/guides": ["./src/content/i18n/**/*.json"],
  },
  // Pin the workspace root so Turbopack doesn't pick up a stray lockfile higher
  // up the tree (e.g. ~/package-lock.json) as the project root.
  turbopack: {
    root: __dirname,
    /**
     * ⚠️ THE CONCIERGE'S FACE (TalkingHead 1.8.2 — src/components/concierge/talking-guide.ts) imports its text lip-sync
     * modules with `import(path + 'lipsync-' + lang + '.mjs')`, a computed path Turbopack cannot resolve — "Module not
     * found: Can't resolve <dynamic>", an error that fails the page. That import only runs for the languages in
     * `lipsyncModules`, which talking-guide.ts sets to [] (HeadAudio moves the mouth from the audio), so it never runs:
     * the one issue is ignored, for that file only (2026-10-28).
     */
    ignoreIssue: [{ path: /@met4citizen\/talkinghead\/modules\/talkinghead\.mjs/, title: /Module not found/ }],
    /**
     * ⚠️ THE VISA AND TRIP CARD MODULES ARE ALIASED AWAY ON A MARKETPLACE BUILD, so their vocabulary
     * — "Pay with PayPal", "hộ chiếu", the passport wizard — is never emitted into a client chunk
     * that eno.vn serves. Before this, a marketplace build still shipped e-Visa strings in 21 chunks
     * and PayPal in 2; nothing rendered them (thread kinds are disarmed and the routes do not
     * exist), but "the string is not in the artifact" is a statement you can verify with grep, and
     * "the code declines to run" is a promise about control flow.
     *
     * Aliasing the MODULES rather than refactoring src/app/[lang]/messages/[id]/page.tsx is deliberate:
     * that file is 1,857 lines, is the most-used surface in the app, and carries the
     * ChatSendButton onMouseDown+preventDefault invariant. This touches none of it.
     *
     * ⚠️ TYPESCRIPT NEVER SEES THE STUBS. An alias is a bundler resolution, so `tsc` checks the chat
     * page against the REAL modules — a stub whose shape drifts is a runtime crash that no typecheck
     * catches. src/components/marketplace/edition-stubs.test.ts is what makes that safe: it fails
     * the build when the chat page imports a symbol the stub does not export.
     */
    /**
     * ⚠️ SKIPPED ENTIRELY WHEN THE MARKETPLACE HOSTS THE SERVICES. The stubs and the `.svc.` fold
     * are two halves of ONE decision — routes absent, components blanked — and splitting them is
     * how a build ends up with live services routes whose cards render as null. See the note on
     * MARKETPLACE_HOSTS_SERVICES above: it is off by default, so this branch is taken exactly as
     * before unless someone opts in per deployment.
     */
    /**
     * ⛔ TWO TIERS OF STUB, BECAUSE `MARKETPLACE_HOSTS_SERVICES` USED TO BE ALL-OR-NOTHING OVER THIS
     * WHOLE OBJECT — AND THAT WAS ITS WORST PROPERTY.
     *
     * The flag exists to let eno.vn host a licensed PARTNER's visa chat (owner, 2026-08-13). Exactly
     * three modules are needed for that: the PDP's start button, the chat cards, and the shared API
     * error vocabulary they branch on. Skipping the entire block also un-stubbed nine others —
     * `edition-services-copy` (the footer links and home desk tiles), `visa-provider` (the partner's
     * name and the "eno.forum operates the platform" disclosure, on the SHARED legal pages),
     * `cross-site-promo` (which would render an "Already in Vietnam? … on eno.vn" promo TO a reader
     * already on eno.vn), `trip-cards`, `ui-strings.services` (~337 strings, which the language
     * context then POSTs to paid Google Translate for third-language visitors), and the three
     * privacy/terms/prohibited copy modules. None of that is wanted, and two of them had no
     * call-site gate at all, so they would have RENDERED rather than merely shipped.
     *
     * ⚠️ VERIFIED SAFE TO SPLIT: neither visa-cards.tsx nor visa-start.tsx imports any of the nine
     * that stay stubbed, so the three below have no edge into the rest.
     *
     * ⚠️ WHAT STAYS STUBBED IS A DELIBERATE PRODUCT TRADE, NOT AN OVERSIGHT: keeping
     * `ui-strings.services` stubbed means the visa card copy is en/vi only for a third-language
     * visitor on eno.vn. That is preferred to shipping passport vocabulary into the licensed
     * domain's bundle and paying to machine-translate it.
     */
    ...(EDITION_ENV === "marketplace"
      ? {
          resolveAlias: {
            /**
             * ── The FOUR that a partner-hosted services desk needs, stubbed ONLY while the flag is off ──
             *
             * ⛔ `trip-cards` MOVED HERE ON 2026-08-15, OUT OF THE "always stubbed, flag or no flag"
             * GROUP ABOVE — AND ITS OLD PLACEMENT IS WHY GMBR'S ITINERARY BUILDER WAS UNREACHABLE FOR
             * A DAY. It was put in the always-stubbed list in 629e53e0, when the trip desk lived on
             * eno.forum and "none of that is wanted" on the marketplace was simply true. 6d7855f2 then
             * moved the desk to a LICENSED PARTNER (GMBR, `TRIP_DESK_OWNER_EMAIL`) and armed the flag
             * — and did not revisit this line. So eno.vn shipped every trip API and every trip route
             * while `TripWizardLauncher`, `TripWizardCard`, `TripAssistChips`, `TripQuoteCard` and
             * `TripStatusCard` all resolved to `() => null`. The owner found it the only way anyone
             * could: the product was not there. Stale intent, not an oversight — which is exactly the
             * kind that survives review, because the comment explaining it still reads as correct.
             *
             * ⚠️ ALL THREE REVIEWERS CALLED THIS A NEW LICENSING HOLE — "one flag now un-stubs both
             * desks, so a deployment licensed for only one ships the other". The concern is right and
             * the attribution is wrong: read the flag's own header above. The routes were ALREADY
             * all-or-nothing, because one `.svc.` infix marks all 57 of them and extensions cannot
             * admit one service and refuse the other. eno.vn has been compiling and serving all 22
             * trip routes since the flag was armed. This line only stops the COMPONENTS from
             * disagreeing with the routes that were already live — it does not widen the flag's
             * blast radius, it removes an inconsistency inside it.
             *
             * MEASURED, because the claim deserved better than an argument: baseline flag-on build
             * (trip-cards stubbed) vs this one, grepping `.next/static` — `paypal` 2 chunks both
             * ways, `PayPal` 1 both, `eno.forum` 20 both. The only delta is the trip UI itself
             * ("Continue planning" 0 -> 5). Un-stubbing this ships no payment vocabulary and no
             * forum vocabulary that the flag was not already shipping.
             *
             * ⚠️ AND FOR THESE COMPONENTS — UNLIKE THE ROUTES — PER-DESK CONTROL DOES EXIST, AT
             * RUNTIME. Do not read this as the claim the header above demolishes: that claim was that
             * the thread flags gate HTTP, and they do not. They do, however, gate THIS. The chat page
             * derives `tripAssistAvailable` from `thread.kind === 'itinerary'`, and threadKind()
             * returns 'itinerary' only when ITINERARY_THREADS_ENABLED is on and the GMBR anchor
             * resolves via TRIP_DESK_OWNER_EMAIL (src/lib/thread-kind.ts:81,101). So a visa-only
             * deployment turns that one variable off and no trip surface renders — it ships unused
             * bytes, which is a bundle cost, not an exposed surface. The distinction is the whole
             * reason this alias can be flag-shared while the licensing stays per-desk.
             * ⛔ AND THE GUARANTEE STOPS AT THE ENTRY POINT — I CLAIMED MORE THAN THAT AND ALL THREE
             * REVIEWERS TOOK IT APART, CORRECTLY. What ITINERARY_THREADS_ENABLED gates is the LAUNCHER
             * and the assist chips. TripWizardCard deliberately does NOT require kind === 'itinerary'
             * (messages/[id]/page.tsx:1511), and an earlier draft of this note waved that away with
             * "reaching that state still needs the launcher". That is false HERE of all places: the
             * two editions SHARE ONE DATABASE, so a thread carrying wizard messages written by
             * eno.forum — or written before the variable was flipped — already exists and would still
             * render its card. So: turning the variable off stops anyone STARTING a plan, not every
             * trip pixel from ever appearing. Honest version of the claim, and still enough for the
             * licensing question, because the desk a card belongs to is decided by data, not bundling.
             *
             * ⚠️ WHAT REMAINS TRUE: if one partner ever leaves, this flag is the wrong shape and the
             * failure is silent. That is the pre-existing property the header prices at "renaming 54
             * files to per-service infixes" — not a debt this line created, and not one it pays off.
             *
             * ⚠️ VERIFIED SAFE TO SPLIT, on the same test the visa pair had to pass: trip-cards'
             * ENTIRE import closure is chat-card-shell, ui/* primitives, currency/language context,
             * lib/itinerary-data, lib/trips/itinerary-wizard, lib/utils, lib/vnd. It reaches NONE of
             * the modules that stay stubbed below — no edition-services-copy, no ui-strings.services,
             * no visa-provider, no cross-site-promo. Un-stubbing it ships the trip UI and nothing else.
             * (2026-10-05: it now also imports `trip-ai-consent`, which STAYS stubbed below — so an
             * un-stubbed trip-cards gets the stub's empty words, and the Google AI notice that needs
             * them refuses, sending nothing. Still nothing extra in eno.vn's chunks.)
             *
             * ⚠️ `visa-start` IS THE ONE THAT WAS MISSING FOR A MONTH, AND IT SAT ON THE BUSIEST PAGE
             * ON THE SITE. src/app/[lang]/listings/[id]/page.tsx — the product detail page — imports it at
             * module top level, and both editions compile that page. A clean marketplace build was
             * measured shipping EIGHT distinct e-Visa sentences in a 61KB chunk every eno.vn listing
             * page downloads. The call site's `isVisaProduct` gate was correct and useless: a gate
             * decides what renders, an alias decides what ships. It escaped every guard because it is
             * neither a route (so pageExtensions and the `.svc.` convention miss it) nor inside a
             * services TREE (so edition-lint Rule C, which matches directories, misses it too).
             * scripts/gen-ui-strings.mjs had ALREADY classified it as a services source — hence the
             * rule: anything listed there needs a line here.
             *
             * ⚠️ WITH THE FLAG ON, THESE THREE ARE THE REAL MODULES AND THE WORDS ARE IN THE ARTIFACT.
             * That is the deliberate cost of hosting the partner's chat: the passport/e-Visa
             * vocabulary ships. What does NOT come with it is anything eno.vn would be SAYING in its
             * own voice — the footer links, the home tiles, the provider disclosure and the SEO pages
             * all stay out, by the entries above and by the `.forum.svc.` tier.
             */
            ...(MARKETPLACE_HOSTS_SERVICES
              ? {}
              : {
                  "@/components/marketplace/trip-cards": "./src/components/marketplace/trip-cards.stub.tsx",
                  "@/components/marketplace/visa-cards": "./src/components/marketplace/visa-cards.stub.tsx",
                  "@/components/marketplace/visa-start": "./src/components/marketplace/visa-start.stub.tsx",
                  // The e-Visa photo check's Google AI notice words + Settings row (app-ai-notice, family `document_check`).
                  "@/components/marketplace/visa-ai-consent": "./src/components/marketplace/visa-ai-consent.stub.tsx",
                  // eno.vn's /privacy section for the partner e-Visa flow (photos sent to a seller in chat).
                  "@/lib/privacy-partner-visa-copy": "./src/lib/privacy-partner-visa-copy.stub.ts",
                  // The visa/itinerary half of the API error vocabulary. errors.ts holds a RUNTIME
                  // array imported by api/client.ts, i.e. on a path into client chunks, and eight of
                  // its entries name a surface eno.vn may not mention. The TYPE union is not split —
                  // types are erased, so a whole ApiErrorCode costs the marketplace nothing.
                  "@/lib/api/errors-services": "./src/lib/api/errors-services.stub.ts",
                }),
            // ⚠️ THE ONE THAT WAS MISSING, AND IT SAT ON THE BUSIEST PAGE ON THE SITE.
            // src/app/[lang]/listings/[id]/page.tsx — the product detail page — imports VisaStart at module
            // top level, and both editions compile that page. A clean marketplace build was
            // measured shipping EIGHT distinct e-Visa sentences in a 61KB chunk that every eno.vn
            // listing page downloads. The call site's `isVisaProduct` gate was correct and useless:
            // a gate decides what renders, an alias decides what ships.
            // It escaped every guard because it is neither a route (so pageExtensions and the
            // `.svc.` convention miss it) nor inside a services TREE (so edition-lint Rule C, which
            // matches directories, misses it too). scripts/gen-ui-strings.mjs had ALREADY classified
            // it as a services source — the rule that follows: anything listed there needs a line
            // here.
            // The services translation catalogue — ~337 strings, including the e-Visa and passport
            // vocabulary, lazily loaded for third-language visitors. Aliased to an empty array so
            // eno.vn never ships the words at all.
            "@/generated/ui-strings.services": "./src/generated/ui-strings.services.stub.ts",
            // Footer links and home tiles. Already gated at their call sites — this removes the
            // LABELS from the artifact, which the gate cannot do.
            "@/lib/edition-services-copy": "./src/lib/edition-services-copy.stub.ts",
            // The trip family's words for the Google AI notice, and its Settings row (App Store gate `app-ai-notice`,
            // src/lib/ai-consent.ts). SHARED files import it — the chat page, Settings — so a gate cannot keep "trip plan"
            // out of eno.vn's chunks; only this can. Stubbed flag or no flag — and since 2026-10-06 the apps render eno.vn, where trip-cards is REAL (MARKETPLACE_HOSTS_SERVICES), so with app-ai-notice on a partner (GMBR) trip plan's Google AI is refused in both apps (no words ⇒ "no").
            "@/components/marketplace/trip-ai-consent": "./src/components/marketplace/trip-ai-consent.stub.tsx",
            // The third-party provider of record for the e-visa service: partner name, licence and
            // tax placeholders, and the provider-of-record disclosure in vi + en. The LEGAL PAGES
            // are shared by both editions — one /terms, one /privacy, one disclosure page, each
            // rendering the partner block only when IS_SERVICES — so this module is imported by
            // files that a marketplace build DOES compile. The gate stops it rendering; only the
            // alias stops eno.vn shipping the partner's name in its chunks.
            "@/lib/visa-provider": "./src/lib/visa-provider.stub.ts",
            // The visa/itinerary half of the API error vocabulary. `src/lib/api/errors.ts` holds a
            // RUNTIME array of code strings and is imported by `src/lib/api/client.ts`, which exists
            // precisely so the 176 hand-rolled `fetch('/api/…')` call sites can eventually branch on
            // typed codes — so this is a shared module on a path INTO client chunks. Eight of its
            // entries name a surface eno.vn may not mention (`visa_database_unavailable`,
            // `itinerary_limit_reached`, `not_a_visa_product`, …), and every one is emitted only by
            // a `route.svc.ts` handler that a marketplace build never compiles. Nothing renders them
            // today, which is exactly the state the sitemap leak was in before it shipped: a gate
            // decides what renders, an alias decides what ships.
            // ⚠️ THE TYPE UNION IS NOT SPLIT, ON PURPOSE — types are erased, so a whole
            // `ApiErrorCode` costs the marketplace nothing and keeps one vocabulary for the
            // compile-time subset assertions. Only the runtime array is edition-scoped.
            // The cross-site backlink surface: the canonical eno.vn destinations eno.forum links
            // to, and the promo section that introduces them. Aliased for a reason that reads
            // backwards until you say it out loud — the copy is about eno.vn, and eno.vn is
            // precisely where it must not appear. "Already in Vietnam? Find housing, jobs and
            // motorbikes on eno.vn" is a useful sentence on eno.forum and a nonsense one served to
            // a reader who is already on eno.vn, where every href would also be a self-link.
            // ⚠️ BOTH ARE LISTED, AND NEITHER IS REDUNDANT. The lib has two importers — the promo
            // component and edition-services-copy.ts (which turns it into the footer's eno.vn
            // group) — and both of THOSE are themselves aliased, so in today's graph the lib is
            // already unreachable from a marketplace build. Relying on that is relying on a chain:
            // one future shared module importing @/lib/cross-site-links directly, and the labels
            // are in eno.vn's chunks with every existing alias still correct and every test still
            // green. Aliasing each module on its own makes the guarantee local to the module.
            "@/lib/cross-site-links": "./src/lib/cross-site-links.stub.ts",
            "@/components/marketplace/cross-site-promo": "./src/components/marketplace/cross-site-promo.stub.tsx",
            /**
             * eno.forum's HOME BANNER (2026-08-17). Its copy names visa and booking services, so it
             * is stubbed to an empty array here rather than gated at the render site — the promo
             * banner is above the fold on the most-crawled page of the site, and a gate would keep
             * the words in the bundle where a grep of .next/static finds them.
             */
            "@/lib/promo-slides-services": "./src/lib/promo-slides-services.stub.ts",
            // The services-only paragraphs of /privacy — applicant identity documents, the
            // sensitive-data consent, the handover to the provider. Same shared-page problem as
            // visa-provider above: a privacy policy cannot 404 on the licensed marketplace, so a
            // marketplace build compiles that page and every literal in it.
            // ⚠️ AND THERE IS A SECOND PATH OUT, which is why the copy lives in a module rather
            // than in an `IS_SERVICES ?` branch: scripts/gen-ui-strings.mjs harvests
            // `<Tr text="…">` JSX literals into src/generated/ui-strings.ts, which is SHIPPED TO
            // THE BROWSER to pre-warm translations. /privacy renders its paragraphs from an array
            // (`<Tr text={p} />`), which the harvester does NOT see — measured 2026-08-01, none of
            // that page's paragraphs are in the catalogue — so today only the artifact path is
            // live. But the next person to add a sentence will write it the obvious way, as a
            // `<Tr text="…">` literal, and that one lands in the file every eno.vn visitor
            // downloads on every page. Behind a module boundary neither path exists.
            "@/lib/privacy-services-copy": "./src/lib/privacy-services-copy.stub.ts",
            // The services-only sections of /terms — who sells the e-visa service and answers for
            // it, where the money goes, whose complaint process applies. Identical reasoning to
            // privacy-services-copy directly above: /terms cannot 404 on the licensed marketplace,
            // so a marketplace build compiles the page, and a sentence written inline as
            // `<Tr text="…">` there would be harvested into the browser-shipped core translation
            // catalogue. Two modules rather than one shared "legal copy" module on purpose — each
            // page's copy is aliasable, testable and editable without touching the other's.
            "@/lib/terms-services-copy": "./src/lib/terms-services-copy.stub.ts",
            // eno.forum's related-site note on /prohibited — its sentence about eno.vn and the
            // absolute eno.vn URL, which on eno.vn would be the page linking to itself. (Until
            // 2026-10-14 this module also held the visa & immigration listing rules as a
            // services-only addendum; since the owner opened the e-Visa subcategory to every
            // seller on both sites, eno.vn's /prohibited publishes those rules itself, from the
            // page's own array data.) Same shared-page problem as the two directly above: the
            // page compiles on eno.vn, so only this alias keeps the note out of its artifact.
            "@/lib/prohibited-services-copy": "./src/lib/prohibited-services-copy.stub.ts",

            /**
             * ⛔ THE WALLET ADAPTER, FOR THE SAME REASON AND WITH THE SAME EVIDENCE. eno.vn is
             * deliberately paymentless (owner, 2026-08-30), and the adapter already refuses to run
             * on this edition — `IS_SERVICES` is checked inside it AND at its call site in
             * kyc/on-verified.ts. That is a gate, and a gate decides what renders. Measured on a
             * marketplace build before this alias: `.next/server` carried `staging.crossmint.com`,
             * `adminSigner`, `usdxm` and `base-sepolia`. The client bundle was already clean, which
             * is exactly the shape that makes this easy to conclude is unnecessary — it is not.
             * ⚠️ THE STUB KEEPS THE `Result` SHAPE and answers `wrong_edition`, never
             * `not_configured`: the provisioning hook treats those differently, and the wrong one
             * would queue marketplace users for a wallet this edition may never create.
             */
            "@/lib/payments/crossmint": "./src/lib/payments/crossmint.stub.ts",
          },
        }
      : {}),
  },
  images: {
    /**
     * ⛔ THE OPTIMIZER READS NO LOCAL FILE — ONLY THE /listing-images ROUTE (which validates its
     * own one-key query). This used to also allow `{ pathname: '**', search: '' }`, Next's default,
     * and that is the code path that hung: a dropped request for a local file wedges its variant
     * forever in Next 16.3.x (src/lib/image-loader.ts `servedAsIs` has the mechanism). The loader
     * no longer sends local files here; this makes a hand-built `/_next/image?url=/<file>` a 400
     * before any read, so nobody can wedge one from outside either. Next appends
     * `/_next/static/media/**` to this list itself and no config removes it; those reads are made
     * safe by Next itself since 16.4 (vercel/next.js#98168); scripts/patch-next-image-optimizer.mjs refuses an older Next.
     * Keep this equal to the loader's OPTIMIZED_LOCAL_PATH — image-config.test.ts pins it.
     */
    localPatterns: [{ pathname: '/listing-images' }],
    formats: ["image/avif", "image/webp"],
    // Listing photos rarely change → cache optimized variants 30 days; one quality
    // tier + trimmed widths = fewer optimizer variants and smaller payloads.
    minimumCacheTTL: 2592000,
    qualities: [60, 70],
    // Widths tuned to the ACTUAL render sizes, not generic breakpoints (each width×quality
    // is a billed transformation, so every rung must earn its place). 420 is the key one:
    // the 2-col mobile card renders 181px CSS → a DPR2 phone needs 362px, but with only
    // [360,640] the srcset skipped straight to 640 (360 is a hair too small) — a measured
    // ~18KB/card over-serve (PSI "Improve image delivery"). 420 covers cards up to ~210px
    // CSS at DPR2 with no visible quality loss; DPR3 flagships still correctly get 640
    // (they need 543). 1080 stays for the PDP hero. 750/1920 remain dropped.
    deviceSizes: [360, 420, 640, 1080],
    imageSizes: [64, 128, 256],
    /**
     * ⛔ THE OPTIMIZER WAS FETCHING ITS SOURCES FROM HONG KONG — from the same machine.
     * `sb.eno.vn` resolves to Cloudflare inside the container, so every COLD /_next/image
     * left the box and came back to collect a file on its own disk. Measured 2026-09-20 from
     * inside eno-vn-app: public 1345 ms vs internal 17 ms for byte-identical objects.
     * src/lib/image-loader.ts rewrites ONLY the `url=` parameter; see the note there.
     * ⚠️ A loaderFile REPLACES the built-in loader, so it must reproduce it exactly — including
     * defaulting quality to 70, because `qualities` below does not contain Next's default 75.
     *
     * ⛔ NEVER ALSO SET `images.loader: "custom"`. A reviewer claimed `loaderFile` already implies
     * it and therefore 404s the whole optimizer; checked against the installed Next 16.3.1 and it
     * does NOT — `server/config.js` only VALIDATES that `loader` is "default" or "custom" and
     * never assigns it, so `loader` stays "default" and `/_next/image` keeps serving. But the trap
     * behind the claim is real: `server/next-server.js` does
     * `if (imagesConfig.loader !== "default" || imagesConfig.unoptimized) return render404()`.
     * So writing `loader: "custom"` here — which looks like it belongs next to `loaderFile` —
     * silently 404s EVERY optimized image on both editions. Verified by building and fetching.
     */
    loaderFile: "./src/lib/image-loader.ts",
    /**
     * ⛔ WITHOUT THIS, EVERY OPTIMIZED IMAGE 400s — and it did, in production, on 2026-09-20.
     * Next 16 flipped `dangerouslyAllowLocalIP` to default FALSE, so the optimizer refuses any
     * upstream whose hostname resolves to a private address:
     *
     *     upstream image http://supabase-envoy:8000/... hostname resolved to private IP
     *     ["172.18.0.5"] ... use images.dangerouslyAllowLocalIP = true to continue.
     *
     * `supabase-envoy` is a container on the Docker bridge, so it is private BY DESIGN — that is
     * the entire point of routing source fetches internally. There is no variant of this change
     * that avoids the flag: any address that keeps the fetch on-box is private, and the only
     * alternatives (the host's public IP, or re-publishing the storage port) would expose the
     * storage API to the internet, which is strictly worse.
     *
     * ⚠️ IT IS ONLY ON WHEN THE INTERNAL ROUTE IS. Unset the env var — dev, CI, the native shell —
     * and this is false, i.e. Next's own default.
     * ⛔ WHAT BOUNDS THE SSRF RISK IS `remotePatterns`, NOT THIS FLAG. `url=` is attacker
     * controllable, so the allowlist below admits exactly ONE private destination:
     * `supabase-envoy:8000/storage/v1/object/public/listings/**` — bytes that are already public
     * over sb.eno.vn. Widening that pathname, or adding a private host without a pathname, is what
     * would turn this into a real SSRF. Do not do it.
     */
    dangerouslyAllowLocalIP: IMAGE_INTERNAL_ORIGIN !== null,
    remotePatterns: [
      {
        protocol: "https",
        hostname: SUPABASE_HOST,
        pathname: "/storage/v1/object/public/listings/**",
      },
      /**
       * The internal gateway the loader rewrites to — DERIVED FROM THE SAME ENV VAR the loader
       * reads, never hardcoded beside it.
       * ⛔ TWO SOURCES OF TRUTH HERE 400s EVERY LISTING IMAGE SITE-WIDE, and a reviewer caught
       * exactly that: the loader emits whatever the env var says, the optimizer validates against
       * this list, and any drift between them (a different container name, port 8001, https)
       * fails the `remotePatterns` check — not a slow image, a 400 on every `<Image>`.
       * ⚠️ `url=` is attacker-controllable, so the entry stays scoped to the same path prefix as
       * the public one. It grants no reach beyond `/storage/v1/object/public/listings/**`, which
       * is public by definition — this changes the ROUTE to those bytes, not which bytes exist.
       * Unset in dev/CI: the loader no-ops and this entry is simply omitted.
       */
      ...(IMAGE_INTERNAL_ORIGIN
        ? [
            {
              protocol: IMAGE_INTERNAL_ORIGIN.protocol.replace(":", "") as "http" | "https",
              hostname: IMAGE_INTERNAL_ORIGIN.hostname,
              port: IMAGE_INTERNAL_ORIGIN.port,
              pathname: "/storage/v1/object/public/listings/**",
            } as const,
          ]
        : []),
      /**
       * Rever.vn photo CDN — the images on the imported REFERENCE rentals
       * (`Listing.externalId LIKE 'rever:%'`, seller "Rever.vn"). Those rows carry Rever's own
       * photo urls rather than anything in our storage, so without this entry every one of them
       * 400s at `/_next/image` while loading fine when opened directly. That is exactly how it
       * presented: 1,100 listings live, every card image blank.
       *
       * ⚠️ THIS MAKES US FETCH AND CACHE DERIVATIVES OF SOMEONE ELSE'S PHOTOGRAPHS, which the
       * import notes originally described as "hotlinked, never copied". It is the better trade in
       * both directions and that is why it is here: Rever serves us ONCE per variant instead of
       * once per visitor, and users get ~20KB AVIF instead of a 321KB JPEG (their originals are
       * 667x500 and ~10x the weight those dimensions warrant; the CDN ignores ?w=/?width= resize
       * params, so there is no smaller variant to link). The cached copy is an ordinary CDN
       * derivative, and the listing still links out to the source and carries the Rever name.
       * ⛔ IF REVER EVER ADDS A REFERER CHECK the optimizer fetch fails server-side and every one
       * of these goes blank at once — the source badge and outbound link must not depend on an
       * image rendering.
       *
       * ⚠️ NO *NARROWER* SCOPE IS POSSIBLE, AND THIS IS A REAL WIDENING vs the two entries above.
       * The pathname below is `/v3/get/**`, which is as tight as Rever's url shape allows —
       * their objects are `/v3/get/<opaque-token>` with no stable prefix beyond that, so this
       * admits any object on this ONE public third-party host. It grants no private address and
       * no internal reach. ⛔ The pathname must STAY: a third-party entry with no pathname at all
       * turns the optimizer into an open image proxy for the whole domain.
       * (An earlier revision of this comment said "no pathname scope is possible" while the code
       * set one — a reviewer caught it, and someone "fixing" the contradiction could have deleted
       * the pathname and created exactly that open proxy.)
       */
      /**
       * ⚠️ FOUR PREFIXES, NOT ONE, AND THE FIRST VERSION SHIPPED ONLY `/v3/get/**`. Measured over
       * the 17,601 image urls in the source data: /v3/get 13,748 · /photo/v3 3,516 · /v2/get 227 ·
       * /photo/v2 110. With only the first, 755 listings have no usable image at all and would
       * have stayed blank after the very deploy meant to fix them — a fix that looks complete
       * because the majority works. Count the prefixes before narrowing this list.
       */
      ...(["/v3/get/**", "/photo/v3/**", "/v2/get/**", "/photo/v2/**"] as const).map(
        (pathname) => ({ protocol: "https", hostname: "photo.rever.vn", pathname } as const),
      ),
    ],
  },
  typescript: {
    // Enforce types at BUILD time (box + CI). The build fails on any type error instead of silently shipping it.
    // ⛔ ONE CHECK, NOT NONE (2026-12-22, owner "optimize further … 10x faster"): `bun run build` checks tsconfig.build.json
    // with TypeScript 7 native, after `next typegen` writes the route validator (.next/types/validator.ts), and stops
    // before `next build` on any error. Only then does it set ENO_TYPES_CHECKED=native, and Next skips its own pass:
    // the same files on TypeScript 6 (2.0 min on the box; 83 s against 6.5 s on a Mac, both 0 errors; planted route
    // and page errors caught). A bare `next build` (nothing set) still checks for itself.
    ignoreBuildErrors: process.env.ENO_TYPES_CHECKED === 'native',
    // The build loads no test files: Next reads every *.test.* / *.spec.* and then drops their errors, for 1.4 GB (2026-12-02: 4.0 GB → 2.6). They, and the
    // helpers in e2e, src/test and src/test-helpers, are checked by `npx tsc --noEmit` over tsconfig.json, here and in CI. Production builds only, so the editor and `next dev` keep tsconfig.json.
    ...(process.env.NODE_ENV === 'production' ? { tsconfigPath: 'tsconfig.build.json' } : {}),
  },
  reactStrictMode: false,
  // iOS Universal Links: the app router ignores dot-folders, so
  // /.well-known/apple-app-site-association is served by a route handler (which
  // env-gates on APPLE_TEAM_ID — 404 until the paid Apple team exists). Android's
  // assetlinks.json needs no rewrite: it's a static file under public/.well-known.
  // Canonical-host redirect: Vercel's domain config used to 308 www→apex; on
  // Cloud Run behind the LB both hosts reach the app, so the app owns it.
  async redirects() {
    return [
      {
        source: '/:path*',
        has: [{ type: 'host', value: 'www.eno.vn' }],
        destination: 'https://eno.vn/:path*',
        permanent: true,
      },
      /**
       * ⛔ THE FORUM'S PAGES MOVE TO `www`, ITS CANONICAL — the services edition's APP_URL and every page's
       * <link rel="canonical"> — the way www.eno.vn's move to the apex above. The apex served the same app as a
       * separate ORIGIN: its own cookies (a session there is signed out on www), its own push subscription (F7's
       * sign-in guard cannot see across origins), its own storage.
       * NOT MOVED, because a redirect would break them:
       *   · `api/` — a 308 fails a CORS preflight (src/lib/forum/cors.ts names the apex), and webhooks and the box's
       *     own jobs need not follow one;
       *   · `_next/` — an apex page still open requests its own chunks;
       *   · `feeds/` and `listing-images/` — fetched by machines, not people: the forum's Meta catalog replaces itself
       *     from https://eno.forum/feeds/facebook-catalog.csv, and a fetcher that does not follow a 308 would leave the
       *     catalog stale without a word (review);
       *   · `.well-known/` — documents about the apex itself (the OAuth metadata says so in its own route);
       *   · `sw.js` — a service worker's update refuses a redirected script, and the apex's worker MUST update: it
       *     retires the apex's push subscription, which no page there can manage any more (public/sw.js).
       * One-time costs of the move, accepted: a session on the apex signs out once; an app installed from the apex
       * opens out of scope; a form posted from an apex tab left open across the deploy, or an auth link issued on the
       * apex before it, fails once.
       * eno-deploy.sh's probe follows this canonical hop for the apex instead of demanding a 200 there.
       */
      {
        // Each excluded prefix as a whole segment, its bare root included (`/api` as well as `/api/…` — review).
        source: '/:path((?!(?:api|_next|\\.well-known|feeds|listing-images)(?:/|$)|sw\\.js$).*)',
        has: [{ type: 'host', value: 'eno.forum' }],
        destination: 'https://www.eno.forum/:path',
        permanent: true,
      },
      // /dashboard/forum was the "Forum activity" section (posts/comments/saved), removed
      // 2026-07-21 in favour of the Help Center — which reads the SAME Forum* tables, so
      // nothing a member did there became unreachable. 308 so bookmarks and any indexed
      // URL move instead of 404ing.
      { source: '/dashboard/forum', destination: '/dashboard/help', permanent: true },
      // `/eno_vietnam` never existed as a storefront handle — the visa desk is `/eno_visa` — but
      // the footer linked to it on every page and Bing indexed it under the title "Eno Visa". A
      // 301 rather than nothing, so that indexed URL and any bookmark land on the real storefront
      // instead of a 404. Keep it: removing it later re-breaks an external link we know exists.
      { source: '/eno_vietnam', destination: '/eno_visa', permanent: true },
      // /rentals/check was the renters' free availability check (the basket, 2026-09-25), removed 2026-11-25 (owner:
      // "remove the check availability feature entirely"). Its links lived in the rentals ledes, cards and a few guides; a
      // bookmark or a cached guide lands on the rentals instead of a 404. Both languages: /vi/... is the Vietnamese twin.
      // 307 (`permanent: false`), not 308: a browser caches a 308 for good, and this path is the owner's to reuse.
      { source: '/rentals/check', destination: '/c/rentals', permanent: false },
      { source: '/vi/rentals/check', destination: '/vi/c/rentals', permanent: false },
      /**
       * `/search?q=…` — the search URL agents and people GUESS (Netlify AXIS, 2026-12-10: eno.vn/search?q=iphone was a 404).
       * An agent that asks for markdown (next.config's ACCEPT_MARKDOWN, the negotiation `/` already uses) goes to the
       * agent search (/api/agent-search, Markdown passages with a More link); everyone else to the site's own search, the
       * explorer on `/` reading `?q=`. The query string comes along (a next.config redirect keeps it). 307: both
       * destinations may move. EXACT PATH ONLY: `search` is a reserved handle (handle-format.ts), so no storefront lives
       * here, and no page does in any language — `/vi/search` and a language folder's `/ko/search` are not matched and
       * answer exactly as before. ⚠️ The answer varies on Accept; neither Cloudflare's HTML cache rule nor the edge Worker
       * caches `/search` (cacheablePath), and a Next redirect carries no Cache-Control.
       */
      { source: '/search', has: acceptsMarkdown(), destination: '/api/agent-search', permanent: false },
      { source: '/search', destination: '/', permanent: false },
      /**
       * `/travel` → `/vietnam-evisa`, SERVICES EDITION ONLY.
       *
       * Owner posted a LinkedIn campaign on 2026-08-18 pointing at `/travel?utm_source=linkedin…
       * &utm_content=2026-08-18-vietnam-e-visa`, and no such route exists anywhere — it 404s. This
       * makes the short, memorable path resolve to the page that actually sells the thing.
       *
       * ⛔ IT IS GATED ON THE EDITION, AND THAT IS THE ENTIRE POINT. The campaign URL was written
       * against eno.vn, which is the licensed sàn TMĐT and may not offer, advertise OR LINK TO visa
       * services. A redirect is a link: adding this unconditionally would make the licensed company
       * forward visitors to a visa product, from a path a public LinkedIn post advertises, which is
       * a worse leak than the artwork pruned from that image this morning because it is linked and
       * indexable rather than merely fetchable. On a marketplace build this array entry does not
       * exist, so `eno.vn/travel` keeps returning 404 — the correct answer there.
       *
       * ⚠️ QUERY STRINGS SURVIVE A next.config REDIRECT AUTOMATICALLY, so every utm_* parameter
       * reaches /vietnam-evisa and the campaign stays attributable. Verified after deploy.
       *
       * ⚠️ `permanent: false` (307). The destination is a marketing decision that may move, and a
       * 301 is cached by browsers indefinitely — the one kind of redirect you cannot take back.
       */
      ...(EDITION_ENV === "services"
        ? [{ source: '/travel', destination: '/vietnam-evisa', permanent: false }]
        : []),
      /**
       * The teacher guide library lives on eno.vn ALONE, SERVICES EDITION 308s IT THERE (2026-10-10).
       * Its routes are ordinary pages, so without this the forum would serve a second, self-canonical copy
       * of every guide — the "same content across multiple sites" shape Google's scaled-content policy
       * names, and a copy that would compete with the original. eno.forum → eno.vn is the allowed direction
       * (the edition rule restricts what eno.vn links to, not what links to it).
       */
      ...(EDITION_ENV === "services"
        ? [
            { source: '/teach-in-vietnam', destination: 'https://eno.vn/teach-in-vietnam', permanent: true },
            { source: '/teach-in-vietnam/:slug', destination: 'https://eno.vn/teach-in-vietnam/:slug', permanent: true },
          ]
        : []),
      /**
       * THE WHOLE TEACHER SURFACE LIVES ON eno.vn — SERVICES EDITION ONLY (owner decision 6, 2026-10-20), the library's
       * rule above extended to the rest: teacher.eno.forum, /c/teachers (+ district pages), /teachers/<…> and /schools
       * (+ every school page), each to the same path there, permanently, query kept. The rules and their exclusions are
       * in src/lib/teachers/surface-redirects.ts, the map in surface.ts beside it; a teacher's /listings/<id> is the
       * PDP's to decide ((pdp)/layout.tsx). On a marketplace build this entry does not exist.
       */
      ...(EDITION_ENV === "services" ? forumTeacherRedirects() : []),
      /**
       * `/signup` and `/register` → /signin, 307, BOTH EDITIONS (owner 2026-11-19, "do ora 100"): an account is made on the
       * sign-in page (the email code signs a new address up), and ora.ai's onboarding check credits a reachable self-serve
       * registration page at exactly these paths (it passed Linear's /register and Apify's /signup redirect). The query
       * string — `next=` included — survives. Both names are reserved handles, so no shop can be shadowed here.
       */
      { source: '/signup', destination: '/signin', permanent: false },
      { source: '/register', destination: '/signin', permanent: false },
      /**
       * `/motorbikes-for-sale-vietnam` → /c/vehicles, 308, BOTH EDITIONS (owner, 2026-10-17; the HCMC motorbike-
       * rental hub from 2026-10-03, with /c/vehicles itself redirected until it became a shelf again). The rules,
       * and why there is no language twin, are in src/lib/retired-categories.ts.
       */
      ...retiredCategoryRedirects(),
      /**
       * Guides merged into the older page Google already shows for their searches (owner, 2026-12-11), 308 like the shelves
       * above. The list, and why a merged guide never comes back, are in src/lib/guides/merged.ts.
       */
      ...mergedGuideRedirects(),
    ];
  },
  async rewrites() {
    return {
      /**
       * ⛔ THE MARKDOWN NEGOTIATION MUST BE `beforeFiles` AND NOTHING ELSE WILL WORK.
       *
       * Next's routing order is headers -> redirects -> middleware -> beforeFiles -> FILESYSTEM
       * ROUTES -> afterFiles -> dynamic routes -> fallback. A flat array (what this function
       * returned until now) is `afterFiles`, i.e. checked only once the filesystem has failed to
       * match. `/`, `/privacy` and `/terms` are all real pages, so they match at the filesystem step
       * and an afterFiles entry for them would never once fire — silently, with no build error and
       * no log line. The existing feed and well-known rewrites stay in `afterFiles` because their
       * sources are NOT pages, which is also why they worked as a flat array.
       *
       * ⚠️ MIDDLEWARE IS UNAFFECTED, WHICH IS THE OTHER HALF OF WHY THIS SHAPE IS SAFE. src/proxy.ts
       * has matcher `/api/:path*` and is evaluated against the INCOMING path, which here is `/` or
       * `/privacy`. It never sees `/md/*`, so there is no EDGE_SECRET 403 risk on the negotiated
       * request even though the destination looks like an internal path.
       *
       * ⚠️ DEPLOY NOTE — CLOUDFLARE CAN STILL DEFEAT THIS AT THE EDGE, IN BOTH DIRECTIONS. There is
       * a Cache Rule on `/` and the legal pages, and CF's cache key does not include Accept (it
       * honours `Vary` for Accept-Encoding and essentially nothing else). So: a cached HTML `/` will
       * be served to an `Accept: text/markdown` request (negotiation silently does nothing), and —
       * far worse — if that rule overrides origin cache-control with an Edge TTL, the markdown
       * response's `no-store` is ignored and MARKDOWN GETS CACHED UNDER THE KEY `/` AND SERVED TO
       * BROWSERS. Before this ships, the rule needs a bypass on
       * `http.request.headers["accept"][0] contains "markdown"` on BOTH zones (eno.vn 55e558b6…,
       * eno.forum cc81e3ff…), or it must respect origin cache-control. Verify by curling through
       * Cloudflare with and without the header, not against the origin.
       */
      /**
       * ⛔ EVERY PAGE-PATH SOURCE BELOW CARRIES `/:lang(en|vi)`, AND WITHOUT IT THE RULE NEVER FIRES.
       * src/proxy.ts rewrites each page request into the hidden `[lang]` segment BEFORE these run
       * (measured on Next 16.3.1: `source: "/"` stopped matching once the proxy rewrote `/` → `/vi`,
       * while `/:lang(en|vi)` matched). Dotted paths (`.well-known`, `*.md`, feeds) are excluded from
       * the proxy, so their sources stay unprefixed.
       */
      beforeFiles: [
        { source: "/:lang(en|vi)", has: acceptsMarkdown(), destination: "/md/home" },
        { source: "/:lang(en|vi)/privacy", has: acceptsMarkdown(), destination: "/md/privacy" },
        { source: "/:lang(en|vi)/terms", has: acceptsMarkdown(), destination: "/md/terms" },
      ],
      afterFiles: [
        {
          source: "/.well-known/apple-app-site-association",
          destination: "/api/well-known/aasa",
        },
        /**
         * ── /docs and the markdown 404 both live in afterFiles for the same reason ────────────
         * THE MARKDOWN 404, FOR SINGLE-SEGMENT PATHS THAT CANNOT BE A STOREFRONT.
         *
         * ⛔ IT CANNOT LIVE IN `fallback` LIKE THE OTHER MARKDOWN 404. `fallback` runs only when
         * routing found NOTHING, and `src/app/[lang]/[handle]` matches every single-segment path — so
         * `/some-path-that-does-not-exist` (the audit's own verification command) reaches the
         * storefront route, 404s there, and never reaches `fallback`. That is why the existing
         * `fallback` entry answers `/nope/xyz/abc` in markdown but leaves one-segment paths on a
         * ~56KB React error shell with nothing an agent can act on.
         *
         * The source excludes two sets, and BOTH are required:
         *   · appRootSegments(PAGE_EXTENSIONS) — real pages OF THIS EDITION. afterFiles outranks
         *     app routes, so without it a markdown client is told `/moving-to-vietnam` does not
         *     exist; and passing PAGE_EXTENSIONS is what keeps `itinerary` (forum-only) out of the
         *     marketplace artifact.
         *   · handle-shaped segments — a storefront may exist at `/vietkite` and only the database
         *     knows. Claiming 404 there would be a guess; those stay with [handle].
         *
         * ⚠️ BROWSERS ARE UNAFFECTED: `acceptsMarkdown()` needs an explicit `Accept: text/markdown`,
         * which no browser sends. HTML 404s are untouched.
         */
        {
          source: `/:lang(en|vi)${markdown404Source(appRootSegments(PAGE_EXTENSIONS))}`,
          has: acceptsMarkdown(),
          destination: "/md/not-found",
        },
        /**
         * ── /docs — the predictable documentation URL agents probe ─────────────────────────────
         * It answered 404 (the empty React shell) until 2026-08-24, which an is-agentic audit
         * scored as "developer resources not discoverable": a scanner guesses /docs, /api, /api/v1
         * and /v1 before it reads llms.txt, and a dead /docs reads as "no documentation exists".
         *
         * ⚠️ A REWRITE, NOT A REDIRECT, AND THAT IS THE POINT. /docs must answer 200 on the FIRST
         * hop — a scanner that scores the status it gets without following Location would still
         * record a 3xx as "not published here". The page already emits
         * `<link rel="canonical" href="https://eno.vn/developers">` (measured), so serving the
         * same document at two paths costs nothing in search: /developers stays the one canonical
         * URL. Both editions serve /developers (measured: 200 on eno.vn AND eno.forum).
         *
         * ⚠️ EXACT PATH, NO `/docs/:path*`. The destination cannot carry a suffix it has no page
         * for, so a wildcard would silently flatten `/docs/api/auth` onto the index. Nothing lives
         * under /docs today (no `public/docs`, no `src/app/docs` — checked). Map real subpages
         * explicitly if they ever exist.
         *
         * ⛔ `docs` IS RESERVED IN src/lib/handle-format.ts AND MUST STAY THAT WAY. `/docs` is a
         * root-level single segment, so it is also the shape of a storefront handle
         * (`^[a-z][a-z0-9_]{2,29}$` matches it). afterFiles runs BEFORE dynamic routes, so this
         * entry outranks `src/app/[lang]/[handle]` — if a seller could register `docs`, their storefront
         * would be permanently unreachable. Same hazard the `eno_vietnam` note records, same fix.
         */
        { source: "/:lang(en|vi)/docs", destination: "/:lang/developers" },
        // /mcp, the address an assistant or a person guesses first for the MCP server (2026-11-18, ora.ai): the same page
        // as /developers/mcp, whose canonical stays there — /docs's shape and reasons above; `mcp` is reserved likewise.
        { source: "/:lang(en|vi)/mcp", destination: "/:lang/developers/mcp" },
        // /sandbox and /docs/sandbox, where agent-readiness checks look for a test environment (2026-11-19, ora.ai: "Check
        // /sandbox and /docs/sandbox for a reachable sandbox page — the only path to credit"): the same page as
        // /developers/sandbox, whose canonical stays there — /mcp's shape; `sandbox` is reserved likewise.
        { source: "/:lang(en|vi)/sandbox", destination: "/:lang/developers/sandbox" },
        { source: "/:lang(en|vi)/docs/sandbox", destination: "/:lang/developers/sandbox" },
        /**
         * ── RFC 8414 / RFC 9728 OAuth discovery ────────────────────────────────────────────────
         * The two documents live under `src/app/api/well-known/*` for the same reason the AASA one
         * does: the app router ignores dot-folders, so nothing can be routed from a literal
         * `.well-known` directory and `public/.well-known` cannot run code.
         *
         * ⚠️ THE `:path*` VARIANTS ARE NOT BELT-AND-BRACES — THEY ARE THE SPEC. RFC 9728 §3.1 (and
         * RFC 8414 §3.1) define a path-INSERTED discovery URL when the resource identifier has a
         * path component: a client whose resource is `https://eno.vn/api/v1` fetches
         * `/.well-known/oauth-protected-resource/api/v1`. Both handlers deliberately ignore the
         * suffix and answer the same document — there is exactly one protected resource here, and
         * answering a client that guessed a different shape beats 404ing it.
         *
         * The bare authorization-server entry is redundant (a `:path*` also matches zero segments) and
         * is kept anyway: an explicit line is cheaper to read than an argument about wildcard arity.
         * ⛔ THE BARE PROTECTED-RESOURCE ENTRY IS NOT REDUNDANT (2026-11-16): it goes to its own route,
         * which names the ORIGIN (RFC 9728 §3.1: no path suffix = the resource with no path). It must
         * stay ABOVE the `:path*` catch-all, which would otherwise match it with zero segments and
         * answer /api/v1 — src/lib/api/protected-resource.ts.
         */
        // Web Bot Auth key directory (src/lib/web-bot-auth.ts): a route, because the directory's response carries a signature header.
        { source: "/.well-known/http-message-signatures-directory", destination: "/api/well-known/http-message-signatures-directory" },
        { source: "/.well-known/oauth-authorization-server", destination: "/api/well-known/oauth-authorization-server" },
        { source: "/.well-known/oauth-authorization-server/:path*", destination: "/api/well-known/oauth-authorization-server" },
        { source: "/.well-known/oauth-protected-resource", destination: "/api/well-known/oauth-protected-resource/origin" },
        // The MCP server's own document (RFC 9728 §3.3: its resource is …/api/mcp), by an EXPLICIT rule — first, so it wins
        // over the catch-all below. ⛔ To its own PATH, never a destination query: a route handler does not see a rewrite's
        // destination query, and the 11-14 deploy answered /api/v1 here (src/lib/api/protected-resource.ts).
        { source: "/.well-known/oauth-protected-resource/api/mcp", destination: "/api/well-known/oauth-protected-resource/mcp" },
        // The ChatGPT app's address of the same server (src/app/api/mcp/route.ts Surface): its own document, resource = that address.
        { source: "/.well-known/oauth-protected-resource/api/mcp/chatgpt", destination: "/api/well-known/oauth-protected-resource/mcp-chatgpt" },
        { source: "/.well-known/oauth-protected-resource/api/mcp/ads", destination: "/api/well-known/oauth-protected-resource/mcp-ads" },
        { source: "/.well-known/oauth-protected-resource/api/mcp/pilot", destination: "/api/well-known/oauth-protected-resource/mcp-pilot" },
        { source: "/.well-known/oauth-protected-resource/:path*", destination: "/api/well-known/oauth-protected-resource" },
        /**
         * ⛔ META AND GOOGLE JUDGE A FEED URL BY ITS FILE EXTENSION, NOT BY WHAT IT SERVES.
         * Commerce Manager rejects `https://eno.vn/api/feeds/facebook-catalog` with "URL does not
         * link to supported file… links to a CSV, TSV or XML (RSS/ATOM) file" even though that URL
         * already answers 200 with `content-type: text/csv` AND
         * `content-disposition: attachment; filename=facebook_catalog.csv`. Verified against
         * production before adding these — the headers were never the problem, the path suffix was.
         *
         * ⚠️ REWRITES, NOT REDIRECTS. A scheduled fetcher following a 30x can drop the Basic-auth
         * header on the hop, which turns a working feed into a silent 401 that only shows up as an
         * empty catalogue days later. A rewrite is served in place, so the credentials the platform
         * sends are the credentials the route checks.
         *
         * ⚠️ EDITION-NEUTRAL ON PURPOSE. Both deployments expose both paths, and each serves its OWN
         * scoped feed — eno.vn's stays retail-only, eno.forum's includes its services (see
         * feedCategories/feedListingTypes in src/lib/product-feed.ts). The safety lives in the query,
         * not in which URL exists, so there is nothing to gate here.
         */
        /**
         * ── AGENT DISCOVERY DOCUMENTS ───────────────────────────────────────────────────────
         * ⛔ WITHOUT THESE, EVERY ONE OF THE ROUTES BEHIND THEM IS DEAD CODE — and worse than
         * dead: /llms.txt and /developers both LINK /.well-known/mcp.json in prose, so shipping
         * the routes without the rewrites publishes a documented 404 to every agent that reads
         * them. All three verify lenses independently flagged exactly that.
         *
         * ⚠️ `afterFiles`, matching the OAuth and AASA pairs above: these sources are all
         * filesystem paths that do not exist, so the filesystem check falls through to here.
         * (Contrast the markdown negotiation in `beforeFiles`, which MUST pre-empt real pages.)
         *
         * The MCP card answers on five spellings because two different SEPs specify two
         * different canonical paths and the audit scanner probes a third set: SEP-2127 uses
         * `/.well-known/mcp-server-card`, SEP-1649 uses `/.well-known/mcp/server-card.json`,
         * and the scanner asks for `/.well-known/mcp.json`. One handler, five doors, so they
         * cannot drift apart.
         */
        { source: "/.well-known/mcp.json", destination: "/api/well-known/mcp-server-card" },
        // Universal Commerce Protocol business profile (src/lib/ucp/catalog.ts, owner 2026-11-27): the catalog and the ads checkout.
        { source: "/.well-known/ucp", destination: "/api/well-known/ucp" },
        // ODP 1.0 Service Document (src/lib/odp/service.ts): the InFlow B2AI Directory reads it (owner 2026-11-29).
        { source: "/.well-known/odp", destination: "/api/odp/service" },
        { source: "/.well-known/mcp-server-card", destination: "/api/well-known/mcp-server-card" },
        { source: "/.well-known/mcp-server-card.json", destination: "/api/well-known/mcp-server-card" },
        { source: "/.well-known/mcp/server-card", destination: "/api/well-known/mcp-server-card" },
        { source: "/.well-known/mcp/server-card.json", destination: "/api/well-known/mcp-server-card" },
        // The Server Card WG's reserved spot, `<streamable-http-url>/server-card` (2026-11-16): the Partner API's is this same
        // card; the search server's is its own route (src/app/api/mcp/search/server-card).
        { source: "/api/mcp/server-card", destination: "/api/well-known/mcp-server-card" },
        { source: "/.well-known/ai-catalog.json", destination: "/api/well-known/ai-catalog" },
        // RFC 9727 API catalogue (2026-11-11; src/app/api/well-known/api-catalog/route.ts). The exact well-known name,
        // no extension — the RFC registers `api-catalog`, and a `.json` alias would be a second document to keep equal.
        { source: "/.well-known/api-catalog", destination: "/api/well-known/api-catalog" },
        // A2A Agent Card (2026-11-17; src/lib/a2a/agent.ts): the 1.0 name, and the 0.2 name older clients still fetch.
        { source: "/.well-known/agent-card.json", destination: "/api/well-known/agent-card" },
        { source: "/.well-known/agent.json", destination: "/api/well-known/agent-card" },
        // Personal Agent Protocol discovery, website-only (2026-11-17; src/app/api/well-known/poppy/route.ts says why).
        { source: "/.well-known/poppy.json", destination: "/api/well-known/poppy" },
        // OpenAI's domain check for the ChatGPT plugin (2026-11-14): the exact token, as plain text.
        { source: "/.well-known/openai-apps-challenge", destination: "/api/well-known/openai-apps-challenge" },
        // Muse's domain check for the connector (2026-11-14): that exact path only, answered as plain text.
        { source: "/.well-known/muse-challenge/bdbd554b70789a33184fa5931210498ed27535f6a3524a4c77fff7d4df019627", destination: "/api/well-known/muse-challenge" },
        { source: "/agents.md", destination: "/md/agents" },
        { source: "/index.md", destination: "/md/index" },
        { source: "/auth.md", destination: "/md/auth" },
        // What using the marketplace costs (ora.ai pricing-md, 2026-11-16): marketplace only, from the fees clauses.
        { source: "/pricing.md", destination: "/md/pricing" },
        // Every other content page's markdown twin (ora.ai markdown-url-fallback, 2026-11-16; src/app/md/twin/route.ts):
        // `/about.md` → /about's own <main> as markdown. AFTER every named `.md` above, which win; lower-case slugs only.
        // ⛔ ONLY THIS EDITION'S OWN ROOT PAGES, MINUS TWIN_DENY (accounts, admin, people, posting — commit gate, opus), plus
        // /sellers/<id> and /listings/<id>, which the route checks row by row: the allowlist is derived from the app tree like
        // markdown404Source, never typed out, so a new SEO page gets a twin and a storefront handle, an /api path or /admin
        // never does.
        { source: twinSource(twinRoots(appRootSegments(PAGE_EXTENSIONS))), destination: "/md/twin?p=:p" },
        // The llms.txt family (ora.ai, 2026-11-15; src/lib/llms-txt.ts): the root index stays under 30,000 characters, the
        // full document and the two long sections answer at their own dotted paths. Route handlers under md/ like the twins
        // above — never new root directories, because /guides and /teach-in-vietnam are PAGE paths the proxy rewrites into
        // [lang] (lang-segment.guard.test.ts); these dotted files skip the proxy and land here before any dynamic route.
        { source: "/llms-full.txt", destination: "/md/llms-full" },
        { source: "/guides/llms.txt", destination: "/md/llms-guides" },
        { source: "/teach-in-vietnam/llms.txt", destination: "/md/llms-teach" },
        { source: "/feeds/facebook-catalog.csv", destination: "/api/feeds/facebook-catalog" },
        { source: "/feeds/facebook-rentals.csv", destination: "/api/feeds/facebook-rentals" },
        { source: "/feeds/google-shopping.xml", destination: "/api/feeds/google-shopping" },
        /**
         * ── THE INDEXNOW KEY FILE (SEO wave B, I4) ──────────────────────────────────────────────
         * `/<key>.txt` → /api/indexnow-key?k=<key>, which answers 200 only for the exact key in
         * INDEXNOW_KEY on the marketplace edition and 404s otherwise — so with no key set this entry
         * serves nothing. src/lib/indexnow-key.ts says why the path routes here safely (robots.txt and
         * llms.txt win first, the proxy skips dotted paths, a handle cannot hold a dot).
         */
        INDEXNOW_KEY_REWRITE,
      ],
      /**
       * ⛔ THE 404 MARKDOWN NEGOTIATION MUST BE `fallback` AND NOTHING ELSE IS SAFE.
       *
       * A 404 is by definition an UNKNOWN path, so this one cannot be enumerated the way `/`,
       * `/privacy` and `/terms` are above. `fallback` is the LAST group in the order documented at
       * the head of this function — it is reached only once the filesystem AND the dynamic routes
       * have both failed to match — so a `/:path*` source here provably cannot shadow a real page.
       * Verified against the installed runtime, not the docs:
       * node_modules/next/dist/server/lib/router-utils/resolve-routes.js builds
       * `beforeFiles -> check_fs -> afterFiles -> 'after files check: true' -> fallback`, and the
       * `check: true` step is where dynamic routes resolve.
       *
       * The same wildcard in either other group would be a serious regression, which is why it is
       * spelled out rather than left to be rediscovered: in `beforeFiles` it would answer 404 for
       * `/about` and every other real page whenever the client accepts markdown (and would sit next
       * to the three entries above, one reordering away from eating them); in `afterFiles` it would
       * shadow `[handle]`, `/listings/[slug]` and every other dynamic segment.
       *
       * ⚠️ IT DOES NOT COVER EVERY 404, AND THAT IS INHERENT. A path that MATCHES a route and then
       * calls `notFound()` never reaches this group. Measured on production 2026-08-23:
       * `/nope/xyz/abc` reaches it; `/nope-xyz` (matches `src/app/[lang]/[handle]`) and `/help/nope-topic`
       * (matches `src/app/[lang]/help/[id]`) do not.
       *
       * ⚠️ `acceptsMarkdown()` IS WHAT KEEPS THIS OFF BROWSERS. Without the `has` clause every
       * unmatched path on the site would answer `text/markdown`. Reuse it — do not write a second
       * Accept regex.
       */
      fallback: [
        { source: "/:path*", has: acceptsMarkdown(), destination: "/md/not-found" },
      ],
    };
  },
  // Baseline security headers on every response. CSP is ENFORCING and was TIGHTENED
  // 2026-07-10: Supabase pinned to the exact project host (not *.supabase.co — connect-src
  // is the post-XSS exfiltration brake), Leaflet self-hosted (unpkg dropped), browser Meta
  // Pixel removed (facebook.net/stape/run.app dropped). Remaining external origins: pinned
  // Supabase REST+realtime wss, CARTO tiles, GA/GTM, Cloudflare Turnstile. (Cloudflare Web
  // Analytics removed 2026-10-01 — it beaconed before consent; Vercel Insights went with Vercel.) 'unsafe-inline'/'unsafe-eval' keep Next's inline scripts/styles and the GA
  // bootstrap working. report-to + report-uri stay wired to the /api/csp-report collector
  // so any future violation is still logged, not just blocked.
  async headers() {
    // Branded Google sign-in (src/lib/google-identity.ts) loads Google Identity Services from
    // accounts.google.com. WIDENED ONLY WHEN THE FEATURE IS CONFIGURED: with
    // NEXT_PUBLIC_GOOGLE_CLIENT_ID unset the strings below are empty and this header is
    // byte-identical to what it was before the feature existed — the CSP is the app's main
    // post-XSS exfiltration brake, so it must not grow for a feature that is switched off.
    // ⚠️ Same build-time read as the client bundle: NEXT_PUBLIC_* is inlined by `next build`, so
    // the var has to be in the Secret Manager build env, not only in the Cloud Run runtime env.
    // The four path-scoped sources are Google's documented requirements for GIS — script for the
    // library itself, frame for the One Tap iframe on non-FedCM browsers, connect for its XHRs,
    // style for the stylesheet it injects (our 'unsafe-inline' does NOT cover an external URL).
    // FedCM's own dialog is browser UI and is not subject to CSP.
    const gis = process.env.NEXT_PUBLIC_GOOGLE_CLIENT_ID?.trim()
    const gsiScript = gis ? " https://accounts.google.com/gsi/client" : "";
    const gsiFrame = gis ? " https://accounts.google.com/gsi/" : "";
    const gsiConnect = gis ? " https://accounts.google.com/gsi/" : "";
    const gsiStyle = gis ? " https://accounts.google.com/gsi/style" : "";
    // Microsoft Clarity (src/lib/clarity.ts) — why these hosts and not its pixel: the comment above script-src below.
    const clarityScript = " https://www.clarity.ms https://scripts.clarity.ms";
    const clarityConnect = " https://*.clarity.ms";
    // Google AdSense (src/lib/adsense.ts; owner 2026-11-29) — loaded only after the Advertising "yes" (adsense-slot.tsx), but the
    // CSP is per response, so the hosts are admitted on every page. ⛔ Exact hosts, and ⛔ NEVER www.google.com or a *.google.
    // wildcard in connect-src (csp-consent.test.ts): the tag's ad frames are cross-origin and carry their own CSP.
    const adsenseScript = " https://pagead2.googlesyndication.com https://tpc.googlesyndication.com https://ep1.adtrafficquality.google https://ep2.adtrafficquality.google";
    // www.google.com as a FRAME only (the tag frames it — measured on preview 2026-11-29); never in connect-src.
    const adsenseFrame = " https://googleads.g.doubleclick.net https://tpc.googlesyndication.com https://*.safeframe.googlesyndication.com https://ep2.adtrafficquality.google https://www.google.com";
    const adsenseImg = " https://pagead2.googlesyndication.com https://tpc.googlesyndication.com https://googleads.g.doubleclick.net https://ep1.adtrafficquality.google";
    const adsenseConnect = " https://pagead2.googlesyndication.com https://ep1.adtrafficquality.google https://ep2.adtrafficquality.google";
    // Google's preferred-sources code (src/lib/preferred-source.ts; "Remove ads" beside every ad, owner 2026-11-30/12-01): its
    // script, and the frames it draws on the page (its confirmation toast) — news.google.com, which also hosts its popup. It
    // makes no fetch/XHR of its own (read from publisher.js 1.0.170), so connect-src stays as it is.
    const preferredSource = " https://news.google.com";
    /**
     * ⛔ THE CARD-TOP-UP CHECKOUT IS A CROSSMINT-HOSTED IFRAME, AND WITHOUT THESE TWO HEADERS IT IS
     * A BLANK BOX THAT NOTHING REPORTS. `frame-src` blocks the frame outright; `Permissions-Policy:
     * payment=()` silently disables the `allow="payment"` the frame needs for Apple Pay and Google
     * Pay. Both fail the way this repo has been bitten before — a site-wide `camera=()` once broke
     * our own KYC camera app-wide — so they are set together, next to each other, with the reason.
     *
     * ⛔ SERVICES EDITION ONLY. eno.vn is a licensed sàn TMĐT with no settlement layer: the wallet
     * UI is not compiled into that build at all, so the frame can never render there and naming a
     * payment provider in its headers would advertise a capability it deliberately does not have.
     * ⚠️ BOTH HOSTS, because the adapter's base URL follows the API key's prefix — a staging deploy
     * talks to staging.crossmint.com and would otherwise be blocked in exactly the environment
     * where this gets tested first.
     */
    const xmFrame = EDITION_ENV === "services" ? " https://www.crossmint.com https://staging.crossmint.com" : "";
    const xmPayment = EDITION_ENV === "services" ? ' payment=(self "https://www.crossmint.com" "https://staging.crossmint.com")' : " payment=()";
    /**
     * ⛔ ONE SCRIPT HOST LIST FOR BOTH POLICIES (2026-11-30). The report-only probe below must be the enforced script-src minus
     * 'unsafe-eval' and nothing else; it was a hand copy, so news.google.com (preferredSource) reached only the enforced one and
     * every home view logged a report-only violation for Google's publisher.js — a DevTools Issue, which costs Lighthouse's
     * Best Practices score (100 → 96). A host added here reaches both; src/lib/csp-script-hosts.test.ts holds the shape.
     */
    const scriptHosts = " https://www.googletagmanager.com https://challenges.cloudflare.com" + clarityScript + gsiScript + adsenseScript + preferredSource;
    const cspFor = (extraConnect = "") => [
      "default-src 'self'",
      "base-uri 'self'",
      "object-src 'none'",
      "frame-ancestors 'self'",
      "form-action 'self'",
      // Next.js needs inline + eval without a nonce setup; GTM/Turnstile scripts. Leaflet is
      // SELF-HOSTED (public/vendor/leaflet) and the browser Meta Pixel is REMOVED (server-side
      // CAPI only) — so unpkg.com and the facebook.net/stape/run.app hosts are gone from every
      // directive. (va.vercel-scripts.com dropped with the Vercel→Cloud Run migration.)
      // ⛔ NO META PIXEL HOST, ON EITHER EDITION (2026-10-01) — `connect.facebook.net` (script +
      // connect) and `www.facebook.com` (the pixel's image beacon) are gone. The pixel is not in this
      // repo's code: the browser pixel was removed on 2026-07-10 (~233 KiB, the heaviest third party)
      // and conversions go server-side through lib/meta-capi.ts, consent-gated, which CSP does not
      // touch. The hosts survived only for a Meta Pixel tag in eno.forum's GTM container
      // (GTM-NMN55HBT), PAUSED since 2026-08-26 — and that is exactly why they had to go: eno.forum's
      // container loads for EVERY visitor, before any consent answer (analytics-tags.tsx), and a
      // non-Google tag is not bound by Google's consent signals. So un-pausing that tag — one click in
      // a web console, no deploy, no review — would have put a Meta pixel on the page before consent.
      // Now that click is blocked, and the block shows up in /api/csp-report. Delete the paused tag in
      // GTM; never re-add these hosts unless the pixel itself is gated on consent v2 Advertising.
      // ⚠️ Widening script-src is the part of GTM that actually costs something: CSP is what stops
      // a tag added in a web console from shipping an arbitrary new third party onto the site, so
      // every domain listed here is a permission granted permanently, in a reviewed commit. Add
      // the next vendor only when a tag genuinely needs it.
      // 'wasm-unsafe-eval' is explicit alongside 'unsafe-eval' (which already permits WASM as a
      // superset) so the on-device passport MRZ reader's WebAssembly core (Tesseract, self-hosted,
      // lazy-loaded on /dashboard/account/verify) compiles even if 'unsafe-eval' is ever tightened.
      // It grants ONLY WASM compilation, never JS eval — strictly narrower than what is already here.
      // ⛔ CLOUDFLARE WEB ANALYTICS IS NOT ALLOWED (2026-10-01). When a zone has it on, Cloudflare injects
      // its beacon (static.cloudflareinsights.com script → cloudflareinsights.com) into every page at the
      // edge — it runs on load, BEFORE any consent answer, and nothing in this repo can gate it. So the
      // CSP blocks it on both editions. If a zone still injects it, the block shows up in
      // /api/csp-report: switch Web Analytics off in the Cloudflare dashboard (both zones) rather than
      // re-adding the hosts here, and never re-add them without a consent gate (consent v2, Analytics).
      // MICROSOFT CLARITY (src/lib/clarity.ts — loaded only after an Analytics "yes" given to words that name it): the
      // tag (www.clarity.ms/tag/<id>) and the versioned script it loads (scripts.clarity.ms). Its uploads go to a
      // load-balanced `[a-z].clarity.ms/collect` (Microsoft's CSP page), hence the wildcard in connect-src.
      // ⛔ NOT img-src: the tag's only image is `c.clarity.ms/c.gif`, a third-party cookie sync for Microsoft Advertising
      // that fires whatever the Consent API says. eno sends Clarity `ad_Storage: denied` and runs no Microsoft ads, so
      // the CSP refuses that pixel — expect one `img-src … c.clarity.ms` line per Clarity page view in /api/csp-report.
      // ⚠️ Like www.google-analytics.com, a collect endpoint accepts any project id, so these hosts are an exfiltration
      // path after an XSS; admitted on the same terms as GA's.
      "script-src 'self' 'unsafe-inline' 'unsafe-eval' 'wasm-unsafe-eval'" + scriptHosts,
      "style-src 'self' 'unsafe-inline'" + gsiStyle,
      // Supabase is PINNED to our exact project host (not *.supabase.co): connect-src is the
      // main post-XSS exfiltration brake, and a wildcard would let stolen data POST to any
      // attacker-owned Supabase project. *.googleusercontent.com = Google account avatars
      // (OAuth sign-in) — without it they render as a broken-image icon.
      // ⛔ No `www.facebook.com`: that was the Meta pixel's 1x1 image beacon, and with the pixel gone
      // its only remaining use would be a tag-manager image tag firing before consent (see script-src).
      `img-src 'self' capacitor: data: blob: ${SUPABASE_ORIGIN} https://*.googleusercontent.com https://*.fbcdn.net https://*.basemaps.cartocdn.com https://www.google-analytics.com https://www.googletagmanager.com` + adsenseImg,
      // <video> sources for listing videos: our public bucket + blob: (the wizard's
      // client-side preview object URL). Without this, default-src 'self' blocks playback.
      `media-src 'self' blob: ${SUPABASE_ORIGIN}`,
      "font-src 'self' data:",
      // `capacitor:` (img+connect): the iOS shell's Camera picker returns capacitor://
      // webPaths that the post wizard fetch()es into Files — without the scheme the CSP
      // silently killed every picked photo IN-APP on iOS (Android rides the same-origin
      // /_capacitor_file_/ path, hence 'self' sufficed there). Browsers can't reach the
      // scheme, so the web surface is unchanged.
      // `data:` — the on-device MRZ OCR (tesseract) and OpenCV ship their WASM as an embedded base64
      // data: URL that the loader fetch()es into an ArrayBuffer. Without this, connect-src blocks that
      // fetch; Chrome has a fallback path but iOS Safari does not, so the engine silently fails to init
      // and passport autofill never runs on iPhone. data: is inline (no network egress), so this is safe.
      // GA4 also posts hits to analytics.google.com / region1.analytics.google.com (blocked in the console,
      // 2026-10-17). ⛔ NOT www.google.com or www.google.<country>: those are Google Signals / ga-audiences
      // beacons, switched off at the source instead (analytics-tags.tsx) — eno buys no Google Ads (AdSense, which SHOWS ads, is above), and
      // admitting them would open connect-src to all of www.google.com plus one host per visitor country.
      `connect-src 'self' data: capacitor: ${SUPABASE_ORIGIN} ${SUPABASE_WS} https://www.google-analytics.com https://region1.google-analytics.com https://analytics.google.com https://region1.analytics.google.com https://www.googletagmanager.com` + clarityConnect + gsiConnect + adsenseConnect + extraConnect,
      "frame-src 'self' https://td.doubleclick.net https://challenges.cloudflare.com" + gsiFrame + xmFrame + adsenseFrame + preferredSource,
      "worker-src 'self' blob:",
      "manifest-src 'self'",
      // Where violations are sent: report-to (modern, paired with the Reporting-Endpoints
      // header below) + report-uri (older browsers). Same-origin path → through Cloudflare.
      "report-to csp-endpoint",
      "report-uri /api/csp-report",
    ].join("; ");
    const csp = cspFor();
    /**
     * ⛔ eno CLASSROOM'S 3D AVATAR (2026-10-25) — the ONE extra host family, and only on /classroom pages. MEASURED
     * (Phase 0, 2026-10-26: AvatarKit 1.3.10 loading a public avatar and speaking on the local dev server, every request
     * recorded): `global.spatialwalk.top` (POST /bootstrap), `cdn.spatialwalk.cloud` (the shared body model),
     * `api.<region>.spatius.ai` (the avatar's manifest over https, then the motion WebSocket over wss) and
     * `cdn.spatius.ai` (the avatar's own assets). Tokyo is our region; US-West is the same pair for SPATIUS_REGION=us-west.
     * Under the old policy the bootstrap was refused and every session fell back to voice-only after ~9 s (measured).
     * The browser never talks to the console API (the server mints the token — src/lib/classroom/spatius.ts). Every
     * other directive is the site's own, because a later rule REPLACES the header for the paths it matches.
     * ⛔ NOT `t.spatialwalk.top` — the SDK's OpenTelemetry export (POST /v1/logs, /v1/metrics, /v1/traces), which has no
     * off switch and runs in a CHILD's browser too. Blocked, the avatar still loads, connects and speaks (measured);
     * admitting it is the owner's call (the Spatius email and the legal draft carry the question). Never a wildcard.
     */
    /**
     * ⚡ …and LIVE LISTENING (2026-10-26, owner: "make it instant conversation"): the learner's speech streams from the page
     * to Soniox's real-time socket (src/lib/classroom/soniox.ts, live-stt.ts) — `wss://stt-rt.soniox.com` only (the US
     * project's host; a Japan project gets its own host here once granted). The key it opens with is minted per socket by
     * our server; the page never sees the account key.
     */
    const cspClassroom = cspFor(
      " https://global.spatialwalk.top https://cdn.spatialwalk.cloud https://cdn.spatius.ai" +
      " https://api.ap-northeast.spatius.ai wss://api.ap-northeast.spatius.ai https://api.us-west.spatius.ai wss://api.us-west.spatius.ai" +
      " wss://stt-rt.soniox.com" +
      // The concierge's own face (src/components/concierge/talking-guide.ts): three's GLTFLoader fetch()es the model's
      // embedded textures from blob: URLs it makes itself — without this the guide draws untextured (2026-10-28).
      " blob:",
    );
    /**
     * ⚠️ MEASURING, NOT ENFORCING (security review 2026-10-22, item 24). The enforced script-src above keeps
     * 'unsafe-eval', and nothing records what still needs it. This report-only twin is that script-src minus
     * 'unsafe-eval' and nothing else, so it blocks nothing and reports only an eval() the live site actually runs (a
     * GTM custom-JavaScript variable, a library's `new Function`) — /api/csp-report logs it as `disp=report`. A week
     * of traffic with none is the evidence for dropping 'unsafe-eval' from the enforced policy; a report names what
     * needs it. The stronger fix (per-request nonces + 'strict-dynamic') would make every page render dynamically,
     * which the ISR and the HTML edge cache rule out today — an owner decision, written up in the runbook.
     */
    const cspEvalProbe = [
      "script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'" + scriptHosts,
      "report-to csp-endpoint",
      "report-uri /api/csp-report",
    ].join("; ");
    return [
      {
        source: "/:path*",
        headers: [
          { key: "Strict-Transport-Security", value: "max-age=63072000; includeSubDomains; preload" },
          { key: "X-Content-Type-Options", value: "nosniff" },
          { key: "X-Frame-Options", value: "SAMEORIGIN" },
          { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
          // ⚠️ `camera=(self)`, NOT `camera=()`. `camera=()` blocks the camera for EVERY origin
          // INCLUDING our own, so `getUserMedia({video})` was rejected app-wide and the KYC capture
          // (src/components/marketplace/kyc-capture.tsx) silently fell back to the file picker on every
          // device — the "camera doesn't work for verification" report. `(self)` allows only this
          // origin (third-party iframes still need both this grant AND an `allow="camera"` attribute),
          // and the browser's per-site permission prompt stays the real gate.
          // ⚠️ `microphone=(self)` since in-app calls (2026-10-21, ~/eno-calls-research-2026-10/DESIGN.md):
          // `microphone=()` blocked the mic for our own origin too, so every audio call would have died
          // with NotAllowedError — the same trap `camera=()` once set for KYC. Same rule as the camera:
          // this origin only, and the browser's prompt stays the gate. payment stays as it was.
          { key: "Permissions-Policy", value: "camera=(self), microphone=(self)," + xmPayment },
          { key: "X-DNS-Prefetch-Control", value: "on" },
          // Named endpoint group for the CSP `report-to` directive (Reporting API).
          { key: "Reporting-Endpoints", value: 'csp-endpoint="/api/csp-report"' },
          { key: "Content-Security-Policy", value: csp },
          { key: "Content-Security-Policy-Report-Only", value: cspEvalProbe },
          // Indexing was decoupled from PRELAUNCH (owner, 2026-07-18): the site is
          // indexable while the MoIT test-operation notice still shows. The old
          // sitewide `X-Robots-Tag: noindex, nofollow` prelaunch header is gone;
          // per-page robots metadata (auth/dashboard/admin noindex) is the only
          // robots control now. See src/app/sitemap.xml/route.ts (un-gated the
          // same day).
        ],
      },
      // eno Classroom: the same policy plus the avatar's motion server (cspClassroom above). The last matching rule wins
      // for this header. ⚠️ BOTH SPELLINGS: the public path, and the proxy's /en|/vi rewrite of it (the beforeFiles note
      // above measured rewrites matching only the rewritten form) — the preview's curl decides which one fires.
      ...["/classroom", "/classroom/:path*", "/:lang(en|vi)/classroom", "/:lang(en|vi)/classroom/:path*"].map((source) => ({
        source,
        headers: [{ key: "Content-Security-Policy", value: cspClassroom }],
      })),
      // The voice concierge's window (2026-10-27): the same two host families (its face and its live listening), on its
      // own frame page ONLY — the floating window is a same-origin frame of /concierge, so the marketplace pages under it
      // keep the site policy unchanged (src/components/concierge/concierge-host.tsx says why).
      ...["/concierge", "/:lang(en|vi)/concierge"].map((source) => ({
        source,
        headers: [{ key: "Content-Security-Policy", value: cspClassroom }],
      })),
      /**
       * ── RFC 8288 `Link:` ON THE HOME PAGE (ora's "HTTP Link headers", 2026-11-16) ─────────────────────────────
       * The discovery documents an agent would otherwise have to guess at, in one header: the sitemap, the home page's
       * markdown twin (the same /index.md its <link rel="alternate" type="text/markdown"> names — home-metadata.ts), the
       * llms.txt index, the RFC 9727 API catalog and the OpenAPI description. Relative targets, so each edition names its
       * own host (every one of these paths is served on both). ⚠️ BOTH SPELLINGS, as the classroom rule above: the public
       * `/` and the proxy's `/en`|`/vi` rewrite of it — the preview's curl decides which one fires.
       */
      ...["/", "/:lang(en|vi)"].map((source) => ({
        source,
        headers: [{
          key: "Link",
          value: [
            '</sitemap.xml>; rel="sitemap"; type="application/xml"',
            '</index.md>; rel="alternate"; type="text/markdown"',
            // The Atom feed of the newest listings (src/app/feed.xml, 2026-11-19), the same one the head's alternate names.
            '</feed.xml>; rel="alternate"; type="application/atom+xml"',
            '</llms.txt>; rel="describedby"; type="text/plain"',
            '</.well-known/api-catalog>; rel="api-catalog"; type="application/linkset+json"',
            '</openapi.json>; rel="service-desc"; type="application/vnd.oai.openapi+json"',
          ].join(", "),
        }],
      })),
      /**
       * ── `Vary: Accept` IS DELIBERATELY *NOT* SET ON `/`, `/privacy` AND `/terms` ──────────────
       *
       * These three URLs DO negotiate on Accept (see the ACCEPT_MARKDOWN block and
       * `rewrites().beforeFiles`), so `Vary: Accept` on their HTML is the textbook-correct HTTP.
       * It is still wrong HERE, and the reason is measured, not theoretical.
       *
       * ⛔ THE COMMENT THIS REPLACED SAID "Cloudflare ignores Vary except for Accept-Encoding, so
       * this costs nothing there today". THAT IS FALSE ON THIS ZONE. Read from the Cloudflare API
       * on 2026-08-23, the live cache rule "cache public HTML at edge (home + legal)" — which
       * matches exactly `/`, `/privacy` and `/terms` on both eno.vn and eno.forum — carries:
       *     "vary": { "default": { "action": "normalize" } }
       * Vary handling is explicitly ON. Adding `Accept` would have fragmented the edge cache of the
       * homepage across every distinct Accept string browsers send, which is a cache-hit-rate
       * regression on the one page that is edge-cached at all.
       *
       * ⚠️ AND REMOVING THE HEADER IS NOT ENOUGH BY ITSELF. Without it, a request carrying
       * `Accept: text/markdown` still matches that cache rule and would be served the CACHED HTML
       * from the edge — the rewrite below would never run and negotiation would be silently dead in
       * production while working perfectly in local preview. The rule expression is therefore
       * amended to exclude markdown requests outright:
       *     and not any(http.request.headers["accept"][*] contains "markdown")
       * so they miss the HTML cache, reach the origin, and get the markdown representation.
       * ⚠️ THE SUBSTRING IS `markdown`, NOT `text/markdown`, AND THAT IS DELIBERATE — the matcher
       * above also accepts `text/x-markdown` and `application/markdown`, and a narrower clause left
       * those two matching the cache rule, i.e. negotiation silently dead for them. Verified live on
       * both zones 2026-08-23: all three media types now answer `cf-cache-status: DYNAMIC` while a
       * real Chrome Accept string still answers `HIT`.
       * ⛔ IT CANNOT BE MADE CASE-INSENSITIVE. `lower()` is rejected on a header ARRAY
       * ("cannot perform this operation on type Array"), so an uppercase `Accept: TEXT/MARKDOWN`
       * still matches the cache rule. That is fail-SOFT — such a client may be served cached HTML —
       * and the dangerous direction (markdown cached under `/`) is held by the `no-store` on the
       * markdown response itself, not by this clause. The
       * markdown responses themselves DO set `Vary: Accept` (src/app/md/markdown-response.ts),
       * which is where the acceptmarkdown scanner reads it.
       *
       * ⚠️ IF THIS EVER NEEDS TO BE SITEWIDE-CORRECT INSTEAD: Cloudflare supports a per-header vary
       * override, and it IS available on this Free plan — verified 2026-08-23 by POSTing a
       * disabled probe rule with
       *     vary: { default: {action:"normalize"},
       *             headers: { accept: {action:"normalize", media_types:["text/markdown"]} } }
       * to zone 55e558b6…, which returned success:true (the probe was deleted immediately).
       * ⛔ Do not reach for it without first testing what bucket a request with `Accept: * / *`
       * lands in — curl and most generic HTTP clients send it, and if it normalizes INTO the
       * markdown bucket then a cached HTML response poisons every markdown request. The exclusion
       * above has no such failure mode, which is why it is the one in use.
       */
      {
        /**
         * ── STAMPED PUBLIC ASSETS — ONE YEAR, IMMUTABLE, GATED ON `?v=` ────────────────────────
         *
         * ⛔ MEASURED ON PRODUCTION 2026-08-23 (headless chromium, mobile emulation, 4x CPU
         * throttling). PageSpeed's Cache insight charged 36.38 KiB of same-origin waste
         * (wastedBytes = (1 - cacheHitProbability) x encodedDataLength) to six files that all
         * served ttl=14400: /banners/gmbr-mobile.avif 15111 B of 22222, /banners/vietkite-mobile.avif
         * 12518 of 18409, /mascots/cookie.svg 3510 of 5162, /mascots/search.svg 3052 of 4488,
         * /logo.svg 1482 of 2180, /logo-mark.svg 710 of 1044. Note that the mascots and /logo.svg
         * matched NO rule in this file at all and the origin sent them no Cache-Control whatsoever —
         * and they still came back at exactly four hours.
         *
         * ⚠️ THOSE FOUR HOURS ARE CLOUDFLARE'S ZONE `browser_cache_ttl = 14400`, AND IT IS A FLOOR,
         * NOT A CEILING. It raises any CF-cached response whose origin max-age is below 14400 (or
         * absent) to exactly 14400; a LONGER origin max-age passes through untouched, proven live by
         * `/icons/glyphs-core.svg?v=…` arriving at the browser as `max-age=31536000, immutable`. So
         * a long origin max-age WINS and this is fixable here, in the repo.
         * ⛔ DO NOT "FIX" IT BY FLIPPING THE ZONE TO **Respect Existing Headers**. /logo.svg and
         * /mascots/*.svg match no rule and send nothing, so respecting their (absent) headers takes
         * them from four hours to TTL 0 and makes the audit strictly worse.
         *
         * ⚠️ A YEAR IS ONLY SAFE WITH A CONTENT STAMP IN THE URL, which is why this rule keys off the
         * `v` query being PRESENT rather than off the path alone. The call sites now emit
         * `/banners/vietkite-mobile.avif?v=28a7d8f6` (src/lib/promo-slides.ts),
         * `url(/mascots/wave.svg?v=…)` (src/components/marketplace/mascot.tsx) and
         * `/logo-mark.svg?v=d88a7892` (header/footer/signin/account-panel-body).
         *
         * ⚠️ THE STAMP RIDES IN THE QUERY, NEVER IN THE FILENAME — the same rule scripts/gen-icons.mjs
         * follows, for the same reason. eno.vn edge-caches its HTML (`s-maxage=21600`), so a hashed
         * FILENAME 404s out of already-cached HTML for hours after a deploy; for a mascot, whose
         * artwork is a CSS `mask-image`, a 404 paints nothing at all and the empty state loses its
         * illustration silently. A query is not part of the path, so the file always answers, while a
         * CHANGED query is a different browser cache key — both holes closed at once.
         *
         * ⛔ AND THIS IS A has/missing PAIR RATHER THAN A WIDENED PATH BECAUSE NOT EVERY FILE UNDER
         * THESE PATHS IS STAMPED YET. /logo.svg is painted by globals.css (`.skeleton-photo::before`),
         * plain CSS with no build-time hash hook, so it is deliberately unstamped for now;
         * /vietkite-logo.png is unstamped too. Granting an
         * UNSTAMPED url a year would pin its bytes in every browser that ever fetched it with no way
         * to bust them — a Cloudflare purge cannot reach a browser cache. Gating on `?v=` hands the
         * year to exactly the urls that CAN be invalidated, and anything stamped later inherits it
         * with no edit here.
         */
        source: STAMPABLE_STATIC,
        has: [{ type: "query", key: "v" }],
        headers: [
          { key: "Cache-Control", value: "public, max-age=31536000, immutable" },
        ],
      },
      {
        /**
         * ── THE SAME PATHS, UNSTAMPED ─────────────────────────────────────────────────────────
         * The pre-2026-08-23 treatment, unchanged, and still the right answer for a url with no
         * content stamp to bust it.
         *
         * ⛔ MEASURED ON PRODUCTION 2026-08-14: `/banners/vietkite-mobile.webp` (32 KB),
         * `/banners/vietkite-desktop.webp` (70 KB), `/logo-mark.svg`, `/watermark.svg` and
         * `/vietkite-logo.png` all served `max-age=14400`, and every one came back
         * `cf-cache-status: REVALIDATED` — the edge held a copy and asked the origin about it
         * anyway, ~47 ms each, on files that had not changed in weeks. The banner is the home page's
         * LCP element, so that round-trip sat directly in front of first paint.
         *
         * ⚠️ THE LONG TTL IS `s-maxage` (THE EDGE), NOT `max-age` (THE BROWSER) — AND THE SPLIT IS
         * THE WHOLE POINT. The measured problem was an EDGE-to-ORIGIN round-trip, so the edge is
         * what needs the 30 days; the browser does not, and giving it 30 days would be a liability.
         * Replace `vietkite-logo.png` in place and a month-long browser cache pins the old bytes on
         * every device that ever saw it, with no way to bust it short of renaming the file.
         * `s-maxage` is shared-cache-only, so browsers ignore it and honour the 1 hour instead.
         *
         * ⛔ AND `stale-while-revalidate` DOES NOT SHORTEN A LONG `max-age` — I had this backwards in
         * the first cut of this rule and an external reviewer caught it. SWR extends freshness PAST
         * expiry (RFC 5861); it does not cause revalidation during it. So `max-age=2592000,
         * stale-while-revalidate=86400` does not "converge within a day" — it means no browser
         * revalidates for a month, then serves stale for a day more. The short `max-age` here is what
         * does the converging; SWR only keeps the 1-hour boundary off the critical path.
         *
         * ⚠️ THE 3600 IS BELOW CLOUDFLARE'S 14400 FLOOR, so a real browser holds these for four
         * hours, not one. Recorded so nobody re-measures that as a bug: the fix for a file that
         * matters is to STAMP ITS URL so it falls into the rule above, not to raise this number —
         * raising it re-creates exactly the un-bustable browser cache the paragraph above rejects.
         */
        source: STAMPABLE_STATIC,
        missing: [{ type: "query", key: "v" }],
        headers: [
          { key: "Cache-Control", value: "public, max-age=3600, s-maxage=2592000, stale-while-revalidate=86400" },
        ],
      },
      {
        /**
         * The icon sprite — every glyph on the site is a `<use>` into this one file, so it is on the
         * critical path of every page and is worth caching hard.
         *
         * ⚠️ NOT `immutable`, AND NOT HASHED IN THE URL EITHER, which is the unusual half. The
         * filename is deliberately stable (see scripts/gen-icons.mjs): eno.vn edge-caches its HTML,
         * so a hashed NAME means post-deploy cached HTML points at a file the new image does not
         * contain, and a `<use>` whose target 404s draws NOTHING — the entire site loses its icons
         * until the HTML cache turns over. A stable name cannot 404.
         *
         * ⚠️ `immutable` IS NEVERTHELESS CORRECT, AND THE QUERY STAMP IS WHY. The href every glyph
         * renders is `/icons/glyphs.svg?v=<content-hash>`, so a changed sprite is a changed URL and
         * therefore a different browser cache key — the same guarantee a hashed filename gives,
         * without the 404. Old HTML asking for `?v=<old>` still gets a real file, and gets it from
         * its own cache, which is exactly right: that HTML references the glyph names that sprite
         * contains.
         *
         * ⛔ THE SHORT TTL THIS REPLACED WAS COSTING THE TOP PAGESPEED ITEM. Measured on production
         * 2026-08-14: every JS chunk served `max-age=31536000, immutable` while this one file served
         * `max-age=14400`, and PageSpeed's "Use efficient cache lifetimes" flagged ~163 KiB — the
         * sprite, essentially alone. It is fetched by every page on the site, so a 4-hour TTL meant
         * repeat visitors re-validated the largest single asset in the app several times a day for
         * no reason. One year, immutable, busted by the query.
         *
         * ⚠️ MATCHES BOTH FILES. The sprite is split into `glyphs-core.svg` (39 glyphs, preloaded)
         * and `glyphs-rest.svg` (204, fetched on demand) — see scripts/critical-icons.mjs. They
         * hash INDEPENDENTLY, so editing a deferred glyph does not bust the core file every page
         * preloads, and both need the same immutable treatment.
         */
        source: "/icons/glyphs-:slug.svg",
        headers: [
          { key: "Cache-Control", value: "public, max-age=31536000, immutable" },
        ],
      },
      // ⚠️ THESE FOUR ROUTES WERE INDEXABLE, AND robots.txt SAYS THEY ARE NOT.
      //
      // robots.txt deliberately does NOT Disallow /messages or /saved, and states the reason in
      // its own comment: they "carry meta noindex", and a Disallow would stop crawlers from ever
      // SEEING that noindex. Measured on production 2026-07-27, that premise was false —
      // /messages, /messages/ai, /messages/pending and /saved each returned 200 with ZERO
      // `name="robots"` meta, wearing the homepage's title and description and no canonical.
      // They are CLIENT components, so they cannot export Next `metadata` at all; the intended
      // noindex had nowhere to come from.
      //
      // A header rather than page metadata for two reasons: it works regardless of whether the
      // route can export metadata, and it does not require editing messages/layout.tsx, which
      // carries load-bearing virtual-keyboard invariants that are not worth disturbing for an
      // SEO fix. `follow` is deliberately NOT granted — there is nothing on a private inbox
      // worth crawling onward to.
      {
        source: "/messages/:path*",
        headers: [{ key: "X-Robots-Tag", value: "noindex, nofollow" }],
      },
      { source: "/messages", headers: [{ key: "X-Robots-Tag", value: "noindex, nofollow" }] },
      { source: "/saved", headers: [{ key: "X-Robots-Tag", value: "noindex, nofollow" }] },
    ];
  },
};

const { withAvatarkit } = createRequire(join(__dirname, "next.config.ts"))(
  join(__dirname, "node_modules/@spatius/avatarkit/next.js"),
) as { withAvatarkit: (config: NextConfig) => NextConfig };

export default withAvatarkit(nextConfig);
