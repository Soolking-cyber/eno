import { route } from '@/lib/api/handler'
import { db } from '@/lib/db'
import { mailEnabled } from '@/lib/mail'
import { mintUnsubscribeToken } from '@/lib/unsubscribe-token'
import { renderTeacherMessages } from '@/lib/emails/teacher-messages'
import { IS_MARKETPLACE, SITE_NAME } from '@/lib/edition'
import {
  RUN_PAUSES, claimMessageEmail, quietSoon, loadEmailsLast24h, loadUnreadTeacherThreads, messageEmailResult,
  planMessageEmails, releaseMessageEmail, type TeacherEmailState, type ThreadLedger,
} from '@/lib/teachers/message-emails'
import { ORIGIN, sendMessageEmails } from '@/lib/teachers/message-email-run'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
export const maxDuration = 900

/**
 * Email teachers about school messages (owner, 2026-10-12, v2) — every 30 minutes.
 * WHAT GOES OUT: src/lib/teachers/message-emails.ts — per episode (a school's unread messages) at most three emails, an
 * hour, a day and three days after its oldest unread message, each only while it is still unread; one email per teacher
 * per run, an hour apart, at most four in any 24 h (counted from the ledger — message-emails.ts names its one edge), a day
 * apart about the same school, none 22:00–07:00 Vietnam time;
 * live teachers only; no school name, no message text.
 *
 * ⛔ NEVER TWICE: the teacher's state row is CLAIMED (compare-and-set on lastEmailAt, plus each due thread's row moved on
 * conditionally) in one transaction BEFORE the send, re-checking the whole rule; the send carries an idempotency key
 * made of the teacher and the claim's time. Then — the teacher-match-emails contract, unchanged:
 *   · 'sent'    → the claim stays;
 *   · 'refused' → nothing went out. A 429 is first retried once after its retry-after; a rate limit or a run-wide
 *                 refusal (`stopRun`: quota, key, sender) RELEASES the claim (conditionally — only if it is still ours) for
 *                 a later run and fails the unit, `stopRun` ending the run. A refusal of THIS message (validation — the
 *                 address comes from sign-in, so in practice a header or template fault) PARKS the claim: counted `invalid`,
 *                 the unit fails, and that thread is tried again only at its next stage — never every 30 minutes, and
 *                 a parked THIRD email, which has no next stage, not at all (Opus, gate rounds 1–3 and 5: released, a
 *                 bad row retried and reddened the unit; a "fail only if every send failed"
 *                 rule stayed green for a real fault at low volume);
 *   · 'unknown' → retried ONCE with the same key; still not 'sent' → the claim is KEPT: at worst an email is lost, never
 *                 doubled. Logged with ids only (no address).
 * ⛔ SEQUENTIAL AND PACED: Resend's 10 requests/second are shared with sign-in mail and the other crons — and at most
 * MESSAGE_EMAIL_RULES.maxSendsPerRun per run (`stopped: 'ceiling'`, a 200: the next run carries on); a run that reaches the
 * quiet hours stops the same way (`stopped: 'quiet'`).
 * ⛔ ONE TEACHER'S ERROR NEVER STOPS THE RUN (Opus, gate round 4): a throw while claiming or sending is counted `failed`
 * and the loop moves on — in a fixed plan order, one persistent error would otherwise starve everyone after it.
 * ⛔ ONE SENDER: both editions share the database, and teachers live on eno.vn — marketplace only (the box timer is
 * pinned to eno.vn:3001 too).
 * `?dryRun=1` answers what this run WOULD send — counts only, nothing claimed, nothing sent — for a check before the timer
 * is enabled. The answer stays under 200 bytes (eno-cron.sh prints only the first 200).
 */
export const GET = route({ auth: 'cron' }, async ({ req }) => {
  if (!IS_MARKETPLACE) return { ok: true, skipped: 'marketplace_only' }
  const dryRun = new URL(req.url).searchParams.get('dryRun') === '1'
  if (!dryRun && !mailEnabled()) return { ok: true, mail: 'disabled' }
  const startedAt = Date.now()

  const threads = await loadUnreadTeacherThreads(db)
  const teacherIds = [...new Set(threads.map((t) => t.teacherProfileId))]
  const [stateRows, ledgerRows, emailsLast24h] = teacherIds.length
    ? await Promise.all([
        db.teacherMessageEmailState.findMany({ where: { profileId: { in: teacherIds } }, select: { profileId: true, lastEmailAt: true, optedOutAt: true } }),
        db.teacherMessageEmailThread.findMany({ where: { conversationId: { in: threads.map((t) => t.conversationId) } }, select: { conversationId: true, emailedAt: true, kind: true } }),
        loadEmailsLast24h(db, teacherIds, startedAt),
      ])
    : [[], [], new Map<string, Set<number>>()]
  const states = new Map<string, TeacherEmailState>(stateRows.map((s) => [s.profileId, { lastEmailAt: s.lastEmailAt, optedOutAt: s.optedOutAt }]))
  const ledger = new Map<string, ThreadLedger>(ledgerRows.map((r) => [r.conversationId, { emailedAt: r.emailedAt, kind: r.kind }]))
  const plan = planMessageEmails(threads, ledger, states, emailsLast24h, startedAt)

  if (dryRun) {
    // `tokens`: whether the unsubscribe secret is configured — without it every send fails below (Opus, gate round 5).
    // first/second/third: THREADS due at each stage; `quiet`: the run fell in the quiet hours (so nothing is due).
    const at = (s: number) => plan.reduce((n, p) => n + p.due.filter((d) => d.stage === s).length, 0)
    return { ok: true, dryRun: true, unreadThreads: threads.length, teachers: plan.length, first: at(1), second: at(2), third: at(3), quiet: quietSoon(startedAt), tokens: !!mintUnsubscribeToken('dry-run') }
  }

  // The teacher's address: the ACCOUNT's current one first (Profile.email, mirrored from sign-in on every login), else the
  // copy the last profile save took (TeacherPrivate.email — a copy of the same, possibly stale).
  const found = plan.length
    ? await db.teacherProfile.findMany({
        where: { profileId: { in: plan.map((p) => p.teacherProfileId) } },
        select: { profileId: true, fullName: true, private: { select: { email: true } }, profile: { select: { email: true } } },
      })
    : []
  const byProfile = new Map(found.map((t) => [t.profileId, t]))

  const run = await sendMessageEmails(plan, {
    name: 'teacher-message-emails', list: 'teacher-messages', keyPrefix: 'teacher-messages',
    // The account's CURRENT address first (Opus, gate): TeacherPrivate.email is a copy taken at the last profile save.
    addressOf: (e) => { const t = byProfile.get(e.teacherProfileId); return t ? t.profile.email || t.private?.email : null },
    claim: (e, claimAt) => claimMessageEmail(db, e, claimAt),
    release: (e, claimAt, claimed) => releaseMessageEmail(db, e, claimAt, claimed.applied),
    render: (e, claimed, unsubscribeUrl) => renderTeacherMessages({
      counts: claimed.counts, unreadThreads: claimed.unreadThreads,
      origin: ORIGIN, unsubscribeUrl, recipientName: byProfile.get(e.teacherProfileId)?.fullName, siteName: SITE_NAME,
    }),
  }, startedAt)

  const body = messageEmailResult({ teachers: plan.length, ...run })
  return run.failed > 0 || run.invalid > 0 || (run.stopped && !RUN_PAUSES.has(run.stopped)) ? Response.json(body, { status: 500 }) : body
})
