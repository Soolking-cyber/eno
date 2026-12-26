'use client'

// Presentational pieces of the PostWizard, moved out verbatim to keep post-wizard.tsx focused
// on flow/state. All pure (props in, JSX out), hoisted to module scope so React keeps stable
// component identity across the wizard's frequent re-renders (a keystroke must not remount
// these subtrees). No behaviour change from the in-file versions.

import { useEffect, useId, useRef } from 'react'
import { Cog, Ellipsis, ImagePlus } from '@/components/ui/icons'
import { cn } from '@/lib/utils'
import { STROKE_DISPLAY, STROKE_UI } from '@/lib/icon-tokens'
import { Button } from '@/components/ui/button'
import { Alert } from '@/components/ui/alert'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from '@/components/ui/alert-dialog'
import {
  Field as UiField,
  FieldLabel,
  FieldDescription,
  FieldError,
} from '@/components/ui/field'
import { useLanguage } from '@/context/language-context'
// CategoryIcon needs the registry; CategoryGlyphArt does not — take each from where it lives so
// a route that only draws glyphs never pulls the 99-icon map (see category-glyph.tsx).
import { CategoryIcon } from './category-icons'
import { CategoryGlyphArt } from './category-glyph'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { scrollBehavior } from '@/lib/reduced-motion'

/**
 * "Draft restored" — INLINE, at the top of the form (si-10). It used to be a toast, which on a phone
 * landed mid-screen over the "Add photos" tile — the very tile it was asking the seller to tap — and
 * offered no way to start over. Here it says what came back (the photo half included), and "Discard"
 * empties the form. Kept generic so the "Continue your draft?" card (C5) can reuse it.
 * ui/alert (the canon's callout), flat tint, `role="status"`: it reports what came back, it is not an
 * error — the primitive defaults to role="alert", and props override it.
 * ⚠️ "DISCARD" ASKS FIRST. It wipes the text AND the photos kept on this device, one tap away from
 * "Keep" — so it opens ui/alert-dialog, the canon's destructive confirm, rather than acting at once.
 */
export function DraftNotice({
  photosKept,
  askPhotos,
  onDiscard,
  onDismiss,
  t,
}: {
  /** Photos brought back from IndexedDB with the text. */
  photosKept: number
  /** The draft had photos and none came back (private window, quota, another device): ask for them. */
  askPhotos: boolean
  onDiscard: () => void
  onDismiss: () => void
  t: (vi: string, en: string) => string
}) {
  // The count sits OUTSIDE t() (gen-ui-strings harvests literal pairs only), and the line is built as a
  // variable, not a JSX template literal (react/jsx-no-literals).
  const keptLine = `${t('Ảnh đã giữ lại', 'Photos kept')}: ${photosKept}`
  return (
    <Alert role="status" appearance="flat" size="md" className="max-w-xl" title={t('Đã khôi phục bản nháp', 'Draft restored')}>
      {/* Spans, not <p>: the alert body puts a 16px gap after every <p> that is not its last child. */}
      {askPhotos ? (
        <span className="block text-xs">{t('Ảnh không được giữ lại — thêm lại ảnh nhé', 'Your photos were not kept — please add them again')}</span>
      ) : photosKept > 0 ? (
        <span className="block text-xs">{keptLine}</span>
      ) : null}
      <span className="mt-1.5 flex flex-wrap items-center gap-x-6 gap-y-1">
        <AlertDialog>
          <AlertDialogTrigger
            render={
              <Button variant="bare" size="none" type="button" className="relative text-sm font-bold text-accent-foreground hover:underline cursor-pointer tap-44">
                {t('Xoá bản nháp', 'Discard')}
              </Button>
            }
          />
          <AlertDialogContent size="sm">
            <AlertDialogHeader>
              <AlertDialogTitle>{t('Xoá bản nháp này?', 'Discard this draft?')}</AlertDialogTitle>
              <AlertDialogDescription>
                {t('Nội dung và ảnh bạn đã nhập sẽ bị xoá khỏi thiết bị này.', 'The text and photos you entered will be removed from this device.')}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t('Giữ lại', 'Keep it')}</AlertDialogCancel>
              <AlertDialogAction variant="destructive" className="font-bold" onClick={onDiscard}>
                {t('Xoá bản nháp', 'Discard')}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
        <Button variant="bare" size="none" type="button" onClick={onDismiss} className="relative text-sm font-semibold text-body hover:text-foreground cursor-pointer tap-44">
          {t('Giữ bản nháp', 'Keep')}
        </Button>
      </span>
    </Alert>
  )
}

