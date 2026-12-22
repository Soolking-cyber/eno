/**
 * eno-html-edge-cache — per-LANGUAGE HTML cache at the edge, for both zones.
 *
 * ⛔ THIS FILE IS THE SOURCE OF TRUTH AND IT DID NOT USED TO EXIST. The Worker lived only in
 * Cloudflare, so nothing here could review it, diff it or restore it. The version deployed before
 * 2026-09-22 is kept verbatim beside this one as `.BACKUP-2026-09-22.js`.
 * Deploy with `deploy-worker.sh` beside this file; it is the only supported path and its header
 * carries the traps (a PUT drops unsent bindings; routes are zone-level and survive).
 * ✅ THE DEPLOYED COPY CAN BE READ BACK — through `GET .../scripts/<name>/content/v2` (measured 2026-10-17/18 with the
 * Cloudflare MCP credential: the module, sha256 162bdd02… = git a435a639b). Compare its sha with this file's after every
 * PUT. Measured 2026-09-22, and still true of the other paths:
 *   · the box's `/opt/eno/secrets/cf-token` is purge-scoped — a Workers PUT answers
 *     `No access to the specified resource.`, which reads like a wrong account id and is not;
 *   · the Cloudflare MCP credential CAN PUT but is refused on the plain `GET .../scripts/<name>/content`
 *     with `10405 Method not allowed for this authentication scheme` (`/content/v2` is the one that answers).
 * ONE TOKEN WITH Workers Scripts:Edit + Read, put in `$CF_TOKEN_FILE`, would let `deploy-worker.sh` do both from the box.
 *
 * ⛔ WHY IT EXISTS AT ALL: one public URL serves TWO server-rendered languages (`/` is ~39 KB br in
 * `en` and a different document in `vi`), and the Cloudflare cache cannot key on language. So the
 * app sets `Cloudflare-CDN-Cache-Control: no-store` (src/proxy.ts) and this Worker supplies the
 * missing key itself: the RESOLVED variant, `__k=en` or `__k=vi`.
 *
 * ⛔ IT USED TO KEY ON THE RAW INPUTS, AND THEY DRIFTED (audit #127). The claim was that keying on
 * "the `lang` cookie, else the raw Accept-Language" could not disagree with the origin. It could:
 * this file took the FIRST `lang=` and lowercased it without decoding, while Next's parser takes the
 * LAST duplicate, percent-decodes it and matches case-sensitively. `lang=EN` + `Accept-Language: vi`,
 * `lang=%76%69`, and `lang=en; lang=vi` were each keyed one language and rendered the other — so
 * one request could plant Vietnamese HTML under the key every returning English reader uses.
 * Now two independent guards:
 *   1. variantFor() below is the origin's rule — Next's cookie parsing (last wins, decodeURIComponent,
 *      case kept) + src/lib/lang-variant.ts — and src/lib/edge-worker.test.ts runs THIS file against
 *      Next's real parser and the app's real `langVariantFor` over a matrix, so a copy that drifts
 *      fails the build instead of the cache;
 *   2. nothing is stored unless the origin's own `Content-Language` (set by src/proxy.ts) equals the
 *      key's variant — so even a drift the matrix misses cannot PLANT the wrong language under a key.
 *      ⚠️ It guards storing, not serving: a reader whose headers the Worker misjudges still gets the
 *      copy for the variant it computed. Guard 1 is what keeps that from happening.
 *
 * ROUTES (zone-level, NOT part of this script — `deploy-worker.sh` leaves them alone).
 * ⛔ SINCE 2026-10-17 (speed plan item 10) THE CANONICAL HOSTS CARRY A CATCH-ALL — `eno.vn/*` and `www.eno.forum/*` —
 * plus NO-SCRIPT routes for `/_next/*`, `/api/*`, `/icons/*` and `/listings/*` on the same hosts, and since 2026-12-22 on eno.vn
 * `/partners/*`, `/brand/*`, `/webmcp.js*`, `/logo-mark*`, `/logo.svg*`, `/watermark.svg*`, `/manifest.webmanifest*` (plain files, ~27,000 requests
 * a day; the Free plan allows 100,000 and 12-21 had 101,917) — and every route of this script FAILS OPEN past that limit (more specific, so they
 * win: those requests never invoke the Worker). Cloudflare matches a route against the WHOLE URL, query string
 * included, and only a pattern that ends in `*` can match a query (developers.cloudflare.com/workers/configuration/
 * routing/routes/) — so the home page's own route, `eno.vn/`, never saw `/?fbclid=…`, `/?utm_…`, `/?zarsrc=…`,
 * `/?category=…` or `/?q=…`: every one went to the origin (measured at cacheablePath below). With the catch-all this
 * Worker RECEIVES paths it must not touch, and cacheablePath() is what hands them back untouched.
 * The OTHER host of each zone gets no catch-all, because it is one hop from the canonical one: www.eno.vn has a Single
 * Redirect to the apex at the edge (every path, query kept — next.config.ts redirects() is the same rule at the
 * origin), and the forum apex 308s its pages to www at the origin (that rule keeps api/, _next/, .well-known/, feeds/,
 * listing-images/ and sw.js on the apex on purpose, so it is not copied into a zone rule).
 * The routes from before it — read from the API 2026-10-17, identical on both zones, apex AND www:
 *   /   /c/*   /privacy*   /safety*   /sellers/*   /terms*   (+ /vi and /vi/* on eno.vn, the pilot below)
 * stay in place (more specific than the catch-all, same script) and are exactly what cacheablePath() mirrors.
 * `/sellers/*` is force-dynamic at the origin (`private, no-store`), so it is passed through
 * uncached — see storable(); the others send `s-maxage` and cache.
 * ⚠️ THE `/vi` PILOT (SEO wave B, V4/V5) ADDS `/vi` AND `/vi/*` ON THE eno.vn ZONE ONLY, apex and www,
 * when it is switched on. ⛔ NEVER `/vi*`: that pattern also matches `/vietnam-evisa`. The forum zone
 * needs neither, because its `/vi` answers 404 (eno.forum never pilots).
 *
 * ⛔ STALE-WHILE-REVALIDATE IS THE POINT OF THE 2026-09-22 REVISION. Measured that day:
 *   eno.vn      HIT ×5, TTFB 0.18 s, age 115
 *   eno.forum   BYPASS then HIT, TTFB 2.39 s, age ALWAYS 0
 * The forum's age never accumulates because it has too little traffic to keep an entry warm: with a
 * flat 300 s TTL the entry expires between visitors, and the NEXT visitor — usually the Android app,
 * which loads www.eno.forum — pays a full trans-Pacific origin fetch. That is the 6 s average in the
 * app's network report, and no amount of tuning `s-maxage` fixes it, because the cost is paid by
 * whoever arrives first after expiry.
 *
 * The fix is to stop making that visitor wait: keep entries for SWR_TTL, treat them as fresh for
 * FRESH_TTL, and once past that serve the stale copy IMMEDIATELY while refreshing in the
 * background via `ctx.waitUntil`. A reader after expiry now gets ~0.2 s instead of ~2.4 s, and the
 * refresh lands before the next one arrives.
 * ⚠️ THIS NEEDS THE PAID WORKERS PLAN, which is why it could not ship earlier: `waitUntil` work
 * counts against CPU/duration, and the free tier's 100k req/day also capped how many routes this
 * could cover.
 *
 * ⚠️ TWO DIFFERENT cache-control VALUES, DELIBERATELY. What we STORE must outlive freshness or
 * there is nothing to serve stale (`s-maxage=SWR_TTL`); what we SEND must not let a browser hold a
 * stale document for a day (`max-age=FRESH_TTL`). Setting one header for both is the bug this
 * comment exists to prevent.
 *
 * ⚠️ FRESHNESS IS TRACKED BY OUR OWN STAMP, not by `Age`. The Workers Cache API does not surface a
 * reliable Age for `caches.default`, so the stored response carries `x-eno-stored` (epoch ms) and
 * freshness is computed from it. A missing stamp is treated as stale — fail toward a refresh.
 *
 * ⛔ THE SHARED TIER (speed loop round 3, 2026-12-21; OFF unless the binding EDGE_TIER is exactly "on" — `EDGE_TIER=on
 * infra/cloudflare/deploy-worker.sh`).
 * `caches.default` is ONE DATA CENTRE'S cache: Cloudflare's Cache API never replicates and Tiered Cache never consults it.
 * Measured (rum_daily, 28 days; ~/eno-journals/google-guidelines-audit-2026-12-21/SPEED-ROUND2.md): views served outside Asia
 * were 35–45% of all, only 30% of their Worker-route views found a copy, and a MISS there cost p75 2.44 s against 0.68 s for a
 * stored copy — a guide read once a week from one US data centre never has a copy there, and every deploy's tag purge empties
 * every data centre at once.
 * ⚠️ COST: an empty tier means TWO origin renders for that MISS (the reader's and the tier's fill), once per key per TIER_TTL / 2
 * or deploy; a tier HIT does not save the reader's own origin fetch, which still refreshes this data centre behind it.
 * So on an anonymous document MISS the Worker now asks TWO places AT ONCE and answers with whichever is first and usable:
 *   · the origin, with the reader's own request — exactly what a MISS did before (it is the reader's answer, it fills this
 *     data centre's copy, and it is what the reader waits for when the tier has nothing);
 *   · the zone cache through fetch() — Tiered Cache (Smart topology, on since 2026-09-20) — at the KEY's own URL plus `__t=1`,
 *     with `cf.cacheTtlByStatus` (only a 200 is kept, TIER_TTL) and `cf.cacheTags: [eno-html]`. Its key is that URL, so the
 *     language is in it the same way `__k=` is in this cache's key; a custom `cf.cacheKey` would need Enterprise. The origin
 *     ignores both markers — measured live 2026-12-21 on /, /vi, /c/rentals, /c/rentals/d7, a guide, a /huong-dan guide and
 *     /c/rentals?page=2, with and without `__k=vi&__t=1`: same status, canonical, hreflang, robots, X-Robots-Tag and internal
 *     links, Next's same ISR entry, no marker in any body.
 * A tier copy is served ONLY if Cloudflare says HIT, its Age (when sent) is within TIER_TTL, and storable() passes on it — the
 * tests a copy has to pass to enter this cache, plus its age. Anything else is ignored and the reader gets the origin's answer, so a
 * tier that misses, is slow, holds a refused copy, or misbehaves in a way not foreseen here costs nothing but a subrequest.
 * ⛔ RULES THE TIER KEEPS — each is the rule above it, unchanged:
 *   · language: the tier URL carries the resolved variant (`__k=`), its request carries `lang=<en|vi>` and a matching
 *     Accept-Language (tierHeaders) so the origin renders exactly that variant, and Content-Language is checked on READ;
 *   · signed-in readers, RSC payloads, markdown and the forum zone never touch it (their paths are as before);
 *   · the fill carries no session (refreshHeaders: the `lang` cookie only) and nothing conditional;
 *   · the reader gets forClient()'s headers (max-age=FRESH_TTL; never the tier's Age, Cache-Tag or cf-cache-status);
 *   · the deploy's `eno-html` tag purge reaches it (cacheTags), so a deploy still empties every stored document at once;
 *   · ⛔ FRESHNESS, PLAINLY (gate 2026-12-21): the tier cannot be refreshed or evicted from here — only TIER_TTL or the deploy's
 *     tag purge empties it. So A PAGE CHANGED OR TAKEN DOWN AT THE ORIGIN CAN BE SERVED FROM THE TIER FOR UP TO TIER_TTL (30 min),
 *     TO EVERY READER IN A DATA CENTRE THAT HAS NO COPY OF ITS OWN — a category grid that still shows a removed listing, say.
 *     That is shorter than today's stale-while-revalidate worst case (SWR_TTL, 6 h, one reader per data centre per refresh), and
 *     it is the price of the tier. Each tier keeps a copy TIER_TTL / 2, so even a lower tier that restarted the clock on an
 *     upper tier's copy passes nothing older than TIER_TTL, and the Age test refuses anything older;
 *   · a GONE page (404, 410, a redirect, a 200 that went private — every answer that evicts this cache's copy) also leaves a GONE
 *     MARK here, written BEFORE the copy is deleted, and a data centre holding one never asks the tier again. It shortens the
 *     exposure above; it does not end it: readers who arrive before the origin's answer, or after an origin error, can still be
 *     handed the tier's copy inside TIER_TTL;
 *   · OBSERVABLE: an anonymous MISS with the tier on carries `x-eno-tier` — hit (the tier's copy was served; x-eno-age is there
 *     only if Cloudflare sent Age), miss (the tier had none: its answer came from the origin, or it failed), stale (it had a copy
 *     this Worker refused: too old, a Cloudflare stale status, or not storable), skip (the origin answered before the tier), gone
 *     (a gone mark here: the tier was not asked). To prove the override stores pages, fill `/terms?probe=<n>` from one data
 *     centre and read it from another (the Mac lands on SIN; the box, or a phone on mobile data, on HKG): the second says hit.
 * ⚠️ IT IS FREE AND NEEDS NO SETTING CHANGE (Tiered Cache + Smart topology are on; Free plan). How much it buys depends on
 * where Smart Tiered Cache puts the upper tier for a Tunnel origin, which the Free plan's analytics do not show: next to the
 * tunnel in Asia, a far tier HIT saves the tunnel + box leg (~0.55 s at p75); a regional upper tier saves nearly all of it. Read
 * it in rum_daily family `edge`, state TIER, colo "other" (src/lib/rum/shared.ts).
 * ⚠️ OFF BY DEFAULT, AND ROLLBACK IS STICKY: deploy-worker.sh sends EDGE_TIER=off unless the deploy says `EDGE_TIER=on`, so any
 * plain deploy (or a rollback to an older file) turns the tier off; purge the `eno-html` tag if its copies must go before
 * TIER_TTL. The gone marks and tier URLs are keys an older Worker never reads.
 */

