import { serviceDocument } from '@/lib/odp/service'
import { odpGet, odpOptions } from '@/lib/odp/http'

/** ODP Service Document, served at /.well-known/odp (next.config rewrite) — src/lib/odp/service.ts. */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

export function GET(req: Request) {
  return odpGet(req, 14_400, async () => serviceDocument())
}
export const OPTIONS = odpOptions
