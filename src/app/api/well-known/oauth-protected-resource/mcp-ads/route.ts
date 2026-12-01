import { protectedResourceResponse } from '@/lib/api/protected-resource'

// The ads address of the MCP server (RFC 9728 §3.3: its resource is …/api/mcp/ads), served at
// /.well-known/oauth-protected-resource/api/mcp/ads by a next.config rewrite.
export const runtime = 'nodejs'

export async function GET() {
  return protectedResourceResponse('mcp-ads')
}
