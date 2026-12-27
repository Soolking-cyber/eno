import { NextResponse } from 'next/server'
import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { SERVICES_LLMS_WHEN_TO_USE, SERVICES_SITE_DESCRIPTION } from '@/lib/edition-services-copy'
import { EXPAT_GUIDES, MARKETPLACE_GUIDES, expatGuidePath } from '@/lib/expat-guides'
import { PHONE_GUIDES } from '@/lib/phone-guides'
import { releasedGuides, TEACH_BASE, TEACH_CLUSTERS, teachPath } from '@/lib/teach-guides/registry'
import { guideBlurb, guideLabel, guidePath, liveGuides } from '@/lib/guides/registry'
import { TEACHER_COST_INDEX_CSV_PATH, TEACHER_COST_INDEX_NAME, TEACHER_COST_INDEX_PATH } from '@/lib/teacher-cost-index'
import { EVERY_LANGUAGE_FROM, LANGUAGES } from '@/lib/i18n/langs'
import { CATEGORY_BY_SLUG } from '@/lib/taxonomy'
import { RENT_TOOLS, RENT_TOOL_SLUGS } from '@/lib/rent-tools/registry'
import { liveTools } from '@/lib/tools/content'
import { MCP_NPM_PACKAGE, MCP_NPM_URL, MCP_REGISTRY_NAME, MCP_REGISTRY_URL } from '@/lib/mcp-registry'
import { AGENT_SKILLS_REPO_URL, AGENT_SKILLS_SH_URL } from '@/lib/agent-skills'
import { RETIRED_NAV_CATEGORIES } from '@/lib/retired-categories'
import { COMPANY, OPERATOR_REGISTERED } from '@/lib/site-legal'
import { DISAMBIGUATING_DESCRIPTION, POSTING_IS_FREE } from '@/lib/site-identity'
import { CITY_KEYS, CITY_NAMES, inCity, loadSiteFacts, siteFactsReadAt, type SiteFacts } from '@/lib/site-facts'

/** The day every new listing started being translated into every language, as an English reader writes it: "2 December 2026". */
const EVERY_LANGUAGE_DAY = new Date(EVERY_LANGUAGE_FROM).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' })

/**
 * /llms.txt — what an agent reads to decide whether this site can answer a question.
 *
 * ⛔ THIS REPLACES public/llms.txt, WHICH WAS SHARED AND HARDCODED TO eno.vn — SO eno.forum WAS
 * SERVING "eno.vn is a trusted classifieds marketplace…" TO EVERY AGENT THAT ASKED. `public/` is
 * copied into both builds verbatim; nothing in it can vary by edition. The services deployment was
 * therefore introducing itself as the licensed marketplace, in the one file written specifically to
 * tell machines who we are — while layout.tsx goes to real lengths (see its Organization JSON-LD
 * header) to keep those two identities apart in structured data. A route can read the edition; a
 * static file cannot, which is the whole reason for moving it.
 *
 * ⚠️ SERVICES COPY COMES FROM THE ALIASED MODULE, NEVER INLINE. This file compiles on both
 * editions, so a services sentence typed here would ship inside eno.vn's bundle even though the
 * gate below stops it being served — see src/app/sitemap.xml/route.ts, which documents the same
 * trap after it happened. Marketplace copy inline is fine: the reverse direction is not a
 * licensing problem.
 */

// ⚠️ ROUTE SETTINGS ARE DECLARED IN EACH ROUTE FILE that serves these builders — Next reads them only from the route module
// itself (commit gate, codex + opus). /llms.txt and /llms-full.txt are force-dynamic (live counts, 2026-12-08); the section
// files keep `revalidate = 86400`.

// ⚠️ SAME DERIVATION AS layout.tsx:33, deliberately. next.config.ts asserts NEXT_PUBLIC_APP_URL
// matches the edition, so this is the one value that is guaranteed to describe THIS deployment —
// which is the entire point of moving this file off `public/`. Hardcoding eno.vn here would
// reintroduce the bug in a new place.
// ⛔ THE FALLBACK WAS THE LITERAL 'https://eno.vn' UNTIL 2026-08-23 — in the one file whose entire
// reason for existing is that a shared, hardcoded copy had eno.forum introducing itself as the
// licensed marketplace (see the header above). It only fires when NEXT_PUBLIC_APP_URL is unset,
// which next.config.ts asserts against in any real build, so nothing was measured wrong in
// production — but a fallback is the branch a MISCONFIGURED deployment takes, and this is the exact
// file where taking it silently would be most expensive. `https://${SITE_NAME}` stays
// edition-correct by construction; same shape as OAUTH_ISSUER's fallback in src/lib/api/oauth.ts.
const SITE_ORIGIN = process.env.NEXT_PUBLIC_APP_URL || `https://${SITE_NAME}`

