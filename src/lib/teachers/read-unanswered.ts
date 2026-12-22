import { db as defaultDb } from '@/lib/db'
import { liveForSeller } from '@/lib/unread'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { blockedConversationIds } from '@/lib/user-blocks'
import {
  LOST, MESSAGE_EMAIL_RULES, claimState, isLostClaim, mayEmail, parseKind, quietSoon,
  type TeacherEmailState, type ThreadLedger,
} from '@/lib/teachers/message-emails'

type Db = typeof defaultDb

/**
 * "DID YOU MEAN TO REPLY?" (owner, 2026-12-22): ONE email to a teacher who OPENED a message and wrote nothing back, two days
 * after it. The unread emails (message-emails.ts) stop the moment a thread is opened, so 5 of 12 unanswered chats got silence.
 *
 * ⛔ ONCE ABOUT A MESSAGE, and not again in the thread until another unread email has moved its row on. Recorded in the same row as the unread emails, kind `read@<the message's time>`: parseKind reads it as
 * stage 0 with that anchor, so a NEW message after it starts an ordinary unread episode.
 * ⛔ NEVER AFTER THE THIRD UNREAD EMAIL about the same message: that one said it was the last.
 * ⛔ AN ANSWER IS ANY SIGN OF ONE: the teacher EVER wrote in the chat (sharing contact details writes a line too) — a chat that ended
 * on the school's "Great, thanks!" was answered (opus, commit gate) — or reacted to the newest message, or deleted the chat
 * (liveForSeller). ⛔ Never about a suspended sender's message.
 * ⛔ NOT WHILE THEY ARE ON THE SITE: someone seen in the last three hours may be writing the answer.
 * The per-person bounds, the quiet hours and MAX_AGE are message-emails.ts's own.
 */
export const READ_UNANSWERED = { afterMs: 48 * 60 * 60 * 1000, notSeenForMs: 3 * 60 * 60 * 1000, maxThreads: 5000 } as const
export const readKind = (at: Date) => `read@${at.toISOString()}`

export type ReadThread = { conversationId: string; teacherProfileId: string; messageAt: Date; row: ThreadLedger | null }
export type PlannedReadEmail = { teacherProfileId: string; due: { conversationId: string; messageAt: Date; prev: ThreadLedger | null }[]; hadState: boolean; prevLastEmailAt: Date | null }

/** The threads a teacher read and left, with the row about each. `extra` narrows it to a claim's re-check. Read-only. */
export async function loadReadThreads(client: Pick<Db, 'conversation' | 'message'>, now: number, extra: object = {}, blocked?: Set<string>): Promise<ReadThread[]> {
  const found = await client.conversation.findMany({
    where: {
      AND: [
        extra,
        { sellerUnread: 0, sellerProfileId: { not: null }, lastMessageAt: { gte: new Date(now - MESSAGE_EMAIL_RULES.maxAgeMs) } },
        { listing: { listingType: TEACHER_LISTING_TYPE } },
        { sellerProfile: { is: {
          teacherProfile: { is: { status: 'live' } },
          OR: [{ lastSeenAt: null }, { lastSeenAt: { lt: new Date(now - READ_UNANSWERED.notSeenForMs) } }],
        } } },
        liveForSeller(),
        { buyer: { is: { enforcementState: { not: 'suspended' } } } },
      ],
    },
    select: {
      id: true, buyerProfileId: true, sellerProfileId: true,
      messages: { where: { deletedAt: null }, orderBy: { createdAt: 'desc' }, take: 1, select: { senderProfileId: true, createdAt: true, reactions: { select: { profileId: true } } } },
      teacherMessageEmail: { select: { emailedAt: true, kind: true } },
    },
    orderBy: { lastMessageAt: 'desc' },
    take: READ_UNANSWERED.maxThreads,
  })
  // Every (chat, writer) pair among them: one query, whatever the number of chats.
  const wrote = found.length
    ? new Set((await client.message.groupBy({ by: ['conversationId', 'senderProfileId'], where: { conversationId: { in: found.map((c) => c.id) } } })).map((g) => `${g.conversationId} ${g.senderProfileId}`))
    : new Set<string>()
  const out: ReadThread[] = []
  const hidden = new Map<string, Set<string>>()
  for (const c of found) {
    const m = c.messages[0]
    const teacher = c.sellerProfileId!
    if (!m || teacher === c.buyerProfileId || m.senderProfileId !== c.buyerProfileId || wrote.has(`${c.id} ${teacher}`)) continue
    if (m.reactions.some((r) => r.profileId === teacher)) continue
    if (!hidden.has(teacher)) hidden.set(teacher, blocked ?? new Set(await blockedConversationIds(teacher)))
    if (hidden.get(teacher)!.has(c.id)) continue
    out.push({ conversationId: c.id, teacherProfileId: teacher, messageAt: m.createdAt, row: c.teacherMessageEmail })
  }
  return out
}

