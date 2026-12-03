import { protectedResourceResponse } from '@/lib/api/protected-resource'

// The checkout pilot's address (RFC 9728 §3.3: its resource is …/api/mcp/pilot; src/app/api/mcp/pilot/route.ts), served at
// /.well-known/oauth-protected-resource/api/mcp/pilot by a next.config rewrite.
export const runtime = 'nodejs'

export async function GET() {
  return protectedResourceResponse('mcp-pilot')
}
