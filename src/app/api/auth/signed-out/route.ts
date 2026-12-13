import { route } from '@/lib/api/handler'
import { getCurrentClaims } from '@/lib/admin'
import { noteSignOut } from '@/lib/sign-in-record'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

// The address a person signs out from (src/lib/sign-in-record.ts). Called by the sign-out button just BEFORE the session ends,
// with the session's own token and no cookie (src/lib/sign-out-note.ts says why), and not waited for. It ends nothing itself. Only the
// caller's own session can be named: it comes from their token.
export const POST = route({ auth: 'userId' }, async ({ req }) => {
  noteSignOut(await getCurrentClaims(), req.headers)
  return { ok: true }
})
