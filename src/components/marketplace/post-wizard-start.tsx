'use client'

/**
 * WHERE A NEW POST STARTS (owner, 2026-12-22, hub questions 52 and 54: "yes"). One big photo button, with the few things that
 * do not start from a photo under it. Measured before: 522 opened the form in about four weeks and 65 added a photo, with
 * sixteen category chips and five more sections under it on the first screen. A photo fills the rest in (post-wizard.tsx autofillFromPhoto),
 * so the category no longer has to be chosen first; "More…" opens the whole form as it was.
 * ⛔ `pw-photo` IS THE PHOTO STEP'S JUMP TARGET (scrollToField), here as in MediaSection — only one of the two is ever mounted.
 */
import { useState } from 'react'
import { ImagePlus, LayoutGrid, Loader2, Sparkles } from '@/components/ui/icons'
import { Button, buttonVariants } from '@/components/ui/button'
import { CategoryIcon } from './category-icons'
import { STROKE_UI } from '@/lib/icon-tokens'
import { cn } from '@/lib/utils'
import type { SerializedCategory } from '@/lib/types'
import { Section } from './post-wizard-parts'

type T = (vi: string, en: string) => string

/** The first photo: the whole width, a tap or a drop. */
export function StartPhoto({ addPhotos, converting, error, aiEnabled, t }: {
  addPhotos: (files: FileList | null) => void
  converting: boolean
  error: boolean
  aiEnabled: boolean
  t: T
}) {
  const [over, setOver] = useState(false)
  return (
    <section id="pw-photo" aria-label={t('Ảnh', 'Photos')} className="scroll-mt-24 post-bar:scroll-mt-[calc(6rem+env(safe-area-inset-top))]">
      <label
        onDragOver={(e) => { e.preventDefault(); setOver(true) }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => { e.preventDefault(); setOver(false); addPhotos(e.dataTransfer.files) }}
        className={cn(
          'flex h-75 cursor-pointer flex-col items-center justify-center gap-3 rounded-2xl border-2 border-dashed border-line-strong bg-tint px-6 text-center text-foreground transition-colors hover:border-brand/40 hover:bg-line-strong active:bg-line-strong has-focus-visible:ring-2 has-focus-visible:ring-ring',
          // On a phone the photo is the page: it takes the room the shelves under it and the task bar leave (26rem), so nothing is blank.
          'post-bar:h-[max(15rem,calc(100dvh-26rem))]',
          over && 'ring-2 ring-brand/40',
          error && 'ring-2 ring-destructive/60',
        )}
      >
        {converting ? <Loader2 className="size-11 animate-spin" aria-hidden /> : <ImagePlus className="size-11" aria-hidden />}
        {/* One action, one place: here on a computer; on a phone the task bar's button is the blue one, and this names the same step. */}
        <span className={cn(buttonVariants({ variant: 'cta', size: 'lg' }), 'post-bar:hidden')}>{converting ? t('Đang xử lý…', 'Processing…') : t('Chọn ảnh', 'Choose photos')}</span>
        <span className="hidden text-xl font-bold post-bar:block">{converting ? t('Đang xử lý…', 'Processing…') : t('Thêm ảnh', 'Add photos')}</span>
        {aiEnabled && <span className="hidden text-sm text-body post-bar:block">{t('AI viết tin. Bạn chỉ cần đặt giá.', 'AI writes the listing. You add the price.')}</span>}
        <span className="text-sm text-body post-bar:hidden pointer-coarse:hidden">{t('hoặc kéo ảnh vào đây', 'or drag them here')}</span>
        {/* sr-only, not hidden: a keyboard has to reach it (the label carries the focus ring). */}
        <input type="file" accept="image/*,.heic,.heif" multiple className="sr-only" disabled={converting} aria-describedby={error ? 'pw-photo-error' : undefined} onChange={(e) => addPhotos(e.target.files)} />
      </label>
      {error && <p id="pw-photo-error" role="alert" className="mt-2 text-t-meta font-semibold text-destructive">{t('Thêm ít nhất 1 ảnh', 'Add at least 1 photo')}</p>}
    </section>
  )
}