/**
 * THE DEVELOPER BLOCK, SHARED BY BOTH EDITIONS.
 *
 * ⚠️ IT WAS ON THE MARKETPLACE BODY ONLY. The Partner API, the OpenAPI spec, both .well-known
 * documents and /developers are served IDENTICALLY by both deployments — verified by curl on
 * 2026-08-23, 200 on every path on both hosts — so eno.forum was withholding, from the one file
 * written to tell an agent what this site offers, a surface it fully supports. An agent reading
 * only the services llms.txt would conclude there is no API here.
 *
 * ⚠️ SHARED IS SAFE HERE PRECISELY BECAUSE IT NAMES NO SERVICE. The rule this file's header states
 * is about SERVICES vocabulary reaching eno.vn's artifact; "OpenAPI", "scopes" and "bearer token"
 * are neither edition's exclusive property. Everything below is interpolated from SITE_ORIGIN, so
 * each deployment names only itself — which is the failure this whole file exists to have fixed.
 *
 * ⛔ THE MCP LINE USED TO BE PROSE POINTING AT A BARE ENDPOINT, AND THAT IS NOT DISCOVERY. /api/mcp
 * has been a live, key-authed MCP server since the partner API's Phase 4, and nothing machine-
 * readable pointed at it — so the agent audit on 2026-08-23 spent its scan window guessing at
 * .well-known paths (15 hits each on mcp.json, mcp-server-card.json and mcp/server-card.json, all
 * 404) while simultaneously issuing seven `GET /api/mcp` and getting the correct 405 each time. The
 * card link above is the fix; see src/app/api/well-known/mcp-server-card/route.ts for what it
 * publishes and why each field is true of the route.
 *
 * ⛔ NO URL MAY BE FOLLOWED BY PUNCTUATION GLUED TO IT. "Also at https://…/api/v1/openapi.json." was
 * harvested by a link checker as `…/openapi.json.` — a 404 — and an agent tokenising the prose does
 * the same. A URL mid-sentence is a markdown link (the `)` closing it is syntax, not prose) or is
 * followed by a space; route.test.ts checks every bare URL and every link target in both bodies.
 *
 * ⚠️ THE NARRATION STAYS IN THIS COMMENT AND OUT OF THE DOCUMENT. Everything in the template below
 * is SERVED to agents — a paragraph about our own audit history is noise in the one file whose job
 * is to tell a machine what this site offers. Facts an agent can act on go in the body; the reason
 * we added them goes here.
 */
const DEVELOPER_SECTION = `## For developers and agents

- [Developer documentation](${SITE_ORIGIN}/developers) — authentication, scopes, endpoints, copy-pasteable requests.
- [eno Agentic Commerce, the MCP server](${SITE_ORIGIN}/developers/mcp): \`${SITE_ORIGIN}/api/mcp\`, one server for AI agents
  that source, sell and promote: search the listings, read one listing's details and list the categories (no key), run a
  shop's listings, catalogue, analytics and webhooks, chat with buyers and sellers, buy ads for a listing, and search this
  site's docs. The search and docs tools need no key; every other tool needs a sign-in or an API key and the scope it names.
- [Docs MCP server](${SITE_ORIGIN}/api/mcp/docs/server-card): \`${SITE_ORIGIN}/api/mcp/docs\`, a separate read-only server for
  an agent that only needs this site's documentation, open to any MCP client with no key: search_docs and get_doc.
- [A2A agent](${SITE_ORIGIN}/.well-known/agent-card.json): \`${SITE_ORIGIN}/api/a2a\`, an Agent2Agent (JSON-RPC, A2A 1.0
  and 0.3) agent open to any A2A client with no key: the same listing search, listing details and categories. Read-only.${!IS_SERVICES ? `
- [Search for agents](${SITE_ORIGIN}/.well-known/search?q=studio%20district%201): a GET with the query in \`q\`, a search
  over every public page of this site (listings, guides, categories) that answers in Markdown passages with their source
  URLs, no key. When its monthly allowance is used up it redirects (307) to this site's own search at \`/api/agent-search\`,
  which answers the same way and names the MCP server above. It takes \`page\` for more results (each answer ends with
  a ready-to-fetch "More:" link), and a \`-word\` in \`q\` leaves out listings with that word.` : ''}
- [eno-vn CLI](${SITE_ORIGIN}/developers/cli) — the command-line client on npm (${SITE_ORIGIN === 'https://eno.vn' ? '' : `\`export ENO_BASE_URL=${SITE_ORIGIN}\` then `}\`npx eno-vn status\`): listings,
  catalogue sync, photos, analytics and webhooks from a terminal or a script; one API call per command (--all
  follows every page).
- [Versioning and deprecation policy](${SITE_ORIGIN}/developers/versioning) — URL-path versioning, what may change
  inside v1 without notice, and the Deprecation / Sunset headers that announce a removal.
- [API catalogue](${SITE_ORIGIN}/.well-known/api-catalog) — RFC 9727 Linkset of this host's APIs (the REST API, the
  MCP server and the A2A agent), each with its spec, docs and status links.
- [OpenAPI 3.1 spec](${SITE_ORIGIN}/openapi.json) — the Partner API, machine-readable. The same document is also served at [/api/v1/openapi.json](${SITE_ORIGIN}/api/v1/openapi.json).
- [OAuth authorization server metadata](${SITE_ORIGIN}/.well-known/oauth-authorization-server) — RFC 8414: token endpoint, grant, scopes.
- [OAuth protected resource metadata](${SITE_ORIGIN}/.well-known/oauth-protected-resource/api/v1) — RFC 9728: which resource a token is for.
- [MCP Server Card](${SITE_ORIGIN}/.well-known/mcp.json) — the manifest for the hosted Model Context
  Protocol server: transport, supported protocol versions, and the header to connect with. The same
  document also answers at [/.well-known/mcp-server-card.json](${SITE_ORIGIN}/.well-known/mcp-server-card.json)
  and [/.well-known/mcp/server-card.json](${SITE_ORIGIN}/.well-known/mcp/server-card.json).${!IS_SERVICES ? `
- [MCP Registry entry ${MCP_REGISTRY_NAME}](${MCP_REGISTRY_URL}) — the MCP server's record in the official MCP
  Registry, published under the eno.vn domain namespace.
- [npm package ${MCP_NPM_PACKAGE}](${MCP_NPM_URL}) — the MCP server as a local (stdio) command for clients that start one:
  \`npx -y ${MCP_NPM_PACKAGE}\` (search and docs; with \`ENO_API_KEY\`, your shop too).
- [Agent skills](${AGENT_SKILLS_REPO_URL}) — eno.vn's own skills for searching the listings and running a shop, an
  AGENTS.md for AI coding agents and an Agent Plugin manifest; also on [skills.sh](${AGENT_SKILLS_SH_URL}).` : ''}
