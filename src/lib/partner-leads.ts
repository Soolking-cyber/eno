/**
 * ADMIN › PARTNERS (owner, 2026-12-09: "make sure all inquiries come to admin panel partners page" — "there is none now make
 * it for admin"). Every shop that asks to join through ucp.eno.vn's form (src/app/api/business-intake) is one Feedback row of
 * kind 'business'; this page is where the team works them, and Admin › Insights › Feedback no longer lists them.
 *
 * Pure: the page, its API and the tests share these rules. No schema change — a lead's progress is the row's existing
 * `status` text: 'open' (New) → 'contacted' → 'imported', or 'declined' (Not a fit). The nav badge counts New only.
 */

export const PARTNER_LEAD_KIND = 'business'

export const LEAD_STATUSES = ['open', 'contacted', 'imported', 'declined'] as const
export type LeadStatus = (typeof LEAD_STATUSES)[number]

export const LEAD_STATUS_LABEL: Record<LeadStatus, string> = {
  open: 'New',
  contacted: 'Contacted',
  imported: 'Imported',
  declined: 'Not a fit',
}

/** Done with: Imported, Not a fit, and Feedback's own 'resolved' (which reads as Imported). Everything else is still being worked. */
export const CLOSED_LEAD_STATUSES = ['imported', 'declined', 'resolved'] as const

export function isLeadStatus(v: unknown): v is LeadStatus {
  return typeof v === 'string' && (LEAD_STATUSES as readonly string[]).includes(v)
}

/** A row saved before this page (or by hand) may carry Feedback's own 'resolved': it reads as handled, i.e. Imported. */
export function leadStatusOf(raw: string): LeadStatus {
  if (isLeadStatus(raw)) return raw
  return raw === 'resolved' ? 'imported' : 'open'
}

/** The order the team works them: New first, then Contacted, then the closed ones; newest first inside each. */
export function leadRank(s: LeadStatus): number {
  return LEAD_STATUSES.indexOf(s)
}

export type PartnerLead = {
  id: string
  status: LeadStatus
  createdAt: string
  website: string | null
  business: string | null
  email: string | null
  phone: string | null
  lang: string | null
}

/**
 * Reads the fields back out of the message intakeMessage() wrote (src/lib/business-intake.ts): "Website: …", "Business: …",
 * "Email: …" or "Phone/Zalo: …", "Page language: …". The row's own `url` and `email` columns win where they are set.
 */
export function parseLead(row: { id: string; status: string; createdAt: Date; message: string; url: string | null; email: string | null }): PartnerLead {
  const field = (label: string) => {
    const line = row.message.split('\n').find((l) => l.startsWith(`${label}: `))
    const v = line?.slice(label.length + 2).trim()
    return v ? v : null
  }
  return {
    id: row.id,
    status: leadStatusOf(row.status),
    createdAt: row.createdAt.toISOString(),
    website: row.url ?? field('Website'),
    business: field('Business'),
    email: row.email ?? field('Email'),
    phone: field('Phone/Zalo'),
    lang: field('Page language'),
  }
}

/** zalo.me takes the number as dialled at home: +84912345678 → 0912345678. Null for anything that is not a +84 number. */
export function zaloHref(phone: string): string | null {
  const m = /^\+84(\d{9,10})$/.exec(phone)
  return m ? `https://zalo.me/0${m[1]}` : null
}