/** Whether this thread is due now. Pure. */
export function readThreadDue(t: ReadThread, now: number): boolean {
  const age = now - t.messageAt.getTime()
  if (age < READ_UNANSWERED.afterMs || age > MESSAGE_EMAIL_RULES.maxAgeMs) return false
  if (!t.row) return true
  if (t.row.kind.startsWith('read@')) return false
  if (now - t.row.emailedAt.getTime() < MESSAGE_EMAIL_RULES.threadGapMs) return false
  return !(parseKind(t.row.kind).stage === 3 && t.row.emailedAt.getTime() >= t.messageAt.getTime())
}

/** One email per teacher, covering every thread due. Pure. */
export function planReadEmails(threads: ReadThread[], states: Map<string, TeacherEmailState>, last24h: Map<string, Set<number>>, now: number): PlannedReadEmail[] {
  if (quietSoon(now)) return []
  const by = new Map<string, ReadThread[]>()
  for (const t of threads) if (readThreadDue(t, now)) by.set(t.teacherProfileId, [...(by.get(t.teacherProfileId) ?? []), t])
  return [...by].flatMap(([teacherProfileId, list]) => {
    const state = states.get(teacherProfileId)
    if (!mayEmail(state, last24h.get(teacherProfileId), now)) return []
    return [{
      teacherProfileId, hadState: !!state, prevLastEmailAt: state?.lastEmailAt ?? null,
      due: list.slice(0, MESSAGE_EMAIL_RULES.maxThreadsPerEmail).map((t) => ({ conversationId: t.conversationId, messageAt: t.messageAt, prev: t.row })),
    }]
  })
}

/** Claim before sending, as message-emails.ts claimMessageEmail: the state row, a full re-read, then each thread's row. */
export async function claimReadEmail(db: Db, e: PlannedReadEmail, claimAt: Date): Promise<{ applied: PlannedReadEmail['due'] } | null> {
  const now = claimAt.getTime()
  if (quietSoon(now)) return null
  const blocked = new Set(await blockedConversationIds(e.teacherProfileId))
  try {
    return await db.$transaction(async (tx) => {
      await claimState(tx, e, claimAt)
      const still = new Map((await loadReadThreads(tx, now, { id: { in: e.due.map((d) => d.conversationId) }, sellerProfileId: e.teacherProfileId }, blocked)).map((t) => [t.conversationId, t]))
      const applied = e.due.filter((d) => still.get(d.conversationId)?.messageAt.getTime() === d.messageAt.getTime())
      if (!applied.length) throw LOST
      for (const d of applied) {
        const data = { emailedAt: claimAt, kind: readKind(d.messageAt) }
        if (!d.prev) await tx.teacherMessageEmailThread.create({ data: { conversationId: d.conversationId, profileId: e.teacherProfileId, ...data } })
        else {
          const moved = await tx.teacherMessageEmailThread.updateMany({ where: { conversationId: d.conversationId, emailedAt: d.prev.emailedAt, kind: d.prev.kind }, data })
          if (moved.count !== 1) throw LOST
        }
      }
      return { applied }
    }, { timeout: 20_000 })
  } catch (err) {
    if (isLostClaim(err)) return null
    throw err
  }
}
