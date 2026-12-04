import 'server-only'
import { toolDescriptors } from '@/lib/mcp/tools'
import { searchToolDescriptors } from '@/app/api/mcp/search/tools'
import { docsToolDescriptors } from '@/lib/mcp/docs-tools'
import { AD_BUYING_TOOLS, ADS_HIDDEN_TOOLS } from '@/lib/mcp/surfaces'

/**
 * Every tool of the one MCP server, eno Agentic Commerce, in the order `tools/list` answers (owner 2026-11-23: "make all
 * into 1"): find first (the search tools, no credential), then the shop, chat and ad tools, then the docs (no credential).
 * The single list /api/mcp's tools/list and the AI catalogue's `capabilities` read, so neither can drift from the other.
 */
export function allToolDescriptors() {
  return [...searchToolDescriptors(), ...toolDescriptors(), ...docsToolDescriptors()]
}

/** The tool list of /api/mcp and /api/mcp/chatgpt: every tool but the ad-buying ones (src/lib/mcp/surfaces.ts). */
export function mainToolDescriptors() {
  return allToolDescriptors().filter((t) => !AD_BUYING_TOOLS.has(t.name))
}

/** The tool list of /api/mcp/ads: every tool but the docs ones (src/lib/mcp/surfaces.ts). */
export function adsToolDescriptors() {
  return allToolDescriptors().filter((t) => !ADS_HIDDEN_TOOLS.has(t.name))
}