export function PublishButton({
  className,
  onSubmit,
  canSubmit,
  submitting,
  loadingProfile = false,
  edit,
  missingCount,
  nextStep,
  t,
}: {
  className?: string
  onSubmit: () => void
  canSubmit: boolean
  submitting: boolean
  /** Signed in, account details still loading — the label says so and the wizard ignores the tap. */
  loadingProfile?: boolean
  edit: boolean
  missingCount: number
  nextStep?: string
  t: (vi: string, en: string) => string
}) {
  return (
    <Button variant="cta" size="none"
      onClick={onSubmit}
      // NOT disabled when fields are missing — a click then reveals what's left (disabled submit hides the
      // reason). Mid-submit and while the signed-in account's details load: ui/button's busy state (spinner over
      // the kept label, aria-busy, the tap refused without dropping focus) — the canon's, never a hand-built
      // spinner. Mid-submit used to be `disabled`: a dimmed "Posting…" with no spinner for the whole upload, and a
      // keyboard user's focus thrown to the page (Emil-skills audit, publish).
      loading={loadingProfile || submitting}
      // ⛔ NO `aria-disabled={!canSubmit}` — it was a lie, and once `opacity-70` went it was the
      // only remaining one. The control IS actionable with fields outstanding: that is the whole
      // design, a tap runs scrollToMissing and reveals what is left. `aria-disabled` told assistive
      // tech "unavailable" about a button that works, and it now told them the opposite of what
      // sighted users see. Incompleteness is carried by the count badge, which every user gets.
      // A reviewer caught the mismatch after the dimming was removed.
      // ⛔ NO `opacity-70` WHEN FIELDS ARE MISSING. It used to dim the button on exactly the
      // screens where the seller most needs to believe it works, and it contradicted the line
      // above it: this button is DELIBERATELY not disabled, because a tap is what reveals what's
      // left. Affordance and behaviour were arguing — the thing looked dead and wasn't — at the
      // single highest-drop-off moment in the product, the last step of the seller funnel.
      // Incompleteness is now carried by the count badge in the label, which states the same fact
      // without lying about whether the control works.
      className={cn('w-full rounded-xl px-7 py-3 text-sm transition-colors disabled:opacity-40 disabled:pointer-events-none cursor-pointer', className)}
    >
      <PublishLabel submitting={submitting} loadingProfile={loadingProfile} edit={edit} missingCount={missingCount} nextStep={nextStep} t={t} />
    </Button>
  )
}

/** The Publish control's LABEL on its own, so the mobile bar (ui/sticky-action-bar, which owns its
 *  own button) and the desktop <PublishButton> say exactly the same thing. */
