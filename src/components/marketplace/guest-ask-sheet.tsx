'use client'

import { useId, useRef, useState, type FormEvent, type RefObject } from 'react'
import Image from 'next/image'
import { Button } from '@/components/ui/button'
import { CloseButton } from '@/components/ui/close-button'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { Drawer, DrawerContent, DrawerTitle } from '@/components/ui/drawer'
import { Input } from '@/components/ui/input'
import { useLanguage } from '@/context/language-context'
import { useIsPhone } from '@/hooks/use-is-phone'
import { fillTemplate } from '@/lib/i18n/placeholders'
import { returnFocusTo } from '@/lib/return-focus'
import { guestQuestions, type GuestQuestionKind } from '@/lib/guest-questions'
import { cn } from '@/lib/utils'

/** A stored question is refused past this (pending-intent.ts parseIntent). */
const MAX_QUESTION = 500

/**
 * A GUEST ASKS FIRST AND SIGNS IN AFTER (owner, 2026-12-23, hub question 58). Chat now opens this for a guest: four ready
 * questions (src/lib/guest-questions.ts), a field to write one, Send. Send hands the words to the composer, which opens the
 * sign-in; nothing is sent from here.
 * A bottom sheet on a phone, a dialog from sm. Its chunk is asked for on the press (contact-composer.tsx).
 */
export function GuestAskSheet({ open, onOpenChange, kind, sellerName, listingImage, onSend, control }: {
  open: boolean
  onOpenChange: (open: boolean) => void
  kind: GuestQuestionKind
  sellerName?: string
  listingImage?: string | null
  /** The question to send, trimmed and never empty. */
  onSend: (question: string) => void
  /** Chat now: where focus goes when the sheet is closed without sending. */
  control?: RefObject<HTMLElement | null>
}) {
  const { tr } = useLanguage()
  const isPhone = useIsPhone()
  const titleId = useId()
  const questions = guestQuestions(kind, tr)
  const [picked, setPicked] = useState(0)
  const [own, setOwn] = useState('')
  const typed = own.trim()
  // Send opens the sign-in card over this: the card takes the focus, so this close must not pull it back.
  const handingOff = useRef(false)
  const finalFocus = returnFocusTo(control, handingOff)

  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (handingOff.current) return // the sheet is already leaving
    handingOff.current = true
    onSend(typed || questions[picked])
  }

  const title = fillTemplate(tr('Ask {seller}', 'Hỏi {seller}'), 'Ask {seller}', { seller: sellerName || tr('the seller', 'người bán') })
  const head = (Title: typeof DrawerTitle | typeof DialogTitle) => (
    <div className="flex items-center gap-3 pr-8">
      {listingImage && <Image src={listingImage} alt="" width={48} height={48} className="size-12 shrink-0 rounded-lg object-cover" />}
      <Title id={titleId} className="line-clamp-2 min-w-0 text-lg font-bold leading-snug text-foreground">{title}</Title>
    </div>
  )
  const body = (
    <form onSubmit={submit} className="mt-4 flex flex-col gap-2">
      <div role="group" aria-labelledby={titleId} className="flex flex-col gap-2">
        {questions.map((q, i) => {
          const on = !typed && picked === i
          return (
            <Button
              key={q}
              type="button"
              variant="bare"
              size="none"
              aria-pressed={on}
              onClick={() => { setPicked(i); setOwn('') }}
              className={cn('min-h-11 w-full justify-start whitespace-normal rounded-xl px-4 py-2.5 text-left text-base text-foreground cursor-pointer', on ? 'bg-line-strong font-bold' : 'bg-muted font-medium hover:bg-secondary')}
            >
              {q}
            </Button>
          )
        })}
      </div>
      <Input
        value={own}
        onChange={(e) => setOwn(e.target.value)}
        maxLength={MAX_QUESTION}
        enterKeyHint="send"
        placeholder={tr('Write your own', 'Tự viết câu hỏi')}
        aria-label={tr('Write your own', 'Tự viết câu hỏi')}
        className="h-11 rounded-xl px-4 text-base"
      />
      <Button type="submit" variant="cta" size="none" className="mt-2 min-h-12 w-full rounded-xl text-base">{tr('Send', 'Gửi')}</Button>
    </form>
  )

  if (isPhone) {
    return (
      <Drawer open={open} onOpenChange={onOpenChange}>
        <DrawerContent finalFocus={finalFocus} data-guest-ask="">
          <div className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pt-4 pb-[max(1rem,env(safe-area-inset-bottom))]">
            {head(DrawerTitle)}
            <CloseButton size="2xs" onClick={() => onOpenChange(false)} className="absolute right-4 top-4 hover:bg-muted" />
            {body}
          </div>
        </DrawerContent>
      </Drawer>
    )
  }
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent finalFocus={finalFocus} data-guest-ask="" className="max-h-[calc(100dvh-2rem)] w-full max-w-[min(26rem,calc(100%-1.5rem))] gap-0 overflow-y-auto overscroll-contain rounded-2xl p-6 shadow-overlay sm:max-w-[26rem]">
        {head(DialogTitle)}
        {body}
      </DialogContent>
    </Dialog>
  )
}
