import { NextResponse } from 'next/server'
import type { NextRequest } from 'next/server'
import { isTeacherHost, apexOrigin } from '@/lib/teachers/host'
import { isSchoolsHost, schoolsRedirectUrl } from '@/lib/schools/host'
import { classroomRedirectUrl, isClassroomHost } from '@/lib/classroom/host'
import { docsHostRedirectUrl, docsHostServesInPlace, isDocsHost } from '@/lib/docs-host'
import { IS_SERVICES } from '@/lib/edition'
import { storefrontBaseHost, storefrontHandleFromHost, storefrontLabelUrl, strayHost, underscoreHost } from '@/lib/storefront-host'
import { LANG_COOKIE, langVariantFor } from '@/lib/lang-variant'
import { folderOf, pinnedRoute, type RenderLang } from '@/lib/lang-pinned'
import { UCP_ROUTE, isUcpHost, ucpOrigin, ucpRoute } from '@/lib/ucp-host'
import { IOS_APP_UNAVAILABLE } from '@/lib/ios-hide-visa'
import { iosHideKycRefusesApi, iosHideVisaRefusesApi } from '@/lib/ios-hide-visa-api'
import { linkJunkFreePath } from '@/lib/link-junk'
import { sameSecret } from '@/lib/same-secret'
import { categoryRenderPath } from '@/lib/category-pages'
import { BROWSE_PATH, NAMES_BROWSE, servesBrowse } from '@/lib/browse-route'

// Edge-ingress guard. When EDGE_SECRET is set, every /api/* request (except crons,
// which are invoked off-Cloudflare with their own CRON_SECRET bearer) must carry the
// secret header that a Cloudflare Transform Rule injects on the way in. This blocks
// attackers hitting the Vercel origin (*.vercel.app) DIRECTLY — which would otherwise
// let them spoof `cf-connecting-ip` and bypass every IP-keyed rate limit (and drain the
// paid AI/translate/geocode routes).
//
// No-op until EDGE_SECRET is configured, so it's safe to ship before the Cloudflare
// rule + Vercel Deployment Protection are set up. To enable: (1) add a Cloudflare
// Transform Rule that sets request header `x-eno-edge: <secret>` for eno.vn, (2) set
// EDGE_SECRET=<same secret> on Vercel, (3) turn on Vercel Deployment Protection so the
// *.vercel.app origin isn't publicly reachable at all.
// Native-shell Phase 2 · M3: the LOCAL shell (capacitor://localhost on iOS,
// https://localhost on Android) calls /api/* cross-origin with Bearer auth (M2) —
// no cookies, so allow-credentials stays OFF. Only these exact app origins are
// reflected; browsers keep plain same-origin behavior.
const APP_ORIGINS = new Set(['capacitor://localhost', 'https://localhost'])

function withCors(res: NextResponse, origin: string | null): NextResponse {
  if (origin && APP_ORIGINS.has(origin)) {
    res.headers.set('Access-Control-Allow-Origin', origin)
    res.headers.set('Vary', 'Origin')
    // x-eno-acting-account: the account a delayed write was tapped as (src/lib/api/acting-account.ts).
    res.headers.set('Access-Control-Allow-Headers', 'authorization, content-type, x-eno-acting-account')
    res.headers.set('Access-Control-Allow-Methods', 'GET,POST,PATCH,PUT,DELETE,OPTIONS')
    res.headers.set('Access-Control-Max-Age', '86400')
  }
  return res
}

/**
 * ⛔ WRITES MUST COME FROM THE CANONICAL ORIGIN. This lands BEFORE the change it exists to protect
 * — the session cookie is still host-scoped today — and that order is deliberate: the guard is
 * inert while no other host carries a session, and shipping it first means the cookie widening is
 * a one-line change against a boundary that is already proven in production rather than a change
 * that introduces the hole and the fix in the same breath.
 *
 * ⚠️ SO DO NOT READ THIS AS DESCRIBING TODAY'S COOKIE. Owner, 2026-08-30, chose a session that
 * follows a buyer onto a shop's storefront so they stay signed in there. The cost of that choice is
 * precise, and is why this is here: a subdomain is
 * SAME-SITE with the apex, so `SameSite=Lax` stops being a boundary — a page served at
 * `apple.eno.vn` can issue a state-changing request to the app and the browser will attach the
 * visitor's session. Nothing in this codebase used CSRF tokens, because until now same-site was
 * the boundary.
 *
 * So the boundary moves here: a mutating `/api/*` request must present the canonical origin. A
 * storefront is a READ surface — browse, search, view — and every action that writes (save, chat,
 * offer, post) must navigate the visitor to the canonical host, where they arrive already signed in
 * thanks to the very cookie this guards. That keeps the UX the owner asked for and denies a shop
 * the ability to act as its own visitor. (The page's own anonymous beacons — the visit counter,
 * translation, the consent record, gate counts — are the one exception: subdomainSelfWrite.)
 *
 * ⛔ THAT NAVIGATION IS NOT BUILT YET, AND A STOREFRONT CANNOT BE REACHED UNTIL IT IS. Reviewers
 * were right that the sentence above describes an intention rather than code: `<Header>` and
 * `<ListingsExplorer>` render unchanged under a shop's host, so their save/chat/sign-in calls would
 * 403 here. Nothing reaches that state today — there is no wildcard DNS, no nginx vhost, and no
 * shop that passes the verification gate — so the ordering is safe rather than lucky. It is also
 * the reason the cookie must not be widened before those call sites are moved: the two changes are
 * one feature and must not be separated in the other direction.
 * ⚠️ STALE SINCE (AT LATEST) 2026-10-15: storefronts ARE reachable — `luathoangphi.eno.vn` and others serve
 * real visitors. The cookie is still host-scoped, so a shop page carries no session and its save/chat/
 * sign-in calls 403 here as described; the cookie-widening rule above is unchanged.
 * ✅ THE NAVIGATION IS BUILT (sweep, 2026-10-22): on a shop's host every page path but `/` 301s (302 until 2026-11-19) to the same path on the
 * apex (in proxy() below), and a sign-in asked for on a shop's host navigates to the apex's /signin (auth-context
 * openSignIn). The shop's own `/` still renders on its host, signed out; every action from it lands on the apex.
 *
 * ⚠️ ABSENT `Origin` IS ALLOWED, DELIBERATELY. Browsers send it on every mutating fetch, so its
 * absence means a non-browser caller — a cron, a shop's backend on `/api/v1`, Stripe, the Supabase
 * auth hook — and those authenticate with their own credentials (see the exempt list below), not
 * with a cookie a browser attached. Rejecting a missing Origin would break all of them and protect
 * nothing: an attacker who can set arbitrary headers is not the threat model here, a victim's
 * BROWSER is, and a browser cannot be told to omit it.
 *
 * ⚠️ NOT A REPLACEMENT FOR THE EDGE PIN BELOW. That one answers "did this reach us through
 * Cloudflare"; this one answers "which page asked for it". Both are cheap and they fail
 * differently.
 */
const MUTATING = new Set(['POST', 'PUT', 'PATCH', 'DELETE'])

/**
 * The host storefronts hang off. Shared with the server resolver and the URL builder — see
 * `storefrontBaseHost`, which is where the `www` stripping and the reason for it live.
 */
function canonicalHost(): string {
  return storefrontBaseHost(process.env.NEXT_PUBLIC_APP_URL)
}

