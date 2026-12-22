'use client'

import { Suspense, useState, type ReactNode } from 'react'
import { useSearchParams } from 'next/navigation'
import Link from 'next/link'
import { Button } from '@/components/ui/button'
import { useLanguage } from '@/context/language-context'
import { useAuth } from '@/context/auth-context'
import { Mail, Check, ArrowLeft } from '@/components/ui/icons'
import { LocalizedLink } from '@/components/marketplace/localized-link'
import { SITE_NAME } from '@/lib/edition'

// Public, token-scoped email-preference page (no login). The visible footer link in the
// digest lands here; a click POSTs to /api/unsubscribe so a link scanner's GET never
// unsubscribes anyone. The weekly digest also offers a one-tap re-subscribe.
//
// ⛔ THE TEACHER JOB-MATCH EMAILS (`list=teacher-matches`) ARE THEIR OWN LIST, WITH THEIR OWN WORDS (plan review E3,
// 2026-10-08). They used to land on the digest's copy — a teacher who stopped match emails was told they had left "the
// weekly eno.vn digest" — and the Re-subscribe button silently switched matchEmailOptIn back on with no consent record.
// Now: the copy names the match emails, and there is NO re-subscribe here. Turning them back on is a consent to AI
// matching (Anthropic, outside Vietnam) that is given where that notice is shown — the teacher profile — so the page
// links to /teachers/edit instead (the API refuses `optIn: true` for this list too).
export default function UnsubscribePage() {
  return (
    <Suspense fallback={<main id="main" tabIndex={-1} className="min-h-page" />}>
      <UnsubscribeInner />
    </Suspense>
  )
}

// Keyed by the link (token and list): a different link starts its own form, never on the previous link's outcome (the
// state below is seeded from the token once, on mount).
function UnsubscribeInner() {
  const params = useSearchParams()
  return <UnsubscribeForm key={`${params.get('token') ?? ''}|${params.get('list') ?? ''}`} />
}

