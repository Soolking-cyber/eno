'use client'

import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { EmptyState } from '@/components/ui/empty-state'
import { IconButton } from '@/components/ui/icon-button'
import { Copy } from '@/components/ui/icons'
import { PageHeader } from '@/components/ui/page-header'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { SignInPrompt } from '@/components/marketplace/account-actions'
import { QrFigure } from '@/components/marketplace/qr-figure'
import { copyText } from '@/lib/copy-text'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'
import type { OrderView } from '@/lib/checkout/order'
import { buyErrorText } from '../../buy/[id]/buy-client'

class OrderFetchError extends Error {
  constructor(public status: number) { super(`order ${status}`) }
}

/**
 * A buyer's order: while it waits, the VietQR for the exact amount, the details to type in from another phone, "I've paid"
 * (tells eno's admins to look now; it starts nothing) and Cancel (only before "I've paid"). After that, one line saying where
 * the order is. Read fresh on every visit (never a remembered QR for an order paid or cancelled since).
 */
export function OrderClient({ id }: { id: string }) {
  const { tr, lang } = useLanguage()
  const { user, loading } = useAuth()
  const qc = useQueryClient()
  const [busy, setBusy] = useState<'paid' | 'cancel' | null>(null)
  const [confirmCancel, setConfirmCancel] = useState(false)
  const key = ['buy-order', id, user?.id ?? null]
  const { data: order, error, isLoading } = useQuery({
    queryKey: key,
    enabled: !!user,
    queryFn: async (): Promise<OrderView> => {
      const res = await fetch(`/api/buy/orders/${encodeURIComponent(id)}`, { cache: 'no-store' })
      if (!res.ok) throw new OrderFetchError(res.status)
      return ((await res.json()) as { order: OrderView }).order
    },
    retry: (n, e) => !(e instanceof OrderFetchError && (e.status === 401 || e.status === 404)) && n < 2,
    // While it waits, look again now and then: an admin's Mark paid takes the QR away.
    refetchInterval: (q) => (q.state.data?.status === 'awaiting_transfer' ? 60_000 : false),
    staleTime: 0,
    gcTime: 0,
  })
  const ml = moneyLocale(lang)

  const shell = (body: React.ReactNode) => (
    <div className="flex min-h-page flex-col">
      <Header />
      <main id="main" tabIndex={-1} className="mx-auto w-full max-w-7xl flex-1 px-3 pb-12 pt-6 sm:px-6 lg:px-8">
        <PageHeader title={order ? `${tr('Order', 'Đơn hàng')} ${order.reference}` : tr('Your order', 'Đơn hàng của bạn')} />
        {body}
      </main>
      <Footer compact />
    </div>
  )

  if (loading || (user && isLoading)) return shell(<div className="h-60 animate-pulse rounded-2xl bg-muted" />)
  if (!user) return shell(<EmptyState title={tr('Sign in to see your order.', 'Đăng nhập để xem đơn hàng.')} action={<SignInPrompt />} />)
  if (!order) {
    const status = error instanceof OrderFetchError ? error.status : null
    return shell(<EmptyState title={status === 404 ? tr('Order not found.', 'Không tìm thấy đơn hàng.') : buyErrorText(tr, undefined)} />)
  }

  const act = async (what: 'paid' | 'cancel') => {
    setBusy(what); setConfirmCancel(false)
    try {
      const res = await fetch(`/api/buy/orders/${encodeURIComponent(order.id)}/${what}`, { method: 'POST' })
      const d = (await res.json().catch(() => null)) as { order?: OrderView; error?: string } | null
      if (res.ok && d?.order) qc.setQueryData(key, d.order)
      else { toast.error(buyErrorText(tr, d?.error)); void qc.invalidateQueries({ queryKey: key }) }
    } catch {
      toast.error(buyErrorText(tr, undefined))
    } finally {
      setBusy(null)
    }
  }
  const amount = formatMoneyFull(order.amount_vnd, '₫', ml)

  return shell(
    <Card className="grid gap-6 p-4 lg:grid-cols-2 lg:gap-8 lg:p-6">
      <div className="space-y-2">
        <p className="text-t-card font-semibold">{order.title}</p>
        <p className="text-t-price font-bold tabular-nums">{amount}</p>
        <p className="text-t-meta font-semibold">{statusText(tr, order)}</p>
        <p className="text-t-meta text-muted-foreground">
          {order.delivery.name} · {order.delivery.phone}<br />{order.delivery.address}
        </p>
        {order.return_policy_url && (
          <p className="text-t-meta">
            <a className="text-accent-foreground underline" href={order.return_policy_url} target="_blank" rel="noopener noreferrer">{tr('Store warranty and returns', 'Bảo hành và đổi trả của cửa hàng')}</a>
          </p>
        )}
      </div>
      {order.status === 'awaiting_transfer' && order.pay ? (
        <div className="min-w-0 space-y-4">
          {order.pay.qr_svg && <QrFigure svg={order.pay.qr_svg} en="VietQR code to pay {amount}" vi="Mã VietQR để thanh toán {amount}" values={{ amount }} className="mx-auto w-fit rounded-2xl bg-white p-2" />}
          <dl className="space-y-1 rounded-2xl bg-tint p-3 text-t-meta">
            <Detail label={tr('Bank', 'Ngân hàng')} value={order.pay.bank} />
            <Detail label={tr('Account name', 'Tên tài khoản')} value={order.pay.account_name} />
            <Detail label={tr('Account number', 'Số tài khoản')} value={order.pay.account_number} mono />
            <Detail label={tr('Amount', 'Số tiền')} value={String(order.amount_vnd)} mono />
            <Detail label={tr('Transfer note (keep as is)', 'Nội dung (giữ nguyên)')} value={order.pay.reference} mono />
          </dl>
          {order.payer_paid_at ? (
            <p role="status" className="text-t-meta font-semibold text-success">
              {tr('Thanks. We’ll check the transfer and call you, usually within a few hours.', 'Cảm ơn bạn. Chúng tôi sẽ kiểm tra chuyển khoản và gọi cho bạn, thường trong vài giờ.')}
            </p>
          ) : (
            <>
              <Button type="button" variant="cta" className="w-full" loading={busy === 'paid'} disabled={!!busy} onClick={() => { void act('paid') }}>{tr('I’ve paid', 'Tôi đã chuyển khoản')}</Button>
              <p className="text-t-meta text-muted-foreground">
                {tr('Pay from an account in your own name within 48 hours. Only pay for an order you placed yourself.', 'Chuyển từ tài khoản đứng tên bạn trong 48 giờ. Chỉ thanh toán đơn do chính bạn đặt.')}
              </p>
              {confirmCancel ? (
                <div className="flex gap-2">
                  <Button type="button" variant="outline" size="sm" loading={busy === 'cancel'} disabled={!!busy} onClick={() => { void act('cancel') }}>{tr('Yes, cancel the order', 'Có, huỷ đơn')}</Button>
                  <Button type="button" variant="ghost" size="sm" disabled={!!busy} onClick={() => setConfirmCancel(false)}>{tr('Keep it', 'Giữ đơn')}</Button>
                </div>
              ) : (
                <Button type="button" variant="ghost" size="sm" disabled={!!busy} onClick={() => setConfirmCancel(true)}>{tr('Cancel order', 'Huỷ đơn')}</Button>
              )}
            </>
          )}
        </div>
      ) : order.status === 'expired' ? (
        <div className="min-w-0 space-y-2">
          {/* A transfer made in time but reported late (gate 2026-12-01): the admins still match it. */}
          {order.payer_paid_at ? (
            <p role="status" className="text-t-meta font-semibold text-success">
              {tr('Thanks. We’ll check the transfer and call you, usually within a few hours.', 'Cảm ơn bạn. Chúng tôi sẽ kiểm tra chuyển khoản và gọi cho bạn, thường trong vài giờ.')}
            </p>
          ) : (
            <Button type="button" variant="outline" size="sm" loading={busy === 'paid'} disabled={!!busy} onClick={() => { void act('paid') }}>{tr('Already paid? Tell us', 'Đã chuyển khoản? Báo cho chúng tôi')}</Button>
          )}
        </div>
      ) : null}
    </Card>,
  )
}

