'use client'

import { useState } from 'react'
import { X } from '@/components/ui/icons'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { useLanguage } from '@/context/language-context'
import { haptic } from '@/lib/haptics'
import type { DealKind } from '@/lib/service-deal'

/**
 * B — THE BUYER'S "I BOUGHT THIS" (owner, 2026-12-08: "both go now"). One quiet card above the composer, the review card's
 * shape, shown by the thread page only while the server offers it (`dealRequest === 'available'`), no review card or sale
 * question is open, and both people have written here (the seller's confirm needs that — the route refuses otherwise).
 * The tap POSTs /api/conversations/[id]/deal {action:'request'}: the server writes the buyer's "🙋 I bought this — please
 * confirm" line, which reaches the seller like any message; once they confirm, the existing review card opens ("Verified
 * buyer" for goods). ✕ hides it for this visit only.
 */
export function DealRequestPrompt({
  conversationId,
  listingId,
  kind,
  sellerName,
  onAsked,
  onDismiss,
  className,
}: {
  conversationId: string
  /** The listing the card was shown for — the route answers 409 listing_changed if the thread moved meanwhile. */
  listingId: string
  kind: DealKind
  sellerName: string
  /** Reload the thread: its next read says 'pending' and the card goes. */
  onAsked: () => void
  /** The ✕: the page may then offer the chat review in its place (A). */
  onDismiss?: () => void
  className?: string
}) {
  const { tr } = useLanguage()
  const [state, setState] = useState<'ask' | 'sending' | 'dismissed'>('ask')
  if (state === 'dismissed') return null

  // A replacer FUNCTION: a string replacement would read `$&` / `$$` in a shop's name as patterns.
  const named = (s: string) => s.replace('{seller}', () => sellerName)
  const question = kind === 'purchase' ? tr('Bought this from {seller}?', 'Bạn đã mua món này của {seller}?')
    : kind === 'rental' ? tr('Rented from {seller}?', 'Bạn đã thuê của {seller}?')
    : kind === 'lesson' ? tr('Had a lesson with {seller}?', 'Bạn đã học với {seller}?')
    : tr("Used {seller}'s service?", 'Bạn đã dùng dịch vụ của {seller}?')
  const action = kind === 'purchase' ? tr('I bought this', 'Tôi đã mua')
    : kind === 'rental' ? tr('I rented this', 'Tôi đã thuê')
    : kind === 'lesson' ? tr('I had a lesson', 'Tôi đã học')
    : tr('I used this service', 'Tôi đã dùng dịch vụ')

  const ask = async () => {
    if (state !== 'ask') return
    setState('sending')
    haptic()
    try {
      const res = await fetch(`/api/conversations/${conversationId}/deal`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ action: 'request', listingId }),
      })
      if (res.ok) {
        setState('dismissed')
        toast.success(named(tr('Asked {seller} to confirm — you can review them once they do.', 'Đã nhờ {seller} xác nhận — bạn có thể đánh giá khi họ xác nhận.')))
        onAsked()
        return
      }
      const err = (await res.json().catch(() => null))?.error as string | undefined
      if (err === 'too_few_messages') {
        setState('ask')
        toast.error(named(tr('Chat with {seller} here first — then ask again.', 'Hãy nhắn tin với {seller} tại đây trước — rồi thử lại.')))
        return
      }
      if (err === 'not_yet_requestable') {
        setState('dismissed')
        toast.error(tr('Your account is too new to ask yet — please try again in a few days.', 'Tài khoản của bạn còn quá mới — vui lòng thử lại sau vài ngày.'))
        return
      }
      if (err === 'listing_changed' || err === 'rate_limited') {
        setState('ask')
        toast.error(err === 'rate_limited'
          ? tr('Too many requests — please try again shortly.', 'Quá nhiều yêu cầu — vui lòng thử lại sau.')
          : tr('This chat is now about another listing — please try again.', 'Cuộc trò chuyện này giờ về một tin khác — vui lòng thử lại.'))
        onAsked()
        return
      }
      // Anything else cannot change by asking again (already confirmed or reviewed, a "No" on record, no confirms left, a
      // closed chat, a listing that cannot take one): the card goes, and the reload shows what stands.
      setState('dismissed')
      if (err !== 'already_confirmed' && err !== 'already_reviewed') toast.error(tr("This can't be asked from this chat now.", 'Hiện không thể gửi yêu cầu từ cuộc trò chuyện này.'))
      onAsked()
    } catch {
      setState('ask')
      toast.error(tr('Could not send — please try again.', 'Chưa gửi được — vui lòng thử lại.'))
    }
  }

  return (
    <div className={className}>
      <div className="flex items-center gap-2 rounded-2xl bg-tint px-3 py-2 duration-200 ease-out animate-in fade-in">
        <p className="min-w-0 flex-1 text-t-meta font-medium text-foreground [overflow-wrap:anywhere]">{named(question)}</p>
        <Button
          variant="outline"
          size="none"
          onClick={() => { void ask() }}
          loading={state === 'sending'}
          className="relative shrink-0 tap-44 rounded-full px-3 py-1.5 text-t-meta font-bold"
        >
          {action}
        </Button>
        <IconButton
          size="xs"
          onClick={() => { setState('dismissed'); onDismiss?.() }}
          aria-label={tr('Dismiss', 'Đóng')}
          className="h-auto w-auto p-1 text-ink-4 transition-colors hover:text-foreground"
        >
          <X className="h-3.5 w-3.5" />
        </IconButton>
      </div>
    </div>
  )
}
