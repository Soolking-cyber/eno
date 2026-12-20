import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'
import { identityMarkHidden } from '@/lib/teachers/identity-mark'

// The teacher's part of the account export: a private intro video is DISCLOSED as existing — never its storage path —
// with the record of where it was asked for and sent; and (2026-10-08) every job match the AI judge made about the
// teacher, with what eno did with it — the AI's assessment of a person is that person's data.
// The four reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md): another teacher's rows, a lead's match,
// a thread with no seller account and an orphaned reveal sit beside the teacher's own, and must stay out.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
const { teacherExportOf } = await import('./export')

const P1 = '00000000-0000-4000-8000-0000000000a1' // the teacher
const P2 = '00000000-0000-4000-8000-0000000000a2' // another teacher
const SCHOOL = '00000000-0000-4000-8000-0000000000b1'
const NOBODY = '00000000-0000-4000-8000-0000000000b2' // a profile with no teacher profile

const GRANT = new Date('2026-10-09T01:00:00Z')
const WITHDRAWN = new Date('2026-10-12T01:00:00Z')
const at = (h: number) => new Date(Date.UTC(2026, 9, 20, h))

const listing = (id: string, sellerId: string, categoryId: string, title: string) => ({
  id, sellerId, categoryId, title, description: 'd', price: 0, location: 'l', city: 'c', images: '[]',
})

/** The ORIGINAL Prisma 7 reads (before the port), run on the same rows: the port must give the same export. */
async function original7(profileId: string) {
  const { db7: db } = await pg8()
  const row = await db.teacherProfile.findUnique({
    where: { profileId },
    include: { private: { select: { phone: true, email: true, cvFileName: true, videoPath: true, updatedAt: true, coverZalo: true, coverZaloAt: true, coverZaloVersion: true, coverZaloWithdrawnAt: true, coverZaloInvitedAt: true } } },
  })
  if (!row) return null
  const { private: priv, ...rest } = row
  const [videoShares, matches, zaloSeenBy] = await Promise.all([
    db.teacherVideoShare.findMany({
      where: { conversation: { sellerProfileId: profileId } },
      select: { conversationId: true, requestedAt: true, sharedAt: true, revokedAt: true },
      orderBy: { conversationId: 'asc' },
    }),
    db.teacherJobMatch.findMany({
      where: { teacherProfileId: row.id },
      select: {
        listingId: true, score: true, reasons: true, concerns: true, decision: true, modelVersions: true, staffStatus: true,
        createdAt: true, emailedAt: true, listing: { select: { title: true } },
      },
      orderBy: { createdAt: 'desc' },
    }),
    db.teacherZaloReveal.findMany({ where: { teacherProfileId: row.id }, select: { viewerName: true, grantAt: true, revealedAt: true }, orderBy: { revealedAt: 'desc' } }),
  ])
  return {
    ...rest,
    identityMark: { hidden: identityMarkHidden(rest), shownAgainAt: rest.identityMarkAt, hiddenAt: rest.identityMarkWithdrawnAt, wordsVersion: rest.identityMarkNoticeVersion },
    private: priv ? { phone: priv.phone, email: priv.email, cvFileName: priv.cvFileName, updatedAt: priv.updatedAt, hasPrivateVideo: !!priv.videoPath } : null,
    coverZalo: priv ? { number: priv.coverZalo, grantedAt: priv.coverZaloAt, noticeVersion: priv.coverZaloVersion, withdrawnAt: priv.coverZaloWithdrawnAt, invitedAt: priv.coverZaloInvitedAt, seenBy: zaloSeenBy } : null,
    videoShares,
    matches: matches.map(({ listing, ...m }) => ({ ...m, jobTitle: listing.title })),
  }
}