- Hosted MCP server at ${SITE_ORIGIN}/api/mcp — an agent searches the listings with no key, and manages a storefront
  directly with an API key as the Bearer token (or a sign-in). Streamable HTTP, stateless: JSON-RPC over POST, no SSE stream (a GET
  answers 405). Tools are listed at runtime via tools/list and each one is scope-gated. Chat tools
  (list_conversations, get_conversation, contact_seller, send_message, make_offer, decline_offer) need messages:read or
  messages:write, which only a person's sign-in grants: an agent messages sellers, replies and makes or counters offers in
  that person's name, every message it sends shows as written by an AI assistant, and accepting an offer stays with the person.${!IS_SERVICES ? `
- Paid ads, bought by an agent for its shop over x402 (USDC): get_ad_offer, promote_listing and create_ad on the MCP
  server's ads address, ${SITE_ORIGIN}/api/mcp/ads (list_ads and get_ad_stats on every address), or \`POST ${SITE_ORIGIN}/api/v1/ads\` (402 + PAYMENT-REQUIRED, then PAYMENT-SIGNATURE). Two
  kinds: one of the shop's public listings shown first, labelled "Ad", in matching search and category results, the home
  feed and similar listings, for 1 hour up to 90 days at the weekly price pro rata; or the shop's OWN ad (a square
  picture, a headline in any language and its https page) in the feed card, labelled "Ad" in the viewer's language, for up to 168
  hours — reviewed BEFORE any payment (scope ads:write): refused → 422 with reasons and nothing to pay. Any lawful
  advertiser, in Vietnam or abroad: the registered legal name always, and the tax code (MST) or company registration
  number when it has one. Ads for what
  Vietnamese law forbids advertising are refused; the rules are in the
  [advertising policy](${SITE_ORIGIN}/advertising-policy). An ad's figures (viewable impressions, clicks, CTR, reach,
  spend) come from \`GET /api/v1/ads/{id}/stats\` and the public offer is at [${SITE_ORIGIN}/api/v1/ads/offer](${SITE_ORIGIN}/api/v1/ads/offer).
  People, not agents, can also pay by VietQR bank transfer in đồng, for a week, a month or a quarter, at [${SITE_ORIGIN}/dashboard/ads](${SITE_ORIGIN}/dashboard/ads).` : ''}
- [Service status](${SITE_ORIGIN}/api/v1/status) — the one endpoint that needs NO credential. Returns
  the edition, the API version and links to the spec and the OAuth metadata, and carries live
  \`RateLimit\` headers so an agent can see the throttle before it has a key. Start here.
- [Sandbox](${SITE_ORIGIN}/developers#sandbox) — try the API without an account or real data:
  \`POST ${SITE_ORIGIN}/api/v1/sandbox/keys\` returns an \`eno_test_\` key (24 hours) that works only under
  ${SITE_ORIGIN}/api/v1/sandbox — sample listings and categories in the live shapes, create and update calls
  that store nothing, and an export that runs as an async job (202 Accepted + Location, then poll).
- [Sandbox OpenAPI](${SITE_ORIGIN}/api/v1/sandbox/openapi.json) — the sandbox operations alone, a short document a fetch tool reads whole.
- ⚠️ Every OTHER operation is AUTHENTICATED, and needs either an \`eno_live_\` key or a token minted
  from one at ${SITE_ORIGIN}/api/v1/oauth/token (OAuth 2.0 client credentials); test keys never work there.
  An agent without a live key can read the spec, the OAuth metadata and the service status and use the
  sandbox, but cannot call anything that touches a shop.
- Scopes: listings:read, listings:write, analytics:read, media:write, ads:write. One key acts for one shop
  and only ever sees that shop's data.
- Keys are issued in the account dashboard, under Developers, to business accounts.`

/**
 * THE MARKETPLACE BODY IS BUILT FROM LIVE COUNTS, NOT TYPED.
 *
 * ⛔ THE TYPED VERSION WAS WRONG IN FOUR PLACES AT ONCE, measured 2026-09-27 against the public API:
 * it promised housing in Hanoi and Da Nang (0 rentals in either — all 25,502 are in Ho Chi Minh
 * City), sent housing to /c/property (0 listings, noindex) and never named /c/rentals, advertised
 * motorbikes (0) and whole-home moving sales (/c/moving-sale: 0), and told agents not to come here
 * for new goods while 57,074 of the 63,932 electronics listings were new. Each sentence below that
 * depends on stock is emitted only when `loadSiteFacts()` says the stock is there, so the file cannot
 * drift back into promising an empty shelf.
 *
 * ⚠️ WITHOUT FACTS IT SAYS LESS, NEVER SOMETHING FALSE. A failed read (an outage at build time, a desk
 * that will not resolve) yields the same document minus every count-dependent line — no city claims,
 * no category list — rather than the old typed claims as a "fallback".
 *
 * ⚠️ THE CATEGORY BLURBS ARE WRITTEN HERE, NOT TAKEN FROM taxonomy.ts. Two of the taxonomy's
 * descriptions (services, tickets-travel) carry services-edition vocabulary, and this is the
 * marketplace body — see the header. Taxonomy supplies only the display NAME, as a fallback for a
 * category added later.
 */
