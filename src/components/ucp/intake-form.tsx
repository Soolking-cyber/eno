'use client'

import { useEffect, useRef, useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ArrowRight, Check, Link2, X } from '@/components/ui/icons'
import { normaliseWebsite, parseContact } from '@/lib/business-intake'
import { COMPANY } from '@/lib/site-legal'

/**
 * The ask bar, ora.ai's way (owner, 2026-12-09: "simple 1 action field where they write their website … next it asks for email
 * or number same field no complexion then send"): ONE field and ONE button, twice — first the shop's website, then an email or
 * Vietnamese phone number in the same field. Staff import the products by hand (POST /api/business-intake → Admin › Insights ›
 * Feedback). The same rules as the server (src/lib/business-intake.ts), so a value the form accepts is one the server saves.
 * Consent (Decree 13/2023) is the second button itself: it reads "Agree and send", with what is agreed to and the privacy link
 * right under the field at that moment — an affirmative act with its purpose stated, in place of a separate tick box.
 * The hidden `eno_hp` field is a honeypot; `ms` is how long the form was open — both answered by the server as a success and
 * saved nowhere when they say "bot".
 */
const SUPPORT_EMAIL = COMPANY.email

type Step = 'site' | 'contact'
type State = 'idle' | 'sending' | 'done' | 'error' | 'limited' | 'fast' | 'busy'

