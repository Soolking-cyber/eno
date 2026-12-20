import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'
import { MESSAGE_KINDS, isTripCardKind } from '@/lib/messages'
import { tripWizardStepForField } from '@/lib/trips/itinerary-wizard'
import { askTripConcierge, scrubTripConciergeQuestion, tripConciergePrompt, tripHumanRequested, TRIP_CONCIERGE_QUESTION_MAX, type TripConciergeGrounding } from './concierge'

// askTripConcierge's reads (the thread, the "a person was asked for" marker, the case and the trip it is grounded in) run
// on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md). The desk, the model and the two message writes are stand-ins.
const h = vi.hoisted(() => ({
  prompts: [] as string[],
  answer: 'Two days in Huế is plenty.' as string | null,
  posted: [] as { convo: unknown; sender: string; text: string }[],
  desk: null as { id: string; ownerId: string | null } | null,
  anchor: null as string | null,
}))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/gemini', () => ({
  GEMINI_MODEL: 'gemini-test',
  getGemini: () => ({ models: { generateContent: async (a: { contents: { parts: { text: string }[] }[] }) => { h.prompts.push(a.contents[0]!.parts[0]!.text); return { text: h.answer } } } }),
}))
vi.mock('@/lib/trips/dm-thread', async (orig) => ({ ...(await orig<typeof import('@/lib/trips/dm-thread')>()), getTripDesk: async () => h.desk, getTripAssistanceListingId: async () => h.anchor }))
vi.mock('@/lib/messages', async (orig) => ({
  ...(await orig<typeof import('@/lib/messages')>()),
  insertMessage: async (convo: unknown, sender: string, text: string) => { h.posted.push({ convo, sender, text }); return { id: `posted-${h.posted.length}` } },
}))

/**
 * The pure half of the trip concierge. askTripConcierge itself needs a database, so what is pinned
 * here is the part that decides WHAT LEAVES OUR SERVER and what the model is allowed to claim.
 */

const grounding = (over: Partial<TripConciergeGrounding> = {}): TripConciergeGrounding => ({
  hasTrip: true, title: 'Ten days north to south', days: 10, destination: 'vietnam',
  status: 'ready', stops: ['Hanoi', 'Hue', 'Hoi An'], caseStatus: null, ...over,
})

describe('⚠️ scrubTripConciergeQuestion — what the model must never receive', () => {
  it.each([
    ['my passport is C1234567 can I use it', 'C1234567'],
    ['call me on +84 90 123 4567', '4567'],
    ['email me at traveller@example.com', 'traveller@example.com'],
  ])('removes identifying text from %s', (question, secret) => {
    expect(scrubTripConciergeQuestion(question)).not.toContain(secret)
  })

  it('leaves an ordinary question completely alone', () => {
    const q = 'Is three days enough for Hoi An and can I get there by train?'
    expect(scrubTripConciergeQuestion(q)).toBe(q)
  })

  it('is bounded, so a pasted essay cannot become the prompt', () => {
    expect(scrubTripConciergeQuestion('a'.repeat(5_000))).toHaveLength(TRIP_CONCIERGE_QUESTION_MAX)
  })
})

describe('tripConciergePrompt', () => {
  it('grounds the answer in the traveller’s actual trip', () => {
    const prompt = tripConciergePrompt(grounding(), 'How long in Hue?', 'en')
    expect(prompt).toContain('Ten days north to south')
    expect(prompt).toContain('Hanoi → Hue → Hoi An')
    expect(prompt).toContain('How long in Hue?')
  })

  it('says plainly when there is no trip yet, rather than inventing one', () => {
    // The chip is available before anything is planned, so this is a normal state, not an edge.
    const prompt = tripConciergePrompt(grounding({ hasTrip: false }), 'Where should I go?', 'en')
    expect(prompt).toContain('has not built or saved a trip yet')
    expect(prompt).not.toContain('Ten days north to south')
  })

  it.each([
    ['NEVER invent a price'],
    ['NEVER claim to have booked'],
    ['not a visa adviser'],
  ])('always carries the "%s" rule', (rule) => {
    expect(tripConciergePrompt(grounding(), 'q', 'en')).toContain(rule)
  })

  it('asks for the traveller’s own language', () => {
    expect(tripConciergePrompt(grounding(), 'q', 'vi')).toContain('Answer in Vietnamese.')
    expect(tripConciergePrompt(grounding(), 'q', 'en')).toContain('Answer in English.')
  })
})

