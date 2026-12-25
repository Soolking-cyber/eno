'use client'
import { moderationHotkey } from './moderation-hotkeys'

import { useState, useEffect, useRef, type ReactNode, type Ref } from 'react'
import { useRouter } from 'next/navigation'
import { toast } from 'sonner'
import Image from 'next/image'
import { X, Loader2, ExternalLink, MessageSquare, Check, ChevronDown, Keyboard, StickyNote, Users, ShieldQuestion, MoreHorizontal, Sparkles , Scale, Undo2 } from '@/components/ui/icons'
import { STROKE_MARK } from '@/lib/icon-tokens'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { useLanguage } from '@/context/language-context'
import { cn } from '@/lib/utils'
import { returnFocusTo } from '@/lib/return-focus'
import { MOD_MACROS, SCORE_PENDING } from '@/lib/admin-macros'
import type { TargetInfo } from '@/lib/admin-reports'
import { shortDate } from '@/lib/dates'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { EmptyState } from '@/components/ui/empty-state'
import { Textarea } from '@/components/ui/textarea'
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubTrigger,
  DropdownMenuSubContent,
} from '@/components/ui/dropdown-menu'
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription,
  AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@/components/ui/select'

export type Reporter = {
  id: string
  name: string
  email: string | null
  trustScore: number
  strikes: number
  sellerId: string | null
}

// One report = one CASE in the triaged inbox.
export type ModCase = {
  id: string
  reason: string
  detail: string | null
  severity: string | null
  createdAt: string
  ageDays: number
  bucket: 'critical' | 'high' | 'standard'
  priority: number
  // Phase 3 reporter ladder: filed by a ≥2-strike reporter — triaged LAST, never dropped.
  preScreen?: boolean
  reporter: Reporter | null
  conversationId: string | null
  communityCount: number
  target: TargetInfo
  internalNote: string | null
  // The reported party's formal reply (buyer-king SLA) — shown as evidence on the card.
  sellerResponse: string | null
  sellerRespondedAt: string | null
  appeal?: { note: string | null; images: string[]; at: string } | null
  resolution?: { status: string; by: string | null; at: string | null } | null
  /**
   * A CONTENT case (App Store gate `ugc-safety`, plan R5): the review / help reply / help post it names,
   * resolved live (src/lib/reported-content.ts). No person or shop is the target — Confirm REMOVES the
   * content and tells its author; nobody's trust is docked.
   */
  content?: { kind: 'review' | 'help-comment' | 'help-post'; description: string; href: string | null; present: boolean; authorProfileId: string | null } | null
  /**
   * A LIVE service-deal confirmation on this OPEN chat report's own thread (Report.conversationId — never the thread
   * derived for a listing or account report): confirmed, not withdrawn, declined or reviewed (service-deal-server.ts
   * liveDealsFor). Its presence puts "Undo the seller's confirmation" in the ⋯ menu; `confirmedAt` is sent back so the
   * server undoes exactly the confirmation shown here.
   */
  dealConfirmation?: { kind: 'rental' | 'lesson' | 'service' | 'purchase'; confirmedAt: string } | null
}

const REASON_LABEL: Record<string, string> = {
  scam: 'Scam', counterfeit: 'Counterfeit', sold: 'Already sold', 'wrong-info': 'Wrong info',
  duplicate: 'Duplicate', offensive: 'Offensive / harassment', other: 'Other',
  prohibited: 'Prohibited item (AI)', // auto-filed by AI content-safety; listing already hidden
  stolen_photos: 'Stolen photos (cross-app)', // auto-filed on a cross-seller image match; listing hidden
}
const PENALTY: Record<string, number> = { minor: -3, moderate: -10, severe: -25 }
const SEVERITIES = ['minor', 'moderate', 'severe'] as const

async function post(body: Record<string, unknown>): Promise<Record<string, unknown>> {
  const res = await fetch('/api/admin/moderate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
  if (!res.ok) throw new Error('action failed')
  // The API returns counts on bulk actions (confirmed/dismissed/skipped) — surface
  // them to callers instead of discarding the body. Fail-soft on an empty body.
  return res.json().catch(() => ({}))
}
const askedAgo = (iso: string) => {
  const h = Math.floor((Date.now() - new Date(iso).getTime()) / 3_600_000)
  return h < 1 ? 'under 1h ago' : h < 48 ? `${h}h ago` : `${Math.floor(h / 24)}d ago`
}

type BadgeVariant = 'neutral' | 'brand' | 'success' | 'warning' | 'destructive' | 'outline'

// Icon-language rule for this console (decided piece-wide, mirrored in
// dispute-room-client + the admin pages): text glyphs (✓ ↔ ← →) never stand in
// for icons. Done-state confirmations render lucide <Check> at STROKE_MARK — the
// mark tier exists because a 2-weight check vanishes at 12px (§2) — inheriting
// the label's ink; separators/back-affordances use the matching lucide glyph.
const DoneCheck = ({ className = 'h-3 w-3' }: { className?: string }) => (
  <Check className={className} strokeWidth={STROKE_MARK} aria-hidden="true" />
)

function TierChip({ tier, score }: { tier: string | null; score: number | null }) {
  if (score == null) return null
  const variant: BadgeVariant = tier === 'restricted' ? 'destructive'
    : tier === 'trusted' ? 'brand'
    : tier === 'exceptional' ? 'warning'
    : 'neutral'
  return <Badge variant={variant} size="sm" className="px-1.5 text-3xs">trust {score}{tier && tier !== 'standard' ? ` · ${tier}` : ''}</Badge>
}

function NoteEditor({ caseId, initial, onSaved }: { caseId: string; initial: string | null; onSaved: () => void }) {
  const [open, setOpen] = useState(false)
  const [text, setText] = useState(initial || '')
  const [saving, setSaving] = useState(false)
  const dirty = text !== (initial || '')
  const save = async () => { setSaving(true); try { await post({ action: 'set-note', id: caseId, note: text }); onSaved() } catch { toast.error('Saving the note failed — try again.') } finally { setSaving(false) } }
  if (!open) {
    return (
      <Button variant="bare" size="none" onClick={(e) => { e.stopPropagation(); setOpen(true) }} className="gap-1 whitespace-normal text-3xs font-semibold text-muted-foreground hover:text-foreground cursor-pointer">
        <StickyNote className="h-3 w-3" /> {initial ? <>Internal note <DoneCheck /></> : 'Add internal note'}
      </Button>
    )
  }
  return (
    <div className="w-full rounded-lg border border-border bg-tint/40 p-2" onClick={(e) => e.stopPropagation()}> {/* design-lint-allow */}
      <p className="mb-1 text-3xs font-semibold text-muted-foreground">Internal note (staff-only, never shown to users)</p>
      <Textarea variant="outline" value={text} onChange={(e) => setText(e.target.value)} rows={2} maxLength={2000} aria-label="Internal note (staff-only, never shown to users)" className="min-h-0 resize-none px-2 py-1.5 text-xs" />
      <div className="mt-1.5 flex items-center gap-1.5">
        <Button size="none" onClick={save} disabled={saving || !dirty} className="gap-1 rounded-lg bg-foreground px-2.5 py-1 text-3xs font-bold text-background hover:bg-foreground hover:opacity-90 disabled:opacity-40 cursor-pointer">{saving ? <Loader2 className="size-3 animate-spin" /> : null} Save note</Button>
        <Button size="none" variant="ghost" onClick={() => { setText(initial || ''); setOpen(false) }} className="rounded-lg px-2 py-1 text-3xs font-bold text-muted-foreground hover:bg-muted hover:text-muted-foreground cursor-pointer">Close</Button>
      </div>
    </div>
  )
}

// Send a PRE-PREPARED macro (no free text). The recipient gets it in their language
// (server localizes via Profile.locale). Picking a macro sends it. Lives inside the
// "More" menu as a submenu — the trigger label carries the sending/sent state.
function MacroSender({ recipientId, label, listingId, conversationId }: { recipientId: string; label: string; listingId?: string | null; conversationId?: string | null }) {
  const [state, setState] = useState<'idle' | 'sending' | 'sent'>('idle')
  const send = async (key: string) => {
    // In-flight guard — the submenu stays open (closeOnClick=false), so without
    // this a second macro click mid-send fires a second admin message.
    if (!key || state !== 'idle') return
    setState('sending')
    try {
      const res = await fetch('/api/admin/message', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ recipientId, macroKey: key, listingId, conversationId }) })
      if (res.ok) { setState('sent'); setTimeout(() => setState('idle'), 1800) } else setState('idle')
    } catch { setState('idle') }
  }
  return (
    <DropdownMenuSub>
      <DropdownMenuSubTrigger disabled={state === 'sending'} className="text-2xs font-bold cursor-pointer data-disabled:opacity-50">
        {state === 'sending' && <Loader2 className="size-3 animate-spin text-muted-foreground" />}
        {state === 'sent' ? <>Sent to {label} <DoneCheck /></> : state === 'sending' ? 'Sending…' : `Notify ${label}…`}
      </DropdownMenuSubTrigger>
      <DropdownMenuSubContent className="w-64">
        {MOD_MACROS.map((m) => <DropdownMenuItem key={m.key} closeOnClick={false} onClick={() => send(m.key)} className="text-2xs cursor-pointer">{m.label}</DropdownMenuItem>)}
      </DropdownMenuSubContent>
    </DropdownMenuSub>
  )
}

