# HTTP contract

What a server answering for eno.vn must do, taken from the TypeScript app. Both servers are tested against these files.

⛔ Before a group of `rust/routes.toml` is switched on: `bun scripts/contract/export.ts --check --strict` must pass, and the files its routes
read go into `READS` in `scripts/contract/export.ts` (the check refuses a group that is on without them). Until then a difference is only a note; in the files
a guide or tool carry changes (`CONTENT` there) it always is.

| File | Holds | Made by |
|---|---|---|
| `http.json` | security and other headers per path pattern (the last matching rule wins), redirects, rewrites, the Markdown `Accept` pattern; with each rule the expression Next compiles it to (`regex`, `params`) | export |
| `guard.json` | write origins, app CORS, edge-secret exemptions, iOS gates, host labels, the site's own files, the proxy's matcher | export |
| `guard-cases.json` | request in, decision out, from the real proxy; client address and limiter key cases | export |
| `languages.json` | languages, folders, `/vi` rules | export |
| `content-lists.json` | what grows with new guides and pages: reserved handles, pinned guide languages, guide redirects, the page lists taken out of patterns (`<page list N>`) | export |
| `errors.json` | error codes; the exact answers of the shared `route()` wrapper | export |
| `agents-md.json` | the words of `GET /agents.md`, with the site's address and the tool list left open | export |
| `rate-limits.json` | every limiter call: bucket, key expression, limit, window, strict | export |
| `rum.json` | what a page-speed beacon may name and measure: pages, metrics, places, limits. Rust holds them as constants, tests compare them | export |
| `geo.json` | provinces, wards, curated districts and the numbers of the geo routes | export |
| `concierge-lexicon.json` | what the concierge says in fixed words and the word lists that screen it, in its nine languages besides English (`src/lib/concierge/i18n/lexicon.ts`, itself generated) | export |
| `vi-restore.json` | the tables that put the marks back on Vietnamese typed without them | export |
| `one-tap.json` | the sentences eno offers for one tap, in both languages | export |
| `partner-stores.json` | the shops whose offers are imported, and how each is read | export |
| `iso-alpha3.json`, `vn-banks.json` | country codes; Vietnamese banks | export |
| `electronics-specs.json` | the device facts a listing can have, and their values | export |
| `landing-targets.json` | what the rail of each landing page selects by, from every `landing-target.ts` | export |
| `robots-txt.json`, `pricing-md.json` | the answers of `/robots.txt` and `/pricing.md`, with the site's address left open | export |
| `regulations-change-log.json` | Article 17's change log, both languages | export |
| `openapi.json`, `openapi-sandbox.json` | the partner API's OpenAPI documents, `SPEC` and `SANDBOX_SPEC` of `src/app/api/v1/openapi.json/route.ts`; served without the line breaks | export |
| `language-names.json`, `i18n.json` | each language's names and locale; translation instructions, place names and portable words of `src/lib/i18n` | export |
| `taxonomy.json` | categories, facets and their words; the newest model year is 0, the server puts it in | export |
| `rental-size-pages.json` | the rentals pages by district and bedrooms, and the shop whose homes are for Vietnamese tenants only | export |
| `rental-journey.json` | the districts a renter reads as near, by district | export |
| `listings-districts.json`, `teacher-places.json`, `search-synonyms.json` | districts and their spellings; provinces, cities and cover areas; the words a search also means | export |
| `guides-edition.json`, `guides.json`, `teach-guides.json` | the words no guide may have; the registries of the guides, without their bodies. They change with every guide carry | export |
| `tools-registry.json`, `tools-content.json`, `tools-links.json` | the generated tools, their reviews and the pages they may link. They change with every tool carry | export |
| `calls-protocol.json` | what phones and server agree on in a call: states, end reasons, limits, the fixed words of a call card | export |
| `classroom-constants.json` | the classroom's closed lists, limits and what its vendors cost. Rust holds them as constants, tests compare them | export |
| `classroom-texts.json` | the consent texts of the classroom, whose hashes go into the records; the sentences of a voice recording | export |
| `email-sender.json` | who every mail names as its sender | export |
| `small-lists.json`, `retired-imports.json`, `seats-and-shelves.json`, `signup-prompt.json`, `site-identity.json`, `itinerary-data.json` | short lists and texts of one module each: eno's own shops, the emoji a message can be answered with, campaigns that may be imported, the app stores' review logins (as hashes) and the shelves no list offers, the words a sign-up beacon may count, what the site says about itself to machines, the trip planner's tables. Where Rust holds one as constants, a test compares them | export |
| `feed.json`, `geo-places.json`, `gone-listing-ids.json`, `help-topics.json`, `hcmc-old-wards.json` | the patterns that file a partner's product and the feed's seats; places and their coordinates; listings hidden for good; help topics; the wards before 2025 | export |
| `marketplace-guides.json`, `page-pictures.json` | the guides with a page of their own at the top of the site; the names on guide cards and charts. They change with a guide carry | export |
| `watermark.json` | the outline of the eno.vn mark and its measured box. A Rust test compares the box with the constants | export |
| `phone-guides.json` | the buying guides for phones, each with its twin in the other language. They change with a guide carry | export |
| `mcp-skills.json` | the skills the MCP server at `/api/mcp` offers: text, digest and size | export |
| `teacher-names.json` | countries and languages as Intl names them on the live image, in English and Vietnamese; written anew only on Linux | export |
| `publish-refusals.json`, `sandbox.json` | why a listing is refused, as partners read it; the sample data of the partner API's sandbox | export |
| `auth-md.json`, `vertex-search.json` | the answer of `GET /auth.md`, with the site's and the MCP server's address left open; the preamble the AI search sends with every concierge question | export |
| `district-words.json`, `job-listing.json` | the words by which a search is read as a district; the job boards, their places and the screen of a hiring post's text | export |
| `llms-txt.json` | the long texts of `/llms.txt` and its section files, with the site's address left open. Its guides section changes with a guide carry | export |
| `mt-job.json` | the patterns and word lists by which the daily listing translation judges a text and its translation | export |
| `classroom-tutor.json` | what the tutor is told and must answer for one turn: instruction, rules, both shapes of the answer | export |
| `classroom-room-check.json` | what the two models are told and must answer for a room picture that a teacher uploads | export |
| `classroom-persona.json` | what the model is told when it drafts an avatar's persona, and the shape of its answer | export |
| `classroom-report.json` | what the model is told before it writes the report of a practice session, the shape of its answer, and the ready-made avatars | export |
| `concierge-brief.json` | what the concierge's model is told and the shape of its answer, for both brains (the order of the keys counts); the shelves it may open. The newest model year is `{MAX_YEAR}`, the server puts it in | export |
| `promo-slides.json` | the slides of the home banner: where each leads, its picture for phones, the texts for it and the advertiser | export |
| `mt-words.json` | the units, currencies, forbidden words and word lists by which that translation judges the newer listing languages | export |
| `ad-banned.json`, `admin-macros.json` | the word lists and patterns of the advertising screen; the moderation messages a person can be sent | export |
| `brand-icons.json` | slug and title of every logo of the npm package `simple-icons`, without its drawing; changes only when that package is updated | export |
| `haga-partner.json` | the repair partner HAGA: its names, the groups its repairs are listed in, and what the first import wrote as its price lines (a frozen record) | export |
| `partner-shops.json` | the partner shops: whose unread chats eno's team counts, the page with each one's return policy, its own website | export |
| `price-rules.json` | the shelves that get a price band without a model and what it is keyed on; the version of the price-alert notice. Rust holds them as constants, tests compare them | export |
| `teacher-photo-check.json`, `listing-photo.json` | what the AI is told before it looks at a teacher's profile photo or a listing's photo, the shape of its answer, and what the seller is told | export |
| `chat-lines.json`, `dispute-copy.json` | the lines the server writes into a chat; what a dispute case tells the people in it | export |
| `publish-words.json`, `product-feed.json` | the words that keep a listing from being published; Google's category of each shelf and what stays out of the product feed | export |
| `picker-provinces.json`, `compliance-texts.json` | the provinces of the picker with their official codes; the seller's declaration and the answers to a refused publishing | export |
| `teacher-import.json` | what the model is told before it reads a teacher's CV, and the shape its answer must have | export |
| `enforcement-notices.json` | what a seller is told about each step of the enforcement ladder | export |
| `severe-abuse-words.json` | the words of severe abuse no text on the site may have, by kind, and those that count only with their accents | export |
| `guide-tickets.json` | the tour or ticket under a travel guide, by guide; constants in Rust, and a test compares them | export |
| `teacher-import-notice.json` | the words beside "Read my CV", whose hash goes into the consent record | export |
| `teacher-bio.json` | what the model is told before it rewrites a teacher's About text, and what is added after an answer that was no good | export |
| `teacher-bio-notice.json` | the words beside "Improve with AI", whose hash goes into the consent record | export |
| `ui-strings.json` | every English text of the interface, as the nightly translation job reads it. It changes with the site's wording | export |
| `model-lineage.json`, `school-logos.json` | the lines and spellings of each brand's models; the logo tiles of the schools. Both from generated files | export |
| `moderation-prompt.json` | what the AI is told before it judges a listing, in the three pieces around the words of the caller and the seller; the server writes the title and the description as JSON text, quotes included | export |
| `ai-review-prompt.json` | what the AI is told before it reads the evidence of a reported case; the evidence follows it | export |
| `concierge-guards.json` | the patterns and words no sentence of the concierge may hold, the asks it answers with a fixed line, those lines in every language, and its face | export |
| `ad-review.json` | what the picture of a shop's own ad is judged by beside the rules for listings; its hash is part of the review key, so every character counts | export |
| `a2a-card.json` | the A2A agent card, with the site's address, its name and the company left open | export |
| `odp.json` | the ODP service document and the words of eno.vn's own offering, with the address, the prices and the days left open | export |
| `ucp-mcp-tools.json` | the tools of `/api/ucp/mcp` | export |
| `webmcp.json` | the fixed parts of `/webmcp.js` around the lines of the read tools | export |
| `coffee-rows.json` | which line of the supplier's sheet belongs to which green-coffee listing | export |
| `copy-rules.json` | the wording that running code refuses: retired claims and the words for teachers | export |
| `trustpilot-invite.json` | the one bell that asks an account for a review on Trustpilot: words, link, first day and the most a run | export |
| `zalo-invite.json` | the one-time "Zalo for urgent cover" invite: titles and texts, with the name left open | export |
| `ad-offer.json` | a shop's own ads: what the review asks, why it refuses in both languages, the fixed texts of the offer and of its payment request, with the site's address left open. The hash of the questions is part of the review key, so the order of their keys counts too | export |
| `job-dms-invite.json` | the bell that tells a teacher once about job messages in eno chat, in both languages | export |
| `reported-content.json` | what the author of a removed review, comment or post is told, in both languages | export |
| `call-telemetry-cases.json` | judged call measurements; `src/lib/calls/telemetry.contract.test.ts` holds the TypeScript to them too | recorded |
| `job-reply-cases.json` | replies of teachers to the jobs desk, and whether each is a stop, a wish to go on, or perhaps a stop; `src/lib/teachers/job-dms/replies.contract.test.ts` holds the TypeScript to them too | recorded |
| `sources.json` | a fingerprint, without comments, of each ported route file and the library files it runs. When one changes, `--check` names the Rust file that must follow; then export again | export |
| `geo-cases.json` | made-up requests, outside answers and rows in; the answer, calls and stored row of the TypeScript handlers out. `rust/crates/eno-geo/tests/cases.rs` replays them | export |
| `documents.json` | answers that depend on nothing in the request, as the route gives them | export |
| `robots-txt.json`, `pricing-md.json`, `auth-md.json` | the answers of `/robots.txt`, `/pricing.md` and `/auth.md`, with the site's (and the MCP server's) address left open | export |
| `openapi.json` | the partner API's OpenAPI document, `SPEC` of `src/app/api/v1/openapi.json/route.ts`; served without the line breaks | export |
| `promo-slides.json`, `app-page.json` | the slides of the apps' home banner; the words of the page at `/app` in each language | export |
| `fixed-answers.json` | the answers of `/ads.txt`, `/app-ads.txt` and `/schemamap.xml`, which a Rust test holds its own to | export |
| `cases/`, `upstream/`, `fixtures/` | runner cases, recorded outside answers, table rows | by hand |

    bun scripts/contract/export.ts             # write; run it when the check below fails, then review the diff
    bun scripts/contract/export.ts --check     # exit 1 when a rule and the code differ; rust.yml runs this
    bun scripts/contract/ci.ts                 # the same for ci.yml: only a warning while no group in rust/routes.toml is on
    bun scripts/contract/export.ts --check --strict   # exit 1 for content and unused limits too
    bun test ./scripts/contract/contract.test.ts
    bun scripts/contract/local.ts              # every case, TypeScript against TypeScript, nothing live behind it
    bun scripts/contract/local.ts --rust       # TypeScript against rust/ for every address in rust/routes.toml
    bun scripts/contract/local.ts --guard      # guard-cases.json against a running server
    bun scripts/contract/local.ts --serve      # keep one TypeScript server up and print what a second server needs
    bun scripts/contract/run.ts <A> <B> rust/contract/cases/geo-fx.json --upstream-a=<url> --upstream-b=<url>

