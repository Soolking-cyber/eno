import { NextResponse } from 'next/server'
import { z } from 'zod'
import { route } from '@/lib/api/handler'
import { WEBMCP_RUN, runWebmcpTool } from '@/lib/webmcp-tools'

/**
 * POST /api/webmcp { tool, input } — the signed-in visitor's own tools for the AI agent in their browser (src/lib/webmcp-script.ts
 * SIGNED_IN_TOOLS; what each one runs, and what is left out, is src/lib/webmcp-tools.ts).
 *
 * ⛔ THE VISITOR'S SESSION AND NOTHING ELSE: `auth: 'profile'` (checked with the auth server, so a revoked session ends at once),
 * same-origin by the proxy's rule for every mutating /api/*, and never a key or a token. A refusal of the tool's own answers
 * 200 `{ error: <sentence> }`, which the script passes to the agent; signed out is the usual 401.
 */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const bodySchema = z.object({
  tool: z.string().refine((t) => Object.hasOwn(WEBMCP_RUN, t), { message: 'unknown tool' }),
  input: z.record(z.string(), z.unknown()).optional(),
})

export const POST = route(
  // Strict: these tools write, so an unsure limiter refuses.
  { auth: 'profile', body: bodySchema, invalidBodyCode: 'invalid_body', rateLimit: { bucket: 'webmcp-tool', limit: 30, window: '1 m', strict: true } },
  async ({ profile, body }) =>
    NextResponse.json(await runWebmcpTool(profile!.id, body.tool, body.input ?? {}), { headers: { 'Cache-Control': 'private, no-store' } }),
)