/**
 * ⛔ THE ONLY PATHS THIS WORKER MAY CACHE — ANY OTHER IS HANDED TO THE ORIGIN EXACTLY AS IT CAME (speed plan item 10).
 * Measured 2026-10-17, before the catch-all route (ROUTES above): `/?fbclid=…`, `/?utm_…` and `/?zarsrc=…` answered
 * BYPASS from the origin every time (300–700 ms to the first byte from Vietnam, against 100–150 ms for an edge HIT),
 * and the page-speed totals (rum_daily, 10-16/17) put at most ~15% of real home views on the edge — about half arrived
 * with a query string, a third signed in. The catch-all fixes the first half, and it also sends this Worker every
 * page it never used to see (/dashboard, /messages, /teachers/…), so this allowlist is the safety property: it is the
 * old route list, with each pattern's meaning — `/safety*` is any path that STARTS with `/safety` (`/safety-tips`
 * too), and the home page is `/` with ANY query, which is the point. ⛔ `/vi` exact or `/vi/…`, NEVER a `/vi` prefix:
 * that would take `/vietnam-evisa` (see the pilot note above). Assets, APIs and listing pages never get here at all
 * (no-script routes); RSC payloads on these paths are cached by their `_rsc` (see fetch).
 */
function cacheablePath(p) {
  return (
    folderOfPath(p) !== null ||
    p === "/" ||
    p.startsWith("/c/") ||
    p.startsWith("/privacy") ||
    p.startsWith("/safety") ||
    p.startsWith("/terms") ||
    p.startsWith("/sellers/") ||
    p === "/vi" ||
    p.startsWith("/vi/")
  );
}

/**
 * THE CONTENT PAGES — eno.vn only (owner, 2026-11-19: "go" to edge-caching guides, schools and the about page).
 * Measured that day (rum_daily, 28 days): a view served by a Cloudflare data centre outside Asia waits 2.2 s (p75) for
 * its first byte when the page comes from the box, 0.6 s when it comes from this cache; those far views are 15% of all.
 * Guides, schools and the about page are what Google search sends there, and the ones measured that day say `s-maxage`
 * (/help and the rent index say `private`, so they stay uncached) — storable() decides every answer, as above.
 * · named sections: the RUM `content` set (src/lib/rum/shared.ts) minus the legal pages above and the forum;
 * · a single hyphenated segment = an SEO guide (src/app/[lang]/<slug>), except `vietnam-evisa` (the forum's desk,
 *   never touched on eno.vn) and anything starting `vi-` (the `/vi` rule above: never a prefix).
 * ⛔ eno.vn ONLY — the forum zone (www.eno.forum, Reach since 2026-11-19) keeps the old list.
 * ⛔ NOT listing pages: they never reach this Worker (no-script route), and one listing gets ~1.1 views (2026-09).
 */
const CONTENT_SECTIONS = new Set([
  "guide", "guides", "huong-dan", "help", "legal", "regulations", "prohibited", "trust", "about", "contact",
  "developers", "partners", "returns", "schools", "brands",
  // The model price pages and their hubs (owner, 2026-12-11: "optionals do"): ISR (`s-maxage=3600`), one language per
  // address (PINNED_SECTIONS below). Their listing cards can trail a takedown by the SWR window, as a guide's shelf does.
  "gia", "price",
  // The teaching guides and the calculators (2026-12-14): both ISR (`s-maxage=3600`). The /teach-in-vietnam hub was already kept
  // (one hyphenated segment), its guides were not: about 200 phone views of them in 8 days each waited for the box.
  "teach-in-vietnam", "tools",
]);

function contentPath(host, p) {
  if (!PINNED_HOSTS.includes(host.replace(/\.$/, ""))) return false;
  const seg = p.split("/");
  if (CONTENT_SECTIONS.has(seg[1])) return true;
  return seg.length === 2 && seg[1].includes("-") && seg[1] !== "vietnam-evisa" && !seg[1].startsWith("vi-");
}

/**
 * ⛔ CLICK IDS AND CAMPAIGN TAGS DESCRIBE THE VISIT, NOT THE DOCUMENT, SO THE KEY DROPS THEM (speed plan item 10).
 * Every Facebook click carries a fresh `fbclid`, every Zalo share `zarsrc`/`gidzl`, every campaign `utm_*` — and the
 * key held the whole query string, so each of those first visits was a MISS (measured 2026-10-17: `/c/rentals?fbclid=…`
 * MISS on every request). Nothing at the origin reads them for a page this Worker may store: that page is ISR, which
 * cannot read its query at all, and the readers are in the browser (src/lib/attribution.ts and src/lib/reco-signals.ts
 * read `location.search`). ONLY THE KEY changes: the request reaches the origin exactly as it came, and the reader's
 * address bar keeps every parameter. Exact names (any case) plus the `utm_` prefix; a name not on the list stays in the
 * key — an unknown parameter is assumed to change the page.
 */
const TRACKING_PARAMS = new Set([
  "fbclid", "fb_action_ids", "fb_action_types", "fb_source", "fb_ref", // Meta
  "gclid", "gbraid", "wbraid", "dclid", "srsltid", "_gl", "_ga", // Google: ads, Merchant listings, cross-domain linker
  "msclkid", "ttclid", "twclid", "li_fat_id", "rdt_cid", "yclid", // Microsoft, TikTok, X, LinkedIn, Reddit, Yandex
  "igshid", "igsh", // Instagram shares
  "zarsrc", "gidzl", // Zalo shares
  "mc_cid", "mc_eid", // Mailchimp
]);

/**
 * The query the KEY carries: the reader's, minus tracking, in the reader's order. Serialised through URLSearchParams
 * whenever there is a query, so `?q=a%20b` and `?q=a+b&fbclid=x` (the same parameters to Next, which parses the query
 * the same way) share one entry; the serialisation is one-to-one, so two queries the origin reads differently never do.
 */
function keySearch(url) {
  if (!url.search) return "";
  const params = new URLSearchParams(url.search);
  for (const name of [...new Set(params.keys())]) {
    const n = name.toLowerCase();
    if (n.startsWith("utm_") || TRACKING_PARAMS.has(n)) params.delete(name);
  }
  const s = params.toString();
  return s ? "?" + s : "";
}
/**
 * Serve from cache without revalidating for this long (seconds). Matches the app's ISR window. ⛔ It is also the OLDEST
 * an RSC payload is ever served: payloads are never served stale (see fetch), so an in-app tap shows what a hard load
 * of the page would — the bound the takedown and hide code counts on ("within the edge cache's five minutes").
 */
const FRESH_TTL = 300;
/**
 * Keep an entry this long so there is something to serve stale from (seconds).
 * ⚠️ THIS IS THE WORST-CASE AGE OF ANYTHING THE EDGE CAN SERVE, so it is a risk budget, not a
 * performance dial. It was 86400 for one day and a reviewer was right that turning a 5-minute
 * worst case into a 24-hour one is a real change. A document that outlives a deploy references the
 * old build's `/_next/static` chunks; since 2026-10-16 nginx keeps every recent build's files on disk
 * (infra/vn-node/eno-static-sync.sh, ≥30 days), so such a page still hydrates — but it is still the
 * OLD page. `eno-deploy.sh` evicts every stored document at once by purging HTML_TAG (purge-by-URL
 * cannot match a `__k=` key; tag, host and everything purges do reach Cache API entries); six hours is
 * the backstop for when that purge is skipped or fails.
 */
const SWR_TTL = 21600;

/**
 * ⛔ EVERY STORED DOCUMENT — AND RSC PAYLOAD — CARRIES THIS Cache-Tag, AND THE DEPLOY PURGES IT (speed plan item 2,
 * 2026-10-16). It replaced purge_everything, which also evicted every content-hashed chunk, font and
 * image variant several times a day. Cloudflare strips an ORIGIN's Cache-Tag before a Worker sees the
 * response, so this file must set its own; `cache.put()` honours it. Stripped again before a reader
 * sees the response (forClient). Renaming it breaks the deploy's purge — grep eno-deploy.sh first.
 */
const HTML_TAG = "eno-html";

/**
 * THE SHARED TIER (see the header). TIER_TTL is the OLDEST tier copy ever served (gate 2026-12-21: 30 min, against SWR_TTL's
 * 6 h for today's stale copy). Each tier keeps a copy HALF of it, so a lower tier that kept an upper tier's copy for its own
 * full time still serves nothing older. Only a 200 is kept; a negative TTL tells Cloudflare not to cache at all
 * (developers.cloudflare.com/workers/runtime-apis/request, cacheTtlByStatus). The TTL OVERRIDES the origin's headers,
 * `Cloudflare-CDN-Cache-Control: no-store` included — which is why nothing is SERVED from the tier without passing storable()
 * on read: a 200 the origin keeps private may sit in the tier, unused, until it expires.
 */
const TIER_TTL = 1800;
const TIER_CF = {
  cacheEverything: true,
  cacheTtlByStatus: { "200": TIER_TTL / 2, "201-299": -1, "300-399": -1, "400-499": -1, "500-599": -1 },
  cacheTags: [HTML_TAG],
};

/** The tier's URL for a document key: never a key of this cache (a key ends in `__k=…` or `__r=1`), never a gone mark. */
function tierUrlFor(key) {
  return key.url + "&__t=1";
}

/** This data centre's GONE MARK for a document key — Cache API only, never fetched, never read by an older Worker. */
function goneKeyFor(key) {
  return new Request(key.url + "&__g=1", { method: "GET" });
}

/**
 * A gone mark: nothing but its age, kept exactly as long as a tier copy can still be served (TIER_TTL — the Age test refuses
 * anything older), and purged with every stored document. Longer would only keep a page that came back away from the tier.
 */
function goneMark(now) {
  return new Response(null, {
    headers: { "cache-control": `public, s-maxage=${TIER_TTL}`, "cache-tag": HTML_TAG, "x-eno-stored": String(now) },
  });
}

/**
 * The tier's request headers: the refresh's (no session, nothing conditional, no router headers) with the language inputs
 * PINNED to the variant, so the origin's answer is a function of the path and the variant alone — the tier's key holds
 * nothing else. `lang=vi` renders Vietnamese and `lang=en` English on a negotiating path (src/lib/lang-variant.ts: a supported
 * cookie wins); a pinned path or a live folder renders its own language whatever the cookie (src/lib/lang-pinned.ts).
 */
