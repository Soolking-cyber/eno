import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// teacherThread reads the conversation row on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the
// query: each case below is a thread seeded as it would stand in the database.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
const { teacherThread, teacherVideoState, ASK_AGAIN_MS } = await import('./share')

const T = '00000000-0000-4000-8000-0000000000a1' // the teacher
const RECRUITER = '00000000-0000-4000-8000-0000000000b2'
const SOMEONE = '00000000-0000-4000-8000-0000000000c3'

type Tp = { fullName?: string; status?: string; videoOnRequest?: boolean; private?: { videoPath?: string | null; phone?: string | null } }
type Share = { sharedAt?: Date | null; revokedAt?: Date | null; phoneShared?: boolean }
type VideoShare = { requestedAt: Date | null; sharedAt: Date | null; revokedAt: Date | null }
type Thread = {
  listing?: { listingType?: string; status?: string; verified?: boolean; teacherProfile?: Tp | null } | null
  sellerProfileId?: string | null
  teacherContactShare?: Share | null
  teacherVideoShare?: VideoShare | null
  buyerAccountType?: string | null
}

/** The database holds exactly one thread, `c1`, between RECRUITER (the buyer) and the teacher's storefront. */
async function seed(t: Thread = {}) {
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({ data: [{ id: T }, { id: RECRUITER, accountType: t.buyerAccountType ?? null }, { id: SOMEONE }] })
  await db7.category.createMany({ data: [{ id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' }] })
  await db7.seller.createMany({ data: [{ id: 's1', name: 'Jane', ownerId: T }] })
  const l = t.listing === undefined ? {} : t.listing
  if (l) {
    await db7.listing.create({
      data: {
        id: 'l1', sellerId: 's1', categoryId: 'teachers', listingType: l.listingType ?? 'teacher', status: l.status ?? 'active', verified: l.verified ?? true,
        title: 't', description: 'd', price: 0, location: 'l', city: 'c', images: '[]',
      },
    })
    const tp = l.teacherProfile === undefined ? {} : l.teacherProfile
    if (tp) {
      await db7.teacherProfile.create({
        data: {
          id: 'tp1', profileId: T, listingId: 'l1', fullName: tp.fullName ?? 'Jane', headline: 'h', status: tp.status ?? 'live',
          videoOnRequest: tp.videoOnRequest ?? false, nationality: 'GB', currentCity: 'HCMC', consentPublicAt: new Date(),
        },
      })
      if (tp.private) await db7.teacherPrivate.create({ data: { teacherProfileId: 'tp1', videoPath: tp.private.videoPath ?? null, phone: tp.private.phone ?? null } })
    }
  }
  await db7.conversation.create({
    data: { id: 'c1', listingId: l ? 'l1' : null, buyerProfileId: RECRUITER, sellerId: 's1', sellerProfileId: t.sellerProfileId === undefined ? T : t.sellerProfileId },
  })
  if (t.teacherContactShare) await db7.teacherContactShare.create({ data: { conversationId: 'c1', ...t.teacherContactShare } as never })
  if (t.teacherVideoShare) await db7.teacherVideoShare.create({ data: { conversationId: 'c1', ...t.teacherVideoShare } })
}

beforeAll(async () => { await pg8() }, 60_000) // the first pg8() of the file starts the database
afterAll(async () => (await pg8()).close())

describe('teacherThread — the share gate reads only the conversation row', () => {
  it('is null for a thread whose CURRENT listing is not a teacher (a retarget carries nothing)', async () => {
    await seed({ listing: { listingType: 'sell', teacherProfile: null }, teacherContactShare: { sharedAt: new Date(), revokedAt: null } })
    expect(await teacherThread('c1')).toBeNull()
  })
  it('is null for a teacher listing with no profile, a thread with no listing, and no thread', async () => {
    await seed({ listing: { teacherProfile: null } })
    expect(await teacherThread('c1')).toBeNull()
    await seed({ listing: null })
    expect(await teacherThread('c1')).toBeNull()
    expect(await teacherThread('missing')).toBeNull()
  })
  it('is null when the thread seller is not the teacher who owns the profile', async () => {
    await seed({ sellerProfileId: SOMEONE })
    expect(await teacherThread('c1')).toBeNull()
    await seed({ sellerProfileId: null }) // an unclaimed storefront's thread
    expect(await teacherThread('c1')).toBeNull()
  })
  it('is not shared until the teacher taps Share, and not after they revoke', async () => {
    await seed()
    expect((await teacherThread('c1'))?.shared).toBe(false)
    await seed({ teacherContactShare: { sharedAt: new Date(), revokedAt: null } })
    expect((await teacherThread('c1'))?.shared).toBe(true)
    await seed({ teacherContactShare: { sharedAt: new Date(), revokedAt: new Date() } })
    expect((await teacherThread('c1'))?.shared).toBe(false)
  })
  it('stops sharing the moment the profile is hidden, pulled or the listing is down', async () => {
    const shared = { teacherContactShare: { sharedAt: new Date(), revokedAt: null } }
    await seed({ ...shared, listing: { status: 'hidden' } })
    expect((await teacherThread('c1'))?.shared).toBe(false)
    await seed({ ...shared, listing: { verified: false } })
    expect((await teacherThread('c1'))?.shared).toBe(false)
    await seed({ ...shared, listing: { teacherProfile: { status: 'hidden' } } })
    expect((await teacherThread('c1'))?.shared).toBe(false)
    // …but the teacher's own choice is still ON, so Stop sharing can actually revoke it.
    expect((await teacherThread('c1'))?.shareOn).toBe(true)
  })
  it('names the recruiter as the buyer side', async () => {
    await seed()
    const t = await teacherThread('c1')
    expect(t?.recruiterUserId).toBe(RECRUITER)
    expect(t?.teacherUserId).toBe(T)
    expect(t?.teacherProfileId).toBe('tp1')
    expect(t?.teacherName).toBe('Jane')
  })
  // ⛔ THE CONTACT ROUTE SERVES THE PHONE BY THIS (gate review, 2026-10-09): the standing share's own record of whether its
  // tap included the phone — never whether a phone is on file now.
  it('phoneShared is the standing share\'s own record — not whether a phone is on file now', async () => {
    const withPhone = { teacherProfile: { private: { videoPath: null, phone: '+84 90 123 4567' } } }
    await seed({ listing: withPhone, teacherContactShare: { sharedAt: new Date(), revokedAt: null, phoneShared: false } })
    let t = await teacherThread('c1')
    expect(t?.shared).toBe(true)
    expect(t?.hasPhone).toBe(true) // a phone added after an "email & CV" share…
    expect(t?.phoneShared).toBe(false) // …is not part of it
    await seed({ listing: withPhone, teacherContactShare: { sharedAt: new Date(), revokedAt: null, phoneShared: true } })
    expect((await teacherThread('c1'))?.phoneShared).toBe(true)
    // No share standing → false, whatever the row once recorded; no row at all → false.
    await seed({ listing: withPhone, teacherContactShare: { sharedAt: new Date(), revokedAt: new Date(), phoneShared: true } })
    t = await teacherThread('c1')
    expect(t?.shareOn).toBe(false)
    expect(t?.phoneShared).toBe(false)
    await seed({ listing: withPhone })
    expect((await teacherThread('c1'))?.phoneShared).toBe(false)
    // (A share row always says: TeacherContactShare.phoneShared is NOT NULL, DEFAULT true. The code still reads anything but
    // `true` as not shared — the fail-closed `=== true`.)
    await seed({ listing: { teacherProfile: { private: { videoPath: null, phone: null } } } })
    expect((await teacherThread('c1'))?.hasPhone).toBe(false)
  })
})

describe('teacherThread — the intro video sent on request (2026-10-07)', () => {
  const live = (over: Tp = {}) => ({ teacherProfile: { videoOnRequest: true, private: { videoPath: 'tp/v.mp4' }, ...over } })
  it('is available only while the teacher keeps a private video on request and the profile is live', async () => {
    await seed({ listing: live() })
    const t = await teacherThread('c1')
    expect(t?.videoAvailable).toBe(true)
    // The path read WITH the grant — what the watch route signs (never a second lookup).
    expect(t?.privateVideoPath).toBe('tp/v.mp4')
    await seed({ listing: live({ private: { videoPath: null } }) })
    expect((await teacherThread('c1'))?.videoAvailable).toBe(false)
    await seed({ listing: live({ videoOnRequest: false }) })
    expect((await teacherThread('c1'))?.videoAvailable).toBe(false)
    await seed({ listing: { teacherProfile: { videoOnRequest: true } } }) // no private row at all
    expect((await teacherThread('c1'))?.videoAvailable).toBe(false)
  })
  it('⛔ a school\'s request alone unlocks nothing — only the teacher\'s send does', async () => {
    await seed({ listing: live(), teacherVideoShare: { requestedAt: new Date(), sharedAt: null, revokedAt: null } })
    const asked = await teacherThread('c1')
    expect(asked?.videoRequested).toBe(true)
    expect(asked?.videoShared).toBe(false)
    await seed({ listing: live(), teacherVideoShare: { requestedAt: new Date(), sharedAt: new Date(), revokedAt: null } })
    expect((await teacherThread('c1'))?.videoShared).toBe(true)
  })
  it('never reads the CONTACT grant as a video grant, nor the reverse', async () => {
    await seed({ listing: live(), teacherContactShare: { sharedAt: new Date(), revokedAt: null } })
    const t = await teacherThread('c1')
    expect(t?.shared).toBe(true)
    expect(t?.videoShared).toBe(false)
    await seed({ listing: live(), teacherVideoShare: { requestedAt: null, sharedAt: new Date(), revokedAt: null } })
    const v = await teacherThread('c1')
    expect(v?.videoShared).toBe(true)
    expect(v?.shared).toBe(false)
  })
  it('keeps the teacher\'s own grant visible on a hidden profile, so Stop can still revoke it', async () => {
    await seed({ listing: { ...live(), status: 'hidden' }, teacherVideoShare: { requestedAt: null, sharedAt: new Date(), revokedAt: null } })
    const t = await teacherThread('c1')
    expect(t?.videoShared).toBe(false)
    expect(t?.videoShareOn).toBe(true)
  })
  it('⛔ any account the teacher shared with gets it — a personal buyer (a parent) as much as a business (owner, 2026-10-13)', async () => {
    const sent = { requestedAt: null, sharedAt: new Date(), revokedAt: null }
    const contact = { sharedAt: new Date(), revokedAt: null, phoneShared: true }
    // The buyer's account type is not read at all: whatever it is, nothing changes.
    for (const buyerAccountType of [null, 'individual', 'business']) {
      await seed({ listing: live(), teacherVideoShare: sent, teacherContactShare: contact, buyerAccountType })
      const t = await teacherThread('c1')
      expect(t?.videoShared).toBe(true) // the intro video…
      expect(t?.shared).toBe(true) // …and the phone, email and CV the teacher shared
      expect(t?.phoneShared).toBe(true)
      expect(t?.videoShareOn).toBe(true)
      expect(t?.videoAvailable).toBe(true)
      expect(t).not.toHaveProperty('videoForBusiness') // no flag left to pause a grant on
      expect(t?.convo).not.toHaveProperty('buyer')
    }
    // The teacher's Send stays the only key: without it a personal buyer watches nothing — its own ask included…
    await seed({ listing: live(), teacherVideoShare: { requestedAt: new Date(), sharedAt: null, revokedAt: null }, buyerAccountType: 'individual' })
    expect((await teacherThread('c1'))?.videoShared).toBe(false)
    // …and the teacher's Stop ends it for every account.
    await seed({ listing: live(), teacherVideoShare: { requestedAt: null, sharedAt: new Date(Date.now() - 60_000), revokedAt: new Date() }, buyerAccountType: 'individual' })
    const stopped = await teacherThread('c1')
    expect(stopped?.videoShared).toBe(false)
    expect(stopped?.videoShareOn).toBe(false)
  })
  it('an ask may be repeated a day later: askAgain comes on at ASK_AGAIN_MS', async () => {
    await seed({ listing: live(), teacherVideoShare: { requestedAt: new Date(Date.now() - 3600_000), sharedAt: null, revokedAt: null } })
    let t = await teacherThread('c1')
    expect(t?.videoRequested).toBe(true)
    expect(t?.videoAskAgain).toBe(false)
    await seed({ listing: live(), teacherVideoShare: { requestedAt: new Date(Date.now() - ASK_AGAIN_MS - 60_000), sharedAt: null, revokedAt: null } })
    t = await teacherThread('c1')
    expect(t?.videoRequested).toBe(true)
    expect(t?.videoAskAgain).toBe(true)
  })
})

describe('returns what the Prisma 7 query returned (removed with Prisma 7)', () => {
  const select = {
    id: true, buyerProfileId: true, sellerProfileId: true, listingId: true, sellerId: true,
    listing: { select: { id: true, listingType: true, status: true, verified: true, teacherProfile: { select: { id: true, profileId: true, fullName: true, status: true, videoOnRequest: true, private: { select: { videoPath: true, phone: true } } } } } },
    teacherContactShare: { select: { sharedAt: true, revokedAt: true, phoneShared: true } },
    teacherVideoShare: { select: { requestedAt: true, sharedAt: true, revokedAt: true } },
  } as const
  // Instants with milliseconds, before and after the epoch's Vietnamese midnight: a timestamp read back through the
  // nested JSON must be the same instant, not a local-time reading of it.
  const at = (iso: string) => new Date(iso)
  const threads: Thread[] = [
    {},
    { listing: { teacherProfile: { videoOnRequest: true, private: { videoPath: 'tp/v.mp4', phone: '+84 90' } } },
      teacherContactShare: { sharedAt: at('2026-10-08T16:59:59.123Z'), revokedAt: at('2026-10-09T17:00:00.007Z'), phoneShared: false },
      teacherVideoShare: { requestedAt: at('2026-10-07T00:00:00.999Z'), sharedAt: at('2026-10-07T23:30:00.500Z'), revokedAt: null } },
    { listing: { status: 'hidden', teacherProfile: { status: 'hidden', fullName: 'Nguyễn Văn A' } }, teacherVideoShare: { requestedAt: null, sharedAt: null, revokedAt: at('2026-12-20T05:00:00.001Z') } },
    { listing: { listingType: 'sell', teacherProfile: null } },
    { listing: null },
    { sellerProfileId: SOMEONE },
  ]

  it('the same row for every thread, Dates and nested NULLs included, and the same verdict', async () => {
    const { db7 } = await pg8()
    let nonNull = 0
    for (const t of threads) {
      await seed(t)
      const p7 = await db7.conversation.findUnique({ where: { id: 'c1' }, select })
      const got = await teacherThread('c1')
      const tp = p7?.listing?.teacherProfile
      const p7Null = !p7?.listing || p7.listing.listingType !== 'teacher' || !tp || p7.sellerProfileId !== tp.profileId
      expect(got === null, JSON.stringify(t)).toBe(p7Null)
      if (got) { nonNull++; expect(got.convo, JSON.stringify(t)).toEqual(p7) }
    }
    expect(nonNull).toBe(3) // both answers occur
  })
})

describe('teacherVideoState — the one derivation behind the strip and the video routes', () => {
  const tp = { videoOnRequest: true, private: { videoPath: 'tp/v.mp4' } }
  const at = Date.UTC(2026, 9, 8, 12)
  // (vs, tp, profileLive, now) — the 4th argument is the clock since the buyer's account type left (owner, 2026-10-13).
  it('asks again exactly ASK_AGAIN_MS (a day) after the last ask — never sooner', () => {
    expect(ASK_AGAIN_MS).toBe(24 * 3600 * 1000)
    const asked = { requestedAt: new Date(at - ASK_AGAIN_MS), sharedAt: null, revokedAt: null }
    expect(teacherVideoState(asked, tp, true, at).askAgain).toBe(true)
    expect(teacherVideoState(asked, tp, true, at - 1).askAgain).toBe(false)
  })
  it('no standing ask, no askAgain: never asked, or answered by a stop since (the school may simply ask)', () => {
    expect(teacherVideoState(null, tp, true, at)).toMatchObject({ requested: false, askAgain: false })
    const stopped = { requestedAt: new Date(at - 3 * ASK_AGAIN_MS), sharedAt: new Date(at - 2 * ASK_AGAIN_MS), revokedAt: new Date(at - ASK_AGAIN_MS) }
    expect(teacherVideoState(stopped, tp, true, at)).toMatchObject({ requested: false, askAgain: false })
  })
  it('shared = the teacher\'s grant AND a watchable video — nothing about who the buyer is (owner, 2026-10-13)', () => {
    const sent = { requestedAt: null, sharedAt: new Date(at), revokedAt: null }
    const asked = { requestedAt: new Date(at), sharedAt: null, revokedAt: null }
    const stopped = { requestedAt: null, sharedAt: new Date(at - 60_000), revokedAt: new Date(at) }
    const noVideo = { videoOnRequest: true, private: { videoPath: null } }
    const keptPublic = { videoOnRequest: false, private: { videoPath: 'tp/v.mp4' } }
    expect(teacherVideoState(sent, tp, true, at)).toMatchObject({ shared: true, shareOn: true, available: true })
    // A profile not live: nothing to watch — but the teacher's grant still shows, so Stop can revoke it.
    expect(teacherVideoState(sent, tp, false, at)).toMatchObject({ shared: false, shareOn: true, available: false })
    // No private video, or one no longer kept on request.
    expect(teacherVideoState(sent, noVideo, true, at)).toMatchObject({ shared: false, shareOn: true, available: false })
    expect(teacherVideoState(sent, keptPublic, true, at)).toMatchObject({ shared: false, shareOn: true, available: false })
    // An ask alone, a stop, no row at all: no grant, whatever the video.
    for (const vs of [asked, stopped, null]) expect(teacherVideoState(vs, tp, true, at)).toMatchObject({ shared: false, shareOn: false, available: true })
    // The whole table: shared is exactly shareOn && available.
    for (const vs of [sent, asked, stopped, null]) for (const p of [tp, noVideo, keptPublic]) for (const live of [true, false]) {
      const v = teacherVideoState(vs, p, live, at)
      expect(v.shared).toBe(v.shareOn && v.available)
    }
    // No buyer input, no buyer flag: `forBusiness` is gone with the business-only rule.
    expect(teacherVideoState(sent, tp, true, at)).not.toHaveProperty('forBusiness')
  })
})
