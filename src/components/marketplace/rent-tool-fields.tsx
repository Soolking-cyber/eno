'use client'

import { useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { fillBilingual } from '@/components/marketplace/bilingual'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Radio, RadioGroup } from '@/components/ui/radio-group'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { groupVnd, moneyLocale } from '@/lib/vnd'
import type { Field, FieldError } from '@/lib/rent-tools/calc'

/**
 * The tools' form fields (the four rent tools, and the generated tools' Number and Choice fields below): a real <label> for every control (never a placeholder for one), the error under its field
 * and wired to it (`aria-describedby`, `aria-invalid`), and an amount regrouped on blur ("15tr" → "15,000,000") so the
 * reader sees how it was read.
 * ⛔ A FIELD'S ERROR IS SHOWN ONLY ONCE THE READER HAS LEFT IT, AND HIDDEN AGAIN WHILE THEY EDIT IT (gate round 2): shown
 * on every keystroke, "8" then "85" each announced "add a unit" (the error is role="alert") before the "tr" was typed.
 * A tap selects what is in the field: it starts filled, and typing over it must not need the old figure deleted first (owner 2027-01-03).
 * `useFieldPhase` keeps that state; a fresh page is never a wall of red, and nothing is announced mid-typing.
 */
export function useFieldPhase() {
  const [phase, setPhase] = useState<Record<string, 'editing' | 'left'>>({})
  return {
    /** Has the reader left this field (and not come back to it)? Only then is its error printed. */
    shown: (id: string) => phase[id] === 'left',
    onEnter: (id: string) => () => setPhase((s) => ({ ...s, [id]: 'editing' })),
    onLeave: (id: string) => () => setPhase((s) => ({ ...s, [id]: 'left' })),
  }
}

export function useFieldErrors() {
  const { tr } = useLanguage()
  return (e: FieldError, kind: 'money' | 'months'): string => {
    switch (e) {
      case 'empty': return kind === 'money' ? tr('Enter an amount.', 'Hãy nhập số tiền.') : tr('Enter a number of months.', 'Hãy nhập số tháng.')
      case 'zero': return kind === 'money' ? tr('Enter an amount above 0.', 'Hãy nhập số tiền lớn hơn 0.') : tr('Enter at least 1 month.', 'Hãy nhập ít nhất 1 tháng.')
      case 'negative': return tr('This cannot be negative.', 'Không thể là số âm.')
      case 'tooLarge': return tr('That is too large to be right. Check the number of zeros.', 'Số này quá lớn. Hãy kiểm tra lại số chữ số 0.')
      case 'noUnit': return tr('Add a unit (500k, 15tr) or write the full amount (500000).', 'Thêm đơn vị (500k, 15tr) hoặc ghi đủ số (500000).')
      case 'ambiguous': return tr('This can be read two ways. Write the full amount, e.g. 15500000.', 'Số này có thể hiểu theo hai cách. Hãy ghi đủ số, ví dụ 15500000.')
      case 'notWhole': return kind === 'months' ? tr('Use whole months (or halves for a deposit).', 'Dùng số tháng tròn (tiền cọc có thể là nửa tháng).') : tr('Enter a whole amount.', 'Hãy nhập số tròn.')
      default: return kind === 'money' ? tr('Enter an amount in đồng, e.g. 15000000 or 15tr.', 'Nhập số tiền bằng đồng, ví dụ 15000000 hoặc 15tr.') : tr('Enter a number of months, e.g. 1 or 2.', 'Nhập số tháng, ví dụ 1 hoặc 2.')
    }
  }
}

/**
 * What the result area says while there is no result: the tool's own "enter …" line when the first field that does not
 * read is simply empty (`empty`: only the tool's key fields count as that); the name of that field once its error is
 * shown; and while it is still being typed, a neutral line — never "enter the rent" beside a rent that is already there,
 * and never a field's error before the field's own line says it. `fields` in form order.
 */
export function useWaitingLine() {
  const { tr } = useLanguage()
  return (enterLine: string, fields: readonly { label: string; read: Field<number>; empty: boolean; shown: boolean }[]): string => {
    const first = fields.find((f) => !f.read.ok)
    if (!first || first.empty) return enterLine
    if (!first.shown) return tr('The result appears once every figure reads.', 'Kết quả sẽ hiện khi mọi ô đều hợp lệ.')
    const en = 'Check “{field}” to see the result.'
    return fillBilingual(tr('Check “{field}” to see the result.', 'Hãy kiểm tra ô “{field}” để xem kết quả.'), en, { field: first.label })
  }
}