/**
 * The origins a browser may legitimately be on when it writes.
 *
 * ⛔ APEX **AND** `www`, AND GETTING THIS WRONG WOULD HAVE 403'd SIGN-IN FOR REAL USERS. A reviewer
 * caught it: both Cloudflare zones serve the apex and the `www` host — their cache rules literally
 * match `http.host in {apex www}` — and the services edition's canonical is `https://www.eno.forum`
 * while the marketplace's is the apex. So pinning to the single build-time URL 403s every mutating
 * request from whichever of the pair is not canonical: sign-in, save, message, offer, post. `www`
 * is an infra label here, so it is not rewritten either — it serves the ordinary app, and every
 * write from it would have died.
 */
/**
 * Is this a loopback request writing to itself?
 *
 * ⚠️ THE HOST COMES FROM THE REQUEST, NOT FROM CONFIGURATION, so there is no variable to set wrongly
 * in production. `NODE_ENV` would have been the obvious gate and is the wrong one: `next start`
 * reports `production` in a local preview too, so it cannot tell the two apart.
 */
export function isLoopbackSelfOrigin(req: { headers: Headers; url: string }, origin: string): boolean {
  let originHost: string
  try {
    originHost = new URL(origin).hostname
  } catch {
    return false
  }
  if (!LOOPBACK.has(originHost)) return false

  /**
   * ⛔ THE REQUEST'S OWN HOST MUST BE LOOPBACK TOO, and this is the half that carries the security.
   * Without it, `Origin: http://localhost` sent to production would authorise any write.
   * ⚠️ AND THE TWO NEED NOT BE THE SAME SPELLING. An earlier version also required `selfHost ===
   * originHost`, which mutation-testing showed was dead weight: the check below already refuses a
   * real host, and the only thing the equality added was rejecting a browser on `127.0.0.1` talking
   * to a server that calls itself `localhost` — the same machine, refused for no reason.
   */
  const host = req.headers.get('host') ?? ''
  let selfHost: string
  try {
    selfHost = new URL(`http://${host}`).hostname
  } catch {
    return false
  }
  return LOOPBACK.has(selfHost)
}

/** ⚠️ EXACT hostnames. `localhost.evil.com` is not loopback, and a substring test would say it was. */
const LOOPBACK = new Set(['localhost', '127.0.0.1', '[::1]', '::1'])

function writeOrigins(): Set<string> | null {
  const raw = process.env.NEXT_PUBLIC_APP_URL
  if (!raw) return null
  try {
    const u = new URL(raw)
    const host = u.host.replace(/^www\./, '')
    return new Set([`${u.protocol}//${host}`, `${u.protocol}//www.${host}`])
  } catch {
    return null
  }
}

/**
 * ⛔ A PAGE ON AN eno SUBDOMAIN MAY POST ITS OWN ANONYMOUS BACKGROUND BEACONS TO ITSELF — teacher.<base> and every
 * storefront (2026-10-15; the storefronts that afternoon — owner: "the individual stores visits should count as well …
 * make visitors count universal across all subdomains of the website").
 * Every background POST those pages make goes to their own host, and this guard refused every one. Measured over 7 days
 * (Cloudflare, origin 403) on teacher.eno.vn alone: 3,226 machine-translation calls, 2,301 visitor heartbeats, 107
 * cookie-banner consent records, 12 sign-in-gate counts (and 1,147 CSP reports — see isCspReport). On the storefronts the
 * only heartbeats that EVER got through in 3 days were Meta's crawler (no Origin; zeroed as a bot): a real shop visitor
 * was never counted, never had a consent choice recorded, never got a translation.
 * ⚠️ EXACT PATHS, NOT "SAME-ORIGIN ON THESE HOSTS". These five act as nobody: four never read a session (/api/page-speed,
 * the page-speed totals, joined 2026-10-16 — speed plan item 5), and /api/consent
 * takes its record's actorId ONLY on the apex/www (`isCanonicalEnoHost` in that route) — so a subdomain record is
 * anonymous even after the planned cookie widening that the guard above exists for. src/proxy.test.ts pins that. A
 * blanket rule would admit every FUTURE route without anyone deciding it should be — a new background write from these
 * pages is a 403 until it is named below, which is how this list was found, and the safe failure.
 * ⚠️ POST ONLY, AND THE PAGE'S OWN HOST ONLY: the Origin must be exactly `<scheme>//<this request's Host>`. One shop's page
 * cannot beacon into another shop's host or the apex; infra labels (www, sb, mail…), nested labels, underscore hosts and
 * the other edition's subdomains are never storefronts (`storefrontHandleFromHost`), and `teacher` is reserved. The test
 * is the host's SHAPE (no database here), so a shop that does not exist counts too — it is still our page, showing our
 * 404, read by a real visitor.
 * ⛔ WHOEVER WIDENS THE SESSION COOKIE TO THE SUBDOMAINS must re-prove "acts as nobody" with a request carrying that cookie
 * to each of the five paths on a storefront host. The source scan in src/proxy.test.ts is a tripwire, not a proof.
 */
// '/api/page-visits': the visit count of each page (2026-12-14, src/lib/page-visits) — reads an account only on the apex, to leave eno's own operators out.
// '/api/business-intake': ucp.<base>'s lead form (2026-12-09) — anonymous by design, it never reads a session (src/lib/ucp-host.ts).
export const SUBDOMAIN_SELF_WRITES: ReadonlySet<string> = new Set(['/api/site-stats', '/api/translate', '/api/consent', '/api/signup-prompt', '/api/page-speed', '/api/business-intake', '/api/page-visits'])

function subdomainSelfWrite(req: NextRequest, origin: string): boolean {
  if (req.method !== 'POST' || !SUBDOMAIN_SELF_WRITES.has(req.nextUrl.pathname)) return false
  const host = req.headers.get('host')
  if (!host) return false
  const app = process.env.NEXT_PUBLIC_APP_URL
  if (!isTeacherHost(host, app) && !isUcpHost(host, app) && !storefrontHandleFromHost(host, canonicalHost())) return false
  try {
    const o = new URL(origin)
    // A serialized origin and nothing else — `https://x@apple.eno.vn`, a path or a query parse to the same hostname.
    if (o.origin !== origin) return false
    // ⚠️ DEFAULT PORTS ONLY, ON BOTH SIDES. A browser's Origin carries no default port, but a proxy may forward
    // `apple.eno.vn:443` as the Host — comparing whole hosts would 403 every beacon again, silently. Any other port, in
    // either header, is another origin and is refused.
    const m = /^(.*?)(?::(\d+))?$/.exec(host.toLowerCase())!
    const defaultPort = o.protocol === 'https:' ? '443' : '80'
    if (m[2] !== undefined && m[2] !== defaultPort) return false
    return o.protocol === new URL(app ?? '').protocol && o.port === '' && o.hostname === m[1]
  } catch {
    return false
  }
}

/**
 * ⛔ A CSP REPORT IS NOT A WRITE THIS GUARD PROTECTS — ANY ORIGIN MAY POST ONE (2026-10-15). The browser files the report
 * itself, and the Origin it puts on it is not the page's: on eno.vn ITSELF 626 of 788 reports in 24 h were refused here
 * (only 162 got their 204), and every report from teacher.eno.vn and the storefronts — so the data CSP was meant to be
 * promoted from Report-Only on was mostly thrown away. The route reads no session and writes one rate-limited log line;
 * anyone with curl could already send it one, so refusing a browser's own report protected nothing.
 */