A plain `--check` names, but passes, a change in `content-lists.json`, `guides.json`, `teach-guides.json`, `marketplace-guides.json`,
`phone-guides.json`, `page-pictures.json`, `tools-registry.json`, `tools-content.json`, `model-lineage.json`, `school-logos.json` and `ui-strings.json`, in the guides section of `llms-txt.json`, and in a limit whose bucket no Rust source writes as a string. Once a
route with a limit is ported, that limit is a rule. The crate `eno-guard` compiles `guard.json`, `http.json`, `errors.json` and
`content-lists.json` in, so export again when you build for a release.

`local.ts` runs one Next server at a time. It needs `initdb` and `pg_ctl`, makes its own database per side, and at the end stops both and removes the
database (Next's build folders stay). `fetch()` reaches only the recorded answers. It covers `/api` and `/.well-known`, not pages. It refuses to start beside a `.env`.

With `--rust` both sides use the Postgres 17 of `scripts/db-gate/pg.sh` (start it and build `template-public.sh` first), Rust with its own login and
`scripts/db-gate/grants.toml`; at the end the rows and rate-limit counts left in the two databases are compared as well.
A case file with `"database": "away"` runs on a server whose database nobody answers for, one with `"google": "no key"` on a server
without `GOOGLE_MAPS_API_KEY`.
An answer in `upstream/` may also be raw bytes, late, or cut off: `lib/upstream.ts` has the fields.

`Math.cos` differs between macOS and Linux in the last digit of about one value in 50 (Bun and Rust agree on each). If CI finds a circle in
`geo-cases.json` that is off by that digit, export on Linux.

For a far larger set than `geo-cases.json`: `bun scripts/contract/geo-cases.ts <file> 1200`, then `ENO_GEO_CASES=<file> cargo test -p eno-geo --test cases`.

To test another server: `--serve`, start it with B's database and `<B's upstream>/<fx|nominatim|google|photon>` as the base
address of each outside service, then `run.ts` with A's address and its own. Restart both for every run: the cases build on each other.
Settings used: edge secret `contract-edge-secret`, Google key `contract-google-key`, `APPLE_TEAM_ID=CONTRACT00`.

## Case files

A file has `cases` and, for all of them, `host`, `headers`, `allow`, `ignoreHeaders`, `bytes`. A case has `name`, `path`, `status`
(what A must answer) and may have `method`, `headers`, `body`, `repeat`, `pauseMs`, `upstream`, `calls`, `repeats` (the same call twice in a row counts as one: `A` for TypeScript, `both` for Rust too), `allow`.

- Compared: status, all headers but the transport ones (`lib/compare.ts` TRANSPORT), Set-Cookie, body, and the calls made to outside services.
- JSON is compared by value and by key order; with `"bytes": true` also byte by byte. Anything else by bytes.
- A difference is accepted only through `allow`: `{"at": "$.rows[*].at", "as": "iso-time", "why": "…"}`. Also `header:<name>`, `cookie:<name>`,
  and `{"at": "text", "pattern": "…"}`. Shapes: `iso-time`, `http-date`, `unix-seconds`, `uuid`, `integer`; both sides must have the shape.
  `short-browser-life` is no shape: B's `cache-control` must be A's with at most 60 seconds in browsers and nothing stale, and B must send A's
  own value as `cloudflare-cdn-cache-control`. Cloudflare takes that header out, so ask B at its own port, not through Cloudflare.
- `ignoreHeaders` needs a `why` for each name.

A live server (anything but this machine; the box's ports 3001, 3003 and 3013 count as live) gets only GET and HEAD, no cookies or keys, and of
`/api` only the paths in `lib/safety.ts` LIVE_API. One refused case stops the run before its first request.
