import 'server-only'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'

/**
 * The live line under ucp.eno.vn's hero field (owner, 2026-12-09: "auto updated info like x number of partner shops and x
 * amount of products imported"). TRUE BY CONSTRUCTION, the page's rule for every figure:
 *   · partner shops = sellers with `officialPartner` (an account eno made for a company it has an agreement with) that have
 *     at least one live listing;
 *   · products imported = those shops' live listings that carry an `externalId` — set only by an import or the Partner API
 *     sync, never by a hand-posted listing (measured 12-09: 8,029 of the partners' 8,044 live listings have one).
 * "Live" is the site's own predicate (verified + active, edition-scoped), the one /llms.txt and /about count with.
 * Memoized for 10 minutes (the page is rebuilt hourly and on demand); a failed or slow read gives null and the page leaves
 * the line out — never a 0 that would read as a fact.
 */
export type UcpCounts = { partners: number; imported: number }

const TTL_MS = 10 * 60_000
const READ_BUDGET_MS = 3_000
let memo: { at: number; counts: UcpCounts } | null = null
let inFlight: Promise<UcpCounts> | null = null

async function readCounts(): Promise<UcpCounts> {
  const [where, importedWhere] = await Promise.all([
    scopedListingWhere({ verified: true, status: 'active', seller: { officialPartner: true } }),
    scopedListingWhere({ verified: true, status: 'active', seller: { officialPartner: true }, externalId: { not: null } }),
  ])
  const [partners, imported] = await Promise.all([
    db.seller.count({ where: { officialPartner: true, listings: { some: where } } }),
    db.listing.count({ where: importedWhere }),
  ])
  return { partners, imported }
}

export async function loadUcpCounts(): Promise<UcpCounts | null> {
  if (memo && Date.now() - memo.at < TTL_MS) return memo.counts
  if (!inFlight) {
    inFlight = readCounts()
      .then((counts) => {
        memo = { at: Date.now(), counts }
        return counts
      })
      .finally(() => {
        inFlight = null
      })
  }
  let timer: ReturnType<typeof setTimeout> | undefined
  try {
    const counts = await Promise.race([inFlight, new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), READ_BUDGET_MS) })])
    // A count of nothing says nothing true worth printing: the line is left out.
    return counts && counts.partners > 0 && counts.imported > 0 ? counts : null
  } catch (e) {
    console.error('[ucp-counts] unavailable — the hero leaves its live line out', (e as Error)?.message)
    return null
  } finally {
    clearTimeout(timer)
  }
}