function isCspReport(req: NextRequest): boolean {
  return req.method === 'POST' && req.nextUrl.pathname === '/api/csp-report'
}

function crossOriginWrite(req: NextRequest): boolean {
  if (!MUTATING.has(req.method)) return false
  const origin = req.headers.get('origin')
  if (!origin) return false // non-browser caller — see the note above
  if (APP_ORIGINS.has(origin)) return false // native shell, Bearer-authed, no cookies
  if (isCspReport(req)) return false
  /**
   * ⛔ A LOCAL PREVIEW MAY WRITE TO ITSELF, AND WITHOUT THIS NOTHING CAN BE TESTED LOCALLY AT ALL.
   * `NEXT_PUBLIC_APP_URL` is a real host even in a preview, so a browser on `http://localhost:3101`
   * sends an Origin that is never in the allow-list: every save, every message, every offer 403s.
   * Found while previewing the payout form — the save failed for a reason that had nothing to do
   * with the form.
   *
   * ⚠️ SAME-ORIGIN *AND* LOOPBACK, BOTH REQUIRED, WHICH IS WHY THIS CANNOT REACH PRODUCTION. The
   * Origin must equal the request's OWN origin and that host must be loopback. In production a
   * request arrives through Cloudflare and nginx with a real Host header, so `localhost` is not a
   * value the guard can ever see — this is not a flag anyone can flip, it is a shape that does not
   * occur there.
   * ⛔ AND IT IS NOT A GENERAL SAME-ORIGIN RULE. Allowing same-origin everywhere would re-open the
   * exact hole this guard exists for: a storefront host writing as its own visitor. Loopback only —
   * the one other self-write is a subdomain page's, POSTs to four named anonymous beacons (subdomainSelfWrite).
   */
  if (isLoopbackSelfOrigin(req, origin)) return false
  if (subdomainSelfWrite(req, origin)) return false

  const allowed = writeOrigins()
  if (!allowed) return false // unconfigured build: do not invent a boundary that can lock the app
  return !allowed.has(origin)
}

/**
 * ⛔ EVERY PAGE REQUEST IS REWRITTEN INTO THE HIDDEN `[lang]` SEGMENT — Vietnamese-first HTML.
 * Owner, 2026-09-17: "it should read browser language first then render html". All pages live under
 * `src/app/[lang]/`; the visitor keeps the public URL (`/c/rentals`) while Next renders and ISR-caches
 * `/vi/c/rentals` or `/en/c/rentals`. The variant rule is src/lib/lang-variant.ts.
 * Measured on Next 16.3.1 before building this: usePathname() stays public, Server Actions and route
 * handlers work through the rewrite, and cache keys and `_N_T_` tags carry the variant — so on-demand
 * revalidation must name BOTH variants (src/lib/revalidate-lang.ts).
 * ⚠️ ALL METHODS, NOT ONLY GET: a Server Action posts to the page's own URL, and an unrewritten POST
 * would reach no route at all.
 */
// ⚠️ TWO SEGMENTS, SO THE CATCH-ALL ANSWERS IT. A single segment lands on `[handle]`, whose 404 the
// not-found contract records as the bare shell; `[lang]/[...rest]` renders the full page instead.
const NOT_FOUND_PATH = '/~/not-found'

/**
 * ⛔ A PUBLIC `/en/…` or `/vi/…` IS NOT A SECOND URL FOR THE SAME PAGE. Without this, `/vi/c/rentals`
 * would render — a duplicate of `/c/rentals` for crawlers, and a way to force a variant past the
 * cookie. It 404s in the visitor's own language instead — except a public `/en…`, which 308s to the path without it
 * (EN_PREFIX, 2026-12-08).
 * ⚠️ THE PLACES A VARIANT IS NOT THE VISITOR'S ARE A FIXED-LANGUAGE GUIDE (SEO wave B, V1), decided by the
 * PATH it already has — `/thanh-ly-do-gia-dung-cu-tphcm` renders Vietnamese for everyone — and the `/vi` twin
 * of a path that has one (V3a's pilot, and since 2026-11-19 the phase-1 families: `/vi/c/rentals`,
 * `/vi/c/<cat>/<district>`, `/vi/help…`, `/vi/schools…` — `hasViTwin`). Both live in src/lib/lang-pinned.ts; a
 * `/vi…` it does not pin (an app or form page, a listing, a seller) still 404s here.
 */
const INTERNAL_PREFIX = /^\/(en|vi)(\/|$)/
/** A public `/en` or `/en/…`: redirected to the path without it (proxy(), below). */
const EN_PREFIX = /^\/en(?:\/|$)/
/** A `/vi` or `/vi/…` path — the only shape a pilot twin can have (pinnedRoute decides whether it is live). */
const VI_TWIN_PATH = /^\/vi(?:\/|$)/

/**
 * The site's own files — they describe eno.vn, not a shop (the shop-host branch in proxy()). ⚠️ The same list as the
 * last `config.matcher` entry, which cannot share a constant (Next reads `config` statically); src/proxy.test.ts holds
 * the two together. `.well-known/acme-challenge/` stays: a certificate check must be answered on the host it asks about.
 */
const APEX_FILE = /^\/(?:llms(?:-full)?\.txt|openapi\.json|sitemap\.xml|sitemaps\/.+|schemamap\.xml|schema-feed\.jsonl|feeds\/.+|\.well-known\/(?!acme-challenge\/|apple-app-site-association$|assetlinks\.json$).+|.+\.(?:md|csv))$/

function isApi(pathname: string): boolean {
  return pathname === '/api' || pathname.startsWith('/api/')
}

/**
 * `lang` is the language the page renders in: the negotiated variant, a pinned page's, or a live language folder's
 * (lang-pinned.ts LIVE_FOLDERS — `/ko/c/rentals` renders at `/ko/c/rentals` with `Content-Language: ko`, and the edge Worker
 * keys it by its folder).
 */
