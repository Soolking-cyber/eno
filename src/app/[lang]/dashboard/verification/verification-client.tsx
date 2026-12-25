'use client'

import { useCallback, useEffect, useState } from 'react'
import { useRouter } from 'next/navigation'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { SectionHeader } from '@/components/marketplace/section-header'
import { PageHeader } from '@/components/ui/page-header'
import { BusinessVerificationPanel } from '@/components/marketplace/business-verification-panel'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Check, ShieldCheck, IdCard } from '@/components/ui/icons'
import { cn } from '@/lib/utils'
import { useIosHideKyc } from '@/hooks/use-ios-hide-kyc'
import { IosVerifyElsewhereNote } from '@/components/marketplace/ios-browser-only-note'

/**
 * BOTH VERIFICATIONS, IN ORDER, ON ONE SCREEN.
 *
 * Owner, 2026-08-31: "person verifies himself then can verify business so 2 verification process to
 * open fully compliant business storefront." Until now the two halves lived nowhere a seller could
 * find them: stage 1 was an unlinked page that did nothing, and stage 2 was a panel buried inside
 * Settings. Neither appeared in the dashboard nav.
 *
 * ⛔ MOBILE FIRST, AND THAT IS A LAYOUT DECISION NOT A BREAKPOINT DECISION. The base styles ARE the
 * phone: one column, full-width tap targets, the step rail stacked. `sm:`/`lg:` only ever ADD — a
 * second column and the desktop heading. Writing it the other way round (desktop base, then
 * `max-lg:` overrides) is how a phone ends up rendering a shrunken desktop; it also means the
 * smallest screen pays for CSS it then has to undo.
 *
 * ⚠️ THE STATUS IS READ, NEVER ASSUMED. Both cards render from the server's answer, so a seller
 * whose document expired sees step 1 reopen rather than a stale tick.
 */

type Status = 'unverified' | 'pending' | 'verified' | 'rejected' | 'expired' | 'revoked'

/**
 * ⛔ SIGNED OUT → SIGN IN FIRST, like every sibling dashboard section. The KYC outcome email links here, and an email
 * is often opened in a browser with no session: the status read 401'd, which drew step 1 as never started ("Verify
 * yourself") over an approval or a rejection reason, beside a step-2 "Try again" that could only 401 again.
 * ⚠️ AND THE HUB IS KEYED ON THE ACCOUNT (commit-gate review, 2026-10-22). Everything the hub reads — the identity
 * verdict, a reviewer's rejection note, the business panel's own case — belongs to one account, so a different
 * account, or none, gets a FRESH hub in the same render: no frame ever shows the last account's verdict, and the
 * business panel re-reads instead of keeping its state. Keyed on the ID, not the user object, so a token refresh (a
 * new object, same account) changes nothing.
 */
export function VerificationClient() {
  const { user, loading: authLoading } = useAuth()
  const router = useRouter()
  const userId = user?.id ?? null
  useEffect(() => {
    if (!authLoading && !userId) router.replace('/signin?next=' + encodeURIComponent(window.location.pathname + window.location.search))
  }, [authLoading, userId, router])
  return <VerificationHub key={userId ?? ''} userId={userId} />
}

