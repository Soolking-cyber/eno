'use client'

import { useEffect, useRef, useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { ArrowRight, Check, Store } from '@/components/ui/icons'
import { normaliseWebsite, parseContact } from '@/lib/business-intake'
import { COMPANY } from '@/lib/site-legal'

/**
 * The hero's ask bar (the owner's "ora.ai style search bar"): a shop's website and an email or Vietnamese phone number, then
 * one button. Staff import the products by hand (POST /api/business-intake → Admin › Insights › Feedback). The same rules as
 * the server (src/lib/business-intake.ts), so a field the form accepts is one the server saves.
 * Consent is an explicit tick with its purpose stated beside it (Decree 13/2023), linking eno.vn's privacy page.
 * The hidden `company_url` field is a honeypot; `ms` is how long the form was open — both answered by the server as a
 * success and saved nowhere when they say "bot".
 */
const SUPPORT_EMAIL = COMPANY.email
const HONEYPOT_LABEL = 'Leave this field empty' // never shown. No autofill type matches its name or label (a "company" one did)

export function IntakeForm({ privacyHref, id = 'start' }: { privacyHref: string; id?: string }) {
  const { tr, lang } = useLanguage()
  const [website, setWebsite] = useState('')
  const [contact, setContact] = useState('')
  const [consent, setConsent] = useState(false)
  const [hp, setHp] = useState('')
  const [state, setState] = useState<'idle' | 'sending' | 'done' | 'error' | 'limited' | 'fast' | 'busy'>('idle')
  const [problem, setProblem] = useState<'website' | 'contact' | 'consent' | null>(null)
  const opened = useRef(0)
  useEffect(() => { opened.current = Date.now() }, [])

  async function submit(e: React.FormEvent) {
    e.preventDefault()
    if (state === 'sending') return
    const bad = !normaliseWebsite(website) ? 'website' : !parseContact(contact) ? 'contact' : !consent ? 'consent' : null
    setProblem(bad)
    if (bad) return
    setState('sending')
    try {
      const res = await fetch('/api/business-intake', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ website, contact, consent, lang, hp, ms: Date.now() - opened.current }),
      })
      if (!res.ok) {
        const j = (await res.json().catch(() => ({}))) as { error?: string }
        if (res.status === 429) { setState(j.error === 'busy' ? 'busy' : 'limited'); return }
        if (j.error === 'website' || j.error === 'contact' || j.error === 'consent') { setProblem(j.error); setState('idle'); return }
        if (j.error === 'too_fast') { setState('fast'); return }
        setState('error')
        return
      }
      setState('done')
    } catch {
      setState('error')
    }
  }

  if (state === 'done') {
    return (
      <div id={id} role="status" className="mx-auto flex max-w-2xl items-start gap-3 rounded-2xl border border-border bg-card p-5 text-left shadow-sm">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-brand text-primary-foreground"><Check className="size-5" /></span>
        <div>
          <p className="text-t-h3 text-ink">{tr('Thanks. Your shop is in our import queue.', 'Cảm ơn bạn. Cửa hàng của bạn đã vào hàng chờ nhập sản phẩm.')}</p>
          <p className="mt-1 text-sm text-body">{tr('We will contact you to import your products and show you how to edit them.', 'Chúng tôi sẽ liên hệ để nhập sản phẩm và hướng dẫn bạn cách chỉnh sửa.')}</p>
        </div>
      </div>
    )
  }

  const err = (which: typeof problem, text: string) => (problem === which ? <p id={`${id}-${which}-err`} className="mt-1.5 text-t-meta text-destructive">{text}</p> : null)
  return (
    <form id={id} onSubmit={submit} noValidate className="@container mx-auto w-full max-w-3xl text-left" aria-label={tr('Add your shop to eno', 'Thêm cửa hàng của bạn vào eno')}>
      <div className="rounded-2xl border border-line-strong bg-card p-2 shadow-lg shadow-brand/10 focus-within:border-brand">
        <div className="flex flex-col gap-2 @lg:flex-row @lg:flex-wrap @lg:items-center @3xl:flex-nowrap">
          <label className="flex min-w-0 items-center gap-2 rounded-xl px-3 py-2.5 @lg:flex-[1.4] @lg:py-1.5">
            <Store className="size-5 shrink-0 text-ink-4" aria-hidden />
            <span className="sr-only">{tr('Your website, Facebook page or online shop link', 'Website, trang Facebook hoặc link gian hàng của bạn')}</span>
            <Input
              variant="unstyled"
              value={website}
              onChange={(e) => setWebsite(e.target.value)}
              inputMode="url"
              autoComplete="url"
              placeholder={tr('Website or Facebook page', 'Website hoặc trang Facebook')}
              aria-invalid={problem === 'website' || undefined}
              aria-describedby={problem === 'website' ? `${id}-website-err` : undefined}
              className="min-w-0 flex-1 text-base"
            />
          </label>
          <span aria-hidden className="hidden h-7 w-px bg-border @lg:block" />
          <label className="flex min-w-0 items-center gap-2 rounded-xl px-3 py-2.5 @lg:flex-1 @lg:py-1.5">
            <span className="sr-only">{tr('Email or phone number (Zalo)', 'Email hoặc số điện thoại (Zalo)')}</span>
            <Input
              variant="unstyled"
              value={contact}
              onChange={(e) => setContact(e.target.value)}
              autoComplete="email"
              placeholder={tr('Email or phone (Zalo)', 'Email hoặc số điện thoại (Zalo)')}
              aria-invalid={problem === 'contact' || undefined}
              aria-describedby={problem === 'contact' ? `${id}-contact-err` : undefined}
              className="min-w-0 flex-1 text-base"
            />
          </label>
          <Button type="submit" variant="cta" size="lg" disabled={state === 'sending'} className="w-full @lg:basis-full @3xl:w-auto @3xl:basis-auto">
            {state === 'sending' ? tr('Sending…', 'Đang gửi…') : tr('Import my products', 'Nhập sản phẩm của tôi')}
            <ArrowRight className="size-4" aria-hidden />
          </Button>
        </div>
        {/* A field no person sees or fills: a bot that fills every field is answered and dropped. */}
        <div aria-hidden className="absolute -left-[9999px] h-px w-px overflow-hidden">
          <label>{HONEYPOT_LABEL}<Input variant="unstyled" tabIndex={-1} autoComplete="off" value={hp} onChange={(e) => setHp(e.target.value)} name="eno_hp" /></label>
        </div>
      </div>
      {err('website', tr('Enter your shop’s website or page address, for example shop.vn or facebook.com/yourshop.', 'Nhập địa chỉ website hoặc trang của cửa hàng, ví dụ shop.vn hoặc facebook.com/cuahang.'))}
      {err('contact', tr('Enter an email address or a Vietnamese phone number.', 'Nhập email hoặc số điện thoại Việt Nam.'))}
      <label className="mt-3 flex cursor-pointer items-start gap-2.5 px-1">
        <Checkbox checked={consent} onChange={setConsent} aria-describedby={problem === 'consent' ? `${id}-consent-err` : undefined} className="mt-0.5" />
        <span className="text-t-meta text-body">
          {tr('eno may contact me about importing my products, using the details above.', 'eno được liên hệ với tôi về việc nhập sản phẩm, qua thông tin ở trên.')}{' '}
          <a href={privacyHref} className="font-bold text-ink underline underline-offset-2">{tr('Privacy', 'Quyền riêng tư')}</a>
        </span>
      </label>
      {err('consent', tr('Tick the box so we may contact you.', 'Hãy đánh dấu ô để chúng tôi được liên hệ với bạn.'))}
      {state === 'limited' ? <p role="alert" className="mt-2 text-t-meta text-destructive">{tr('Too many tries from this connection. Please try again in an hour.', 'Quá nhiều lần gửi từ kết nối này. Vui lòng thử lại sau một giờ.')}</p> : null}
      {state === 'fast' ? <p role="alert" className="mt-2 text-t-meta text-destructive">{tr('That was quicker than we expected. Please check your details and send again.', 'Bạn gửi nhanh hơn chúng tôi nghĩ. Vui lòng kiểm tra thông tin và gửi lại.')}</p> : null}
      {state === 'busy' ? <p role="alert" className="mt-2 text-t-meta text-destructive">{tr('We’ve had a lot of requests today. Please try again tomorrow, or email', 'Hôm nay chúng tôi nhận rất nhiều yêu cầu. Vui lòng thử lại vào ngày mai, hoặc gửi email tới')} <a href={`mailto:${SUPPORT_EMAIL}`} className="font-bold underline">{SUPPORT_EMAIL}</a></p> : null}
      {state === 'error' ? <p role="alert" className="mt-2 text-t-meta text-destructive">{tr('That did not go through. Please try again.', 'Chưa gửi được. Vui lòng thử lại.')}</p> : null}
    </form>
  )
}
