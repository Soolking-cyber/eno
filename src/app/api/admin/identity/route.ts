import { z } from 'zod'
import { route, ApiError } from '@/lib/api/handler'
import { listKycQueue, reviewKycCase } from '@/lib/kyc/review'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

// The foreign-seller KYC review queue, and the decision on one case.
//
// ⛔ ADMIN ONLY, AND THE RESPONSE CARRIES SIGNED LINKS TO PASSPORT PHOTOS. `auth: 'admin'` is doing
// real work here: this is the most sensitive payload any route in the app returns.
export const GET = route({ auth: 'admin' }, async () => {
  const items = await listKycQueue()
  // ⛔ no-store: the body holds live signed URLs to identity documents. A cached copy anywhere —
  // a proxy, a browser back-button, a shared screen recording — outlives the ten-minute TTL that
  // is supposed to bound their exposure.
  return Response.json({ items }, { headers: { 'cache-control': 'no-store' } })
})

const bodySchema = z.object({
  verificationId: z.string().min(1).max(60),
  decision: z.enum(['approve', 'reject']),
  note: z.string().max(500).optional(),
  /**
   * ⚠️ SHAPE ONLY HERE — MEMBERSHIP IS `isoNationality`'s JOB, in reviewKycCase. Validating
   * `/^[A-Z]{3}$/` and stopping would accept `ZZZ`, which is the exact mistake eligibility.ts
   * records having made: a three-letter shape is not a country. The route bounds the input; the
   * domain decides whether it means anything.
   */
  // ⚠️ 1–3 LETTERS, AND `''` IS MEANINGFUL. Exactly-three rejected the ICAO alias `D` (Germany),
  // which the domain accepts — so an API client could not make the one correction the alias exists
  // for. The empty string is the explicit "clear it" signal; see reviewKycCase.
  nationality: z.union([z.literal(''), z.string().regex(/^[A-Za-z]{1,3}$/)]).optional(),
  /** A typed passport's number as the reviewer reads it off the photo — required to approve `passport_manual`. */
  passportNumber: z.string().max(40).optional(),
  /** …and its expiry date as read off the photo, when the applicant typed it (YYYY-MM-DD). */
  documentExpiry: z.string().regex(/^\d{4}-\d{2}-\d{2}$/).optional(),
})

export const POST = route(
  { auth: 'admin', body: bodySchema, invalidBodyCode: 'invalid_body' },
  async ({ admin, body }) => {
    const result = await reviewKycCase({
      verificationId: body.verificationId,
      // Never null on an admin route — the wrapper resolves the email before the handler runs.
      admin: admin ?? 'unknown',
      decision: body.decision,
      note: body.note,
      // ⚠️ NORMALISED HERE TOO, MATCHING BOTH SERVER ACTIONS. `isoNationality` upper-cases
      // internally (identity.ts), so `swe` already worked — but the route was the one caller
      // forwarding the raw string, and a contract that depends on a helper's internals is one
      // refactor away from 400-ing a value its own schema advertises as valid (the Opus seat).
      nationality: body.nationality === undefined ? undefined : body.nationality.trim().toUpperCase(),
      passportNumber: body.passportNumber,
      documentExpiry: body.documentExpiry,
    })
    if (!result.ok) {
      if (result.code === 'not_found') throw new ApiError('not_found', 404)
      if (result.code === 'not_pending') throw new ApiError('already_reviewed', 409)
      // ⚠️ 409, NOT 500. `expired_at_review` means the case WAS decided — as a rejection, because
      // the six-month floor moved while it waited — so the reviewer needs to see what happened
      // rather than a failure they might retry.
      if (result.code === 'expired_at_review') throw new ApiError('document_expired', 409)
      // ⛔ THE SAME PASSPORT IS ALREADY VERIFIED ON ANOTHER ACCOUNT. Only reachable at review time:
      // two accounts can both be PENDING on one passport, since the submit-side check looks for an
      // already-verified row. 409 — the reviewer must see it, not retry it.
      if (result.code === 'duplicate_identity') throw new ApiError('duplicate_identity', 409)
      // The person's own current verification on this document (review.ts approveOnce): nothing to approve again.
      if (result.code === 'identity_conflict') throw new ApiError('identity_conflict', 409)
      // A decision layer that still says `pending` under an explicit approval is drift between two
      // files, not a reviewer error. 500 is right: nothing the admin did caused it, and it needs a
      // developer. The case stays pending and re-appears in the queue.
      // ⛔ THE CAPTURES CANNOT BE PRODUCED, SO NOBODY CAN VOUCH FOR THEM. 409, not 500: the case is
      // untouched and still pending, and this is a state the reviewer must see rather than retry.
      if (result.code === 'evidence_unavailable') throw new ApiError('evidence_unavailable', 409)
      // ⚠️ 400, NOT 409 — the reviewer typed a code that is not a country this app can assess
      // (`ZZZ`, a typo, or a deliberately-unmapped `XXA`/`GBD`). Nothing about the CASE is wrong,
      // so it must not read as a conflict the reviewer should stop and investigate.
      if (result.code === 'nationality_invalid') throw new ApiError('nationality_invalid', 400)
      if (result.code === 'number_required') throw new ApiError('number_required', 400)
      if (result.code === 'number_mismatch') throw new ApiError('number_mismatch', 409)
      if (result.code === 'expiry_required') throw new ApiError('expiry_required', 400)
      if (result.code === 'still_pending') throw new ApiError('internal_error', 500)
      throw new ApiError('internal_error', 500)
    }
    return Response.json({ status: result.status }, { headers: { 'cache-control': 'no-store' } })
  },
)
