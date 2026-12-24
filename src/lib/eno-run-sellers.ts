/**
 * The SELLER IDS of the storefronts eno runs (src/lib/eno-run-partners.ts) — and nothing else. The partner strip is a client
 * component: it imports this, never the pinned pairs, so the eno-held logins' profile ids never ship in the browser bundle
 * (commit gate, opus 2026-11-14). eno-run-partners.test.ts holds the two lists together.
 */
export const ENO_RUN_SELLER_IDS: readonly string[] = ['cmt78nvif0000gpq48kvzmxjw', 'cmtr9qva90000glq44fkjs18b', 'cmwgyb5m10000rjq4xxjkwwaz', 'cmwgyb5sl0001rjq4yuj9b2sq']

/**
 * ⛔ THESE SHOPS LINK OUT (owner, 2026-12-24: a public "Buy at <shop>" beside Chat now; it ends the 2026-12-11 "never partner
 * links" rule for these AccessTrade shops only). A row's public `affiliateUrl` stays NULL — the tracked link lives in
 * PartnerPurchaseLink and is reached through GET /api/buy/<id> — so every "does this listing link out / can it earn a
 * commission" rule must ask THIS beside the column: the Ad mark and the partner badge (serialize.ts), the home page
 * (in-app-listing.ts), the assistants' search (feed-query.ts, mcp/search) and the Google Shopping feed. By storefront, not by
 * link: a row whose link is missing is left out too, never slipped in.
 */
export function isShopLinkSeller(sellerId: string | null | undefined): boolean {
  return !!sellerId && ENO_RUN_SELLER_IDS.includes(sellerId)
}