function rewriteToLang(req: NextRequest, lang: RenderLang, pathname: string): NextResponse {
  const url = req.nextUrl.clone()
  // A category or district page's `?page=N` renders at its hidden `~p/N` route (src/lib/category-pages.ts); a page past the
  // cap, or a public path naming that segment, is the 404 (null). Any other path comes back as it went in.
  const paged = INTERNAL_PREFIX.test(pathname) || NAMES_BROWSE.test(pathname) ? null : categoryRenderPath(pathname, req.nextUrl.searchParams)
  // A reader's page load of a filtered home link renders with its own results in it (src/lib/browse-route.ts; off unless ENO_BROWSE_SSR=1).
  const target = !IS_SERVICES && servesBrowse(req, pathname, req.nextUrl.searchParams) ? BROWSE_PATH : paged ?? NOT_FOUND_PATH
  url.pathname = `/${lang}${target === '/' ? '' : target}`
  const res = NextResponse.rewrite(url)
  res.headers.set('Content-Language', lang)
  // ⛔ ONE PUBLIC URL, TWO LANGUAGES — SO NO SHARED CACHE MAY STORE IT WITHOUT A LANGUAGE KEY.
  // The Free plan cannot put the language in its own cache key, so without this header the first
  // visitor's language would be served to everyone for hours. It is read only by Cloudflare, so
  // browsers and Next's own ISR cache are untouched. The deploy probe
  // (infra/vn-node/eno-deploy.sh, langcheck) is the end-to-end proof.
  //
  // ⚠️ THIS IS STILL THE DEFAULT, AND IT IS STILL LOAD-BEARING — but since 2026-09-20 a Cloudflare
  // Worker (infra/cloudflare/eno-html-edge-cache.js; routes `/`, `/c/*`, `/privacy*`, `/safety*`,
  // `/sellers/*`, `/terms*` on apex and www of both zones) DOES cache HTML at the edge, deleting this
  // header after supplying the missing key itself: the RESOLVED variant, computed with this app's
  // own rule (src/lib/lang-variant.ts + Next's cookie parsing). It once keyed on the raw inputs and
  // drifted (audit #127); src/lib/edge-worker.test.ts now runs it against the real parser and
  // `langVariantFor`, and it refuses to store a response whose `Content-Language` (set just above)
  // differs from its key. It also passes `private`/`no-store` responses (e.g. /sellers/*) through
  // uncached. Measured effect: homepage TTFB 0.49s → 0.16s.
  // ⛔ SO DO NOT REMOVE THIS HEADER "because the Worker handles it". The Worker covers six route
  // patterns; every other page still relies on this line, and that layering is the safety property.
  res.headers.set('Cloudflare-CDN-Cache-Control', 'no-store')
  /**
   * ⚠️ AND `Vary: Accept-Language, Cookie` IS DELIBERATELY NOT SET HERE — IT DOES NOT SURVIVE.
   * Measured on the production build: Next replaces the response's `Vary` with its own
   * `rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Accept-Encoding`,
   * so a middleware `append` reaches no client. Setting it through next.config's `headers()` instead
   * would overwrite that RSC list, and re-stating Next's internals by hand breaks silently the day it
   * adds one. Cloudflare ignores every `Vary` but `Accept-Encoding` in any case, which is the second,
   * independent reason HTML never cached there before the Worker existed.
   * ⛔ AN EARLIER VERSION OF THIS NOTE CLAIMED THE BOX'S NGINX ALSO PROTECTED US WITH A LANGUAGE-KEYED
   * MICRO-CACHE. It does not: there is no `proxy_cache_path` in the live nginx config (checked
   * 2026-09-20 on the new box), so nginx holds no HTML at all. Harmless — no cache, nothing to mix —
   * but do not rely on a second layer that is not there.
   * A TLS-terminating corporate proxy could still mix languages at one URL; that is the accepted gap.
   */
  return withCors(res, req.headers.get('origin'))
}