describe('⚠️ the shared-desk gate — SOURCE-LEVEL, because losing it is a cross-desk bug', () => {
  // Same idiom as sync-pairs.test.ts: assert something about the FILES, because what breaks here
  // is a missing predicate, not a wrong value — and it cannot be reached without a database.
  const read = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')

  it.each([
    ['lib/trips/concierge.ts'],
    ['app/api/trips/help/route.svc.ts'],
  ])('%s gates on the ANCHOR LISTING, not just the seller', (rel) => {
    // ⚠️ WHY THIS EXISTS. `Seller.ownerId` is @unique, so the e-Visa desk and the trip desk are ONE
    // storefront sharing one sellerProfileId. A `sellerProfileId === desk.ownerId` check therefore
    // passes on a VISA thread too, and the first cut of both files had only that — a traveller
    // could have pointed the trip assistant at their own government-form thread. The listingId is
    // the only thing that tells the two desks apart.
    const src = read(rel)
    expect(src).toContain('getTripAssistanceListingId')
    expect(src).toMatch(/convo\.listingId !== anchorListingId/)
  })
})

describe('⚠️ trip_help is the "a person was asked for" state', () => {
  it('is a real message kind, so insertMessage accepts it', () => {
    // insertMessage throws message_kind_invalid on anything outside this list.
    expect(MESSAGE_KINDS).toContain('trip_help')
  })

  it('is NOT a card kind — it carries no metaJson and renders as plain text', () => {
    // If it ever became a card, buildTripCardMeta would demand an assistance request, and the
    // no-itinerary branch of /api/trips/help — the whole reason the chip is always available —
    // would start failing.
    expect(isTripCardKind('trip_help')).toBe(false)
  })
})

describe('⚠️ the person/AI toggle must work in BOTH directions', () => {
  const read2 = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')

  it('⚠️ does NOT pretend the trips read-then-write is atomic', () => {
    // An advisory lock was tried and removed: pg_advisory_xact_lock dies with its transaction, and
    // the marker is written afterwards by insertMessage, which cannot join it. A lock that does not
    // cover the write is worse than none because the next reader trusts it. The race is documented
    // instead, and the mode still resolves deterministically by (createdAt, id).
    // ⚠️ MATCHES CODE, NOT PROSE. The comment explaining the removal names the lock, so a bare
    // /pg_advisory_xact_lock/ fails on its own documentation — the third time this session a
    // source-level test tripped over the words it was written to justify.
    const route = read2('app/api/trips/help/route.svc.ts')
    expect(route).not.toMatch(/\$executeRaw/)
    expect(route).not.toMatch(/SELECT pg_advisory/)
    expect(route).toMatch(/NOT ATOMIC/)
  })

  it('trip mode is the NEWEST marker, not "does a trip_help exist"', () => {
    // Presence alone was right only while it was a one-way door. A thread that asked for a person
    // and switched back holds BOTH markers, and only their order says which is live.
    // (Its behaviour on real rows: 'tripHumanRequested — the newest marker, on a real Postgres' below.)
    const lib = read2('lib/trips/concierge.ts')
    expect(lib).toMatch(/m\.kind\.in\(\['trip_help', 'trip_ai'\]\)/)
    expect(lib).toMatch(/orderBy\(\[\(m\) => m\.createdAt\.desc\(\), \(m\) => m\.id\.desc\(\)\]\)/)
    expect(lib).toMatch(/newest\?\.kind === 'trip_help'/)
  })

  it('trip_ai is a real kind and NOT a card', () => {
    expect(MESSAGE_KINDS).toContain('trip_ai')
    expect(isTripCardKind('trip_ai')).toBe(false)
  })

  it('⚠️ an applicant resuming the AI is NOT recorded as an admin ending a takeover', () => {
    // Both map to mode 'ai', but writing admin_takeover_ended for an applicant's tap would put a
    // takeover that never happened into the trail the admin queue reads.
    const thread = read2('lib/visa/dm-thread.ts')
    expect(thread).toMatch(/applicant_resumed_ai: 'ai'/)
    expect(thread).toMatch(/input\.mode === 'ai' && input\.actorType === 'applicant'/)
  })

  it("⚠️ an applicant cannot undo an OPERATOR's takeover", () => {
    // 'admin' means a human is mid-conversation; letting the applicant flip it back would drop the
    // bot into it. Only their own human_requested is reversible from the chip.
    // ⚠️ BOTH DIRECTIONS. The first cut guarded only the ai direction, which looked like protection
    // while leaving the other door open: mode is the NEWEST event, so POSTing human_requested
    // during a takeover writes a newer event and silently ends it. codex caught it.
    const route = read2('app/api/visa/applications/[id]/help/route.svc.ts')
    expect(route).toMatch(/modeNow === 'admin'\) return NextResponse\.json\(\{ error: 'admin_takeover' \}/)
    // …and it must not be re-narrowed to one direction by a later edit.
    expect(route).not.toMatch(/!wantsHuman && .*=== 'admin'/)
    // A tap on the already-live side writes nothing — no duplicate event, message or notification.
    expect(route).toMatch(/modeNow === target\) return NextResponse\.json\(\{ mode: target, unchanged: true \}\)/)
  })

  it('⚠️ the composer disarms whenever the thread goes human, not only on the tap', () => {
    // conciergeAvailable now stays TRUE in human mode so the toggle keeps its seat, which silently
    // disabled the reset this guard exists for.
    const page = read2('app/[lang]/messages/[id]/page.tsx')
    expect(page).toMatch(/if \(!conciergeAvailable \|\| visaHumanRequested\) setConciergeArmed\(false\)/)
  })
})

