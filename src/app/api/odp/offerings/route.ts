import { listOfferings } from '@/lib/odp/service'
import { odpGet, odpOptions } from '@/lib/odp/http'

/** ODP list-offerings: GET /api/odp/offerings (src/lib/odp/service.ts). */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

export function GET(req: Request) {
  return odpGet(req, 120, listOfferings)
}
export const OPTIONS = odpOptions