/**
 * Entering a field selects its figure, except on the way back from another tab or app: the browser fires blur and focus then too, and the
 * next key would wipe a half-typed figure. On that blur the field is still the page's active element, which is how the two are told apart.
 */
const away = new WeakSet<HTMLInputElement>()
const markAway = (el: HTMLInputElement) => { if (document.activeElement === el) away.add(el) }
const selectOnEntry = (el: HTMLInputElement) => { if (!away.delete(el)) el.select() }

type Props = {
  id: string
  label: string
  value: string
  onChange: (v: string) => void
  /** The field as read; `shown` (useFieldPhase) decides whether its error is printed yet. */
  read: Field<number>
  shown: boolean
  onEnter: () => void
  onLeave: () => void
  hint?: string
  /**
   * The error to print instead of the one `read.error` names: a generated tool's range ("Enter a value from 1 to 24"), which
   * the rent tools' fixed messages cannot say. Unset, the field says what it always said.
   */
  message?: string
}

function FieldShell({ id, label, hint, error, children }: { id: string; label: string; hint?: string; error: string | null; children: React.ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <Label htmlFor={id} className="text-sm font-bold leading-5 text-foreground">{label}</Label>
      {children}
      {hint && !error && <p id={`${id}-hint`} className="text-t-meta text-body">{hint}</p>}
      {error && <p id={`${id}-err`} className="text-t-meta text-destructive" role="alert">{error}</p>}
    </div>
  )
}

/** A read amount written back into its field: grouped, with its "đ" when the figure alone would be refused (under 1.000). */
export function regroup(value: number, locale: 'en' | 'vi'): string {
  const grouped = groupVnd(String(value), locale)
  return value < 1000 ? `${grouped} đ` : grouped
}

export function MoneyField({ id, label, value, onChange, read, shown, onEnter, onLeave, hint, message: override }: Props) {
  const { lang } = useLanguage()
  const message = useFieldErrors()
  const error = shown && !read.ok ? override ?? message(read.error, 'money') : null
  return (
    <FieldShell id={id} label={label} hint={hint} error={error}>
      <div className="relative">
        <Input
          id={id}
          type="text"
          // ⛔ "text", NOT "numeric" (gate round 2): iOS gives "numeric" a digits-only pad, and the shorthand the page
          // advertises (15tr, 500k, 1,5 tỷ) cannot be typed on it.
          inputMode="text"
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onFocus={(e) => { selectOnEntry(e.target); onEnter() }}
          onBlur={(e) => {
            markAway(e.target)
            // Regroup what was read, so "15tr" visibly becomes 15,000,000 (15.000.000 in Vietnamese). ⛔ Under 1.000 the "đ"
            // stays: a bare "500" has no unit and is refused, so "500đ" must not become "500" on the way out of the field.
            if (read.ok && read.value > 0) onChange(regroup(read.value, moneyLocale(lang)))
            onLeave()
          }}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-err` : hint ? `${id}-hint` : undefined}
          className="pr-10 text-base"
        />
        <span aria-hidden className="pointer-events-none absolute inset-y-0 right-4 flex items-center text-base text-muted-foreground">đ</span>
      </div>
    </FieldShell>
  )
}

export function MonthsField({ id, label, value, onChange, read, shown, onEnter, onLeave, hint, halves, message: override }: Props & { halves?: boolean }) {
  const message = useFieldErrors()
  const error = shown && !read.ok ? override ?? message(read.error, 'months') : null
  return (
    <FieldShell id={id} label={label} hint={hint} error={error}>
      <Input
        id={id}
        type="text"
        inputMode={halves ? 'decimal' : 'numeric'}
        autoComplete="off"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onFocus={(e) => { selectOnEntry(e.target); onEnter() }}
        onBlur={(e) => { markAway(e.target); onLeave() }}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? `${id}-err` : hint ? `${id}-hint` : undefined}
        className="text-base"
      />
    </FieldShell>
  )
}

/**
 * A plain number for a generated tool (src/app/[lang]/tools/[slug]): a count, a rate, a percent (`suffix` "%"). Its errors come
 * whole from the caller, which knows the tool's range; `regroup` writes the figure back as it was read when the reader leaves.
 */
export function NumberField({ id, label, value, onChange, read, shown, onEnter, onLeave, hint, message, suffix, regroup: rewrite, negative }: Omit<Props, 'message'> & { message: string; suffix?: string; regroup?: (v: number) => string; negative?: boolean }) {
  const error = shown && !read.ok ? message : null
  return (
    <FieldShell id={id} label={label} hint={hint} error={error}>
      <div className="relative">
        <Input
          id={id}
          type="text"
          // "decimal", not "numeric": a rate has a decimal point, and iOS's numeric pad has none. A range that goes below 0 gets the
          // full keyboard instead: iOS's decimal pad has no minus key (Opus gate 2026-11-23).
          inputMode={negative ? 'text' : 'decimal'}
          autoComplete="off"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onFocus={(e) => { selectOnEntry(e.target); onEnter() }}
          onBlur={(e) => {
            markAway(e.target)
            if (read.ok && rewrite) onChange(rewrite(read.value))
            onLeave()
          }}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-err` : hint ? `${id}-hint` : undefined}
          className={suffix ? 'pr-10 text-base' : 'text-base'}
        />
        {suffix && <span aria-hidden className="pointer-events-none absolute inset-y-0 right-4 flex items-center text-base text-muted-foreground">{suffix}</span>}
      </div>
    </FieldShell>
  )
}

