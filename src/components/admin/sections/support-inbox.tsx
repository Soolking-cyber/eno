'use client'

import { useEffect, useRef, useState } from 'react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { isComposingEnter } from '@/lib/ime-enter'

export type SupportThreadRow = {
  id: string
  who: string
  /** E.164 without '+', as Meta sends it. null = this thread never came from WhatsApp. */
  waId: string | null
  lastInboundAt: string | null
  preview: string
  /** The newest message is ours, so the list says "You:". */
  answered: boolean
  lastAt: string | null
  unread: number
}

/**
 * ⚠️ `fromCustomer`, NOT `mine`. The wire's `mine` answers "did THIS session send it", which on a
 * shared desk turns a colleague's earlier reply into a customer message. The page computes this
 * against `buyerProfileId` instead — see the note there.
 */
export type SupportMsg = { id: string; fromCustomer: boolean; body: string; deleted: boolean; createdAt: string }

const WINDOW_MS = 24 * 60 * 60 * 1000

/** "14:46" today, "12 Dec 26" before that; Vietnam's clock, so the server and the browser print the same. */
function when(iso: string | null): string {
  if (!iso) return ''
  const d = new Date(iso)
  const day = (x: Date) => x.toLocaleDateString('en-GB', { timeZone: 'Asia/Ho_Chi_Minh', day: 'numeric', month: 'short', year: '2-digit' })
  return day(d) === day(new Date()) ? d.toLocaleTimeString('en-GB', { timeZone: 'Asia/Ho_Chi_Minh', hour: '2-digit', minute: '2-digit' }) : day(d)
}

/**
 * The list and the open thread. ⛔ THE LIST STAYS MOUNTED WHEN THE THREAD CHANGES (owner, 2026-12-24: "it jumps every time i
 * pick a conversation"): only SupportThreadPane is keyed on the id, so the list keeps its scroll, and both panels have one
 * fixed height. On a phone the open thread takes the list's place, with a link back.
 * Admin chrome is EN-only by convention (CLAUDE.md), so nothing here goes through tr().
 */
export function SupportInbox({ tab, rows, open, messages }: { tab: 'inbox' | 'sent'; rows: SupportThreadRow[]; open: SupportThreadRow | null; messages: SupportMsg[] }) {
  const router = useRouter()
  const base = tab === 'sent' ? '/admin/support?tab=sent' : '/admin/support'

  /**
   * ⚠️ REFETCH WHEN THE TAB COMES BACK, rather than polling or opening a realtime socket. An
   * operator leaves this open all day; a socket per operator buys seconds on a queue measured in
   * minutes, and a timer runs against the database forever for the same. `router.refresh()` re-runs
   * the server component, so the list, the badges and the transcript all move together.
   */
  useEffect(() => {
    const onVisible = () => { if (document.visibilityState === 'visible') router.refresh() }
    document.addEventListener('visibilitychange', onVisible)
    return () => document.removeEventListener('visibilitychange', onVisible)
  }, [router])

  if (!rows.length && !open) {
    return <Card className="p-6 text-sm text-muted-foreground">{tab === 'sent' ? 'Everyone we wrote to has answered.' : 'Nobody has written to support yet.'}</Card>
  }

  return (
    <div className="grid grid-cols-1 gap-4 lg:grid-cols-[22rem_1fr]">
      <Card className={`h-[70vh] overflow-y-auto overscroll-contain p-0 ${open ? 'hidden lg:block' : ''}`}>
        <ul className="divide-y divide-border">
          {rows.map((r) => (
            <li key={r.id}>
              <Link
                href={`${base}${tab === 'sent' ? '&' : '?'}t=${r.id}`}
                aria-current={r.id === open?.id ? 'true' : undefined}
                scroll={false}
                /**
                 * ⛔ `prefetch={false}` OR THE LIST MARKS ITSELF READ. Opening a thread is what
                 * clears the desk's unread, and that happens while the SERVER COMPONENT renders —
                 * so a prefetch, which renders the target route without anyone opening it, would
                 * silently zero the unread of every thread that merely scrolled into view. The
                 * queue would look handled while nobody had read a word: exactly the failure this
                 * page was built to end, reintroduced through the router.
                 */
                prefetch={false}
                className={`flex w-full flex-col items-start gap-0.5 px-4 py-3 text-left transition-colors hover:bg-muted ${r.id === open?.id ? 'bg-muted' : ''}`}
              >
                <span className="flex w-full items-center gap-2">
                  <span className="truncate font-semibold text-foreground">{r.who}</span>
                  <span className="ml-auto shrink-0 text-2xs text-muted-foreground">{when(r.lastAt)}</span>
                  {r.unread > 0 && <span className="shrink-0 rounded-full bg-accent px-1.5 text-2xs font-bold text-accent-foreground">{r.unread}</span>}
                </span>
                <span className={`line-clamp-1 text-xs ${r.unread > 0 ? 'font-semibold text-foreground' : 'text-muted-foreground'}`}>
                  {r.answered ? 'You: ' : ''}{r.preview}
                </span>
                {r.waId && <span className="text-2xs text-muted-foreground">WhatsApp +{r.waId}</span>}
              </Link>
            </li>
          ))}
        </ul>
      </Card>

      {open ? <SupportThreadPane key={open.id} open={open} messages={messages} base={base} /> : (
        <Card className="hidden h-[70vh] items-center justify-center p-6 text-sm text-muted-foreground lg:flex">
          Pick a conversation to read it.
        </Card>
      )}
    </div>
  )
}