const CATEGORY_COPY: Record<string, { label: string; blurb: string }> = {
  rentals: { label: 'Rentals', blurb: 'apartments, houses, rooms and offices to rent' },
  // Second-hand focus (2026-10-03): the new-goods catalogues are gone; what is left is used stock.
  electronics: { label: 'Electronics', blurb: 'second-hand phones, laptops, cameras and accessories' },
  'furniture-appliances': { label: 'Home', blurb: 'furniture and home appliances' },
  sports: { label: 'Sports', blurb: 'sportswear and sports gear' },
  'fashion-beauty': { label: 'Fashion', blurb: 'clothing, shoes, bags and cosmetics' },
  // Named from the shelf, not the taxonomy's "local services". The AppleCare+/Samsung Care+ plans it named
  // until 2026-10-03 were CellphoneS products and are hidden with the rest of its new goods.
  services: { label: 'Services', blurb: 'eSIMs, SIM cards and expat services' },
  'books-stationery': { label: 'Books', blurb: 'books and stationery' },
  'baby-kids': { label: 'Kids', blurb: 'baby gear, toys and kids clothing' },
  vehicles: { label: 'Vehicles', blurb: 'vehicles, parts and accessories' },
  jobs: { label: 'Jobs', blurb: 'job openings' },
  'hobbies-sports': { label: 'Hobbies', blurb: 'instruments, games, collectibles and outdoor gear' },
  // 2026-09-27: 17 listings, every one a theme-park or attraction ticket — no events, tours or transport.
  'tickets-travel': { label: 'Travel', blurb: 'theme-park and attraction tickets' },
  'food-drink': { label: 'Food', blurb: 'groceries, coffee and tea' },
  pets: { label: 'Pets', blurb: 'pets and pet supplies' },
  'community-events': { label: 'Community', blurb: 'meetups, classes and community events' },
  property: { label: 'Property', blurb: 'homes and land for sale' },
  'moving-sale': { label: 'Moving sales', blurb: 'people selling up before they move' },
}

/**
 * The summary names these first when they have stock — the owner's lead order (src/lib/category-lead.ts), then
 * furniture. ⚠️ `teachers` prints only when site facts count teacher profiles, which the default listing scope
 * keeps out — so on production the sentence goes from services straight to electronics.
 */
const SUMMARY_ORDER = ['rentals', 'jobs', 'services', 'teachers', 'electronics', 'furniture-appliances'] as const
const SUMMARY_NOUN: Record<(typeof SUMMARY_ORDER)[number], string> = {
  rentals: 'rentals',
  jobs: 'jobs',
  services: 'services',
  teachers: 'teachers',
  electronics: 'electronics',
  'furniture-appliances': 'furniture, appliances',
}

const fmt = (n: number) => n.toLocaleString('en-US')

/** Why the home page prints a smaller number than this file, with that number counted by the feed's own rule. '' when they agree. */
function homeFeedSentence(f: SiteFacts): string {
  if (f.homeFeed >= f.live) return ''
  return `The home page's default feed shows only listings dealt on ${SITE_NAME}: it leaves out linked listings and the shops whose items are bought on the shop's own site, so the count it shows is ${fmt(f.homeFeed)}, not ${fmt(f.live)}. `
}
/** Floored, so a share just under 100% can never print as "100%". */
const pct = (part: number, whole: number) => `${Math.floor((part / whole) * 1000) / 10}%`
/** "a", "a or b", "a, b or c". */
const joinWith = (items: string[], word: 'and' | 'or') =>
  items.length <= 1 ? items.join('') : `${items.slice(0, -1).join(', ')} ${word} ${items[items.length - 1]}`

/**
 * The interface languages by their ENGLISH names, from the one roster (src/lib/i18n/langs.ts). An
 * agent answering "does it work in Khmer?" needs "Khmer", not "ភាសាខ្មែរ"; `Intl.DisplayNames` gives
 * it without a second hand-kept list. Falls back to the native names if ICU data is missing.
 */
const LANGUAGE_NAMES_EN: string[] = (() => {
  try {
    const names = new Intl.DisplayNames(['en'], { type: 'language' })
    return LANGUAGES.map((l) => names.of(l.code) ?? l.native)
  } catch {
    return LANGUAGES.map((l) => l.native)
  }
})()

function marketplaceSummary(f: SiteFacts | null): string {
  const cats = f ? SUMMARY_ORDER.filter((s) => (f.byCategory[s] ?? 0) > 0).map((s) => SUMMARY_NOUN[s]) : []
  const more = f && Object.keys(f.byCategory).some((s) => !(SUMMARY_ORDER as readonly string[]).includes(s))
  const scope = cats.length ? `: ${joinWith(more ? [...cats, 'more'] : cats, 'and')}` : ''
  return [
    `${SITE_NAME} is a classifieds marketplace for expats, internationals and locals in Vietnam${scope}.`,
    POSTING_IS_FREE ? 'Browsing and posting are currently free.' : '',
    `Listings posted here are answered in in-app chat, and a seller who posts from an account shows a public trust score (an official partner shows a partner badge instead); a listing linked from a source site has a page here that says where it is listed and links to the original posting.`,
    // Older listings only in LISTING_LANGS (a UI-only language reads them as an English reader does); every listing created since EVERY_LANGUAGE_FROM in all
    // of them (langs.ts, src/lib/mt-job.ts). An AI read the old "11 of them" as the whole story (openaeo trial, 2026-12-08).
    `The interface is available in ${LANGUAGES.length} languages. Listings posted since ${EVERY_LANGUAGE_DAY} are machine-translated into all ${LANGUAGES.length} as well.`,
  ].filter(Boolean).join(' ')
}

