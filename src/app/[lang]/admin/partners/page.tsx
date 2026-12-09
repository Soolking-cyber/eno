import type { Metadata } from 'next'
import { AdminDenied } from '@/components/admin/admin-denied'
import { AdminSectionShell } from '@/components/admin/section-shell'
import { PartnersClient } from '@/components/admin/partners-client'
import { getAdmin } from '@/lib/admin'
import { db } from '@/lib/db'
import { CLOSED_LEAD_STATUSES, leadRank, parseLead, PARTNER_LEAD_KIND } from '@/lib/partner-leads'

export const dynamic = 'force-dynamic'
export const metadata: Metadata = { title: 'Partners — eno.vn admin', robots: { index: false, follow: false } }

/**
 * ADMIN › PARTNERS (owner, 2026-12-09: "make sure all inquiries come to admin panel partners page"). Every shop that asked to
 * join through ucp.eno.vn: its website, its name if given, how to reach it, and where the team is with it. New ones first.
 * The rules (statuses, parsing, the badge) are in src/lib/partner-leads.ts.
 */
export default async function AdminPartnersPage() {
  const admin = await getAdmin()
  if (!admin) return <AdminDenied />
  const select = { id: true, status: true, createdAt: true, message: true, url: true, email: true } as const
  // Every lead still being worked is loaded, uncapped, so the page always holds what the nav badge counts (gate 12-09); only
  // the closed ones (Imported, Not a fit) are capped, newest first.
  const [working, closed] = await Promise.all([
    db.feedback.findMany({ where: { kind: PARTNER_LEAD_KIND, status: { notIn: [...CLOSED_LEAD_STATUSES] } }, orderBy: { createdAt: 'desc' }, select }),
    db.feedback.findMany({ where: { kind: PARTNER_LEAD_KIND, status: { in: [...CLOSED_LEAD_STATUSES] } }, orderBy: { createdAt: 'desc' }, take: 500, select }),
  ])
  const leads = [...working, ...closed].map(parseLead).sort((a, b) => leadRank(a.status) - leadRank(b.status) || b.createdAt.localeCompare(a.createdAt))
  return (
    <AdminSectionShell
      title="Partners"
      description="Shops that asked to join through ucp.eno.vn. Import their products, then mark each one Imported."
    >
      <PartnersClient leads={leads} />
    </AdminSectionShell>
  )
}
