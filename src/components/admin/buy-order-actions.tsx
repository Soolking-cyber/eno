'use client'

import { useState } from 'react'
import { useRouter } from 'next/navigation'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { TRANSITIONS, actionsFor, type AdminAction } from '@/lib/checkout/transitions'

/**
 * The next steps for one "Buy now" order — Admin › Catalogue › Orders. A step that needs a note (Mark paid: the payer's name
 * as the statement shows it; Bought from store: the store's order number; Cancel: the reason; Refunded: the refund's
 * reference) asks for it inline first. POST /api/admin/orders re-checks getAdmin(), and every step is a conditional update
 * there, so a second press (or another admin's) is refused, not repeated. Admin chrome: English only.
 */
export function BuyOrderActions({ id, reference, storedStatus, wasPaid }: { id: string; reference: string; storedStatus: string; wasPaid: boolean }) {
  const router = useRouter()
  const [busy, setBusy] = useState<AdminAction | null>(null)
  const [asking, setAsking] = useState<AdminAction | null>(null)
  const [note, setNote] = useState('')
  const actions = actionsFor(storedStatus, wasPaid)
  if (!actions.length) return null
  const run = async (action: AdminAction) => {
    const t = TRANSITIONS[action]
    if (t.needs && asking !== action) { setAsking(action); setNote(''); return }
    if (t.needs && note.trim().length < 2) { toast.error(`${t.needs} is needed.`); return }
    setBusy(action)
    try {
      const res = await fetch('/api/admin/orders', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ id, action, note: note.trim() || undefined }) })
      const d = (await res.json().catch(() => null)) as { error?: string } | null
      if (!res.ok) {
        const why = d?.error === 'bad_transition' ? 'not from where the order is now — reload' : (d?.error ?? `HTTP ${res.status}`)
        toast.error(`${reference}: could not ${t.label.toLowerCase()} — ${why}.`)
        return
      }
      toast.success(`${reference}: ${t.label.toLowerCase()}.`)
      setAsking(null)
      router.refresh()
    } catch {
      toast.error('Could not reach the server — check the connection and try again.')
    } finally {
      setBusy(null)
    }
  }
  return (
    <div className="space-y-2 pt-1">
      {asking && (
        <Input
          autoFocus
          value={note}
          maxLength={300}
          onChange={(e) => setNote(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); void run(asking) } }}
          placeholder={TRANSITIONS[asking].needs}
          aria-label={`${TRANSITIONS[asking].needs} for ${reference}`}
        />
      )}
      <div className="flex flex-wrap gap-2">
        {actions.map((a) => (
          <Button
            key={a}
            type="button"
            size="sm"
            variant={a === 'cancel' ? 'outline' : asking === a || (!asking && a === actions[0]) ? 'cta' : 'outline'}
            loading={busy === a}
            disabled={!!busy}
            onClick={() => { void run(a) }}
            aria-label={`${TRANSITIONS[a].label}: ${reference}`}
          >
            {asking === a ? `Confirm ${TRANSITIONS[a].label.toLowerCase()}` : TRANSITIONS[a].label}
          </Button>
        ))}
        {asking && <Button type="button" size="sm" variant="ghost" disabled={!!busy} onClick={() => setAsking(null)}>Back</Button>}
      </div>
    </div>
  )
}