// Penalty picker — picking a severity only pre-selects it; the penalty applies on Confirm.
function SeverityMenu({ value, onPick }: { value: string; onPick: (s: string) => void }) {
  return (
    <span className="inline-block" onClick={(e) => e.stopPropagation()}> {/* design-lint-allow */}
      {/* Admin keeps the popover at every width — see MoreMenu. */}
      <DropdownMenu sheet={false}>
        <DropdownMenuTrigger title="Penalty applied on Confirm" className="inline-flex items-center gap-1 rounded-lg border border-line-strong px-2 py-1 text-2xs font-bold capitalize text-foreground hover:bg-muted cursor-pointer">
          {value} {PENALTY[value]} <ChevronDown className="h-3 w-3 text-ink-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="w-40 p-1.5">
          {SEVERITIES.map((sv) => (
            <DropdownMenuItem key={sv} onClick={() => onPick(sv)} className={cn('justify-between text-2xs font-bold capitalize cursor-pointer', sv === value && 'bg-primary text-white focus:bg-primary focus:text-white')}>
              {sv} <span className={sv === value ? '' : 'text-ink-4'}>{PENALTY[sv]}</span>
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </span>
  )
}

// Overflow menu for secondary actions (delete listing, notify, dismiss-all). Keeps the
// decision surface at exactly three buttons — everything else lives behind one "More".
function MoreMenu({ children, triggerRef }: { children: ReactNode; triggerRef?: Ref<HTMLButtonElement> }) {
  return (
    <span className="inline-block" onClick={(e) => e.stopPropagation()}> {/* design-lint-allow */}
      {/* Admin keeps the popover at every width (EN-only, desktop-first), and this menu nests a submenu (NotifyMenu),
          which ui/dropdown-menu's phone action sheet does not do. */}
      <DropdownMenu sheet={false}>
        <DropdownMenuTrigger ref={triggerRef} title="More actions" className="inline-flex items-center gap-1 rounded-lg border border-line-strong px-2 py-1 text-2xs font-semibold text-muted-foreground hover:bg-muted cursor-pointer">
          <MoreHorizontal className="h-3.5 w-3.5" /> More
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-64 p-1.5">
          {children}
        </DropdownMenuContent>
      </DropdownMenu>
    </span>
  )
}

// ── AI-assisted dispute review ────────────────────────────────────────────────
// Gemini reads the actual evidence (chat, listing, images, seller reply, trust
// history) and suggests an outcome with cited reasoning. Strictly ADVISORY: the
// panel never submits a decision — "Use suggestion" only pre-selects severity and
// highlights the matching button; the admin still clicks it.
export type AiReview = {
  outcome: 'confirm' | 'dismiss' | 'abusive'
  severity: 'minor' | 'moderate' | 'severe' | null
  confidence: number
  reasoning: string[]
  keyEvidence: { source: string; quote: string }[]
  counterpoints: string[]
  missing: string[]
}

const AI_OUTCOME_VARIANT: Record<AiReview['outcome'], BadgeVariant> = {
  confirm: 'destructive',
  dismiss: 'neutral',
  abusive: 'warning',
}
const AI_OUTCOME_LABEL: Record<AiReview['outcome'], string> = { confirm: 'Confirm report', dismiss: 'Dismiss report', abusive: 'Abusive reporter' }

function AiReviewPanel({ caseId, internalNote, onUse, refresh }: {
  caseId: string; internalNote: string | null
  onUse: (r: AiReview) => void
  refresh: () => void
}) {
  const [state, setState] = useState<'idle' | 'loading' | 'done' | 'error'>('idle')
  const [review, setReview] = useState<AiReview | null>(null)
  const [err, setErr] = useState('')
  const [noteState, setNoteState] = useState<'idle' | 'saving' | 'saved'>('idle')

  const run = async () => {
    setState('loading')
    try {
      const res = await fetch('/api/admin/ai-review', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ reportId: caseId }) })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setErr(res.status === 429 ? (data.message || 'Daily AI review budget is used up — try again tomorrow.')
          : res.status === 503 ? 'AI is not configured on this deployment.'
          : 'AI review failed — try again.')
        setState('error')
        return
      }
      setReview(data as AiReview)
      setState('done')
    } catch {
      setErr('AI review failed — try again.')
      setState('error')
    }
  }

  // Audit trail: append a one-line summary of the AI's suggestion to the case's
  // internal note (the panel itself is ephemeral — nothing persists unless saved).
  const saveNote = async () => {
    if (!review || noteState !== 'idle') return
    setNoteState('saving')
    const d = new Date()
    const stamp = `${String(d.getDate()).padStart(2, '0')}/${String(d.getMonth() + 1).padStart(2, '0')}`
    const line = `[AI ${stamp}] ${review.outcome} (${Math.round(review.confidence * 100)}%)${review.reasoning[0] ? ` — ${review.reasoning[0]}` : ''}`
    try {
      // append-note is ATOMIC server-side (audit P2) — the old client-side concat from
      // the internalNote PROP overwrote concurrent NoteEditor / second-admin saves.
      await post({ action: 'append-note', id: caseId, note: line })
      setNoteState('saved')
      refresh()
    } catch { setNoteState('idle') }
  }

  if (state === 'idle' || state === 'loading' || state === 'error') {
    return (
      <div className="flex flex-wrap items-center gap-2">
        <Button size="none" variant="ghost" onClick={run} disabled={state === 'loading'} className="gap-1 rounded-lg border border-line-strong px-2.5 py-1 text-2xs font-semibold text-foreground hover:bg-muted hover:text-accent-foreground disabled:opacity-60 cursor-pointer">
          {state === 'loading' ? <Loader2 className="size-3 animate-spin" /> : <Sparkles className="size-3" />}
          {state === 'loading' ? 'Reading the evidence…' : 'AI review'}
        </Button>
        {/* The AI run failed / was budget-capped — a whole-action outcome, so it is
            ANNOUNCED (role="alert"). Admin chrome is EN-only by convention. */}
        {state === 'error' && <span role="alert" className="text-2xs font-semibold text-warning">{err}</span>}
      </div>
    )
  }

  if (!review) return null
  return (
    <div className="rounded-lg border border-border bg-tint/40 p-2.5">
      <div className="flex flex-wrap items-center gap-1.5">
        <Sparkles className="h-3.5 w-3.5 shrink-0 text-ink-4" />
        <span className="text-3xs font-bold uppercase tracking-wide text-ink-4">AI suggestion — you decide</span>
        <Badge variant={AI_OUTCOME_VARIANT[review.outcome]} size="sm" className="px-2 text-3xs">{AI_OUTCOME_LABEL[review.outcome]}{review.severity ? ` · ${review.severity}` : ''}</Badge>
        <span className="text-3xs text-ink-4">{Math.round(review.confidence * 100)}% confidence</span>
      </div>
      {review.reasoning.length > 0 && (
        <ul className="mt-1.5 list-disc space-y-0.5 pl-4 text-xs text-foreground">
          {review.reasoning.map((r, i) => <li key={i}>{r}</li>)}
        </ul>
      )}
      {review.keyEvidence.length > 0 && (
        <div className="mt-1.5 space-y-1">
          {review.keyEvidence.map((e, i) => (
            <p key={i} className="text-2xs text-muted-foreground">
              <span className="mr-1 rounded-lg bg-tint px-1 py-0.5 text-3xs font-bold uppercase tracking-wide text-ink-4">{e.source.replace('_', ' ')}</span>
              “{e.quote}”
            </p>
          ))}
        </div>
      )}
      {review.counterpoints.length > 0 && (
        <div className="mt-1.5">
          <p className="text-3xs font-bold uppercase tracking-wide text-ink-4">On the other hand</p>
          <ul className="list-disc space-y-0.5 pl-4 text-2xs text-muted-foreground">
            {review.counterpoints.map((r, i) => <li key={i}>{r}</li>)}
          </ul>
        </div>
      )}
      {review.missing.length > 0 && <p className="mt-1.5 text-2xs text-muted-foreground"><span className="font-bold text-ink-4">Missing:</span> {review.missing.join(' · ')}</p>}
      <div className="mt-2 flex flex-wrap items-center gap-1.5">
        <Button size="none" onClick={() => onUse(review)} className="rounded-lg bg-foreground px-2.5 py-1 text-3xs font-bold text-background hover:bg-foreground hover:opacity-90 cursor-pointer">Use suggestion</Button>
        <Button size="none" variant="ghost" onClick={saveNote} disabled={noteState !== 'idle'} className="gap-1 rounded-lg border border-line-strong px-2.5 py-1 text-3xs font-bold text-foreground hover:bg-muted hover:text-foreground disabled:opacity-60 cursor-pointer">
          {noteState === 'saving' && <Loader2 className="size-3 animate-spin" />}
          {noteState === 'saved' ? <>Saved to case notes <DoneCheck /></> : 'Save to case notes'}
        </Button>
      </div>
      <p className="mt-1.5 text-3xs italic text-ink-4">AI can misread context — verify quotes in the conversation before confirming.</p>
    </div>
  )
}

