import { route } from '@/lib/api/handler'
import { db } from '@/lib/db'
import { mailEnabled } from '@/lib/mail'
import { mintUnsubscribeToken } from '@/lib/unsubscribe-token'
import { pickLocale } from '@/lib/admin-macros'
import { partnerInboxSellers } from '@/lib/partner-inbox'
import { renderReadUnanswered, renderSellerMessages } from '@/lib/emails/reply-reminder'
import { IS_MARKETPLACE, SITE_NAME } from '@/lib/edition'
import {
  claimMessageEmail, loadEmailsLast24h, loadUnreadThreads, messageEmailResult, planMessageEmails, quietSoon,
  releaseMessageEmail, type TeacherEmailState, type ThreadLedger,
} from '@/lib/teachers/message-emails'
import { ORIGIN, sendMessageEmails } from '@/lib/teachers/message-email-run'
import { claimReadEmail, loadReadThreads, planReadEmails } from '@/lib/teachers/read-unanswered'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
export const maxDuration = 900

/**
 * REPLY REMINDERS (owner, 2026-12-22) — every 30 minutes, two emails:
 *   1. SELLERS: an unread message about any listing but a teacher's, an hour and a day after it (message-emails.ts, audience
 *      'seller'). ⛔ Never the shops eno's own team answers (partner-inbox.ts): their mailboxes are eno's.
 *   2. TEACHERS who opened a message and wrote nothing back, once, two days after it (read-unanswered.ts).
 * ⛔ THE TIMER SHIPS OFF (POLICY in install-cron-timers.sh) — the owner switches it on after `?dryRun=1`.
 * The send contract is message-email-run.ts's; `list=messages` is one switch over every email about chats. A person due both
 * gets one: the second claim finds the state row moved on, and a later run carries it.
 */
export const GET = route({ auth: 'cron' }, async ({ req }) => {
  if (!IS_MARKETPLACE) return { ok: true, skipped: 'marketplace_only' }
  const dryRun = new URL(req.url).searchParams.get('dryRun') === '1'
  if (!dryRun && !mailEnabled()) return { ok: true, mail: 'disabled' }
  const now = Date.now()

  const skip = (await partnerInboxSellers()).map((s) => s.id)
  const [unread, read] = await Promise.all([loadUnreadThreads(db, 'seller', skip), loadReadThreads(db, now)])
  const ids = [...new Set([...unread, ...read].map((t) => t.teacherProfileId))]
  const [stateRows, ledgerRows, last24h] = ids.length
    ? await Promise.all([
        db.teacherMessageEmailState.findMany({ where: { profileId: { in: ids } }, select: { profileId: true, lastEmailAt: true, optedOutAt: true } }),
        db.teacherMessageEmailThread.findMany({ where: { conversationId: { in: unread.map((t) => t.conversationId) } }, select: { conversationId: true, emailedAt: true, kind: true } }),
        loadEmailsLast24h(db, ids, now),
      ])
    : [[], [], new Map<string, Set<number>>()]
  const states = new Map<string, TeacherEmailState>(stateRows.map((s) => [s.profileId, s]))
  const ledger = new Map<string, ThreadLedger>(ledgerRows.map((r) => [r.conversationId, r]))
  const sellers = planMessageEmails(unread, ledger, states, last24h, now, 'seller')
  const teachers = planReadEmails(read, states, last24h, now)

  if (dryRun) {
    const at = (s: number) => sellers.reduce((n, p) => n + p.due.filter((d) => d.stage === s).length, 0)
    return { ok: true, dryRun: true, unread: unread.length, sellers: sellers.length, first: at(1), second: at(2), read: read.length, teachers: teachers.length, quiet: quietSoon(now), tokens: !!mintUnsubscribeToken('dry-run') }
  }

  const people = await db.profile.findMany({ where: { id: { in: [...sellers, ...teachers].map((p) => p.teacherProfileId) } }, select: { id: true, email: true, locale: true } })
  const byId = new Map(people.map((p) => [p.id, p]))
  const addressOf = (e: { teacherProfileId: string }) => byId.get(e.teacherProfileId)?.email

  const a = await sendMessageEmails(sellers, {
    name: 'reply-reminders:sellers', list: 'messages', keyPrefix: 'reply-reminders/seller', addressOf,
    claim: (e, claimAt) => claimMessageEmail(db, e, claimAt),
    release: (e, claimAt, c) => releaseMessageEmail(db, e, claimAt, c.applied),
    render: (e, c, unsubscribeUrl) => renderSellerMessages({ counts: c.counts, lang: pickLocale(byId.get(e.teacherProfileId)?.locale), origin: ORIGIN, unsubscribeUrl, siteName: SITE_NAME }),
  }, now)
  // A run-wide stop (quota, quiet hours, deadline) ends the second list too.
  const b = a.stopped ? null : await sendMessageEmails(teachers, {
    name: 'reply-reminders:teachers', list: 'messages', keyPrefix: 'reply-reminders/teacher', addressOf,
    claim: (e, claimAt) => claimReadEmail(db, e, claimAt),
    release: (e, claimAt, c) => releaseMessageEmail(db, e, claimAt, c.applied),
    render: (_e, c, unsubscribeUrl) => renderReadUnanswered({ people: c.applied.length, origin: ORIGIN, unsubscribeUrl, siteName: SITE_NAME }),
  }, now)
  const sum = (k: 'sent' | 'failed' | 'invalid' | 'unknown' | 'skipped') => a[k] + (b?.[k] ?? 0)
  const stopped = a.stopped ?? b?.stopped ?? null
  const body = messageEmailResult({
    teachers: sellers.length + teachers.length, sent: sum('sent'), failed: sum('failed'), invalid: sum('invalid'), unknown: sum('unknown'), skipped: sum('skipped'),
    stopped, left: b ? b.left : a.left + teachers.length,
  })
  return body.ok ? body : Response.json(body, { status: 500 })
})