export function PublishLabel({
  submitting,
  loadingProfile = false,
  edit,
  missingCount,
  nextStep,
  t,
}: {
  submitting: boolean
  loadingProfile?: boolean
  edit: boolean
  missingCount: number
  /** The first step still open ("Add 3 photos"), the same one a tap jumps to. The button says it instead of promising a publish. */
  nextStep?: string
  t: (vi: string, en: string) => string
}) {
  if (submitting) return <>{edit ? t('Đang lưu…', 'Saving…') : t('Đang đăng…', 'Posting…')}</>
  // Right after sign-in, before /api/me lands: no count (it is not final yet) and no promise of a publish.
  // Text only — the button that carries this label is in its `loading` state then (PublishButton, the
  // mobile bar's primary), which draws the spinner and keeps this as the accessible name.
  if (loadingProfile) return <>{t('Đang tải thông tin…', 'Loading your details…')}</>
  return (
    // ⚠️ THE LABEL IS ALWAYS A VERB. It used to read "6 left to finish" — a COUNT where the
    // primary action belongs, so the button stopped naming what it does at the exact moment
    // the seller is deciding whether to bother. The verb stays put and the count rides
    // alongside as a badge: same information, but the button still says what pressing it is
    // for. Every step is a verb too ("Add 3 photos"), so with `nextStep` the button names the next thing to do, and the
    // tap goes there (2026-11-05, as Airbnb's and Facebook's flows do). `tabular-nums` so the badge does not reflow the label as the count ticks down.
    <span className="inline-flex items-center justify-center gap-2">
      {nextStep ?? (edit ? t('Lưu thay đổi', 'Save changes') : t('Đăng tin', 'Publish listing'))}
      {missingCount > 0 && (
        <span
          // ⚠️ THE NUMBER STAYS OUTSIDE t(). This was `t(\`Còn ${n} mục chưa xong\`, \`${n} still
          // needed\`)` — a template literal, which scripts/gen-ui-strings.mjs cannot harvest, so the
          // phrase never reached the pre-warmed catalogue and every machine-translated language
          // fetched it lazily, once per count.
          aria-label={`${missingCount} ${t('mục còn thiếu', 'still needed')}`}
          // ⚠️ `bg-black/20` ASSUMES THIS BUTTON IS DARK, and that holds only because
          // `variant="cta"` is the solid brand fill. It is a scrim on the button's own ink, not a
          // themed surface, which is why it is black rather than a token. ⛔ NOT `bg-white/20`, which it
          // was until 2026-12-15 (P09): it lightened the blue under white 11px text to 3.91:1, below AA's 4.5. If this button ever takes a light variant the badge
          // disappears, and with the dimming gone there would then be NO incompleteness
          // signal at all. Change the variant, change this.
          className="inline-flex min-w-5 items-center justify-center rounded-full bg-black/20 px-1.5 py-0.5 text-2xs font-bold tabular-nums"
        >
          {/* "steps left" (not "items": judges read it as a quota of listings, 2026-12-26), never a bare "left": alone, the nine machine-translated languages can read it as the direction. */}
          {missingCount} {missingCount === 1 ? t('bước nữa', 'step left') : t('bước nữa', 'steps left')}
        </span>
      )}
    </span>
  )
}

/**
 * `mark`: the section's state on a PHONE (UI climb 2026-11-09, phone UX hunt) — a ✓ when its publish steps are done, "Needed"
 * while one is open. Desktop has the checklist under Publish; the phone had only "N steps left" naming the first, and its
 * "Still needed" chips appear only after a failed Publish (they stay out of the bar — post-wizard.tsx). The caller builds the
 * mark from the same `steps` the badge counts, so a heading can never disagree with the gate; `lg:hidden` here. On a phone
 * in a browser (`post-bar`) only the ✓ shows (owner-approved 2026-11-16, hub Q22: "Needed" is hidden; post-wizard.tsx
 * sectionMark); the store apps keep "Needed".
 * `hintClassName`: a phone-only (`post-bar:`) treatment of the hint (the Photos hint goes sr-only into #pw-photo-hint —
 * post-wizard-sections.tsx).
 * `phoneHint`: the line that stands in for the hint on a phone in a browser (`post-bar`) — a guest's Contact, said once
 * (post-wizard-sections.tsx). It sits in the hint's own place, `mt-0.5` under the heading like every section hint (the
 * stills put it as close as Category's), not in the section body, where `space-y-3` dropped it 12px lower. 13px there; the
 * hint is display:none under `post-bar` and this line display:none everywhere else, so neither is ever read twice.
 */
export function Section({ title, hint, hintClassName, phoneHint, children, id, mark }: { title: string; hint?: string; hintClassName?: string; phoneHint?: string; children: React.ReactNode; id?: string; mark?: React.ReactNode }) {
  return (
    <section id={id} className="space-y-3 scroll-mt-24 post-bar:scroll-mt-[calc(6rem+env(safe-area-inset-top))]">
      <div>
        {mark ? (
          <div className="flex items-baseline gap-2">
            <h2 className="h-section text-foreground">{title}</h2>
            <span className="lg:hidden">{mark}</span>
          </div>
        ) : (
          <h2 className="h-section text-foreground">{title}</h2>
        )}
        {hint && <p className={cn('mt-0.5 text-xs text-muted-foreground', phoneHint && 'post-bar:hidden', hintClassName)}>{hint}</p>}
        {phoneHint && <p data-phone-hint className="mt-0.5 hidden text-t-meta text-muted-foreground post-bar:block">{phoneHint}</p>}
      </div>
      {children}
    </section>
  )
}