function statusText(tr: (en: string, vi: string) => string, o: OrderView): string {
  switch (o.status) {
    case 'awaiting_transfer': return tr('Waiting for your bank transfer.', 'Đang chờ chuyển khoản của bạn.')
    case 'expired': return o.payer_paid_at
      ? tr('Expired, but you told us you paid. We’re checking the transfer.', 'Đã hết hạn, nhưng bạn báo đã chuyển khoản. Chúng tôi đang kiểm tra.')
      : tr('Expired: no transfer arrived in 48 hours.', 'Đã hết hạn: không nhận được chuyển khoản trong 48 giờ.')
    case 'paid': return tr('Paid. We’ll call you, then buy it from the store.', 'Đã thanh toán. Chúng tôi sẽ gọi bạn rồi mua hàng từ cửa hàng.')
    case 'ordered': return tr('Bought from the store. It ships soon.', 'Đã mua từ cửa hàng. Hàng sẽ sớm được gửi đi.')
    case 'shipped': return tr('On its way to you.', 'Đang giao đến bạn.')
    case 'delivered': return tr('Delivered.', 'Đã giao.')
    case 'cancelled': return o.timeline.paid_at
      ? tr('Cancelled. Your full refund goes to the account you paid from.', 'Đã huỷ. Toàn bộ tiền được hoàn về tài khoản bạn đã chuyển.')
      : tr('Cancelled.', 'Đã huỷ.')
    case 'refunded': return tr('Refunded to the account you paid from.', 'Đã hoàn tiền về tài khoản bạn đã chuyển.')
  }
}

function Detail({ label, value, mono }: { label: string; value: string; mono?: boolean }) {
  const { tr } = useLanguage()
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 items-center gap-1">
        <span className={mono ? 'font-mono font-semibold tabular-nums' : 'font-semibold'}>{value}</span>
        <IconButton size="sm" aria-label={`${tr('Copy', 'Sao chép')} ${label}`} onClick={() => { void copyText(value).then((ok) => { if (ok) toast.success(tr('Copied', 'Đã sao chép')) }) }}>
          <Copy className="size-4" />
        </IconButton>
      </dd>
    </div>
  )
}
