import { NextResponse } from 'next/server'
import { SANDBOX_SPEC } from '@/app/api/v1/openapi.json/route'

/**
 * /api/v1/sandbox/openapi.json — the sandbox operations alone, as an OpenAPI 3.1 document (2026-12-10, Netlify AXIS: an
 * agent's fetch tool truncated the full ~220 KB document before its /sandbox paths). `SANDBOX_SPEC` is cut from the full
 * document's own objects (see its comment), so this route only serves it.
 * A static segment, so Next routes it here ahead of the sandbox dispatcher's optional catch-all beside it, which would
 * otherwise answer a JSON 404. Linked from the sandbox service document (`openapi`), /developers#sandbox and llms.txt.
 */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

export function GET() {
  return NextResponse.json(SANDBOX_SPEC, {
    headers: {
      // The same edge lifetime as the full document it is cut from.
      'Cache-Control': 'public, max-age=3600',
      'X-Sandbox': 'true',
    },
  })
}