function tierHeaders(request, variant) {
  const h = refreshHeaders(request);
  const lang = variant === "vi" ? "vi" : "en";
  h.set("cookie", "lang=" + lang);
  h.set("accept-language", lang);
  return h;
}

/**
 * What the tier's answer is (`x-eno-tier`, see the header): "hit" may be SERVED — a cache HIT, inside TIER_TTL by its Age (when
 * it has one), storable for the key; "stale" is a copy refused (too old, a Cloudflare stale status, or not storable); "miss" is
 * no copy (the answer came from the origin).
 */
function tierVerdict(res, variant) {
  const status = (res.headers.get("cf-cache-status") || "").toUpperCase();
  if (status === "STALE" || status === "UPDATING") return "stale";
  if (status !== "HIT") return "miss";
  const age = res.headers.get("age");
  if (age !== null && !(/^\d+$/.test(age.trim()) && Number(age) <= TIER_TTL)) return "stale";
  return storable(res, variant, false) ? "hit" : "stale";
}

/**
 * Ask the tier. Resolves to `{ res, state }` — `res` a servable Response only when state is "hit" — and never rejects. A tier
 * MISS went on to the origin and is FILLING the tier as its body streams, so it is read to the end behind the reader; any other
 * unusable answer is cancelled.
 */
function tierLookup(request, key, variant, ctx) {
  return (async () => {
    let res;
    try {
      res = await fetch(new Request(tierUrlFor(key), { method: "GET", headers: tierHeaders(request, variant), redirect: "manual" }), { cf: TIER_CF });
    } catch {
      return { res: null, state: "miss" };
    }
    const state = tierVerdict(res, variant);
    if (state === "hit") return { res, state };
    ctx.waitUntil((state === "miss" && res.body ? res.arrayBuffer() : Promise.resolve(res.body && res.body.cancel())).catch(() => {}));
    return { res: null, state };
  })();
}

/** Mirror of src/lib/i18n/langs.ts LANGS — the drift test fails if they differ. */
const LANGS = ["en", "vi", "zh-Hans", "zh-Hant", "ko", "ja", "ru", "km", "ms", "th", "fr", "hi", "fil", "id", "lo", "de", "pl", "ta", "es", "my", "tr", "ar", "he"];

/**
 * ⛔ THE `/vi` PILOT'S PLAIN PATHS, PINNED TO `en` (SEO wave B, V4; decision V-a). Mirror of
 * src/lib/lang-pinned.ts `VI_PREFIX_PATHS` — src/lib/edge-worker.test.ts fails if the two differ.
 * On a piloted path the ORIGIN renders English for everyone (its plain URL is always English, and
 * `/vi` + the path is the Vietnamese twin), so the key must be `en` whatever the visitor's cookie
 * or Accept-Language says. Keyed by variantFor() instead, a Vietnamese browser would key `vi`, the
 * origin would answer `content-language: en`, storable() would refuse it, and every Vietnamese
 * visitor to `/` would pay an uncached origin fetch — correct, only slow. Filled by V5 (switch-on).
 * ⚠️ eno.vn ONLY: the forum never pilots, and a storefront host (`apple.eno.vn`) is not routed here.
 */
const PINNED_EN_PATHS = ["/", "/c/furniture-appliances"];

/**
 * ⛔ THE SECTIONS THE ORIGIN PINS BY ADDRESS (2026-12-11). Mirror of the address rules in src/lib/lang-pinned.ts
 * pinnedRoute: the guide library `/guides…` renders English and `/huong-dan…` Vietnamese, a model price page `/price…`
 * English and `/gia…` Vietnamese — for EVERY visitor. Keyed by variantFor() instead, a visitor whose headers negotiate
 * the other language keys that variant, the origin answers in the pinned one, storable() refuses — and that visitor
 * pays an uncached origin fetch every time. Measured 2026-12-11: every Googlebot fetch of /huong-dan/… was DYNAMIC
 * (Googlebot sends no Accept-Language, so it negotiates `en`). edge-worker.test.ts runs these against the app's own
 * pinnedRoute for every cookie × Accept-Language, and fails if the two disagree on any path it tries.
 * ⚠️ eno.vn ONLY, like PINNED_EN_PATHS: the proxy never pins a storefront host, and the forum zone is not eno.vn.
 * ⚠️ NOT the per-guide list (lang-pinned.ts FIXED_LANG): those single-segment guides keep negotiating here — correct,
 * only uncached for the other language's visitors, as before.
 */
const PIN_SEG = "[a-z0-9]+(?:-[a-z0-9]+)*";
const PINNED_SECTIONS = [
  [new RegExp(`^/guides(?:/${PIN_SEG})?$`), "en"],
  [new RegExp(`^/huong-dan(?:/${PIN_SEG})?$`), "vi"],
  [new RegExp(`^/gia(?:/${PIN_SEG})?$`), "vi"],
  [new RegExp(`^/price(?:/${PIN_SEG})?$`), "en"],
];

/**
 * ⛔ THE LIVE LANGUAGE FOLDERS (2026-12-02). Mirror of src/lib/lang-pinned.ts LIVE_FOLDERS, lower case — edge-worker.test.ts
 * fails if they differ. `/ko` and `/ko/…` render Korean for everyone at the origin (a path without a Korean copy 404s there
 * and is never stored), so the key is the folder whatever the visitor's cookie says. ⚠️ DEPLOY THIS WORKER BEFORE THE APP
 * that lists a new folder: an older Worker passes `/ko/…` through uncached (correct, only slower). Exact `/ko` or `/ko/…`,
 * never a `/ko` prefix (`/kopi-…`).
 */
const FOLDERS = ["ru", "ko", "fr", "zh-hans", "zh-hant", "ja", "km", "ms", "th", "hi", "fil", "id", "lo", "de", "pl", "ta", "es", "my", "tr", "ar", "he"];

/** The live folder a path is in, or null. */
function folderOfPath(p) {
  for (const f of FOLDERS) if (p === "/" + f || p.startsWith("/" + f + "/")) return f;
  return null;
}
const PINNED_HOSTS = ["eno.vn", "www.eno.vn"];

/** Next's cookie parser, byte for byte (next/dist/compiled/@edge-runtime/cookies parseCookie):
 *  split on `; *`, decodeURIComponent each value, the LAST duplicate wins, case is kept. */
function cookieValue(header, name) {
  let found = null;
  for (const pair of (header || "").split(/; */)) {
    if (!pair) continue;
    const at = pair.indexOf("=");
    if (at === -1) { if (pair === name) found = "true"; continue; }
    if (pair.slice(0, at) !== name) continue;
    try { found = decodeURIComponent(pair.slice(at + 1)); } catch { /* Next skips undecodable pairs */ }
  }
  return found;
}

/** src/lib/lang-variant.ts matchSupportedLanguage / acceptLanguageOrder / langVariantFor, verbatim. */
// Only "is it vi" reaches the key, so this needs the app's MATCH/NO-MATCH, not its exact code: any Chinese (or Cantonese)
// tag is a live language, and the old tags tl/iw/in are fil/he/id (src/lib/i18n/langs.ts LANG_TAG_TABLE).
const PRIMARY_ALIAS = { tl: "fil", iw: "he", in: "id" };
function matchSupported(raw) {
  const lc = raw.trim().toLowerCase().split("_").join("-");
  if (!lc) return null;
  const primary = lc.split("-")[0];
  if (primary === "zh" || primary === "yue") return "zh-Hans";
  const code = Object.prototype.hasOwnProperty.call(PRIMARY_ALIAS, primary) ? PRIMARY_ALIAS[primary] : primary;
  return LANGS.includes(code) ? code : null;
}
function acceptOrder(header) {
  if (!header) return [];
  return header
    .split(",")
    .map((part, i) => {
      const [tag, ...params] = part.trim().split(";");
      const q = params.map((p) => p.trim()).find((p) => p.startsWith("q="));
      const qv = q ? Number(q.slice(2)) : 1;
      return { tag: tag.trim(), q: Number.isFinite(qv) ? qv : 0, i };
    })
    .filter((x) => x.tag && x.tag !== "*" && x.q > 0)
    .sort((a, b) => b.q - a.q || a.i - b.i)
    .map((x) => x.tag);
}
function variantFor(request) {
  const cookie = cookieValue(request.headers.get("cookie"), "lang");
  if (cookie && LANGS.includes(cookie)) return cookie === "vi" ? "vi" : "en";
  for (const tag of acceptOrder(request.headers.get("accept-language"))) {
    const hit = matchSupported(tag);
    if (hit) return hit === "vi" ? "vi" : "en";
  }
  return "en";
}

/**
 * The variant the ORIGIN renders for this request: `/vi…` is Vietnamese for everyone (a `/vi` path
 * the pilot does not serve 404s at the origin and is never stored), a piloted plain path on eno.vn is
 * English for everyone, and every other path negotiates (src/lib/lang-pinned.ts pinnedRoute).
 */
function variantOf(url, request) {
  // A live language folder is its language for everyone; the origin answers `Content-Language: <folder>` (lower case).
  const folder = folderOfPath(url.pathname);
  if (folder) return folder;
  if (/^\/vi(\/|$)/.test(url.pathname)) return "vi";
  // A fully-qualified `eno.vn.` is the same site (review): without the strip its pinned path would key
  // by the visitor, the origin would answer `en`, and storable() would refuse every such response.
  if (PINNED_HOSTS.includes(url.hostname.replace(/\.$/, ""))) {
    if (PINNED_EN_PATHS.includes(url.pathname)) return "en";
    for (const [re, lang] of PINNED_SECTIONS) if (re.test(url.pathname)) return lang;
  }
  return variantFor(request);
}

/**
 * Does the ORIGIN allow a shared cache to hold this document? If not, a copy we already hold is wrong
 * too — the refresh evicts it.
 *   · 200 text/html — nothing else is a document;
 *   · the origin OPTS IN: `s-maxage` > 0, and no `private` / `no-store` / `no-cache`. A force-dynamic
 *     page (/sellers/*: profile edits, the enforcement caution line) was being stored anyway and
 *     served for up to SWR_TTL, out of reach of revalidatePublicPath (audit #402). Every other routed
 *     page sends `s-maxage` (measured on both zones, 2026-09-23), so requiring it costs nothing and
 *     means a page can only enter the edge cache because the origin said so.
 */
function originShareable(res, rsc) {
  const ct = res.headers.get("content-type") || "";
  const cc = res.headers.get("cache-control") || "";
  return (
    res.status === 200 &&
    // A document must be HTML and an RSC payload must be one — never the other under the other's key.
    ct.includes(rsc ? "text/x-component" : "text/html") &&
    /\bs-maxage=[1-9]/i.test(cc) &&
    !/\b(private|no-store|no-cache)\b/i.test(cc)
  );
}

/**
 * …and may THIS response be the copy stored under `variant`? Two more conditions, and neither is a
 * reason to EVICT — both describe the request, not the document, and evicting on them would hand any
 * visitor a lever to empty the entry for everyone:
 *   · `Content-Language` equals the key's variant — guard 2 above. A mismatch means this visitor's
 *     headers resolve differently here than at the origin; the copy we hold was checked against its
 *     key when it was stored, so it stays. src/proxy.test.ts pins that the origin sends exactly
 *     `en` / `vi`; the live origin was measured doing exactly that on every route, both zones.
 *   · no `Set-Cookie` — a response that sets a cookie was rendered for ONE visitor (a sign-in
 *     landing, say): stripping the header on store kept the cookie out of the shared entry but not
 *     whatever the document said about that visitor. No routed page sets one today (24 origin
 *     responses, both zones, both variants, 2026-09-23; src/proxy.test.ts pins the proxy side).
 */
function storable(res, variant, rsc) {
  return (
    originShareable(res, rsc) &&
    (res.headers.get("content-language") || "").toLowerCase() === variant &&
    !res.headers.has("set-cookie")
  );
}

