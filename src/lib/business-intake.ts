/**
 * ucp.eno.vn's lead form (owner, 2026-12-09: "smes will input their websites and email or number then we import their
 * products manually"). Pure: the route (src/app/api/business-intake) and the form share these rules, so what the form
 * accepts is exactly what the server saves. Nothing here reads a session (proxy.ts SUBDOMAIN_SELF_WRITES).
 */

export const INTAKE_MIN_FILL_MS = 2500
export const INTAKE_LIMITS = { website: 300, name: 120, contact: 200 } as const

/** A shop's address: a site, a Facebook page, a Shopee/Lazada/TikTok shop link… `shop.vn` gets https:// in front. */
export function normaliseWebsite(raw: unknown): string | null {
  if (typeof raw !== 'string') return null
  const v = raw.trim()
  if (!v || v.length > INTAKE_LIMITS.website || /\s/.test(v)) return null
  const withScheme = /^https?:\/\//i.test(v) ? v : `https://${v.replace(/^\/+/, '')}`
  let u: URL
  try { u = new URL(withScheme) } catch { return null }
  if (u.protocol !== 'https:' && u.protocol !== 'http:') return null
  if (u.username || u.password) return null
  const host = u.hostname.toLowerCase()
  // A real public name: at least one dot, a letter TLD, never an address or localhost.
  if (!/^[a-z0-9.-]+\.[a-z]{2,}$/.test(host.normalize('NFKC')) && !/^xn--/.test(host.split('.').pop() ?? '')) return null
  return u.href
}

/** Vietnamese mobile and landline numbers, written any common way: 0912 345 678, +84 912.345.678, (028) 3823 4567. */
export function normaliseVnPhone(raw: string): string | null {
  const digits = raw.replace(/[\s.\-()]/g, '')
  const m = /^(?:\+?84|0)(\d{9,10})$/.exec(digits)
  if (!m) return null
  const rest = m[1]
  // Mobile: 9 digits starting 3/5/7/8/9. Landline: 10 digits starting 2 (area code 2xx since 2017).
  if (rest.length === 9 && /^[35789]/.test(rest)) return `+84${rest}`
  if (rest.length === 10 && /^2/.test(rest)) return `+84${rest}`
  return null
}

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/
export type IntakeContact = { kind: 'email'; value: string } | { kind: 'phone'; value: string }

/** An email or a Vietnamese phone number (Zalo uses the same number). */
export function parseContact(raw: unknown): IntakeContact | null {
  if (typeof raw !== 'string') return null
  const v = raw.trim()
  if (!v || v.length > INTAKE_LIMITS.contact) return null
  if (v.includes('@')) return EMAIL.test(v) ? { kind: 'email', value: v.toLowerCase() } : null
  const phone = normaliseVnPhone(v)
  return phone ? { kind: 'phone', value: phone } : null
}

export type IntakeInput = { website?: unknown; name?: unknown; contact?: unknown; consent?: unknown; lang?: unknown; hp?: unknown; ms?: unknown }
export type IntakeResult =
  | { ok: true; website: string; name: string | null; contact: IntakeContact; lang: string }
  | { ok: false; error: 'website' | 'contact' | 'consent' | 'too_fast' }
  /** A bot: the hidden field was filled. Answered like a success, saved nowhere. */
  | { ok: 'drop' }

export function validateIntake(b: IntakeInput): IntakeResult {
  if (typeof b.hp === 'string' && b.hp.trim() !== '') return { ok: 'drop' }
  // ⚠️ TOO FAST IS ASKED AGAIN, NEVER DROPPED (gate review, 2026-12-09): a person who pastes, autofills and clicks can beat the
  // timer, and a silent drop told them their shop was queued. The form says so and the second send passes (the timer counts
  // from when the form became interactive, so a resend is always later than the first).
  if (typeof b.ms === 'number' && b.ms < INTAKE_MIN_FILL_MS) return { ok: false, error: 'too_fast' }
  const website = normaliseWebsite(b.website)
  if (!website) return { ok: false, error: 'website' }
  const contact = parseContact(b.contact)
  if (!contact) return { ok: false, error: 'contact' }
  if (b.consent !== true) return { ok: false, error: 'consent' }
  const name = typeof b.name === 'string' && b.name.trim() ? b.name.trim().replace(/\s+/g, ' ').slice(0, INTAKE_LIMITS.name) : null
  const lang = typeof b.lang === 'string' && /^[a-zA-Z-]{2,8}$/.test(b.lang) ? b.lang : 'en'
  return { ok: true, website, name, contact, lang }
}

/** The Feedback row's message. Admin › Partners reads the fields back out of it (src/lib/partner-leads.ts parseLead). */
export function intakeMessage(r: Extract<IntakeResult, { ok: true }>): string {
  return [
    'Business sign-up from ucp.eno.vn: import this shop\'s products',
    `Website: ${r.website}`,
    r.name ? `Business: ${r.name}` : null,
    `${r.contact.kind === 'email' ? 'Email' : 'Phone/Zalo'}: ${r.contact.value}`,
    `Page language: ${r.lang}`,
  ].filter(Boolean).join('\n')
}