/**
 * One of a few fixed answers, for a generated tool: Base UI's radio group (role="radiogroup", one tab stop, arrow keys) named by
 * a real <label> through aria-labelledby, each choice a radio named by its own words.
 */
export function ChoiceField({ id, label, value, onChange, choices, hint }: { id: string; label: string; value: string; onChange: (v: string) => void; choices: readonly { value: string; label: string }[]; hint?: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <Label id={`${id}-label`} className="text-sm font-bold leading-5 text-foreground">{label}</Label>
      <RadioGroup value={value} onValueChange={onChange} aria-labelledby={`${id}-label`} aria-describedby={hint ? `${id}-hint` : undefined} className="flex flex-wrap gap-2">
        {choices.map((c) => (
          // The picked one is the selected grey under ink, as on the onboarding cards (owner, 2026-11-17: "Grey everywhere"); the rest carry the
          // site's resting chip tint, so they read as choices and not as plain words.
          <Radio key={c.value} value={c.value} className={c.value === value ? 'rounded-full bg-line-strong px-3.5 py-2 text-base text-foreground' : 'rounded-full bg-tint px-3.5 py-2 text-base text-body hover:bg-muted'}>
            {c.label}
          </Radio>
        ))}
      </RadioGroup>
      {hint && <p id={`${id}-hint`} className="text-t-meta text-body">{hint}</p>}
    </div>
  )
}

/**
 * One of many fixed answers (a district, a phone model: too many for radio chips): Base UI's select, named by a real <label>
 * through aria-labelledby. `items` lets the trigger print the picked answer's words in the server HTML.
 */
export function SelectField({ id, label, value, onChange, choices, hint }: { id: string; label: string; value: string; onChange: (v: string) => void; choices: readonly { value: string; label: string }[]; hint?: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <Label id={`${id}-label`} htmlFor={id} className="text-sm font-bold leading-5 text-foreground">{label}</Label>
      <Select value={value} onValueChange={(v) => onChange(String(v ?? ''))} items={choices.map((c) => ({ value: c.value, label: c.label }))}>
        <SelectTrigger id={id} aria-labelledby={`${id}-label`} aria-describedby={hint ? `${id}-hint` : undefined} className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {choices.map((c) => <SelectItem key={c.value} value={c.value}>{c.label}</SelectItem>)}
        </SelectContent>
      </Select>
      {hint && <p id={`${id}-hint`} className="text-t-meta text-body">{hint}</p>}
    </div>
  )
}

/** The result area: announced politely as it changes, a tint well like the formula's. */
export function ResultWell({ children }: { children: React.ReactNode }) {
  return (
    <div className="mt-6 rounded-2xl bg-tint px-4 py-4" aria-live="polite">
      {children}
    </div>
  )
}