describe('⚠️ the wizard must never generate from an incomplete draft', () => {
  const readSrc = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')

  it('checks firstIncompleteTripWizardStep BEFORE calling the paid endpoint', () => {
    // The dead end this closes: the STEP lives on the server, the ANSWERS live in sessionStorage.
    // A new tab restores "step 5" over a reset draft, so Build my plan posted cityIds:[] and
    // interests:[] — both min-1 — and "please try again" could never succeed. The helper existed
    // for exactly this and had no caller.
    const src = readSrc('components/marketplace/trip-cards.tsx')
    const build = src.slice(src.indexOf('const build = async ()'), src.indexOf("await fetch('/api/itineraries/generate'"))
    expect(build).toContain('firstIncompleteTripWizardStep(draft)')
    // ⚠️ The view moves only on a SUCCESSFUL goto, using the step the server reports. Setting it
    // unconditionally is what produced the 409 loop: a client believing a step the card never took.
    expect(build).toMatch(/action: 'goto', conversationId, step: missing, expectedStep: step/)
    expect(build).toMatch(/if \(typeof moved\.step === 'number'\) setStep\(moved\.step\)/)
  })

  it('⚠️ recovers by MOVING THE CARD, not by disagreeing with it', () => {
    // Deriving the rendered step from the draft swapped one dead end for another: Next then
    // answered step 1 while the card said 5, and advance refused it as step_mismatch (409 in
    // production). The card is what advance validates against, so the view must follow it and the
    // recovery must be a write.
    const src = readSrc('components/marketplace/trip-cards.tsx')
    expect(src).toMatch(/action: 'goto', conversationId, step: missing/)
    expect(src).toMatch(/useEffect\(\(\) => \{ setStep\(meta\.step\) \}, \[meta\.step\]\)/)
    expect(src).not.toMatch(/Math\.min\(firstIncompleteTripWizardStep/)
  })

  it('goto refuses a FORWARD jump — it must not be a way to skip validation', () => {
    const flow = readSrc('lib/trips/wizard-flow.ts')
    expect(flow).toMatch(/input\.step > card\.meta\.step\) return \{ ok: false, error: 'step_mismatch' \}/)
  })

  it('does not tell the traveller to retry something retrying cannot fix', () => {
    const src = readSrc('components/marketplace/trip-cards.tsx')
    expect(src).toMatch(/error === 'incomplete'/)
  })
})