/**
 * ⛔ THIS COMPONENT HOLDS THE DRAFT, AND IT MUST BE KEYED ON THE THREAD ID. Selection is a <Link>, a SOFT navigation inside
 * one route segment: without the key React keeps `useState`, so a reply typed to A is still in the box when B is opened,
 * and Enter sends it to B over WhatsApp.
 */
function SupportThreadPane({ open, messages, base }: { open: SupportThreadRow; messages: SupportMsg[]; base: string }) {
  const router = useRouter()
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const logRef = useRef<HTMLDivElement>(null)

  // ⛔ Scroll the transcript itself, never scrollIntoView: that also scrolls the whole page, which was the jump.
  useEffect(() => { const el = logRef.current; if (el) el.scrollTop = el.scrollHeight }, [messages])

  const send = async () => {
    const body = text.trim()
    if (!body || busy) return
    setBusy(true); setErr(null)
    try {
      const res = await fetch(`/api/conversations/${open.id}/messages`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ body }),
      })
      if (!res.ok) {
        const j = await res.json().catch(() => ({})) as { error?: string }
        setErr(j.error === 'forbidden'
          ? 'This account is not on ADMIN_EMAILS for this edition.'
          : `Send failed (${j.error ?? res.status})`)
        return
      }
      setText('')
      router.refresh()
    } catch { setErr('Send failed') } finally { setBusy(false) }
  }

  // Advisory only — Meta measures its own window on its own clock. See the note in the page.
  const windowClosed = !!open.lastInboundAt && Date.now() - Date.parse(open.lastInboundAt) > WINDOW_MS

  return (
    <Card className="flex h-[70vh] flex-col p-0">
      <div className="border-b border-border px-4 py-3">
        <Link href={base} scroll={false} className="text-sm font-semibold text-accent-foreground lg:hidden">Back to all</Link>
        <div className="font-semibold text-foreground">{open.who}</div>
        <div className="text-2xs font-semibold uppercase tracking-wider text-muted-foreground">
          {open.waId ? `WhatsApp +${open.waId}` : 'In-app only — a reply stays in the app'}
        </div>
      </div>

      <div ref={logRef} className="min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-contain px-4 py-3">
        {messages.map((m) => (
          <div
            key={m.id}
            className={`max-w-[75%] whitespace-pre-line rounded-2xl px-3 py-2 text-sm [overflow-wrap:anywhere] ${m.fromCustomer ? 'bg-muted text-foreground' : 'ml-auto bg-accent text-accent-foreground'}`}
          >
            {m.deleted ? <em className="text-muted-foreground">removed</em> : m.body}
          </div>
        ))}
      </div>

      {windowClosed && (
        <div className="border-t border-border px-4 py-2 text-xs text-foreground">
          Their last WhatsApp message was over 24 hours ago. WhatsApp refuses free text outside that
          window, so this reply will land in the app but probably not on their phone.
        </div>
      )}
      {err && <div className="border-t border-border px-4 py-2 text-xs text-destructive">{err}</div>}

      <div className="flex items-end gap-2 border-t border-border p-3">
        <textarea
          value={text}
          onChange={(e) => setText(e.target.value)}
          /**
           * ⚠️ `isComposing` OR VIETNAMESE TYPING IS BROKEN. Telex/VNI compose a tone mark
           * across keystrokes, and Enter is how an IME COMMITS the syllable — sending on it
           * would fire mid-word and post a half-typed reply to a customer.
           */
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey && !isComposingEnter(e)) { e.preventDefault(); void send() }
          }}
          rows={2}
          placeholder="Reply…"
          className="min-h-[2.5rem] flex-1 resize-none rounded-xl border border-border bg-background px-3 py-2 text-sm text-foreground outline-none focus-visible:border-accent"
        />
        <Button onClick={() => void send()} disabled={busy || !text.trim()}>{busy ? 'Sending…' : 'Send'}</Button>
      </div>
    </Card>
  )
}