function UnsubscribeForm() {
  const { tr } = useLanguage()
  // Only to NAME the settings button for a signed-out reader (below); the page itself never needs a session.
  const { user, loading: authLoading } = useAuth()
  const params = useSearchParams()
  const token = params.get('token') ?? ''
  const teacherMatches = params.get('list') === 'teacher-matches'
  // The emails telling a teacher someone messaged them about their profile (2026-10-12; any signed-in account may write since
  // the DM ladder, 2026-10-13): a service notice, so they CAN be switched back on here.
  const teacherMessages = params.get('list') === 'teacher-messages'
  // Every email about chats, whoever gets it (/api/cron/reply-reminders) — the same switch as the teachers' list.
  // ⛔ ONE WORDING FOR BOTH: a teacher's link stops the emails about their other listings too, so the page says so.
  const messages = teacherMessages || params.get('list') === 'messages'
  const list = teacherMatches ? '&list=teacher-matches' : teacherMessages ? '&list=teacher-messages' : messages ? '&list=messages' : ''
  // No token = no way to act: open on the "That unsubscribe link didn't work" state and its way forward, not on a dead, greyed
  // Unsubscribe button with no reason given (2026-11-06 audit).
  const [state, setState] = useState<'idle' | 'saving' | 'unsubscribed' | 'resubscribed' | 'retry' | 'error'>(token ? 'idle' : 'error')
  // The action a 'retry' repeats: the unsubscribe, or the digest's re-subscribe.
  const [lastOptIn, setLastOptIn] = useState(false)

  const set = async (optIn: boolean) => {
    if (!token) { setState('error'); return }
    setState('saving')
    setLastOptIn(optIn)
    try {
      const res = await fetch(`/api/unsubscribe?token=${encodeURIComponent(token)}${list}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ optIn }),
      })
      // ⚠️ "Invalid or expired" only for a link the server REFUSED (400/404). A 409 'retry' (the row moved under three
      // compare-and-set attempts), a 5xx or no answer at all is ours, and the link still works (commit gate, 2026-10-09).
      setState(res.ok ? (optIn ? 'resubscribed' : 'unsubscribed') : res.status === 409 || res.status >= 500 ? 'retry' : 'error')
    } catch {
      setState('retry')
    }
  }

  const unsubscribeButton = (
    <Button
      variant="cta"
      size="none"
      onClick={() => set(false)}
      disabled={state === 'saving' || !token}
      className="mt-6 w-full py-2.5 cursor-pointer"
    >
      {state === 'saving' ? tr('Saving…', 'Đang lưu…') : tr('Unsubscribe', 'Hủy đăng ký')}
    </Button>
  )
  // The way back for the match emails: the teacher profile, where the AI notice is shown.
  const profileLink = (label: string) => (
    <Link href="/teachers/edit" className="mt-6 inline-flex font-bold text-accent-foreground underline underline-offset-2">
      {label}
    </Link>
  )
  // A dead link's way forward as the state's one full-width button (2026-11-06 audit): an underlined text link under the
  // error read as an afterthought on a phone, where Unsubscribe and Try again are full-width buttons. 44px tall (min-h-11).
  const recoveryButton = (href: string, label: string) => (
    <Button asChild variant="cta" size="none" className="mt-6 min-h-11 w-full py-2.5">
      <Link href={href}>{label}</Link>
    </Button>
  )

  const resubscribeButton = (
    <Button
      variant="outline"
      size="none"
      onClick={() => set(true)}
      className="mt-6 border-border px-5 py-2.5 font-bold text-accent-foreground hover:bg-tint hover:text-accent-foreground cursor-pointer"
    >
      {tr('Re-subscribe', 'Đăng ký lại')}
    </Button>
  )

  // One heading, one line and one action per state — each list's own words, or the weekly digest's.
  const view: { title: string; body: string; action: ReactNode } =
    state === 'unsubscribed' && messages
      ? {
          title: tr("You're unsubscribed", 'Bạn đã hủy đăng ký'),
          body: tr("You won't get emails about new messages. They still arrive in your {site} inbox.", 'Bạn sẽ không nhận email về tin nhắn mới. Tin nhắn vẫn có trong hộp thư của bạn trên {site}.').replace(/\{site\}/g, SITE_NAME),
          action: resubscribeButton,
        }
    : state === 'resubscribed' && messages
      ? {
          title: tr("You're back in", 'Bạn đã đăng ký lại'),
          body: tr("We'll email you again when a message is waiting for you.", 'Chúng tôi sẽ lại gửi email khi có tin nhắn đang chờ bạn.'),
          action: null,
        }
    // Idle AND saving (Opus, gate): mid-click this list must keep its own words, never fall through to the digest's.
    : (state === 'idle' || state === 'saving') && messages
      ? {
          title: tr('Stop emails about new messages?', 'Ngừng nhận email về tin nhắn mới?'),
          body: tr("You'll stop getting emails about messages on {site}. Messages still arrive in your inbox.", 'Bạn sẽ không còn nhận email về tin nhắn trên {site}. Tin nhắn vẫn có trong hộp thư của bạn.').replace(/\{site\}/g, SITE_NAME),
          action: unsubscribeButton,
        }
    : state === 'unsubscribed' && teacherMatches
      ? {
          title: tr("You're unsubscribed", 'Bạn đã hủy đăng ký'),
          body: tr('You won’t get teaching-job match emails anymore.', 'Bạn sẽ không nhận email gợi ý việc làm giảng dạy nữa.'),
          action: profileLink(tr('Turn them back on in your teacher profile', 'Bật lại trong hồ sơ giáo viên của bạn')),
        }
      : state === 'unsubscribed'
        ? {
            title: tr("You're unsubscribed", 'Bạn đã hủy đăng ký'),
            body: tr("You won't get the weekly {site} digest anymore. Changed your mind?", 'Bạn sẽ không nhận bản tin hằng tuần của {site} nữa. Đổi ý?').replace(/\{site\}/g, SITE_NAME),
            action: resubscribeButton,
          }
        : state === 'resubscribed'
          ? {
              title: tr("You're back in", 'Bạn đã đăng ký lại'),
              body: tr("You'll receive the weekly {site} digest again.", 'Bạn sẽ tiếp tục nhận bản tin hằng tuần của {site}.').replace(/\{site\}/g, SITE_NAME),
              action: null,
            }
          : state === 'retry'
            ? {
                title: tr("That didn't go through", 'Chưa thực hiện được'),
                body: tr('Something went wrong on our side. Your link still works — please try again.', 'Đã có lỗi từ phía chúng tôi. Liên kết của bạn vẫn dùng được — vui lòng thử lại.'),
                action: (
                  <Button variant="cta" size="none" onClick={() => set(lastOptIn)} className="mt-6 w-full py-2.5 cursor-pointer">
                    {tr('Try again', 'Thử lại')}
                  </Button>
                ),
              }
          : state === 'error' && messages
            ? {
                // 2026-11-07 audit: the three dead-link states name the task that failed (was "That link didn't work").
                title: tr("That unsubscribe link didn't work", 'Liên kết hủy đăng ký không hoạt động'),
                body: tr('The unsubscribe link is invalid or expired, so nothing has changed. Use the link in the latest message email from {site}.', 'Liên kết hủy đăng ký không hợp lệ hoặc đã hết hạn, nên chưa có gì thay đổi. Hãy dùng liên kết trong email thông báo tin nhắn mới nhất từ {site}.').replace(/\{site\}/g, SITE_NAME),
                action: null,
              }
          : state === 'error' && teacherMatches
            ? {
                title: tr("That unsubscribe link didn't work", 'Liên kết hủy đăng ký không hoạt động'),
                body: tr('The unsubscribe link is invalid or expired, so nothing has changed. You can turn teaching-job match emails off in your teacher profile.', 'Liên kết hủy đăng ký không hợp lệ hoặc đã hết hạn, nên chưa có gì thay đổi. Bạn có thể tắt email gợi ý việc làm giảng dạy trong hồ sơ giáo viên của mình.'),
                action: recoveryButton('/teachers/edit', tr('Open my teacher profile', 'Mở hồ sơ giáo viên của tôi')),
              }
            : state === 'error'
              ? {
                  title: tr("That unsubscribe link didn't work", 'Liên kết hủy đăng ký không hoạt động'),
                  // 2026-11-06 audit: what a reader most needs from a dead link: nothing was changed, and the settings ahead need a
                  // sign-in (the link below is a dashboard route). Worded to stay true for a reader who is already signed in.
                  // A fresh link needs no sign-in: every digest is sent with a working one, and the tokens do not expire
                  // (unsubscribe-token.ts), so the line names that route first.
                  body: tr('The unsubscribe link is invalid or expired, so nothing has changed. Use the link in your latest weekly {site} digest, or turn the digest off in your account settings (sign-in required).', 'Liên kết hủy đăng ký không hợp lệ hoặc đã hết hạn, nên chưa có gì thay đổi. Hãy dùng liên kết trong bản tin hằng tuần mới nhất của {site}, hoặc tắt bản tin trong cài đặt tài khoản (cần đăng nhập).').replace(/\{site\}/g, SITE_NAME),
                  // The way forward this line names (2026-11-06 audit): it was a dead end, worst on the no-token landing. The digest
                  // switch is Settings › Notifications; a signed-out reader goes through sign-in first.
                  // The button names the sign-in it leads through when nobody is signed in (UI climb 2026-11-09: judges read
                  // "Open email settings" as a door that opens). While the session is still unknown it keeps the neutral name.
                  action: recoveryButton('/dashboard/settings?tab=notifications', !authLoading && !user
                    ? tr('Sign in to email settings', 'Đăng nhập để mở cài đặt email')
                    : tr('Open email settings', 'Mở cài đặt email')),
                }
              : teacherMatches
                ? {
                    title: tr('Stop teaching-job match emails?', 'Ngừng nhận email gợi ý việc làm giảng dạy?'),
                    body: tr('You will stop getting emails that suggest teaching jobs for your teacher profile. Nothing else in your profile changes.', 'Bạn sẽ không còn nhận email gợi ý việc làm giảng dạy cho hồ sơ giáo viên của mình. Những phần khác trong hồ sơ không thay đổi.'),
                    action: unsubscribeButton,
                  }
                : {
                    title: tr('Unsubscribe from the weekly digest?', 'Hủy đăng ký bản tin hằng tuần?'),
                    // What the digest holds since 2026-10-15 (src/lib/digest.ts): the newest apartments and teachers.
                    body: tr('Stop the weekly email with the newest apartments and teachers on {site}.', 'Ngừng nhận email hằng tuần về căn hộ và giáo viên mới trên {site}.').replace(/\{site\}/g, SITE_NAME),
                    action: unsubscribeButton,
                  }

  return (
    // Flat canon: one canvas, no floating card — the composition centers itself and the
    // tint circle anchors the state; separation below comes from a hairline, not a box.
    // <main id="main">: the skip link ("Skip to main content") targets #main on every page — here it went nowhere.
    <main id="main" tabIndex={-1} className="flex min-h-page items-center justify-center px-4 py-12">
      <div className="w-full max-w-md text-center">
        <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-full bg-tint">
          {state === 'unsubscribed' ? <Check className="h-6 w-6 text-accent-foreground" /> : <Mail className="h-6 w-6 text-accent-foreground" />}
        </div>

        {/* ONE heading for every state, on the type ramp (.h-title — docs/design-language.md §1). */}
        <h1 className="h-title mt-4 text-foreground">{view.title}</h1>
        {/* 2026-11-06 audit: the line that says what happened, in readable body ink rather than tertiary grey. */}
        <p className="mt-2 text-sm text-body">{view.body}</p>
        {view.action}

        {/* Same quiet exit as /signin: hairline seam + arrow icon + the shared string. */}
        <div className="mt-8 border-t border-border/60 pt-4">
          <LocalizedLink href="/" className="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-accent-foreground">
            <ArrowLeft className="h-3.5 w-3.5" aria-hidden /> {tr('Back to {site}', 'Về trang chủ').replace(/\{site\}/g, SITE_NAME)}
          </LocalizedLink>
        </div>
      </div>
    </main>
  )
}