export function IntakeForm({ privacyHref, id = 'start' }: { privacyHref: string; id?: string }) {
  const { tr, lang } = useLanguage()
  const [step, setStep] = useState<Step>('site')
  const [website, setWebsite] = useState('')
  const [contact, setContact] = useState('')
  const [hp, setHp] = useState('')
  const [state, setState] = useState<State>('idle')
  const [problem, setProblem] = useState<'website' | 'contact' | null>(null)
  const opened = useRef(0)
  const moved = useRef(false)
  useEffect(() => { opened.current = Date.now() }, [])
  // Focus follows the step only after the visitor moved it (never on load: the hero must not steal focus or scroll).
  const fieldId = `${id}-field`
  useEffect(() => { if (moved.current) document.getElementById(fieldId)?.focus() }, [step, fieldId])

  const host = (() => { const w = normaliseWebsite(website); try { return w ? new URL(w).host.replace(/^www\./, '') : website } catch { return website } })()

  function back() {
    if (state === 'sending') return
    moved.current = true
    setProblem(null)
    setState('idle') // a message about the send must not stay under the website step
    setStep('site')
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault()
    if (state === 'sending') return
    if (step === 'site') {
      if (!normaliseWebsite(website)) { setProblem('website'); return }
      setProblem(null)
      moved.current = true
      setStep('contact')
      return
    }
    if (!parseContact(contact)) { setProblem('contact'); return }
    setProblem(null)
    setState('sending')
    try {
      const res = await fetch('/api/business-intake', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        // consent: the visitor pressed "Agree and send" with the purpose and privacy link shown under the field.
        body: JSON.stringify({ website, contact, consent: true, lang, hp, ms: Date.now() - opened.current }),
      })
      if (!res.ok) {
        const j = (await res.json().catch(() => ({}))) as { error?: string }
        if (res.status === 429) { setState(j.error === 'busy' ? 'busy' : 'limited'); return }
        if (j.error === 'website') { setProblem('website'); setStep('site'); setState('idle'); return }
        if (j.error === 'contact') { setProblem('contact'); setState('idle'); return }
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
      <div id={id} role="status" className="mx-auto flex w-full max-w-2xl items-center gap-3 rounded-2xl border border-border bg-card p-4 text-left shadow-sm">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-brand text-primary-foreground"><Check className="size-5" /></span>
        <div>
          <p className="text-t-h3 text-ink">{tr('Thanks. Your shop is in our import queue.', 'Cảm ơn bạn. Cửa hàng của bạn đã vào hàng chờ nhập sản phẩm.')}</p>
          <p className="mt-0.5 text-base text-body">{tr('We will contact you to import your products and show you how to edit them.', 'Chúng tôi sẽ liên hệ để nhập sản phẩm và hướng dẫn bạn cách chỉnh sửa.')}</p>
        </div>
      </div>
    )
  }

  const onSite = step === 'site'
  const errId = `${id}-err`
  return (
    <form id={id} onSubmit={submit} noValidate className="mx-auto w-full max-w-2xl text-left" aria-label={tr('Add your shop to eno', 'Thêm cửa hàng của bạn vào eno')}>
      <div className="ucp-ask flex flex-wrap items-center gap-2 p-2 sm:flex-nowrap">
        {onSite ? null : (
          <span className="ml-1 flex max-w-[40%] shrink-0 items-center gap-1 rounded-full bg-tint py-1 pr-1 pl-3 text-sm text-ink">
            <span className="truncate">{host}</span>
            <Button type="button" variant="ghost" size="icon-xs" onClick={back} disabled={state === 'sending'} aria-label={tr('Change the website', 'Đổi website')} className="size-11 rounded-full"><X aria-hidden /></Button>
          </span>
        )}
        <label className="flex min-w-0 flex-1 basis-40 items-center">
          {onSite && <Link2 className="ml-2 size-5 shrink-0 text-brand" aria-hidden />}
          <span className="sr-only">{onSite ? tr('Your shop’s website, Facebook page or online shop link', 'Website, trang Facebook hoặc link gian hàng của bạn') : tr('Email or phone number (Zalo)', 'Email hoặc số điện thoại (Zalo)')}</span>
          <Input
            id={fieldId}
            key={step}
            variant="unstyled"
            value={onSite ? website : contact}
            onChange={(e) => (onSite ? setWebsite(e.target.value) : setContact(e.target.value))}
            // Most contacts are a Zalo phone number: the contact step keeps the default keyboard, not an email one.
            inputMode={onSite ? 'url' : undefined}
            autoCapitalize="none"
            spellCheck={false}
            autoComplete={onSite ? 'url' : 'email'}
            enterKeyHint={onSite ? 'next' : 'send'}
            placeholder={onSite ? tr('yourshop.vn', 'cuahangcuaban.vn') : tr('Email or phone (Zalo)', 'Email hoặc số điện thoại (Zalo)')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={problem ? errId : undefined}
            className="h-12 w-full min-w-0 px-2 text-base"
          />
        </label>
        <Button type="submit" variant="cta" disabled={state === 'sending'} className="ucp-btn shrink-0 max-sm:w-full">
          {onSite ? tr('Add my shop', 'Thêm cửa hàng') : state === 'sending' ? tr('Sending…', 'Đang gửi…') : tr('Agree and send', 'Đồng ý và gửi')}
          {onSite ? <ArrowRight className="size-4" aria-hidden /> : null}
        </Button>
        {/* A field no person sees or fills: a bot that fills every field is answered and dropped. */}
        <div aria-hidden className="absolute -left-[9999px] h-px w-px overflow-hidden">
          {/* Never shown, but in the page's language like every word on it (review 12-10: the English label sat in the Vietnamese page).
              No autofill type matches its name or label (a "company" one did). */}
          <label>{tr('Leave this field empty', 'Để trống ô này')}<Input variant="unstyled" tabIndex={-1} autoComplete="off" value={hp} onChange={(e) => setHp(e.target.value)} name="eno_hp" /></label>
        </div>
      </div>
      <div className="mt-2 min-h-5 px-2 text-center text-base text-body" aria-live="polite">
        {problem === 'website' ? <p id={errId} className="text-destructive">{tr('Enter your shop’s website or page, for example shop.vn or facebook.com/yourshop.', 'Nhập website hoặc trang của cửa hàng, ví dụ shop.vn hoặc facebook.com/cuahang.')}</p> : null}
        {problem === 'contact' ? <p id={errId} className="text-destructive">{tr('Enter an email address or a Vietnamese phone number.', 'Nhập email hoặc số điện thoại Việt Nam.')}</p> : null}
        {state === 'limited' ? <p role="alert" className="text-destructive">{tr('Too many tries from this connection. Please try again in an hour.', 'Quá nhiều lần gửi từ kết nối này. Vui lòng thử lại sau một giờ.')}</p> : null}
        {state === 'fast' ? <p role="alert" className="text-destructive">{tr('That was quicker than we expected. Please check your details and send again.', 'Bạn gửi nhanh hơn chúng tôi nghĩ. Vui lòng kiểm tra thông tin và gửi lại.')}</p> : null}
        {state === 'busy' ? <p role="alert" className="text-destructive">{tr('We’ve had a lot of requests today. Please try again tomorrow, or email', 'Hôm nay chúng tôi nhận rất nhiều yêu cầu. Vui lòng thử lại vào ngày mai, hoặc gửi email tới')} <a href={`mailto:${SUPPORT_EMAIL}`} className="font-bold underline">{SUPPORT_EMAIL}</a></p> : null}
        {state === 'error' ? <p role="alert" className="text-destructive">{tr('That did not go through. Please try again.', 'Chưa gửi được. Vui lòng thử lại.')}</p> : null}
        {/* On the contact step the consent text is ALWAYS shown, under any error: the button records consent, so what it agrees
            to must be on screen every time it is pressed (gate review 12-09). */}
        {!onSite ? (
          <p>
            {tr('By sending, you agree that eno may contact you about importing your products, using these details.', 'Khi gửi, bạn đồng ý để eno liên hệ với bạn về việc nhập sản phẩm, qua thông tin này.')}{' '}
            <a href={privacyHref} className="inline-flex min-h-11 items-center font-bold text-ink underline underline-offset-2">{tr('Privacy', 'Quyền riêng tư')}</a>
          </p>
        ) : null}
      </div>
    </form>
  )
}
