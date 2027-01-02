import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { BUDGETS, DEFAULT_TRIP_DAYS } from '@/lib/itinerary-data'
import { ITINERARY_REQUEST_FIELDS, TRIP_WIZARD_STEP_FIELDS, itineraryRequestSchema } from '@/lib/trips/itinerary-wizard'
import { vndPerUsd } from '@/context/currency-context'

/**
 * The traveller's own daily budget (owner, 2026-07-29). Two things are pinned: the FIELD's bounds,
 * because it becomes the model's spending target, and the fact that it stays OPTIONAL — the three
 * tiers must keep working untouched for everyone who does not name a number.
 */

// A month from now: a trip in the past is refused, so a fixed day would fail once it has gone by.
const base = {
  origin: 'London', startDate: new Date(Date.now() + 30 * 86_400_000).toISOString().slice(0, 10), days: 5, travelers: 2,
  cityIds: ['hanoi'], cityDays: [], budgetId: 'comfort', pace: 'balanced',
  interests: ['food'], accommodation: 'hotel',
  flight: { include: false, cabin: 'economy', maxStops: 'any', checkedBags: false },
  notes: '',
} as const

describe('budgetDailyVnd', () => {
  it('is optional — the three tiers still validate on their own', () => {
    const parsed = itineraryRequestSchema.safeParse(base)
    expect(parsed.success).toBe(true)
    if (parsed.success) expect(parsed.data.budgetDailyVnd).toBeUndefined()
  })

  it('accepts a realistic daily amount', () => {
    const parsed = itineraryRequestSchema.safeParse({ ...base, budgetDailyVnd: 3_000_000 })
    expect(parsed.success).toBe(true)
    if (parsed.success) expect(parsed.data.budgetDailyVnd).toBe(3_000_000)
  })

  it.each([
    ['below the floor', 99_999],
    ['above the ceiling', 100_000_001],
    ['not an integer', 3_000_000.5],
    ['negative', -1],
    ['zero', 0],
  ])('refuses a value %s', (_label, value) => {
    // This number is handed to the model as a spending target, so a mistyped figure must fail at
    // the schema rather than quietly plan a $0.04-a-day trip.
    expect(itineraryRequestSchema.safeParse({ ...base, budgetDailyVnd: value }).success).toBe(false)
  })

  it('is assigned to exactly one wizard step, beside the tier it overrides', () => {
    // The partition test asserts every request field belongs to one step; this one names WHICH,
    // because a budget amount collected on a different card from the budget tier would be absurd.
    const steps = Object.entries(TRIP_WIZARD_STEP_FIELDS)
      .filter(([, fields]) => (fields as readonly string[]).includes('budgetDailyVnd'))
      .map(([step]) => step)
    expect(steps).toHaveLength(1)
    expect(TRIP_WIZARD_STEP_FIELDS[Number(steps[0]) as 1 | 2 | 3]).toContain('budgetId')
  })

  it('is part of the request contract the generator reads', () => {
    expect(ITINERARY_REQUEST_FIELDS).toContain('budgetDailyVnd')
  })

  it('the tiers it competes with are all inside its bounds', () => {
    // If a tier's daily figure fell outside the custom band, "my own budget" could not express the
    // very amounts the presets offer — a contradiction the traveller would find immediately.
    for (const tier of BUDGETS) {
      expect(tier.daily).toBeGreaterThanOrEqual(100_000)
      expect(tier.daily).toBeLessThanOrEqual(100_000_000)
    }
  })
})

describe('⚠️ vndPerUsd — the plausibility band', () => {
  // The upstream publishes "currency per 1 VND", so every way of getting the direction or the
  // scale wrong lands far outside the tens of thousands. A bare `> 0` check caught none of them.
  it('accepts a real rate and returns đồng per dollar', () => {
    expect(vndPerUsd({ USD: 1 / 26_316 })).toBeCloseTo(26_316, 0)
  })

  it.each([
    ['missing', {}],
    ['zero', { USD: 0 }],
    ['negative', { USD: -0.0000383 }],
    ['NaN', { USD: Number.NaN }],
    ['Infinity', { USD: Number.POSITIVE_INFINITY }],
    ['un-inverted (26 316 read as per-VND)', { USD: 26_316 }],
    ['quoted in thousands (26.1)', { USD: 1 / 26.1 }],
    ['absurdly high đồng-per-dollar', { USD: 1 / 5_000_000 }],
  ])('refuses a rate that is %s', (_label, rates) => {
    expect(vndPerUsd(rates as Record<string, number>)).toBeNull()
  })
})

describe('⚠️ DEFAULT_TRIP_DAYS — one number, both planners', () => {
  const read = (rel: string) => readFileSync(join(__dirname, '..', '..', rel), 'utf8')

  it('is 3', () => {
    expect(DEFAULT_TRIP_DAYS).toBe(3)
  })

  it('the in-chat wizard takes its default from the shared constant', () => {
    // ⚠️ THIS DRIFTED ONCE ALREADY, back when there were TWO planners: "make default day 3" was
    // applied to the dashboard builder only, and the chat wizard kept opening on 7 — the owner hit
    // it the same day. The builder is gone now (owner, 2026-07-29: "there shouldnt be dashboard
    // builder only in chat"), so there is one planner again; the import is still asserted because
    // the cheapest way to reintroduce the bug is to re-type the number.
    const src = read('components/marketplace/trip-cards.tsx')
    expect(src).toContain('DEFAULT_TRIP_DAYS')
    expect(src).toMatch(/from '@\/lib\/itinerary-data'/)
  })

  it('⚠️ there is exactly ONE planner — the dashboard builder must not come back', () => {
    // It was already dead code behind a redirect when it was deleted: nothing imported it, and a
    // custom-budget UI got built into it by mistake, shipping a feature nobody could reach.
    expect(existsSync(join(__dirname, '..', '..', 'app/[lang]/dashboard/trips/plan/itinerary-builder.tsx'))).toBe(false)
  })

  it('leaves no hard-coded day default behind in either planner', () => {
    expect(read('components/marketplace/trip-cards.tsx')).not.toMatch(/days:\s*\d+,\s*startDate/)
  })
})