/** The wizard's field wrapper — the label/hint/error frame every step reuses.
 *
 *  ## What it used to be, and why that was the worst bug in the form
 *  A `<div>` with a bare `<label>` that had no `htmlFor` and wrapped nothing. A dangling label
 *  names NOTHING: title, description, brand, model, condition, contact name and phone all
 *  rendered a visible label that assistive tech could not connect to any input. The `id` prop
 *  landed on the WRAPPER, so it couldn't rescue the association either, and no control ever
 *  reported `aria-invalid` — the red text sat beside a field that still announced as valid.
 *
 *  Now it is `ui/field` (Base UI `Field.Root`): the label registers itself with the control, the
 *  hint and the error register as descriptions, and `invalid` sets `aria-invalid`. The call sites
 *  keep the same props — they only have to pass their control through `<FieldControl render={…}>`
 *  so Field knows which element to bind to.
 *
 *  ⚠️ Hint and error now render TOGETHER (they used to be a ternary — one XOR the other). Base UI
 *  merges both ids into a single `aria-describedby`, and the phone field genuinely wants both
 *  ("buyers never see it until you reply" AND "add a valid number").
 *
 *  ⚠️ `group` — Base UI's `Field.Control` needs a LABELABLE element (input/textarea/select). The
 *  chip grids, the sale/rent toggle and `RangeSpecInput` are none of those, so a `Field.Label`
 *  there would dangle exactly like the old one. Those pass `group` and get the same wiring by
 *  hand on a `role="group"`: `aria-labelledby` → the label, `aria-invalid`, `aria-describedby` →
 *  the hint + error. Same contract, no lie about being an input.
 *
 *  ⚠️ `id` lands on the WRAPPER (it always did). `scrollToMissing()` in post-wizard.tsx looks up
 *  `pw-description` / `pw-condition` / `pw-details` as SCROLL anchors, so that must not move. The
 *  one id that has to be on the control itself is `pw-title` — it is passed to `<FieldControl>`
 *  there, not to this wrapper.
 *
 *  `className` lands on the wrapper, so a call site whose control is capped (`max-w-2xl` on the
 *  title and description) caps the LABEL ROW to the same width — the counter then ends at the
 *  control's right edge instead of floating at the column's (measured 200px adrift at 1280).
 *
 *  `optional` appends a quiet "(optional)" INSIDE the label, so it is part of the accessible name
 *  and a screen reader hears it too. Every field without it is one the publish gate asks for.
 *
 *  `labelAction` rides at the right of the label row, before the counter (the description's
 *  "Polish with AI"), so the action no longer needs a row of its own between label and field.
 *
 *  ⛔ ON A PHONE IN A BROWSER THE COUNTER SITS UNDER THE FIELD (owner-approved 2026-11-16 on the hub, Q22 with P8; cook r12
 *  post-r12c): right-aligned at 13px ink-4, beside the hint when there is one ("Min. 20 characters · 0" under the
 *  description), so the label row holds only the label and its action. A field with a counter becomes a two-column grid
 *  there — label | action, the control across both, hint | counter, then the error — with the label row and the right
 *  cluster as `display: contents`, so the Base UI wiring is untouched (the control's wrapper is `contents` everywhere else).
 *  It is the `post-bar` variant (globals.css), not `max-sm`: from sm up, in the store apps, and for a field with no counter,
 *  nothing changes.
 */