function marketplaceWhenToUse(f: SiteFacts | null): string {
  const has = (slug: string) => (f?.byCategory[slug] ?? 0) > 0
  const lines: string[] = []
  if (f && has('rentals')) {
    const cities = CITY_KEYS.filter((k) => inCity(f, k, 'rentals') > 0).map((k) => CITY_NAMES[k])
    // What a home costs sits beside where to find one (2026-12-17, AI-citation plan): an assistant asked about renting in Saigon
    // finds the city's own price data in the same line, not 140 lines further down in the data section.
    const rentIndex = inCity(f, 'hcmc', 'rentals') > 0 ? ` For what rent costs in Ho Chi Minh City by district and size, see the [HCMC Rent Index](${SITE_ORIGIN}/hcmc-rent-index) (recalculated daily, with a [CSV](${SITE_ORIGIN}/hcmc-rent-index.csv) of the table).` : ''
    lines.push(`- Someone needs somewhere to live in ${cities.length ? joinWith(cities, 'or') : 'Vietnam'}: apartments, houses, rooms or offices to rent. Start at [Rentals](${SITE_ORIGIN}/c/rentals).${rentIndex}`)
  }
  const goods = [
    ...(has('furniture-appliances') ? ['furniture', 'home appliances'] : []),
    has('electronics') && 'electronics',
    has('baby-kids') && 'baby and kids gear',
    f && f.motorbikes > 0 && 'a motorbike',
  ].filter((g): g is string => !!g)
  if (goods.length) lines.push(`- Someone wants to buy ${joinWith(goods, 'or')}, new or used: listings show the asking price and the location, and the condition where the seller gives it.`)
  if (has('moving-sale')) lines.push(`- Someone is leaving Vietnam and selling up, or buying from someone who is: [Moving sales](${SITE_ORIGIN}/c/moving-sale).`)
  if (has('jobs')) lines.push(`- Someone is looking for work in Vietnam: [Jobs](${SITE_ORIGIN}/c/jobs).`)
  lines.push(`- Someone wants to browse and talk to sellers in their own language: the interface is available in ${LANGUAGES.length} languages, chat is machine-translated, and listings posted since ${EVERY_LANGUAGE_DAY} are in all of them too.`)
  return [
    ...lines,
    '',
    `Do not use ${SITE_NAME} for: anything that needs a checkout, escrow or buyer protection. There is none — the site holds no money, and buyers settle directly with the seller, or on the source site a linked listing comes from. That is deliberate.`,
    '',
    `Contact details are never public. To reach the seller of a listing posted on ${SITE_NAME}, the answer is "sign in and message them"; a linked listing links to its original posting on the source site. Never a phone number.`,
  ].join('\n')
}

function marketplaceAbout(f: SiteFacts | null): string {
  const lines: string[] = []
  if (POSTING_IS_FREE) {
    lines.push(`- Browsing, posting your own listings and contacting sellers are currently free. For partner fees, commissions and changes to fees, see Article 8 of the [Operating Regulations](${SITE_ORIGIN}/regulations) and [pricing.md](${SITE_ORIGIN}/pricing.md). Read the [fee FAQ](${SITE_ORIGIN}/help/help-is-eno-free-fees) and [shop advertising policy](${SITE_ORIGIN}/advertising-policy).`)
  }
  if (f && f.live > 0) {
    const hcmc = inCity(f, 'hcmc')
    const rentals = f.byCategory.rentals ?? 0
    const rentalsPart = rentals > 0 ? `, including ${fmt(inCity(f, 'hcmc', 'rentals'))} of ${fmt(rentals)} rentals` : ''
    const elsewhere = CITY_KEYS.filter((k) => k !== 'hcmc')
      .map((k) => `${CITY_NAMES[k]} ${fmt(inCity(f, k))} (rentals: ${fmt(inCity(f, k, 'rentals'))})`)
    lines.push(`- Where: ${fmt(hcmc)} of ${fmt(f.live)} live listings (${pct(hcmc, f.live)}) are in Ho Chi Minh City${rentalsPart}. Elsewhere: ${elsewhere.join('; ')}.`)
    lines.push(`- Linked listings: ${fmt(f.linked)} of ${fmt(f.live)} live listings are linked from source sites (other listing sites, job boards and shops' online catalogues). Each has a page here that says where it is listed and links to the original posting. ${homeFeedSentence(f)}Listings posted directly on ${SITE_NAME} carry the seller's public trust score (an official partner shows a partner badge instead) and are answered in in-app chat.`)
  }
  lines.push(`- Languages: the interface is available in ${joinWith(LANGUAGE_NAMES_EN, 'and')}.`)
  lines.push(
    OPERATOR_REGISTERED
      ? `- Operator: ${COMPANY.nameEn} (${COMPANY.name}), business registration no. ${COMPANY.erc}, issued ${COMPANY.ercIssued}. See [About](${SITE_ORIGIN}/about) and [Contact](${SITE_ORIGIN}/contact).`
      : `- Operator: business registration in progress; see [Contact](${SITE_ORIGIN}/contact).`,
  )
  // Not "every listing shows its asking price": 35 of 40 live jobs carried none (2026-09-27).
  lines.push('- Listings show their location and, where the seller gives one, an asking price (most job listings have none); listings posted directly here also show the seller’s trust tier, or a partner badge for an official partner.')
  lines.push('- Buyers browse and search without an account; messaging, offers, saving and posting require sign-in.')
  lines.push(`- Guides and data pages are also served as Markdown, tables included: add \`.md\` to the page's address, as in [the rent index](${SITE_ORIGIN}/hcmc-rent-index.md).`)
  return lines.join('\n')
}

/** "2026-12-08 13:42 ICT (06:42 UTC)": Vietnam time first, the marketplace's own clock, with UTC for everyone else. */
export function countsStamp(ms: number): string {
  const d = new Date(ms)
  const ict = new Date(ms + 7 * 3_600_000).toISOString()
  return `${ict.slice(0, 10)} ${ict.slice(11, 16)} ICT (${d.toISOString().slice(11, 16)} UTC)`
}

