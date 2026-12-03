import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
import { getAdmin } from '@/lib/admin'
import { IS_SERVICES } from '@/lib/edition'
import { AdminDenied } from '@/components/admin/admin-denied'
import { load, pageView } from '@/lib/checkout-pilot/core'
import { CheckoutPilotClient } from './pilot-client'

export const dynamic = 'force-dynamic'
export const metadata: Metadata = { title: 'Checkout pilot — eno.vn admin', robots: { index: false, follow: false } }

/** A pilot checkout's continue_url (src/lib/checkout-pilot/core.ts): where the person an assistant shops for pays. Admins only. */
export default async function CheckoutPilotPage({ params }: { params: Promise<{ id: string }> }) {
  if (IS_SERVICES) notFound()
  if (!(await getAdmin())) return <AdminDenied />
  const state = await load((await params).id)
  if (!state) notFound()
  return (
    <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl px-3 py-6 sm:px-6 lg:px-8">
      <CheckoutPilotClient initial={pageView(state)} />
    </main>
  )
}
