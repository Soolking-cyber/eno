import { IS_SERVICES } from '@/lib/edition'
import { vietqrSpec } from '@/lib/ucp/vietqr-handler'

/** The `spec` page of the vn.eno.vietqr payment handler (src/lib/ucp/vietqr-handler.ts), named in /.well-known/ucp. */
export const dynamic = 'force-static'

export function GET() {
  if (IS_SERVICES) return new Response('Not found\n', { status: 404 })
  return new Response(vietqrSpec(), { headers: { 'content-type': 'text/markdown; charset=utf-8', 'cache-control': 'public, max-age=300', 'access-control-allow-origin': '*' } })
}