/** Sets the teacher's identity-mark columns (the label's cases). */
async function identity(on: boolean, markAt: Date | null, version: string | null, withdrawnAt: Date | null) {
  const { db7 } = await pg8()
  await db7.teacherProfile.update({ where: { id: 'tp1' }, data: { identityMarkOn: on, identityMarkAt: markAt, identityMarkNoticeVersion: version, identityMarkWithdrawnAt: withdrawnAt } })
}

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({ data: [{ id: P1 }, { id: P2 }, { id: SCHOOL }, { id: NOBODY }] })
  await db7.category.createMany({
    data: [
      { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
      { id: 'jobs', name: 'Jobs', nameVi: 'Việc làm', slug: 'jobs', icon: 'i', color: 'c' },
    ],
  })
  await db7.seller.createMany({ data: [{ id: 's1', name: 'Jane', ownerId: P1 }, { id: 's2', name: 'John', ownerId: P2 }, { id: 'school', name: 'School', ownerId: SCHOOL }, { id: 'loose', name: 'Unclaimed' }] })
  await db7.listing.createMany({
    data: [
      listing('lt1', 's1', 'teachers', 'Jane Doe'), listing('lt2', 's2', 'teachers', 'John Roe'),
      listing('j1', 'school', 'jobs', 'IELTS Instructor'), listing('j2', 'school', 'jobs', 'Kindergarten Teacher'), listing('j3', 'school', 'jobs', 'Maths Tutor'),
    ],
  })
  const base = { headline: 'h', nationality: 'GB', currentCity: 'hcmc', consentPublicAt: GRANT }
  await db7.teacherProfile.createMany({
    data: [
      {
        ...base, id: 'tp1', profileId: P1, listingId: 'lt1', fullName: 'Jane Doe', videoOnRequest: true, videoUrl: null,
        languages: ['French', 'Vietnamese'], teachAreas: ['online', 'd1'], subjects: ['english'], expectedSalaryM: 32.5, availableFrom: new Date('2026-11-01T00:00:00Z'),
        experience: [{ role: 'Teacher', employer: 'ILA', city: 'HCMC', from: '2020', to: '2024' }], certificates: [{ type: 'CELTA', year: 2019 }],
        matchEmailOptIn: true, matchEmailOptInAt: GRANT, matchEmailNoticeVersion: '2026-10-08', matchEmailWithdrawnAt: null,
        identityMarkOn: false, identityMarkAt: GRANT, identityMarkNoticeVersion: '2026-10-16', identityMarkWithdrawnAt: WITHDRAWN,
      },
      { ...base, id: 'tp2', profileId: P2, listingId: 'lt2', fullName: 'John Roe' },
    ],
  })
  await db7.teacherPrivate.createMany({
    data: [
      { teacherProfileId: 'tp1', phone: '0901234567', email: 'jane@example.com', cvFileName: 'cv.pdf', cvPath: 'p1/cv.pdf', videoPath: 'p1/aaaa.mp4', coverZalo: '0901234567', coverZaloAt: at(3), coverZaloVersion: '2026-10-28', coverZaloWithdrawnAt: null, coverZaloInvitedAt: at(2) },
      { teacherProfileId: 'tp2', phone: '0907654321', videoPath: 'p2/bbbb.mp4' },
    ],
  })
  // Threads: two on the teacher's side (written out of id order), one on the other teacher's, one with no seller account.
  await db7.conversation.createMany({
    data: [
      { id: 'c2', listingId: 'lt1', buyerProfileId: NOBODY, sellerId: 's1', sellerProfileId: P1 },
      { id: 'c1', listingId: 'lt1', buyerProfileId: SCHOOL, sellerId: 's1', sellerProfileId: P1 },
      { id: 'c3', listingId: 'lt2', buyerProfileId: SCHOOL, sellerId: 's2', sellerProfileId: P2 },
      { id: 'c4', listingId: null, buyerProfileId: SCHOOL, sellerId: 'loose', sellerProfileId: null },
    ],
  })
  await db7.teacherVideoShare.createMany({
    data: [
      { conversationId: 'c2', requestedAt: at(1), sharedAt: null, revokedAt: null },
      { conversationId: 'c1', requestedAt: at(1), sharedAt: at(2), revokedAt: at(4) },
      { conversationId: 'c3', requestedAt: at(5), sharedAt: at(6), revokedAt: null },
      { conversationId: 'c4', requestedAt: at(5), sharedAt: null, revokedAt: null },
    ],
  })
  const judge = { judge: 'claude-haiku-5-5', effort: 'medium', route: 'subscription', prompt: 'teachers-judge-v2' }
  await db7.teacherJobMatch.createMany({
    data: [
      { teacherProfileId: 'tp1', listingId: 'j2', score: 61, reasons: ['Kids'], concerns: ['no TEFL'], decision: 'reject_sample', modelVersions: judge, staffStatus: null, createdAt: at(1), emailedAt: null },
      { teacherProfileId: 'tp1', listingId: 'j1', score: 84, reasons: ['IELTS 8.0'], concerns: [], decision: 'match', modelVersions: judge, staffStatus: 'called', createdAt: at(3), emailedAt: at(4) },
      { teacherProfileId: 'tp1', listingId: 'j3', score: 70, reasons: [], concerns: [], decision: 'match', modelVersions: {}, staffStatus: null, createdAt: at(2), emailedAt: null },
      { teacherProfileId: 'tp2', listingId: 'j1', score: 90, reasons: ['other'], concerns: [], decision: 'match', modelVersions: judge, createdAt: at(5) },
      { teacherProfileId: null, leadId: 'lead-1', listingId: 'j1', score: 50, reasons: [], concerns: [], decision: 'match', modelVersions: {}, createdAt: at(6) },
    ],
  })
  await db7.teacherZaloReveal.createMany({
    data: [
      { viewerProfileId: SCHOOL, viewerName: 'School One', teacherProfileId: 'tp1', grantAt: at(3), day: '2026-10-20', revealedAt: at(5) },
      { viewerProfileId: null, viewerName: 'School Two', teacherProfileId: 'tp1', grantAt: at(3), day: '2026-10-20', revealedAt: at(7) },
      { viewerProfileId: SCHOOL, viewerName: 'Other teacher\'s school', teacherProfileId: 'tp2', grantAt: at(3), day: '2026-10-20', revealedAt: at(6) },
      { viewerProfileId: SCHOOL, viewerName: 'Orphan', teacherProfileId: null, grantAt: at(3), day: '2026-10-20', revealedAt: at(8) },
    ],
  })
}, 60_000)
afterAll(async () => (await pg8()).close())