/**
 * Does this origin answer say the DOCUMENT is gone, moved or no longer shareable — so a copy of it must stop being served?
 *   · 404 / 410;
 *   · a redirect — but 304 is "unchanged", not "moved", never a reason to drop the copy we hold;
 *   · a 200 the origin no longer lets a shared cache hold (the page went force-dynamic): keeping the old copy would go on
 *     serving what originShareable() just refused. A 200 refused only for its language or its Set-Cookie is NOT here (see
 *     storable()): those describe the request, not the document.
 * Never 5xx or another 4xx — see the refresh in handle().
 */
function evicts(res, rsc) {
  return (
    res.status === 404 || res.status === 410 ||
    (res.status >= 300 && res.status < 400 && res.status !== 304) ||
    (res.status === 200 && !originShareable(res, rsc))
  );
}

/**
 * Headers for the background refresh.
 * ⛔ THE READER'S CONDITIONAL HEADERS MUST NOT GO WITH IT. Forwarding `request.headers` wholesale
 * carries `If-None-Match` / `If-Modified-Since`, the origin answers 304, the refresh stores
 * nothing because 304 is not 200 — and the entry stays stale until SWR_TTL runs out, refusing to
 * update however many people ask for it. Both reviewers caught this independently.
 * ⚠️ What the refresh DOES need is whatever `variantFor` reads, or it would fetch the wrong
 * language — and storable() would then refuse it, so the entry would just go on ageing. Accept-Language and the
 * `lang` cookie carry that — and ⛔ ONLY the `lang` cookie goes (speed plan item 10, 2026-10-17): a signed-in reader
 * now reads shared copies too, so a refresh behind one must never carry a session to the origin. The document is the
 * same without it (ISR cannot read cookies — measured, below); the session belongs to the reader's own requests.
 * Measured 2026-10-17: a cookie-less request to /, /c/rentals, /privacy and /vi gets no Set-Cookie, so a refresh stays
 * storable.
 * ⛔ ONLY A DOCUMENT IS EVER REFRESHED (RSC payloads are never served stale — see fetch), so the ROUTER HEADERS go too
 * (review, 2026-10-18): a reader who sent them with a page request would have the origin answer the refresh with a
 * payload, and the eviction in fetch would read "no longer HTML" and empty the entry for everyone.
 */
function refreshHeaders(request) {
  const h = new Headers(request.headers);
  h.delete("if-none-match");
  h.delete("if-modified-since");
  h.delete("range");
  h.delete("authorization");
  for (const name of ["rsc", "next-router-prefetch", "next-router-segment-prefetch", "next-router-state-tree", "next-url"]) h.delete(name);
  const lang = cookieValue(request.headers.get("cookie"), "lang");
  if (lang !== null) h.set("cookie", "lang=" + encodeURIComponent(lang));
  else h.delete("cookie");
  return h;
}

/**
 * ⛔ THE `_rsc` NEXT ITSELF WOULD ACCEPT FOR THESE ROUTER HEADERS — computed here, never taken on trust (speed plan
 * item 10, 2026-10-18). Copied from Next 16.3.8 and re-checked against 16.5.3 (2026-12-20: the hash file is unchanged;
 * base-server now also accepts prefetch "4", a runtime-prefetch navigation this app never sends and rscCacheable never
 * caches) — next/dist/shared/lib/router/utils/cache-busting-search-param.js and the check in
 * next/dist/server/base-server.js: SHA-256 of "<prefetch>,<segment prefetch>,<state tree>,<next-url>" — '0' for
 * a header not sent, a prefetch value other than 1/2/3/4 counts as not sent — first 12 bytes, base64url; "" when none of
 * the four is sent. ⚠️ An EMPTY segment prefetch is "not sent" EXCEPT when the prefetch header is exactly "1": base-server
 * then falls back to the same header kept as request meta and hashes "" (base-server.js handleRSCRequest + the check's
 * `headers[seg] || meta`; review 2026-10-18 — the first copy said "not sent" always, and its drift test copied that).
 * The origin checks the same and 307s a mismatch, but only while `experimental.validateRSCRequestHeaders` stays on
 * (Next's default): checking it here means a payload stored under one `_rsc` was rendered for exactly the headers that
 * hash to it, whatever a later Next does. Next also accepts a 5-character legacy hash (pages without crypto.subtle —
 * never https): those are passed through, never cached. src/lib/edge-worker.test.ts pins this copy against Next's own
 * function fed the way base-server feeds it, and pins the Next version it was copied from.
 */
async function expectedRscParam(headers) {
  const p = headers.get("next-router-prefetch");
  const prefetch = p === "1" || p === "2" || p === "3" || p === "4" ? p : null;
  const rawSegment = headers.get("next-router-segment-prefetch");
  const segment = rawSegment || (p === "1" && rawSegment !== null ? rawSegment : null);
  const tree = headers.get("next-router-state-tree");
  const nextUrl = headers.get("next-url");
  if (prefetch === null && segment === null && tree === null && nextUrl === null) return "";
  const input = [prefetch ?? "0", segment ?? "0", tree ?? "0", nextUrl ?? "0"].join(",");
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input)));
  let bin = "";
  for (let i = 0; i < 12; i++) bin += String.fromCharCode(digest[i]);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/**
 * ⛔ ONLY TWO KINDS OF RSC REQUEST ARE EVER CACHED — every other request that carries `rsc` goes to the origin exactly as
 * it came (review, 2026-10-18):
 *   · `rsc` is exactly "1" — Next's own test (is-rsc-request.js). Any other value is not an RSC request to the origin:
 *     it skips its `_rsc` check and may answer the page's HTML, which must never be keyed as a payload.
 *   · it carries a `next-url` (a path). Every navigation and prefetch the 16.3.8 client sends has one (measured 10-18 on
 *     production: all nine of a home visit plus a tap, and the prefetches around a refresh). router.refresh() does NOT
 *     (refresh-reducer: null unless an intercepting route is on screen; this app has none) — measured: two refreshes of
 *     /c/rentals sent the same `_rsc` with no next-url. A refresh asks for the newest page by definition (the native
 *     pull-to-refresh, the app's resume refresh, a refresh after a server action), so it always reaches the origin.
 *   · it is a NAVIGATION (no prefetch header, no segment header) or a ROUTE-TREE prefetch (prefetch "1", segment
 *     `/_tree`). ⛔ NOT a segment or full prefetch: across a deploy, a NEW build's tab can be handed an OLD build's
 *     prefetched segment before the purge lands, and the flight client loads the old chunks and registers their
 *     modules under the ids the new build shares while it decodes — before the build check rejects the payload, with
 *     nothing to reload the tab (reproduced with two Turbopack builds, review 10-18). An old navigation payload makes
 *     Next reload the page instead (fetch-server-response.js: build id mismatch → doMpaNavigation), and a route tree
 *     carries no module rows (measured: /_tree of / and /c/teachers is one model row + CSS/font preload hints).
 */
function rscCacheable(headers) {
  if (headers.get("rsc") !== "1") return false;
  if (!(headers.get("next-url") || "").startsWith("/")) return false;
  const prefetch = headers.get("next-router-prefetch");
  const segment = headers.get("next-router-segment-prefetch");
  if (prefetch === null) return segment === null;
  return prefetch === "1" && segment === "/_tree";
}

/**
 * ⛔ AN RSC PAYLOAD AND A DOCUMENT NEVER SHARE A KEY (speed plan item 10): `/c/x?_rsc=…` asked for as a page is HTML and
 * asked for by the router is a payload — `__r=1` keeps them apart, whatever the query says.
 */
function cacheKeyFor(url, variant, rsc) {
  const search = keySearch(url);
  const keyUrl = url.origin + url.pathname + (search ? search + "&" : "?") + "__k=" + variant + (rsc ? "&__r=1" : "");
  return new Request(keyUrl, { method: "GET" });
}

/**
 * ⛔ THE PAGE'S CHUNKS START AT THE FIRST PAINT, NOT BEFORE IT (2026-11-04). React writes every chunk as `<script async>` in the
 * head, and async scripts run the moment they arrive. A returning visitor has them cached, so ~50 of them ran before the first
 * frame (a trace on 4x CPU: 160 ms of script). Next.js has no setting for this, and this Worker is the one place every shared
 * document passes through, once per fill.
 * Measured through this code on live documents, local proxy, 4x CPU, same moment, a busy Mac: first photo on a return visit, `/`
 * 1,036 -> 608 ms and /c/rentals 1,028 -> 772 ms; first visit unchanged at 10 Mbit/s (1,024 -> 1,060 ms), slow 4G 1,736 -> 1,584 ms.
 * Tappable within 80 ms either way, longest task unchanged. Lighthouse's phone setup, which charges every script that STARTS before
 * the photo to the photo: `/` ~60 -> ~68, LCP 4.7 -> 2.9 s; /c/rentals 58 -> 71, LCP 4.4 -> 2.5 s. Most of that score is the
 * simulation; the real gain is for a returning reader. Google ranks on real visitors, not on this score.
 * ⛔ THE BOOTSTRAP (`id="_R_"`, past 270 KB, after the footer) STAYS WHERE REACT PUT IT. It is what starts hydration, and its
 * place in the document is the promise that the shell has been parsed by then; loaded from here it could hydrate half a page on
 * a slow connection, and React would throw the page away and rebuild it (second opinion, 2026-11-04). Chunks only define
 * modules, in any order, as they always could.
 * ⛔ THE LOADER IS NOW THE ONLY THING THAT LOADS THEM: measured, without it the page never hydrates (the bootstrap does not fetch
 * them). It needs what the page's flight data already needs, inline scripts being allowed, so it adds no new way to fail; but a
 * nonce-based CSP would have to reach this tag too. e2e/ci/crawler-html.spec.ts hydrates a real build through it under the build's
 * own CSP (next.config.ts, `'unsafe-inline'` today).
 * ⛔ ROLLING THIS BACK TAKES TWO STEPS: the previous Worker AND a purge of the `eno-html` tag, because the moved documents are in the
 * cache and are served until they expire.
 * ⚠️ NOT `defer`: tried, less of the gain in every case, and the longest task grew by up to 90 ms.
 * ⚠️ THE SHAPE IS EXACT AND A MISS IS A NO-OP: a tag this does not recognise stays and runs as it did, so a Next.js upgrade that
 * changes the markup loses the gain and breaks nothing. e2e/ci/crawler-html.spec.ts runs a real build through this Worker.
 * ⚠️ `async = true` ON THE INSERTED TAG IS LOAD-BEARING: React finds a script already on the page by `script[async][src=…]`; the
 * `querySelector` is for the other direction, a chunk the bootstrap has already asked for.
 * ⚠️ THE HEAD IS HELD UNTIL IT IS WHOLE (17 KB today), so its stylesheets start a moment later on a fill. A prerendered document
 * arrives in one go; a reader who is served from the cache never sees this.
 * ⚠️ THREE WAYS TO START, WHICHEVER COMES FIRST: a paint, DOMContentLoaded (a background tab never paints), and a timer for a
 * document that stalls in mid-air.
 * ⛔ BELOW 640 px A VISIBLE TAB STARTS ONCE THE FIRST SCREEN'S PHOTOS ARE IN (owner "try it", 2026-12-01, with the home's phone
 * paint hold gone — (home)/layout.tsx): its first paint AND DOMContentLoaded (so every first-screen <img> is in the document), then
 * every EAGER <img> inside the viewport (both axes; a `loading=lazy` one is never waited on: clipped by a rail or a closed panel it
 * may never load, and the LCP photo is eager) loaded or failed, then the next
 * frame. Without the hold a phone paints its header first and its LCP photo ~300 ms later; chunks started at the first paint finished
 * before that photo and Lighthouse charged them to it. Local proxy: 80–82 steady (live 51–77). Cost: a phone hydrates when its first
 * screen's photos are in (slow 4G: JS starts ~0.1 s later, hydrated at the same time; CLS 0.0001 either way), never later than the
 * 2.5 s backstop. From 40rem — the layout's own query, not 640 px: rem in a media query is the browser's default font size — the
 * desktop keeps its #results hold and starts at the next frame after its first paint, waiting for neither.
 * Before (kept): AT DOMContentLoaded A VISIBLE TAB STARTS NOTHING (2026-12-01): its own `paint` entry starts the chunks — the entry arrives
 * once the frame is ON SCREEN, where rAF (11-30) fired when the frame BEGAN. PSI's phone run (Chrome 157, Linux, bench 441–509) held
 * the frame until ~1.35 s (its `rel=expect` hold is released by a timeout there, not by the target: idle main thread from DCL on;
 * /schools and /safety, no hold, paint at 210–241 ms) and then took ~1 s more to present it; chunks started at rAF were all done
 * before the paint and charged to LCP (5.3–5.8 s). Only a browser that does not LIST `paint` in supportedEntryTypes (or has no such
 * list: an unknown type is a console warning, not an error) still waits for rAF;
 * and only a hidden tab (background, prerender) starts at once. The 11-30 reason, kept: when the
 * whole document lands in one go (a cache HIT on a fast line), the parser can finish before the first frame. Starting there let
 * the chunks' compile + run (966 ms) take the main thread first, and the page drew nothing until 1,359 ms. That was PSI's phone run
 * (Chrome 157, Linux, benchmark 857): DCL 420 ms, frames blank until 1,359, its LCP photo loaded at 122 ms. Lighthouse then
 * charged ~50 chunks and /api/listings to the photo, LCP 5.7 s. Desktop on the same host painted at 414 ms, before its DCL.
 * (Measured 12-01: most of that 1,359 ms was the hold's timeout above, not the chunks.) Neither a paint entry nor rAF comes while
 * rendering is blocked or the tab is hidden, and the 2.5 s timer still backs both.
 */
