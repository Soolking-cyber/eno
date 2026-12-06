import { NextResponse } from 'next/server'
import { grokBuildClientDocument } from '@/lib/api/oauth-hosted-clients'

export const runtime = 'nodejs'

/**
 * Grok Build's Client ID Metadata Document, which eno publishes because Grok Build signs in with a static client ID
 * (the eno.vn plugin's mcp.json) instead of a document of its own (src/lib/api/oauth-hosted-clients.ts says why, and
 * what its loopback address costs). Under /api/mcp, like Grok's: the path the Cloudflare challenge rules exempt, so
 * the authorization server's own fetch of it (oauth-grant.ts loadClient) is never challenged.
 */
export function GET() {
  return NextResponse.json(grokBuildClientDocument(), {
    headers: { 'Cache-Control': 'public, max-age=3600', 'Access-Control-Allow-Origin': '*' },
  })
}
