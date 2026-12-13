import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { HANDOFF_KEY, HANDOFF_TTL_MS, buildHandoff, clearHandoff, handoffFields, parseHandoff, planHandoff, readHandoff, saveHandoff } from './price-handoff'

const NOW = 1_800_000_000_000
const ok = { price: 7_500_000, condition: 'used', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', defects: 'Scratch on the back', lang: 'en', confirmed: true }
const mem = () => { const m = new Map<string, string>(); return { m, s: { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) } } }

describe('price hand-off: confirm vs skip', () => {
  it('builds only from a CONFIRMED price and condition', () => {
    expect(buildHandoff({ ...ok, confirmed: false }, NOW)).toEqual({ ok: false, error: 'not_confirmed' })
    expect(buildHandoff({ ...ok, confirmed: undefined }, NOW)).toEqual({ ok: false, error: 'not_confirmed' })
    expect(buildHandoff({ ...ok, confirmed: 'true' }, NOW)).toEqual({ ok: false, error: 'not_confirmed' })
    const b = buildHandoff(ok, NOW)
    expect(b.ok && b.handoff).toMatchObject({ v: 1, price: 7_500_000, currency: 'VND', condition: 'used', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', defects: 'Scratch on the back' })
  })
  it('skipping writes nothing: no hand-off exists, the form plans none', () => {
    const { m, s } = mem()
    expect(readHandoff(NOW, s)).toBeNull()
    expect(m.size).toBe(0)
    expect(planHandoff(readHandoff(NOW, s), false)).toBe('none')
    expect(planHandoff(readHandoff(NOW, s), true)).toBe('none')
  })
  it('refuses a bad amount, condition, category or title', () => {
    for (const price of [0, -5, 999, 1.5, NaN, Infinity, '7500000', null, 100_000_000_001]) expect(buildHandoff({ ...ok, price }, NOW)).toEqual({ ok: false, error: 'bad_price' })
    expect(buildHandoff({ ...ok, condition: 'mint' }, NOW)).toEqual({ ok: false, error: 'bad_condition' })
    expect(buildHandoff({ ...ok, categorySlug: 'Electronics!' }, NOW)).toEqual({ ok: false, error: 'bad_category' })
    expect(buildHandoff({ ...ok, subcategorySlug: '../x' }, NOW)).toEqual({ ok: false, error: 'bad_category' })
    expect(buildHandoff({ ...ok, title: ' a ' }, NOW)).toEqual({ ok: false, error: 'bad_title' })
  })
})

describe('locale safety', () => {
  it('holds only numbers, slugs and the seller’s own words: the same on an English and a Vietnamese page', () => {
    const en = buildHandoff({ ...ok, lang: 'en' }, NOW), vi = buildHandoff({ ...ok, lang: 'vi' }, NOW)
    expect(en.ok && vi.ok).toBe(true)
    if (en.ok && vi.ok) {
      const { lang: l1, ...a } = en.handoff, { lang: l2, ...b } = vi.handoff
      expect([l1, l2]).toEqual(['en', 'vi'])
      expect(a).toEqual(b)
      expect(Number.isInteger(a.price)).toBe(true)
      expect(handoffFields(en.handoff).price).toBe('7500000')
    }
  })
  it('a price typed in Vietnamese grouping never travels as text: it is the integer đồng', () => {
    const b = buildHandoff({ ...ok, price: 7_500_000, lang: 'vi', title: 'Điện thoại iPhone 13' }, NOW)
    expect(b.ok && JSON.stringify(b.handoff)).not.toContain('7.500.000')
  })
  it('control characters and long text are cleaned', () => {
    const b = buildHandoff({ ...ok, title: 'A\u0000\nphone   X', defects: 'x'.repeat(900) }, NOW)
    expect(b.ok && b.handoff.title).toBe('A phone X')
    expect(b.ok && b.handoff.defects!.length).toBe(500)
  })
})

describe('storage: no personal data in a URL, nothing stale, nothing invented', () => {
  it('round-trips through storage and is cleared once used', () => {
    const { m, s } = mem()
    const b = buildHandoff(ok, NOW)
    if (!b.ok) throw new Error('x')
    expect(saveHandoff(b.handoff, s)).toBe(true)
    expect(readHandoff(NOW + 1000, s)).toEqual(b.handoff)
    clearHandoff(s)
    expect(m.has(HANDOFF_KEY)).toBe(false)
  })
  it('expires after two hours and refuses a future stamp', () => {
    const b = buildHandoff(ok, NOW)
    if (!b.ok) throw new Error('x')
    const raw = JSON.stringify(b.handoff)
    expect(parseHandoff(raw, NOW + HANDOFF_TTL_MS - 1)).not.toBeNull()
    expect(parseHandoff(raw, NOW + HANDOFF_TTL_MS)).toBeNull()
    expect(parseHandoff(raw, NOW - 3_600_000)).toBeNull()
  })
  it('rejects tampered storage: other version, bad JSON, foreign source, injected fields, huge text', () => {
    const b = buildHandoff(ok, NOW)
    if (!b.ok) throw new Error('x')
    for (const bad of ['{', 'null', '[]', JSON.stringify({ ...b.handoff, v: 2 }), JSON.stringify({ ...b.handoff, source: 'x' }), JSON.stringify({ ...b.handoff, price: '5' }), JSON.stringify({ ...b.handoff, condition: 'x' }), 'x'.repeat(5000)]) expect(parseHandoff(bad, NOW)).toBeNull()
    const extra = parseHandoff(JSON.stringify({ ...b.handoff, email: 'a@b.c', phone: '0900000000' }), NOW)
    expect(extra && JSON.stringify(extra)).not.toMatch(/a@b\.c|0900000000/)
  })
  it('a browser that refuses storage reports false instead of throwing', () => {
    const b = buildHandoff(ok, NOW)
    if (!b.ok) throw new Error('x')
    const bad = { getItem: () => { throw new Error('blocked') }, setItem: () => { throw new Error('blocked') }, removeItem: () => { throw new Error('blocked') } }
    expect(saveHandoff(b.handoff, bad)).toBe(false)
    expect(readHandoff(NOW, bad)).toBeNull()
    expect(() => clearHandoff(bad)).not.toThrow()
  })
  it('the stored value has no name, phone, email or account id, and the link to /post carries no parameters but from=price', () => {
    const b = buildHandoff(ok, NOW)
    if (!b.ok) throw new Error('x')
    expect(Object.keys(b.handoff).sort()).toEqual(['categorySlug', 'condition', 'currency', 'defects', 'lang', 'price', 'savedAt', 'source', 'subcategorySlug', 'title', 'v'])
    const panel = readFileSync(join(__dirname, '../components/marketplace/sell-from-price.tsx'), 'utf8')
    expect(panel).toContain('from=price')
    expect(panel).not.toMatch(/\?price=|&price=|title=\$\{|encodeURIComponent\(title/)
  })
})

describe('never overwrites a draft unasked', () => {
  it('plans: apply to an empty form, ask when a draft was restored', () => {
    const b = buildHandoff(ok, NOW)
    if (!b.ok) throw new Error('x')
    expect(planHandoff(b.handoff, false)).toBe('apply')
    expect(planHandoff(b.handoff, true)).toBe('ask')
  })
  it('the wizard wires the plan: reads the hand-off after the draft restore, asks, never writes eno-listing-draft itself', () => {
    const w = readFileSync(join(__dirname, '../components/marketplace/post-wizard.tsx'), 'utf8')
    const restore = w.indexOf("localStorage.getItem('eno-listing-draft') || 'null'")
    const handoff = w.indexOf('readHandoff(Date.now())')
    expect(restore).toBeGreaterThan(0)
    expect(handoff).toBeGreaterThan(restore)
    expect(w).toContain('planHandoff(h, restoring)')
    expect(w).toContain("mode: 'ask'")
    // Read (and cleared once expired) on every open; USED only on the stand-alone /post with the control on.
    expect(w).toMatch(/!embedded && !edit && PRICE_HANDOFF_ON\(\)\) \{\s*const plan = planHandoff\(h, restoring\)/)
    // the only writer of the draft key stays the autosave: the hand-off module never touches it
    expect(readFileSync(join(__dirname, 'price-handoff.ts'), 'utf8').match(/localStorage\.(set|remove)Item\('eno-listing-draft/g)).toBeNull()
  })
  it('survives sign-in: the applied values live in the wizard draft the autosave already keeps across the sign-in redirect', () => {
    const w = readFileSync(join(__dirname, '../components/marketplace/post-wizard.tsx'), 'utf8')
    const line = w.split('\n').find((l) => l.includes('v: 2, savedAt')) ?? ''
    for (const k of ['categorySlug', 'subcategorySlug', 'title', 'description', 'price', 'condition', 'province']) expect(line).toContain(k)
  })
})
