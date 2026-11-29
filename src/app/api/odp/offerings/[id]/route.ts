import { getOffering, readQuery } from '@/lib/odp/service'
import { odpGet, odpOptions } from '@/lib/odp/http'

/** ODP get-offering: GET /api/odp/offerings/{id} (src/lib/odp/service.ts). */
export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

export async function GET(req: Request, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params
  return odpGet(req, 60, async (url) => {
    readQuery(url) // the shared parameters are still checked (a bad `representation` is a 400 here too)
    return getOffering(id)
  })
}
export const OPTIONS = odpOptions