describe('⚠️ the arrival repair must never rewind a wizard whose answers are present', () => {
  const readSrc = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')
  const card = () => readSrc('components/marketplace/trip-cards.tsx')

  it('is gated on THIS card being hydrated, not on a global boolean', () => {
    // `draft` initialises to EMPTY_DRAFT and fills in an effect. A plain `hydrated` flag stays true
    // across a messageId change, and this effect is declared BEFORE the hydration one — so it would
    // read the previous card's answers and rewind a complete wizard. Both shapes caught by codex.
    expect(card()).toMatch(/hydratedCard !== messageId/)
    expect(card()).toMatch(/setHydratedCard\(messageId\)/)
    expect(card()).not.toMatch(/const \[hydrated, setHydrated\]/)
  })

  it('sends the CAS and only moves the view on the server’s answer', () => {
    expect(card()).toMatch(/expectedStep: meta\.step/)
    expect(card()).toMatch(/if \(typeof res\.step === 'number'\) setStep\(res\.step\)/)
  })

  it('the card write itself is a compare-and-set', () => {
    // The expectedStep check is an early refusal; the ATOMIC guarantee is writeCardMeta matching on
    // the exact stored blob, so a card that moved between read and write yields case_changed_reload.
    const flow = readSrc('lib/trips/wizard-flow.ts')
    expect(flow).toMatch(/where: \{ id: messageId, kind: 'trip_step', metaJson: expected \}/)
  })
})

describe('⚠️ a visa applicant can still get back to edit from checkout', () => {
  const readSrc = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')

  it('review mode re-posts the last FORM step, not the empty one', () => {
    // VISA_STEP_FORM has empty field lists for 1 (the product picker) and 5, so re-posting 5 would
    // render a card with nothing on it. Four is the last step that carries fields, and the act
    // route's writable set is `1..meta.step`, so from there every earlier answer is reachable.
    const flow = readSrc('lib/visa/dm-flow.ts')
    // Since 2026-10-06 BOTH editions run a short flow with no form step: review re-posts the documents card.
    expect(flow).toMatch(/input\.mode === 'review' && rawStep === null \? \(1 as VisaDmStep\) : rawStep/)
  })

  it('⚠️ review does not weaken any existing gate', () => {
    // The paid / cancelled / locked refusals all run BEFORE the branch that chooses a card, so
    // asking to review a finished-and-paid application is still already_paid.
    const flow = readSrc('lib/visa/dm-flow.ts')
    const paidAt = flow.indexOf("if (kase.application.paid_at) return fail('already_paid'")
    const branch = flow.indexOf("input.mode === 'review'")
    expect(paidAt).toBeGreaterThan(-1)
    expect(paidAt).toBeLessThan(branch)
    expect(flow.indexOf('EDITABLE_STATUSES.has(kase.application.status)')).toBeLessThan(branch)
  })

  it('only the applicant is offered it', () => {
    // The desk reads this card; it has no business escaping somebody else's checkout.
    expect(readSrc('app/[lang]/messages/[id]/page.tsx')).toMatch(/onReview=\{iAmApplicant \? \(\) => resendVisaCard\('review'\) : undefined\}/)
  })
})