const BYTES_IN = new TextEncoder();
// With `<body`, so the text `</head>` inside an inline script is not taken for the end of the head.
const HEAD_END = BYTES_IN.encode("</head><body");
const NO_BYTES = new Uint8Array(0);
const HEAD_SCAN_LIMIT = 64 * 1024;
const CHUNKS_BACKSTOP_MS = 2500;
const HEAD_CHUNK = /<script src="(\/_next\/static\/[^"<>&]+\.js)" async=""><\/script>/g;

function chunksLoader(srcs) {
  return `(function(s,d){function g(){if(d)return;d=1;for(var i=0;i<s.length;i++){if(document.querySelector('script[src="'+s[i]+'"]'))continue;var e=document.createElement("script");e.src=s[i];e.async=true;document.head.appendChild(e)}}var P=0,R=0,e=0;function f(){if(typeof requestAnimationFrame=="function")requestAnimationFrame(function(){setTimeout(g,0)});else setTimeout(g,0)}function w(){var W=innerWidth,D=matchMedia("(min-width: 40rem)").matches;if(e||!P||(!R&&!D))return;e=1;if(D)return f();var q=[],m=document.images,h=innerHeight;for(var i=0;i<m.length;i++){var x=m[i];if(x.complete||x.loading=="lazy")continue;var r=x.getBoundingClientRect();if(r.bottom>0&&r.top<h&&r.right>0&&r.left<W&&r.width>0)q.push(x)}var n=q.length;if(!n)return f();var c=function(){if(--n===0)f()};for(i=0;i<q.length;i++){q[i].addEventListener("load",c);q[i].addEventListener("error",c)}}var p=0;try{var T=PerformanceObserver.supportedEntryTypes;if(T&&T.indexOf("paint")>-1){new PerformanceObserver(function(l){if(l.getEntries().length){P=1;w()}}).observe({type:"paint",buffered:true});p=1}}catch(x){g()}document.addEventListener("DOMContentLoaded",function(){if(document.visibilityState!=="visible")setTimeout(g,0);else{R=1;if(!p)P=1;w()}});setTimeout(g,${CHUNKS_BACKSTOP_MS})})(${JSON.stringify(srcs)},0)`;
}

/** The head without its chunk tags, plus the loader; the same head when it has none it knows or is not whole. */
function moveHeadChunks(head) {
  // An open script here means `</head><body` was text inside it, not the end of the head: leave the document alone.
  if ((head.match(/<script\b/g) ?? []).length !== (head.match(/<\/script>/g) ?? []).length) return head;
  const srcs = [];
  const rest = head.replace(HEAD_CHUNK, (_, src) => {
    srcs.push(src);
    return "";
  });
  return srcs.length ? `${rest}<script>${chunksLoader(srcs)}</script>` : head;
}

function indexOfBytes(hay, needle) {
  const last = hay.length - needle.length;
  for (let i = hay.indexOf(needle[0]); i !== -1 && i <= last; i = hay.indexOf(needle[0], i + 1)) {
    let j = 1;
    while (j < needle.length && hay[i + j] === needle[j]) j++;
    if (j === needle.length) return i;
  }
  return -1;
}

/**
 * JavaScript reads only the head; everything after it is a native pipe. A TransformStream over the whole document also worked, at
 * 47 ms of runtime CPU per fill against 28 here and 5.5 untouched (workerd on a Mac, 430 KB). `IdentityTransformStream` is the
 * Workers runtime's own; the plain one is what the unit tests have.
 */
function chunksAtFirstPaint(body) {
  if (!body) return body;
  const { readable, writable } = new (globalThis.IdentityTransformStream ?? TransformStream)();
  const reader = body.getReader();
  const writer = writable.getWriter();
  const pump = async () => {
    try {
      let held = NO_BYTES;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) {
          if (held.length) await writer.write(held);
          await writer.close();
          return;
        }
        const all = new Uint8Array(held.length + value.length);
        all.set(held);
        all.set(value, held.length);
        const end = indexOfBytes(all, HEAD_END);
        if (end === -1 && all.length < HEAD_SCAN_LIMIT) {
          held = all;
          continue;
        }
        if (end === -1 || end >= HEAD_SCAN_LIMIT) {
          await writer.write(all);
        } else {
          await writer.write(BYTES_IN.encode(moveHeadChunks(new TextDecoder("utf-8", { ignoreBOM: true }).decode(all.subarray(0, end)))));
          await writer.write(all.slice(end));
        }
        break;
      }
    } catch (e) {
      // ⛔ THROUGH THE WRITER: `writable.abort()` on a locked stream only rejects, and the reader would wait forever. Aborting fails
      // the reader's body and the body cache.put() is reading; cancelling lets go of the origin.
      await writer.abort(e).catch(() => {});
      await reader.cancel(e).catch(() => {});
      return;
    }
    reader.releaseLock();
    writer.releaseLock();
    await body.pipeTo(writable);
  };
  // From here pipeTo carries a failure in both directions; the rejection itself has nobody left to tell.
  pump().catch(() => {});
  return readable;
}

/**
 * Normalise an origin response into the thing we store.
 * ⚠️ `vary` is DELETED, and that is load-bearing: `cache.put()` returns OK while every later read
 * misses if the stored response carries `Vary: Accept-Encoding` — three hours went into finding
 * that once. The language key is already in the cache key, so Vary has no job here.
 * An RSC payload is kept for FRESH_TTL only: it is never served stale (see fetch), so there is nothing to keep it for.
 */
function toStored(res, now, rsc) {
  const store = new Response(rsc ? res.body : chunksAtFirstPaint(res.body), res);
  // The document's length just changed; a length left over from the origin would truncate or stall it.
  if (!rsc) store.headers.delete("content-length");
  // Kept aside for an RSC reader, who gets the origin's Vary back (forClient): Next's router reads it to file a route
  // that can be intercepted, and the stored copy cannot carry it. A document's reader never needed it.
  const vary = res.headers.get("vary");
  if (rsc && vary) store.headers.set("x-eno-vary", vary);
  store.headers.delete("cloudflare-cdn-cache-control");
  store.headers.delete("cdn-cache-control");
  store.headers.delete("set-cookie");
  store.headers.delete("vary");
  // Speed plan item 5: the origin's Server-Timing describes the request that FILLED this entry — a HIT must never
  // replay it (timingFor below writes the reader's own).
  store.headers.delete("server-timing");
  // Likewise the middleware's rewrite target, which carries the filler's WHOLE query — the click ids and campaign tags
  // keySearch() leaves out of the key — to every later reader (review 2026-10-18; live: `/en/c/rentals?fbclid=…`). Nothing
  // reads it in the browser: the app router takes x-nextjs-rewritten-path/-query, and only the pages router (unused
  // here) reads a rewrite header at all.
  store.headers.delete("x-middleware-rewrite");
  store.headers.set("cache-control", `public, s-maxage=${rsc ? FRESH_TTL : SWR_TTL}`);
  store.headers.set("cache-tag", HTML_TAG);
  store.headers.set("x-eno-stored", String(now));
  return store;
}

/** What the reader gets: a document, the app's own freshness window (never the SWR window); an RSC payload, no browser caching at all. */
function forClient(body, init, state, storedAt, timing, rsc) {
  const r = new Response(body, init);
  r.headers.delete("cache-tag");   // ours, for the deploy's purge — not the reader's business
  if (rsc) {
    /**
     * ⛔ `private, no-cache`, NOT the origin's `s-maxage=…, stale-while-revalidate=31514400` (review 2026-10-18). Next
     * fetches payloads with the browser's default cache mode, and that header has no max-age, so a browser that
     * implements stale-while-revalidate answers a REPEATED payload URL from its own copy — of any age up to a year —
     * and refetches behind it (measured in Chromium: same state tree + next-url = same URL, so the same tap from the
     * same page next week). From here a repeat costs one edge round trip and is never older than FRESH_TTL. Next's
     * router reads `Vary` (a route that can be intercepted says next-url there, and the router files the payload
     * differently), so the origin's is restored; x-nextjs-stale-time / -postponed / -deployment-id stay as they came.
     */
    r.headers.set("cache-control", "private, no-cache");
    const vary = r.headers.get("x-eno-vary");
    if (vary) r.headers.set("vary", vary);
  } else {
    r.headers.set("cache-control", `public, max-age=${FRESH_TTL}, s-maxage=${FRESH_TTL}`);
  }
  r.headers.delete("x-eno-vary");
  r.headers.set("x-eno-cache", state);
  if (storedAt) r.headers.set("x-eno-age", String(Math.round((Date.now() - storedAt) / 1000)));
  if (timing) r.headers.set("server-timing", timing);
  return r;
}

/**
 * SERVER-TIMING FOR THE PAGE-SPEED TOTALS (speed plan item 5, 2026-10-16) — read in the visitor's browser by
 * src/lib/rum/early.ts, which turns it into anonymous bucket totals (nothing per visitor is kept).
 *   edge;desc="HKG"      the data centre (unless the origin's nginx already named it, from CF-Ray)
 *   ecache;desc="HIT"    what answered: HIT · STALE · MISS (fetched, stored) · DYN (fetched, not storable) · PASS
 *                        (a signed-in reader's MISS: fetched with their cookies, never stored) · TIER (the shared tier's
 *                        copy won the race against the origin — see the header)
 *   origin;dur=123       ONLY when THIS request waited for the origin: the Worker's wall time around fetch() — edge →
 *                        box → first byte. (Workers' Date.now() advances across I/O, which is exactly what is timed.)
 * …plus, on those same waits, the origin's own entries (nginx: `edge`, `app;dur` = the app's time at the box, `ncache`).
 * Nothing new is disclosed: x-eno-cache, x-nextjs-cache and cf-ray (with its colo) are already on every response.
 */
function timingFor(request, state, upstream, originMs) {
  const parts = [];
  const up = upstream ? upstream.headers.get("server-timing") || "" : "";
  if (up) parts.push(up);
  const colo = request.cf && typeof request.cf.colo === "string" ? request.cf.colo : "";
  if (/^[A-Z]{3}$/.test(colo) && !/(^|,)\s*edge\s*(;|,|$)/.test(up)) parts.push(`edge;desc="${colo}"`);
  parts.push(`ecache;desc="${state}"`);
  if (typeof originMs === "number") parts.push(`origin;dur=${Math.max(0, Math.round(originMs))}`);
  return parts.join(", ");
}

