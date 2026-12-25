// @vitest-environment node
import { beforeEach, describe, expect, it, vi } from 'vitest'

/** A flagged session's alert goes out whether or not its report could be saved, and every attempt carries ONE key. */
const h = vi.hoisted(() => ({ session: null as unknown, keys: [] as string[], tx: vi.fn(), updates: [] as Record<string, unknown>[], build: vi.fn() }))
vi.mock('@/lib/db', () => ({
  db: {
    classroomSession: { findUnique: async () => h.session, update: async (a: { data: Record<string, unknown> }) => { h.updates.push(a.data) } },
    $transaction: h.tx,
    $executeRaw: async () => 1,
  },
}))
vi.mock('@/lib/ratelimit', () => ({ kv: { set: async () => 'OK' } }))
vi.mock('@/lib/log', () => ({ logError: vi.fn(), logWarn: vi.fn() }))
vi.mock('@/lib/gemini', () => ({ getGeminiVertex: () => ({}) }))
vi.mock('./feedback-ai', () => ({ draftFeedback: h.build }))
vi.mock('@/lib/mail', () => ({ sendMailOnce: async (_m: unknown, o: { idempotencyKey: string }) => { h.keys.push(o.idempotencyKey) } }))

import { buildFeedback } from './feedback'

const turn = (over: Record<string, unknown>) => ({ seq: 1, status: 'ok', learnerText: 'hello', replyText: 'hi', reference: null, expectText: null, pron: null, assessStatus: 'done', heardAs: null, flag: null, aiCalls: 1, learnerMs: 900, ...over })
const session = (turns: unknown[], feedbackAttempts = 0) => ({
  id: 's1', status: 'ended', feedbackStatus: 'pending', feedbackAttempts, endedAt: new Date(0), startedAt: new Date(0), planSnapshot: {}, planId: null,
  mode: 'voice', usedSeconds: 60, learnerSpeechMs: 900, avatarChars: 10, enrollment: null, turns,
})
const DRAFT = { summary: 's', summaryVi: 's', wins: [], mistakes: [], tips: new Map(), focusWordsUsed: [], newWords: [], focusFound: [], rightAgain: [], nextPlan: { brief: '' }, calls: 1 }
const FLAGGED = turn({ seq: 0, flag: 'harm' })

beforeEach(() => {
  vi.stubEnv('ADMIN_EMAILS', 'a@example.com')
  h.keys.length = 0
  h.updates.length = 0
  h.tx.mockReset().mockRejectedValue(new Error('write failed'))
  h.build.mockReset().mockResolvedValue(DRAFT)
})

describe('a flagged session whose report cannot be saved', () => {
  it.each([['the full report', [FLAGGED, turn({})]], ['the empty report', [FLAGGED]]])('%s: a person is told on every attempt, under one key', async (_name, turns) => {
    for (const [attempts, answer] of [[0, 'pending'], [1, 'pending'], [2, 'failed']] as const) {
      h.session = session(turns, attempts)
      expect(await buildFeedback('s1')).toBe(answer)
    }
    expect(h.updates.map((u) => u.feedbackStatus)).toEqual(['pending', 'pending', 'failed'])
    expect(h.keys).toHaveLength(3)
    expect(new Set(h.keys)).toEqual(new Set(['classroom-safety-s1-0']))
  })

  it('an unflagged session alerts nobody', async () => {
    h.session = session([turn({})])
    expect(await buildFeedback('s1')).toBe('pending')
    expect(h.keys).toEqual([])
  })
})
