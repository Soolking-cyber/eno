/**
 * THE PRICE HAND-OFF: what the used-item asking-price calculator (/tools/used-item-asking-price-calculator) passes to the post
 * wizard (/post) when the seller explicitly CONFIRMS a price. Task 17, growth plan.
 *
 * ⛔ WHAT IT IS, AND WHAT IT IS NOT
 *  · A pending hand-off lives in ONE localStorage key (`eno-price-handoff`) on the seller's own device. Nothing is put in a URL
 *    (the link to the post form is the plain `/post` of the page's language), nothing is sent to a server, and nothing is
 *    written until the seller taps "Continue to post" with the price and the condition ticked as confirmed.
 *  · It holds CONFIRMED values only: an amount in whole VND, a condition from CONDITION_CHOICES, the category slugs the seller
 *    picked, a title and (optional) defects the seller typed. Never a computed-but-unconfirmed suggestion, never a photo, never
 *    an identity. Everything is a number, a slug or text the seller typed, so it means the same in every language.
 *  · It NEVER overwrites the wizard's own draft (`eno-listing-draft`): `planHandoff` answers 'ask' when the wizard restored
 *    one, and the wizard puts a question to the seller. Once applied, the wizard's ordinary autosave carries the values, so they
 *    survive the full-page sign-in redirect and Back navigation like anything else the seller typed. The hand-off is cleared
 *    the moment it is applied, declined, or expires (2 hours).
 *  · Skipping is always possible: /post works with no hand-off, exactly as before.
 *
 * Pure, dependency-light (a client component imports it), so the rules are testable without a browser.
 */
import { CONDITION_CHOICES } from '@/lib/listing-condition'
import { MAX_ONE_OFF_VND } from '@/lib/rent-tools/calc'

export const HANDOFF_KEY = 'eno-price-handoff'
export const HANDOFF_VERSION = 1
export const HANDOFF_TTL_MS = 2 * 60 * 60_000
export const HANDOFF_SOURCE = 'asking-price-calculator'
/** The other way in (owner, 2026-12-31): the AI assistant in the seller's browser, asked to fill in the form (webmcp-script.ts fill_post_form
 *  writes the same key). ⚠️ Not values the seller confirmed on a page, so the form's notice says who filled it in and asks for a check. */
export const ASSISTANT_SOURCE = 'browser-assistant'
export const ASSISTANT_TEXT_MAX = 1500
/** The smallest amount a seller can post from here: below it the figure is a slip, not a price. */
export const MIN_HANDOFF_VND = 1_000

const CONDITIONS: readonly string[] = CONDITION_CHOICES.map((c) => c.value)
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/

export type PriceHandoff = {
  v: typeof HANDOFF_VERSION
  source: typeof HANDOFF_SOURCE | typeof ASSISTANT_SOURCE
  savedAt: number
  /** The page language it was confirmed on: informational only, every value below is language-free. */
  lang: 'en' | 'vi'
  /** Whole đồng. */
  price: number
  currency: 'VND'
  condition: 'new' | 'like_new' | 'used'
  categorySlug: string
  subcategorySlug?: string
  title: string
  /** Defects the seller listed, in their words (optional); from the assistant, the whole description. */
  defects?: string
}

export type HandoffInput = {
  price: unknown
  condition: unknown
  categorySlug: unknown
  subcategorySlug?: unknown
  title: unknown
  defects?: unknown
  lang?: unknown
  source?: PriceHandoff['source']
  /** The seller ticked "I confirm the price and condition". Without it nothing is built. */
  confirmed: unknown
}

export type HandoffError = 'not_confirmed' | 'bad_price' | 'bad_condition' | 'bad_category' | 'bad_title'

const clean = (s: unknown, max: number) => (typeof s === 'string' ? s.replace(/[\u0000-\u001f\u007f]+/g, ' ').replace(/\s+/g, ' ').trim().slice(0, max) : '')