/**
 * ⛔ A fetch() RESPONSE'S HEADERS ARE IMMUTABLE IN WORKERS — setting one on it throws, and the visitor gets a Worker
 * error page instead of the document. So copy first (the body streams through untouched); if even the copy fails,
 * the untimed original beats an error.
 */
function withTiming(res, timing) {
  try {
    const out = new Response(res.body, res);
    out.headers.set("server-timing", timing);
    return out;
  } catch {
    return res;
  }
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════════════════════════
// ora AGENT-TRAFFIC REPORT — MINIMAL, NO PERSONAL DATA (owner 2026-11-15: "Connect, report only", then "Minimal: no
// personal data"). ora.ai (era labs) shows which AI agents read eno.vn. Written for eno, NOT ora's worker.js: that file
// also serves content, verifies bots, claims /ask and /mcp and hashes a visitor pseudonym — none of it is here.
//   · WHAT IS REPORTED: a page view of a PUBLIC page of eno.vn this Worker caches (cacheablePath — home, /c/*, /sellers/*,
//     the legal pages, /vi), by a reader who is NOT signed in, as a page load (no RSC payload, no prefetch, no
//     sub-resource). Never the forum's zone, which this Worker also serves.
//   · ⛔ ORDER: the app deploy carrying the /privacy row FIRST, then this Worker, then the owner's key — reporting starts
//     only with the key (oraOn), and the key is added only after /privacy is seen live naming ora.
//   · THE FIELDS, ALL OF THEM: a random event id, the time TO THE MINUTE, host, the KIND OF PAGE (a fixed list — see
//     oraPath — never its address), method, status, the KIND
//     OF CLIENT (a known crawler's or AI agent's name from a fixed list, else "browser" or "other"), the REFERRING SITE (a
//     known AI-assistant or search site from a fixed list, else "other"), country (Cloudflare's two-letter code), time to
//     the response.
//     Nothing free-text: no user-agent string, no IP, no cookie, no visitor ID, no query, no other header. /privacy
//     lists these (beside the random event id, the host and the method, which say nothing about a reader).
//   · OFF until BOTH `ORA_INGEST_KEY` (a secret the owner adds in the dashboard) and `ORA_DOMAIN_ID` are set.
//   · NEVER IN THE READER'S WAY: the event is built after the response and sent behind it, one send per view
//     (`ctx.waitUntil`); anything that throws is swallowed — the response is returned whatever happens here.
// Plan + reviews: ~/eno-ora-2026-11-15/PLAN.md (codex + opus, 2026-11-15).
// ═══════════════════════════════════════════════════════════════════════════════════════════════════════════════════
const ORA_INGEST_URL = "https://ingest.ora.ai/v1/events";
const ORA_TRANSMITTER = "eno-html-edge-cache/ora-minimal-1";
const ORA_TIMEOUT_MS = 4000;

function oraOn(env) {
  return Boolean(env && env.ORA_INGEST_KEY && env.ORA_DOMAIN_ID);
}

/** A public page load by a reader who is not signed in — the only requests that report. */
function oraReportable(request, url) {
  // eno.vn's own pages only: ora's domain id is eno.vn's, and this Worker also serves the forum's zone.
  if (url.hostname !== "eno.vn" && url.hostname !== "www.eno.vn") return false;
  if (request.method !== "GET" || !cacheablePath(url.pathname)) return false;
  if (request.headers.has("rsc")) return false;
  // Signed in = the SAME test the cache itself uses to pass a reader's page uncached (`signedIn` in handle()): what this
  // reports is exactly the traffic the cache treats as anonymous.
  if ((request.headers.get("cookie") || "").includes("-auth-token")) return false;
  const dest = request.headers.get("sec-fetch-dest");
  if (dest !== null && dest !== "document") return false;
  return !`${request.headers.get("sec-purpose") || ""} ${request.headers.get("purpose") || ""}`.includes("prefetch");
}

/**
 * ⛔ NOTHING FREE-TEXT LEAVES: EVERY VALUE IS FROM A FIXED LIST (commit gate rounds 1–2, codex + opus: a user-agent passed
 * through — even "scrubbed" — carried device details for browsers that send no Sec-Fetch headers, older iPhones and
 * in-app webviews; an agent token or a referring subdomain could carry an identifier). So:
 *   · the client is the NAME of a known crawler or AI agent from ORA_CLIENTS (never its version or the rest of its
 *     string), else "browser" for anything that calls itself Mozilla/…, else "other";
 *   · the referring site is a known AI-assistant or search site from ORA_REFERRERS, else "other" (none sent when there is
 *     no referrer);
 *   · the time is to the minute.
 */
const ORA_CLIENTS = [
  "ChatGPT-User", "OAI-SearchBot", "GPTBot", "ChatGPT-Atlas", "ChatGPT",
  "Claude-User", "Claude-SearchBot", "ClaudeBot", "Claude-Web", "anthropic-ai",
  "Perplexity-User", "PerplexityBot", "Comet",
  "GoogleOther", "Googlebot", "Gemini",
  "bingbot", "Applebot-Extended", "Applebot", "DuckAssistBot", "YouBot", "cohere-ai", "Meta-ExternalAgent",
  "Bytespider", "CCBot", "Amazonbot", "MistralAI-User",
];
const ORA_REFERRERS = [
  "chatgpt.com", "chat.openai.com", "claude.ai", "perplexity.ai", "gemini.google.com", "copilot.microsoft.com",
  "google.com", "google.com.vn", "bing.com", "duckduckgo.com", "search.brave.com", "you.com", "kagi.com",
];

/** A name counts only as a whole word of the user-agent (commit gate round 7, codex: "NotGPTBot" or "Cometary" are not those agents). */
const ORA_CLIENT_RES = ORA_CLIENTS.map((name) => [name, new RegExp(`(?:^|[^a-z0-9])${name.toLowerCase()}(?:[^a-z0-9]|$)`)]);

function oraClient(request) {
  const ua = (request.headers.get("user-agent") || "").toLowerCase();
  const known = ORA_CLIENT_RES.find(([, re]) => re.test(ua));
  if (known) return known[0];
  return ua.startsWith("mozilla/") ? "browser" : "other";
}

function oraReferer(request) {
  const raw = request.headers.get("referer");
  if (!raw) return undefined;
  try {
    const host = new URL(raw).hostname.toLowerCase().replace(/^www\./, "");
    return ORA_REFERRERS.includes(host) ? host : "other";
  } catch {
    return "other";
  }
}

/**
 * ⛔ THE PAGE IS A KIND OF PAGE FROM A FIXED LIST, NEVER ITS ADDRESS (commit gate rounds 5–6, codex + opus: a 404 filter,
 * then a redirect, then a soft 404 or `/vi/sellers/<handle>` — each let a typed address out). Like the client and the
 * referrer, it is now chosen from ORA_PAGES, so nothing a visitor types can reach ora: "/", "/c/*", "/sellers/*",
 * "/privacy", "/terms", "/safety", each also under "/vi"; a page that answered 4xx/5xx is "(none)". The trade: ora sees
 * that agents read category pages, not which category.
 */
function oraPath(url, status) {
  if (status >= 400) return "(none)";
  const p = url.pathname;
  const vi = p === "/vi" || p.startsWith("/vi/");
  const rest = vi ? p.slice(3) || "/" : p;
  const kind =
    rest === "/" ? "/"
    : rest.startsWith("/c/") ? "/c/*"
    : rest.startsWith("/sellers/") ? "/sellers/*"
    : rest.startsWith("/privacy") ? "/privacy"
    : rest.startsWith("/terms") ? "/terms"
    : rest.startsWith("/safety") ? "/safety"
    : "(other)";
  if (!vi) return kind;
  return kind === "/" ? "/vi" : kind === "(other)" ? kind : `/vi${kind}`;
}

/** Cloudflare's country: a two-character code ("VN", "XX", "T1") or nothing (commit gate, codex: never copied unchecked). */
function oraCountry(request) {
  const cc = request.headers.get("cf-ipcountry") || "";
  return /^[A-Z][A-Z0-9]$/.test(cc) ? cc : undefined;
}

/** The event — every field it may carry is named here (see the header). */
function oraEvent(request, url, status, startedAt) {
  return {
    id: crypto.randomUUID(), // a random id for this one event (de-duplication), tied to nothing
    ts: new Date(Math.floor(Date.now() / 60_000) * 60_000).toISOString(),
    host: url.hostname,
    path: oraPath(url, status),
    method: "GET",
    status,
    ua: oraClient(request),
    referer: oraReferer(request),
    cc: oraCountry(request),
    durMs: Math.max(0, Date.now() - startedAt),
  };
}

/**
 * Send events. True when ora took them (202) or refused them for good (a 4xx other than 429: retrying cannot help).
 * ATTRIBUTION IS BY THE KEY (commit gate, codex: "ORA_DOMAIN_ID never reaches the ingest"): ora's own Worker 4.7.0 sends
 * exactly this request — Bearer key, x-ora-batch-id, x-ora-transmitter, NDJSON, no domain id — so the key, issued for
 * eno.vn's domain in ora, is what files the events. ORA_DOMAIN_ID only answers /__ora/status. Proven end to end only
 * once the owner's key is in: ora's Connect page then shows "Traffic received".
 */
async function oraSend(env, events) {
  try {
    const res = await fetch(ORA_INGEST_URL, {
      method: "POST",
      headers: {
        authorization: `Bearer ${env.ORA_INGEST_KEY}`,
        "content-type": "application/x-ndjson",
        "x-ora-batch-id": crypto.randomUUID(),
        "x-ora-transmitter": ORA_TRANSMITTER,
      },
      body: events.map((e) => JSON.stringify(e)).join("\n"),
      signal: AbortSignal.timeout(ORA_TIMEOUT_MS),
    });
    if (res.status !== 202) console.log(`[ora] ingest ${res.status}`);
    else {
      // A 202 can still reject single events (a field ora does not accept): logged the way ora's own Worker does, and not
      // retried — the same event would be rejected again (commit gate round 7, codex: noted, deliberate).
      const body = await res.json().catch(() => null);
      if (body && body.rejected) console.log(`[ora] ${body.accepted} accepted, ${body.rejected} rejected`);
    }
    return res.status === 202 || (res.status >= 400 && res.status < 500 && res.status !== 429);
  } catch (err) {
    console.log(`[ora] ingest failed: ${String(err && err.message).slice(0, 120)}`);
    return false;
  }
}

/**
 * ⛔ ONE PAGE VIEW, ONE SEND, IN THAT REQUEST'S OWN `waitUntil` — NO SHARED BUFFER (commit gate rounds 1–4, codex + opus:
 * every cross-request buffer — batching, a pending flag, a lease, front-trimming — had a race that lost or duplicated
 * events, or a run longer than the ~30 s Cloudflare allows after a response). Nothing is shared between requests, so
 * nothing can race; the worst case is 4 s + 3 s + 4 s = 11 s. BEST EFFORT: a view whose send and one retry both fail is
 * not counted — a count lost, never a reader's page touched. The trade: one small request per counted view, not batches.
 */
const ORA_RETRY_MS = 3_000;

function oraRecord(request, url, status, env, ctx, startedAt) {
  const event = oraEvent(request, url, status, startedAt);
  ctx.waitUntil(
    (async () => {
      if (await oraSend(env, [event])) return;
      await new Promise((resolve) => setTimeout(resolve, ORA_RETRY_MS));
      await oraSend(env, [event]);
    })().catch(() => {}),
  );
}

/**
 * ── THE 404's LINKS FOR A READER WITHOUT JAVASCRIPT (owner 2026-11-24, "go" on the SEO/GEO audit's 404 row) ─────────────
 * Every eno 404 now reaches the wire as Next's error-fallback document: `<body><div hidden><!--$--><!--/$--></div><script…>`
 * and the not-found UI only inside the RSC payload (measured 2026-11-24 on /nope/xyz/abc, /listings/<unknown>,
 * /help/<unknown>, /c/<unknown>: 0 `<a>`, no theme-color; src/app/[lang]/not-found.tsx documents the shape). A browser
 * renders the full 404; a crawler or a non-JS audit sees an empty page — the audit's "404 page contains a link back to
 * homepage" and "theme-color present" both fail on it. So, on a 404 HTML document only: a small nav of the way back (home,
 * search, help, contact, sitemap) at the top of <body>, and the no-JS theme-color the layout writes on every other page.
 * ⛔ A BROWSER NEVER SEES IT: the inline script right after the nav removes both the nav and that meta before paint, so the
 * React 404 is exactly what it was. React 19 skips an unexpected top-level <body> child while hydrating, so the nav cannot
 * cause a mismatch even if the script did not run first. CSP allows the inline script ('unsafe-inline', measured).
 * Not on RSC requests (a client navigation's 404 has no document), not on HEAD, not on any non-404 or non-HTML response.
 * ⚠️ The removal script needs `'unsafe-inline'` in script-src WITHOUT a nonce or 'strict-dynamic' (either would make browsers
 * ignore it and show the nav above the React 404) — edge-worker-404.test.ts reads next.config.ts's CSP and fails first.
 * The try/catch around the call covers setting the rewrite up; an error inside the streamed transform cannot fall back.
 */
const STATIC_404_ATTR = "data-eno-static-404";
export function static404Wanted(request, response) {
  if (!response || response.status !== 404) return false;
  if (request.method !== "GET") return false;
  if (request.headers.has("rsc")) return false;
  return (response.headers.get("content-type") || "").includes("text/html");
}
export function static404Nav(vi) {
  const t = vi
    // Brand-free: this Worker serves eno.forum's routes too (commit gate, opus).
    ? { home: "Trang chủ", search: "Tìm tin đăng", help: "Trung tâm trợ giúp", contact: "Liên hệ", sitemap: "Sơ đồ trang", label: "Không tìm thấy trang này. Đi tới" }
    : { home: "Home", search: "Search listings", help: "Help center", contact: "Contact us", sitemap: "Sitemap", label: "Page not found. Go to" };
  return `<nav ${STATIC_404_ATTR} aria-label="${t.label}"><p>${t.label}:</p><ul>` +
    `<li><a href="/">${t.home}</a></li><li><a href="/?q=">${t.search}</a></li><li><a href="/help">${t.help}</a></li>` +
    `<li><a href="/contact">${t.contact}</a></li><li><a href="/sitemap.xml">${t.sitemap}</a></li></ul></nav>` +
    `<script>document.querySelectorAll("[${STATIC_404_ATTR}]").forEach(function(n){n.remove()})</script>`;
}
export const STATIC_404_THEME = `<meta name="theme-color" content="#ffffff" ${STATIC_404_ATTR}>`;
function withStatic404(request, response) {
  if (typeof HTMLRewriter === "undefined" || !static404Wanted(request, response)) return response;
  const vi = /^vi\b/i.test(response.headers.get("content-language") || "");
  let themed = false;
  return new HTMLRewriter()
    .on('meta[name="theme-color"]', { element() { themed = true; } })
    .on("head", { element(el) { el.onEndTag((end) => { if (!themed) end.before(STATIC_404_THEME, { html: true }); }); } })
    .on("body", { element(el) { el.prepend(static404Nav(vi), { html: true }); } })
    .transform(response);
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    // ora's installation check: whether reporting is configured. No key, no event, no origin request.
    // ora's installation check. It reaches this Worker through the zone route `eno.vn/*` (measured 2026-11-15: the only
    // apex catch-all; www.eno.vn has path routes only, and ora checks the apex).
    if (request.method === "GET" && url.pathname === "/__ora/status" && (url.hostname === "eno.vn" || url.hostname === "www.eno.vn")) {
      return new Response(JSON.stringify({ reporting: oraOn(env), domainId: (env && env.ORA_DOMAIN_ID) || null }), {
        headers: { "content-type": "application/json", "cache-control": "no-store" },
      });
    }
    const startedAt = Date.now();
    const response = await handle(request, env, ctx, url);
    try {
      // A fresh URL of the request as it arrived (commit gate, opus): whatever handle() did with its own `url` cannot change
      // what is reported.
      const asked = new URL(request.url);
      if (oraOn(env) && oraReportable(request, asked)) oraRecord(request, asked, response.status, env, ctx, startedAt);
    } catch {
      /* the report never costs the reader their page */
    }
    // After the report (it reads only the status) and outside handle(): the cache stores what the origin sent, never this.
    try { return withStatic404(request, response); } catch { return response; }
  },
};