export function Field({ id, label, counter, hint, error, group, optional, labelAction, className, children }: { id?: string; label: string; counter?: string; hint?: string; error?: string; group?: boolean; optional?: boolean; labelAction?: React.ReactNode; className?: string; children: React.ReactNode }) {
  const uid = useId()
  const { tr } = useLanguage()
  const labelId = `${uid}-label`
  const hintId = `${uid}-hint`
  const errorId = `${uid}-error`
  // The space sits OUTSIDE the translated string on purpose: gen-ui-strings trims what it harvests,
  // so a string with a leading space would never match its own catalogue key.
  const optionalMark = optional ? <span className="font-normal text-ink-4"> {tr('(optional)', '(tùy chọn)')}</span> : null
  // The phone's counter-under-the-field grid (the note above) — only a non-group field that has a counter.
  const phoneGrid = !group && !!counter
  // `flex-wrap` + `ml-auto` on the right cluster: at 390px an action AND a counter beside a label is
  // close to the row's width, and a longer machine-translated label must wrap the cluster onto its
  // own right-aligned line rather than push the counter out of the column.
  // The two wrappers the grid needs are `contents` wherever `post-bar` does not match (`post-bar:flex` makes them grid
  // items there — flex, not block, so no line box adds a descender gap under the button or the control), so outside it
  // the tree lays out exactly as it did before them.
  const trailing = labelAction || counter
    ? (
      <div className={cn('ml-auto flex items-center gap-3', phoneGrid && 'post-bar:contents')}>
        {labelAction && phoneGrid
          ? <span className="contents post-bar:col-start-2 post-bar:row-start-1 post-bar:flex post-bar:self-center post-bar:justify-self-end">{labelAction}</span>
          : labelAction}
        {counter && <span className={cn('text-2xs text-ink-4', phoneGrid && 'post-bar:col-start-2 post-bar:row-start-3 post-bar:self-start post-bar:justify-self-end post-bar:whitespace-nowrap post-bar:text-t-meta')}>{counter}</span>}
      </div>
    )
    : null

  if (group) {
    const describedBy = [hint ? hintId : null, error ? errorId : null].filter(Boolean).join(' ') || undefined
    return (
      <div id={id} className={cn('space-y-1.5', className)}>
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
          <span id={labelId} className="text-sm font-semibold text-foreground">{label}{optionalMark}</span>
          {trailing}
        </div>
        {/* aria-invalid is not a supported prop on role="group" (jsx-a11y/role-supports-aria-props),
            and screen readers ignore it there — the error reaches AT via aria-describedby → the
            role="alert" message below. */}
        <div role="group" aria-labelledby={labelId} aria-describedby={describedBy}>
          {children}
        </div>
        {hint && <p id={hintId} className="text-xs text-muted-foreground">{hint}</p>}
        {/* Nothing focuses a chip grid on a failed publish, so the message is announced
            (role="alert") as well as being the group's description. */}
        {error && <p id={errorId} role="alert" className="text-xs font-semibold text-destructive">{error}</p>}
      </div>
    )
  }

  return (
    <UiField id={id} invalid={!!error} className={cn(phoneGrid && 'post-bar:grid post-bar:grid-cols-[minmax(0,1fr)_auto] post-bar:gap-x-3', className)}>
      <div className={cn('flex flex-wrap items-center justify-between gap-x-3 gap-y-1', phoneGrid && 'post-bar:contents')}>
        <FieldLabel className={cn('font-semibold', phoneGrid && 'post-bar:col-start-1 post-bar:row-start-1')}>{label}{optionalMark}</FieldLabel>
        {trailing}
      </div>
      {/* `post-bar:flex flex-col`, not `block`: a block cell puts the inline-block <textarea> on a line box, and the
          descender under it measured 6px of phantom gap (130 for a 124 textarea) between the description and its hint. */}
      {phoneGrid ? <div className="contents post-bar:col-span-2 post-bar:row-start-2 post-bar:flex post-bar:flex-col">{children}</div> : children}
      {hint && <FieldDescription className={cn('text-muted-foreground', phoneGrid && 'post-bar:col-start-1 post-bar:row-start-3')}>{hint}</FieldDescription>}
      {/* FieldError has match={true} baked in — it renders whenever the CALLER says so.
          Never render it unconditionally: this app validates in React state, not native
          validity, so an always-mounted error would show an empty description. */}
      {error && <FieldError className={cn('font-semibold', phoneGrid && 'post-bar:col-span-2')}>{error}</FieldError>}
    </UiField>
  )
}

/**
 * ⛔ THE PHONE'S TEXT FIELDS ARE FILLED AND BORDERLESS (owner-approved 2026-11-16 on the hub, Q22 with P8; cook r12
 * post-r12c). On a phone in a browser (`post-bar`) the three fields P8 names — title, description and price, and no
 * others (the signed-in contact name and phone keep ui/input's look: the owner never saw them changed) — drop ui/input's
 * 1px line-strong edge and keep the field grey at the 12px input corner; focus is a 2px solid brand ring (#0060df: 5.62:1 on
 * white, 5.06:1 on the grey; dark #3b8ee6 4.98:1), so the focused state clears WCAG 1.4.11's 3:1. At rest the field is
 * identified by its visible label above it (and the description's hint), not by an edge — the edge it drops measured
 * 1.45:1 on white and 1.31:1 on the grey (the grey itself 1.11:1), so it never met 3:1 either. Single-line fields are
 * 52px. From sm up, and in the store apps, the `filled` look stands; the Brand and Model comboboxes were already borderless.
 */
