/**
 * ── WHICH TOOLS EACH MCP ADDRESS SERVES (owner, 2026-12-01: "Move to /api/mcp/ads") ─────────────────────────────────────
 *
 * The tools that price or buy an ad — a digital service, paid in USDC over x402 — are served ONLY at /api/mcp/ads. Manufact's
 * policy review of /api/mcp (2026-12-01) found them against OpenAI's plugin guidelines (5.1 commerce in physical goods only;
 * 5.2 no crypto transfers), and the published ChatGPT plugin is bound to /api/mcp (its URL changes only through OpenAI
 * support). /api/mcp and /api/mcp/chatgpt serve everything else; list_ads and get_ad_stats only read an ad's figures and
 * stay on all three. A hidden tool is unknown at its address, at tools/call as at tools/list (route.ts Surface).
 * Everything that DESCRIBES /api/mcp (the AI catalog, agents.md, the server card) lists mainToolDescriptors()
 * (all-tools.ts), so no document names a tool the address would refuse.
 * The ads address leaves out the docs tools since 2026-12-04: they have their own server (/api/mcp/docs), and with the three ad tools on
 * top its list passed the 10,000 tokens ora.ai allows (tool-list-budget.test.ts).
 * ⛔ NO IMPORTS: src/lib/ads/offer.ts reads MCP_ADS_PATH, and offer.ts sits under the tool modules (ad-tools.ts imports it).
 */
export const AD_BUYING_TOOLS: ReadonlySet<string> = new Set(['get_ad_offer', 'promote_listing', 'create_ad'])

/** What /api/mcp/ads leaves out: the docs tools, which /api/mcp, /api/mcp/chatgpt and /api/mcp/docs serve. */
export const ADS_HIDDEN_TOOLS: ReadonlySet<string> = new Set(['search_docs', 'get_doc'])

/** The ads address's path: the x402 offer (src/lib/ads/offer.ts) and the docs send ad-buying agents here. */
export const MCP_ADS_PATH = '/api/mcp/ads'
