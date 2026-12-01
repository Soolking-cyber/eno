'use client'

import { useState } from 'react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { EmptyState } from '@/components/ui/empty-state'
import { Field, FieldControl, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { PageHeader } from '@/components/ui/page-header'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { SignInPrompt } from '@/components/marketplace/account-actions'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { orderPagePath } from '@/lib/checkout/eligibility'
import type { BuyNowItem } from '@/lib/checkout/order'

/**
 * The checkout (owner 2026-12-01: "users can click buy now button and checkout immediately via vietqr"). One card: the item
 * and what happens (eno buys it from the store for you, free delivery, the store's warranty), then the three things delivery
 * needs. Signed in only (order.ts: an order belongs to one account). POST /api/buy/orders → the order page with the VietQR.
 */
export function BuyClient({ listingId, item, source }: { listingId: string; item: BuyNowItem | null; source: 'web' | 'mcp' }) {
  const { tr, lang } = useLanguage()
  const { user, loading } = useAuth()
  const router = useRouter()
  const [name, setName] = useState('')
  const [phone, setPhone] = useState('')
  const [address, setAddress] = useState('')
  const [note, setNote] = useState('')
  const [tried, setTried] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [price, setPrice] = useState(item?.amount_vnd ?? 0)
  const ml = moneyLocale(lang)

  const shell = (body: React.ReactNode) => (
    <div className="flex min-h-page flex-col">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 pb-12 pt-6 sm:px-6 lg:px-8">
        <PageHeader title={tr('Checkout', 'Thanh toán')} />
        {body}
      </main>
      <Footer compact />
    </div>
  )

  if (!item) {
    return shell(
      <EmptyState
        title={tr('This item can’t be bought here now.', 'Hiện không thể mua sản phẩm này tại đây.')}
        action={<Button variant="outline" asChild><Link href={`/listings/${encodeURIComponent(listingId)}`}>{tr('Back to the listing', 'Quay lại tin đăng')}</Link></Button>}
      />,
    )
  }

  const nameOk = name.trim().length >= 2
  const phoneOk = /^(\+?84|0)\d{9,10}$/.test(phone.replace(/[\s.-]/g, ''))
  const addressOk = address.trim().length >= 8
  const submit = async (e: React.FormEvent) => {
    e.preventDefault()
    setTried(true)
    if (!nameOk || !phoneOk || !addressOk) return
    setBusy(true); setError('')
    try {
      const res = await fetch('/api/buy/orders', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ listingId: item.listing_id, expectedVnd: price, buyer: { name, phone, address, note: note || undefined }, source, lang: lang === 'vi' ? 'vi' : 'en' }),
      })
      const d = (await res.json().catch(() => null)) as { order?: { id: string }; error?: string; amount_vnd?: number } | null
      if (res.ok && d?.order) { router.push(orderPagePath(d.order.id)); return }
      if (d?.error === 'price_changed' && d.amount_vnd) {
        setPrice(d.amount_vnd)
        setError(tr('The price changed to {p}. Check it, then place the order.', 'Giá đã đổi thành {p}. Kiểm tra lại rồi đặt hàng.').replace('{p}', formatMoneyFull(d.amount_vnd, '₫', ml)))
      } else setError(buyErrorText(tr, d?.error))
    } catch {
      setError(buyErrorText(tr, undefined))
    } finally {
      setBusy(false)
    }
  }

  return shell(
    <Card className="grid gap-6 p-4 lg:grid-cols-2 lg:gap-8 lg:p-6">
      <div className="space-y-2">
        <p className="text-t-card font-semibold">{item.title}</p>
        <p className="text-t-price font-bold tabular-nums">{formatMoneyFull(price, '₫', ml)}</p>
        <p className="text-t-meta text-muted-foreground">
          {tr('Sold by {store}. eno buys it from the store for you once your bank transfer arrives. Free delivery in Vietnam.', 'Bán bởi {store}. eno mua hàng từ cửa hàng cho bạn khi nhận được chuyển khoản. Miễn phí giao hàng trong Việt Nam.').replace('{store}', item.store)}
        </p>
        {item.return_policy_url && (
          <p className="text-t-meta">
            <a className="text-accent-foreground underline" href={item.return_policy_url} target="_blank" rel="noopener noreferrer">{tr('Store warranty and returns', 'Bảo hành và đổi trả của cửa hàng')}</a>
          </p>
        )}
      </div>
      {loading ? <div className="h-60 animate-pulse rounded-2xl bg-muted" />
        : !user ? <EmptyState title={tr('Sign in to buy.', 'Đăng nhập để mua.')} action={<SignInPrompt />} />
        : (
          <form className="space-y-4" onSubmit={(e) => { void submit(e) }} noValidate>
            <Field invalid={tried && !nameOk}>
              <FieldLabel>{tr('Full name', 'Họ và tên')}</FieldLabel>
              <FieldControl render={<Input autoComplete="name" maxLength={80} />} value={name} onChange={(e) => setName(e.target.value)} />
              <FieldError>{tr('Enter your name.', 'Nhập tên của bạn.')}</FieldError>
            </Field>
            <Field invalid={tried && !phoneOk}>
              <FieldLabel>{tr('Phone', 'Số điện thoại')}</FieldLabel>
              <FieldControl render={<Input type="tel" inputMode="tel" autoComplete="tel" maxLength={20} placeholder="09…" />} value={phone} onChange={(e) => setPhone(e.target.value)} />
              <FieldError>{tr('Enter a Vietnamese phone number.', 'Nhập số điện thoại Việt Nam.')}</FieldError>
            </Field>
            <Field invalid={tried && !addressOk}>
              <FieldLabel>{tr('Delivery address', 'Địa chỉ giao hàng')}</FieldLabel>
              <FieldControl render={<Input autoComplete="street-address" maxLength={300} />} value={address} onChange={(e) => setAddress(e.target.value)} />
              <FieldError>{tr('Enter the full address.', 'Nhập địa chỉ đầy đủ.')}</FieldError>
            </Field>
            <Field>
              <FieldLabel>{tr('Note (optional)', 'Ghi chú (không bắt buộc)')}</FieldLabel>
              <FieldControl render={<Input maxLength={300} />} value={note} onChange={(e) => setNote(e.target.value)} />
            </Field>
            {error && <p role="alert" className="text-t-meta text-destructive">{error}</p>}
            <Button type="submit" variant="cta" className="w-full" loading={busy} disabled={busy}>
              {tr('Place order · pay by bank transfer', 'Đặt hàng · chuyển khoản')}
            </Button>
          </form>
        )}
    </Card>,
  )
}

export function buyErrorText(tr: (en: string, vi: string) => string, code?: string): string {
  switch (code) {
    case 'not_buyable': return tr('This item can’t be bought here now.', 'Hiện không thể mua sản phẩm này tại đây.')
    case 'bad_phone': return tr('Enter a Vietnamese phone number.', 'Nhập số điện thoại Việt Nam.')
    case 'too_many_open': return tr('You have unpaid orders. Pay or cancel one first.', 'Bạn có đơn chưa thanh toán. Hãy thanh toán hoặc huỷ trước.')
    case 'rate_limited': return tr('Too many orders today. Try again tomorrow.', 'Quá nhiều đơn hôm nay. Hãy thử lại vào ngày mai.')
    case 'bank_unavailable': return tr('Buying here is paused. Try again later.', 'Tạm dừng mua hàng tại đây. Hãy thử lại sau.')
    case 'order_closed': return tr('This order is closed.', 'Đơn này đã đóng.')
    default: return tr('Something went wrong. Try again.', 'Đã có lỗi. Hãy thử lại.')
  }
}