export const PHONE_FIELD = 'post-bar:shadow-none post-bar:focus:ring-2 post-bar:focus:ring-brand'
/**
 * A phone field's INVALID ring, focus included (commit gate, 2026-11-16): PHONE_FIELD's `post-bar:focus:ring-brand` outranked
 * the plain `ring-destructive/60`, so a seller tapping the title Publish had refused saw its red ring turn blue. Listed after
 * PHONE_FIELD in one cn(), tailwind-merge drops the brand focus colour for this one.
 */
export const FIELD_INVALID = 'ring-2 ring-destructive/60 post-bar:focus:ring-destructive/60'
export const PHONE_FIELD_LINE = `${PHONE_FIELD} post-bar:h-13`

/** R2 semantic fixes for the vehicles subcategory row (blind critic 2026-08-06;
 *  lead ruling 2026-08-07). 'Xe máy' (was a speedometer) is fixed AT THE REGISTRY —
 *  bespoke motorbike artwork under the existing 'Gauge' key in category-icons.tsx —
 *  so the rentals picker and every browse mount heal with it. The two entries here
 *  CANNOT be fixed there, because their taxonomy strings are SHARED keys whose other
 *  meanings are correct: 'Wrench' is also the Dịch vụ listing type AND the Services
 *  category (registry-level cog artwork would re-collide all three on this very
 *  screen), and 'Truck' is also Chuyển nhà (moving), where a truck is the right
 *  glyph. Taxonomy icon strings are DB-mirrored and immutable, so the SLUG — the one
 *  unambiguous coordinate — picks the artwork at this mount only: Phụ tùng = Cog
 *  ('Phụ tùng' reused the identical wrench as 'Dịch vụ' in the same viewport),
 *  Khác = Ellipsis ('Khác' drew a truck, which read "Trucks" and invited
 *  miscategorization). Foundation request filed: mint distinct registry keys + DB
 *  migration (e.g. parts-gear → 'Cog', vehicle-other → 'Ellipsis') so this map can
 *  be deleted. */
const SUB_GLYPH_FIX: Record<string, React.ComponentType<React.SVGProps<SVGSVGElement>>> = {
  'parts-gear': Cog,
  'vehicle-other': Ellipsis,
}

/** Resolves a picker option's glyph: the slug-keyed artwork fix above when one exists,
 *  otherwise the shared registry (same glyph family as the home grid / browse rail).
 *  ⚠️ BOTH BRANCHES RENDER THE SAME DUOTONE. The fix branch used to draw a bare lucide
 *  svg with a hand-picked wash region, which is exactly the half-filled look the owner
 *  called out (2026-08-07): Ellipsis had no closed region at all, so 'Khác' sat hollow
 *  in a row of tinted siblings. `CategoryGlyphArt` is `CategoryIcon` minus the registry
 *  lookup — one silhouette rule, key or no key. */
function PickerGlyph({ slug, name, className, stroke, selected }: { slug: string; name: string; className?: string; stroke?: number; selected?: boolean }) {
  const Fix = SUB_GLYPH_FIX[slug]
  // ⚠️ `selected` reaches BOTH branches. A slug-fixed option (Phụ tùng, Khác) is picked the
  // same way its neighbours are, so if only the registry branch filled, the two fixed chips
  // would be the only ones in the row that never light up — the half-filled row the owner
  // rejected, reintroduced through the back door.
  if (!Fix) return <CategoryIcon name={name} className={className} stroke={stroke} selected={selected} />
  return <CategoryGlyphArt Icon={Fix} className={className} stroke={stroke} selected={selected} />
}

/**
 * Brings a chip wholly into its swipe row (the phone's one-row option groups, below). Only the ROW's scrollLeft moves —
 * never scrollIntoView, whose block axis would also scroll the page to a chip a restored draft picked far down the form.
 * A row that wraps (sm and up, and in the store apps) has nothing to scroll and is left alone. 12px: the row's own inline padding, so the chip
 * stops at the gutter, not on the screen edge.
 */
function revealChip(row: HTMLElement, chip: HTMLElement, instant: boolean) {
  if (row.scrollWidth <= row.clientWidth) return
  const r = row.getBoundingClientRect()
  const c = chip.getBoundingClientRect()
  const dx = c.right > r.right - 12 ? c.right - r.right + 12 : c.left < r.left + 12 ? c.left - r.left - 12 : 0
  if (!dx) return
  const left = row.scrollLeft + dx
  if (typeof row.scrollTo === 'function') row.scrollTo({ left, behavior: instant ? 'instant' : scrollBehavior() })
  else row.scrollLeft = left
}