function marketplaceCategories(f: SiteFacts | null): string {
  if (!f || !Object.keys(f.byCategory).length) {
    return `- Browse every category from the [home page](${SITE_ORIGIN}/).`
  }
  const rows = Object.entries(f.byCategory)
    // ⛔ Not a retired shelf (src/lib/retired-categories.ts): /c/vehicles redirects to a rental hub, and the
    // other three are no longer offered anywhere a visitor browses.
    .filter(([slug]) => !RETIRED_NAV_CATEGORIES.has(slug))
    .sort(([, a], [, b]) => b - a)
    .map(([slug, n]) => {
      const copy = CATEGORY_COPY[slug]
      const label = copy?.label ?? CATEGORY_BY_SLUG[slug]?.name ?? slug
      return `- [${label}](${SITE_ORIGIN}/c/${slug})${copy ? `: ${copy.blurb}` : ''} — ${fmt(n)} live ${n === 1 ? 'listing' : 'listings'}.`
    })
  // ⚠️ DATED TO THE MINUTE, from when the counts were READ (site-facts.ts memo), not when this copy was built. Until 2026-12-08 the file
  // was ISR for a day and edge-cached for a week, so an agent could read "54 jobs" days after there were 18 (owner: "all data there
  // should reflect the marketplace actual data on that day"); it is force-dynamic now and says `no-cache` (LLMS_LIVE_HEADERS).
  // ⛔ THE SENTENCE MAKES NO PROMISE A KEPT COPY WOULD BREAK: a fetcher held a 2026-11-25 copy for two weeks, and a copy repeats
  // whatever this says. It says what eno.vn does (a fresh read on every request, at most 10 minutes old — the memo) and tells a
  // reader holding an older stamp that the copy came from a cache.
  return [`Only categories with live listings are listed; counts are as of ${countsStamp(siteFactsReadAt(f) ?? Date.now())}. ${SITE_NAME} builds this file on every request from counts at most 10 minutes old; a copy dated earlier than that came from a cache, so fetch it again.`, '', ...rows].join('\n')
}

/**
 * The guides, from the registries that already drive the sitemap, hreflang and "Keep reading" — so a
 * guide added there appears here with no second list to forget. Each is written in ONE language
 * (Vietnamese ones on their own slugs; see src/lib/expat-guides.ts), which the line says.
 * ⚠️ Every slug in these registries has a page on this edition; route.test.ts checks the files exist,
 * because an agent following a 404 from this document is worse than an omission.
 */
function guideLines(guides: readonly { slug: string; lang?: 'en' | 'vi'; label: string; blurb: string }[]): string {
  return guides
    .map((g) => `- [${g.label}](${SITE_ORIGIN}${expatGuidePath(g.slug)})${g.lang === 'vi' ? ' (Vietnamese)' : ''}: ${g.blurb}`)
    .join('\n')
}

const MARKETPLACE_GUIDES_SECTION = `## Guides

Long-form guides published on this site. Each is written in one language.

### Renting, furnishing and buying secondhand

${guideLines(MARKETPLACE_GUIDES)}

### Phones and SIM cards

${guideLines(PHONE_GUIDES)}`

/** The general guide library (src/lib/guides): released guides only, marketplace only, like the teach guides. */
function librarySection(): string {
  const live = liveGuides()
  if (!live.length) return ''
  // "Guide library", not a second "## Guides": /guides/llms.txt holds both sections, and two identical headings read as one.
  return `\n\n## Guide library\n\n${live.map((e) => `- [${guideLabel(e)}](${SITE_ORIGIN}${guidePath(e)}): ${guideBlurb(e)}`).join('\n')}`
}

/**
 * The teacher guide library — RELEASED guides only (registry.ts), grouped as the hub groups them, so a guide
 * appears here the day its wave opens. Marketplace only: the services edition 308s the path to eno.vn.
 * ⚠️ A FUNCTION, NOT A MODULE CONSTANT LIKE THE SECTION ABOVE: the release gate reads the clock.
 */
function teachSection(): string {
  const live = releasedGuides()
  if (!live.length) return ''
  const groups = TEACH_CLUSTERS.map((c) => {
    const rows = live.filter((e) => e.cluster === c.id)
    return rows.length ? `### ${c.title}\n\n${rows.map((e) => `- [${e.label}](${SITE_ORIGIN}${teachPath(e.slug)}): ${e.blurb}`).join('\n')}` : ''
  }).filter(Boolean)
  return `\n\n## Teaching in Vietnam\n\nGuides for teachers moving to Vietnam, Ho Chi Minh City first; start at the [Teach in Vietnam hub](${SITE_ORIGIN}${TEACH_BASE}). Each lists its sources and the date its facts were checked.\n\n${groups.join('\n\n')}`
}

/**
 * eno.vn's own data, each page with its file: the HCMC Rent Index (daily), the HCMC Teacher Cost & Pay Index built on
 * it (monthly, src/lib/teacher-cost-index.ts) and the iPhone asking prices (hourly, src/lib/iphone-prices.ts). Marketplace only, like both pages — the services body names neither.
 * Their terms are the cite box on each page, so they are pointed at, not restated — and never with the word "free", which
 * this document reserves for the posting-fee claim (route.test.ts: it disappears the moment POSTING_IS_FREE does).
 */
