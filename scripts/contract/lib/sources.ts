// A fingerprint of the TypeScript behind each ported route. The recorded cases ask fixed questions, so they do not notice a new query
// parameter, or two limits that changed places; this notices every change of the code, and says which Rust file to look at.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import ts from 'typescript'
import { ROOT } from './env'
import { parse, resolveModule } from './source'

const GEO = 'rust/crates/eno-geo/src'
const CRATES = 'rust/crates'
const FEEDS = `${CRATES}/eno-pages/src/routes/feeds`
const PAGES = 'rust/crates/eno-pages/src/routes'
const AGENTS = 'rust/crates/eno-agents/src/routes'
const COUNTERS = 'rust/crates/eno-metrics/src/routes'
const LISTINGS = 'rust/crates/eno-listings/src/routes'
const SCHOOLS = 'rust/crates/eno-schools/src/routes'
const TEACHERS = 'rust/crates/eno-teachers/src/routes'
const AUTH = 'rust/crates/eno-auth/src/routes'
/** What decides which listings a public read shows, what their cards say, and in which language. */
const CARDS = ['affiliate-commission', 'client-ip', 'detect-lang', 'edition', 'edition-scope', 'eno-run-sellers', 'i18n/langs', 'import-sellers', 'in-app-listing', 'job-pay-label',
  'linked-seller', 'price-unit', 'rental-facts', 'serialize', 'stale', 'storefront-avatar', 'translate'].map((name) => `src/lib/${name}.ts`)
const V1_STATUS = ['src/app/api/v1/status/route.ts', ...['api/auth', 'api/discovery-links', 'api/oauth', 'api/respond', 'client-ip', 'edition'].map((name) => `src/lib/${name}.ts`)]
/** Who calls with an API key, and how the partner API answers. */
const KEYS = ['api/auth', 'api/discovery-links', 'api/respond', 'client-ip'].map((name) => `src/lib/${name}.ts`)
/** The search tools, which both MCP servers have, and what /api/mcp says. The tools that Rust hands on (chat, ads, documents) are in the exported lists. */
const MCP_SEARCH = ['src/app/api/mcp/search/tools.ts', 'src/app/api/listings/feed-payload.ts', 'src/app/api/listings/feed-query.ts', 'src/app/[lang]/listings/[id]/(pdp)/get-listing.ts',
  ...['affiliate-commission', 'client-ip', 'detect-lang', 'edition', 'edition-scope', 'eno-run-sellers', 'goplus-listing', 'mcp/apps', 'price-unit', 'rental-facts', 'search-match', 'search-synonyms', 'serialize', 'strip-md', 'vehicle-rental-listing'].map((name) => `src/lib/${name}.ts`)]
const MCP = [...MCP_SEARCH, ...KEYS, ...['api/publish-blocked-message', 'listing-analytics', 'listing-removed', 'mcp-registry', 'mcp/all-tools', 'mcp/arg-names', 'mcp/modern', 'mcp/read-capped', 'mcp/skills', 'mcp/surfaces', 'mcp/tool-types', 'mcp/tools', 'storefront-gone'].map((name) => `src/lib/${name}.ts`)]
const V1_LISTING = ['api/pagination', 'listing-removed', 'price-unit', 'serialize', 'stale', 'storefront-avatar'].map((name) => `src/lib/${name}.ts`)
/** A listing sold, hidden or deleted: scripts/rust-login-own-listings.sql. Of src/lib/core/listings.ts, which changes often, only the functions it follows. */
const TAKEDOWN = [...['setStatusCore', 'deleteHoldReason', 'deleteListingCore', 'hideInsteadOfDelete'].map((name) => `src/lib/core/listings.ts#${name}`), ...['compliance/audit', 'core/listing-effects', 'core/listing-tombstone', 'delete-hold-copy', 'listing-owner'].map((name) => `src/lib/${name}.ts`)]
/** Who asks, and what decides which threads a person is shown. */
const WHO = ['admin', 'auth-policy', 'supabase/server', 'supabase/server-fetch'].map((name) => `src/lib/${name}.ts`)
/** How the kinds of a photo and a clip are told, where they are kept, and whose they are. */
const FILES = ['api/handler', 'core/media', 'core/video-owner', 'ratelimit', 'supabase-admin'].map((name) => `src/lib/${name}.ts`)
const THREADS = ['app-review-gates', 'edition', 'edition-scope', 'support-thread', 'user-blocks'].map((name) => `src/lib/${name}.ts`)
/** What the feed's filters, counts, order and cards are made of. */
const FEED = [...CARDS, ...['answer', 'payload', 'query'].map((name) => `src/app/api/listings/feed-${name}.ts`), ...['keyword-rank', 'ranked-page', 'semantic-rank'].map((name) => `src/app/api/listings/${name}.ts`),
  ...['ads/creative-gate', 'ads/review-jev', 'ads/serve', 'app-review-gates', 'attr-match', 'category-id', 'core/related-rail', 'core/trending-rail', 'district-canonical', 'district-match', 'district-query', 'district-slug', 'electronics-specs', 'facet-counts', 'facet-tokens', 'feed-diversity', 'feed-model',
    'feed-window', 'fold', 'geo', 'geo-radius', 'hidden-sellers', 'home-facts', 'job-pay-first', 'job-pay-param', 'listing-condition', 'listing-ids', 'live-brands', 'map-area', 'map-points', 'multi-facet', 'posted-filter', 'price-histogram', 'province-match', 'ranking', 'ranking-formula',
    'rental-homes', 'rental-places', 'rental-sheet', 'search-match', 'search-synonyms', 'spell-correct', 'taxonomy', 'teachers/card-proof', 'text-relevance', 'video-filter', 'ward-areas', 'word-drop'].map((name) => `src/lib/${name}.ts`)]
/** What a teacher shares in a chat, and who is refused it. */
const SHARED = ['api/handler', 'enforcement', 'review-seat-accounts', 'teachers/share', 'user-blocks'].map((name) => `src/lib/${name}.ts`)
/** The steps of a sign-in that make no session. */
const CARRY = ['src/components/teachers/teacher-form-rules.ts', 'src/lib/api/handler.ts', 'src/lib/auth/carry.ts']
const HANDOFF = ['api/body', 'auth/handoff', 'client-ip', 'ratelimit'].map((name) => `src/lib/${name}.ts`)
const CRON = ['src/lib/api/dry-run.ts', 'src/lib/api/handler.ts']
const UCP_CHECKOUT = [...MCP_SEARCH, ...['ads/bank', 'ads/bank-config', 'ads/bank-periods', 'ads/book', 'api/oauth', 'mcp/read-capped', 'ssrf', 'ucp/ad-item', 'ucp/agent', 'ucp/checkout', 'ucp/checkout-http', 'ucp/idempotency', 'ucp/vietqr-handler'].map((name) => `src/lib/${name}.ts`)]
/** How the sitemap of the pages is made. The guides, tools and help texts it lists are content: READS in ../export.ts. */
const SITEMAP_PAGES = ['src/app/sitemaps/pages.xml/build.ts', 'src/app/[lang]/hcmc-rent-index/load-rent-index.ts', 'src/app/[lang]/iphone-18-vietnam/lowest-prices.ts', 'src/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices.ts', 'src/components/marketplace/seo-landing-where.ts',
  ...['housing-vietnam-expats', 'jobs-vietnam-expats', 'moving-sales-vietnam', 'wholesale-green-coffee-vietnam'].map((name) => `src/app/[lang]/${name}/landing-target.ts`),
  ...['attr-match', 'district-canonical', 'district-page-base', 'district-rent-cells', 'district-slug', 'edition', 'edition-scope', 'index-floor', 'lang-pinned', 'model-pages', 'province-match', 'rent-tools/registry', 'rental-buildings', 'rental-cities', 'rental-places', 'rental-size-pages', 'goplus-seller', 'retired-categories', 'schools/queries', 'sitemap', 'storefront', 'teacher-cost-index', 'teacher-cost-index-editions', 'teachers/constants', 'vehicle-hubs'].map((name) => `src/lib/${name}.ts`)]
