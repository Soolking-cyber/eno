import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { ApplyByNoticeRow } from './apply-by-notice'

// The "Apply by" notice (owner, 2026-12-09): a first-party job whose day has passed in Vietnam tells its employer once per
// day stated — a hidden record + one bell row, EN or VI — and never a linked, closed, unpublished or still-open job.

type Row = Record<string, any>
const h = vi.hoisted(() => ({
  rows: [] as Row[],
  notifications: [] as Row[],
  findManyArgs: null as Row | null,
  scoped: 0,
  failCreateFor: null as string | null,
}))

vi.mock('server-only', () => ({}))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (where: Row) => { h.scoped++; return { AND: [where, { sellerId: { notIn: ['desk'] } }] } } }))
vi.mock('@/lib/db', () => {
  const db: Row = {
    listing: {
      findMany: async (args: Row) => { h.findManyArgs = args; return h.rows.slice(0, args.take) },
      findUnique: async ({ where }: Row) => h.rows.find((r) => r.id === where.id) ?? null,
    },
    notification: {
      findMany: async ({ where }: Row) => h.notifications.filter((n) => where.id.in.includes(n.id)).map((n) => ({ id: n.id })),
      // ON CONFLICT (id) DO NOTHING, as Postgres does it.
      createMany: async ({ data, skipDuplicates }: Row) => {
        let count = 0
        for (const d of data as Row[]) {
          if (h.failCreateFor && d.listingId === h.failCreateFor && d.type === 'system') throw new Error('write failed')
          if (h.notifications.some((n) => n.id === d.id)) {
            if (!skipDuplicates) throw new Error('unique violation')
            continue
          }
          h.notifications.push({ read: false, ...d })
          count++
        }
        return { count }
      },
    },
  }
  // An interactive transaction: the callback's writes are kept only if it does not throw.
  db.$transaction = async (fn: (tx: Row) => Promise<unknown>) => {
    const before = [...h.notifications]
    try { return await fn(db) } catch (e) { h.notifications = before; throw e }
  }
  return { db }
})

const {
  APPLY_BY_NOTICE, APPLY_BY_NOTICE_WHERE, applyByNoticeBellId, applyByNoticeRecordId, applyByNoticeText, pastApplyBy,
  sendApplyByNotices,
} = await import('./apply-by-notice')

/** 09:00 ICT on 10 Dec 2026, the cron's hour: today in Vietnam is 2026-12-10. */
const NOW = new Date('2026-12-10T02:00:00Z')
const TODAY = '2026-12-10'

const job = (over: Row = {}, applyBy: string | null = '2026-12-09'): ApplyByNoticeRow => ({
  id: 'L1', title: 'English teacher, District 7', status: 'active', verified: true, affiliateUrl: null, listingType: 'job',
  attributes: applyBy === null ? JSON.stringify({ jobtype: ['fulltime'] }) : JSON.stringify({ jobtype: ['fulltime'], applyBy }),
  category: { slug: 'jobs' }, seller: { ownerId: 'owner-1', owner: { locale: 'en' } },
  ...over,
}) as ApplyByNoticeRow
const bells = () => h.notifications.filter((n) => n.type === 'system')
const records = () => h.notifications.filter((n) => n.type === 'job_apply_by_noticed')

beforeEach(() => {
  h.rows = []; h.notifications = []; h.findManyArgs = null; h.scoped = 0; h.failCreateFor = null
})

