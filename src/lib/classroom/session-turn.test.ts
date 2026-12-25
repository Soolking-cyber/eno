// @vitest-environment node
import { expect, it, vi } from 'vitest'

// processTurn with the database mocked: a failure after the turn is reserved gives the row back (the rows against a real
// Postgres: flows.pg.test.ts).
const h = vi.hoisted(() => ({ updates: [] as unknown[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/log', () => ({ logError: () => {}, logWarn: () => {} }))
vi.mock('@/lib/gemini', () => ({ getGeminiVertex: () => null }))
vi.mock('./config', () => ({ classroomOpenFor: async () => ({ open: true }) }))
vi.mock('./azure-speech', () => ({ assess: vi.fn(), speechConfig: () => null }))
vi.mock('./tutor-ai', () => ({ tutorTurnStream: vi.fn() }))
vi.mock('./llm-openai', () => ({ openAiConfig: () => null }))
vi.mock('./session-voice', () => ({ speakerFor: vi.fn() }))
vi.mock('./own-voice', () => ({ tutorVoice: vi.fn() }))
vi.mock('./turn-stream', () => ({ replayTurn: vi.fn(), streamTurn: vi.fn() }))
vi.mock('./safety', () => ({ alertSafetyTeam: vi.fn(), safetyReply: vi.fn(), safetySupport: vi.fn() }))
vi.mock('@/lib/db', () => {
  const session = {
    status: 'live', endsAt: new Date(Date.now() + 600_000), learnerId: null, learner: null, enrollment: null, testerId: 'p1', planSnapshot: null,
    avatar: { name: 'T', persona: '', voice: null, ownVoiceId: null, teacherProfileId: 't', traits: {}, teacherProfile: { profileId: 'p2' } },
  }
  const db = {
    classroomSession: { findUnique: async () => session, update: async () => ({}) },
    classroomTurn: {
      findUnique: async () => null,
      findFirst: async () => null,
      create: async () => ({ id: 'turn-row', seq: 1 }),
      findMany: async () => { throw new Error('connection lost') },
      update: async (a: unknown) => { h.updates.push(a); return {} },
    },
    $executeRaw: async () => 1,
    $transaction: async (fn: (tx: unknown) => Promise<unknown>) => fn(db),
  }
  return { db }
})

const { processTurn } = await import('./session-turn')

it('a history that cannot be read fails the reserved turn at once, so the next one is not kept waiting', async () => {
  await expect(processTurn('s1', 'p1', 'turn-abcdefgh', null, new Date(), { text: 'Hello', ms: 900 })).rejects.toMatchObject({ code: 'tutor_unavailable', status: 503 })
  expect(h.updates).toMatchObject([{ where: { id: 'turn-row' }, data: { status: 'failed' } }])
})
