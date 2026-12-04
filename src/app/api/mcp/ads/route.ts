// The ads address of the MCP server (owner, 2026-12-01: "Move to /api/mcp/ads"): the three tools that price or buy
// an ad (x402, USDC) and every other but the docs ones. /api/mcp and /api/mcp/chatgpt serve the rest; the handlers tell the addresses apart by path
// (../route.ts Surface), and src/lib/mcp/surfaces.ts says why.
export { POST, GET, OPTIONS } from '../route'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