/** Single-pick chip row. `icon` (a CategoryIcon registry name — subcategories and
 *  listing types carry one in the taxonomy) renders the same glyph family the home
 *  grid and browse rail use, at the §4 chip step (14px) re-tiered to the UI stroke.
 *  Text-only options (condition, attribute facets) simply pass no icon.
 *  ⛔ A LIST `value` MAKES IT A MULTI-PICK ROW (apartment amenities, owner 2026-10-20): several chips pressed at once, each
 *  its own aria-pressed toggle — the Filter panel's multi chips (facet-bar.tsx), in this form's chip style. `onPick`
 *  still names the one option tapped; the caller toggles it in or out of the list.
 *  ⛔ ONE SWIPE ROW ON A PHONE (owner-approved 2026-11-16 on the hub, Q22; cook r12 post-r12c). On a phone in a browser
 *  (`post-bar`) every chip group that goes through here (listing type, subcategory, condition, the
 *  facets, amenities) is one horizontal row bled to the screen edges: whole chips, no fade, no arrow, 4px above and below
 *  so the overflow clip leaves tap-44's 2px reach whole (chip-style.ts's scroller rule). The picked chip is brought into
 *  view — when a single pick changes (a tap, AI autofill, a restored draft), on a tap in a multi-pick row, and on mount.
 *  The category grid keeps wrapping (post-wizard.tsx). From sm up, and in the store apps, the row wraps.
 *  ⛔ THE PICK IS THE SELECTED GREY, AT EVERY WIDTH AND IN THE STORE APPS (owner, 2026-11-17: "Grey everywhere" → "Yes,
 *  follow it" for /post): `line-strong` under an ink 14/700 label (ui/chip-style). It reverses hub Q15's ink fill with a
 *  white label on a phone (11-16, "ink for a picked /post chip") and the 09-27 blue fill everywhere else. */
export function Chips({ options, value, onPick }: { options: { value: string; label: string; icon?: string }[]; value: string | readonly string[]; onPick: (v: string) => void }) {
  // ONE predicate for the pill, aria-pressed and the glyph's fill, so the three can never disagree about a chip.
  const on = (v: string) => (typeof value === 'string' ? value === v : value.includes(v))
  const multi = typeof value !== 'string'
  const rowRef = useRef<HTMLDivElement>(null)
  const mounted = useRef(false)
  // A single pick re-runs this whenever it changes; a multi-pick row only on mount (its taps reveal the chip tapped, below:
  // jumping back to the first pick would move the row away from the seller's thumb).
  const revealKey = typeof value === 'string' ? value : null
  useEffect(() => {
    const row = rowRef.current
    const picked = row?.querySelector<HTMLElement>('[aria-pressed="true"]')
    if (row && picked) revealChip(row, picked, !mounted.current)
    mounted.current = true
  }, [revealKey])
  return (
    <div ref={rowRef} data-chip-row className="flex max-w-2xl flex-wrap gap-2 post-bar:-mx-3 post-bar:max-w-none post-bar:flex-nowrap post-bar:overflow-x-auto post-bar:overscroll-x-contain post-bar:px-3 post-bar:py-1">
      {options.map((o) => (
        <Button
          variant="bare"
          size="none"
          key={o.value}
          type="button"
          aria-pressed={on(o.value)}
          onClick={(e) => {
            onPick(o.value)
            // After the render the tap causes: the pick's bolder label is a few px wider.
            const row = rowRef.current
            const chip = e.currentTarget
            if (multi && row) requestAnimationFrame(() => revealChip(row, chip, false))
          }}
          // py-2.5 + tap-44: 40px drawn, 44px hit. The 2px the pseudo reaches past each edge sits
          // inside the row's 8px gap, so no chip's hit area ever lands on its neighbour's.
          // `icon-own-ink`: the picked pill is a solid fill (the selected grey — owner, 2026-11-17, "Grey everywhere"), so the
          // glyph keeps the label's own ink rather than the global accent recolour (pressed blue), which on the old blue fill
          // was the pill's own colour (owner, 2026-09-27).
          // ⚠️ A RESTING `bg-tint` PILL, NOT TRANSPARENT. The borderless sweep flattened these to
          // bare text on the canvas, so an unpicked option had no edge at all and a row of them read
          // as a sentence rather than as choices. Canon §2 says chips are `rounded-full`, and §3b
          // says chips that must sit apart take `tint` — the same idiom as VndInput's unit chips.
          // No border: a canon-token border cannot reach 1.4.11's 3:1 on this canvas (line-strong
          // measures ~1.4:1), and the visible label is what identifies the control.
          // `post-bar:shrink-0`: in the phone's swipe row a chip keeps its whole width and the row scrolls instead.
          className={cn('icon-own-ink relative gap-1.5 rounded-full px-4 py-2.5 text-sm font-semibold transition-colors cursor-pointer tap-44 post-bar:shrink-0', on(o.value) ? 'bg-line-strong font-bold text-foreground' : 'bg-tint text-body hover:text-foreground')}
        >
          {o.icon && (
            // Fill marks the pick (owner, 2026-08-07: "use icons filling only when selected").
            // `on(o.value)` is the same predicate that paints the pill and sets
            // aria-pressed above — the glyph cannot drift out of sync with either.
            // ⚠️ The `[--color-brand-100:transparent]` that used to be here is deleted, not
            // moved: it neutralized the (then unconditional) wash on exactly the chip that now
            // has to fill. Re-adding it disables this whole mechanism on the row.
            <PickerGlyph
              slug={o.value}
              name={o.icon}
              stroke={STROKE_UI}
              selected={on(o.value)}
              className="h-3.5 w-3.5 shrink-0"
            />
          )}
          {o.label}
        </Button>
      ))}
    </div>
  )
}

