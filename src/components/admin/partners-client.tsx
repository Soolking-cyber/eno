'use client'

import { useRef, useState } from 'react'
import { toast } from 'sonner'
import { ExternalLink, Handshake, Mail, MessageCircle, Phone } from '@/components/ui/icons'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { EmptyState } from '@/components/ui/empty-state'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { LEAD_STATUS_LABEL, LEAD_STATUSES, type LeadStatus, type PartnerLead, zaloHref } from '@/lib/partner-leads'

// Admin chrome is English-only by convention. Times are Vietnam time, which is where the team works.
const fmt = (iso: string) =>
  new Date(iso).toLocaleString('en-GB', { timeZone: 'Asia/Ho_Chi_Minh', day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' })

const host = (url: string) => { try { return new URL(url).host.replace(/^www\./, '') } catch { return url } }

type Filter = 'open' | 'contacted' | 'closed' | 'all'
const FILTERS: { key: Filter; label: string; match: (s: LeadStatus) => boolean }[] = [
  { key: 'open', label: 'New', match: (s) => s === 'open' },
  { key: 'contacted', label: 'Contacted', match: (s) => s === 'contacted' },
  { key: 'closed', label: 'Imported or not a fit', match: (s) => s === 'imported' || s === 'declined' },
  { key: 'all', label: 'All', match: () => true },
]
const TONE: Record<LeadStatus, 'brand' | 'warning' | 'success' | 'neutral'> = { open: 'brand', contacted: 'warning', imported: 'success', declined: 'neutral' }

export function PartnersClient({ leads: initial }: { leads: PartnerLead[] }) {
  const [leads, setLeads] = useState(initial)
  // Leads with a save in flight (a Set: two leads can be saving at once), and each lead's latest change, so a failed save
  // rolls back only if nothing newer was chosen for that lead since (gate 12-09).
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set())
  const latest = useRef(new Map<string, number>())
  const [filter, setFilter] = useState<Filter>(initial.some((l) => l.status === 'open') ? 'open' : 'all')

  const move = async (lead: PartnerLead, next: LeadStatus) => {
    if (next === lead.status) return
    const n = (latest.current.get(lead.id) ?? 0) + 1
    latest.current.set(lead.id, n)
    setBusy((b) => new Set(b).add(lead.id))
    setLeads((arr) => arr.map((x) => (x.id === lead.id ? { ...x, status: next } : x)))
    try {
      const res = await fetch('/api/admin/partners', {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ id: lead.id, status: next }),
      })
      // fetch resolves on 4xx/5xx: an expired session must not leave the new status on screen.
      if (!res.ok) throw new Error(String(res.status))
    } catch {
      if (latest.current.get(lead.id) === n) {
        setLeads((arr) => arr.map((x) => (x.id === lead.id ? { ...x, status: lead.status } : x)))
        toast.error('Could not update — status restored.')
      }
    } finally {
      setBusy((b) => { const c = new Set(b); c.delete(lead.id); return c })
    }
  }

  const active = FILTERS.find((f) => f.key === filter) ?? FILTERS[3]
  const shown = leads.filter((l) => active.match(l.status))

  return (
    <div>
      <div className="mb-4 flex flex-wrap items-center gap-1">
        {FILTERS.map((f) => (
          <Button
            key={f.key}
            size="sm"
            variant={filter === f.key ? 'default' : 'ghost'}
            className={filter === f.key ? 'font-semibold' : 'font-semibold text-body'}
            onClick={() => setFilter(f.key)}
          >
            {f.label} ({leads.filter((l) => f.match(l.status)).length})
          </Button>
        ))}
      </div>

      {shown.length === 0 ? (
        <EmptyState
          tone="admin"
          icon={Handshake}
          title={leads.length === 0 ? 'No shop has asked to join yet.' : filter === 'open' ? 'No new shops — all contacted.' : 'Nothing here.'}
        />
      ) : (
        <ul className="space-y-3">
          {shown.map((l) => {
            const zalo = l.phone ? zaloHref(l.phone) : null
            const closed = l.status === 'imported' || l.status === 'declined'
            return (
              <li key={l.id}>
                <Card className={closed ? 'opacity-70' : undefined}>
                  <CardContent>
                    <div className="flex flex-wrap items-start justify-between gap-x-3 gap-y-2">
                      <div className="min-w-0">
                        <p className="text-base font-semibold text-foreground [overflow-wrap:anywhere]">
                          {l.business ?? (l.website ? host(l.website) : 'Shop')}
                        </p>
                        <p className="mt-0.5 text-xs text-muted-foreground">
                          {fmt(l.createdAt)}{l.lang ? ` · page in ${l.lang.toUpperCase()}` : ''}
                        </p>
                      </div>
                      <div className="flex items-center gap-2">
                        <Badge variant={TONE[l.status]} size="md">{LEAD_STATUS_LABEL[l.status]}</Badge>
                        <Select
                          items={Object.fromEntries(LEAD_STATUSES.map((s) => [s, LEAD_STATUS_LABEL[s]]))}
                          value={l.status}
                          onValueChange={(v) => { if (typeof v === 'string' && (LEAD_STATUSES as readonly string[]).includes(v)) void move(l, v as LeadStatus) }}
                          disabled={busy.has(l.id)}
                        >
                          <SelectTrigger aria-label={`Status of ${l.business ?? (l.website ? host(l.website) : 'this shop')}`} className="w-36 rounded-xl bg-card"><SelectValue /></SelectTrigger>
                          <SelectContent>{LEAD_STATUSES.map((s) => <SelectItem key={s} value={s}>{LEAD_STATUS_LABEL[s]}</SelectItem>)}</SelectContent>
                        </Select>
                      </div>
                    </div>

                    <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1.5 text-sm">
                      {l.website && (
                        <a href={l.website} target="_blank" rel="noopener noreferrer nofollow" className="inline-flex min-w-0 items-center gap-1 font-semibold text-accent-foreground hover:underline [overflow-wrap:anywhere]">
                          <ExternalLink className="h-3.5 w-3.5 shrink-0" /> {l.website}
                        </a>
                      )}
                      {l.email && (
                        <a href={`mailto:${l.email}`} className="inline-flex items-center gap-1 text-foreground hover:underline [overflow-wrap:anywhere]">
                          <Mail className="h-3.5 w-3.5 shrink-0" /> {l.email}
                        </a>
                      )}
                      {l.phone && (
                        <a href={`tel:${l.phone}`} className="inline-flex items-center gap-1 text-foreground hover:underline">
                          <Phone className="h-3.5 w-3.5 shrink-0" /> {l.phone}
                        </a>
                      )}
                      {zalo && (
                        <a href={zalo} target="_blank" rel="noopener noreferrer" className="inline-flex items-center gap-1 text-foreground hover:underline">
                          <MessageCircle className="h-3.5 w-3.5 shrink-0" /> Zalo
                        </a>
                      )}
                    </div>
                  </CardContent>
                </Card>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