/** The hub for ONE account (or for none, while signed out: nothing is read and step 1 stays the loading skeleton). */
function VerificationHub({ userId }: { userId: string | null }) {
  const { tr } = useLanguage()
  const [person, setPerson] = useState<Status | null>(null)
  /** Why the current case was refused — the reviewer's note, or a machine reason. Refusals only. */
  const [why, setWhy] = useState<{ reason: string | null; note: string | null } | null>(null)
  const [gate, setGate] = useState(false)
  const [loaded, setLoaded] = useState(false)

  const load = useCallback(async () => {
    try {
      const r = await fetch('/api/seller/identity/status', { cache: 'no-store' })
      if (r.ok) {
        const b = (await r.json()) as { status?: Status; gate?: boolean; reason?: string | null; note?: string | null }
        setPerson(b.status ?? 'unverified')
        setWhy(b.status === 'rejected' ? { reason: b.reason ?? null, note: b.note ?? null } : null)
        setGate(b.gate === true)
      }
    } catch {
      /**
       * ⚠️ SWALLOWED, AND THE PAGE STILL RENDERS. A failed status read must not blank the screen:
       * stage 2's panel does its own loading and is perfectly usable, and `person` stays null, which
       * renders as "not verified yet" — the safe direction. Claiming verified on a failed read is
       * the one answer that would be actively wrong.
       */
    } finally {
      setLoaded(true)
    }
  }, [])

  // Read only for a session: signed out, step 1 stays the loading skeleton (`loaded` is set by this read alone).
  // A read that answers after this hub was replaced lands on an unmounted instance, which keeps nothing.
  useEffect(() => { if (userId) void load() }, [load, userId])

  const personDone = person === 'verified'
  const personPending = person === 'pending'
  // App Store gate `ios-hide-kyc` (src/lib/ios-hide-kyc.ts): the iOS app keeps this hub — the status is the person's
  // own — but the capture behind "Verify yourself" is done in a browser (/dashboard/account/verify redirects the app here).
  const captureElsewhere = useIosHideKyc()

  /**
   * ⛔ THE SELLER IS TOLD WHY. The reviewer's note verbatim when there is one; otherwise the machine
   * reason in words (a passport that slipped inside the six-month floor between submission and
   * review gets that sentence, not advice about photography); otherwise the old generic line.
   */
  const rejectedLine = (() => {
    const note = why?.note?.trim()
    if (note) return `${tr('A reviewer could not accept your document:', 'Nhân viên xét duyệt chưa thể chấp nhận giấy tờ của bạn:')} ${note}`
    switch (why?.reason) {
      case 'expired':
      case 'document_expired':
        return tr('Your document had expired by the time it was reviewed. Please verify again with a valid one.', 'Giấy tờ của bạn đã hết hạn tại thời điểm xét duyệt. Vui lòng xác minh lại với giấy tờ còn hiệu lực.')
      case 'document_expires_soon':
        return tr('A passport must be valid for at least six more months, and yours was inside that window when it was reviewed.', 'Hộ chiếu phải còn hiệu lực ít nhất sáu tháng nữa, và hộ chiếu của bạn đã nằm trong khoảng đó khi được xét duyệt.')
      case 'document_expiry_unreadable':
        return tr('We could not read the expiry date on your document. Please try again with a clearer photograph.', 'Chúng tôi không đọc được ngày hết hạn trên giấy tờ. Vui lòng thử lại với ảnh rõ hơn.')
      case 'manual':
        return tr('A reviewer could not accept your document. You can try again with a different document, or a clearer photograph.', 'Nhân viên xét duyệt chưa thể chấp nhận giấy tờ của bạn. Bạn có thể thử lại với giấy tờ khác hoặc ảnh rõ hơn.')
      default:
        return tr('That did not pass. You can try again with a clearer photograph.', 'Chưa đạt. Bạn có thể thử lại với ảnh rõ hơn.')
    }
  })()

  return (
    <>
      {/* Mobile-only pushed-screen title bar; the nav rail carries this on desktop. */}
      <SectionHeader title={tr('Verification', 'Xác minh')} />

      {/* ⚠️ THE h1 IS `max-lg:sr-only`, NOT `hidden lg:block` (2026-11-06 audit). SectionHeader shows the title on a
          phone, but it is a plain span, not a heading — display:none took the page's only h1 out of the phone's
          accessibility tree (DashboardTabs' rule). Visually hidden there, plain on desktop: one h1 on every size.
          The column starts on the section's left edge, like every dashboard section, not centred off it. */}
      {/* ONE WIDTH (owner 2026-11-29: "adapt other pages to its width so we have consistent width all across the app" — Settings'): the full dashboard width, and the canon's PageHeader (title + one meta line). */}
      <div>
        <PageHeader
          title={tr('Verification', 'Xác minh')}
          titleClassName="max-lg:sr-only"
          meta={tr(
            'Two steps. You verify yourself, then your business — a named person has to stand behind a business storefront.',
            'Hai bước. Bạn xác minh bản thân, sau đó xác minh doanh nghiệp — một cá nhân có danh tính phải đứng sau gian hàng doanh nghiệp.',
          )}
        />

        {/* ── STEP 1 ──────────────────────────────────────────────────────────────────── */}
        <section className="mt-5">
          {!loaded ? (
            <div role="status" aria-label={tr('Loading…', 'Đang tải…')} className="rounded-2xl border border-border p-4">
              <Skeleton className="h-5 w-40 rounded-lg" />
              <Skeleton className="mt-2 h-4 w-full rounded-lg" />
              <Skeleton className="mt-1 h-4 w-2/3 rounded-lg" />
            </div>
          ) : (
            <div className={cn(
              'rounded-2xl border p-4',
              personDone ? 'border-success/40 bg-success/5' : 'border-border bg-card',
            )}>
              {/* ⚠️ ON A PHONE THE BADGE SITS BESIDE THE HEADING ONLY (2026-11-07 audit): beside the copy, 360px wrapped it to four
                  words a line; above it, the badge took a 36px row of its own. The text column dissolves (max-sm:contents) and
                  every line under the heading spans both grid columns (col-span-2). From sm, the badge leads the block as before. */}
              <div className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 sm:flex sm:items-start">
                <span className={cn(
                  'flex size-9 shrink-0 items-center justify-center rounded-full',
                  personDone ? 'bg-success text-success-foreground' : 'bg-tint text-foreground',
                )}>
                  {personDone ? <Check className="size-4" aria-hidden="true" /> : <IdCard className="size-4" aria-hidden="true" />}
                </span>
                <div className="min-w-0 flex-1 max-sm:contents">
                  <h2 className="font-bold text-foreground">
                    {tr('Step 1 — verify yourself', 'Bước 1 — xác minh bản thân')}
                  </h2>
                  <p className="col-span-2 mt-1 text-sm text-body">
                    {personDone
                      ? tr('Done. Your identity is verified.', 'Hoàn tất. Danh tính của bạn đã được xác minh.')
                      : personPending
                        ? tr('Sent. A person is reviewing it — usually within a working day.', 'Đã gửi. Nhân viên đang xét duyệt — thường trong một ngày làm việc.')
                        : person === 'rejected'
                          ? rejectedLine
                          : person === 'expired'
                            ? tr('Your document has expired. Please verify again.', 'Giấy tờ của bạn đã hết hạn. Vui lòng xác minh lại.')
                            // ⛔ NO "HOLDING A CODE". The paper code was removed from the selfie step (owner,
                            // 2026-09-04) and this line kept promising it — the first thing a seller read
                            // about the flow described a step that no longer exists.
                            // ⚠️ THE COMMENT SITS ABOVE THE CALL: the string extractor cannot see past a
                            // comment placed between `tr(` and its first argument, and skipped this line.
                            : tr(
                                'A photograph of your passport or citizen ID card (CCCD), and a selfie. Takes a few minutes, once.',
                                'Một ảnh hộ chiếu hoặc CCCD, và một ảnh chân dung. Mất vài phút, chỉ một lần.',
                              )}
                  </p>
                  {/* ⚠️ `w-full sm:w-auto` — a full-width primary action is the phone convention and
                      the reason the CTA is reachable with a thumb; it shrinks to its label on
                      wider screens where a full-width button reads as a banner. */}
                  {!personDone && !personPending && captureElsewhere && <IosVerifyElsewhereNote kind="identity" className="col-span-2 mt-3" />}
                  {!personDone && !personPending && !captureElsewhere && (
                    <Button variant="cta" asChild className="col-span-2 mt-3 w-full sm:w-auto">
                      <a href="/dashboard/account/verify">
                        {person === 'rejected' || person === 'expired'
                          ? tr('Try again', 'Thử lại')
                          : tr('Verify yourself', 'Xác minh bản thân')}
                      </a>
                    </Button>
                  )}
                </div>
              </div>
            </div>
          )}
        </section>

        {/* ── STEP 2 ──────────────────────────────────────────────────────────────────── */}
        <section className="mt-4">
          <div className={cn(
            'rounded-2xl border border-border bg-card p-4',
            // ⚠️ DIMMED, NEVER REMOVED, WHEN STEP 1 IS OUTSTANDING. Hiding step 2 until step 1 is
            // done would leave a seller looking at a one-step page with no idea what comes next;
            // showing it greyed makes the sequence legible, which is the whole point of the screen.
            gate && !personDone && 'opacity-60',
          )}>
            {/* The badge beside the heading on a phone, as on step 1's card (2026-11-07 audit). */}
            <div className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 sm:flex sm:items-start">
              <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-tint text-foreground">
                <ShieldCheck className="size-4" aria-hidden="true" />
              </span>
              <div className="min-w-0 flex-1 max-sm:contents">
                <h2 className="font-bold text-foreground">
                  {tr('Step 2 — verify your business', 'Bước 2 — xác minh doanh nghiệp')}
                </h2>
                {/* Only the lock is said here. The panel below names the two documents in its upload buttons' own words;
                    a second list here asked for a "business licence" while the button took a "Business / ID document"
                    (2026-11-06 audit). */}
                {gate && !personDone && (
                  <p className="col-span-2 mt-1 text-sm text-body">{tr('Available once step 1 is done.', 'Khả dụng sau khi hoàn tất bước 1.')}</p>
                )}
              </div>
            </div>

            {/**
              * ⚠️ THE SAME PANEL SETTINGS MOUNTS, NOT A COPY OF IT. It owns the uploads, the consent
              * box, the submit and every refusal message; re-implementing that here would be two
              * screens drifting apart on the one flow where a stale copy means a seller submits into
              * a rule that no longer exists.
              * ⚠️ AND IT IS RENDERED EVEN WHEN STEP 1 IS OUTSTANDING. The panel draws its own locked
              * step-1 notice from the server's `personGate`/`personVerified`, so hiding it here would
              * suppress the explanation rather than the action — and the real refusal lives in
              * `submitVerification`, not in whether this is on screen.
              */}
            {/* ⚠️ `showPersonSteps={false}` — THIS hub already renders the step 1/step 2 rail above;
                letting the panel draw its own too would double the sequence.
                Mounted only for a session (see the sign-in gate above): signed out, its own read can only 401.
                Until there is one, the panel's own `flat` loading shape holds the place (2026-11-06 review): with the
                documents line gone from this card, a session still resolving left Step 2 a heading over nothing.
                aria-hidden and no role: step 1's skeleton is this page's one "Loading…" status. */}
            {userId ? <BusinessVerificationPanel showPersonSteps={false} flat /> : (
              <div aria-hidden="true" className="mt-4 border-t border-border pt-4">
                <Skeleton className="h-5 w-40 rounded-lg" />
                <Skeleton className="mt-3 h-4 w-full rounded-lg" />
                <Skeleton className="mt-2 h-4 w-2/3 rounded-lg" />
              </div>
            )}
          </div>
        </section>
      </div>
    </>
  )
}