describe('⚠️ a rejected generate must never be a dead end, whatever the cause', () => {
  const readSrc = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')

  it('maps every request field to the step that owns it', () => {
    // locale is the one field no step collects — the partition test asserts exactly that.
    expect(tripWizardStepForField('cityIds')).toBe(1)
    expect(tripWizardStepForField('days')).toBe(1)
    expect(tripWizardStepForField('startDate')).toBe(2)
    expect(tripWizardStepForField('budgetId')).toBe(3)
    expect(tripWizardStepForField('budgetDailyVnd')).toBe(3)
    expect(tripWizardStepForField('interests')).toBe(4)
    expect(tripWizardStepForField('notes')).toBe(5)
    expect(tripWizardStepForField('locale')).toBeNull()
  })

  it('the client sends a 400 back to the owning step instead of "try again"', () => {
    // Two production reports of this 400 had two DIFFERENT causes and both had to be guessed from a
    // screenshot. Retrying an invalid body can never work, so the recovery is cause-agnostic.
    const src = readSrc('components/marketplace/trip-cards.tsx')
    expect(src).toMatch(/if \(res\.status === 400\)/)
    expect(src).toMatch(/tripWizardStepForField\(String\(issue\.path\?\.\[0\] \?\? ''\)\)/)
    expect(src).toMatch(/action: 'goto', conversationId, step: owning/)
  })

  it('the route records WHICH field failed, never its value', () => {
    const route = readSrc('app/api/itineraries/generate/route.svc.ts')
    expect(route).toMatch(/paths: parsed\.error\.issues\.map/)
    // The traveller's cities, dates and free-text notes must not reach a log line.
    expect(route).not.toMatch(/console\.error\('\[itinerary-generate\] rejected', \{[^}]*issues[,:]/)
  })
})

// ── On a real Postgres ───────────────────────────────────────────────────────────────────────────────────────────────
afterAll(async () => (await pg8()).close()) // once for the file: both describes below share its database
const T = '00000000-0000-4000-8000-0000000000a1' // the traveller
const OTHER = '00000000-0000-4000-8000-0000000000a2' // another traveller
const DESK_OWNER = '00000000-0000-4000-8000-0000000000d1'
const at = (m: number) => new Date(Date.UTC(2026, 11, 1, 0, m))

/** The ORIGINAL Prisma 7 reads (before the port), on the same rows. */
async function original7() {
  const { db7: db } = await pg8()
  return {
    async human(conversationId: string) {
      const newest = await db.message.findFirst({
        where: { conversationId, kind: { in: ['trip_help', 'trip_ai'] } },
        orderBy: [{ createdAt: 'desc' }, { id: 'desc' }],
        select: { kind: true },
      })
      return newest?.kind === 'trip_help'
    },
    async grounding(userId: string, convoId: string): Promise<TripConciergeGrounding> {
      const kase = await db.tripAssistanceRequest.findFirst({
        where: { profileId: userId, OR: [{ conversationId: convoId }, { conversationId: null }] },
        orderBy: [{ createdAt: 'desc' }, { id: 'desc' }],
        select: { status: true, itineraryId: true },
      })
      const itinerary = await db.itinerary.findFirst({
        where: kase ? { id: kase.itineraryId, profileId: userId } : { profileId: userId },
        orderBy: [{ updatedAt: 'desc' }, { id: 'desc' }],
        select: { title: true, days: true, destinationId: true, status: true, dayPlans: { select: { area: true }, orderBy: { dayNumber: 'asc' }, take: 30 } },
      })
      return {
        hasTrip: !!itinerary, title: itinerary?.title ?? null, days: itinerary?.days ?? null, destination: itinerary?.destinationId ?? null,
        status: itinerary?.status ?? null, stops: [...new Set((itinerary?.dayPlans ?? []).map((d) => d.area).filter((a): a is string => !!a))], caseStatus: kase?.status ?? null,
      }
    },
  }
}

async function seedThreads() {
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({ data: [{ id: T }, { id: OTHER }, { id: DESK_OWNER }] })
  await db7.category.create({ data: { id: 'travel', name: 'Travel', nameVi: 'Du lịch', slug: 'travel', icon: 'i', color: 'c' } })
  await db7.seller.create({ data: { id: 'desk', name: 'eno trips', ownerId: DESK_OWNER } })
  const l = { sellerId: 'desk', categoryId: 'travel', description: 'd', price: 0, location: 'l', city: 'c', images: '[]' }
  await db7.listing.createMany({ data: [{ ...l, id: 'anchor', title: 'Trip assistance' }, { ...l, id: 'visa', title: 'e-Visa' }] })
  await db7.conversation.createMany({
    data: [
      { id: 'cv', listingId: 'anchor', buyerProfileId: T, sellerId: 'desk', sellerProfileId: DESK_OWNER },
      { id: 'cv-visa', listingId: 'visa', buyerProfileId: T, sellerId: 'desk', sellerProfileId: DESK_OWNER },
      { id: 'cv-other', listingId: 'anchor', buyerProfileId: OTHER, sellerId: 'desk', sellerProfileId: DESK_OWNER },
    ],
  })
}

const msg = (id: string, conversationId: string, kind: string, createdAt: Date) => ({ id, conversationId, kind, createdAt, senderProfileId: T, body: kind })

describe('tripHumanRequested — the newest marker, on a real Postgres', () => {
  beforeAll(async () => { await seedThreads() }, 60_000)

  it('reads only this thread\'s trip_help / trip_ai markers; the newest decides, an id breaks a same-millisecond tie', async () => {
    const { db7 } = await pg8()
    const o = await original7()
    const check = async (want: boolean) => {
      expect(await tripHumanRequested('cv')).toBe(want)
      expect(await o.human('cv')).toBe(want)
    }
    await check(false) // no marker at all
    await db7.message.createMany({
      data: [
        msg('m1', 'cv', 'trip_help', at(1)),
        msg('m9', 'cv', 'text', at(9)), // newer, but not a marker
        msg('x1', 'cv-other', 'trip_help', at(20)), // newer, but another thread
        msg('x2', 'cv-visa', 'trip_help', at(21)),
      ],
    })
    await check(true)
    await db7.message.create({ data: msg('m2', 'cv', 'trip_ai', at(2)) }) // switched back to the assistant
    await check(false)
    // Two markers in the same millisecond: the larger id is the newer.
    await db7.message.createMany({ data: [msg('m3-b', 'cv', 'trip_help', at(3)), msg('m3-a', 'cv', 'trip_ai', at(3))] })
    await check(true)
    await db7.message.create({ data: msg('m3-c', 'cv', 'trip_ai', at(3)) })
    await check(false)
  })
})

describe('askTripConcierge — the thread, the gate and the grounding, on a real Postgres', () => {
  beforeAll(async () => {
    await seedThreads()
    const { db7 } = await pg8()
    const it = (id: string, profileId: string, title: string, updatedAt: Date) => ({ id, profileId, title, destinationId: 'vietnam', days: 32, budgetId: 'mid', status: 'ready', updatedAt })
    await db7.itinerary.createMany({
      data: [
        it('trip-old', T, 'North to south', at(1)),
        it('trip-new', T, 'Beaches only', at(5)), // the traveller's NEWEST trip
        it('trip-other', OTHER, 'Someone else\'s', at(9)),
      ],
    })
    // trip-old: 32 days written in reverse; the stops are read by day number, de-duplicated, and capped at 30 days.
    const area = (n: number) => (n <= 2 ? 'Hà Nội' : n <= 4 ? 'Huế' : n <= 30 ? 'Hội An' : 'Beyond day 30')
    await db7.itineraryDay.createMany({
      data: Array.from({ length: 32 }, (_, i) => 32 - i).map((n) => ({ itineraryId: 'trip-old', dayNumber: n, area: area(n), title: 't', morning: 'm', afternoon: 'a', evening: 'e' })),
    })
    await db7.itineraryDay.createMany({
      data: [
        { itineraryId: 'trip-new', dayNumber: 1, area: 'Phú Quốc', title: 't', morning: 'm', afternoon: 'a', evening: 'e' },
        { itineraryId: 'trip-other', dayNumber: 1, area: 'Sa Pa', title: 't', morning: 'm', afternoon: 'a', evening: 'e' },
      ],
    })
  }, 60_000)
  beforeEach(() => {
    h.prompts = []; h.posted = []; h.answer = 'Two days in Huế is plenty.'
    h.desk = { id: 'desk', ownerId: DESK_OWNER }
    h.anchor = 'anchor'
  })

  const ask = (over: Partial<Parameters<typeof askTripConcierge>[0]> = {}) => askTripConcierge({ conversationId: 'cv', userId: T, question: 'How long in Hue?', language: 'en', ...over })

  it('refuses a missing thread, someone else\'s thread and a visa thread on the same desk — before any write', async () => {
    expect(await ask({ conversationId: 'nope' })).toEqual({ ok: false, error: 'not_found', status: 404 })
    expect(await ask({ conversationId: 'cv-other' })).toEqual({ ok: false, error: 'thread_conflict', status: 409 })
    expect(await ask({ conversationId: 'cv-visa' })).toEqual({ ok: false, error: 'not_found', status: 404 })
    h.desk = { id: 'desk', ownerId: OTHER }
    expect(await ask()).toEqual({ ok: false, error: 'shop_unavailable', status: 503 })
    expect(h.posted).toEqual([])
    expect(h.prompts).toEqual([])
  })

  it('posts the question and the answer as the thread\'s own rows (the convo as read)', async () => {
    const r = await ask()
    expect(r).toEqual({ ok: true, messageId: 'posted-2' })
    const convo = { id: 'cv', buyerProfileId: T, sellerProfileId: DESK_OWNER, listingId: 'anchor' }
    expect(h.posted).toEqual([
      { convo, sender: T, text: 'How long in Hue?' },
      { convo, sender: DESK_OWNER, text: '✨ Eno concierge\nTwo days in Huế is plenty.' },
    ])
  })

  it('no case: grounded in the traveller\'s NEWEST trip — never another traveller\'s', async () => {
    await ask()
    expect(h.prompts[0]).toContain('Trip title: Beaches only')
    expect(h.prompts[0]).toContain('Stops in order: Phú Quốc')
    expect(h.prompts[0]).not.toContain('Sa Pa')
    expect(h.prompts[0]).not.toContain('Assistance case status')
    expect(h.prompts[0]).toBe(tripConciergePrompt(await (await original7()).grounding(T, 'cv'), 'How long in Hue?', 'en'))
  })

  it('a case bound to this thread (or to none) picks the trip: newest case first, id breaking a tie; stops by day, de-duplicated, 30 days at most', async () => {
    const { db7 } = await pg8()
    await db7.tripAssistanceRequest.createMany({
      data: [
        { id: 'k-bound', itineraryId: 'trip-old', profileId: T, conversationId: 'cv', status: 'quoted', createdAt: at(10) },
        { id: 'k-elsewhere', itineraryId: 'trip-new', profileId: T, conversationId: 'cv-visa', status: 'booked', createdAt: at(30) }, // another thread: not this one
        { id: 'k-other', itineraryId: 'trip-other', profileId: OTHER, conversationId: null, status: 'requested', createdAt: at(40) }, // another traveller
      ],
    })
    await ask()
    const p = h.prompts[0]!
    expect(p).toContain('Trip title: North to south')
    expect(p).toContain('Stops in order: Hà Nội → Huế → Hội An\n')
    expect(p).not.toContain('Beyond day 30')
    expect(p).toContain('Assistance case status: quoted')
    expect(p).toBe(tripConciergePrompt(await (await original7()).grounding(T, 'cv'), 'How long in Hue?', 'en'))
    // An unbound case of the traveller's, newer: it wins (the binding may not be written yet).
    await db7.tripAssistanceRequest.create({ data: { id: 'k-loose', itineraryId: 'trip-new', profileId: T, conversationId: null, status: 'requested', createdAt: at(20) } })
    h.prompts = []
    await ask()
    expect(h.prompts[0]).toContain('Trip title: Beaches only')
    expect(h.prompts[0]).toContain('Assistance case status: requested')
    expect(h.prompts[0]).toBe(tripConciergePrompt(await (await original7()).grounding(T, 'cv'), 'How long in Hue?', 'en'))
    // Same createdAt: the larger id is the newer case.
    await db7.tripAssistanceRequest.create({ data: { id: 'k-loosf', itineraryId: 'trip-old', profileId: T, conversationId: 'cv', status: 'accepted', createdAt: at(20) } })
    h.prompts = []
    await ask()
    expect(h.prompts[0]).toContain('Assistance case status: accepted')
    expect(h.prompts[0]).toBe(tripConciergePrompt(await (await original7()).grounding(T, 'cv'), 'How long in Hue?', 'en'))
    await db7.tripAssistanceRequest.deleteMany({})
  })

  it('a case whose trip is not the traveller\'s grounds in nothing: no trip, the case status alone', async () => {
    const { db7 } = await pg8()
    await db7.tripAssistanceRequest.create({ data: { id: 'k-odd', itineraryId: 'trip-other', profileId: T, conversationId: 'cv', status: 'requested', createdAt: at(50) } })
    await ask()
    expect(h.prompts[0]).toContain('has not built or saved a trip yet')
    expect(h.prompts[0]).toBe(tripConciergePrompt(await (await original7()).grounding(T, 'cv'), 'How long in Hue?', 'en'))
    await db7.tripAssistanceRequest.deleteMany({})
  })

  it('a traveller who asked for a person gets no answer — before the model is called', async () => {
    const { db7 } = await pg8()
    await db7.message.create({ data: msg('help', 'cv', 'trip_help', at(60)) })
    expect(await ask()).toEqual({ ok: false, error: 'human_help_pending', status: 409 })
    expect(h.prompts).toEqual([])
    expect(h.posted).toEqual([])
    await db7.message.deleteMany({ where: { id: 'help' } })
  })
})