const DATA_SECTION = `- [HCMC Rent Index](${SITE_ORIGIN}/hcmc-rent-index) — median asking rent in Ho Chi Minh City by district and apartment size, recalculated daily; the table as [CSV](${SITE_ORIGIN}/hcmc-rent-index.csv), open, no auth; the citation terms are on the page.
- [${TEACHER_COST_INDEX_NAME}](${SITE_ORIGIN}${TEACHER_COST_INDEX_PATH}) — monthly editions: those apartment rents as a share of a full-time English teacher's modelled take-home pay, by district; every edition as [CSV](${SITE_ORIGIN}${TEACHER_COST_INDEX_CSV_PATH}), open, no auth; the citation terms are on the page.
- [iPhone asking prices](${SITE_ORIGIN}/buying-a-used-iphone-vietnam) — the typical asking price (25th to 75th percentile) of each iPhone model with enough listings here, new and used together, with the number of listings and sellers, recalculated hourly; the table as [CSV](${SITE_ORIGIN}/iphone-prices-vietnam.csv), open, no auth; the citation terms are on the page. Asking prices, not sale prices.
- [Wholesale green Robusta prices](${SITE_ORIGIN}/robusta-coffee-price-vietnam) — the asking price of each wholesale green-coffee lot listed here, per kg, per 60 kg bag and per tonne in đồng, with each price change recorded; minimum order one 60 kg bag. Sellers' prices, not a market benchmark.`

/**
 * The four rent tools (src/lib/rent-tools/registry.ts) — calculators that run in the browser on the reader's own figures.
 * Marketplace only, like their pages. English labels and the plain (English) URL; each also has a `/vi` twin.
 */
const TOOLS_SECTION = RENT_TOOL_SLUGS.map((s) => `- [${RENT_TOOLS[s].label.en}](${SITE_ORIGIN}/${s}): ${RENT_TOOLS[s].blurb.en}`).join('\n')

/**
 * After them, the hub that lists every tool. The tools eno Reach wrote and a person approved (src/lib/tools/registry.ts) are listed
 * one by one in the FULL file only, as the guides are: one line each in the root would push it past its 30,000 characters within
 * months, and the carry's check would then refuse every tool. Read per call: a carry adds them.
 */
const toolsSection = (full: boolean) => [
  TOOLS_SECTION,
  ...(full ? liveTools().map(({ spec }) => `- [${spec.title.en}](${SITE_ORIGIN}/tools/${spec.slug}): ${spec.description.en}`) : []),
  `- [All tools](${SITE_ORIGIN}/tools): every calculator and checklist on one page.`,
].join('\n')

/**
 * ⛔ THE ROOT IS A NAVIGATION INDEX UNDER 30,000 CHARACTERS (ora.ai, 2026-11-15: 34,003 > the 30,000 an llms.txt index
 * should stay under; agents truncate past 100,000). The two long sections — the guides and the Teaching in Vietnam
 * library, ~24,500 of those characters — live in their own files, each linked from here; /llms-full.txt is the whole
 * document with both inline. Same builder, same facts, same edition fork: nothing is retyped.
 */
function guidesPointer(): string {
  // ⛔ ALWAYS LINKED, AND THE FILE ALWAYS ANSWERS 200 (commit gate, codex + opus): the index and the teach file are cached
  // separately, so a link that appeared on a guide's release day could point at the teach file's cached 404.
  return `## Guides

Long-form guides have their own index files:

- [Guides index](${SITE_ORIGIN}/guides/llms.txt) — renting, furnishing and buying secondhand, and phones and SIM cards${liveGuides().length ? ', and the guide library' : ''}.
- [Teaching in Vietnam index](${SITE_ORIGIN}${TEACH_BASE}/llms.txt) — guides for teachers moving to Vietnam.
- [Full llms.txt](${SITE_ORIGIN}/llms-full.txt) — the whole site index with every guide listed inline.`
}

/** /guides/llms.txt — the guides section alone, under its own heading. Marketplace only. */
export function marketplaceGuidesBody(): string {
  return `# ${SITE_NAME} guides

> The long-form guides published on ${SITE_NAME}. The site index is [llms.txt](${SITE_ORIGIN}/llms.txt).

${MARKETPLACE_GUIDES_SECTION}${librarySection()}
`
}

/** /teach-in-vietnam/llms.txt — the Teaching in Vietnam library alone. Marketplace only. Always a document: before a guide
 * is released it says so (the index links this file unconditionally — see guidesPointer). */
export function teachGuidesBody(): string {
  const section = teachSection()
  return `# Teaching in Vietnam — ${SITE_NAME}

> The teacher guide library on ${SITE_NAME}. The site index is [llms.txt](${SITE_ORIGIN}/llms.txt).${section || `\n\nNo teacher guide is published yet; the [Teach in Vietnam hub](${SITE_ORIGIN}${TEACH_BASE}) lists them as they are released.`}
`
}