describe('teacherExportOf', () => {
  it('says a private video exists, never where it is stored, and lists where it was asked for and sent', async () => {
    const out = await teacherExportOf(P1)
    expect(JSON.stringify(out)).not.toContain('p1/aaaa.mp4')
    expect(JSON.stringify(out)).not.toContain('p1/cv.pdf') // the CV is named, never its storage path
    expect(out?.private).toEqual({ phone: '0901234567', email: 'jane@example.com', cvFileName: 'cv.pdf', updatedAt: expect.any(Date), hasPrivateVideo: true })
    expect(out?.videoOnRequest).toBe(true)
    // Only the threads on the teacher's own side, by conversation id.
    expect(out?.videoShares).toEqual([
      { conversationId: 'c1', requestedAt: at(1), sharedAt: at(2), revokedAt: at(4) },
      { conversationId: 'c2', requestedAt: at(1), sharedAt: null, revokedAt: null },
    ])
  })

  it('⛔ includes every job match about the teacher — score, reasons, concerns, the judge, emailed, staff status — with the job title', async () => {
    const out = await teacherExportOf(P1)
    // Newest first; the other teacher's match and a lead's match are not theirs.
    expect(out?.matches.map((m) => m.jobTitle)).toEqual(['IELTS Instructor', 'Maths Tutor', 'Kindergarten Teacher'])
    expect(out?.matches[0]).toEqual({
      listingId: 'j1', score: 84, reasons: ['IELTS 8.0'], concerns: [], decision: 'match', staffStatus: 'called',
      modelVersions: { judge: 'claude-haiku-5-5', effort: 'medium', route: 'subscription', prompt: 'teachers-judge-v2' },
      createdAt: at(3), emailedAt: at(4), jobTitle: 'IELTS Instructor',
    })
    expect(out?.matches[2]).toMatchObject({ decision: 'reject_sample', concerns: ['no TEFL'], emailedAt: null })
  })

  it('carries the consent evidence of each opt-in along with the row — and the whole row as stored', async () => {
    const out = await teacherExportOf(P1)
    expect(out).toMatchObject({ matchEmailOptIn: true, matchEmailOptInAt: GRANT, matchEmailNoticeVersion: '2026-10-08', matchEmailWithdrawnAt: null })
    expect(out).toMatchObject({ languages: ['French', 'Vietnamese'], teachAreas: ['online', 'd1'], expectedSalaryM: 32.5, availableFrom: new Date('2026-11-01T00:00:00Z') })
    expect(out).toMatchObject({ experience: [{ role: 'Teacher', employer: 'ILA', city: 'HCMC', from: '2020', to: '2024' }], certificates: [{ type: 'CELTA', year: 2019 }] })
  })

  // "Identity verified" (AUTOMATIC since 2026-10-16): its four columns are the record of the teacher's own acts on its
  // switch — the last show, the last hide, the words beside it — never an opt-in consent (that is the identity
  // declaration). The access copy carries all four as stored, and LABELS them for what they record now.
  it('carries the "Identity verified" columns as stored — and labels them: hidden, shown again at, hidden at, words version', async () => {
    await identity(false, GRANT, '2026-10-16', WITHDRAWN)
    const out = await teacherExportOf(P1)
    expect(out).toMatchObject({ identityMarkOn: false, identityMarkAt: GRANT, identityMarkNoticeVersion: '2026-10-16', identityMarkWithdrawnAt: WITHDRAWN })
    expect(out?.identityMark).toEqual({ hidden: true, shownAgainAt: GRANT, hiddenAt: WITHDRAWN, wordsVersion: '2026-10-16' })
  })
  it('the label says what the rule says: untouched (false, NULL) is NOT hidden; shown again after a hide is not hidden', async () => {
    await identity(false, null, null, null)
    expect((await teacherExportOf(P1))?.identityMark).toEqual({ hidden: false, shownAgainAt: null, hiddenAt: null, wordsVersion: null })
    await identity(true, GRANT, '2026-10-16-auto', WITHDRAWN)
    expect((await teacherExportOf(P1))?.identityMark).toMatchObject({ hidden: false, shownAgainAt: GRANT, hiddenAt: WITHDRAWN })
    await identity(false, GRANT, '2026-10-16', WITHDRAWN) // back as seeded
  })

  it('no teacher profile: null', async () => {
    expect(await teacherExportOf(NOBODY)).toBeNull()
    expect(await teacherExportOf('00000000-0000-4000-8000-0000000000ff')).toBeNull()
  })

  it('Prisma 7 parity: the original reads give the same export, field for field, for both teachers and for nobody', async () => {
    for (const p of [P1, P2, NOBODY]) {
      const want = await original7(p)
      const got = await teacherExportOf(p)
      expect(got, p).toEqual(want)
      if (want && got) expect(Object.keys(got).sort(), p).toEqual(Object.keys(want).sort())
    }
  })
})

describe('Zalo for urgent cover in the export (2026-10-28)', () => {
  it('carries the number, its grant and withdrawal, and every school that saw it — by name, never its account', async () => {
    const out = await teacherExportOf(P1)
    expect(out?.coverZalo).toEqual({
      number: '0901234567', grantedAt: at(3), noticeVersion: '2026-10-28', withdrawnAt: null, invitedAt: at(2),
      // Newest first; the other teacher's reveal and an orphaned one are not theirs.
      seenBy: [{ viewerName: 'School Two', grantAt: at(3), revealedAt: at(7) }, { viewerName: 'School One', grantAt: at(3), revealedAt: at(5) }],
    })
    expect(JSON.stringify(out?.coverZalo)).not.toContain(SCHOOL)
  })
  it('a teacher with no private row: no private part and no Zalo part', async () => {
    const { db7 } = await pg8()
    await db7.teacherPrivate.delete({ where: { teacherProfileId: 'tp2' } })
    const out = await teacherExportOf(P2)
    expect(out).toMatchObject({ private: null, coverZalo: null, videoShares: [{ conversationId: 'c3' }], matches: [{ jobTitle: 'IELTS Instructor' }] })
    expect(out).toEqual(await original7(P2))
  })
})
