/**
 * THE TOOLS' INPUT NAMES ARE snake_case (2026-12-04, Anthropic's directory check "tool-input-names-snake-case": Claude has been
 * seen sending a camelCase input in snake_case, which the server then dropped). Until that day six of them were camelCase, so a
 * client written then, the public eno-agent-skills repo included, still sends them that way: the server takes both spellings.
 * ⛔ Only these six, and `applyBy` (2026-12-09): never an MCP name, but the job's attribute on /api/v1 and in its OpenAPI
 * (attributes.applyBy), which an agent that knows the REST API sends as is; create_listing and update_listing publish
 * `apply_by`. A new input is snake_case from the start (arg-names.test.ts checks every name /api/mcp publishes). The three
 * ad-buying tools, only at /api/mcp/ads and paid in USDC, keep their camelCase names (listingId, creative.advertiserName …).
 * ⚠️ Applied in src/app/api/mcp/route.ts, the one place these tools are called (/api/mcp/chatgpt and /api/mcp/ads re-export its
 * POST). The search, docs and checkout-pilot tools are other sets, called elsewhere too, and take none of these names.
 */
export const OLD_ARG_NAMES: Readonly<Record<string, string>> = {
  categorySlug: 'category_slug',
  externalId: 'external_id',
  listingType: 'listing_type',
  salaryM: 'salary_m',
  avatarUrl: 'avatar_url',
  adId: 'ad_id',
  applyBy: 'apply_by',
}

type Renamed = { args: unknown } | { conflict: string }

function renameIn(obj: Record<string, unknown>): Renamed {
  const out: Record<string, unknown> = { ...obj }
  for (const [old, now] of Object.entries(OLD_ARG_NAMES)) {
    if (!(old in out)) continue
    // Both spellings with different values: refused, never a silent pick between them.
    if (now in out && JSON.stringify(out[now]) !== JSON.stringify(out[old])) return { conflict: `Send ${now} once: it came as both ${now} and ${old}, with different values.` }
    if (!(now in out)) out[now] = out[old]
    delete out[old]
  }
  return { args: out }
}

const isObject = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v)

/** A call's arguments with the old names moved to the new ones, at the top and in each row of `listings`. */
export function currentArgNames(args: unknown): Renamed {
  if (!isObject(args)) return { args }
  const top = renameIn(args)
  if ('conflict' in top) return top
  const a = top.args as Record<string, unknown>
  if (!Array.isArray(a.listings)) return top
  const rows: unknown[] = []
  for (const [i, row] of a.listings.entries()) {
    if (!isObject(row)) { rows.push(row); continue }
    const r = renameIn(row)
    if ('conflict' in r) return { conflict: `Row ${i + 1}: ${r.conflict}` }
    rows.push(r.args)
  }
  return { args: { ...a, listings: rows } }
}
