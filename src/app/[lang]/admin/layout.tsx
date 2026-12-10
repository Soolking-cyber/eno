import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { StaffBrowserMark } from '@/components/admin/staff-browser-mark'
import { getAdmin } from '@/lib/admin'

// Admin pages are right-panel sections beside the ONE global nav rail (root layout's
// AccountPanelShell — its role-gated Admin group owns section navigation), mirroring
// /dashboard/layout.tsx: the standard site Header + Footer, no second nav and no
// bespoke admin chrome. Unlike the dashboard layout this one does NOT wrap children
// in a <main>: every /admin/* page already renders its own
// `<main id="main" tabIndex={-1}>` landmark at the canonical container width
// (max-w-7xl px-3 sm:px-6 lg:px-8) — a layout-level main would nest landmarks and
// duplicate the skip-link id. Auth is NOT checked here: each page/route still
// re-checks getAdmin() server-side (never trust a layout gate). The getAdmin() below gates nothing: it only marks a
// signed-in admin's browser so GA stops counting it (src/lib/analytics-exclude.ts).
export default async function AdminLayout({ children }: { children: React.ReactNode }) {
  const admin = await getAdmin()
  return (
    // data-clarity-mask: Microsoft Clarity hides everything under it (src/lib/clarity.ts — it is also stopped here).
    <div data-clarity-mask="true" className="flex min-h-page flex-col">
      {admin && <StaffBrowserMark />}
      <Header />
      {children}
      <Footer />
    </div>
  )
}