// ⛔ A DOT, NOT A LEFT RAIL (owner, 2026-08-13 and 2026-11-02: no accent line on a card's left edge). Standard needs no mark.
const SEVERITY_DOT = { critical: 'bg-destructive', high: 'bg-warning', standard: null }

/**
 * ⛔ A META LINE JOINS ONLY THE PARTS THAT SAY SOMETHING (2026-10-09). The case card printed "<category> · <location>"
 * raw, so an empty location left "Teachers · " beside nothing, and an empty location is a real row now, not a corrupt
 * one: a teacher whose "Where are you now?" is unanswered (teachers/projection.ts teacherHome's last branch) and every
 * SCRUBBED tombstone (core/listing-tombstone.ts PERSONAL_SCRUB_DATA: a deleted teacher profile, or any listing the
 * retention job has reached; the reports resolved on it stay in the Resolved tab).
 * ⚠️ Generic on purpose, never a teachers special case: an empty or whitespace-only part drops out WITH its separator,
 * and '' (nothing to say) tells the caller to render no line at all. Pinned by moderation-client.test.tsx.
 */
const metaLine = (...parts: (string | null | undefined)[]) => parts.map((p) => (p ?? '').trim()).filter(Boolean).join(' · ')

function CaseCard({ c, selected, busy, severity, readOnly, checked, onCheck, onSeverity, onSelect, onAction, onListing, onDismissTarget, onWithdrawDeal, refresh }: {
  c: ModCase; selected: boolean; busy: boolean; severity: string; readOnly?: boolean
  checked?: boolean; onCheck?: () => void
  onSeverity: (id: string, s: string) => void
  onSelect: () => void
  onAction: (action: string, id: string, severity?: string) => void
  onListing: (action: string, listingId: string) => void
  onDismissTarget: (id: string) => void
  /** `from`: this card's ⋯, which the confirmation gives focus back to on close. */
  onWithdrawDeal: (c: ModCase, from: HTMLElement | null) => void
  refresh: () => void
}) {
  const t = c.target
  const isListing = t.kind === 'listing' && t.listing
  const listingMeta = isListing ? metaLine(t.listing!.category, t.listing!.location) : ''
  const { lang } = useLanguage() // admin chrome stays English; amounts follow the viewer's language
  // "Use suggestion" pre-selects the AI's severity + focuses/highlights the matching
  // decision button — it NEVER submits. The admin makes the final call.
  const decisionRefs = useRef<Record<string, HTMLButtonElement | null>>({})
  const moreRef = useRef<HTMLButtonElement>(null)
  const [aiFocus, setAiFocus] = useState<AiReview['outcome'] | null>(null)
  const useSuggestion = (r: AiReview) => {
    if (r.outcome === 'confirm' && r.severity && PENALTY[r.severity]) onSeverity(c.id, r.severity)
    setAiFocus(r.outcome)
    decisionRefs.current[r.outcome]?.focus()
  }
  const msgTargets = [
    c.reporter ? { recipientId: c.reporter.id, label: `reporter (${c.reporter.name})` } : null,
    t.profileId ? { recipientId: t.profileId, label: `${t.kind === 'listing' ? 'seller' : 'user'} (${t.name})` } : null,
  ].filter((x): x is { recipientId: string; label: string } => x !== null).filter((x, i, a) => a.findIndex((y) => y.recipientId === x.recipientId) === i)

  return (
    // No transition-shadow: the selection ring follows the j/k hotkeys, which never animate.
    <Card onClick={onSelect} className={cn('cursor-pointer gap-0 px-4 shadow-pop', selected && !readOnly && 'ring-2 ring-brand/40', readOnly && 'opacity-90')}>
      <div className="flex items-start justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {!readOnly && onCheck && <Checkbox checked={!!checked} onClick={(e) => e.stopPropagation()} onChange={onCheck} className="h-3.5 w-3.5" aria-label="Select case" />}
          {c.appeal && <Badge variant="warning" size="sm" className="px-1.5 text-3xs uppercase tracking-wide">Appeal</Badge>}
          {c.bucket === 'critical' && !c.appeal && !readOnly && <Badge variant="destructive" size="sm" className="px-1.5 text-3xs uppercase tracking-wide">Critical</Badge>}
          {c.preScreen && !readOnly && <Badge variant="neutral" size="sm" className="px-1.5 text-3xs uppercase tracking-wide" title="Filed by a reporter with 2+ false-report strikes — triaged last">Pre-screened</Badge>}
          {SEVERITY_DOT[c.bucket] && <span aria-hidden className={cn('h-1.5 w-1.5 shrink-0 rounded-full', SEVERITY_DOT[c.bucket])} />}
          <span className="text-sm font-bold text-foreground">{REASON_LABEL[c.reason] || c.reason}</span>
          {c.communityCount > 1 && !readOnly && <Badge variant="warning" size="sm" className="text-3xs">{c.communityCount} on this target</Badge>}
          <Badge variant="neutral" size="sm" className="text-3xs font-semibold capitalize">{t.kind}</Badge>
        </div>
        <span className="shrink-0 text-2xs text-ink-4">{c.ageDays <= 0 ? 'today' : `${c.ageDays}d ago`}</span>
      </div>

      <div className="mt-2 flex gap-3">
        {isListing && (
          <div className="relative h-16 w-16 shrink-0 overflow-hidden rounded-xl bg-tint">
            {t.listing!.image ? <Image src={t.listing!.image} alt="" fill sizes="64px" className="object-cover" /> : <div className="flex h-full w-full items-center justify-center text-3xs text-ink-4">No image</div>}
          </div>
        )}
        <div className="min-w-0 flex-1">
          {isListing ? (
            <>
              <a href={`/listings/${t.listing!.id}`} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="flex items-center gap-1 truncate text-sm font-bold text-foreground hover:text-accent-foreground"><span className="truncate">{t.listing!.title}</span><ExternalLink className="h-3 w-3 shrink-0 opacity-50" /></a>
              <p className="mt-0.5 text-xs font-semibold text-price">{formatMoneyFull(t.listing!.price, t.listing!.currency, moneyLocale(lang))}</p>
              {listingMeta && <p className="truncate text-2xs text-muted-foreground">{listingMeta}</p>}
            </>
          ) : (
            <p className="text-sm font-bold text-foreground">{c.content ? t.name : t.kind === 'chat' ? 'Reported conversation' : 'Reported account'}</p>
          )}
          {c.content ? (
            <p className="mt-0.5 flex flex-wrap items-center gap-1.5 text-2xs text-muted-foreground">
              <span>Author:</span>
              {c.content.authorProfileId
                ? <a href={`/admin/users/${c.content.authorProfileId}`} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="font-semibold text-foreground hover:underline">open their account</a>
                : <span className="italic text-ink-4">no account (seeded, or since erased)</span>}
              <span className="text-ink-4">· not a party to the case — Confirm removes the content and tells them</span>
            </p>
          ) : (
          <p className="mt-0.5 flex flex-wrap items-center gap-1.5 text-2xs text-muted-foreground">
            <span>Target:</span>
            {t.sellerId ? <a href={`/sellers/${t.sellerId}`} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="font-semibold text-foreground hover:underline">{t.name}</a> : <span className="font-semibold text-foreground">{t.name}</span>}
            <TierChip tier={t.trustTier} score={t.trustScore} />
            {t.isGuest && <span className="italic text-ink-4">guest — unreachable</span>}
          </p>
          )}
        </div>
      </div>

      {/* The reported content as it read when it was reported (the pointer row keeps it — a confirmed
          review is deleted), with where it lives now. */}
      {c.content && (
        <div className="mt-2 rounded-lg border border-border bg-tint/40 px-2 py-1.5">
          <p className="flex flex-wrap items-center gap-1.5 text-3xs font-bold uppercase tracking-wide text-ink-4">
            {t.name}
            {!c.content.present && <Badge variant="neutral" size="sm" className="px-1.5 text-3xs normal-case">removed</Badge>}
            {c.content.href && <a href={c.content.href} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="inline-flex items-center gap-1 normal-case text-accent-foreground hover:underline"><ExternalLink className="h-3 w-3" /> open</a>}
          </p>
          <p className="mt-0.5 whitespace-pre-wrap text-xs text-foreground">{c.content.description}</p>
        </div>
      )}

      {c.detail && <p className="mt-2 text-xs text-foreground [overflow-wrap:anywhere]">“{c.detail}”</p>}

      {/* The reported party's formal reply (buyer-king SLA) — evidence BEFORE decision.
          One-shot dispute replies set sellerRespondedAt (not sellerResponse — the text
          lives as their thread statement), so a stamped time = replied in the room.
          No reply + reachable target → show the running SLA clock instead. */}
      {(c.sellerResponse || c.sellerRespondedAt || (!readOnly && t.profileId)) && (
        <div className="mt-2 rounded-lg border border-border bg-tint/40 px-2 py-1.5">
          {c.sellerResponse ? (
            <>
              <p className="text-3xs font-bold uppercase tracking-wide text-ink-4">{t.kind === 'listing' ? 'Seller' : 'Reported party'} reply{c.sellerRespondedAt ? ` · ${shortDate(c.sellerRespondedAt)}` : ''}</p>
              <p className="mt-0.5 text-xs text-foreground">“{c.sellerResponse}”</p>
            </>
          ) : c.sellerRespondedAt ? (
            <p className="text-2xs font-semibold text-body">{t.kind === 'listing' ? 'Seller' : 'Reported party'} replied in the dispute room · {shortDate(c.sellerRespondedAt)} — open the case to read it.</p>
          ) : (
            <p className="text-2xs italic text-muted-foreground">No reply from the {t.kind === 'listing' ? 'seller' : 'reported party'} yet · asked {askedAgo(c.createdAt)}</p>
          )}
        </div>
      )}

      {/* Appeal: the target's explanation + proof, shown prominently. */}
      {c.appeal && (
        <div className="mt-2 rounded-lg border border-warning/40 bg-warning/10 p-2">
          <p className="text-3xs font-bold uppercase tracking-wide text-warning">Appeal · {shortDate(c.appeal.at)}</p>
          {c.appeal.note && <p className="mt-0.5 text-xs text-foreground">{c.appeal.note}</p>}
          {c.appeal.images.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1.5">
              {c.appeal.images.map((src, i) => (
                <a key={i} href={src} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="relative block h-14 w-14 overflow-hidden rounded-lg bg-tint">
                  <img src={src} alt="proof" className="h-full w-full object-cover" />
                </a>
              ))}
            </div>
          )}
        </div>
      )}

      <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-2xs text-muted-foreground">
        {c.reporter ? (
          <span>By {c.reporter.sellerId ? <a href={`/sellers/${c.reporter.sellerId}`} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="font-semibold text-foreground hover:underline">{c.reporter.name}</a> : <span className="font-semibold text-foreground">{c.reporter.name}</span>}<span className="text-ink-4"> · trust {c.reporter.trustScore}</span>{c.reporter.strikes > 0 && <span className="font-semibold text-warning"> · {c.reporter.strikes} false-report strike{c.reporter.strikes > 1 ? 's' : ''}</span>}</span>
        ) : <span className="italic">reporter account removed</span>}
        {c.conversationId && <a href={`/admin/conversation/${c.conversationId}`} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="inline-flex items-center gap-1 font-semibold text-accent-foreground hover:underline"><MessageSquare className="h-3 w-3" /> View conversation</a>}
        {/* The full case room: thread + evidence + AI + decision, one case per page. */}
        <a href={`/admin/disputes/${c.id}`} target="_blank" rel="noreferrer" onClick={(e) => e.stopPropagation()} className="inline-flex items-center gap-1 font-semibold text-accent-foreground hover:underline"><Scale className="h-3 w-3" /> Dispute room</a>
      </div>

      {readOnly ? (
        <div className="mt-2 border-t border-border pt-2 text-2xs text-muted-foreground">
          <span className={cn('font-bold', c.resolution?.status === 'confirmed' ? 'text-destructive' : c.resolution?.status === 'abusive' ? 'text-warning' : 'text-foreground')}>{c.resolution?.status}</span>
          {c.resolution?.by ? ` · by ${c.resolution.by}` : ''}{c.resolution?.at ? ` · ${shortDate(c.resolution.at)}` : ''}
          {c.internalNote && <p className="mt-1 italic">Note: {c.internalNote}</p>}
        </div>
      ) : (
        <>
          {/* AI-assisted review: suggestion + cited evidence. Advisory only — never acts. */}
          <div className="mt-2" onClick={(e) => e.stopPropagation()}> {/* design-lint-allow */}
            <AiReviewPanel caseId={c.id} internalNote={c.internalNote} onUse={useSuggestion} refresh={refresh} />
          </div>

          {/* ONE decision row: penalty picker + the two primary verdicts on the left;
              Abusive (rare) + note + ⋯ everything-else on the right. Tooltips carry
              the detail the old three stacked rows spelled out. The verdict buttons
              stay ONE-CLICK by design — idempotency is handled server-side. */}
          <div className="mt-3 flex flex-wrap items-center gap-1.5 border-t border-border pt-2.5">
            <SeverityMenu value={severity} onPick={(sv) => onSeverity(c.id, sv)} />
            <Button size="none" variant="destructive" ref={(el) => { decisionRefs.current.confirm = el }} onClick={(e) => { e.stopPropagation(); onAction('confirm-report', c.id, severity) }} disabled={busy} title={c.content ? 'Removes the reported content and tells its author — no trust is docked (the case has no target)' : `Docks the target ${PENALTY[severity]} trust${isListing ? ' and unpublishes the listing' : ''}`} className={cn('rounded-lg px-3 py-1 text-2xs font-bold disabled:opacity-40 cursor-pointer', aiFocus === 'confirm' && 'ring-2 ring-brand ring-offset-1')}>Confirm{isListing ? ' & unpublish' : c.content ? ' & remove' : ''}</Button>
            <Button size="none" variant="ghost" ref={(el) => { decisionRefs.current.dismiss = el }} onClick={(e) => { e.stopPropagation(); onAction('dismiss-report', c.id) }} disabled={busy} title={c.appeal ? 'Uphold the appeal — no penalty' : 'Keep the listing live — no penalty'} className={cn('rounded-lg border border-line-strong px-2.5 py-1 text-2xs font-semibold text-foreground hover:bg-muted hover:text-accent-foreground disabled:opacity-40 cursor-pointer', aiFocus === 'dismiss' && 'ring-2 ring-brand ring-offset-1')}>Dismiss</Button>
            {busy && <Loader2 className="h-3.5 w-3.5 animate-spin text-muted-foreground" />}
            <span className="ml-auto inline-flex items-center gap-1.5">
              <Button size="none" variant="ghost" ref={(el) => { decisionRefs.current.abusive = el }} onClick={(e) => { e.stopPropagation(); onAction('abusive-report', c.id) }} disabled={busy} className={cn('rounded-lg px-2 py-1 text-2xs font-semibold text-warning hover:bg-warning/10 hover:text-warning disabled:opacity-40 cursor-pointer', aiFocus === 'abusive' && 'ring-2 ring-brand ring-offset-1')} title="False/abusive report — strike the reporter">Abusive</Button>
              <NoteEditor caseId={c.id} initial={c.internalNote} onSaved={refresh} />
              <MoreMenu triggerRef={moreRef}>
                {isListing && <DropdownMenuItem variant="destructive" onClick={() => onListing('reject', t.listing!.id)} disabled={busy} className="text-2xs font-semibold cursor-pointer"><X className="size-3" /> Remove listing (kept as evidence)</DropdownMenuItem>}
                {c.communityCount > 1 && <DropdownMenuItem onClick={() => onDismissTarget(c.id)} disabled={busy} className="text-2xs font-semibold cursor-pointer"><Users className="size-3" /> Dismiss all {c.communityCount} on this target</DropdownMenuItem>}
                {/* A live confirmation past the seller's own 10-minute undo: withdrawn here, the buyer's review card closes.
                    The case stays open — Confirm / Dismiss still decide it. */}
                {c.dealConfirmation && <DropdownMenuItem variant="destructive" opensLayer onClick={() => onWithdrawDeal(c, moreRef.current)} disabled={busy} className="text-2xs font-semibold cursor-pointer"><Undo2 className="size-3" /> Undo the seller&apos;s confirmation ({c.dealConfirmation.kind})</DropdownMenuItem>}
                {(isListing || c.communityCount > 1 || c.dealConfirmation) && (msgTargets.length > 0 || t.isGuest) && <DropdownMenuSeparator />}
                {msgTargets.map((m) => <MacroSender key={m.recipientId} recipientId={m.recipientId} label={m.label} listingId={isListing ? t.listing!.id : null} conversationId={c.conversationId} />)}
                {t.isGuest && <p className="px-2 py-1 text-3xs italic text-ink-4">Reported party is a guest — can&apos;t be messaged.</p>}
              </MoreMenu>
            </span>
          </div>
        </>
      )}
    </Card>
  )
}