describe('which jobs are due (pastApplyBy — the read\'s filter, field by field)', () => {
  it('a day BEFORE today in Vietnam is past; today and later are not (the day itself still takes applications)', () => {
    expect(pastApplyBy(job({}, '2026-12-09'), TODAY)).toBe('2026-12-09')
    expect(pastApplyBy(job({}, '2026-11-01'), TODAY)).toBe('2026-11-01')
    expect(pastApplyBy(job({}, TODAY), TODAY)).toBeNull()
    expect(pastApplyBy(job({}, '2026-12-11'), TODAY)).toBeNull()
  })

  it('a linked job is never told (the importer expires it) — nor a job that is not live', () => {
    expect(pastApplyBy(job({ affiliateUrl: 'https://jobs.example/1' }), TODAY)).toBeNull()
    for (const status of ['sold', 'hidden', 'expired', 'stale', 'removed']) expect(pastApplyBy(job({ status }), TODAY)).toBeNull()
    expect(pastApplyBy(job({ verified: false }), TODAY)).toBeNull()
  })

  it('only a hiring post, on a storefront someone owns', () => {
    expect(pastApplyBy(job({ listingType: 'wanted' }), TODAY)).toBeNull()
    expect(pastApplyBy(job({ category: { slug: 'services' } }), TODAY)).toBeNull()
    expect(pastApplyBy(job({ seller: { ownerId: null, owner: null } }), TODAY)).toBeNull()
  })

  it('no day, a day that is not a real one, or unreadable attributes: nothing to tell', () => {
    expect(pastApplyBy(job({}, null), TODAY)).toBeNull()
    expect(pastApplyBy(job({}, '2026-02-31'), TODAY)).toBeNull()
    expect(pastApplyBy(job({ attributes: '{"applyBy":' }), TODAY)).toBeNull()
    expect(pastApplyBy(job({ attributes: null }), TODAY)).toBeNull()
  })

  it('the read asks the database for exactly that set, through the edition scope', async () => {
    await sendApplyByNotices(NOW)
    expect(h.scoped).toBe(1)
    expect(h.findManyArgs!.where.AND[0]).toEqual(APPLY_BY_NOTICE_WHERE)
    expect(APPLY_BY_NOTICE_WHERE).toEqual({
      status: 'active', verified: true, affiliateUrl: null, listingType: 'job', category: { slug: 'jobs' },
      seller: { ownerId: { not: null } }, attributes: { contains: '"applyBy"' },
    })
    expect(h.findManyArgs!.take).toBe(APPLY_BY_NOTICE.SCAN_MAX)
  })
})

describe('sendApplyByNotices', () => {
  it('past → told; today, future, linked and inactive → not', async () => {
    h.rows = [
      job({ id: 'past' }, '2026-12-09'),
      job({ id: 'today' }, TODAY),
      job({ id: 'future' }, '2027-01-15'),
      job({ id: 'linked', affiliateUrl: 'https://jobs.example/1' }, '2026-12-01'),
      job({ id: 'sold', status: 'sold' }, '2026-12-01'),
      job({ id: 'held', verified: false }, '2026-12-01'),
    ]
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 1, due: 1 })
    expect(bells().map((b) => b.listingId)).toEqual(['past'])
  })

  it('reads the day in Vietnam, not UTC: at 00:30 ICT on the 10th the 9th has passed', async () => {
    h.rows = [job({}, '2026-12-09')]
    expect(await sendApplyByNotices(new Date('2026-12-09T16:59:00Z'))).toEqual({ notified: 0, due: 0 }) // 23:59 ICT on the 9th
    expect(await sendApplyByNotices(new Date('2026-12-09T17:30:00Z'))).toEqual({ notified: 1, due: 1 })
  })

  it('writes a hidden record and one bell to the owner, linking the edit page', async () => {
    h.rows = [job()]
    await sendApplyByNotices(NOW)
    expect(records()).toEqual([
      { id: applyByNoticeRecordId('L1', '2026-12-09'), recipientId: 'owner-1', type: 'job_apply_by_noticed', title: '', listingId: 'L1', read: true },
    ])
    expect(bells()).toEqual([{
      id: applyByNoticeBellId('L1', '2026-12-09'), recipientId: 'owner-1', type: 'system', read: false, listingId: 'L1', url: '/listings/L1/edit',
      ...applyByNoticeText('en', 'English teacher, District 7'),
    }])
  })

  it('⛔ once: a re-run, and a re-run after the employer deleted the bell, tell nobody again', async () => {
    h.rows = [job()]
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 1, due: 1 })
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 0, due: 0 })
    expect(await sendApplyByNotices(new Date('2026-12-20T02:00:00Z'))).toEqual({ notified: 0, due: 0 })
    h.notifications = h.notifications.filter((n) => n.type !== 'system') // the bell's ✕ (record rows are never deleted)
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 0, due: 0 })
    expect(bells()).toHaveLength(0)
  })

  it('an extended day is a new one: nothing while it is ahead, told again once it has passed too', async () => {
    h.rows = [job({}, '2026-12-09')]
    await sendApplyByNotices(NOW)
    h.rows = [job({}, '2026-12-20')] // the employer set a new day on the edit page
    expect(await sendApplyByNotices(new Date('2026-12-15T02:00:00Z'))).toEqual({ notified: 0, due: 0 })
    expect(await sendApplyByNotices(new Date('2026-12-20T02:00:00Z'))).toEqual({ notified: 0, due: 0 }) // the day itself
    expect(await sendApplyByNotices(new Date('2026-12-21T02:00:00Z'))).toEqual({ notified: 1, due: 1 })
    expect(bells().map((b) => b.id)).toEqual([applyByNoticeBellId('L1', '2026-12-09'), applyByNoticeBellId('L1', '2026-12-20')])
    expect(await sendApplyByNotices(new Date('2026-12-22T02:00:00Z'))).toEqual({ notified: 0, due: 0 })
  })

  it('re-reads the row before writing: a day changed (or a job closed) since the read is not told about', async () => {
    const read = job({}, '2026-12-09')
    h.rows = [read]
    const { db } = await import('@/lib/db')
    const spy = vi.spyOn(db.listing, 'findUnique').mockResolvedValueOnce(job({}, '2027-01-10') as never).mockResolvedValueOnce(job({ status: 'sold' }) as never)
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 0, due: 1 })
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 0, due: 1 })
    expect(h.notifications).toEqual([])
    spy.mockRestore()
  })

  it('at most MAX_PER_RUN bells a run; the rest the next day', async () => {
    h.rows = Array.from({ length: APPLY_BY_NOTICE.MAX_PER_RUN + 20 }, (_, i) => job({ id: `L${i}`, seller: { ownerId: `o${i}`, owner: null } }))
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: APPLY_BY_NOTICE.MAX_PER_RUN, due: APPLY_BY_NOTICE.MAX_PER_RUN + 20 })
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 20, due: 20 })
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 0, due: 0 })
  })

  it('a failed write is rolled back with its record and retried next run; the others still go', async () => {
    h.rows = [job({ id: 'A' }), job({ id: 'B', seller: { ownerId: 'owner-2', owner: { locale: 'vi' } } })]
    h.failCreateFor = 'A'
    const err = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 1, due: 2 })
    expect(h.notifications.some((n) => n.listingId === 'A')).toBe(false)
    h.failCreateFor = null
    expect(await sendApplyByNotices(NOW)).toEqual({ notified: 1, due: 1 })
    expect(bells().map((b) => b.listingId).sort()).toEqual(['A', 'B'])
    err.mockRestore()
  })
})

