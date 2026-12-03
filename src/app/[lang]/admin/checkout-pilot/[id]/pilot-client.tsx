'use client'

import { useCallback, useEffect, useRef, useState } from 'react'
import Image from 'next/image'
import { toast } from 'sonner'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { IconButton } from '@/components/ui/icon-button'
import { Copy } from '@/components/ui/icons'
import { PageHeader } from '@/components/ui/page-header'
import { QrFigure } from '@/components/marketplace/qr-figure'
import { copyText } from '@/lib/copy-text'
import { formatMoneyFull } from '@/lib/vnd'
import type { PilotPageView } from '@/lib/checkout-pilot/core'

/** The pilot checkout, as its buyer sees it, plus Mark paid. English only, like all admin screens. */
export function CheckoutPilotClient({ initial }: { initial: PilotPageView }) {
  const [c, setC] = useState(initial)
  const [busy, setBusy] = useState<string | null>(null)
  const [error, setError] = useState('')
  const [lost, setLost] = useState(false)
  const [confirming, setConfirming] = useState(false)
  // The page must not outlive its checkout: re-read until it is final (an assistant's cancel, Mark paid elsewhere, a lapse),
  // and take the QR down by its own deadline even when the re-read fails.
  // A read that began before the latest button press is dropped: it would bring back what that press just changed.
  const seq = useRef(0)
  const refresh = useCallback(async () => {
    const mine = seq.current
    try {
      const r = await fetch(`/api/admin/checkout-pilot/${encodeURIComponent(c.id)}`, { cache: 'no-store' })
      const body = r.ok ? ((await r.json()) as { checkout: PilotPageView }) : null
      if (mine !== seq.current) return
      if (body) { setC(body.checkout); return }
      // Gone, or no longer an admin's session: never leave a payable QR up for a checkout nobody can confirm.
      if (r.status === 404 || r.status === 401 || r.status === 403) { setLost(true); return }
    } catch { /* offline: the deadline below still applies */ }
    setC((p) => (p.status === 'awaiting_transfer' && p.payBy && Date.parse(p.payBy) <= Date.now() ? { ...p, status: 'expired' as const, pay: null } : p))
  }, [c.id])
  const final = lost || c.status === 'paid' || c.status === 'cancelled'
  useEffect(() => {
    if (final) return
    const t = setInterval(() => { void refresh() }, 10_000)
    return () => clearInterval(t)
  }, [final, refresh])
  const total = formatMoneyFull(c.totalVnd, '₫', 'en')
  const act = async (action: 'pay' | 'said' | 'paid' | 'cancel') => {
    setBusy(action); setError(''); seq.current++
    try {
      const res = await fetch(`/api/admin/checkout-pilot/${encodeURIComponent(c.id)}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ action }) })
      const body = (await res.json().catch(() => ({}))) as { checkout?: PilotPageView; message?: string }
      seq.current++
      if (res.ok && body.checkout) setC(body.checkout)
      else { setError(body.message ?? 'Something went wrong. Try again.'); await refresh() }
    } catch {
      setError('Something went wrong. Try again.')
    } finally {
      setBusy(null)
    }
  }
  if (lost) {
    return (
      <>
        <PageHeader title="Checkout" />
        <Card className="p-4"><p role="alert" className="text-t-meta text-muted-foreground">This checkout is no longer available. If you already paid, don&apos;t pay again: the transfer note is {c.reference}.</p></Card>
      </>
    )
  }
  return (
    <>
      <PageHeader title="Checkout" />
      <Card className="grid gap-4 p-4 lg:grid-cols-2 lg:gap-8 lg:p-6">
        <div className="flex gap-4">
          {c.image && <Image src={c.image} alt="" width={96} height={96} className="size-24 rounded-xl object-cover" />}
          <div className="min-w-0">
            <p className="text-t-card font-semibold">{c.title}</p>
            <p className="text-t-meta text-muted-foreground">{c.shop}{c.quantity > 1 ? ` · ${c.quantity} pieces` : ''}</p>
            <p className="text-t-card font-semibold">{total}</p>
            <p className="text-t-meta text-muted-foreground">Started by an AI assistant. A staff test, not an order.</p>
          </div>
        </div>
        <div className="min-w-0 space-y-4">
          {error && <p role="alert" className="text-t-meta text-destructive">{error}</p>}
          {c.status === 'open' && (
            <>
              <Button type="button" variant="cta" className="w-full" loading={busy === 'pay'} disabled={!!busy || !c.bankReady} onClick={() => { void act('pay') }}>Pay by bank transfer · {total}</Button>
              <Button type="button" variant="ghost" className="w-full" disabled={!!busy} onClick={() => { void act('cancel') }}>Cancel</Button>
              {!c.bankReady && <p className="text-t-meta text-muted-foreground">Bank transfer is not set up on this server.</p>}
            </>
          )}
          {c.status === 'awaiting_transfer' && c.pay && (
            <>
              <QrFigure svg={c.pay.qrSvg} en="VietQR code to pay {amount}" vi="Mã VietQR để thanh toán {amount}" values={{ amount: total }} className="mx-auto w-fit rounded-2xl bg-white p-2" />
              <dl className="space-y-1 rounded-2xl bg-tint p-3 text-t-meta">
                <Row label="Bank" value={c.pay.bank} />
                <Row label="Account name" value={c.pay.accountName} />
                <Row label="Account number" value={c.pay.accountNumber} />
                <Row label="Amount" value={String(c.totalVnd)} />
                <Row label="Transfer note (keep as is)" value={c.reference} />
              </dl>
              <Button type="button" variant="cta" className="w-full" loading={busy === 'said'} disabled={!!busy} onClick={() => { void act('said') }}>I&apos;ve paid</Button>
            </>
          )}
          {c.status === 'checking' && <p role="status" className="text-t-meta font-semibold text-success">Thanks. eno checks the transfer. Please don&apos;t pay again.</p>}
          {c.status === 'paid' && <p role="status" className="text-t-card font-semibold text-success">Paid. Thank you.</p>}
          {c.status === 'cancelled' && <p className="text-t-meta text-muted-foreground">This checkout was cancelled.</p>}
          {c.status === 'expired' && <p className="text-t-meta text-muted-foreground">This payment lapsed. If you already paid, don&apos;t pay again: eno can still mark it paid.</p>}
          {c.qrShown && (c.status === 'awaiting_transfer' || c.status === 'checking' || c.status === 'expired') && (
            <div className="space-y-1 rounded-2xl border border-border p-3">
              <p className="text-t-meta text-muted-foreground">Staff: press only when {c.reference} for {total} is on the bank statement.</p>
              <Button type="button" variant="outline" className="w-full" loading={busy === 'paid'} disabled={!!busy} onClick={() => setConfirming(true)}>Mark paid</Button>
              <AlertDialog open={confirming} onOpenChange={setConfirming}>
                <AlertDialogContent>
                  <AlertDialogHeader>
                    <AlertDialogTitle>Mark paid?</AlertDialogTitle>
                    <AlertDialogDescription>Only if {c.reference} for {total} is on the bank statement. This cannot be undone.</AlertDialogDescription>
                  </AlertDialogHeader>
                  <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={() => { setConfirming(false); void act('paid') }}>Mark paid</AlertDialogAction>
                  </AlertDialogFooter>
                </AlertDialogContent>
              </AlertDialog>
            </div>
          )}
        </div>
      </Card>
    </>
  )
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 items-center gap-1 font-semibold">
        <span className="truncate">{value}</span>
        <IconButton aria-label={`Copy ${label}`} size="sm" onClick={() => { void copyText(value).then((ok) => { if (ok) toast.success('Copied') }) }}><Copy className="size-4" /></IconButton>
      </dd>
    </div>
  )
}