/** The files of /sitemaps/[file] that are cut from the pages: one for each live language folder, and Bing's. */
const SITEMAP_FOLDERS = ['ru', 'ko', 'fr', 'zh-hans', 'zh-hant', 'ja', 'km', 'ms', 'th', 'hi', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he', 'bing-folders']
/** A call from the ringing on: the row, who may do what with it, and the line it leaves in the chat. */
const CALL = ['api/handler', 'calls/card-text', 'calls/protocol', 'calls/server/cards', 'calls/server/config', 'calls/server/events', 'calls/server/finish', 'calls/server/http', 'calls/server/relay', 'calls/server/session', 'calls/types', 'kyc/identity', 'user-blocks'].map((name) => `src/lib/${name}.ts`)
/** Who may be in a call, asked anew while it goes on. */
const MAY_CALL = ['calls/server/eligibility', 'edition-scope', 'enforcement', 'ios-hide-visa-server', 'rental-check/desk-ids', 'review-seat-listings', 'support-thread', 'teachers/constants', 'teachers/job-dms/constants', 'thread-kind'].map((name) => `src/lib/${name}.ts`)
/** The site's address, its name and its company, for a document that names them. */
const SITE = ['api/oauth', 'edition', 'site-legal'].map((name) => `src/lib/${name}.ts`)
/** A question to a model: who may ask, and which model. */
const AI = ['ai/claude-first', 'ai-guard', 'client-ip', 'gemini', 'gemini-model', 'ratelimit'].map((name) => `src/lib/${name}.ts`)
/** The papers of a seller, and what is decided from them. */
const IDENTITY = [...WHO, ...['api/handler', 'edition', 'identity/challenge', 'kyc/identity', 'kyc/person-gate', 'ratelimit'].map((name) => `src/lib/${name}.ts`)]
const PAPERS = [...IDENTITY, ...['business-verification', 'business-verification-store', 'core/business-verification-service', 'tax-lookup'].map((name) => `src/lib/${name}.ts`)]
/** What a partner writes: who may publish, what is refused, and what follows a change. */
const V1_WRITE = ['ad-banned', 'ai-moderation', 'api/idempotency', 'api/publish-blocked-message', 'compliance/account-state', 'compliance/publish-block-response', 'compliance/seller-publish-gate', 'core/listing-effects', 'core/media', 'core/storage-tombstones', 'duplicate-guard', 'enforcement', 'feed-text', 'image-provenance', 'job-listing', 'licence-check-copy', 'licence-stamp', 'listing-condition', 'listing-guard', 'listing-image', 'listing-photo-pass', 'listing-photo-refusal', 'meta-capi', 'publish-guard', 'ranking', 'released-charge-copy', 'released-charge-gate', 'review-seat-accounts', 'ssrf', 'syndicate', 'translate', 'vertex-search', 'webhooks'].map((name) => `src/lib/${name}.ts`)
const V1_MANY = [...V1_WRITE, 'src/lib/core/bulk.ts', 'src/lib/core/read-capped.ts', 'src/lib/image-hash-url.ts']
/** What a teacher sets up for the classroom. */
const CLASSROOM = [...WHO, 'src/lib/api/handler.ts', ...['avatar', 'config', 'constants', 'guards', 'http', 'persona', 'tutors', 'voices'].map((name) => `src/lib/classroom/${name}.ts`)]
const OWN_VOICE = [...CLASSROOM, ...['audit', 'notices', 'own-voice', 'own-voice-script', 'pace', 'quiet-error', 'session-voice', 'soniox', 'soniox-tts', 'soniox-voices', 'speech-local', 'voice-stt', 'wav'].map((name) => `src/lib/classroom/${name}.ts`)]
/** Every address of rust/routes.toml: its route under src/app, and the Rust file that answers instead. */
const PORTED: Record<string, { route: string; rust: string; only?: string[] }> = {
  // The Markdown pages (job md-pages). Words that a carry changes are in the JSON of rust/contract; here is the code behind them.
  '/agents.md': { route: 'md/agents', rust: `${AGENTS}/md_agents.rs`, only: ['src/lib/agent-skills.ts', 'src/lib/mcp-registry.ts', 'src/lib/mcp/surfaces.ts', 'src/app/md/markdown-response.ts'] },
  '/md/agents': { route: 'md/agents', rust: `${AGENTS}/md_agents.rs`, only: ['src/lib/agent-skills.ts', 'src/lib/mcp-registry.ts', 'src/lib/mcp/surfaces.ts', 'src/app/md/markdown-response.ts'] },
  '/index.md': { route: 'md/index', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts', 'src/lib/site-facts.ts', 'src/lib/in-app-listing.ts', 'src/lib/edition-scope.ts'] },
  '/md/index': { route: 'md/index', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts', 'src/lib/site-facts.ts', 'src/lib/in-app-listing.ts', 'src/lib/edition-scope.ts'] },
  '/llms-full.txt': { route: 'md/llms-full', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts', 'src/lib/site-facts.ts', 'src/lib/in-app-listing.ts', 'src/lib/edition-scope.ts'] },
  '/md/llms-full': { route: 'md/llms-full', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts', 'src/lib/site-facts.ts', 'src/lib/in-app-listing.ts', 'src/lib/edition-scope.ts'] },
  '/guides/llms.txt': { route: 'md/llms-guides', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts'] },
  '/md/llms-guides': { route: 'md/llms-guides', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts'] },
  '/teach-in-vietnam/llms.txt': { route: 'md/llms-teach', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts'] },
  '/md/llms-teach': { route: 'md/llms-teach', rust: `${AGENTS}/md_llms.rs`, only: ['src/lib/llms-txt.ts'] },
  '/md/privacy': { route: 'md/privacy', rust: `${AGENTS}/md_static.rs`, only: ['src/lib/site-legal.ts', 'src/app/md/markdown-response.ts'] },
  '/md/terms': { route: 'md/terms', rust: `${AGENTS}/md_static.rs`, only: ['src/lib/site-legal.ts', 'src/lib/compliance/legal-amendment.ts', 'src/lib/compliance/legal-archive.ts', 'src/app/md/markdown-response.ts'] },
  '/md/not-found': { route: 'md/not-found', rust: `${AGENTS}/md_static.rs`, only: ['src/app/md/markdown-response.ts'] },
  '/md/home': { route: 'md/home', rust: `${AGENTS}/md_home.rs`, only: ['src/lib/home-md-listings.ts', 'src/lib/explorer-url.ts', 'src/lib/client-ip.ts', 'src/lib/edition-scope.ts', 'src/lib/in-app-listing.ts', 'src/app/md/markdown-response.ts', 'src/app/api/listings/feed-payload.ts', 'src/app/api/listings/feed-query.ts'] },
  '/md/twin': { route: 'md/twin', rust: `${AGENTS}/md_twin.rs`, only: ['src/lib/markdown-twin.ts', 'src/lib/client-ip.ts', 'src/lib/edition-scope.ts', 'src/lib/teachers/constants.ts', 'src/app/md/markdown-response.ts'] },
  // Small public and signed-in reads (job small-reads).
  '/api/categories': { route: 'api/categories', rust: `${LISTINGS}/categories.rs`, only: ['src/lib/taxonomy.ts', 'src/lib/listing-condition.ts', 'src/lib/api/handler.ts'] },
  '/api/businesses/top': { route: 'api/businesses/top', rust: `${CRATES}/eno-listings/src/routes/businesses_top.rs`, only: ['src/lib/core/business-rail.ts', 'src/lib/api/handler.ts'] },
  '/api/sellers/{id}': { route: 'api/sellers/[id]', rust: `${CRATES}/eno-browse/src/routes/sellers_id.rs`, only: ['src/lib/edition-scope.ts', 'src/lib/serialize.ts', 'src/lib/seller-metrics.ts', 'src/lib/service-deal.ts', 'src/lib/last-seen.ts', 'src/lib/business-verification.ts', 'src/lib/storefront-gone.ts', 'src/lib/storefront-avatar.ts'] },
  '/api/brand-logo/{slug}': { route: 'api/brand-logo/[slug]', rust: `${LISTINGS}/brand_logo_slug.rs`, only: ['src/lib/brand-logo-url.ts'] },
  '/api/availability/skip': { route: 'api/availability/skip', rust: `${LISTINGS}/availability_skip.rs`, only: ['src/lib/api/handler.ts'] },
  '/api/agent-search': { route: 'api/agent-search', rust: `${AGENTS}/agent_search.rs`, only: ['src/lib/agent-search.ts', 'src/lib/agent-search-intent.ts', 'src/lib/client-ip.ts', 'src/app/api/mcp/search/tools.ts'] },
  '/api/search/understand': { route: 'api/search/understand', rust: `${CRATES}/eno-concierge/src/routes/search_understand.rs`, only: ['src/lib/concierge/converse.ts', 'src/lib/concierge/page-state.ts', 'src/lib/concierge/understand.ts', 'src/lib/client-ip.ts', 'src/lib/ip-key.ts', 'src/lib/lang-pinned.ts', 'src/lib/api/handler.ts'] },
  '/api/webmcp': { route: 'api/webmcp', rust: `${AGENTS}/webmcp.rs`, only: ['src/lib/webmcp-tools.ts', 'src/lib/api/handler.ts'] },
  '/api/webmcp/used': { route: 'api/webmcp/used', rust: `${COUNTERS}/webmcp_used.rs`, only: ['src/lib/client-ip.ts', 'src/lib/consent-value.ts', 'src/lib/signup-prompt.ts#vnDay', 'src/lib/webmcp-script.ts', 'src/lib/rum/store.ts'] },
  // The sandbox of the partner API (job v1-rest).
  '/api/v1/sandbox': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/api/v1/sandbox/keys': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/api/v1/sandbox/categories': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/api/v1/sandbox/listings': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/api/v1/sandbox/listings/{id}': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/api/v1/sandbox/exports': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/api/v1/sandbox/exports/{id}': { route: 'api/v1/sandbox/[[...path]]', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_path.rs`, only: ['src/lib/api/sandbox.ts', 'src/lib/api/oauth.ts', 'src/lib/api/respond.ts', 'src/lib/api/body.ts', 'src/lib/api/api-error.ts', 'src/lib/api/discovery-links.ts', 'src/lib/client-ip.ts'] },
  '/.well-known/openai-apps-challenge': { route: 'api/well-known/openai-apps-challenge', rust: 'rust/crates/eno-server/src/documents.rs' },
  '/api/geo': { route: 'api/geo', rust: `${GEO}/units.rs` },
  '/api/geo/boundaries': { route: 'api/geo/boundaries', rust: `${GEO}/boundaries.rs` },
  '/api/geo/ward-areas': { route: 'api/geo/ward-areas', rust: `${GEO}/ward_areas.rs` },
  '/api/geo/boundary': { route: 'api/geo/boundary', rust: `${GEO}/boundary.rs` },
  // The checkout of UCP: what a call of a platform runs. The pay page is Next's.
  '/api/ucp/checkout-sessions': { route: 'api/ucp/checkout-sessions', rust: `${AGENTS}/ucp_checkout_sessions.rs`, only: UCP_CHECKOUT },
  '/api/ucp/checkout-sessions/{id}': { route: 'api/ucp/checkout-sessions/[id]', rust: `${AGENTS}/ucp_checkout_sessions_id.rs`, only: UCP_CHECKOUT },
  '/api/ucp/checkout-sessions/{id}/cancel': { route: 'api/ucp/checkout-sessions/[id]/cancel', rust: `${AGENTS}/ucp_checkout_sessions_id_cancel.rs`, only: UCP_CHECKOUT },
  '/api/ucp/checkout-sessions/{id}/complete': { route: 'api/ucp/checkout-sessions/[id]/complete', rust: `${AGENTS}/ucp_checkout_sessions_id_complete.rs`, only: UCP_CHECKOUT },
  '/api/fx': { route: 'api/fx', rust: `${GEO}/fx.rs` },
  '/api/translate': { route: 'api/translate', rust: 'rust/crates/eno-ai/src/routes/translate.rs' },
  '/api/geocode/suggest': { route: 'api/geocode/suggest', rust: `${GEO}/suggest.rs` },
  '/api/geocode/search': { route: 'api/geocode/search', rust: `${GEO}/search.rs` },
  '/api/reverse-geocode': { route: 'api/reverse-geocode', rust: `${GEO}/reverse.rs` },
  // Documents. What they say is in a file of rust/contract, which --check compares with the code, so `only` names the files
  // that decide headers and logic; what those import is not counted.
  '/robots.txt': { route: 'robots.txt', rust: `${PAGES}/robots_txt.rs`, only: [] },
  '/ads.txt': { route: 'ads.txt', rust: `${PAGES}/ads_txt.rs`, only: [] },
  '/app-ads.txt': { route: 'app-ads.txt', rust: `${PAGES}/app_ads_txt.rs`, only: [] },
  '/openapi.json': { route: 'openapi.json', rust: `${PAGES}/openapi_json.rs`, only: [] },
  '/api/v1/openapi.json': { route: 'api/v1/openapi.json', rust: 'rust/crates/eno-partner/src/routes/v1_openapi_json.rs', only: [] },
  '/schemamap.xml': { route: 'schemamap.xml', rust: `${PAGES}/schemamap_xml.rs`, only: [] },
  '/app': { route: 'app', rust: `${PAGES}/app.rs`, only: ['src/lib/app-store-links.ts', 'src/lib/i18n/langs.ts'] },
  '/auth.md': { route: 'md/auth', rust: `${AGENTS}/md_auth.rs`, only: [] },
  '/md/auth': { route: 'md/auth', rust: `${AGENTS}/md_auth.rs`, only: [] },
  '/pricing.md': { route: 'md/pricing', rust: `${AGENTS}/md_pricing.rs`, only: [] },
  '/md/pricing': { route: 'md/pricing', rust: `${AGENTS}/md_pricing.rs`, only: [] },
  '/api/native/promo-slides': { route: 'api/native/promo-slides', rust: 'rust/crates/eno-account/src/routes/native_promo_slides.rs', only: [] },
  // Launch wave L1.
  '/feed.xml': { route: 'feed.xml', rust: `${CRATES}/eno-pages/src/atom_feed.rs` },
  '/schema-feed.jsonl': { route: 'schema-feed.jsonl', rust: `${CRATES}/eno-listings/src/schema_feed.rs` },
  '/llms.txt': { route: 'llms.txt', rust: `${CRATES}/eno-agents/src/llms_txt.rs`, only: ['src/lib/llms-txt.ts', 'src/lib/site-facts.ts', 'src/lib/in-app-listing.ts', 'src/lib/edition-scope.ts'] },
  '/hcmc-teacher-cost-pay-index.csv': { route: 'hcmc-teacher-cost-pay-index.csv', rust: `${CRATES}/eno-listings/src/teacher_cost_index.rs` },
  '/.well-known/oauth-authorization-server': { route: 'api/well-known/oauth-authorization-server', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_authorization_server.rs` },
  '/.well-known/oauth-protected-resource': { route: 'api/well-known/oauth-protected-resource/origin', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_protected_resource_origin.rs` },
  '/.well-known/oauth-protected-resource/api/v1': { route: 'api/well-known/oauth-protected-resource', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_protected_resource.rs` },
  '/.well-known/oauth-protected-resource/api/mcp': { route: 'api/well-known/oauth-protected-resource/mcp', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_protected_resource_mcp.rs` },
  '/.well-known/oauth-protected-resource/api/mcp/chatgpt': { route: 'api/well-known/oauth-protected-resource/mcp-chatgpt', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_protected_resource_mcp_chatgpt.rs` },
  '/.well-known/oauth-protected-resource/api/mcp/ads': { route: 'api/well-known/oauth-protected-resource/mcp-ads', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_protected_resource_mcp_ads.rs` },
  '/.well-known/oauth-protected-resource/api/mcp/pilot': { route: 'api/well-known/oauth-protected-resource/mcp-pilot', rust: `${CRATES}/eno-agents/src/routes/well_known_oauth_protected_resource_mcp_pilot.rs` },
  '/.well-known/mcp.json': { route: 'api/well-known/mcp-server-card', rust: `${CRATES}/eno-agents/src/routes/well_known_mcp_server_card.rs` },
  '/.well-known/mcp-server-card': { route: 'api/well-known/mcp-server-card', rust: `${CRATES}/eno-agents/src/routes/well_known_mcp_server_card.rs` },
  '/.well-known/mcp-server-card.json': { route: 'api/well-known/mcp-server-card', rust: `${CRATES}/eno-agents/src/routes/well_known_mcp_server_card.rs` },
  '/.well-known/mcp/server-card': { route: 'api/well-known/mcp-server-card', rust: `${CRATES}/eno-agents/src/routes/well_known_mcp_server_card.rs` },
  '/.well-known/mcp/server-card.json': { route: 'api/well-known/mcp-server-card', rust: `${CRATES}/eno-agents/src/routes/well_known_mcp_server_card.rs` },
  '/api/mcp/server-card': { route: 'api/well-known/mcp-server-card', rust: `${CRATES}/eno-agents/src/routes/well_known_mcp_server_card.rs` },
  '/.well-known/api-catalog': { route: 'api/well-known/api-catalog', rust: `${CRATES}/eno-agents/src/routes/well_known_api_catalog.rs` },
  '/.well-known/http-message-signatures-directory': { route: 'api/well-known/http-message-signatures-directory', rust: `${CRATES}/eno-agents/src/routes/well_known_http_message_signatures_directory.rs` },
  '/.well-known/poppy.json': { route: 'api/well-known/poppy', rust: `${CRATES}/eno-agents/src/routes/well_known_poppy.rs` },
  '/.well-known/apple-app-site-association': { route: 'api/well-known/aasa', rust: `${CRATES}/eno-agents/src/routes/well_known_aasa.rs` },
  '/.well-known/muse-challenge/bdbd554b70789a33184fa5931210498ed27535f6a3524a4c77fff7d4df019627': { route: 'api/well-known/muse-challenge', rust: `${CRATES}/eno-agents/src/routes/well_known_muse_challenge.rs` },
  // What the two cards say of the tools is in a2a-card.json and the mcp-*.json files of rust/contract.
  '/.well-known/agent-card.json': { route: 'api/well-known/agent-card', rust: `${AGENTS}/well_known_agent_card.rs`, only: SITE },
  '/.well-known/agent.json': { route: 'api/well-known/agent-card', rust: `${AGENTS}/well_known_agent_card.rs`, only: SITE },
  '/.well-known/ai-catalog.json': { route: 'api/well-known/ai-catalog', rust: `${AGENTS}/well_known_ai_catalog.rs`, only: [...SITE, ...['api/auth', 'mcp-registry', 'mcp/all-tools', 'mcp/surfaces'].map((name) => `src/lib/${name}.ts`)] },
  '/.well-known/ucp': { route: 'api/well-known/ucp', rust: `${CRATES}/eno-agents/src/ucp_catalog.rs`, only: ['api/oauth', 'edition', 'ucp/agent', 'ucp/catalog', 'ucp/vietqr-handler'].map((name) => `src/lib/${name}.ts`) },
  '/webmcp.js': { route: 'webmcp.js', rust: `${CRATES}/eno-agents/src/webmcp_script.rs`, only: ['src/lib/webmcp-script.ts'] },
  '/api/native/widget': { route: 'api/native/widget', rust: `${CRATES}/eno-listings/src/native_surfaces.rs` },
  '/api/price-guidance': { route: 'api/price-guidance', rust: `${CRATES}/eno-listings/src/routes/price_guidance.rs` },
  '/api/feeds/chatgpt': { route: 'api/feeds/chatgpt', rust: `${FEEDS}_chatgpt.rs` },
  '/api/feeds/chatgpt.jsonl.gz': { route: 'api/feeds/chatgpt.jsonl.gz', rust: `${FEEDS}_chatgpt_jsonl_gz.rs` },
  '/api/feeds/facebook-catalog': { route: 'api/feeds/facebook-catalog', rust: `${FEEDS}_facebook_catalog.rs` },
  '/feeds/facebook-catalog.csv': { route: 'api/feeds/facebook-catalog', rust: `${FEEDS}_facebook_catalog.rs` },
  '/api/feeds/facebook-rentals': { route: 'api/feeds/facebook-rentals', rust: `${FEEDS}_facebook_rentals.rs` },
  '/feeds/facebook-rentals.csv': { route: 'api/feeds/facebook-rentals', rust: `${FEEDS}_facebook_rentals.rs` },
  '/api/feeds/google-shopping': { route: 'api/feeds/google-shopping', rust: `${FEEDS}_google_shopping.rs` },
  '/feeds/google-shopping.xml': { route: 'api/feeds/google-shopping', rust: `${FEEDS}_google_shopping.rs` },
  // Public reads that follow the launch waves. `only`: the cards are built by code that also writes, whose imports reach half the site.
  '/api/v1/status': { route: 'api/v1/status', rust: `${CRATES}/eno-partner/src/routes/v1_status.rs`, only: V1_STATUS },
  '/api/v1': { route: 'api/v1', rust: `${CRATES}/eno-partner/src/routes/v1.rs`, only: V1_STATUS },
  '/api/category-rails': { route: 'api/category-rails', rust: `${LISTINGS}/category_rails.rs`, only: [...CARDS, 'src/lib/category-lead.ts', 'src/lib/core/category-rails.ts', 'src/lib/feed-diversity.ts', 'src/lib/home-lanes.ts', 'src/lib/retired-categories.ts'] },
  '/api/home/cards': { route: 'api/home/cards', rust: `${LISTINGS}/home_cards.rs`, only: [...CARDS, 'src/lib/core/business-rail.ts', 'src/lib/core/rail-listing.ts'] },
  '/api/recommendations': { route: 'api/recommendations', rust: `${LISTINGS}/recommendations.rs`, only: [...CARDS, 'src/lib/core/rail-listing.ts', 'src/lib/core/trending-rail.ts', 'src/lib/feed-diversity.ts', 'src/lib/fold.ts'] },
  '/api/search/suggest': { route: 'api/search/suggest', rust: `${LISTINGS}/search_suggest.rs`, only: ['src/app/api/search/suggest/aisle-db.ts', 'src/app/api/search/suggest/suggest-entities.ts', 'src/app/api/listings/feed-query.ts', 'src/app/api/listings/keyword-rank.ts',
    ...['app-review-gates', 'brand-normalize', 'client-ip', 'district-query', 'district-slug', 'edition', 'edition-scope', 'eno-run-sellers', 'feed-diversity', 'fold', 'live-brands', 'price-unit', 'retired-categories', 'search-match', 'search-synonyms', 'spell-correct', 'text-relevance'].map((name) => `src/lib/${name}.ts`)] },
  '/api/search/resolve': { route: 'api/search/resolve', rust: `${LISTINGS}/search_resolve.rs`, only: ['api/handler', 'brand', 'brand-category', 'brand-normalize', 'client-ip', 'edition', 'edition-scope', 'fold', 'ratelimit'].map((name) => `src/lib/${name}.ts`) },
  '/api/search/trending': { route: 'api/search/trending', rust: `${LISTINGS}/search_trending.rs`, only: ['api/body', 'api/handler', 'categories', 'category-lead', 'client-ip', 'edition', 'edition-scope', 'fold', 'retired-categories', 'search-match', 'search-synonyms', 'trending'].map((name) => `src/lib/${name}.ts`) },
  '/api/auth/providers': { route: 'api/auth/providers', rust: `${CRATES}/eno-auth/src/routes/providers.rs`, only: ['src/lib/auth/facebook.ts', 'src/lib/facebook-signin.ts'] },
  '/sitemaps/listings-{k}.xml': { route: 'sitemaps/[file]', rust: `${CRATES}/eno-pages/src/sitemaps_file_build.rs`, only: ['src/app/sitemaps/[file]/build.ts',
    ...['detect-lang', 'duplicate-import', 'edition', 'edition-scope', 'i18n/langs', 'lang-pinned', 'listing-langs', 'listing-langs-server', 'sitemap', 'teachers/search-floor', 'teachers/search-index', 'thin-import', 'translate'].map((name) => `src/lib/${name}.ts`)] },
  '/sitemap.xml': { route: 'sitemap.xml', rust: `${CRATES}/eno-pages/src/sitemap_xml_build.rs`, only: ['src/app/sitemap.xml/build.ts', 'src/app/sitemaps/[file]/build.ts', ...SITEMAP_PAGES] },
  '/sitemaps/pages.xml': { route: 'sitemaps/pages.xml', rust: `${CRATES}/eno-pages/src/sitemaps_pages_xml_build.rs`, only: SITEMAP_PAGES },
  '/sitemaps/vi.xml': { route: 'sitemaps/vi.xml', rust: `${CRATES}/eno-pages/src/sitemaps_vi_xml_build.rs`, only: ['src/app/sitemaps/vi.xml/build.ts', ...SITEMAP_PAGES] },
  ...Object.fromEntries(SITEMAP_FOLDERS.map((name) => [`/sitemaps/${name}.xml`, { route: 'sitemaps/[file]', rust: `${CRATES}/eno-pages/src/sitemaps_file_folder.rs`, only: ['src/app/sitemaps/[file]/build.ts', 'src/app/sitemaps/[file]/folder.ts', ...SITEMAP_PAGES] }])),
  '/listing-images': { route: 'listing-images', rust: `${LISTINGS}/listing_images.rs`, only: ['src/lib/listing-image.ts'] },
  '/api/listings/map': { route: 'api/listings/map', rust: `${CRATES}/eno-schools/src/routes/listings_map.rs`, only: [...CARDS, 'src/app/api/listings/feed-query.ts',
    ...['app-review-gates', 'district-canonical', 'district-query', 'geo', 'geo-radius', 'listing-map-glyph', 'map-area', 'map-points', 'schools/job-logos', 'schools/job-match', 'schools/logic', 'search-match', 'search-synonyms', 'ward-areas'].map((name) => `src/lib/${name}.ts`)] },
  '/api/brands/{slug}/models': { route: 'api/brands/[slug]/models', rust: `${LISTINGS}/brands_slug_models.rs`, only: ['src/lib/edition.ts', 'src/lib/edition-scope.ts', 'src/lib/eno-run-sellers.ts'] },
  '/api/listings': { route: 'api/listings', rust: `${CRATES}/eno-browse/src/routes/listings.rs`, only: FEED },
  '/api/listings/buildings': { route: 'api/listings/buildings', rust: `${LISTINGS}/buildings.rs`, only: [...FEED, 'src/lib/listing-map-glyph.ts'] },
  '/api/brands': { route: 'api/brands', rust: `${LISTINGS}/brands.rs`, only: ['api/handler', 'brand-icons', 'brand-normalize', 'edition', 'edition-scope', 'eno-run-sellers'].map((name) => `src/lib/${name}.ts`) },
  '/api/brands/{slug}/logo': { route: 'api/brands/[slug]/logo', rust: `${LISTINGS}/brands_slug_logo.rs`, only: ['src/lib/brand-icons.ts', 'src/lib/brand-normalize.ts'] },
  // What a signed-in person reads. `only`: the account code behind src/lib/admin.ts also makes and changes accounts.
  '/api/notifications': { route: 'api/notifications', rust: `${CRATES}/eno-account/src/routes/notifications.rs`, only: [...WHO, ...THREADS, 'src/lib/api/handler.ts', 'src/lib/notification-scope.ts', 'src/lib/unread.ts'] },
  '/api/conversations': { route: 'api/conversations', rust: `${CRATES}/eno-chat/src/routes/conversations.rs`, only: [...WHO, ...THREADS, ...['affiliate-qr', 'agent-text', 'api/handler', 'enforcement', 'evisa-listing', 'feed-text', 'first-lead', 'ios-hide-visa', 'messages', 'native-push', 'offer-guard', 'push', 'ratelimit', 'review-seat-accounts', 'review-seat-listings', 'service-deal-server', 'storefront-avatar', 'taxonomy', 'teachers/constants', 'thread-kind', 'trips/dm-thread', 'ugc-filter', 'utils', 'visa-shop'].map((name) => `src/lib/${name}.ts`)] },
  '/api/conversations/unread': { route: 'api/conversations/unread', rust: `${CRATES}/eno-chat/src/routes/conversations_unread.rs`, only: [...WHO, ...THREADS, 'src/lib/unread.ts'] },
  '/api/me': { route: 'api/me', rust: `${CRATES}/eno-account/src/routes/me.rs`, only: [...WHO, 'src/lib/storefront.ts'] },
  '/api/dashboard': { route: 'api/dashboard', rust: `${CRATES}/eno-account/src/routes/dashboard.rs`, only: [...WHO, ...THREADS, ...['core/dashboard', 'enforcement-machine', 'kyc/identity', 'price-unit', 'rental-facts', 'report-detail', 'serialize', 'stale', 'tax-lookup', 'teachers/draft', 'trust', 'trust-math', 'unread', 'visa/records'].map((name) => `src/lib/${name}.ts`)] },
  '/api/saved-listings': { route: 'api/saved-listings', rust: `${LISTINGS}/saved_listings.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/edition.ts', 'src/lib/edition-scope.ts', 'src/lib/listing-ids.ts', 'src/lib/saved-listings.ts'] },
  '/api/ads/mine': { route: 'api/ads/mine', rust: `${CRATES}/eno-ads/src/routes/mine.rs`, only: [...WHO, ...['ads/bank', 'ads/bank-periods', 'ads/dashboard', 'ads/stats', 'api/handler'].map((name) => `src/lib/${name}.ts`)] },
  '/api/calls/config': { route: 'api/calls/config', rust: `${CRATES}/eno-calls/src/routes/config.rs`, only: [...WHO, ...['app-review-gates', 'calls/server/config', 'calls/server/relay', 'calls/types', 'user-blocks'].map((name) => `src/lib/${name}.ts`)] },
  // Uploads. `only`: the account code, and the notices and publishing behind src/lib/enforcement.ts.
  '/api/upload': { route: 'api/upload', rust: `${CRATES}/eno-account/src/routes/upload.rs`, only: [...WHO, ...FILES, ...['ai-guard', 'ai/claude-first', 'client-ip', 'edition', 'edition-scope', 'gemini', 'gemini-model', 'image-owner', 'listing-image', 'listing-photo-check', 'listing-photo-desk', 'listing-photo-hooks', 'listing-photo-refusal', 'listing-photo-verdict', 'review-seat-accounts', 'sharp-lazy', 'trips/dm-thread', 'visa-shop'].map((name) => `src/lib/${name}.ts`)] },
  '/api/upload/video/sign': { route: 'api/upload/video/sign', rust: `${CRATES}/eno-account/src/routes/upload_video_sign.rs`, only: [...WHO, ...FILES, 'src/lib/enforcement.ts', 'src/lib/enforcement-machine.ts'] },
  '/api/upload/video/complete': { route: 'api/upload/video/complete', rust: `${CRATES}/eno-account/src/routes/upload_video_complete.rs`, only: [...WHO, ...FILES] },
  // The encode itself is in eno-trust: src/video_transcode.rs.
  '/api/upload/video/transcode': { route: 'api/upload/video/transcode', rust: `${CRATES}/eno-account/src/routes/upload_video_transcode.rs`, only: [...WHO, ...FILES, ...['core/video-transcode', 'job-semaphore', 'video-length'].map((name) => `src/lib/${name}.ts`)] },
  // The account itself, and who a seller is.
  '/api/business-intake': { route: 'api/business-intake', rust: `${CRATES}/eno-account/src/routes/business_intake.rs`, only: ['business-intake', 'client-ip', 'ratelimit'].map((name) => `src/lib/${name}.ts`) },
  '/api/account': { route: 'api/account', rust: `${CRATES}/eno-account/src/routes/account.rs`, only: [...WHO, 'src/lib/listing-removed.ts', 'src/lib/serialize.ts'] },
  '/api/profile/account-type': { route: 'api/profile/account-type', rust: `${CRATES}/eno-account/src/routes/profile_account_type.rs`, only: [...WHO, ...['api/handler', 'compliance/seller-publish-gate', 'core/first-onboarding', 'feed-text', 'handle', 'phone', 'phone-unique', 'publish-guard', 'seller-pdp-refresh', 'site-legal', 'trust'].map((name) => `src/lib/${name}.ts`)] },
  '/api/account/export': { route: 'api/account/export', rust: `${CRATES}/eno-account/src/routes/export.rs`, only: [...WHO, ...['compliance/declaration-text', 'kyc/export', 'ratelimit', 'service-deal-server', 'sign-in-record', 'teachers/draft', 'teachers/export', 'teachers/identity-mark', 'trust', 'user-blocks'].map((name) => `src/lib/${name}.ts`)] },
  '/api/account/delete': { route: 'api/account/delete', rust: `${CRATES}/eno-account/src/routes/delete.rs`, only: [...WHO, ...['app-review-gates', 'apple-signin', 'auth/apple-siwa', 'calls/server/finish', 'calls/server/session', 'compliance/audit', 'core/account-erasure', 'core/storage-purge', 'core/storage-tombstones', 'listing-photo-hold', 'outcome-store', 'ratelimit', 'sign-in-record', 'site-legal'].map((name) => `src/lib/${name}.ts`)] },
  '/api/seller/identity/status': { route: 'api/seller/identity/status', rust: `${CRATES}/eno-account/src/routes/seller_identity_status.rs`, only: [...IDENTITY, 'src/lib/compliance/recompute-verification.ts'] },
  '/api/seller/identity/challenge': { route: 'api/seller/identity/challenge', rust: `${CRATES}/eno-account/src/routes/seller_identity_challenge.rs`, only: [...IDENTITY, 'src/lib/client-ip.ts', 'src/lib/compliance/declaration.ts'] },
  '/api/seller/identity/documents': { route: 'api/seller/identity/documents', rust: `${CRATES}/eno-account/src/routes/seller_identity_documents.rs`, only: [...IDENTITY, ...['core/storage-tombstones', 'jpeg-scans', 'kyc/image', 'kyc/store', 'supabase-admin', 'visa/image-normalization'].map((name) => `src/lib/${name}.ts`)] },
  '/api/seller/identity/submit': { route: 'api/seller/identity/submit', rust: `${CRATES}/eno-account/src/routes/seller_identity_submit.rs`, only: [...IDENTITY, ...['compliance/derive-verification', 'compliance/recompute-verification', 'compliance/subject-hash', 'identity/verify-decision', 'kyc/passport-number', 'kyc/service', 'kyc/store', 'visa/mrz'].map((name) => `src/lib/${name}.ts`)] },
  '/api/seller/verification': { route: 'api/seller/verification', rust: `${CRATES}/eno-account/src/routes/seller_verification.rs`, only: PAPERS },
  '/api/seller/verification/documents': { route: 'api/seller/verification/documents', rust: `${CRATES}/eno-account/src/routes/seller_verification_documents.rs`, only: [...PAPERS, 'src/lib/core/storage-tombstones.ts', 'src/lib/supabase-admin.ts'] },
  // The AI helpers.
  '/api/ai/rephrase': { route: 'api/ai/rephrase', rust: `${CRATES}/eno-concierge/src/routes/ai_rephrase.rs`, only: [...AI, 'src/lib/phone.ts', 'src/lib/strip-md.ts'] },
  '/api/ai/visual-search': { route: 'api/ai/visual-search', rust: `${CRATES}/eno-concierge/src/routes/ai_visual_search.rs`, only: [...AI, 'src/lib/core/media.ts', 'src/lib/jpeg-scans.ts', 'src/lib/taxonomy.ts'] },
  '/api/ai/classify': { route: 'api/ai/classify', rust: `${CRATES}/eno-concierge/src/routes/ai_classify.rs`, only: [...AI, 'src/lib/brand.ts', 'src/lib/core/media.ts', 'src/lib/jpeg-scans.ts', 'src/lib/phone.ts', 'src/lib/taxonomy.ts'] },
  '/api/ai/concierge': { route: 'api/ai/concierge', rust: `${CRATES}/eno-concierge/src/routes/ai_concierge.rs`, only: [...AI, ...['brand', 'edition', 'edition-scope', 'electronics-specs', 'fold', 'i18n/placeholders', 'languages', 'search-match', 'serialize', 'taxonomy', 'translate', 'vertex-search'].map((name) => `src/lib/${name}.ts`)] },
  // The classroom: what a teacher sets up.
  '/api/classroom/tutors': { route: 'api/classroom/tutors', rust: `${CRATES}/eno-classroom/src/routes/tutors.rs`, only: [...CLASSROOM, 'src/lib/classroom/backgrounds-upload.ts', 'src/lib/classroom/own-voice.ts'] },
  '/api/classroom/tutors/{id}': { route: 'api/classroom/tutors/[id]', rust: `${CRATES}/eno-classroom/src/routes/tutors_id.rs`, only: [...CLASSROOM, 'src/lib/classroom/backgrounds-upload.ts', 'src/lib/classroom/own-voice.ts'] },
  '/api/classroom/avatar/persona-ai': { route: 'api/classroom/avatar/persona-ai', rust: `${CRATES}/eno-classroom/src/routes/avatar_persona_ai.rs`, only: [...CLASSROOM, ...AI, ...['ai', 'audit', 'notices', 'persona-ai'].map((name) => `src/lib/classroom/${name}.ts`), 'src/lib/teachers/bio-context.ts'] },
  '/api/classroom/avatar/photo': { route: 'api/classroom/avatar/photo', rust: `${CRATES}/eno-classroom/src/routes/avatar_photo.rs`, only: [...CLASSROOM, ...['audit', 'likeness', 'notices'].map((name) => `src/lib/classroom/${name}.ts`)] },
  '/api/classroom/backgrounds': { route: 'api/classroom/backgrounds', rust: `${CRATES}/eno-classroom/src/routes/backgrounds.rs`, only: [...CLASSROOM, ...AI, ...['backgrounds', 'backgrounds-upload'].map((name) => `src/lib/classroom/${name}.ts`), 'src/lib/jpeg-scans.ts', 'src/lib/sharp-lazy.ts'] },
  '/api/classroom/backgrounds/{id}': { route: 'api/classroom/backgrounds/[id]', rust: `${CRATES}/eno-classroom/src/routes/backgrounds_id.rs`, only: CLASSROOM },
  '/api/classroom/backgrounds/{id}/image': { route: 'api/classroom/backgrounds/[id]/image', rust: `${CRATES}/eno-classroom/src/routes/backgrounds_id_image.rs`, only: [...CLASSROOM, 'src/lib/user-blocks.ts'] },
  '/api/classroom/own-voice': { route: 'api/classroom/own-voice', rust: `${CRATES}/eno-classroom/src/routes/own_voice.rs`, only: OWN_VOICE },
  '/api/classroom/own-voice/recording': { route: 'api/classroom/own-voice/recording', rust: `${CRATES}/eno-classroom/src/routes/own_voice_recording.rs`, only: OWN_VOICE },
  '/api/classroom/own-voice/sample': { route: 'api/classroom/own-voice/sample', rust: `${CRATES}/eno-classroom/src/routes/own_voice_sample.rs`, only: CLASSROOM },
  '/api/classroom/own-voice/tutors': { route: 'api/classroom/own-voice/tutors', rust: `${CRATES}/eno-classroom/src/routes/own_voice_tutors.rs`, only: OWN_VOICE },
  '/api/classroom/face': { route: 'api/classroom/face', rust: `${CRATES}/eno-classroom/src/routes/face.rs`, only: [...OWN_VOICE, ...['library-avatars', 'session-start', 'spatius'].map((name) => `src/lib/classroom/${name}.ts`)] },
  '/api/classroom/voices/{id}/sample': { route: 'api/classroom/voices/[id]/sample', rust: `${CRATES}/eno-classroom/src/routes/voices_id_sample.rs`, only: OWN_VOICE },
  // What a signed-in person writes.
  '/api/notifications/read': { route: 'api/notifications/read', rust: `${CRATES}/eno-account/src/routes/notifications_read.rs`, only: [...WHO, ...THREADS, ...['api/acting-account', 'api/handler', 'native-push', 'unread'].map((name) => `src/lib/${name}.ts`)] },
  '/api/notifications/{id}': { route: 'api/notifications/[id]', rust: `${CRATES}/eno-account/src/routes/notifications_id.rs`, only: [...WHO, 'src/lib/api/acting-account.ts', 'src/lib/api/handler.ts', 'src/lib/notification-scope.ts'] },
  '/api/feedback': { route: 'api/feedback', rust: `${CRATES}/eno-account/src/routes/feedback.rs`, only: [...WHO, 'src/lib/client-ip.ts', 'src/lib/ratelimit.ts'] },
  '/api/saved-listings/price-alerts': { route: 'api/saved-listings/price-alerts', rust: `${LISTINGS}/saved_listings_price_alerts.rs`, only: [...WHO, ...['api/acting-account', 'api/handler', 'compliance/audit', 'price-alerts', 'price-drop-rules', 'ratelimit'].map((name) => `src/lib/${name}.ts`)] },
  '/api/consent': { route: 'api/consent', rust: `${CRATES}/eno-account/src/routes/consent.rs`, only: [...WHO, ...['client-ip', 'compliance/audit', 'consent-value', 'edition', 'i18n/langs', 'ratelimit'].map((name) => `src/lib/${name}.ts`)] },
  '/api/conversations/{id}/typing': { route: 'api/conversations/[id]/typing', rust: `${CRATES}/eno-chat/src/routes/conversations_id_typing.rs`, only: [...WHO, ...THREADS, ...['ratelimit'].map((name) => `src/lib/${name}.ts`)] },
  '/api/conversations/{id}': { route: 'api/conversations/[id]', rust: `${CRATES}/eno-chat/src/routes/conversations_id.rs`, only: [...WHO, ...THREADS, ...['api/acting-account', 'api/handler', 'chat-review', 'chat-review-server', 'core/sale-loop', 'enforcement', 'eno-run-partners', 'evisa-listing', 'ios-hide-visa', 'last-seen', 'messages', 'native-push', 'partner-buy', 'reaction-tally', 'rental-check/desk-ids', 'service-deal', 'service-deal-server', 'storefront-avatar', 'storefront-gone', 'taxonomy', 'teachers/constants', 'thread-kind', 'trade-loop', 'trips/dm-thread', 'utils', 'visa-shop'].map((name) => `src/lib/${name}.ts`)] },
  '/api/conversations/{id}/messages/{mid}': { route: 'api/conversations/[id]/messages/[mid]', rust: `${CRATES}/eno-chat/src/routes/conversations_id_messages_mid.rs`, only: [...WHO, ...THREADS, ...['api/handler'].map((name) => `src/lib/${name}.ts`)] },
  '/api/conversations/{id}/offer': { route: 'api/conversations/[id]/offer', rust: `${CRATES}/eno-chat/src/routes/conversations_id_offer.rs`, only: [...WHO, ...THREADS, ...['api/acting-account', 'api/handler', 'enforcement', 'messages', 'native-push', 'push', 'review-seat-accounts', 'review-seat-listings'].map((name) => `src/lib/${name}.ts`)] },
  '/api/report': { route: 'api/report', rust: `${CRATES}/eno-chat/src/routes/report.rs`, only: [...WHO, ...THREADS, ...['api/handler', 'dispute', 'enforcement-machine', 'native-push', 'push', 'report-refile', 'reported-content', 'reported-content-pointer', 'trust', 'trust-math'].map((name) => `src/lib/${name}.ts`)] },
  '/api/conversations/{id}/messages': { route: 'api/conversations/[id]/messages', rust: `${CRATES}/eno-chat/src/routes/conversations_id_messages.rs`, only: [...WHO, ...THREADS, ...['api/handler', 'enforcement', 'feed-text', 'ios-hide-visa', 'ios-hide-visa-server', 'listing-removed', 'message-follow-up', 'messages', 'native-push', 'offer-guard', 'push', 'ratelimit', 'review-seat-accounts', 'review-seat-listings', 'taxonomy', 'teachers/constants', 'teachers/dm-quota', 'teachers/notify', 'ugc-filter'].map((name) => `src/lib/${name}.ts`)] },
  '/api/messages/{id}/reactions': { route: 'api/messages/[id]/reactions', rust: `${CRATES}/eno-chat/src/routes/messages_id_reactions.rs`, only: [...WHO, ...THREADS, ...['api/handler', 'reaction-tally', 'reactions', 'review-seat-accounts', 'review-seat-listings'].map((name) => `src/lib/${name}.ts`)] },
  '/api/reports/{id}/supplement': { route: 'api/reports/[id]/supplement', rust: `${CRATES}/eno-chat/src/routes/reports_id_supplement.rs`, only: [...WHO, ...['api/handler', 'listing-image', 'report-detail'].map((name) => `src/lib/${name}.ts`)] },
  '/api/disputes': { route: 'api/disputes', rust: `${CRATES}/eno-chat/src/routes/disputes.rs`, only: [...WHO, ...['api/handler', 'dispute'].map((name) => `src/lib/${name}.ts`)] },
  '/api/disputes/{id}': { route: 'api/disputes/[id]', rust: `${CRATES}/eno-chat/src/routes/disputes_id.rs`, only: [...WHO, ...['api/handler', 'dispute', 'report-detail', 'reported-content-pointer', 'utils'].map((name) => `src/lib/${name}.ts`)] },
  '/api/disputes/{id}/messages': { route: 'api/disputes/[id]/messages', rust: `${CRATES}/eno-chat/src/routes/disputes_id_messages.rs`, only: [...WHO, ...['api/handler', 'core/storage-tombstones', 'dispute', 'native-push', 'push'].map((name) => `src/lib/${name}.ts`)] },
  '/api/disputes/{id}/withdraw': { route: 'api/disputes/[id]/withdraw', rust: `${CRATES}/eno-chat/src/routes/disputes_id_withdraw.rs`, only: [...WHO, ...['api/handler', 'dispute', 'native-push', 'push'].map((name) => `src/lib/${name}.ts`)] },
  '/api/blocks': { route: 'api/blocks', rust: `${CRATES}/eno-calls/src/routes/blocks.rs`, only: [...WHO, ...THREADS, 'src/lib/api/handler.ts'] },
  '/api/report/appeal': { route: 'api/report/appeal', rust: `${CRATES}/eno-chat/src/routes/report_appeal.rs`, only: [...WHO, ...THREADS, ...['api/handler', 'dispute', 'listing-image', 'native-push', 'push'].map((name) => `src/lib/${name}.ts`)] },
  // Partners and AI agents.
  '/api/v1/sandbox/openapi.json': { route: 'api/v1/sandbox/openapi.json', rust: `${CRATES}/eno-partner/src/routes/v1_sandbox_openapi_json.rs`, only: [] },
  '/api/v1/shop': { route: 'api/v1/shop', rust: `${CRATES}/eno-partner/src/routes/v1_shop.rs`, only: [...KEYS, ...['core/seller', 'feed-text', 'phone', 'phone-unique', 'publish-guard', 'storefront-gone', 'tax-lookup', 'trust'].map((name) => `src/lib/${name}.ts`)] },
  '/api/v1/webhooks': { route: 'api/v1/webhooks', rust: `${CRATES}/eno-partner/src/routes/v1_webhooks.rs`, only: [...KEYS, 'src/lib/ssrf.ts', 'src/lib/webhook-endpoints.ts', 'src/lib/webhooks.ts'] },
  '/api/v1/listings': { route: 'api/v1/listings', rust: `${CRATES}/eno-partner/src/routes/v1_listings.rs`, only: [...KEYS, ...V1_LISTING, ...V1_WRITE, 'src/lib/core/listings.ts#createListingCore'] },
  '/api/v1/listings/{id}': { route: 'api/v1/listings/[id]', rust: `${CRATES}/eno-partner/src/routes/v1_listings_id.rs`, only: [...KEYS, ...V1_LISTING, ...V1_WRITE, ...TAKEDOWN, 'src/lib/core/listings.ts#updateListingCore'] },
  // Only the hand-over: both only write, and answer a GET with 405.
  '/api/v1/listings/bulk': { route: 'api/v1/listings/bulk', rust: `${CRATES}/eno-partner/src/routes/v1_listings_bulk.rs`, only: [...KEYS, ...V1_MANY] },
  '/api/v1/listings/sync': { route: 'api/v1/listings/sync', rust: `${CRATES}/eno-partner/src/routes/v1_listings_sync.rs`, only: [...KEYS, ...V1_MANY, 'src/lib/core/licence-check.ts', 'src/lib/core/sync.ts', 'src/lib/listing-removed.ts'] },
  '/api/v1/listings/{id}/status': { route: 'api/v1/listings/[id]/status', rust: `${CRATES}/eno-partner/src/routes/v1_listings_id_status.rs`, only: [...KEYS, ...V1_WRITE, ...TAKEDOWN] },
  '/api/v1/listings/{id}/confirm': { route: 'api/v1/listings/[id]/confirm', rust: `${CRATES}/eno-partner/src/routes/v1_listings_id_confirm.rs`, only: [...KEYS, ...V1_WRITE, 'src/lib/core/listings.ts#confirmCore'] },
  '/api/v1/media': { route: 'api/v1/media', rust: `${CRATES}/eno-partner/src/routes/v1_media.rs`, only: [...KEYS, 'src/lib/core/media.ts', 'src/lib/jpeg-scans.ts'] },
  '/api/v1/webhooks/{id}': { route: 'api/v1/webhooks/[id]', rust: `${CRATES}/eno-partner/src/routes/v1_webhooks_id.rs`, only: KEYS },
  '/api/v1/analytics/summary': { route: 'api/v1/analytics/summary', rust: `${CRATES}/eno-partner/src/routes/v1_analytics_summary.rs`, only: [...KEYS, 'src/lib/listing-removed.ts'] },
  '/api/v1/analytics/listings': { route: 'api/v1/analytics/listings', rust: `${CRATES}/eno-partner/src/routes/v1_analytics_listings.rs`, only: [...KEYS, 'src/lib/api/pagination.ts', 'src/lib/listing-analytics.ts', 'src/lib/listing-removed.ts'] },
  '/api/v1/ads/{id}/stats': { route: 'api/v1/ads/[id]/stats', rust: `${CRATES}/eno-partner/src/routes/v1_ads_id_stats.rs`, only: [...KEYS, 'src/lib/ads/stats.ts'] },
  '/api/mcp': { route: 'api/mcp', rust: `${AGENTS}/mcp.rs`, only: MCP },
  '/api/mcp/search': { route: 'api/mcp/search', rust: `${AGENTS}/mcp_search.rs`, only: [...MCP_SEARCH, 'src/lib/mcp/read-capped.ts'] },
  '/api/mcp/chatgpt': { route: 'api/mcp/chatgpt', rust: `${AGENTS}/mcp.rs`, only: ['src/app/api/mcp/route.ts', ...MCP] },
  '/api/mcp/ads': { route: 'api/mcp/ads', rust: `${AGENTS}/mcp.rs`, only: ['src/app/api/mcp/route.ts', ...MCP] },
  '/api/mcp/docs': { route: 'api/mcp/docs', rust: `${AGENTS}/mcp_docs.rs`, only: ['src/lib/client-ip.ts', 'src/lib/edition.ts', 'src/lib/mcp/docs-tools.ts'] },
  '/api/mcp/ads/server-card': { route: 'api/mcp/ads/server-card', rust: `${AGENTS}/mcp_ads_server_card.rs` },
  '/api/mcp/docs/server-card': { route: 'api/mcp/docs/server-card', rust: `${AGENTS}/mcp_docs_server_card.rs` },
  '/api/mcp/search/server-card': { route: 'api/mcp/search/server-card', rust: `${AGENTS}/mcp_search_server_card.rs` },
  '/api/mcp/clients/grok': { route: 'api/mcp/clients/grok', rust: `${AGENTS}/mcp_clients_grok.rs` },
  '/api/mcp/clients/grok-build': { route: 'api/mcp/clients/grok-build', rust: `${AGENTS}/mcp_clients_grok_build.rs` },
  // Teachers, schools and the search of the assistants.
  '/ask': { route: 'ask', rust: `${AGENTS}/ask.rs`, only: [...MCP_SEARCH, 'src/lib/agent-search-intent.ts', 'src/lib/nlweb.ts'] },
  '/api/schools/state': { route: 'api/schools/state', rust: `${SCHOOLS}/state.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['schools/constants', 'schools/queries'].map((name) => `src/lib/${name}.ts`)] },
  '/api/schools/suggest': { route: 'api/schools/suggest', rust: `${SCHOOLS}/suggest.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['publish-guard', 'schools/constants', 'schools/job-match', 'schools/suggest'].map((name) => `src/lib/${name}.ts`)] },
  '/api/schools/{id}/review': { route: 'api/schools/[id]/review', rust: `${SCHOOLS}/id_review.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['publish-guard', 'schools/constants', 'schools/logic', 'schools/queries'].map((name) => `src/lib/${name}.ts`)] },
  '/api/schools/{id}/vote': { route: 'api/schools/[id]/vote', rust: `${SCHOOLS}/id_vote.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['schools/constants', 'schools/queries'].map((name) => `src/lib/${name}.ts`)] },
  '/api/schools/{id}/complaint': { route: 'api/schools/[id]/complaint', rust: `${SCHOOLS}/id_complaint.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/schools/reviews/{id}/vote': { route: 'api/schools/reviews/[id]/vote', rust: `${SCHOOLS}/reviews_id_vote.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['schools/constants', 'schools/queries'].map((name) => `src/lib/${name}.ts`)] },
  '/api/schools/reviews/{id}/report': { route: 'api/schools/reviews/[id]/report', rust: `${SCHOOLS}/reviews_id_report.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/schools/constants.ts'] },
  '/api/teachers/me/check-in': { route: 'api/teachers/me/check-in', rust: `${TEACHERS}/me_check_in.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/teachers/check-in.ts'] },
  '/api/teachers/me/draft': { route: 'api/teachers/me/draft', rust: `${TEACHERS}/me_draft.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['teachers/draft', 'teachers/profile'].map((name) => `src/lib/${name}.ts`)] },
  '/api/teachers/me/cover-zalo': { route: 'api/teachers/me/cover-zalo', rust: `${TEACHERS}/me_cover_zalo.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['teachers/zalo', 'teachers/zalo-rules'].map((name) => `src/lib/${name}.ts`)] },
  '/api/teachers/me/job-dms': { route: 'api/teachers/me/job-dms', rust: `${TEACHERS}/me_job_dms.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['teachers/job-dms/consent', 'teachers/job-dms/constants'].map((name) => `src/lib/${name}.ts`)] },
  '/api/teachers/contact': { route: 'api/teachers/contact', rust: `${TEACHERS}/contact.rs`, only: [...WHO, ...SHARED] },
  '/api/teachers/video-share': { route: 'api/teachers/video-share', rust: `${TEACHERS}/video_share.rs`, only: [...WHO, ...SHARED] },
  '/api/teachers/cv': { route: 'api/teachers/cv', rust: `${TEACHERS}/cv.rs`, only: [...WHO, ...SHARED, 'src/lib/teachers/cv-store.ts'] },
  '/api/teachers/video': { route: 'api/teachers/video', rust: `${TEACHERS}/video.rs`, only: [...WHO, ...SHARED, 'src/lib/teachers/video-store.ts'] },
  '/api/teachers/me/video': { route: 'api/teachers/me/video', rust: `${TEACHERS}/me_video.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/teachers/video-store.ts'] },
  // Everyday settings of a signed-in person.
  '/api/saved-searches': { route: 'api/saved-searches', rust: `${LISTINGS}/saved_searches.rs`, only: [...WHO, 'src/lib/api/handler.ts', ...['district-query', 'multi-facet', 'rental-homes', 'saved-search', 'teachers/constants', 'video-filter', 'vnd'].map((name) => `src/lib/${name}.ts`)] },
  '/api/saved-searches/{id}': { route: 'api/saved-searches/[id]', rust: `${LISTINGS}/saved_searches_id.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/profile/digest-prefs': { route: 'api/profile/digest-prefs', rust: `${CRATES}/eno-account/src/routes/profile_digest_prefs.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/profile/reminder-prefs': { route: 'api/profile/reminder-prefs', rust: `${CRATES}/eno-account/src/routes/profile_reminder_prefs.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/profile/locale': { route: 'api/profile/locale', rust: `${CRATES}/eno-account/src/routes/profile_locale.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/i18n/langs.ts'] },
  '/api/handle/check': { route: 'api/handle/check', rust: `${CRATES}/eno-listings/src/routes/handle_check.rs`, only: [...WHO, ...['api/handler', 'handle', 'handle-format', 'storefront-host'].map((name) => `src/lib/${name}.ts`)] },
  '/api/handle': { route: 'api/handle', rust: `${CRATES}/eno-listings/src/routes/handle.rs`, only: [...WHO, ...['api/handler', 'handle', 'handle-format', 'storefront', 'storefront-host'].map((name) => `src/lib/${name}.ts`)] },
  '/api/profile': { route: 'api/profile', rust: `${CRATES}/eno-account/src/routes/profile.rs`, only: [...WHO, ...['api/handler', 'feed-text', 'listing-image', 'phone', 'phone-unique', 'publish-guard', 'seller-pdp-refresh', 'storefront-avatar'].map((name) => `src/lib/${name}.ts`)] },
  '/api/seller': { route: 'api/seller', rust: `${CRATES}/eno-account/src/routes/seller.rs`, only: [...WHO, ...['api/handler', 'core/seller', 'feed-text', 'listing-image', 'phone', 'publish-guard'].map((name) => `src/lib/${name}.ts`)] },
  '/api/listings/{id}/status': { route: 'api/listings/[id]/status', rust: `${LISTINGS}/own_takedown.rs`, only: [...WHO, ...TAKEDOWN] },
  '/api/listings/{id}/sold': { route: 'api/listings/[id]/sold', rust: `${LISTINGS}/own_takedown.rs`, only: [...WHO, ...TAKEDOWN, 'src/lib/trade-loop.ts'] },
  '/api/listings/{id}': { route: 'api/listings/[id]', rust: `${LISTINGS}/own_takedown.rs`, only: [...WHO, ...TAKEDOWN, 'src/lib/api/acting-account.ts'] },
  '/api/concierge/config': { route: 'api/concierge/config', rust: `${CRATES}/eno-concierge/src/routes/config.rs`, only: [...WHO, ...['api/handler', 'app-review-gates', 'classroom/session-voice', 'concierge/config', 'concierge/guide-assets', 'concierge/start', 'user-blocks'].map((name) => `src/lib/${name}.ts`), 'src/lib/concierge/i18n/index.ts'] },
  '/api/listings/{id}/goplus-link': { route: 'api/listings/[id]/goplus-link', rust: `${CRATES}/eno-imports/src/routes/listings_id_goplus_link.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/conversations/{id}/sale-question': { route: 'api/conversations/[id]/sale-question', rust: `${CRATES}/eno-listings/src/sale_loop.rs`, only: [...WHO, ...THREADS, 'src/lib/api/handler.ts', 'src/lib/core/sale-loop.ts', 'src/lib/trade-loop.ts'] },
  '/api/buy/{id}': { route: 'api/buy/[id]', rust: `${CRATES}/eno-imports/src/routes/buy_id.rs`, only: ['accesstrade-crawl-feed', 'admin', 'affiliate-commission', 'bot-ua', 'client-ip', 'consent-value', 'edition-scope', 'eno-run-partners', 'guide-tickets', 'partner-buy', 'rum/ops', 'rum/store', 'shop-buy-link', 'signup-prompt'].map((name) => `src/lib/${name}.ts`) },
  // A call, from the ringing on. Beginning one is Next's.
  '/api/calls/ringing': { route: 'api/calls/ringing', rust: `${CRATES}/eno-calls/src/routes/ringing.rs`, only: [...WHO, ...CALL] },
  '/api/calls/{id}': { route: 'api/calls/[id]', rust: `${CRATES}/eno-calls/src/routes/id.rs`, only: [...WHO, ...CALL] },
  '/api/calls/{id}/state': { route: 'api/calls/[id]/state', rust: `${CRATES}/eno-calls/src/routes/id_state.rs`, only: [...WHO, ...CALL] },
  '/api/calls/{id}/accept': { route: 'api/calls/[id]/accept', rust: `${CRATES}/eno-calls/src/routes/id_accept.rs`, only: [...WHO, ...CALL, ...MAY_CALL] },
  '/api/calls/{id}/decline': { route: 'api/calls/[id]/decline', rust: `${CRATES}/eno-calls/src/routes/id_decline.rs`, only: [...WHO, ...CALL] },
  '/api/calls/{id}/end': { route: 'api/calls/[id]/end', rust: `${CRATES}/eno-calls/src/routes/id_end.rs`, only: [...WHO, ...CALL] },
  '/api/calls/{id}/heartbeat': { route: 'api/calls/[id]/heartbeat', rust: `${CRATES}/eno-calls/src/routes/id_heartbeat.rs`, only: [...WHO, ...CALL, ...MAY_CALL, 'src/lib/calls/server/telemetry-store.ts', 'src/lib/calls/telemetry.ts'] },
  '/api/calls/{id}/signal': { route: 'api/calls/[id]/signal', rust: `${CRATES}/eno-calls/src/routes/id_signal.rs`, only: [...WHO, ...CALL, 'src/lib/calls/sdp-guard.ts', 'src/lib/calls/server/signal.ts'] },
  '/api/calls/{id}/telemetry': { route: 'api/calls/[id]/telemetry', rust: `${CRATES}/eno-calls/src/routes/id_telemetry.rs`, only: [...WHO, ...CALL, 'src/lib/calls/server/telemetry-store.ts', 'src/lib/calls/telemetry.ts'] },
  '/api/push/subscribe': { route: 'api/push/subscribe', rust: `${CRATES}/eno-account/src/routes/push_subscribe.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/api/acting-account.ts', 'src/lib/ssrf.ts'] },
  '/api/push/unsubscribe': { route: 'api/push/unsubscribe', rust: `${CRATES}/eno-account/src/routes/push_unsubscribe.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/push/subscription': { route: 'api/push/subscription', rust: `${CRATES}/eno-account/src/routes/push_subscription.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/ssrf.ts'] },
  '/api/push/native-subscribe': { route: 'api/push/native-subscribe', rust: `${CRATES}/eno-account/src/routes/push_native_subscribe.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  '/api/push/native-unsubscribe': { route: 'api/push/native-unsubscribe', rust: `${CRATES}/eno-account/src/routes/push_native_unsubscribe.rs`, only: [...WHO, 'src/lib/api/handler.ts'] },
  // Steps of a sign-in that make no session.
  '/api/auth/native-config': { route: 'api/auth/native-config', rust: `${AUTH}/native_config.rs` },
  '/api/auth/carry': { route: 'api/auth/carry', rust: `${AUTH}/carry.rs`, only: CARRY },
  '/api/auth/carry/take': { route: 'api/auth/carry/take', rust: `${AUTH}/carry_take.rs`, only: CARRY },
  '/api/auth/handoff/open': { route: 'api/auth/handoff/open', rust: `${AUTH}/handoff_open.rs`, only: [...HANDOFF, 'src/lib/auth-origin.ts', 'src/lib/auth/handoff-client.ts'] },
  '/api/auth/handoff/url': { route: 'api/auth/handoff/url', rust: `${AUTH}/handoff_url.rs`, only: HANDOFF },
  '/api/auth/handoff/claim': { route: 'api/auth/handoff/claim', rust: `${AUTH}/handoff_claim.rs`, only: HANDOFF },
  '/api/auth/handoff/consent': { route: 'api/auth/handoff/consent', rust: `${AUTH}/handoff_consent.rs`, only: HANDOFF },
  '/api/auth/handoff/redeem': { route: 'api/auth/handoff/redeem', rust: `${AUTH}/handoff_redeem.rs`, only: HANDOFF },
  '/api/auth/apple/nonce': { route: 'api/auth/apple/nonce', rust: `${AUTH}/apple_nonce.rs`, only: ['src/lib/apple-signin.ts', 'src/lib/auth/apple-siwa.ts', 'src/lib/auth/google-oauth.ts', 'src/lib/client-ip.ts', 'src/lib/ratelimit.ts'] },
  // Signing in by mail and with a password, and out.
  '/api/auth/otp-channel': { route: 'api/auth/otp-channel', rust: `${AUTH}/otp_channel.rs`, only: ['src/lib/client-ip.ts', 'src/lib/otp-channels.ts', 'src/lib/phone.ts', 'src/lib/ratelimit.ts'] },
  '/api/auth/signed-out': { route: 'api/auth/signed-out', rust: `${AUTH}/signed_out.rs`, only: [...WHO, 'src/lib/api/handler.ts', 'src/lib/client-ip.ts', 'src/lib/sign-in-record.ts'] },
  '/api/auth/native-session': { route: 'api/auth/native-session', rust: `${AUTH}/native_session.rs`, only: ['src/lib/api/body.ts', 'src/lib/client-ip.ts', 'src/lib/ratelimit.ts', 'src/lib/supabase/server.ts', 'src/lib/supabase/server-fetch.ts'] },
  '/api/auth/verify': { route: 'api/auth/verify', rust: `${AUTH}/verify.rs`, only: ['src/lib/api/body.ts', 'src/lib/api/handler.ts', 'src/lib/client-ip.ts', 'src/lib/ratelimit.ts', 'src/lib/supabase/server-fetch.ts'] },
  '/api/auth/email-link': { route: 'api/auth/email-link', rust: `${AUTH}/email_link.rs`, only: ['src/lib/api/body.ts', 'src/lib/api/handler.ts', 'src/lib/auth-origin.ts', 'src/lib/auth/link-signature.ts', 'src/lib/client-ip.ts', 'src/lib/edition.ts', 'src/lib/email-alias.ts', 'src/lib/emails/layout.ts', 'src/lib/emails/sign-in-code.ts', 'src/lib/emails/sign-in-link.ts', 'src/lib/mail.ts', 'src/lib/ratelimit.ts', 'src/lib/supabase-admin.ts', 'src/lib/turnstile-verify.ts', 'src/lib/url.ts'] },
  '/api/auth/password': { route: 'api/auth/password', rust: `${AUTH}/password.rs`, only: ['src/lib/api/body.ts', 'src/lib/api/handler.ts', 'src/lib/client-ip.ts', 'src/lib/email-alias.ts', 'src/lib/phone.ts', 'src/lib/ratelimit.ts', 'src/lib/supabase/server.ts', 'src/lib/supabase/server-fetch.ts', 'src/lib/turnstile-verify.ts'] },
  // The counters (launch wave L2). `only` where a route asks who is signed in: the account code behind src/lib/admin.ts is not followed.
  '/api/csp-report': { route: 'api/csp-report', rust: `${COUNTERS}/csp_report.rs` },
  '/api/listings/{id}/view': { route: 'api/listings/[id]/view', rust: `${LISTINGS}/id_view.rs`, only: ['admin', 'bot-ua', 'client-ip', 'listing-counters'].map((name) => `src/lib/${name}.ts`) },
  '/api/page-speed': { route: 'api/page-speed', rust: `${COUNTERS}/page_speed.rs`, only: ['src/lib/admin.ts', 'src/lib/bot-ua.ts', 'src/lib/client-ip.ts', 'src/lib/consent-value.ts', 'src/lib/rum/ops.ts', 'src/lib/rum/shared.ts', 'src/lib/rum/store.ts', 'src/lib/signup-prompt.ts'] },
  '/api/page-visits': { route: 'api/page-visits', rust: `${COUNTERS}/page_visits.rs`, only: ['src/lib/admin.ts', 'src/lib/bot-ua.ts', 'src/lib/client-ip.ts', 'src/lib/consent-value.ts', 'src/lib/page-visits/shared.ts', 'src/lib/page-visits/store.ts', 'src/lib/rum/store.ts', 'src/lib/storefront-host.ts'] },
  '/api/signup-prompt': { route: 'api/signup-prompt', rust: `${COUNTERS}/signup_prompt.rs` },
  '/api/site-stats': { route: 'api/site-stats', rust: `${COUNTERS}/site_stats.rs` },
  '/api/track/view': { route: 'api/track/view', rust: `${COUNTERS}/track_view.rs` },
  '/api/track/outcome': { route: 'api/track/outcome', rust: `${COUNTERS}/track_outcome.rs`, only: ['src/lib/admin.ts', 'src/lib/api/body.ts', 'src/lib/bot-ua.ts', 'src/lib/client-ip.ts', 'src/lib/consent-value.ts', 'src/lib/outcome-capture.ts', 'src/lib/outcome-channel.ts', 'src/lib/outcome-store.ts'] },
  '/api/track/rental-journey': { route: 'api/track/rental-journey', rust: `${COUNTERS}/track_rental_journey.rs`, only: ['src/lib/admin.ts', 'src/lib/api/body.ts', 'src/lib/bot-ua.ts', 'src/lib/client-ip.ts', 'src/lib/consent-value.ts', 'src/lib/rental-journey-capture.ts'] },
}
/** The jobs of rust/crates/eno-server/src/timers.rs: no group of routes.toml names them, because the timers call past nginx. */
const TIMERS: typeof PORTED = {
  '/api/cron/new-apple': { route: 'api/cron/new-apple', rust: `${CRATES}/eno-imports/src/new_apple_night.rs`, only: [...CRON, 'src/lib/ad-banned.ts', 'src/lib/affiliate-price-refresh.ts', 'src/lib/eno-run-partners.ts', 'src/lib/feed-text.ts', 'src/lib/import-screen.ts', 'src/lib/licence-stamp.ts', 'src/lib/licence-whitelist.ts', 'src/lib/new-apple.ts', 'src/lib/new-apple-night.ts', 'src/lib/new-apple-read.ts', 'src/lib/new-apple-text.ts', 'src/lib/new-home-lines.ts', 'src/lib/publish-guard.ts', 'src/lib/restock-screen.ts', 'src/lib/used-signal.ts'] },
  '/api/cron/price-stats': { route: 'api/cron/price-stats', rust: `${LISTINGS}/cron_price_stats.rs`, only: [...CRON, 'src/lib/edition-scope.ts', 'src/lib/price-fallback.ts', 'src/lib/price-stat.ts'] },
  '/api/cron/school-proof-retention': { route: 'api/cron/school-proof-retention', rust: `${CRATES}/eno-schools/src/routes/cron_school_proof_retention.rs`, only: [...CRON, 'src/lib/schools/constants.ts', 'src/lib/schools/employment.ts'] },
  '/api/cron/secondhand-showcase': { route: 'api/cron/secondhand-showcase', rust: `${CRATES}/eno-imports/src/secondhand_showcase_run.rs`, only: [...CRON, 'src/lib/partner-stores.ts', 'src/lib/secondhand-showcase.ts', 'src/lib/secondhand-showcase-run.ts'] },
  '/api/cron/teacher-draft-retention': { route: 'api/cron/teacher-draft-retention', rust: `${CRATES}/eno-teachers/src/routes/cron_teacher_draft_retention.rs`, only: [...CRON, 'src/lib/compliance/audit.ts', 'src/lib/outcome-store.ts', 'src/lib/sign-in-record.ts', 'src/lib/teachers/draft.ts', 'src/lib/teachers/zalo.ts'] },
  '/api/cron/video-gc': { route: 'api/cron/video-gc', rust: `${LISTINGS}/cron_video_gc.rs`, only: [...CRON, 'src/lib/core/media.ts'] },
  '/api/cron/warm-translations': { route: 'api/cron/warm-translations', rust: `${CRATES}/eno-ai/src/routes/cron_warm_translations.rs`, only: [...CRON, 'src/lib/i18n/placeholders.ts', 'src/lib/translate.ts'] },
}
/** Rust's own, not Next's. */
const NEW = new Set(['/api/rs/healthz'])

/** Data that geo.json has already, the Prisma client, and the pool: their changes are seen elsewhere or have no counterpart. */
const LEFT_OUT = [/^src\/generated\//, /^src\/data\//, /^src\/components\/marketplace\/listings-explorer\.constants\.ts$/, /^src\/lib\/db\.ts$/]
/** Counted, but what they import is not: sign-in, roles and logs, which no ported route uses. */
const NOT_FOLLOWED = new Set(['src/lib/api/handler.ts', 'src/lib/ratelimit.ts'])

export type Sources = Record<string, { rust: string; files: Record<string, string> }>

/** The code without its comments and layout. */
const print = ts.createPrinter({ removeComments: true })
const short = (text: string): string => createHash('sha256').update(text).digest('hex').slice(0, 16)
export const fingerprint = (file: ts.SourceFile): string => short(print.printFile(file))
/** Of one function of a file. */
export function fingerprintOf(file: ts.SourceFile, name: string): string {
  const found = file.statements.filter((s) => ts.isFunctionDeclaration(s) && s.name?.text === name)
  if (found.length !== 1) throw new Error(`${relative(ROOT, file.fileName)} has ${found.length} functions ${name}: say in scripts/contract/lib/sources.ts what took its place`)
  return short(print.printNode(ts.EmitHint.Unspecified, found[0], file))
}

/** Files this one runs code of; `import type` brings none. */
function imported(file: ts.SourceFile): string[] {
  return file.statements.flatMap((s) => {
    if (!(ts.isImportDeclaration(s) || ts.isExportDeclaration(s)) || !s.moduleSpecifier || !ts.isStringLiteral(s.moduleSpecifier)) return []
    if (ts.isImportDeclaration(s) ? s.importClause?.isTypeOnly : s.isTypeOnly) return []
    return resolveModule(file.fileName, s.moduleSpecifier.text) ?? []
  })
}

function filesOf(route: string, only?: string[]): Record<string, string> {
  const found = new Map<string, string>()
  const open = [join(ROOT, 'src/app', route, 'route.ts'), ...(only ?? []).map((file) => join(ROOT, file))]
  for (let file = open.pop(); file; file = open.pop()) {
    const name = relative(ROOT, file)
    if (found.has(name) || LEFT_OUT.some((r) => r.test(name))) continue
    const [whole, one] = file.split('#')
    if (one) { found.set(name, fingerprintOf(parse(whole), one)); continue }
    const source = parse(file)
    found.set(name, fingerprint(source))
    if (!only && !NOT_FOLLOWED.has(name)) open.push(...imported(source))
  }
  return Object.fromEntries([...found].sort(([a], [b]) => (a < b ? -1 : 1)))
}

/** Every address in rust/routes.toml. */
export function rustPaths(toml = readFileSync(join(ROOT, 'rust/routes.toml'), 'utf8')): string[] {
  const lines = [...toml.matchAll(/^paths = (\[.*\])$/gm)]
  if (lines.length !== toml.match(/^\[\[group\]\]/gm)?.length) throw new Error('rust/routes.toml: a group without its paths on one line')
  return lines.flatMap((m) => JSON.parse(m[1]) as string[])
}

export function sources(): Sources {
  const paths = rustPaths()
  const missing = paths.filter((p) => !PORTED[p] && !NEW.has(p))
  if (missing.length) throw new Error(`scripts/contract/lib/sources.ts: PORTED does not say which files answer ${missing.join(', ')}`)
  const ported = [...paths.filter((p) => PORTED[p]).map((p) => [p, PORTED[p]] as const), ...Object.entries(TIMERS)]
  return Object.fromEntries(ported.map(([p, { route, rust, only }]) => [p, { rust, files: filesOf(route, only) }]))
}

/** One line for each file that differs, with every Rust file that has to follow it. */
export function sourceDrift(had: Sources, now: Sources): string[] {
  const out = new Map<string, Set<string>>()
  for (const path of new Set([...Object.keys(had), ...Object.keys(now)])) {
    const [a, b] = [had[path]?.files ?? {}, now[path]?.files ?? {}]
    for (const file of new Set([...Object.keys(a), ...Object.keys(b)])) {
      if (a[file] === b[file]) continue
      const what = `${file} ${!a[file] ? 'is new here' : !b[file] ? 'is no longer used' : 'changed'}`
      out.set(what, (out.get(what) ?? new Set()).add((now[path] ?? had[path]).rust))
    }
  }
  return [...out].map(([what, rust]) => `${what}: ${[...rust].join(', ')} must do the same`)
}
