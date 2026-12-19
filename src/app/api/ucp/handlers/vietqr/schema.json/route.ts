import { IS_SERVICES } from '@/lib/edition'
import { vietqrSchema } from '@/lib/ucp/vietqr-handler'

/** The JSON schema of the vn.eno.vietqr payment handler: its host must be the name's authority (vn.eno.* ↔ eno.vn), and a
 *  platform follows no redirect to it. */
export const dynamic = 'force-static'

export function GET() {
  if (IS_SERVICES) return new Response('Not found\n', { status: 404 })
  return Response.json(vietqrSchema(), { headers: { 'cache-control': 'public, max-age=300', 'access-control-allow-origin': '*' } })
}
