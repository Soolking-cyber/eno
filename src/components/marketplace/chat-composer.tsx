'use client'

import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react'
import { cn } from '@/lib/utils'
import { isComposingEnter } from '@/lib/ime-enter'

// A chat composer built on contenteditable INSTEAD of <textarea> for one reason:
// iOS attaches the native keyboard "Form Assistant" bar (‹ › prev/next + Done) to
// FORM CONTROLS (<input>/<textarea>) only. A contenteditable is not a form control,
// so WebKit never shows that bar — the whole thing disappears in Safari AND in a
// standalone PWA (same engine). This is the WhatsApp Web / Messenger approach.
//
// The element is UNCONTROLLED while typing (React does not re-write its content on
// each keystroke — that jumps the caret). We read innerText out on `input` and lift
// it via onChange; we only write the DOM back on EXTERNAL changes (quick-reply
// insert, post-send clear), which we tell apart with `lastEmitted`.

export interface ChatComposerHandle {
  /** Focus the field. Call this SYNCHRONOUSLY inside a tap handler — iOS only opens
   *  the keyboard when focus happens in the same call stack as the user's touch. */
  focus: () => void
  /** Empty the field (also fires onChange('')). */
  clear: () => void
  /** Read the current plain-text value straight from the DOM. */
  getValue: () => string
  /** Replace the content with `text`, focus synchronously, and put the caret at the
   *  end. Use this for quick-reply chips so the keyboard opens on the same tap. */
  insert: (text: string) => void
}

interface ChatComposerProps {
  value: string
  onChange: (value: string) => void
  onSend: () => void
  placeholder?: string
  ariaLabel?: string
  className?: string
  /** Tailwind max-height cap before the field starts scrolling. Default max-h-28. */
  maxHeightClass?: string
  spellCheck?: boolean
  onFocus?: () => void
  onBlur?: () => void
}

/** Put the caret at the very end of an element's contents. */
function placeCaretAtEnd(el: HTMLElement) {
  const range = document.createRange()
  range.selectNodeContents(el)
  range.collapse(false) // false = collapse to end
  const sel = window.getSelection()
  sel?.removeAllRanges()
  sel?.addRange(range)
}