/** The AI fetchers and crawlers that get markdown for a negotiated page (see the bypass in handle()). */
/**
 * ⛔ ONLY THE ASSISTANTS FETCHING FOR A PERSON (owner 2026-11-22): ChatGPT-User, Claude-User and Perplexity-User — a page a reader's
 * question pulled in, where markdown is what the assistant reads. The CRAWLERS (GPTBot, ClaudeBot, OAI-SearchBot, Claude-SearchBot,
 * PerplexityBot) get the HTML, as Googlebot does: an audit of "content in the raw HTML" fetches as one of them, and the home page's
 * HTML is what it measures (H1, headings, ~11k characters). Any agent still gets markdown by asking for it (Accept: text/markdown).
 */
const AGENT_MARKDOWN_UA = /\b(?:ChatGPT-User|Claude-User|Perplexity-User)\b/i;
const AGENT_MARKDOWN_PATHS = new Set(["/", "/terms", "/privacy"]);

function agentWantsMarkdown(request, url) {
  // eno.vn's hosts: www.eno.forum now only redirects to eno.vn (the forum is retired), so it has no page to describe.
  if (url.hostname !== "eno.vn" && url.hostname !== "www.eno.vn") return false;
  if (request.method !== "GET" && request.method !== "HEAD") return false;
  // The bare page only: `/?category=…` or `/?q=…` is a filtered view the markdown does not describe (commit gate, opus).
  if (!AGENT_MARKDOWN_PATHS.has(url.pathname) || url.search || request.headers.has("rsc")) return false;
  // ⛔ AN AGENT THAT ASKS FOR HTML GETS HTML (ora.ai 2026-11-28, owner pasted the scan): markdown only when it accepts any
  // format (`*/*`, or no Accept at all). Naming text/html — alone or in a browser-style list — means it wants the page.
  if (/text\/html|application\/xhtml/i.test(request.headers.get("accept") || "")) return false;
  return AGENT_MARKDOWN_UA.test(request.headers.get("user-agent") || "");
}

/**
 * OUR OWN WARM-UP (infra/vn-node/eno-edge-warm.mjs, 2026-12-22) asks for the most-read pages every 8 minutes from the box, which lands
 * on HKG. A HIT or STALE there never asked the tier, so the tier's copy (kept TIER_TTL / 2) ran out while HKG's was fine, and readers in
 * every other data centre waited for the box. For that caller only, the tier is asked too: a tier MISS fills it. TIER_TTL is unchanged,
 * so nothing is served older than before. Anyone can send this user agent; it buys one subrequest and, at most, one ISR read.
 */
const WARM_UA = /^eno-edge-warm\//;
async function warmTier(request, key, variant, ctx) {
  const t = await tierLookup(request, key, variant, ctx);
  if (t.res && t.res.body) await t.res.body.cancel();
}

/**
 * THE TIER'S RACE (see the header). Called on an anonymous document MISS with the reader's own origin fetch already sent.
 * Returns `{ served, state }`: `served` is the reader's response when the tier answers first with a usable copy — the origin's
 * answer then lands behind the reader and refreshes this data centre (or marks the page gone here) exactly as a stale refresh
 * would — else null, and the caller waits for the origin as every MISS did before; `state` is the `x-eno-tier` value either
 * way. A data centre holding a GONE MARK for the key never asks the tier.
 * ⚠️ A tier reader is served like a HIT or STALE reader: a Set-Cookie on the origin's answer behind it reaches nobody (no routed
 * page sets one — see the MISS below).
 */
async function fromTier(request, key, variant, cache, ctx, originP) {
  let mark;
  try {
    mark = await cache.match(goneKeyFor(key));
  } catch {
    mark = undefined;
  }
  if (mark) return { served: null, state: "gone" };
  const tierP = tierLookup(request, key, variant, ctx);
  const winner = await Promise.race([tierP, originP.then(() => null, () => null)]);
  if (!winner || !winner.res) {
    // The origin answered first, or the tier had nothing to serve: a tier copy that lands later is not wanted.
    ctx.waitUntil(tierP.then((t) => t.res && t.res.body && t.res.body.cancel()).catch(() => {}));
    return { served: null, state: winner ? winner.state : "skip" };
  }
  const first = winner.res;
  ctx.waitUntil(
    (async () => {
      let fresh;
      try {
        fresh = await originP;
      } catch {
        return; // no answer: this data centre stays empty and the next reader races again
      }
      try {
        if (storable(fresh, variant, false)) {
          await cache.put(key, toStored(fresh, Date.now(), false));
          return;
        }
        if (evicts(fresh, false)) await cache.put(goneKeyFor(key), goneMark(Date.now()));
        if (fresh.body) await fresh.body.cancel();
      } catch {
        /* the next reader asks again */
      }
    })(),
  );
  // The copy's age is the tier's Age (a stamp of 0 — "unknown, treat as stale" — when Cloudflare sent none). The reader gets
  // forClient()'s headers: never the tier's Age (a browser would add it to max-age) or its cache status.
  const age = first.headers.get("age");
  const storedAt = age === null ? 0 : Date.now() - Number(age) * 1000;
  const copy = new Response(first.body, first);
  copy.headers.delete("age");
  copy.headers.delete("cf-cache-status");
  const store = toStored(copy, storedAt, false);
  const out = forClient(store.body, store, "TIER", storedAt, timingFor(request, "TIER", null, null), false);
  out.headers.set("x-eno-tier", "hit");
  return { served: out, state: "hit" };
}