/** Validate what the seller confirmed and build the hand-off, or say what is wrong. Never throws. */
export function buildHandoff(input: HandoffInput, now: number): { ok: true; handoff: PriceHandoff } | { ok: false; error: HandoffError } {
  if (input.confirmed !== true) return { ok: false, error: 'not_confirmed' }
  const price = input.price
  if (typeof price !== 'number' || !Number.isFinite(price) || !Number.isInteger(price) || price < MIN_HANDOFF_VND || price > MAX_ONE_OFF_VND) return { ok: false, error: 'bad_price' }
  if (typeof input.condition !== 'string' || !CONDITIONS.includes(input.condition)) return { ok: false, error: 'bad_condition' }
  const categorySlug = clean(input.categorySlug, 60)
  const sub = clean(input.subcategorySlug, 60)
  if (!SLUG.test(categorySlug) || (sub && !SLUG.test(sub))) return { ok: false, error: 'bad_category' }
  const title = clean(input.title, 120)
  if (title.length < 3) return { ok: false, error: 'bad_title' }
  const source = input.source ?? HANDOFF_SOURCE
  const defects = clean(input.defects, source === ASSISTANT_SOURCE ? ASSISTANT_TEXT_MAX : 500)
  return {
    ok: true,
    handoff: {
      v: HANDOFF_VERSION, source, savedAt: now, lang: input.lang === 'vi' ? 'vi' : 'en',
      price, currency: 'VND', condition: input.condition as PriceHandoff['condition'],
      categorySlug, ...(sub ? { subcategorySlug: sub } : {}), title, ...(defects ? { defects } : {}),
    },
  }
}

/** Read a stored string back. Anything off (bad JSON, other version, expired, from the future, invalid values) is null. */
export function parseHandoff(raw: string | null | undefined, now: number): PriceHandoff | null {
  if (!raw || raw.length > 4000) return null
  let d: unknown
  try { d = JSON.parse(raw) } catch { return null }
  if (!d || typeof d !== 'object' || Array.isArray(d)) return null
  const o = d as Record<string, unknown>
  if (o.v !== HANDOFF_VERSION || (o.source !== HANDOFF_SOURCE && o.source !== ASSISTANT_SOURCE) || o.currency !== 'VND') return null
  const savedAt = o.savedAt
  if (typeof savedAt !== 'number' || savedAt > now + 60_000 || now - savedAt >= HANDOFF_TTL_MS) return null
  const built = buildHandoff({ price: o.price, condition: o.condition, categorySlug: o.categorySlug, subcategorySlug: o.subcategorySlug, title: o.title, defects: o.defects, lang: o.lang, source: o.source, confirmed: true }, savedAt)
  return built.ok ? built.handoff : null
}

/** What the wizard should do with a valid hand-off: nothing, apply it to an empty form, or ASK because a draft was restored. */
export function planHandoff(handoff: PriceHandoff | null, restoredDraft: boolean): 'none' | 'apply' | 'ask' {
  if (!handoff) return 'none'
  return restoredDraft ? 'ask' : 'apply'
}

/** The form values a hand-off sets, as the wizard's own state holds them (price is a digit string). */
export function handoffFields(h: PriceHandoff) {
  return {
    categorySlug: h.categorySlug,
    subcategorySlug: h.subcategorySlug ?? '',
    title: h.title,
    price: String(h.price),
    condition: h.condition as string,
    /** The seller's own defects, offered as a starting description line only when the description is empty. */
    defects: h.defects ?? '',
  }
}

type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>
const store = (): Store | null => { try { return typeof localStorage === 'undefined' ? null : localStorage } catch { return null } }

/** Write a hand-off. false when the browser refuses storage (the seller then simply posts directly). */
export function saveHandoff(h: PriceHandoff, s: Store | null = store()): boolean {
  try { if (!s) return false; s.setItem(HANDOFF_KEY, JSON.stringify(h)); return true } catch { return false }
}
export function readHandoff(now: number, s: Store | null = store()): PriceHandoff | null {
  try { return s ? parseHandoff(s.getItem(HANDOFF_KEY), now) : null } catch { return null }
}
export function clearHandoff(s: Store | null = store()): void {
  try { s?.removeItem(HANDOFF_KEY) } catch { /* nothing to clear */ }
}