// Compact master-list row (the left pane of the two-pane layout). Selecting it loads the
// full CaseCard into the detail pane on the right.
function CaseRow({ c, active, checked, readOnly, onSelect, onCheck }: {
  c: ModCase; active: boolean; checked?: boolean; readOnly?: boolean; onSelect: () => void; onCheck?: () => void
}) {
  const t = c.target
  const isListing = t.kind === 'listing' && t.listing
  // Flat (§3b): a hairline-separated row, not a per-item outline card. Keep only the
  // severity dot (SEVERITY_DOT); the active row is a bg-tint well, inactive rows show the canvas + a hover.
  // The old rounded border+bg-card box read as a stack of faint outlines once the fill collapsed into
  // the canvas; the container draws the divide-y between rows.
  return (
    // No transition-colors: the j/k hotkeys move `active`, and a keyboard-driven change never animates.
    <button type="button" onClick={onSelect} className={cn('block w-full text-left cursor-pointer p-2.5', active ? 'bg-tint' : 'hover:bg-muted/50')}> {/* design-lint-allow */}
      <div className="flex items-start gap-2">
        {!readOnly && onCheck && <Checkbox checked={!!checked} onClick={(e) => e.stopPropagation()} onChange={onCheck} className="mt-0.5 h-3.5 w-3.5" aria-label="Select case" />}
        {isListing && (
          <div className="relative h-9 w-9 shrink-0 overflow-hidden rounded-lg bg-tint">
            {t.listing!.image ? <Image src={t.listing!.image} alt="" fill sizes="36px" className="object-cover" /> : null}
          </div>
        )}
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            {c.appeal && <Badge variant="warning" size="sm" className="px-1 text-3xs uppercase leading-none">Appeal</Badge>}
            {SEVERITY_DOT[c.bucket] && <span aria-hidden className={cn('h-1.5 w-1.5 shrink-0 rounded-full', SEVERITY_DOT[c.bucket])} />}
            <span className="truncate text-sm font-bold text-foreground">{REASON_LABEL[c.reason] || c.reason}</span>
          </div>
          <p className="mt-0.5 truncate text-2xs text-muted-foreground">
            <span className="capitalize text-ink-4">{t.kind}</span> · {t.name}
            {c.communityCount > 1 && <span className="font-semibold text-warning"> · ×{c.communityCount}</span>}
          </p>
        </div>
        <span className="shrink-0 text-3xs text-ink-4">{c.ageDays <= 0 ? 'today' : `${c.ageDays}d`}</span>
      </div>
    </button>
  )
}