/** The cache itself — unchanged by the ora report above, which only reads the request and the response's status. */
async function handle(request, env, ctx, url) {
    if (!cacheablePath(url.pathname) && !contentPath(url.hostname, url.pathname)) return fetch(request);
    if (request.method !== "GET") return fetch(request);
    /**
     * ⛔ RSC PAYLOADS ARE CACHED TOO, KEYED BY THEIR `_rsc` (speed plan item 10c, 2026-10-18). An in-app navigation asks
     * for the page's RSC payload, and the payload varies on four router headers (prefetch, segment prefetch, state tree,
     * next-url) that Next hashes into `_rsc` — so once the Worker has checked that `_rsc` IS that hash
     * (expectedRscParam), the URL names everything the payload varies on but the language, which the key adds with the
     * request kind (cacheKeyFor). storable() then holds a payload to the document's rules — shareable ISR only, the right
     * language, text/x-component, never from a signed-in MISS. Measured: every payload request was DYNAMIC at Cloudflare
     * (0.33–1.15 s a tap in the 10-16 lab); on 10-18 a phone's tap from / to /c/teachers asked for a 149 KB payload (200
     * text/x-component, `s-maxage=21600`, Content-Language set, no Set-Cookie, 141–258 ms to first byte), and replayed
     * through this Worker it was stored and HIT. In-app navigations to /, /c/* and the legal pages are 41% of those
     * measured (233 of 568, rum_daily `nav`, 10-16/17) — destinations, not hits: `next-url` and the state tree are in the
     * hash, so a key is shared only by readers tapping from the SAME page (/ and each /c/* page are the shared ones).
     * Only navigations and route-tree prefetches, never a refresh (rscCacheable). A request that is neither, or whose
     * `_rsc` does not check out — missing, wrong, or the legacy hash — is passed through untouched: the origin redirects
     * a wrong or missing one to the right one (which comes back here) and answers a legacy one itself.
     */
    const rsc = request.headers.has("rsc");
    if (rsc) {
      let verified = false;
      try {
        verified = rscCacheable(request.headers) && url.searchParams.get("_rsc") === (await expectedRscParam(request.headers));
      } catch {
        /* not verified — passed through below */
      }
      if (!verified) return fetch(request);
    }
    /**
     * ⛔ FAIL OPEN, BUT ONLY FOR THE READS THIS WORKER CACHES (speed plan item 10). An exception in the cache logic
     * below hands the request to the origin instead of a Cloudflare error page. ⚠️ Not set before the returns above:
     * passing through RE-SENDS the request, and the catch-all routes server-action POSTs and every other write through
     * here — a pass-through fetch that throws after the origin acted would repeat the write (gate review). A GET
     * replayed costs one more render; the early returns hold no logic that could throw.
     */
    if (typeof ctx.passThroughOnException === "function") ctx.passThroughOnException();
    /**
     * ⛔ A SIGNED-IN READER READS THE SHARED COPY BUT NEVER WRITES ONE (speed plan item 10, 2026-10-17). Every page this
     * Worker stores is ISR (storable() demands s-maxage, no private/no-store/no-cache, no Set-Cookie), and an ISR page
     * cannot read a cookie — so the origin already answers a signed-in reader with the same document. Measured on
     * production, an auth-cookie request vs an anonymous one: `/`, `/c/rentals`, `/privacy`, `/vi` byte-identical but
     * for Cloudflare's own per-request bot-check snippet, no Set-Cookie either way (src/proxy.ts holds no session code;
     * the app has no draft mode). Bypassing only cost them the origin round trip: ~a third of home views (rum_daily,
     * 10-16/17). So a HIT or STALE serves them like anyone; on a MISS they are passed through with their cookies and
     * the answer is NOT stored — the cache is filled only by anonymous requests, and a refresh behind a signed-in
     * reader carries no session (refreshHeaders). A page that ever reads a cookie is dynamic (Next sends no-store), so
     * storable() can never let one in — the guarantee holds for routes not written yet. ⚠️ THE TRADE: signed-in readers
     * now see the same ≤ FRESH_TTL-old shells as everyone (/, /c/*, the legal pages); their own listing pages, store
     * pages and dashboard are not edge-cached, so an edit still shows where they look for it.
     */
    const cookie = request.headers.get("cookie") || "";
    const signedIn = cookie.includes("-auth-token");
    /**
     * ⛔ AN AGENT ASKING FOR MARKDOWN MUST REACH THE ORIGIN (audit #88). `/`, `/terms` and `/privacy`
     * negotiate on Accept (next.config.ts rewrites them to /md/*), and the key does not carry Accept,
     * so a HIT answered text/markdown requests with the stored HTML — the zone Cache Rule's markdown
     * exclusion never ran, because this Worker answers first. Case-insensitive, unlike that rule; at
     * worst an Accept that merely MENTIONS markdown loses edge caching, which is harmless.
     */
    if (/markdown/i.test(request.headers.get("accept") || "")) return fetch(request);
    /**
     * ⛔ AN AI FETCHER THAT ACCEPTS ANY FORMAT, ASKING FOR A PAGE THE ORIGIN ALSO SERVES AS MARKDOWN, GETS THE MARKDOWN (ora.ai
     * agent-ua-markdown, owner 2026-11-16 "do recommended"; since 2026-11-28 only when it does not ask for HTML — ora: "an
     * agent that asks for HTML should get HTML"): ChatGPT-User, Claude-User and Perplexity-User accepting any format (star/star, or no Accept),
     * which the text/markdown negotiation above does not catch. ONLY the three paths the origin negotiates (`/`, `/terms`, `/privacy` —
     * next.config.ts ACCEPT_MARKDOWN), only on eno.vn's own hosts, and NEVER a crawler: since 2026-11-22 (owner) the AI
     * assistants' crawlers (GPTBot, ClaudeBot, OAI-SearchBot, Claude-SearchBot, PerplexityBot) get the HTML like Googlebot and
     * bingbot (AGENT_MARKDOWN_UA has why). Same bypass as above — never stored here, and the origin's markdown is `no-store`
     * + `vary: accept` (markdown-response.ts).
     */
    if (agentWantsMarkdown(request, url)) {
      const headers = new Headers(request.headers);
      headers.set("accept", "text/markdown");
      const md = await fetch(new Request(request, { headers }));
      // The answer depends on who asked as well as what they accepted (commit gate, opus): say so to any cache downstream.
      const out = new Response(md.body, md);
      out.headers.set("vary", "accept, user-agent");
      return out;
    }

    const variant = variantOf(url, request);
    const key = cacheKeyFor(url, variant, rsc);
    // The shared tier (see the header): anonymous documents on eno.vn's own hosts, and only with the binding on.
    const tierOn = Boolean(env && env.EDGE_TIER === "on") && !rsc && PINNED_HOSTS.includes(url.hostname.replace(/\.$/, ""));
    const cache = caches.default;
    const hit = await cache.match(key);
    const storedAt = hit ? Number(hit.headers.get("x-eno-stored") || 0) : 0;
    const ageSec = storedAt ? (Date.now() - storedAt) / 1000 : Infinity;
    const warming = tierOn && WARM_UA.test(request.headers.get("user-agent") || "");
    if (hit && ageSec <= FRESH_TTL && warming) ctx.waitUntil(warmTier(request, key, variant, ctx).catch(() => {}));
    if (hit && ageSec <= FRESH_TTL) return forClient(hit.body, hit, "HIT", storedAt, timingFor(request, "HIT", null, null), rsc);

    /**
     * ⛔ AN RSC PAYLOAD PAST FRESH_TTL IS NEVER SERVED — it goes to the origin like a MISS (review, 2026-10-18). Served
     * stale it could be six hours old: a tap from a quiet page would show a listing taken down hours ago, and payload
     * keys are per source page, so most of them ARE quiet. (A document's stale copy goes to one reader per location,
     * then the refresh behind it lands.) With no stale serving there is no refresh behind a payload either, so nothing a
     * reader sends can steer one into evicting the shared copy — the review found four ways to do that.
     */
    if (hit && !rsc) {
      /**
       * ⛔ STALE, SO ANSWER NOW AND REFRESH BEHIND THE READER. Returning before the origin fetch
       * is the entire win; awaiting it here would reproduce exactly the 2.4 s this replaces.
       * ⚠️ The refresh must not reuse `request` after we have returned — build a fresh one.
       */
      ctx.waitUntil(
        (async () => {
          try {
            const fresh = await fetch(new Request(url.toString(), {
              method: "GET",
              headers: refreshHeaders(request),
              redirect: "manual",
            }));
            if (storable(fresh, variant, rsc)) {
              await cache.put(key, toStored(fresh, Date.now(), rsc));
              if (warming) await warmTier(request, key, variant, ctx); // only once the origin says the page still stands
            } else if (evicts(fresh, rsc)) {
              /**
               * ⛔ A GONE PAGE MUST LEAVE THE CACHE, NOT JUST FAIL TO UPDATE. Storing only 200s
               * looks safe and is the opposite: when a listing is moderated, deleted (404/410) or
               * its slug moves (308), the refresh simply does not overwrite, so the stale 200
               * keeps being served to every anonymous visitor for the rest of SWR_TTL. On this
               * site that is a trust and edition-boundary problem, not stale copy — a visa page
               * pulled from eno.vn would go on being served. `revalidatePublicPath()` cannot save
               * us either, because this key carries `__k=` and purge-by-URL never matches it;
               * only a purge of HTML_TAG (every document, every data centre) would. So delete it
               * here and let the next reader take a normal MISS.
               * ⚠️ ONLY "GONE OR MOVED" EVICTS — 404, 410 and 3xx. 5xx must not empty the cache,
               * because an origin blip is exactly when serving stale matters most; and the other
               * 4xx are excluded for the same reason, since a 403 from a WAF challenge or a 429
               * says something about THIS request, not about the document.
               * ⛔ WITH THE TIER ON, A GONE MARK TOO: the tier's copy cannot be deleted from here, and without the mark the
               * next reader here would MISS, race the tier, and be handed the same gone page again (see the header).
               */
              // The mark FIRST (gate 2026-12-21): deleted first, a reader in between would MISS and race the tier unmarked.
              // ⛔ A mark that fails to write must not keep the gone copy here: the delete runs whatever the put did.
              if (tierOn) await cache.put(goneKeyFor(key), goneMark(Date.now())).catch(() => {});
              await cache.delete(key);
            }
          } catch {
            /* A failed refresh leaves the stale entry in place — strictly better than evicting it. */
          }
        })(),
      );
      return forClient(hit.body, hit, "STALE", storedAt, timingFor(request, "STALE", null, null), rsc);
    }

    const t0 = Date.now();
    let originAt = 0;
    const originP = fetch(request).then((r) => {
      originAt = Date.now();
      return r;
    });
    // ⛔ The tier RACES the origin answer already on its way; it never stands in front of it (see the header and fromTier).
    let tierState = null;
    if (tierOn && !signedIn) {
      const t = await fromTier(request, key, variant, cache, ctx, originP);
      if (t.served) return t.served;
      tierState = t.state;
    }
    const res = await originP;
    const originMs = (originAt || Date.now()) - t0;
    // A signed-in reader's MISS: their answer, never the shared one (see above).
    if (signedIn) return withTiming(res, timingFor(request, "PASS", res, originMs));
    if (!storable(res, variant, rsc)) {
      // The tier may still hold this page from before it went: mark it gone here, as the stale refresh does.
      if (tierOn && evicts(res, rsc)) ctx.waitUntil(cache.put(goneKeyFor(key), goneMark(Date.now())).catch(() => {}));
      const dyn = withTiming(res, timingFor(request, "DYN", res, originMs));
      if (tierState) {
        try {
          dyn.headers.set("x-eno-tier", tierState);
        } catch {
          /* withTiming handed back the immutable original: the page matters more than the label */
        }
      }
      return dyn;
    }

    const now = Date.now();
    const store = toStored(res, now, rsc);
    /**
     * ⛔ THE READER DOES NOT WAIT FOR THE STORE (speed plan item 10, 2026-10-17). `await cache.put()` drained the WHOLE
     * body into the cache before the first byte went out, and a read-back after it (`x-eno-diag`, the 2026-09-20 Vary
     * trap's probe — see toStored) cost one more cache round trip: measured, a MISS reached the reader 30–140 ms after
     * the origin's own first byte. Now the store runs behind the reader and the body streams to both; a failed put
     * costs what a skipped one does — the next reader MISSes again. ⚠️ So a put that ALWAYS fails would look like a
     * cold cache: the signal is x-eno-cache / the page-speed `ecache` totals never reaching HIT, and this warning in
     * the Worker's logs (`wrangler tail eno-html-edge-cache`).
     */
    ctx.waitUntil(cache.put(key, store.clone()).catch((e) => console.warn("eno-html-edge-cache: cache.put failed:", String(e && e.message).slice(0, 120))));
    const out = forClient(store.body, store, "MISS", now, timingFor(request, "MISS", res, originMs), rsc);
    if (tierState) out.headers.set("x-eno-tier", tierState);
    /**
     * ⛔ THE READER STILL GETS THEIR Set-Cookie. `toStored` strips it so a per-visitor cookie can
     * never be written into a SHARED entry and handed to the next person — that part is not
     * negotiable. But `out` is built from the stored copy, so without this the MISS visitor (only
     * ever the first one) silently loses a cookie the origin meant for them, while every later
     * HIT is unaffected — a bug that would surface as "it works for everyone except the first
     * person, sometimes". Measured 2026-09-22: eno HTML sets no cookie today, so this is a trap
     * being closed rather than a break being fixed. A reviewer raised it; it is worth the three
     * lines precisely because nothing would fail loudly the day it starts mattering.
     */
    /** ⚠️ `getSetCookie()`, NOT header iteration — iterating JOINS multiple Set-Cookie values into
     *  one comma-separated string, which is not a valid cookie and silently corrupts all but the
     *  simplest case. This is the one header the Headers iterator cannot represent. */
    const setCookies = typeof res.headers.getSetCookie === "function" ? res.headers.getSetCookie() : [];
    for (const c of setCookies) out.headers.append("set-cookie", c);
    return out;
}