export function proxy(req: NextRequest) {
  const origin = req.headers.get('origin')

  /**
   * STOREFRONT HOSTS — `apple.eno.vn` serves `apple`'s catalogue.
   *
   * ⚠️ SHAPE ONLY. This runs on the edge runtime with no database, so it cannot ask whether the
   * shop is verified; it rewrites on the host's SHAPE and the page resolves eligibility (see
   * `storefront.ts`) and 404s if the shop may not have a subdomain today. Splitting it that way is
   * what keeps a Postgres round trip off every request to the apex.
   *
   * ⚠️ ONLY THE ROOT PATH IS REWRITTEN. A listing, a search, an account page all render the
   * ordinary app under the shop's host, which is what makes the storefront feel like a section of
   * eno rather than a copy of it. Rewriting everything would need a shop-scoped variant of every
   * route, and would silently hide the parts a shop does not have.
   */
  // ⛔ THE GUARD RUNS FIRST. The rewrite below used to return before it, so a mutating request to a
  // storefront's ROOT — a Server Action posts to the page's own URL — skipped the origin check
  // entirely. Two reviewers found it independently. Order is the fix: nothing gets to routing
  // without passing here.
  if (crossOriginWrite(req)) {
    return withCors(new NextResponse('Forbidden', { status: 403 }), origin)
  }

  /**
   * ⚠️ APP STORE GATES `ios-hide-visa` (src/lib/ios-hide-visa.ts) AND `ios-hide-kyc` (src/lib/ios-hide-kyc.ts) — THE API
   * BACKSTOPS, one route list each (src/lib/ios-hide-visa-api.ts). Off by default, and then this is two env reads that
   * answer false. With `ios-hide-visa` on, a WRITE from the iOS app to an e-Visa application route is refused here; with
   * `ios-hide-kyc` on, a WRITE to an identity / business-verification route. The screens that make those writes are
   * hidden or replaced in the app, and this is what still holds for a screen someone forgets. Reads, the desk's admin
   * routes, Android and the web pass straight on. (Owner, 2026-10-06: e-Visa in both apps, so only `ios-hide-kyc` is
   * meant to go on.)
   */
  if (iosHideVisaRefusesApi(req.nextUrl.pathname, req.method, req.headers.get('user-agent'))
    || iosHideKycRefusesApi(req.nextUrl.pathname, req.method, req.headers.get('user-agent'))) {
    return withCors(NextResponse.json({ error: IOS_APP_UNAVAILABLE }, { status: 403 }), origin)
  }

  /**
   * ⛔ PUNCTUATION A CHAT APP TOOK INTO A LINK IS NOT PART OF THE ADDRESS (2026-10-21; src/lib/link-junk.ts says why and
   * what). A page GET/HEAD whose path ends in it goes to the same path without it, on the SAME host, query kept:
   * `teacher.eno.vn/,` → `teacher.eno.vn/` (the form — the comma used to 301 to the apex's 404), `eno.vn/teachers/join.`
   * → `/teachers/join`. Before every routing branch, so each one sees the clean path. ⚠️ SAME HOST ON PURPOSE: Next hands
   * a redirect to the request's own host to the browser as a RELATIVE Location (server/web/adapter.js), so the visitor
   * stays on the public host they asked for — behind nginx `req.nextUrl` can carry the internal one, and it never shows.
   */
  if ((req.method === 'GET' || req.method === 'HEAD') && !isApi(req.nextUrl.pathname)) {
    const clean = linkJunkFreePath(req.nextUrl.pathname)
    if (clean !== null) {
      const to = req.nextUrl.clone()
      to.pathname = clean
      const res = NextResponse.redirect(to, 301)
      // ⚠️ PRIVATE AND BOUNDED (review): a 301 with no lifetime is kept by browsers indefinitely, so a route that one day
      // ended in one of these marks could not be reached again by anyone who had met the redirect — a day is the bound.
      // And only the visitor's own browser may keep it: the query is kept whole and may carry anything (a sign-in
      // link's token), so no shared cache stores the Location, and a deploy's tag purge has nothing of it to evict.
      res.headers.set('Cache-Control', 'private, max-age=86400')
      return withCors(res, origin)
    }
  }

  /**
   * ⛔ ON A SHOP'S HOST THE SITE'S OWN FILES ARE THE APEX'S (2026-11-19). Search Console had crawled
   * saigoncribs.eno.vn/llms.txt, /openapi.json, /sitemap.xml … — copies of eno.vn's, served 200 on every shop host. A GET/HEAD
   * for one (APEX_FILE) now 301s to the same path on the apex, concatenated (see the underscore-host note). `config.matcher`
   * brings these paths here only on a host of a shop's SHAPE; any other host — teacher., docs., an unknown label — gets
   * the file exactly as before this entry existed. Underscore hosts keep their own 308, below.
   * ⚠️ NOT what the shop's page renders with: `_next/`, icons, `/webmcp.js`, listing images and `/manifest.webmanifest`
   * (fetched in CORS mode, and eno.vn's carries no Access-Control-Allow-Origin — a redirect would fail it on every shop
   * visit). NOT robots.txt: a crawler reads each host's own, and that one already says `Allow: /` and names eno.vn's sitemap.
   */
  const host = req.headers.get('host')
  // App-link files are not in APEX_FILE: they stay on the shop host (Apple's and Google's fetchers do not follow redirects).
  if (APEX_FILE.test(req.nextUrl.pathname) && !underscoreHost(host, canonicalHost())) {
    const apex = apexOrigin(process.env.NEXT_PUBLIC_APP_URL)
    // ucp.<base> too (2026-12-09): its `/.well-known/ucp`, `/llms.txt` … are eno.vn's, never a copy on the page's own host.
    if (apex && (req.method === 'GET' || req.method === 'HEAD') && (storefrontHandleFromHost(host, canonicalHost()) || isUcpHost(host, process.env.NEXT_PUBLIC_APP_URL))) {
      const res = NextResponse.redirect(`${apex}${req.nextUrl.pathname}${req.nextUrl.search}`, 301)
      res.headers.set('Cache-Control', 'private, no-store')
      return res
    }
    return NextResponse.next()
  }

  /**
   * ⛔ teacher.<base> — THE TEACHER SIGN-UP FORM, AND NOTHING ELSE (2026-09-30). `/` renders the form's
   * first half; every other PAGE path 301s to the apex so the site is never duplicated on this host
   * (Opus plan review: a whole-app mirror splits SEO and puts every page under a second origin).
   * `/api/*` and assets pass through (the matcher already keeps assets off this function). There
   * is no session here — cookies are host-scoped — so the form hands its draft to eno.vn in the
   * URL fragment; nothing on this host writes.
   */
  if (isTeacherHost(req.headers.get('host'), process.env.NEXT_PUBLIC_APP_URL) && !isApi(req.nextUrl.pathname)) {
    const tLang = langVariantFor(req.cookies.get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
    if (req.nextUrl.pathname === '/' && (req.method === 'GET' || req.method === 'HEAD')) {
      return rewriteToLang(req, tLang, '/teachers/join')
    }
    // ⚠️ CONCATENATED, NEVER `new URL(path, base)` — this file's own rule (the underscore-host branch below), which this
    // branch broke until the 2026-10-22 security review (item 25): a path of `//evil.example/x` resolved against a base is
    // a redirect OFF our domain; appended to the origin it is just a path. (Next usually normalises `//` first; the rule
    // must not depend on that.)
    const origin = (apexOrigin(process.env.NEXT_PUBLIC_APP_URL) || req.nextUrl.origin).replace(/\/+$/, '')
    return NextResponse.redirect(`${origin}${req.nextUrl.pathname}${req.nextUrl.search}`, 301)
  }

  /**
   * ⛔ ucp.<base> — "eno for business", ONE PAGE IN EVERY LANGUAGE (owner, 2026-12-09; src/lib/ucp-host.ts). `/` negotiates
   * en|vi like any plain path; `/vi` and `/<folder>` are that language for everyone; `/en` 308s to `/`; every other page path
   * 301s to the apex, concatenated (the teacher host's rule above: never a second copy of the site). A page write is a 405 —
   * the page's one write is POST /api/business-intake, which passes like every `/api/*`. ⚠️ BEFORE the storefront branch:
   * `ucp` is reserved in handle-format.ts and an infra label in storefront-host.ts. MARKETPLACE ONLY (the services edition is
   * not built since 2026-11-26).
   */
  if (!IS_SERVICES && isUcpHost(req.headers.get('host'), process.env.NEXT_PUBLIC_APP_URL) && !isApi(req.nextUrl.pathname)) {
    if (req.method !== 'GET' && req.method !== 'HEAD') return new NextResponse('Method Not Allowed', { status: 405, headers: { allow: 'GET, HEAD' } })
    const r = ucpRoute(req.nextUrl.pathname)
    if ('render' in r) {
      const variant: RenderLang = r.render === 'negotiate'
        ? langVariantFor(req.cookies.get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
        : r.render === 'vi' ? 'vi' : folderOf(r.render)
      return rewriteToLang(req, variant, UCP_ROUTE)
    }
    if ('home' in r) {
      const res = NextResponse.redirect(`${ucpOrigin(process.env.NEXT_PUBLIC_APP_URL) || req.nextUrl.origin}/${req.nextUrl.search}`, 308)
      res.headers.set('Cache-Control', 'public, max-age=86400')
      return res
    }
    const apex = (apexOrigin(process.env.NEXT_PUBLIC_APP_URL) || req.nextUrl.origin).replace(/\/+$/, '')
    return NextResponse.redirect(`${apex}${req.nextUrl.pathname}${req.nextUrl.search}`, 301)
  }

  /**
   * ⛔ schools.<base> — A NAME FOR /schools, NOT A SITE (2026-10-04). Every GET/HEAD page request 302s to
   * the app origin's /schools with the path and query kept (src/lib/schools/host.ts says why it is not a
   * rewrite: the session cookie is host-scoped). Anything else is a 405 — no page here accepts a write.
   * `/api/*` passes through like teacher.<base>; the write guard above already refused a cross-origin
   * write. ⚠️ BEFORE the storefront branch: `schools` is shaped like a shop handle (and is reserved in
   * handle-format.ts so no shop can claim it).
   */
  // MARKETPLACE ONLY, like its footer link and sitemap: schools.<forum> would be a door to the forum's copy.
  if (!IS_SERVICES && isSchoolsHost(req.headers.get('host'), process.env.NEXT_PUBLIC_APP_URL) && !isApi(req.nextUrl.pathname)) {
    if (req.method !== 'GET' && req.method !== 'HEAD') return new NextResponse('Method Not Allowed', { status: 405, headers: { allow: 'GET, HEAD' } })
    const to = schoolsRedirectUrl(process.env.NEXT_PUBLIC_APP_URL, req.nextUrl.pathname, req.nextUrl.search)
    if (to) return NextResponse.redirect(to, 302)
  }

  /**
   * ⛔ classroom.<base> — THE ADDRESS OF eno CLASSROOM, NOT A SITE (owner, 2026-10-25: "new app at classroom.eno.vn"). The
   * schools.<base> pattern: every GET/HEAD page request 302s to the app origin's /classroom with the path and query kept
   * (src/lib/classroom/host.ts says why it is not a rewrite — the session cookie is host-scoped); anything else is a 405.
   * `/api/*` passes through; the write guard above already refused a cross-origin write. MARKETPLACE ONLY: the classroom is
   * eno.vn's — the forum hands its /classroom paths to eno.vn (src/lib/teachers/surface.ts). ⚠️ BEFORE the storefront
   * branch: `classroom` is reserved in handle-format.ts so no shop can claim it.
   */
  if (!IS_SERVICES && isClassroomHost(req.headers.get('host'), process.env.NEXT_PUBLIC_APP_URL) && !isApi(req.nextUrl.pathname)) {
    if (req.method !== 'GET' && req.method !== 'HEAD') return new NextResponse('Method Not Allowed', { status: 405, headers: { allow: 'GET, HEAD' } })
    const to = classroomRedirectUrl(process.env.NEXT_PUBLIC_APP_URL, req.nextUrl.pathname, req.nextUrl.search)
    if (to) return NextResponse.redirect(to, 302)
  }

  /**
   * docs.<base> AND api.<base> — NAMES FOR /developers (2026-11-11; src/lib/docs-host.ts says why). Both served the whole
   * homepage. A GET/HEAD page request 302s to the app origin (`/` → /developers, other paths kept); `/api/*`,
   * `/.well-known/*` and other methods are untouched. ⚠️ BEFORE the storefront branch, like schools./classroom.: `docs` is
   * a reserved handle and `api` an infrastructure label, so neither ever resolves as a shop. Both editions.
   */
  if (
    (req.method === 'GET' || req.method === 'HEAD') &&
    isDocsHost(req.headers.get('host'), process.env.NEXT_PUBLIC_APP_URL) &&
    !docsHostServesInPlace(req.nextUrl.pathname)
  ) {
    const to = docsHostRedirectUrl(process.env.NEXT_PUBLIC_APP_URL, req.nextUrl.pathname, req.nextUrl.search)
    // 302, like schools./classroom.: a browser caches a 301 for good, and api.<base> may yet get a real job.
    if (to) return NextResponse.redirect(to, 302)
  }

  const handle = storefrontHandleFromHost(req.headers.get('host'), canonicalHost())
  // ⚠️ READS ONLY. A rewrite changes which route handles a request, so applying it to a POST would
  // hand a storefront's Server Action to a page that never expects one.
  const lang = isApi(req.nextUrl.pathname) ? null : langVariantFor(req.cookies.get(LANG_COOKIE)?.value, req.headers.get('accept-language'))

  /**
   * ⛔ AN UNDERSCORE HOST IS NEVER THE SITE (SEO wave B, I2b). `sdc_store.eno.vn` served the whole
   * marketplace with 200, `/llms.txt` included, and Search Console had crawled it — a second copy of
   * eno.vn on a name no host may carry (see `underscoreHost`). Owner, 2026-09-28: a storefront's
   * subdomain is its handle without underscores, so that host 308s to `sdcstore.eno.vn` on the SAME
   * zone, path and query kept, every method; any other underscore host is a 404, noindex — what
   * `random-test-xyz.eno.vn` already answers.
   * ⚠️ EVERY PATH, DOTTED ONES TOO: the last `config.matcher` entry sends any underscore host here,
   * because the page matcher skips `/llms.txt`, `/robots.txt` and `/_next/`. That is why this sits
   * before every other branch but the write guard.
   * ⚠️ THE TARGET IS CONCATENATED, NEVER `new URL(path, base)`: a path of `//evil.example/x` resolved
   * against a base is a redirect OFF our domain; appended to the origin it is just a path.
   */
  const underscore = underscoreHost(req.headers.get('host'), canonicalHost())
  if (underscore) {
    if (underscore.label && process.env.NEXT_PUBLIC_APP_URL) {
      const to = `${storefrontLabelUrl(underscore.label, process.env.NEXT_PUBLIC_APP_URL)}${req.nextUrl.pathname}${req.nextUrl.search}`
      return withCors(NextResponse.redirect(to, 308), origin)
    }
    const res = lang ? rewriteToLang(req, lang, NOT_FOUND_PATH) : withCors(new NextResponse('Not Found', { status: 404 }), origin)
    res.headers.set('X-Robots-Tag', 'noindex')
    return res
  }

  if (handle && lang && req.nextUrl.pathname === '/' && (req.method === 'GET' || req.method === 'HEAD')) {
    return rewriteToLang(req, lang, `/s/${handle}`)
  }

  /**
   * ⛔ ONE ADDRESS PER PAGE: A PAGE ASKED OF A HOST THAT IS NO SITE 301s TO THE APEX (2026-12-14, storefront-host.ts strayHost) —
   * `cdn.eno.vn/price/…` answered 200 with eno.vn's page, and Google ranked the copy. Pages only (`lang`): `/api/*`, pictures,
   * `_next/`, robots.txt and every other file answer as before, so anything that loads a file from such a name still does.
   * Concatenated, never `new URL(path, base)` (the underscore-host note above). A day's lifetime, the visitor's browser only:
   * a label may get a real job one day.
   */
  if (!IS_SERVICES && lang && (req.method === 'GET' || req.method === 'HEAD') && strayHost(req.headers.get('host'), canonicalHost())) {
    const apex = (apexOrigin(process.env.NEXT_PUBLIC_APP_URL) || '').replace(/\/+$/, '')
    if (apex) {
      const res = NextResponse.redirect(`${apex}${req.nextUrl.pathname}${req.nextUrl.search}`, 301)
      res.headers.set('Cache-Control', 'private, max-age=86400')
      return res
    }
  }

  /**
   * ⛔ `/s/<handle>` IS THE REWRITE TARGET AND MUST NOT BE REACHABLE AS A URL. A reviewer walked
   * straight to `https://eno.vn/s/apple` and got the storefront: the page's own comment says it is
   * internal and that two public URLs would split the shop's ranking, and nothing enforced it.
   * The rule is that this path is only ever legitimate on the host it belongs to — reaching it any
   * other way, including on the correct host by typing it, is not a storefront visit.
   * ⚠️ REWRITTEN TO A PATH THAT CANNOT EXIST rather than 404'd here, so Next renders the app's own
   * not-found page and a probe cannot tell an internal route from any other miss.
   */
  if (lang && req.nextUrl.pathname.startsWith('/s/')) {
    const asked = req.nextUrl.pathname.slice(3).split('/')[0]
    if (!handle || handle !== asked) return rewriteToLang(req, lang, NOT_FOUND_PATH)
  }
  // Preflights carry no app auth by design — answer them before the edge pin.
  if (req.method === 'OPTIONS' && origin && APP_ORIGINS.has(origin)) {
    return withCors(new NextResponse(null, { status: 204 }), origin)
  }
  /**
   * ⛔ THE EDGE PIN IS `/api/*` ONLY, AND THE MATCHER WIDENING NEARLY TOOK THE HOME PAGE DOWN WITH
   * IT. Everything below was written when `config.matcher` was `'/api/:path*'`, so it never needed
   * to test the pathname — being here meant being an API request. Adding `'/'` and `'/s/:path*'`
   * for the storefront rewrite quietly broke that assumption: a plain `GET /` would fall past the
   * exempt list (every entry of which starts `/api/`) and hit the `x-eno-edge` check, so the day
   * `EDGE_SECRET` is finally set the busiest page in the app would 403 for every visitor. It is
   * unset today, which is the only reason this was a landmine rather than an outage. A reviewer
   * derived it from the matcher change alone.
   * ⚠️ THIS GUARD IS WHY THE MATCHER STAYS EXPLICIT rather than becoming a catch-all with
   * exclusions: every path added there has to be checked against this block.
   */
  if (lang) {
    /**
     * ⛔ A FIXED-LANGUAGE GUIDE RENDERS IN ITS ARTICLE'S LANGUAGE, WHATEVER THE COOKIE OR THE BROWSER SAYS
     * (SEO wave B, V1; list and reasons in src/lib/lang-pinned.ts). Googlebot sends no Accept-Language,
     * so it read every Vietnamese guide as Vietnamese prose inside English chrome.
     * ⚠️ EVERY METHOD, like the rewrite itself: a Server Action posts to the page's own URL, and posting
     * into the other variant would render a page that does not match the one on screen.
     * ⚠️ NOT ON A STOREFRONT HOST: a shop's host serves the ordinary app on every path but `/`, and those
     * paths keep negotiating, as they did — a guide included. (A live `/vi` twin asked of a shop's host is
     * the one exception: it 308s to the apex, below.)
     */
    /**
     * ⛔ AND THE `/vi` PILOT (SEO wave B, V3a; switched on by V5 — `VI_PREFIX_PATHS`, lang-pinned.ts):
     * a piloted plain path renders English for everyone (decision V-a); `/vi` + that path renders
     * Vietnamese, also for everyone, at the plain path's own `vi` ISR entry; `/vi` + a WITHDRAWN path 308s
     * to the plain path, query kept — never a 404 once such a URL may be indexed (rollback V-R). Any
     * other `/vi…` is not pinned and keeps 404ing through INTERNAL_PREFIX below. ⚠️ THE PHASE-1 FAMILIES
     * (2026-11-19, `VI_TWIN_FAMILIES`) differ in one thing: their `/vi…` is pinned to `vi` the same way, but their
     * PLAIN path is not pinned — pinnedRoute returns null and it negotiates like any page. The marketplace only
     * (`VI_PILOT` is empty on eno.forum), and never SERVED on a storefront host — whose live twins 308 to
     * the site's own (next block).
     * ⚠️ NO LANGUAGE REDIRECT ANYWHERE: both 308s are path-based — a retired URL, and a twin asked of a
     * shop's host — never a decision made from the cookie or Accept-Language (plan §5).
     */
    /**
     * ⛔ A STOREFRONT HOST HAS NO `/vi` PILOT OF ITS OWN, SO ITS LIVE `/vi` TWINS 308 TO THE SITE'S. The HTML
     * is ISR and shared by every host, so `<handle>.eno.vn` serves the same chrome as eno.vn — the logo, the
     * Explore tab, the breadcrumbs, the 404 page's search form, A1-LANG's localized links — and a Vietnamese
     * reader there followed their `/vi…` targets into a 404 (this host is never pinned: the shop owns its
     * `/`). Now a GET or HEAD for a twin pinnedRoute would serve on the apex goes to exactly that URL on the
     * canonical apex, path and query kept — concatenated, never `new URL(path, base)` (see the underscore-host
     * note); the path is one of our own list entries. Bounded like the rollback 308 below.
     * ⚠️ A RETIRED twin goes to the apex too (commit-gate review 2026-10-04): the apex answers it with its own
     * rollback 308 to the plain path, so a `/vi…` link still cached on a shop host is never a 404 — the
     * "never a 404 once indexable" promise of rollback V-R, on every host.
     * ⚠️ ONLY a pilot twin (live or retired), and only GET/HEAD: any other `/vi…` keeps its 404
     * (INTERNAL_PREFIX), a write keeps its old route (a Server Action posts to its own URL), and every other
     * path keeps negotiating.
     */
    if (handle && (req.method === 'GET' || req.method === 'HEAD') && VI_TWIN_PATH.test(req.nextUrl.pathname)) {
      const twin = pinnedRoute(req.nextUrl.pathname)
      const apex = apexOrigin(process.env.NEXT_PUBLIC_APP_URL)
      if (twin && apex) {
        const res = NextResponse.redirect(`${apex}${req.nextUrl.pathname}${req.nextUrl.search}`, 308)
        res.headers.set('Cache-Control', 'public, max-age=86400')
        return withCors(res, origin)
      }
    }
    /**
     * ⛔ ON A SHOP'S HOST, ONLY `/` IS THE SHOP — every other page path goes to the apex (sweep, 2026-10-22). The ordinary
     * app used to answer here too, always signed out (the session cookie is host-only), so a visitor who tapped a product
     * on <shop>.eno.vn — the URL Share hands out — landed on <shop>.eno.vn/listings/<id>, where Chat, Save and sign-in
     * cannot work (the write guard above refuses them cross-origin). This is the move the top-of-file note promised and
     * the teacher host already makes: the same path and query on the canonical apex, where the session lives.
     * 301 since 2026-11-19 (it was 302): a crawler keeps a temporary redirect's source on its list and comes back for it,
     * and Search Console held these shop-host copies as "crawled, not indexed". `private, no-store` keeps it reversible —
     * no browser or edge stores it. GET/HEAD only (a Server Action posts to its own URL); `/api/*` never reaches this
     * block; the live `/vi` twins above keep their bounded 308.
     */
    if (handle && (req.method === 'GET' || req.method === 'HEAD') && req.nextUrl.pathname !== '/') {
      const apex = apexOrigin(process.env.NEXT_PUBLIC_APP_URL)
      if (apex) {
        const res = NextResponse.redirect(`${apex}${req.nextUrl.pathname}${req.nextUrl.search}`, 301)
        res.headers.set('Cache-Control', 'private, no-store')
        return withCors(res, origin)
      }
    }
    /**
     * `/en` IS NOT A FOLDER (2026-12-08): a public `/en…` 308s to the same path without it, query kept, instead of the 404
     * INTERNAL_PREFIX gives `/vi…`. It does not force English: the path it lands on picks its language as any page does
     * (only the pinned pages are English for everyone). Still never a second URL for a page — a redirect renders nothing —
     * but an AI agent asked about eno.vn tried `/en` and reported "not found" (the openaeo trial). GET/HEAD only (a Server
     * Action posts to its own URL); bounded like the rollback 308 below, so a cached one never strands a future `/en` page.
     */
    if (!handle && (req.method === 'GET' || req.method === 'HEAD') && EN_PREFIX.test(req.nextUrl.pathname)) {
      const to = `${apexOrigin(process.env.NEXT_PUBLIC_APP_URL) || req.nextUrl.origin}${req.nextUrl.pathname.slice(3) || '/'}${req.nextUrl.search}`
      const res = NextResponse.redirect(to, 308)
      res.headers.set('Cache-Control', 'public, max-age=86400')
      return withCors(res, origin)
    }
    /** `eno.vn/ucp` is the address people guess for ucp.<base>: one home for the page (src/lib/ucp-host.ts). Bounded, like the 308s above. */
    if (!handle && !IS_SERVICES && (req.method === 'GET' || req.method === 'HEAD') && /^\/ucp\/?$/.test(req.nextUrl.pathname)) {
      const to = ucpOrigin(process.env.NEXT_PUBLIC_APP_URL)
      if (to) {
        const res = NextResponse.redirect(`${to}/${req.nextUrl.search}`, 308)
        res.headers.set('Cache-Control', 'public, max-age=86400')
        return withCors(res, origin)
      }
    }
    const pinned = handle ? null : pinnedRoute(req.nextUrl.pathname)
    if (pinned && 'redirect' in pinned) {
      // To the canonical origin (behind nginx `req.nextUrl` can carry the internal host), concatenated —
      // never `new URL(path, base)` (see the underscore-host note). The path is one of our own list entries.
      const to = `${apexOrigin(process.env.NEXT_PUBLIC_APP_URL) || req.nextUrl.origin}${pinned.redirect}${req.nextUrl.search}`
      // A folder page without a translation goes to English for now (lang-pinned.ts FOLDER_MISSING): never kept by a browser.
      const res = NextResponse.redirect(to, pinned.temporary ? 307 : 308)
      // Bounded (review): a 308 with no lifetime is kept by browsers indefinitely, which would strand a
      // path ever piloted again behind its old rollback.
      res.headers.set('Cache-Control', pinned.temporary ? 'private, no-store' : 'public, max-age=86400')
      return withCors(res, origin)
    }
    if (pinned) return rewriteToLang(req, pinned.variant, pinned.internalPath)
    return rewriteToLang(req, lang, req.nextUrl.pathname)
  }
  const secret = process.env.EDGE_SECRET
  if (!secret) return withCors(NextResponse.next(), origin)
  // SERVER-TO-SERVER routes that legitimately hit the origin OFF Cloudflare and carry
  // their OWN auth — they must bypass the edge header or they break the moment EDGE_SECRET
  // is set: crons (CRON_SECRET, Vercel Cron/Cloud Scheduler), the Supabase Send-SMS auth
  // hook (Standard-Webhooks HMAC, called by Supabase Auth → killing it kills phone-OTP
  // signup/login), the product feeds (Basic-Auth, fetched by Google Merchant/Meta), and
  // the partner API `/api/v1/*` — reached server-to-server off Cloudflare by shops' own
  // backends/agents, so it carries its OWN per-key auth (NOT the IP-keyed rate limits the
  // edge pin protects). /api/v1 is LIVE (analytics/listings/media/oauth/shop/webhooks) and
  // every route authenticates via per-key API auth — the edge pin is not its guard.
  const { pathname } = req.nextUrl
  if (
    pathname.startsWith('/api/cron/') ||
    pathname === '/api/auth/send-sms' ||
    pathname.startsWith('/api/feeds/') ||
    pathname.startsWith('/api/v1/') ||
    pathname === '/api/mcp' || // partner MCP server — key-authed like /api/v1, reached by AI clients off-Cloudflare
    pathname === '/api/mcp/chatgpt' || pathname === '/api/mcp/ads' || pathname === '/api/mcp/pilot' || // the same server's other two addresses (route.ts Surface)
    // ⚠️ STRIPE CANNOT SEND `x-eno-edge`, so without this the webhook 403s the moment EDGE_SECRET is
    // set — and the failure is invisible from our side: Stripe retries, gives up, and a PAID visa
    // case never completes its send_for_review handoff. Dormant today only because EDGE_SECRET is
    // unset. Its auth is its own and stronger than the pin: an HMAC over the RAW body
    // (verifyStripeSignature), the same posture as the Supabase send-sms hook above.
    // Services-only in practice — the route is `route.svc.ts`, so it does not exist in the
    // marketplace artifact at all; this list is shared, and naming it here is harmless there.
    pathname === '/api/payments/stripe/webhook' ||
    // The Rust service on this machine. It must NOT carry `x-eno-edge`: these refuse any request that does, or that has any
    // other mark of the public proxy, and want a secret of their own (src/lib/api/internal-caller.ts).
    pathname === '/api/internal/chat' || pathname === '/api/internal/listing-notes' || pathname === '/api/internal/purge' || pathname === '/api/internal/push' || pathname === '/api/internal/session'
  ) {
    return withCors(NextResponse.next(), origin)
  }
  if (!sameSecret(req.headers.get('x-eno-edge'), secret)) {
    return withCors(new NextResponse('Forbidden', { status: 403 }), origin)
  }
  return withCors(NextResponse.next(), origin)
}

/**
 * ⛔ A CATCH-ALL NOW, AND THE EARLIER "ROOT PATH ONLY" RULE WAS REVERSED DELIBERATELY (2026-09-17).
 * This matcher was `['/api/:path*', '/', '/s/:path*']` so the storefront rewrite stayed off the hot
 * path. Server-rendering the visitor's language needs EVERY page request rewritten into `[lang]`, so
 * the cost that comment avoided is now the feature: one cookie read and one header parse per page
 * request. Assets stay off it — `_next/`, and any path with a dot, never reach this function (one ENDING in punctuation
 * does, for the link-junk redirect; so does one of the site's own files asked of a shop's host: the last two entries).
 * ⚠️ THE EDGE PIN BELOW IS STILL `/api/*` ONLY: page requests return from `rewriteToLang` before it.
 */
export const config = {
  matcher: [
    '/api/:path*',
    // Every page path. Excluded: Next internals, the root-level route handlers that live OUTSIDE
    // `[lang]` (md/, app, listing-images, sitemaps/, og/), and anything with a dot — static files, metadata
    // routes, `.well-known`, `*.md`, feeds. A storefront handle cannot contain a dot (HANDLE_RE), so
    // no page path is lost to that rule. `sitemaps/` only serves `.xml` children (already dotted) and
    // is listed so the bare directory path is not rewritten into a `[lang]` page that 404s; the
    // handle is reserved in handle-format.ts for the same reason `listing-images` is. `og/` likewise
    // (the teach guides' share cards, src/app/og/teach-in-vietnam — every one a `.png`); it needs no
    // reserving, because a handle is three characters at least (HANDLE_RE).
    // `ask$` is NLWeb's POST /ask (src/app/ask/route.ts, 2026-11-16), root-level like `app` and reserved as a handle the same way.
    '/((?!_next/|api(?:/|$)|md(?:/|$)|app$|ask/?$|listing-images(?:/|$)|sitemaps(?:/|$)|og(?:/|$)|.*\\.).*)',
    // ⛔ EVERY path on an underscore host (I2b): the entry above skips `/llms.txt` and the other dotted
    // files, and `sdc_store.eno.vn/llms.txt` is the URL Search Console had crawled. Next anchors the
    // value (`^…$`) against the Host header's lowercased hostname, port removed.
    { source: '/:path*', has: [{ type: 'host', value: '.*_.*' }] },
    // ⛔ …and a path that ENDS in punctuation a chat app took into a link (2026-10-21, the link-junk redirect above;
    // src/lib/link-junk.ts). The page entry skips every DOTTED path, so without this `/teachers/join.`, `…join.)`,
    // `…join.,` and `…join.%E2%80%9D` never reached it. The same marks as link-junk.ts's RAW_MARKS and ENCODED_MARKS
    // (spelled out — Next reads `config` statically, so no constant can be shared; a test holds the two together).
    // Next tries the raw path and then the decoded one, and the raw one carries the encodings. No file or route
    // handler of ours ends in one of these, so no asset joins this function. ⚠️ A matcher cannot ask the method, so a
    // WRITE to such a dotted path now comes here too: the redirect leaves it alone and it ends where it did, on a 404
    // (the [lang] not-found instead of Next's) — measured, 0 such writes in the box's logs for 2026-09-21 → 10-21.
    '/((?!_next/).*(?:[,.;:!\'"\\)\\]}>]|%2[127CEce]|%29|%3[ABEabe]|%5[Dd]|%7[Dd]|%[Ee]2%80%(?:9[89CDcd]|[Aa]6)|%[Ee][Ff]%[Bb][Cc]%8[Cc]|%[Ee]3%80%8[12]))',
    // ⛔ …and the site's own files (APEX_FILE, spelled out again) on one label under a two-label zone that is not www — a
    // shop's shape (2026-11-19, the shop-host files branch). Never on the apex or www: there they never reach this function.
    {
      source: '/((?:llms(?:-full)?\\.txt|openapi\\.json|sitemap\\.xml|sitemaps/.+|schemamap\\.xml|schema-feed\\.jsonl|feeds/.+|\\.well-known/(?!acme-challenge/|apple-app-site-association$|assetlinks\\.json$).+|.+\\.(?:md|csv)))',
      has: [{ type: 'host', value: '(?!www\\.)[^.]+\\.[^.]+\\.[^.]+' }],
    },
  ],
}
