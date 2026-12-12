'use client'
/* eslint-disable react/jsx-no-literals -- admin chrome is English-only by convention */

import { useState } from 'react'
import { useRouter } from 'next/navigation'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'

/** Staff controls: compute a new preview revision, approve the previewed one (a correction needs a reason). Calls /api/admin/rent-reference. */
export function ReferenceDesk({ latest, approved, canApprove, first }: { latest: string | null; approved: string | null; canApprove: boolean; first: boolean }) {
  const router = useRouter()
  const [busy, setBusy] = useState(false)
  const [msg, setMsg] = useState('')
  const [reason, setReason] = useState('')
  async function call(payload: Record<string, unknown>) {
    setBusy(true); setMsg('')
    try {
      const r = await fetch('/api/admin/rent-reference', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(payload) })
      setMsg(r.ok ? 'Done.' : `Refused (${r.status}). A correction needs a reason of at least 10 characters.`)
      if (r.ok) router.refresh()
    } catch { setMsg('Network error.') } finally { setBusy(false) }
  }
  return (
    <div className="mt-4 flex max-w-3xl flex-wrap items-end gap-3" aria-busy={busy}>
      <Button type="button" variant="outline" disabled={busy} onClick={() => call({ action: 'compute' })}>Compute a new preview</Button>
      {canApprove && latest && (
        <>
          {!first && (
            <label className="flex min-w-[16rem] flex-1 flex-col gap-1 text-sm text-body">
              Why this correction (shown in the public history)
              <Input value={reason} onChange={(e) => setReason(e.target.value)} maxLength={1000} />
            </label>
          )}
          <Button type="button" disabled={busy || (!first && reason.trim().length < 10)} onClick={() => call({ action: 'approve', revision: latest, reason })}>
            Approve {latest}{approved ? ` (replaces ${approved})` : ''}
          </Button>
        </>
      )}
      <p role="status" className="w-full text-sm text-body">{msg}</p>
    </div>
  )
}