type FilterKey = 'all' | 'critical' | 'aging' | 'listing' | 'account' | 'chat' | 'content' | 'resolved'

export function ModerationClient({ cases, resolved }: { cases: ModCase[]; resolved: ModCase[] }) {
  const router = useRouter()
  const { tr } = useLanguage() // bulk-result toast copy follows the viewer's language
  const [filter, setFilter] = useState<FilterKey>('all')
  const [sel, setSel] = useState(0)
  // Post-mount, only ONE of the two layout trees stays mounted (audit §G: with a
  // long queue, rendering every full card for the CSS-hidden mobile list doubled
  // the work of every interaction). Pre-mount (null) both render, CSS-gated —
  // identical to the server HTML, so hydration stays clean.
  const [viewport, setViewport] = useState<'wide' | 'narrow' | null>(null)
  useEffect(() => {
    const mq = window.matchMedia('(min-width: 1024px)')
    const apply = () => setViewport(mq.matches ? 'wide' : 'narrow')
    apply()
    mq.addEventListener('change', apply)
    return () => mq.removeEventListener('change', apply)
  }, [])
  const [busyId, setBusyId] = useState<string | null>(null)
  const [sevById, setSevById] = useState<Record<string, string>>({})
  const [checked, setChecked] = useState<Set<string>>(new Set())
  const [bulkSev, setBulkSev] = useState('moderate')
  const [bulkBusy, setBulkBusy] = useState(false)

  const sevOf = (c: ModCase) => sevById[c.id] || (c.severity && PENALTY[c.severity] ? c.severity : 'moderate')
  const refresh = () => router.refresh()

  const showResolved = filter === 'resolved'
  const filtered = showResolved ? resolved : cases.filter((c) =>
    filter === 'all' ? true : filter === 'critical' ? c.bucket === 'critical' : filter === 'aging' ? c.ageDays > 2 : c.target.kind === filter)

  const counts = {
    all: cases.length,
    critical: cases.filter((c) => c.bucket === 'critical').length,
    aging: cases.filter((c) => c.ageDays > 2).length,
    listing: cases.filter((c) => c.target.kind === 'listing').length,
    account: cases.filter((c) => c.target.kind === 'account').length,
    chat: cases.filter((c) => c.target.kind === 'chat').length,
    content: cases.filter((c) => c.target.kind === 'content').length,
    resolved: resolved.length,
  }

  // Seller identity gate (only while enforced): a resolution that eased a seller's enforcement
  // restores the listings the hold pulled, and for a seller who cannot publish yet those are PARKED.
  // The server adds `held` only when that happened.
  const warnSyncHeld = (held: number) => {
    if (held > 0) toast.warning(`${held} restored listing(s) held until the seller verifies their identity — they publish automatically once verified.`)
  }
  const warnScorePending = (d: { scorePending?: unknown } | null) => { if (d?.scorePending === true) toast.warning(SCORE_PENDING) }
  const act = async (action: string, id: string, severity?: string) => {
    setBusyId(id)
    try {
      const d = await post({ action, id, ...(severity ? { severity } : {}) })
      warnSyncHeld(Number(d?.held) || 0)
      warnScorePending(d)
      refresh()
    } catch { toast.error('Action failed — the case is unchanged.') } finally { setBusyId(null) }
  }
  const listingAct = async (action: string, listingId: string) => {
    setBusyId(listingId)
    try {
      const d = await post({ action, id: listingId })
      // Seller identity gate (only while enforced): an approval for an owner who cannot publish yet
      // is PARKED, not published — the reports are still dismissed, and it goes live on verification.
      if (Number(d?.held) > 0) toast.warning('Approved, but held until the seller verifies their identity — it publishes automatically once verified.')
      // A removal is a tombstone now (the row is kept as evidence), so the case leaving the queue is no
      // longer the only sign it worked — say so, with how many open reports it closed.
      else if (action === 'reject') {
        const n = Number(d?.resolved) || 0
        toast.success(`Listing removed (kept as evidence)${n ? ` — ${n} open report${n === 1 ? '' : 's'} on it resolved` : ''}.`)
      }
      refresh()
    } catch { toast.error('Listing action failed — nothing changed.') } finally { setBusyId(null) }
  }
  const dismissTarget = async (id: string) => {
    setBusyId(id)
    try { await post({ action: 'dismiss-target', id }); refresh() } catch { toast.error('Dismiss failed — the reports are unchanged.') } finally { setBusyId(null) }
  }
  // Undo the seller's confirmation (POST withdraw-deal). Its own fetch, not post(): post() drops the error body, and a
  // refusal here has to say WHY (reviewed, closed, changed). The queue is refreshed whatever the answer, so a stale item
  // leaves the menu.
  const WITHDRAW_UNKNOWN = 'Could not confirm the result — check the refreshed case before trying again.'
  // ⛔ ASKED FIRST (gate review round 2, opus): the undo cannot be undone — the buyer's review card closes and the
  // thread's confirm budget is spent, so the seller cannot confirm it again — so one misclick in the ⋯ menu must not
  // cost a genuine buyer their review. The menu item only opens this question; the dialog's button sends the request.
  const [withdrawAsk, setWithdrawAsk] = useState<ModCase | null>(null)
  // ⛔ FOCUS (WCAG 2.4.3): the ⋯ row that asks is `opensLayer` (ui/dropdown-menu); the question gives focus back to that
  // card's ⋯ on close — it has no trigger of its own, so a Safari click (which never focuses) left focus on <body>.
  const withdrawFrom = useRef<HTMLElement | null>(null)
  const withdrawDeal = async (c: ModCase) => {
    if (!c.dealConfirmation) return
    setBusyId(c.id)
    try {
      const res = await fetch('/api/admin/moderate', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ action: 'withdraw-deal', id: c.id, confirmedAt: c.dealConfirmation.confirmedAt }),
      })
      const err = res.ok ? null : ((await res.json().catch(() => null)) as { error?: unknown } | null)?.error
      if (res.ok) toast.success('Seller\'s confirmation withdrawn — the buyer can no longer review this chat.')
      else if (err === 'already_reviewed') toast.warning('The buyer has already reviewed — nothing was withdrawn.')
      else if (err === 'already_resolved') toast.warning('This case is closed — nothing was withdrawn.')
      else if (err === 'not_confirmed' || err === 'deal_declined') toast.warning('This confirmation changed or is gone — the case was refreshed.')
      // Any other answer, or none (a dropped connection, a gateway timeout): the withdrawal may have committed before the
      // answer was lost, so never claim "unchanged" (gate review, codex) — say the result is unknown and let the refreshed
      // case show it.
      else toast.error(WITHDRAW_UNKNOWN)
    } catch { toast.error(WITHDRAW_UNKNOWN) } finally { setBusyId(null); refresh() }
  }
  const bulk = async (action: 'bulk-dismiss' | 'bulk-confirm') => {
    const ids = [...checked]
    if (!ids.length) return
    setBulkBusy(true)
    // The API caps each call (100 confirm / 200 dismiss) — chunk client-side so a
    // larger selection isn't silently truncated, then toast the summed counts the
    // server actually transitioned (idempotency skips show as "already resolved").
    const cap = action === 'bulk-confirm' ? 100 : 200
    let held = 0
    let scorePending = false
    try {
      let done = 0
      for (let i = 0; i < ids.length; i += cap) {
        const res = await post({ action, ids: ids.slice(i, i + cap), ...(action === 'bulk-confirm' ? { severity: bulkSev } : {}) })
        done += Number(res[action === 'bulk-confirm' ? 'confirmed' : 'dismissed']) || 0
        held += Number(res.held) || 0
        scorePending ||= res.scorePending === true
      }
      const already = ids.length - done
      const label = action === 'bulk-confirm' ? tr('confirmed', 'đã xác nhận') : tr('dismissed', 'đã bỏ qua')
      toast.success(already > 0 ? `${done} ${label} · ${already} ${tr('already resolved', 'đã xử lý trước đó')}` : `${done} ${label}`)
      setChecked(new Set()); refresh()
    } catch { toast.error('Bulk action failed — the selection is unchanged.') } finally {
      // After a failed chunk too: the chunks before it are committed.
      warnSyncHeld(held)
      warnScorePending({ scorePending })
      setBulkBusy(false)
    }
  }

  // Latest-values ref so the keydown listener is attached exactly once but always
  // reads the current filter/selection/handlers (no re-subscribe per keystroke of
  // state, no stale closures riding on `filtered`'s referential instability).
  const onKeyRef = useRef<(e: KeyboardEvent) => void>(() => {})
  onKeyRef.current = (e: KeyboardEvent) => {
    if (showResolved) return
    const key = moderationHotkey(e)
    if (!key) return
    const cur = filtered[sel]
    if (key === 'j') { e.preventDefault(); setSel((s) => Math.min(s + 1, filtered.length - 1)) }
    else if (key === 'k') { e.preventDefault(); setSel((s) => Math.max(s - 1, 0)) }
    else if (cur && key === 'c') { e.preventDefault(); act('confirm-report', cur.id, sevOf(cur)) }
    else if (cur && key === 'd') { e.preventDefault(); act('dismiss-report', cur.id) }
    else if (cur && key === 'a') { e.preventDefault(); act('abusive-report', cur.id) }
  }
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => onKeyRef.current(e)
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  useEffect(() => { if (sel > filtered.length - 1) setSel(Math.max(0, filtered.length - 1)) }, [filtered.length, sel])

  const CHIPS: [FilterKey, string][] = [['all', 'All'], ['critical', 'Critical'], ['aging', 'Aging >2d'], ['listing', 'Listings'], ['account', 'Accounts'], ['chat', 'Chats'], ['content', 'Reviews & help'], ['resolved', 'Resolved']]
  const targetsOfChecked = new Set(cases.filter((c) => checked.has(c.id)).map((c) => c.target.sellerId || c.target.profileId || c.id)).size
  const selectedCase = filtered[sel]

  // Shared full-card renderer — used inline below lg and in the detail pane at lg+.
  const renderCard = (c: ModCase, i: number) => (
    <CaseCard
      key={c.id}
      c={c}
      readOnly={showResolved}
      selected={i === sel}
      busy={busyId === c.id || (c.target.kind === 'listing' && c.target.listing != null && busyId === c.target.listing.id)}
      severity={sevOf(c)}
      checked={checked.has(c.id)}
      onCheck={() => setChecked((prev) => { const n = new Set(prev); if (n.has(c.id)) n.delete(c.id); else n.add(c.id); return n })}
      onSeverity={(id, s) => setSevById((m) => ({ ...m, [id]: s }))}
      onSelect={() => setSel(i)}
      onAction={act}
      onListing={listingAct}
      onDismissTarget={dismissTarget}
      onWithdrawDeal={(c, from) => { withdrawFrom.current = from; setWithdrawAsk(c) }}
      refresh={refresh}
    />
  )

  return (
    <div>
      <AlertDialog open={withdrawAsk !== null} onOpenChange={(open) => { if (!open) setWithdrawAsk(null) }}>
        <AlertDialogContent size="sm" finalFocus={returnFocusTo(withdrawFrom)}>
          <AlertDialogHeader>
            <AlertDialogTitle>Undo the seller&apos;s confirmation?</AlertDialogTitle>
            <AlertDialogDescription>
              The buyer&apos;s review card closes and the seller cannot confirm this chat again. There is no redo.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => { const c = withdrawAsk; setWithdrawAsk(null); if (c) void withdrawDeal(c) }}>
              Undo confirmation
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      <div className="mb-4 flex flex-wrap items-center gap-1.5">
        {/* Queue filters — segmented control. ui/button renders a native <button>, so
            these keep role=button with "Label (count)" accessible names — the e2e suite
            selects them. `bare` because the chip paints its own selected/hover colours. */}
        <div className="inline-flex flex-wrap items-center gap-0.5 rounded-xl bg-tint p-0.5">
          {CHIPS.map(([k, label]) => (
            <Button key={k} variant="bare" size="none" onClick={() => { setFilter(k); setSel(0) }} className={cn('rounded-lg px-3 py-1 text-xs font-semibold transition-colors cursor-pointer', filter === k ? 'bg-primary text-white' : 'text-muted-foreground hover:bg-card', k === 'critical' && counts.critical > 0 && filter !== k && 'text-destructive')}>
              {label} ({counts[k]})
            </Button>
          ))}
        </div>
        {/* Keyboard glyph, not a caret — the old ChevronDown said "expand" beside a
            hint that expands nothing (lazy default, §10.1 glyph-reads-instantly). */}
        {!showResolved && <span className="ml-auto hidden items-center gap-1 text-3xs text-ink-4 sm:inline-flex"><Keyboard className="h-3 w-3" /> keys: j/k move · c confirm · d dismiss · a abusive</span>}
      </div>

      {!showResolved && checked.size > 0 && (
        <div className="sticky top-2 z-10 mb-3 flex flex-wrap items-center gap-2 rounded-xl border border-border bg-popover p-2 shadow-pop">
          <span className="text-xs font-bold text-foreground">{checked.size} selected{targetsOfChecked > 1 ? ` · ${targetsOfChecked} targets` : ''}</span>
          <Button size="none" variant="ghost" onClick={() => bulk('bulk-dismiss')} disabled={bulkBusy} className="rounded-lg border border-line-strong px-2.5 py-1 text-2xs font-bold text-foreground hover:bg-muted hover:text-foreground disabled:opacity-40 cursor-pointer">Dismiss selected</Button>
          <span className="ml-1 flex items-center gap-1">
            <Select value={bulkSev} onValueChange={(v) => { if (typeof v === 'string') setBulkSev(v) }}>
              <SelectTrigger size="sm" aria-label="Severity for the selected reports" className="rounded-lg border-line-strong bg-card text-2xs cursor-pointer">
                {bulkSev} {PENALTY[bulkSev]}
              </SelectTrigger>
              <SelectContent>
                {SEVERITIES.map((s) => <SelectItem key={s} value={s} className="text-2xs">{s} {PENALTY[s]}</SelectItem>)}
              </SelectContent>
            </Select>
            <Button size="none" variant="destructive" onClick={() => bulk('bulk-confirm')} disabled={bulkBusy} className="rounded-lg px-2.5 py-1 text-2xs font-bold disabled:opacity-40 cursor-pointer">Confirm selected</Button>
          </span>
          {bulkBusy && <Loader2 className="h-3.5 w-3.5 animate-spin text-muted-foreground" />}
          <Button size="none" variant="ghost" onClick={() => setChecked(new Set())} className="ml-auto rounded-lg px-2 py-1 text-2xs font-semibold text-muted-foreground hover:bg-muted hover:text-muted-foreground cursor-pointer">Clear</Button>
        </div>
      )}

      {filtered.length === 0 ? (
        showResolved
          ? <EmptyState tone="admin" icon={ShieldQuestion} title="No resolved reports yet." />
          : <EmptyState tone="admin" title="Nothing here. 🎉" />
      ) : (
        <>
          {/* Narrow / non-desktop: original single-column full cards (each self-contained). */}
          {viewport !== 'wide' && <div className="space-y-3 lg:hidden">
            {filtered.map((c, i) => renderCard(c, i))}
          </div>}

          {/* Desktop: master-detail. Left = compact list; right = the selected case in full. */}
          {viewport !== 'narrow' && <div className="hidden lg:grid lg:grid-cols-[minmax(300px,380px)_1fr] lg:items-start lg:gap-4">
            <div className="max-h-[calc(100vh-150px)] divide-y divide-border overflow-y-auto pr-1">
              {filtered.map((c, i) => (
                <CaseRow
                  key={c.id}
                  c={c}
                  active={i === sel}
                  readOnly={showResolved}
                  checked={checked.has(c.id)}
                  onSelect={() => setSel(i)}
                  onCheck={() => setChecked((prev) => { const n = new Set(prev); if (n.has(c.id)) n.delete(c.id); else n.add(c.id); return n })}
                />
              ))}
            </div>
            <div className="sticky top-2">
              {selectedCase ? renderCard(selectedCase, sel) : (
                <EmptyState tone="admin" title="Select a case to review." />
              )}
            </div>
          </div>}
        </>
      )}
    </div>
  )
}