describe('the words, EN and VI', () => {
  it('English: the job by its own title; the day has passed, off Google Jobs and the jobs board, extend it or mark it sold', () => {
    const t = applyByNoticeText('en', 'English teacher, District 7')
    expect(t.title).toBe('English teacher, District 7')
    expect(t.body).toBe('“Apply by” day passed: it’s off Google Jobs and eno’s jobs board. Extend the date, or mark it sold in My listings.')
  })

  it('Vietnamese for a Vietnamese account, with the dashboard\'s own labels', () => {
    const t = applyByNoticeText('vi', 'Tuyển giáo viên tiếng Anh, Quận 7')
    expect(t.title).toBe('Tuyển giáo viên tiếng Anh, Quận 7')
    expect(t.body).toBe('Quá hạn nộp hồ sơ, tin đã rời Google Jobs và bảng việc làm eno. Hãy gia hạn, hoặc chọn “Đã bán” ở Tin của tôi.')
  })

  it('the body fits the bell\'s three clamped lines (~110 characters) in both languages, the actions included', () => {
    for (const l of ['en', 'vi'] as const) {
      const { body } = applyByNoticeText(l, 'x')
      expect(body.length).toBeLessThanOrEqual(115)
      expect(body).toContain('Google Jobs')
    }
    expect(applyByNoticeText('en', 'x').body).toMatch(/Extend the date.*mark it sold in My listings/)
    expect(applyByNoticeText('vi', 'x').body).toMatch(/gia hạn.*“Đã bán” ở Tin của tôi/)
  })

  it('any other or no locale reads English; a long title is cut to 80; no title falls back', () => {
    expect(applyByNoticeText(null, 'x').body).toBe(applyByNoticeText('en', 'x').body)
    expect(applyByNoticeText('ko', 'x').body).toBe(applyByNoticeText('en', 'x').body)
    expect(applyByNoticeText('en', `  ${'a'.repeat(120)}  `).title).toBe('a'.repeat(80))
    expect(applyByNoticeText('en', '  ').title).toBe('Your job post')
    expect(applyByNoticeText('vi', null).title).toBe('Tin tuyển dụng của bạn')
  })

  it('the bell goes in the owner\'s stored language', async () => {
    h.rows = [job({ title: 'Tuyển giáo viên', seller: { ownerId: 'owner-1', owner: { locale: 'vi' } } })]
    await sendApplyByNotices(NOW)
    expect(bells()[0]).toMatchObject(applyByNoticeText('vi', 'Tuyển giáo viên'))
  })
})