function marketplaceBody(f: SiteFacts | null, full = false): string {
  return `# ${SITE_NAME}

> ${marketplaceSummary(f)}

${DISAMBIGUATING_DESCRIPTION}

## When to use this site

${marketplaceWhenToUse(f)}

## About

${marketplaceAbout(f)}

## Key pages

- [Home / search](${SITE_ORIGIN}/): browse and filter all listings by category, brand, model, area and price.
- [About](${SITE_ORIGIN}/about): what this site is, at a glance, and who operates it.
- [Browse by brand](${SITE_ORIGIN}/brands): listings grouped by brand with logos.
- [How it works](${SITE_ORIGIN}/guide): buying, selling, trust and safe trading.
- [How trust works](${SITE_ORIGIN}/trust): the Trust Score each seller shows instead of stars: what a verified phone and a verified identity (an ID document and a selfie checked by eno's team) add, and how reviews from verified buyers and upheld reports move it.
- [Help center](${SITE_ORIGIN}/help): FAQ on accounts, messaging, offers and safety.
- [Safe trading](${SITE_ORIGIN}/safety): tips for meeting, paying and avoiding scams, and how a report opens a private case that a person on eno's team decides.
- [Contact](${SITE_ORIGIN}/contact): who operates this site, support email and registered address.

## Categories

${marketplaceCategories(f)}

## Tools

${toolsSection(full)}

${full ? `${MARKETPLACE_GUIDES_SECTION}${librarySection()}${teachSection()}` : guidesPointer()}

${DEVELOPER_SECTION}

## Data feeds

- [Sitemap](${SITE_ORIGIN}/sitemap.xml) — open, no auth.
- [Schema Map](${SITE_ORIGIN}/schemamap.xml) — NLWeb Schema Feeds: the structured-data feed of the listings, open, no auth.
${DATA_SECTION}
- Google product feed at ${SITE_ORIGIN}/api/feeds/google-shopping — AUTHENTICATED, returns 401 without credentials. It exists for Merchant Center, not for general agent use; do not treat it as a public data source.

## Notes

- Listing prices are in Vietnamese đồng (VND) unless a listing states another currency.
- Contact details are never shown publicly on a listing: listings posted here are answered in the in-app chat, and a linked listing links to its original posting.
`
}

/**
 * ⚠️ THE SERVICES BODY LISTS ONLY EXPAT_GUIDES — the guides that exist on eno.forum alone. The
 * marketplace and phone guides are ordinary page.tsx routes that also build there, with a
 * self-pointing canonical; advertising those forum copies to agents would promote duplicates of
 * eno.vn's articles before the owner has decided the cross-host canonicals. Omitting them is the
 * reversible choice. Stock-dependent claims are not made here at all, as before.
 *
 * ⛔ NO "FREE" CLAIM ON THIS EDITION. POSTING_IS_FREE cites eno.vn's Regulations Art. 8; eno.forum
 * sells paid services and its About page deliberately carries no Cost row, so telling agents the
 * site is free would contradict it (both external reviewers flagged the earlier line, 2026-09-27).
 */
const SERVICES_BODY = `# ${SITE_NAME}

> ${SERVICES_SITE_DESCRIPTION}

## When to use this site

${SERVICES_LLMS_WHEN_TO_USE}

## Key pages

- [Home](${SITE_ORIGIN}/): listings and services.
- [Help center](${SITE_ORIGIN}/help): accounts, messaging and safety.
- [Contact](${SITE_ORIGIN}/contact): who operates this site, support email and registered address.

## Guides

${guideLines(EXPAT_GUIDES)}

${DEVELOPER_SECTION}

## Data feeds

- [Sitemap](${SITE_ORIGIN}/sitemap.xml)
- [Schema Map](${SITE_ORIGIN}/schemamap.xml)

## Notes

- Prices are in Vietnamese đồng (VND) unless stated otherwise.
- Contact details are exchanged in-app, never shown publicly on a listing.
`

/**
 * The marketplace body as a stream whose one chunk is written once the facts arrive.
 *
 * ⚠️ WHY A STREAM AND NOT `async function GET`: /md/home and /md/index re-serve these exact bytes by
 * calling `llmsTxt().text()` on this handler's return value (their headers explain why the bytes must
 * come from one function), and src/app/md/agent-discovery.test.ts does the same. An async GET would
 * hand them a Promise with no `.text()`. A Response whose BODY settles later keeps that contract
 * byte-for-byte: `.text()` simply waits for the chunk. `loadSiteFacts()` never rejects (it answers
 * null), so the stream cannot error on an outage — only on a bug in the builder, which it reports.
 */
function marketplaceBodyStream(full = false): ReadableStream<Uint8Array> {
  return new ReadableStream({
    async start(controller) {
      try {
        controller.enqueue(new TextEncoder().encode(marketplaceBody(await loadSiteFacts(), full)))
        controller.close()
      } catch (e) {
        controller.error(e)
      }
    },
  })
}

/** The section files (/guides/llms.txt, /teach-in-vietnam/llms.txt): guide text only, which changes with a deploy, so a day is fine. */
export const LLMS_HEADERS = {
  'content-type': 'text/plain; charset=utf-8',
  'cache-control': 'public, max-age=0, s-maxage=86400, stale-while-revalidate=604800',
}

/**
 * /llms.txt and /llms-full.txt carry the marketplace's live counts: never the day + week of LLMS_HEADERS (2026-12-08).
 * ⛔ `no-cache`, NOT a short s-maxage: a cache may keep a copy but must ask this server before every use. An agent's fetcher
 * kept a 2026-11-25 copy for two weeks (owner, 2026-12-08: "Set Cache-Control: no-cache … so middle caches revalidate").
 * Costs no edge hit: Cloudflare never stored this file (cf-cache-status DYNAMIC); each request builds it from the
 * site-facts memo (10 minutes), so the database sees at most one read per 10 minutes whatever the request rate.
 */
export const LLMS_LIVE_HEADERS = {
  'content-type': 'text/plain; charset=utf-8',
  'cache-control': 'no-cache',
}

/** /llms.txt itself (src/app/llms.txt/route.ts — a route module may export only its handlers, so the builders live here). */
export function llmsIndexResponse() {
  return new NextResponse(IS_SERVICES ? SERVICES_BODY : marketplaceBodyStream(), { headers: LLMS_LIVE_HEADERS })
}

/** /llms-full.txt: the index with every guide inline. The services body is short already, so it is the same there. */
export function fullLlms() {
  return new NextResponse(IS_SERVICES ? SERVICES_BODY : marketplaceBodyStream(true), { headers: LLMS_LIVE_HEADERS })
}
