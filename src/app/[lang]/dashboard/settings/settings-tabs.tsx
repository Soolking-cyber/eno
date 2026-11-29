'use client'

import { useEffect } from 'react'
import { useRouter, useSearchParams } from 'next/navigation'
import { toast } from 'sonner'
import { DashboardTabs, DashboardTabPanelSkeleton, type DashboardTab } from '@/components/marketplace/dashboard-tabs'
import { useLanguage } from '@/context/language-context'
import { OtherDevicesNotSignedOut, useAuth } from '@/context/auth-context'
import { useDashboard } from '@/hooks/use-dashboard'
import { Button } from '@/components/ui/button'
import { LogOut } from '@/components/ui/icons'
import { PreferencesInline } from '@/components/marketplace/preferences-inline'
import { ChatTranslationSetting } from '@/components/marketplace/chat-translation-setting'
import { AiFeaturesSetting } from '@/components/marketplace/ai-features-setting'
import { SettingsClient } from './settings-client'
import { DevClient } from '../dev/dev-client'

/**
 * SETTINGS — combines the former /dashboard/settings, /dashboard/dev and the mobile display-prefs
 * into one tabbed section (owner, 2026-09-01). It mounts the existing clients CONTENT-ONLY rather
 * than re-slicing the sensitive settings component: Settings stays whole (its own captioned groups
 * give the fine structure), Preferences carries the display prefs + sign-out (so a desktop user gets
 * language/currency/theme too, not only the mobile account hub), Developers is the API surface.
 *
 * ⚠️ THIS IS *NOT* /dashboard/account. That route is the mobile NAVIGATION HUB (all dashboard
 * sections + trust + live badges) and must stay whole — an earlier draft wrongly merged this here
 * and deleted the hub, stranding mobile users. Settings is reached from the hub's / rail's identity
 * card (account-panel-body.tsx, account-client.tsx), which is why it needs no nav row of its own.
 */
function PreferencesTab() {
  const { tr } = useLanguage()
  const { signOut, user, loading } = useAuth()
  const router = useRouter()
  // ⚠️ SELF-GATE like every sibling tab client. Settings' other panels (SettingsClient, DevClient)
  // redirect a signed-out viewer, but Preferences is a new component that would otherwise render its
  // display controls + Sign out to a guest deep-linking `?tab=preferences` — the one Settings tab
  // with no auth handling of its own. Send a signed-out viewer to sign-in, same as the others.
  useEffect(() => {
    // The page's own path AND query: /account-deletion's "Settings → Account" link names its tab (?tab=account), and a
    // bare /dashboard/settings returned the visitor to Profile after sign-in (sweep 2026-10-22).
    if (!loading && !user) router.replace(`/signin?next=${encodeURIComponent(window.location.pathname + window.location.search)}`)
  }, [loading, user, router])
  if (!loading && !user) return null
  // The full width of the other Settings tabs (owner 2026-11-29: one width across the app).
  return (
    <div className="space-y-6">
      <section>
        <h2 className="text-xs font-semibold text-ink-4">{tr('Display', 'Hiển thị')}</h2>
        <PreferencesInline className="pt-1" />
      </section>
      {/* App Store gate `app-ai-notice` (R8, D14): turns chat translation back on after the one-time
          notice's "Turn off translation". Renders nothing unless the gate is on in either app. */}
      <ChatTranslationSetting />
      {/* The same gate, for Google AI (src/lib/ai-consent.ts): one switch per feature family. Renders nothing unless the
          gate is on in either app. */}
      <AiFeaturesSetting />
      {/* Quiet sign-out (canon §6): the least-used destructive action stays the quietest control. */}
      <div className="space-y-2 border-t border-border pt-6 sm:flex sm:items-center sm:gap-2 sm:space-y-0">
        {/* Full width on a phone, the width of its label from sm up (owner 2026-11-29: "no overstretched buttons … native desktop and native mobile"). */}
        <Button variant="outline" size="sm" onClick={() => void signOut()} className="w-full justify-center sm:w-auto">
          <LogOut className="h-4 w-4" />
          {tr('Sign out', 'Đăng xuất')}
        </Button>
        {/* ⛔ "Sign out" ends this browser only since 2026-11-04, so this is the one way left to end a session on a lost or borrowed
            device, and the payout-change alert sends people here for exactly that ("sign out everywhere from Settings",
            api/seller/payout). Remove it and that email tells someone under attack to press a button that is not there. */}
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            signOut({ scope: 'global' }).catch((e) => toast.error(e instanceof OtherDevicesNotSignedOut
              ? tr('You are signed out here, but your other devices could not be reached. Sign in and try again.', 'Bạn đã đăng xuất trên thiết bị này, nhưng chưa thể đăng xuất các thiết bị khác. Hãy đăng nhập rồi thử lại.')
              : tr('Could not sign out. Check your connection and try again.', 'Không thể đăng xuất. Hãy kiểm tra kết nối rồi thử lại.')))
          }}
          className="w-full justify-center text-ink-4 sm:w-auto"
        >
          {tr('Sign out of all devices', 'Đăng xuất khỏi mọi thiết bị')}
        </Button>
      </div>
    </div>
  )
}