/** What is told in words rather than shown: the three shelves people come to post in without an item in hand. */
const START_SLUGS = ['rentals', 'jobs', 'services'] as const

export function StartCategories({ categories, onPick, onMore, tr, t }: {
  categories: SerializedCategory[]
  onPick: (slug: string) => void
  onMore: () => void
  tr: (en: string, vi: string) => string
  t: T
}) {
  // Grey pills on a phone; on a computer a column of rows beside the photo (lap 6, 26 Dec 2026). One icon style with the photo box: the
  // 3D category pictures beside its line icon lost 0 of 3 there.
  const tile = 'relative gap-1.5 rounded-full bg-tint px-4 py-2.5 text-sm font-semibold text-body transition-colors hover:text-foreground tap-44 post-bar:min-h-12 post-bar:justify-center lg:min-h-14 lg:justify-start lg:gap-3 lg:rounded-2xl lg:border lg:border-line-strong lg:bg-background lg:text-base lg:text-foreground lg:hover:bg-tint'
  return (
    <Section title={t('Không có ảnh? Chọn danh mục', 'No photos? Pick a category')}>
      <div className="flex flex-wrap gap-2 post-bar:grid post-bar:grid-cols-2 lg:grid lg:grid-cols-1" data-start-categories>
        {START_SLUGS.flatMap((slug) => categories.filter((c) => c.slug === slug)).map((c) => (
          <Button key={c.slug} type="button" variant="bare" size="none" onClick={() => onPick(c.slug)} className={tile}>
            <CategoryIcon name={c.icon} stroke={STROKE_UI} className="h-4 w-4 text-body lg:h-5 lg:w-5" />
            {tr(c.name, c.nameVi)}
          </Button>
        ))}
        <Button type="button" variant="bare" size="none" onClick={onMore} className={tile}>
          <LayoutGrid className="h-4 w-4 text-body lg:h-5 lg:w-5" aria-hidden />
          {t('Khác…', 'More…')}
        </Button>
      </div>
    </Section>
  )
}

/** What the photo fill is doing, under the photos: the one question, the wait, or what it did — with the way back. */
export type PhotoFillState = 'ask' | 'busy' | 'done'

export function PhotoFillNote({ state, onYes, onNo, onUndo, t }: {
  state: PhotoFillState
  onYes: () => void
  onNo: () => void
  onUndo?: () => void
  t: T
}) {
  if (state === 'ask') {
    return (
      <div role="group" aria-labelledby="pw-fill-ask" className="mt-3">
        <p id="pw-fill-ask" className="text-sm font-semibold text-foreground">{t('Để AI điền tin từ ảnh này?', 'Let AI fill in the listing from this photo?')}</p>
        <p className="mt-0.5 text-t-meta text-ink-4">{t('Ảnh được gửi tới Claude (Anthropic), hoặc Google Gemini khi Claude bận.', 'The photo goes to Claude (Anthropic), or Google Gemini if Claude is busy.')}</p>
        <div className="mt-2 flex gap-2">
          <Button type="button" variant="cta" size="sm" onClick={onYes}>{t('Điền giúp tôi', 'Fill it in')}</Button>
          <Button type="button" variant="ghost" size="sm" onClick={onNo}>{t('Không, cảm ơn', 'No thanks')}</Button>
        </div>
      </div>
    )
  }
  return (
    <div className="mt-3 flex items-center gap-2 text-sm font-semibold text-foreground">
      {state === 'busy' ? <Loader2 className="size-4 shrink-0 animate-spin text-accent-foreground" aria-hidden /> : <Sparkles className="size-4 shrink-0 text-accent-foreground" aria-hidden />}
      <span role="status">{state === 'busy' ? t('Đang điền từ ảnh…', 'Filling in from your photo…') : t('Đã điền từ ảnh', 'Filled from your photo')}</span>
      {state === 'done' && onUndo && (
        <Button type="button" variant="bare" size="none" onClick={onUndo} className="relative ml-auto font-bold text-accent-foreground hover:underline tap-44">{t('Hoàn tác', 'Undo')}</Button>
      )}
    </div>
  )
}
