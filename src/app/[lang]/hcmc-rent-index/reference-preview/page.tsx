/* eslint-disable react/jsx-no-literals -- admin chrome is English-only by convention */
import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
import { getAdmin } from '@/lib/admin'
import { moneyLocale } from '@/lib/vnd'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { monitorReference, referenceFreshness, rentReferenceEnabled, verifyAggregate } from '@/lib/rent-reference'
import { loadPreviewReference } from '../load-rent-reference'
import { RentReferenceSection } from '../rent-reference-section'
import { ReferenceDesk } from './desk'

/**
 * STAFF PREVIEW of the dated rent comparison (task 21). ⛔ 404 unless RENT_REFERENCE_ASSET=1 AND the caller is an admin (getAdmin, the same
 * server-side check every admin route uses). Never indexed, never in a sitemap, never cached: it shows the newest computed revision as it would
 * appear, the monitor's warnings, and the Compute / Approve controls. Admin chrome is English-only by convention.
 */
export const dynamic = 'force-dynamic'
export const metadata: Metadata = { title: 'Rent reference preview', robots: { index: false, follow: false } }

export default async function ReferencePreviewPage({ params }: { params: Promise<{ lang: string }> }) {
  if (!rentReferenceEnabled()) notFound()
  const admin = await getAdmin()
  if (!admin) notFound()
  const { lang } = await params
  const s = await loadPreviewReference()
  const now = Date.now()
  const monitor = monitorReference({ approved: s.approved, latest: s.latest, now })
  const problems = s.latest ? verifyAggregate(s.latest) : []
  const approvedNow = s.latest !== null && s.approved?.revision === s.latest.revision
  return (
    <div className="flex min-h-page flex-col">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 pb-16 pt-10 sm:px-6 lg:px-8">
        <h1 className="h-display text-foreground">Rent reference: staff desk</h1>
        {/* i18n-invariant: staff-only admin desk, English-only by convention (see the file header) */}
        <ul className="mt-3 space-y-1 text-sm text-body" aria-label="Status">
          {monitor.messages.map((m) => <li key={m}>{m}</li>)}
          {monitor.messages.length === 0 && <li>Everything is current.</li>}
          {problems.map((p) => <li key={p} className="font-semibold text-foreground">Integrity problem: {p}</li>)}
          {s.approved && <li>Public revision: {s.approved.revision} ({referenceFreshness(s.approved.period.asOf, now).state})</li>}
        </ul>
        <ReferenceDesk latest={s.latest?.revision ?? null} approved={s.approved?.revision ?? null} canApprove={s.latest !== null && !approvedNow && problems.length === 0} first={s.approved === null} />
        {s.latest ? (
          <RentReferenceSection aggregate={s.latest} approval={approvedNow ? s.approval : null} history={s.history} lang={lang} locale={moneyLocale(lang)} now={now} preview />
        ) : (
          <p className="mt-8 text-sm text-body">No revision computed yet. Use Compute to create the first preview.</p>
        )}
      </main>
      <Footer />
    </div>
  )
}