export function SettingsTabs() {
  const { tr } = useLanguage()
  const { dash, loading } = useDashboard('summary')
  const requested = useSearchParams().get('tab')

  // ⚠️ DEVELOPERS IS BUSINESS-TIER ONLY — the same gate the nav rail applied as `role: 'business'`.
  // DevClient bounces a non-business viewer to /dashboard/listings on mount, so surfacing the tab to
  // everyone would eject an individual out of Settings the instant they tapped it. Show it only once
  // the dashboard payload confirms the business tier; a non-business deep link falls back to the
  // first tab (Profile since the 2026-09-07 re-cut, "Settings" before it), never a bounce.
  /**
   * ⛔ SIX TABS, NOT TWO — see the long note in settings-client.tsx for the cut and why it is this
   * one. Order is deliberate and matches what the audience already uses elsewhere: the thing you
   * edit most first, the account itself second, then the switches, then the quiet ones.
   *
   * ⚠️ THE RETIRED `?tab=settings` STILL LANDS SOMEWHERE REAL, and it needs no compatibility entry
   * to do it: `DashboardTabs` resolves an unrecognised `?tab` to `tabs[0]` (dashboard-tabs.tsx:80),
   * so an old bookmark opens Profile — the closest thing to what that tab used to show. Verified
   * there is no in-repo link to `?tab=settings` either. A hidden compatibility tab would have been
   * a seventh, duplicate entry for no gain; the fallback already does the job.
   */
  const tabs: DashboardTab[] = [
    { value: 'profile', label: tr('Profile', 'Hồ sơ'), content: <SettingsClient embedded section="profile" /> },
    { value: 'account', label: tr('Account', 'Tài khoản'), content: <SettingsClient embedded section="account" /> },
    { value: 'notifications', label: tr('Notifications', 'Thông báo'), content: <SettingsClient embedded section="notifications" /> },
    { value: 'privacy', label: tr('Privacy', 'Quyền riêng tư'), content: <SettingsClient embedded section="privacy" /> },
    { value: 'preferences', label: tr('Preferences', 'Tuỳ chọn'), content: <PreferencesTab /> },
  ]
  // `confirmedIndividual` is the ONLY state that hides a requested Developers tab: the payload came
  // back and the viewer is not business. Loading and a FAILED payload both leave it un-confirmed.
  const confirmedIndividual = !loading && !!dash && dash.tier !== 'business'
  if (dash?.tier === 'business') {
    tabs.push({ value: 'developers', label: tr('Developers', 'Lập trình'), content: <DevClient embedded /> })
  } else if (requested === 'developers' && !confirmedIndividual) {
    // Deep-link / redirect to ?tab=developers before the tier is confirmed. While LOADING, show a
    // skeleton — mounting no client avoids both the Settings-fallback flash AND an eject if the
    // viewer turns out individual. If the dashboard payload FAILED (no tier at all), mount the real
    // DevClient so the business feature stays REACHABLE and shows its own state, rather than the tab
    // silently vanishing (which would hide bulk/dev from a business seller during a dashboard outage).
    tabs.push({ value: 'developers', label: tr('Developers', 'Lập trình'), content: loading ? <DashboardTabPanelSkeleton /> : <DevClient embedded /> })
  }

  return (
    <DashboardTabs title={tr('Settings', 'Cài đặt')} fallbackHref="/dashboard/account" tabs={tabs} />
  )
}
