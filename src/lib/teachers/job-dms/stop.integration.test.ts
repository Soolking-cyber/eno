import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { randomUUID } from 'node:crypto'

/**
 * ⛔ A STOP COUNTS WHENEVER IT IS WRITTEN, ON A REAL POSTGRES: the unit tests fake the database, so they cannot show which replies
 * processStops reads, nor what honourStop writes over a missing row. Opt-in, only against a SCRATCH database whose NAME ends in `_it`
 * and that holds the Prisma schema (see dm-guard.integration.test.ts for why the name and never the host):
 *   JOB_DM_IT=1 DATABASE_URL=postgresql://<you>@localhost:<port>/job_dm_it bunx --bun vitest run src/lib/teachers/job-dms/stop.integration.test.ts
 */
const DB_NAME = /^postgres(?:ql)?:\/\/[^/]+\/([^/?#]+)/.exec(process.env.DATABASE_URL ?? '')?.[1] ?? ''
const RUN = process.env.JOB_DM_IT === '1' && /_it$/.test(DB_NAME)

vi.mock('server-only', () => ({}))
vi.mock('next/server', async (orig) => ({ ...(await orig<Record<string, unknown>>()), after: (fn: () => unknown) => { void fn() } }))

describe.skipIf(!RUN)('job messages: who answered before eno switched them on', () => {
  let db: typeof import('@/lib/db').db
  let run: typeof import('./run')
  let c: typeof import('./constants')
  const operator = randomUUID()
  const now = new Date()
  const ago = (days: number) => new Date(now.getTime() - days * 86_400_000)
  const UNSURE = "I don't want to receive these job messages anymore, please take note, thanks"

  beforeAll(async () => {
    ;({ db } = await import('@/lib/db'))
    const [{ name }] = await db.$queryRaw<Array<{ name: string }>>`select current_database() as name`
    if (!/_it$/.test(name)) throw new Error('not a scratch database')
    run = await import('./run')
    c = await import('./constants')
    // An unsure answer stays unsure, so what an earlier run left would be counted again.
    await db.teacherJobDmConsent.deleteMany()
    await db.message.deleteMany()
    await db.profile.create({ data: { id: operator } })
    await (await import('./desk')).ensureJobsDeskSeller()
  }, 60_000)
  afterAll(async () => { await db?.$disconnect() })

  type Row = { optIn: boolean; optInAt?: Date; noticeVersion?: string; withdrawnAt?: Date; invitedAt?: Date }
  async function teacher(body: string, at: Date, row: Row | null, profile = true): Promise<string> {
    const id = randomUUID()
    await db.profile.create({ data: { id } })
    if (profile) await db.teacherProfile.create({ data: { profileId: id, status: 'live', fullName: 'IT teacher', headline: 'IT', nationality: 'GB', currentCity: 'hcmc', consentPublicAt: now } })
    if (row) await db.teacherJobDmConsent.create({ data: { profileId: id, ...row } })
    const convo = await db.conversation.create({ data: { buyerProfileId: id, sellerId: c.JOBS_DESK_SELLER_ID, sellerProfileId: operator } })
    await db.message.create({ data: { conversationId: convo.id, senderProfileId: id, body, createdAt: at } })
    return id
  }
  const rowOf = (profileId: string) => db.teacherJobDmConsent.findUnique({ where: { profileId } })

  it('a STOP writes the OFF row; an unsure reply waits or pauses; an own switch-on after it overrules it', async () => {
    const none = await teacher('STOP', ago(90), null)
    const invited = await teacher('STOP', ago(1), { optIn: false, invitedAt: ago(2) })
    const before = await teacher('STOP', ago(3), { optIn: true, optInAt: ago(1), noticeVersion: c.JOB_DM_DEFAULT_ON })
    const longBefore = await teacher('STOP', ago(90), { optIn: true, optInAt: ago(70), noticeVersion: c.JOB_DM_DEFAULT_ON })
    const accountOnly = await teacher('STOP', ago(1), { optIn: true, optInAt: ago(2), noticeVersion: c.JOB_DM_NOTICE_VERSION }, false)
    const own = await teacher('STOP', ago(3), { optIn: true, optInAt: ago(1), noticeVersion: c.JOB_DM_NOTICE_VERSION })
    const off = await teacher('STOP', ago(1), { optIn: false, optInAt: ago(5), noticeVersion: c.JOB_DM_DEFAULT_ON, withdrawnAt: ago(2) })
    const unsure = await teacher(UNSURE, ago(1), null)
    const unsureBefore = await teacher(UNSURE, ago(3), { optIn: true, optInAt: ago(1), noticeVersion: c.JOB_DM_DEFAULT_ON })

    const first = await run.processStops(operator, now)
    expect(first).toMatchObject({ n: 5, failed: 0, paused: 1 })
    expect(first.pending).toEqual(new Set([unsure, unsureBefore]))
    for (const id of [none, invited, before, longBefore, accountOnly]) expect(await rowOf(id)).toMatchObject({ optIn: false, withdrawnAt: now })
    expect(await rowOf(own)).toMatchObject({ optIn: true, withdrawnAt: null })
    expect(await rowOf(off)).toMatchObject({ optIn: false, withdrawnAt: ago(2) })
    expect(await rowOf(unsure)).toBeNull()
    expect(await rowOf(unsureBefore)).toMatchObject({ optIn: true, pausedAt: now })

    // Said once: the next run finds nothing to do.
    expect(await run.processStops(operator, now)).toMatchObject({ n: 0, failed: 0, paused: 0 })
    expect(await db.message.count({ where: { senderProfileId: operator } })).toBe(6)

    // The teacher switched on themselves while the run was working: the newer choice stays.
    const { honourStop } = await import('./desk')
    const thread = await db.conversation.findFirstOrThrow({ where: { buyerProfileId: own } })
    expect(await honourStop(own, operator, thread.id, ago(3), now)).toBe(false)
    expect(await rowOf(own)).toMatchObject({ optIn: true })
  })
})