export const ChatComposer = forwardRef<ChatComposerHandle, ChatComposerProps>(
  function ChatComposer(
    {
      value,
      onChange,
      onSend,
      placeholder,
      ariaLabel,
      className,
      maxHeightClass = 'max-h-28',
      spellCheck = true,
      onFocus,
      onBlur,
    },
    handleRef,
  ) {
    const elRef = useRef<HTMLDivElement>(null)
    // The last value WE emitted via onChange. Lets the external-sync effect tell an
    // echo of our own typing (skip — no DOM write, no caret jump) from a genuine
    // outside change (write the DOM). Sentinel forces the first mount write.
    const lastEmittedRef = useRef<string>('\u0000')
    // True between compositionstart and compositionend (Vietnamese Telex/VNI, etc.).
    const composingRef = useRef(false)
    // Keep the latest callbacks in refs so the handlers never go stale and we never
    // have to re-bind listeners.
    const onChangeRef = useRef(onChange)
    const onSendRef = useRef(onSend)
    onChangeRef.current = onChange
    onSendRef.current = onSend

    const [empty, setEmpty] = useState(() => value.length === 0)

    // Read innerText (normalizes <br>/blocks to \n, respects white-space:pre-wrap),
    // publish it, and refresh the placeholder + empty state.
    const emit = (v: string) => {
      lastEmittedRef.current = v
      setEmpty(v === '' || v === '\n')
      onChangeRef.current(v)
    }

    const handleInput = () => {
      const el = elRef.current
      if (!el) return
      emit(el.innerText)
    }

    const insertLineBreak = () => {
      const el = elRef.current
      if (!el) return
      // execCommand is deprecated but is still the ONLY reliable way to insert a line
      // break in a contenteditable across WebKit — a bare "\n" text node at the very
      // end stays visually invisible in Safari. It also keeps native undo intact.
      const ok = document.execCommand('insertLineBreak')
      if (!ok) {
        const sel = window.getSelection()
        if (sel && sel.rangeCount) {
          const range = sel.getRangeAt(0)
          range.deleteContents()
          const node = document.createTextNode('\n')
          range.insertNode(node)
          range.setStartAfter(node)
          range.setEndAfter(node)
          sel.removeAllRanges()
          sel.addRange(range)
        }
      }
      handleInput()
    }

    // Enter → send, Shift+Enter → newline, but NEVER while an IME composition is in
    // flight (that Enter is committing Vietnamese input, not sending).
    const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
      if (e.key !== 'Enter') return
      if (composingRef.current || isComposingEnter(e)) return
      if (e.shiftKey) {
        e.preventDefault()
        insertLineBreak()
      } else {
        e.preventDefault()
        onSendRef.current()
      }
    }

    // Paste PLAIN TEXT only — strip all formatting/HTML.
    const handlePaste = (e: React.ClipboardEvent<HTMLDivElement>) => {
      e.preventDefault()
      const text = e.clipboardData.getData('text/plain')
      if (!text) return
      const ok = document.execCommand('insertText', false, text)
      if (!ok) {
        const sel = window.getSelection()
        if (sel && sel.rangeCount) {
          const range = sel.getRangeAt(0)
          range.deleteContents()
          const node = document.createTextNode(text)
          range.insertNode(node)
          range.setStartAfter(node)
          range.setEndAfter(node)
          sel.removeAllRanges()
          sel.addRange(range)
        }
      }
      handleInput()
    }

    // Imperative API for the send flow + quick-reply chips.
    useImperativeHandle(
      handleRef,
      (): ChatComposerHandle => ({
        focus: () => elRef.current?.focus(),
        getValue: () => elRef.current?.innerText ?? '',
        clear: () => {
          const el = elRef.current
          if (!el) return
          el.innerText = ''
          emit('')
        },
        insert: (text: string) => {
          const el = elRef.current
          if (!el) return
          el.focus() // synchronous — must stay inside the tap gesture (iOS keyboard)
          el.innerText = text
          placeCaretAtEnd(el)
          emit(text)
        },
      }),
      [],
    )

    // Sync EXTERNAL value changes into the DOM (quick-reply insert done via setState,
    // post-send clear, restored draft). Skips echoes of our own typing so the caret
    // never jumps mid-composition.
    useEffect(() => {
      const el = elRef.current
      if (!el) return
      if (value === lastEmittedRef.current) return // our own onChange came back around
      if (value === el.innerText) {
        lastEmittedRef.current = value
        return
      }
      el.innerText = value
      lastEmittedRef.current = value
      setEmpty(value === '' || value === '\n')
      if (document.activeElement === el) placeCaretAtEnd(el)
    }, [value])

    return (
      <div className="relative min-w-0 flex-1">
        {empty && placeholder && (
          <span
            aria-hidden
            /* text-base (16px) — iOS auto-zooms the page when a focused field's font is under 16px, which is exactly the
               "zooms in on tap" bug — and on a desktop too since 2026-11-07, as the field and the bubbles. */
            className="pointer-events-none absolute inset-0 select-none border border-transparent px-3.5 py-2.5 text-base leading-relaxed text-ink-4"
          >
            {placeholder}
          </span>
        )}
        <div
          ref={elRef}
          role="textbox"
          aria-multiline="true"
          aria-label={ariaLabel ?? placeholder}
          contentEditable
          suppressContentEditableWarning
          translate="no"
          enterKeyHint="send"
          inputMode="text"
          autoCorrect="off"
          autoCapitalize="sentences"
          spellCheck={spellCheck}
          onInput={handleInput}
          onKeyDown={handleKeyDown}
          onPaste={handlePaste}
          onCompositionStart={() => { composingRef.current = true }}
          onCompositionEnd={() => {
            composingRef.current = false
            handleInput() // some WebKit builds fire input BEFORE compositionend
          }}
          onFocus={onFocus}
          onBlur={onBlur}
          className={cn(
            // text-base (16px): any focused field under 16px makes iOS auto-zoom the page. A desktop
            // writes at 16px too since 2026-11-07, the size its bubbles read at (chat-parts.tsx).
            // bg-card fill so the input reads as a distinct "lighter" bar on the flat message canvas.
            'w-full whitespace-pre-wrap break-words rounded-2xl border border-line-strong bg-card px-3.5 py-2.5 text-base leading-relaxed outline-none',
            'min-h-[2.625rem] overflow-y-auto', // ~one line tall; grows then scrolls
            'focus:border-brand focus:ring-2 focus:ring-brand/20',
            '[-webkit-user-select:text] [user-select:text]', // guarantee editability on iOS
            maxHeightClass,
            className,
          )}
        />
      </div>
    )
  },
)
