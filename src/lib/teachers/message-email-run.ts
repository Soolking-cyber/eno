import 'server-only'
import { sendMailOnce, type OnceResult } from '@/lib/mail'
import { mintUnsubscribeToken } from '@/lib/unsubscribe-token'
import { SITE_NAME } from '@/lib/edition'
import { MESSAGE_EMAIL_RULES, quietSoon } from '@/lib/teachers/message-emails'

/**
 * THE SEND LOOP OF EVERY EMAIL ABOUT CHATS — moved out of /api/cron/teacher-message-emails unchanged (2026-12-22) when
 * /api/cron/reply-reminders needed the same. The contract (claim before send, 'refused' releases, 'unknown' keeps the claim,
 * paced, one person's error never stops the run) is written on the teacher route and pinned by its test.
 */
export const ORIGIN = process.env.NEXT_PUBLIC_APP_URL || `https://${SITE_NAME}`
const GAP_MS = 150
const SLOW_GAP_MS = 1000
const UNKNOWN_RETRY_MS = 5000
const RATE_RETRY_MS = 1000
const MAX_RETRY_WAIT_MS = 10_000
/** No send STARTS after this: eno-cron.sh gives the request 900 s. */
const RUN_DEADLINE_MS = 12 * 60 * 1000

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

export type MessageEmailJob<E extends { teacherProfileId: string }, C> = {
  /** The cron's name, for the log. */
  name: string
  /** The unsubscribe list its links carry. */
  list: string
  /** Starts the idempotency key: a different one per kind of email. */
  keyPrefix: string
  addressOf: (e: E) => string | null | undefined
  claim: (e: E, claimAt: Date) => Promise<C | null>
  release: (e: E, claimAt: Date, claimed: C) => Promise<void>
  render: (e: E, claimed: C, unsubscribeUrl: string) => { subject: string; html: string; text: string }
}
export type MessageEmailRun = { sent: number; failed: number; invalid: number; unknown: number; skipped: number; stopped: string | null; left: number }

export async function sendMessageEmails<E extends { teacherProfileId: string }, C>(plan: E[], job: MessageEmailJob<E, C>, startedAt: number): Promise<MessageEmailRun> {
  let sent = 0, failed = 0, invalid = 0, unknown = 0, skipped = 0, left = 0
  let stopped: string | null = null
  let gap = GAP_MS
  /** Refusals of "this message" in a row: three is not an address problem but the email itself — stop (Opus, gate round 5). */
  let invalidRun = 0
  for (const [i, e] of plan.entries()) {
    if (Date.now() - startedAt > RUN_DEADLINE_MS) { stopped = 'deadline'; left = plan.length - i; break }
    // The quiet hours begin mid-run: stop — a planned pause, the 07:07 run carries on (codex, gate round 2).
    if (quietSoon(Date.now())) { stopped = 'quiet'; left = plan.length - i; break }
    // Emails that went out, or may have: a refused send uses no quota.
    if (sent + unknown >= MESSAGE_EMAIL_RULES.maxSendsPerRun) { stopped = 'ceiling'; left = plan.length - i; break }
    try {
      const to = job.addressOf(e)
      // Minted BEFORE the claim, so a missing token never leaves a claim with no send. No token = a missing secret: a
      // configuration fault that would send nothing, so it FAILS the run rather than skipping quietly (Opus, gate round 5).
      const token = to ? mintUnsubscribeToken(e.teacherProfileId) : null
      if (!to) { skipped++; continue }
      if (!token) { failed++; continue }

      const claimAt = new Date()
      const claimed = await job.claim(e, claimAt)
      if (!claimed) { skipped++; continue }

      const unsubscribeUrl = `${ORIGIN}/unsubscribe?token=${encodeURIComponent(token)}&list=${job.list}`
      let rendered: { subject: string; html: string; text: string }
      try {
        // The counts the CLAIM read (codex, gate) — never the plan's: a thread read or blocked since is not counted.
        rendered = job.render(e, claimed, unsubscribeUrl)
      } catch (err) {
        await job.release(e, claimAt, claimed) // nothing was sent: never strand a claim (Opus, gate)
        throw err
      }
      const { subject, html, text } = rendered
      const msg = {
        to, subject, html, text,
        headers: {
          'List-Unsubscribe': `<${ORIGIN}/api/unsubscribe?token=${encodeURIComponent(token)}&list=${job.list}>`,
          'List-Unsubscribe-Post': 'List-Unsubscribe=One-Click',
        },
      }
      // One claim, one key: a retry of this send inside this run is idempotent; a later run's claim has its own time.
      const idempotencyKey = `${job.keyPrefix}/${e.teacherProfileId}/${claimAt.getTime()}`

      // Once ANY attempt was unclear, the claim is never released, whatever a later attempt says (Opus, gate round 3 —
      // sendMailOnce cannot answer 'refused' after `afterUnknown`, mail.ts; this keeps the rule true if that ever changes).
      let uncertain = false
      let r: OnceResult = await sendMailOnce(msg, { idempotencyKey })
      if (r.outcome === 'refused' && r.name === 'rate_limit_exceeded') {
        gap = SLOW_GAP_MS
        await sleep(Math.min(r.retryAfterMs ?? RATE_RETRY_MS, MAX_RETRY_WAIT_MS))
        r = await sendMailOnce(msg, { idempotencyKey })
      }
      if (r.outcome === 'unknown') {
        uncertain = true
        await sleep(UNKNOWN_RETRY_MS)
        r = await sendMailOnce(msg, { idempotencyKey, afterUnknown: true })
      }

      if (r.outcome === 'sent') { sent++; invalidRun = 0 }
      else if (r.outcome === 'refused' && !uncertain && (r.stopRun || r.name === 'rate_limit_exceeded')) {
        // Run-wide, or a rate limit that outlasted its retry: STOP FIRST, then release best-effort — a release that throws
        // must never keep the run sending into an exhausted quota (codex + Opus, gate round 5).
        failed++
        stopped = r.name ?? 'refused'; left = plan.length - i - 1
        try { await job.release(e, claimAt, claimed) } catch (err) { console.error(`[${job.name}] release failed — claim parked`, { teacherProfileId: e.teacherProfileId, error: (err as Error)?.message }) }
        break
      } else if (r.outcome === 'refused' && !uncertain) {
        invalid++
        if (++invalidRun >= 3) {
          // The third in a row: the email itself is refused, not an address — release this one and stop (the two before
          // stay parked until their next stage, and the unit is red).
          stopped = 'refused_systemic'; left = plan.length - i - 1
          try { await job.release(e, claimAt, claimed) } catch { /* parked */ }
          break
        }
        // This message: PARKED (the claim stays) — ids only, never the address.
        console.error(`[${job.name}] refused for this message — claim parked`, { teacherProfileId: e.teacherProfileId, error: r.name })
      } else {
        unknown++
        // ⛔ THE CLAIM STAYS: Resend may have sent it. Ids only — never the address.
        console.error(`[${job.name}] unclear send — claim kept`, { teacherProfileId: e.teacherProfileId, error: r.name })
      }
    } catch (err) {
      // Nothing claimed (the claim's transaction rolled back), or released already (the render path), or — after a claim —
      // a database error: then the claim stays parked (never a double email), counted, and on.
      failed++
      console.error(`[${job.name}] recipient failed — run continues`, { teacherProfileId: e.teacherProfileId, error: (err as Error)?.message })
    }
    await sleep(gap)
  }

  return { sent, failed, invalid, unknown, skipped, stopped, left }
}