/** `emptyPriceLabel`: what the price line says while `price` is empty — "Price" (a prompt) by default;
 *  a job's salary section passes its NEGOTIABLE state instead, because an empty salary is a real answer
 *  ("Thỏa thuận"), not a field still to fill (owner, 2026-10-01). */
export function Preview({ cover, title, price, priceUnit, area, categoryIcon, emptyPriceLabel, t }: { cover?: string; title: string; price: string; priceUnit: string; area: string; categoryIcon?: string; emptyPriceLabel?: string; t: (vi: string, en: string) => string }) {
  const { lang } = useLanguage() // preview price mirrors what buyers in this language will see
  return (
    <div className="w-full">
      {/* `rounded-media` — the buyer's card photo corner (owner, 2026-10-18: "minimal squircle corners"), so the
          preview shows the corner the listing will be seen with. */}
      <div className="relative aspect-square w-full overflow-hidden rounded-media bg-tint">
        {cover ? (
          <img src={cover} alt="" className="h-full w-full object-cover" />
        ) : (
          <div className="flex h-full w-full items-center justify-center">
            {/* Category chosen → its tile glyph at the display tier (h-11), exactly like a
                no-photo listing card — and like that card it stays PURE LINE. This canvas
                simulates the buyer's card; nothing on it is being picked, so a fill here would
                spend the one selection cue on a preview and stop meaning "chosen" in the picker
                twelve inches above it (listing-card.tsx mounts the same glyph unselected).
                No category yet → the chrome coin
                (icon-language §6): this canvas is the largest icon moment on the surface
                and the first-run state was its only family-less glyph — a dead gray lucide
                on gray, while the sibling state renders fully branded. The coin mirrors
                ui/empty-state's badge byte-for-byte (h-16 brand-50 disc, h-8 brand glyph
                at the display stroke) — same "nothing here yet, still eno" language.
                Never the registry's HelpCircle fallback, which read as a bug ("?"). */}
            {categoryIcon ? (
              <CategoryIcon name={categoryIcon} className="h-11 w-11 text-ink-4" />
            ) : (
              <span className="flex h-16 w-16 items-center justify-center rounded-full bg-brand-50">
                <ImagePlus strokeWidth={STROKE_DISPLAY} className="h-8 w-8 text-brand" />
              </span>
            )}
          </div>
        )}
      </div>
      <h3 className="mt-2 line-clamp-2 text-sm font-medium leading-snug text-foreground">{title || t('Tiêu đề tin của bạn', 'Your listing title')}</h3>
      <p className="mt-0.5 text-sm font-bold text-foreground">
        {price ? formatMoneyFull(Number(price), '₫', moneyLocale(lang)) : emptyPriceLabel ?? t('Giá', 'Price')}{price && priceUnit ? <span className="font-normal text-ink-4"> {priceUnit}</span> : null}
      </p>
      {area && <p className="text-xs text-muted-foreground">{area}</p>}
    </div>
  )
}
