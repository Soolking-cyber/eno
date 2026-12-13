'use client'

import { fillTemplate } from '@/lib/i18n/placeholders'
// Step sections of the PostWizard with FLAT prop seams (photos/media, price,
// location, contact) + the success screen, moved out of post-wizard.tsx verbatim.
// Hoisted to module scope so React keeps stable component identity across the
// wizard's frequent re-renders (a keystroke must not remount these subtrees).
// No behaviour change: every handler body, class list and ⚠️ comment travelled
// as-is; the only state that moved IN here is state no other step ever read (the
// photo grid's dragOver, the contact card's editingPhone). Category / Details /
// Specifics stay inline in post-wizard.tsx — their prop seams are not clean
// (they touch most of the wizard's state at once).
//
// ⚠️ The `pw-photo` / `pw-price` / `pw-location` / `pw-contact` Section ids here
// are load-bearing: scrollToMissing() in post-wizard.tsx does
// getElementById('pw-' + checkKey). Don't rename them.

import { useEffect, useRef, useState } from 'react'
import Link from 'next/link'
import { toast } from 'sonner'
import { ImagePlus, MapPin, ChevronDown, Check, Sparkles, Loader2, LocateFixed, Zap, Video, SquarePlay, Camera, Crop, ShieldCheck } from "@/components/ui/icons"
import { cn } from '@/lib/utils'
import { captureNativePhoto, nativePhotoCaptureAvailable } from '@/lib/native-photos'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { CloseButton } from '@/components/ui/close-button'
import { Badge } from '@/components/ui/badge'
import { Switch } from '@/components/ui/switch'
import { Input } from '@/components/ui/input'
import { FieldControl } from '@/components/ui/field'
import { useLanguage } from '@/context/language-context'
import { moneyLocale, compactPrice, formatMoneyFull } from '@/lib/vnd'
import { salaryPriceFor, parseSalaryInput, type RangeMeta } from '@/lib/taxonomy'
import { RangeSpecInput } from './range-spec-input'
import type { PostMedia } from '@/hooks/use-post-media'
import { Section, Field, PHONE_FIELD_LINE } from './post-wizard-parts'
import { licenceHeldSuccessBody, type LicenceSlot } from './post-wizard-evisa'
import { VndInput } from './vnd-input'
import { Mascot } from './mascot'
import { ShareButton } from './share-button'
import { PushOptInCard } from './push-opt-in-card'
import { SquareCropDialog } from './square-crop-dialog'
import { unlockCompressionAudio } from '@/lib/compression-audio'

type T = (vi: string, en: string) => string

/**
 * THE SHOTS A BUYER ASKS FOR, per shelf (sell-15 / the research shot list) — shown as hint chips under
 * the photo grid. HINTS ONLY: nothing here gates Publish or is checked. Literal t() pairs on purpose
 * (gen-ui-strings harvests literals only). Null where we have no list worth showing.
 */
export function shotListFor(categorySlug: string | undefined, subcategorySlug: string | undefined, t: T): string[] | null {
  if (categorySlug === 'electronics' && subcategorySlug === 'phones-tablets') {
    return [t('Mặt trước, màn hình bật', 'Front, screen on'), t('Mặt sau và các cạnh', 'Back and edges'), t('Màn hình tình trạng pin', 'Battery health screen'), t('Hộp và phụ kiện kèm theo', 'Box and what comes with it')]
  }
  if (categorySlug === 'furniture-appliances' && ['sofa-seating', 'tables-desks', 'beds-mattresses', 'storage'].includes(subcategorySlug ?? '')) {
    return [t('Toàn bộ món đồ', 'The whole piece'), t('Cận cảnh chất liệu', 'Close-up of the material'), t('Vết xước hoặc hao mòn', 'Any marks or wear'), t('Kèm thước đo kích thước', 'A tape measure for size')]
  }
  if ((categorySlug === 'vehicles' && subcategorySlug === 'motorbike') || (categorySlug === 'rentals' && subcategorySlug === 'motorbike-rental')) {
    return [t('Hai bên xe', 'Both sides'), t('Đồng hồ số km', 'Odometer'), t('Lốp và phanh', 'Tyres and brakes'), t('Động cơ', 'Engine')]
  }
  return null
}

/**
 * ⛔ THE PHONE'S PHOTO TILES ARE SOLID (owner-approved 2026-11-16 on the hub, Q22 with P4; cook r12 post-r12c). On a phone in
 * a browser (`post-bar`, globals.css) every empty tile (Add, Add video; the native camera and camcorder tiles carry the same
 * classes so the grid can never mix the two looks, though they only mount in the apps) is the field grey with no dashed edge, the 16px card
 * corner, a 28px ink-3 glyph and a 15/600 ink label; its
 * small second line ("up to 6 photos", "optional · 60s") goes sr-only, because the counter line under the grid says it. Same
 * 3-column size; a press goes one step deeper. From sm up, and in the store apps (where the native camera and camcorder
 * tiles live), the dashed tiles stand, second lines and all.
 * ⛔ ONLY THE EMPTY TILES. A real photo or video tile is a photo, and every photo takes the photo corner, `rounded-media`
 * (docs/design-language.md §2, owner-approved 2026-11-14) — 16px round, as the stills show it beside these tiles, and
 * Chromium's compensated 20px squircle — never the card tier: `post-bar:rounded-media` on both (below). The grid's own
 * `rounded-xl` from sm up and in the store apps is older than the canon and not this batch's to move.
 */
const PHONE_TILE = 'post-bar:rounded-2xl post-bar:border-0 post-bar:bg-tint post-bar:text-ink-3 post-bar:active:bg-line-strong'
const PHONE_TILE_GLYPH = 'post-bar:size-7'
const PHONE_TILE_LABEL = 'post-bar:text-t-card post-bar:font-semibold post-bar:text-foreground'

/* Photos (+ optional video) — everything media lives in the usePostMedia bundle. */
export function MediaSection({
  media,
  errPhoto,
  minPhotos,
  aiEnabled,
  aiBusy,
  autofillFromPhoto,
  isGuest,
  categorySlug,
  subcategorySlug,
  t,
  mark,
}: {
  media: PostMedia
  errPhoto: boolean
  /** Category-dependent photo minimum (jobs = 0, services = 1, goods = 3) — publish-guard minPhotosFor. */
  minPhotos: number
  aiEnabled: boolean
  aiBusy: 'photo' | 'desc' | null
  autofillFromPhoto: () => void
  /** A signed-out seller: the Autofill button says up front that AI needs an account. */
  isGuest: boolean
  /** The chosen shelf: '' until picked — the hint stays neutral until then, and the shot list follows it. */
  categorySlug?: string
  subcategorySlug?: string
  t: T
  /** The section's phone state (✓ / "Needed"), built by post-wizard.tsx from its publish steps — Section's `mark`. */
  mark?: React.ReactNode
}) {
  const { photos, setPhotos, addPhotos, applySquareCrop, keepFullPhoto, movePhoto, bindPhoto, draggingPhoto, converting, video, videoBusy, addVideo, removeVideo, removePhoto, refusalOf } = media
  // Which photo's square-reframe dialog is open (index), or null.
  const [cropIndex, setCropIndex] = useState<number | null>(null)
  const [dragOver, setDragOver] = useState(false)

  // ── Native camera (Capacitor) ───────────────────────────────────────────────
  // On Android the file input below CANNOT reach the camera: Capacitor only launches
  // ACTION_IMAGE_CAPTURE for inputs carrying `capture`, and adding that attribute would make
  // the input capture-ONLY and kill multi-select. So a seller on Android literally cannot
  // photograph their own item. On native we therefore add a SECOND tile that goes straight to
  // @capacitor/camera (src/lib/native-photos.ts — read its header for why capture comes back as
  // base64 and why the gallery deliberately stays on the file input).
  //
  // ⚠️ Why a separate tile and not one tile + a native action sheet: opening the file dialog
  // via input.click() requires live user activation, and awaiting a native sheet consumes it —
  // the "choose from library" branch of a sheet would silently do nothing. Two tiles keep the
  // library path on the label's OWN activation, which is never lost.
  //
  // Resolved AFTER mount so the server and the first client render emit identical markup (the
  // extra tile appears on-device only, where there is no SSR mismatch to create).
  const [nativeCamera, setNativeCamera] = useState(false)
  // ── Native camcorder (Capacitor, ANDROID only) ──────────────────────────────
  // The same trap as the photo input, one layer down. Capacitor's Android
  // BridgeWebChromeClient only launches ACTION_VIDEO_CAPTURE when the input carries
  // `capture` AND its accept list literally contains `video/*` — the existing video input has
  // neither, so an Android seller cannot film the item they are holding. iOS is unaffected:
  // WKWebView's own file picker already offers "Record Video", so gating on android keeps a
  // redundant tile off that platform.
  //
  // ⚠️ It has to be a SECOND input, never `capture` on the existing one: with `capture`,
  // Android goes straight to the camcorder and the library branch is gone (the photo comment
  // above spells this out). And it has to be a <label>+<input>, not a Button that clicks an
  // input — the file dialog needs the label's own user activation, which nothing consumes.
  const [androidCamcorder, setAndroidCamcorder] = useState(false)
  useEffect(() => { setNativeCamera(nativePhotoCaptureAvailable()) }, [])
  // Resolved after mount for the same reason as nativeCamera: the server and the first client
  // render must emit identical markup, so the extra tile appears on-device only.
  useEffect(() => {
    const cap = (window as unknown as {
      Capacitor?: { isNativePlatform?: () => boolean; getPlatform?: () => string }
    }).Capacitor
    setAndroidCamcorder(!!cap?.isNativePlatform?.() && cap.getPlatform?.() === 'android')
  }, [])
  // Two guards, deliberately. The REF is the real one: `capturing` state is read from a render
  // closure, so a double-tap inside one tick sees the stale `false` and launches the camera
  // twice — Capacitor keeps a single pending call per plugin, so the second launch orphans the
  // first. The state exists only to paint the spinner + disable the tile.
  const capturingRef = useRef(false)
  const [capturing, setCapturing] = useState(false)
  const takeNativePhoto = async () => {
    if (capturingRef.current) return
    capturingRef.current = true
    setCapturing(true)
    try {
      const res = await captureNativePhoto()
      if (res.status === 'ok') await addPhotos([res.file])
      else if (res.status === 'denied') toast.error(t('eno cần quyền máy ảnh — bật trong Cài đặt để chụp ảnh.', 'eno needs camera access — turn it on in Settings to take photos.'))
      else if (res.status === 'failed' || res.status === 'unavailable') toast.error(t('Không chụp được ảnh — thử lại hoặc chọn ảnh từ thư viện.', "Couldn't take that photo — try again, or pick one from your library."))
      // 'cancelled' → the seller backed out on purpose; say nothing.
    } finally {
      capturingRef.current = false
      setCapturing(false)
    }
  }

  const hint = !categorySlug
    // ⚠️ NEUTRAL UNTIL A CATEGORY IS CHOSEN (sell-08): the minimum IS the category's (jobs 0,
    // services 1, goods 3), so "At least 3 photos" before the pick told a job poster or a tutor
    // something false on the very first screen.
    ? t('Tối đa 6 ảnh. Ảnh đầu là ảnh bìa. Số ảnh tối thiểu tuỳ danh mục bạn chọn bên dưới.', 'Up to 6 photos. The first is your cover. The minimum depends on the category you pick below.')
    : minPhotos === 0
    // Jobs (publish-guard.ts minPhotosFor = 0): nothing to photograph, so nothing is required —
    // a logo or the workplace is what an employer actually has.
    ? t('Không bắt buộc — logo công ty hoặc ảnh nơi làm việc, tối đa 6. Ảnh đầu là ảnh bìa.', 'Optional — a company logo or a photo of the workplace, up to 6. The first is your cover.')
    : minPhotos === 1
    // Services: one photo is enough, but say that more still help — the ask is
    // "optional", not "don't bother".
    ? t('Cần 1 ảnh, tối đa 6. Ảnh đầu là ảnh bìa. Thêm ảnh là tuỳ chọn nhưng tin nhiều ảnh được xem nhiều hơn hẳn.', 'One photo is enough, up to 6. The first is your cover. More are optional, but listings with more photos get far more views.')
    : t('Tối thiểu 3 ảnh từ các góc khác nhau, tối đa 6. Ảnh đầu là ảnh bìa. Tin nhiều ảnh được xem nhiều hơn hẳn.', 'At least 3 photos from different angles, up to 6. The first is your cover. Listings with more photos get far more views.')
  /**
   * ⛔ THE PHONE DROPS "FAR MORE VIEWS" (owner-approved 2026-11-16, P4: "Drop the unmeasured 'Listings with more photos get
   * far more views'"). The phone's hint (`post-bar`, read sr-only from #pw-photo-hint below) is the same sentences without
   * that claim; the neutral and job hints never made it, so they are shared. From sm up, and in the store apps, `hint`
   * stands as it was.
   */
  const phoneHint = !categorySlug || minPhotos === 0
    ? hint
    : minPhotos === 1
    ? t('Cần 1 ảnh, tối đa 6. Ảnh đầu là ảnh bìa. Thêm ảnh là tuỳ chọn.', 'One photo is enough, up to 6. The first is your cover. More are optional.')
    : t('Tối thiểu 3 ảnh từ các góc khác nhau, tối đa 6. Ảnh đầu là ảnh bìa.', 'At least 3 photos from different angles, up to 6. The first is your cover.')
  /**
   * ⛔ THE PHONE'S ONE COUNTER LINE (owner-approved 2026-11-16 on the hub, Q22 with P4; cook r12 post-r12c). On a phone in a
   * browser (`post-bar`) the hint above and the video sentence stop being two grey paragraphs: both go sr-only into
   * #pw-photo-hint (the grid's aria-describedby, so a screen reader still hears every word, the cover sentence once), and
   * one 13px line under the grid says the same in counts the page already holds: "0/6 photos · 0/1 video · the first is
   * your cover", plus "· at least 3" when the chosen category asks for photos (minPhotosFor: goods 3, services 1, jobs
   * none). The line is aria-hidden, as the mock had it: everything in it is in #pw-photo-hint already, so a screen reader
   * reading on would hear "the first is your cover" twice. 6 and 1 are this grid's own caps (the add tiles go at 6 photos
   * and at one video). Templates, so the sentence is translated whole and the numbers stay outside it.
   */
  const counts = { photos: String(photos.length), videos: String(video ? 1 : 0), min: String(minPhotos) }
  const counterLine = categorySlug && minPhotos > 0
    ? fillTemplate(t('{photos}/6 ảnh · {videos}/1 video · ảnh đầu là ảnh bìa · tối thiểu {min}', '{photos}/6 photos · {videos}/1 video · the first is your cover · at least {min}'), '{photos}/6 photos · {videos}/1 video · the first is your cover · at least {min}', counts)
    : fillTemplate(t('{photos}/6 ảnh · {videos}/1 video · ảnh đầu là ảnh bìa', '{photos}/6 photos · {videos}/1 video · the first is your cover'), '{photos}/6 photos · {videos}/1 video · the first is your cover', counts)

  return (
    <Section mark={mark}
      id="pw-photo"
      title={t('Ảnh', 'Photos')}
      hint={hint}
      // On a phone in a browser the hint is read from #pw-photo-hint instead (the counter line above).
      hintClassName="post-bar:hidden"
    >
      {/* A photo grid is not a labelable control, so it can't go in a <Field>. Same
          contract by hand: it names itself, reports invalid, and points at its error. */}
      <div
        role="group"
        aria-label={t('Ảnh', 'Photos')}
        // No aria-invalid on role="group" (unsupported per ARIA; jsx-a11y flags it and SRs ignore
        // it) — the error is announced via aria-describedby → the role="alert" message. The visual
        // error ring is state-driven (errPhoto in className), not aria-invalid.
        aria-describedby={errPhoto ? 'pw-photo-error pw-photo-hint' : 'pw-photo-hint'}
        onDragOver={(e) => { e.preventDefault(); setDragOver(true) }}
        onDragLeave={() => setDragOver(false)}
        onDrop={(e) => { e.preventDefault(); setDragOver(false); addPhotos(e.dataTransfer.files) }}
        className={cn('grid grid-cols-3 gap-2 rounded-2xl transition-colors sm:grid-cols-4', dragOver && 'bg-brand/5 ring-2 ring-brand/40', errPhoto && '-mx-2 -mt-2 p-2 ring-2 ring-destructive/60')}
      >
        {photos.map((p, i) => {
          // Refused by the photo check (use-post-media.ts): a red ring and one line; the bottom chips give way to it. A job
          // may show a logo, so its line names contact details only (listing-photo-check.ts flyerRuleFor).
          const refused = !!refusalOf(p, categorySlug)
          return (
          <div
            key={i}
            {...bindPhoto(i)}
            className={cn(
              // `post-bar:rounded-media`: a photo's corner on a phone in a browser, never PHONE_TILE's card tier (see there).
              'group relative aspect-square cursor-move select-none overflow-hidden rounded-xl bg-tint transition-[scale,box-shadow] post-bar:rounded-media',
              refused && 'ring-2 ring-destructive',
              // Lifted (mid-drag) affordance: the grabbed tile rises above the grid.
              draggingPhoto === i && 'z-10 scale-105 shadow-xl ring-2 ring-brand/50',
            )}
          >
            {/* object-contain: the tile shows the WHOLE photo that will be uploaded, never a crop of it (owner, 2026-11-12:
                "do not crop but fit in"; use-post-media.ts). A square photo still fills the tile. */}
            <img src={p.url} alt="" draggable={false} className="pointer-events-none h-full w-full object-contain" />
            {refused && (
              // The meta role, not the chips' 10px: copy a seller has to read to act (design-lint sub13Type).
              <span className="absolute inset-x-0 bottom-0 bg-black/55 px-1.5 py-1 text-center text-t-meta font-bold text-white">
                {categorySlug === 'jobs'
                  ? t('Không để số điện thoại hay thông tin liên hệ trên ảnh', 'No phone numbers or contact details on photos')
                  : t('Dùng ảnh chụp thật — không dùng tờ rơi hay số điện thoại', 'Use a real photo — no flyers or phone numbers')}
              </span>
            )}
            {i === 0 ? (
              <span className="absolute left-1.5 top-1.5 rounded-lg bg-primary px-1.5 py-0.5 text-3xs font-bold text-white">{t('Bìa', 'Cover')}</span>
            ) : refused ? null : (
              // transition-opacity is load-bearing: it must beat the base
              // transition-all, or the tile's drag transform animates.
              // ⛔ pointer-events-none UNTIL HOVER — AN INVISIBLE BUTTON MUST NOT BE PRESSABLE. On a
              // touch screen `group-hover` never matches (Tailwind v4 wraps it in @media (hover:hover)),
              // so this sat at opacity 0 with pointer-events auto: a tap on a tile's bottom-left
              // corner silently REORDERED the photos (measured [501b,1082,846c] -> [846c,501b,1082]),
              // swallowed the long-press that starts a drag there, and covered 22px of the crop chip.
              // Hover (desktop) and keyboard focus still reveal AND arm it; a visible touch "Make
              // cover" action is a separate owner decision.
              <Button
                type="button"
                variant="bare"
                size="none"
                onClick={() => movePhoto(i, 0)}
                className="pointer-events-none absolute bottom-1 left-1 rounded-lg bg-black/55 px-1.5 py-0.5 text-3xs font-bold text-white opacity-0 transition-opacity group-hover:pointer-events-auto group-hover:opacity-100 focus-visible:pointer-events-auto focus-visible:opacity-100 cursor-pointer"
              >
                {t('Đặt làm bìa', 'Make cover')}
              </Button>
            )}
            {/* ⛔ 18px, NOT 29 — `variant="overlay"` PLATES THE GLYPH AND THIS BUTTON IS 24px.
              The plate is the glyph box + 6px, so 29 drew a 35px disc hanging 5px past every
              edge of an `h-6 w-6` button, over the photo it is meant to remove. 29 came from the
              "fill its button" pass, which sized for the xs DEFAULT (28px) — this call site
              overrides the box to 24 and the glyph was never re-derived. 18 + 6 = 24.
              Since 2026-09-29 that pair IS CloseButton's `2xs` overlay size (CLOSE_GLYPH), so the
              box and the mark can no longer be edited apart. */}
            <CloseButton size="2xs" variant="overlay" label={t('Xóa ảnh', 'Remove photo')} onClick={() => removePhoto(i)} className="absolute right-1 top-1" />
            {/* Reframe / keep-full — only on a NEW photo (edit-mode hosted images have no source
                to re-crop). Always visible (mobile can't hover); the label says the current state. */}
            {p.original && !refused && (
              <button
                type="button"
                onClick={() => setCropIndex(i)}
                aria-label={t('Cắt ảnh thành hình vuông', 'Crop photo to square')}
                // tap-44 WITHOUT `relative` — it is already `absolute`, which is positioned, and a
                // `relative` here would out-sort it and drop the chip into the tile's flow. The tile's
                // overflow-hidden clips the hit area at the tile edge (4px below the chip), so the
                // reach is 10px up + 4px down: ~38px tall, up from 24.
                className="absolute bottom-1 right-1 flex h-6 items-center gap-1 rounded-lg bg-black/55 px-1.5 text-3xs font-bold text-white cursor-pointer tap-44"
              >
                <Crop className="h-3 w-3" />
                {p.square === false ? t('Đầy đủ', 'Full') : t('Vuông', 'Square')}
              </button>
            )}
          </div>
          )
        })}
        {/* Native only — the direct camera. Sits BEFORE the library tile: photographing the item
            you're holding is the primary act on a phone, picking an old screenshot is not. */}
        {nativeCamera && photos.length < 6 && (
          <Button
            type="button"
            variant="bare"
            size="none"
            onClick={() => { void takeNativePhoto() }}
            disabled={capturing}
            aria-label={t('Chụp ảnh', 'Take photo')}
            className={cn('flex aspect-square w-full flex-col items-center justify-center gap-1 rounded-xl border border-dashed border-line-strong text-ink-4 transition-colors hover:border-brand hover:text-accent-foreground', PHONE_TILE)}
          >
            {capturing ? <Loader2 className={cn('h-6 w-6 animate-spin', PHONE_TILE_GLYPH)} /> : <Camera className={cn('h-6 w-6', PHONE_TILE_GLYPH)} />}
            <span className={cn('px-1 text-center text-sm font-bold leading-tight', PHONE_TILE_LABEL)}>{t('Chụp ảnh', 'Take photo')}</span>
            <span className="px-1 text-center text-2xs leading-tight text-ink-4 post-bar:sr-only">{t('tối đa 6 ảnh', 'up to 6 photos')}</span>
          </Button>
        )}
        {/* ⚠️ Optical pairing (R2, blind critic): every empty tile in this grid keeps the SAME
            three-row stack (glyph · label · hint) so the glyphs sit on one shared centerline —
            the photo tile used to be two rows, which floated its glyph lower than the video
            tile's. The hint line is real copy, not a spacer. (On a phone in a browser every tile drops it to sr-only
            together, PHONE_TILE 2026-11-16, so the glyphs still share one centreline, as glyph · label; the store apps
            keep it.)
            Label 14px bold, hint 11px: at 10px both were below the type scale's floor for copy a
            seller has to read to act, on the first thing the form asks for. `px-1 text-center
            leading-tight` lets a long label (Vietnamese, or "Processing…") wrap inside a 106px
            tile at 360px instead of overflowing it. The colour stays on the <label>, so the hover
            recolour still reaches the text. */}
        {photos.length < 6 && (
          <label className={cn('flex aspect-square cursor-pointer flex-col items-center justify-center gap-1 rounded-xl border border-dashed border-line-strong text-ink-4 transition-colors hover:border-brand hover:text-accent-foreground', PHONE_TILE)}>
            {converting ? <Loader2 className={cn('h-6 w-6 animate-spin', PHONE_TILE_GLYPH)} /> : <ImagePlus className={cn('h-6 w-6', PHONE_TILE_GLYPH)} />}
            <span className={cn('px-1 text-center text-sm font-bold leading-tight', PHONE_TILE_LABEL)}>{converting ? t('Đang xử lý…', 'Processing…') : nativeCamera ? t('Thư viện', 'Library') : t('Thêm ảnh', 'Add')}</span>
            <span className="px-1 text-center text-2xs leading-tight text-ink-4 post-bar:sr-only">{t('tối đa 6 ảnh', 'up to 6 photos')}</span>
            <input type="file" accept="image/*,.heic,.heif" multiple className="hidden" onChange={(e) => addPhotos(e.target.files)} />
          </label>
        )}

        {/* Optional video — its own square in the SAME grid, so it's exactly a photo-tile
            size, flowing INLINE right after the "Add photo" tile on EVERY size (owner
            2026-07-17: dropped the old col-start-1 that pushed it to its own row below on
            mobile — it now sits to the RIGHT of "Add photo"). */}
        {/* Android only — the direct camcorder, sitting BEFORE the library tile for the same
            reason the camera does: filming the item in your hands is the primary act on a
            phone. ⚠️ The 60s cap is stated up front because ACTION_VIDEO_CAPTURE has NO
            duration limit of its own — the length is only checked after the recording comes
            back (use-post-media's ≤61s probe), so a seller who films three minutes would
            otherwise lose all of it to a rejection they were never warned about. */}
        {androidCamcorder && !video && (
          // ⚠️ Disabled while a pick/probe is in flight, and deliberately WITHOUT its own
          // spinner. `addVideo` early-returns while videoBusy, so a camcorder launched mid-probe
          // would come back to a silent drop — the seller films 40 seconds and nothing appears.
          // A disabled input cannot be activated through its label, which closes that path; the
          // tile beside it owns the single "Checking…" indicator, so there is never a second
          // spinner competing with it. (codex + Gemini both flagged this on the first cut.)
          <label
            aria-disabled={videoBusy || undefined}
            className={cn(
              'flex aspect-square flex-col items-center justify-center gap-1 rounded-xl border border-dashed border-line-strong text-ink-4 transition-colors',
              videoBusy ? 'pointer-events-none opacity-50' : 'cursor-pointer hover:border-brand hover:text-accent-foreground',
              PHONE_TILE,
            )}
          >
            <Video className={cn('h-6 w-6', PHONE_TILE_GLYPH)} />
            <span className={cn('px-1 text-center text-sm font-bold leading-tight', PHONE_TILE_LABEL)}>{t('Quay video', 'Record video')}</span>
            <span className="px-1 text-center text-2xs leading-tight text-ink-4 post-bar:sr-only">{t('tối đa 60 giây', 'stop before 60s')}</span>
            {/* `accept` must literally contain `video/*` and `capture` must be present, or
                Capacitor's Android bridge silently opens the file picker instead. */}
            <input
              type="file"
              accept="video/*"
              capture="environment"
              className="hidden"
              disabled={videoBusy}
              // The tap that opens the camera starts the sound a compressed clip carries on iOS (src/lib/compression-audio.ts).
              onClick={unlockCompressionAudio}
              onChange={(e) => { addVideo(e.target.files); e.currentTarget.value = '' }}
            />
          </label>
        )}

        <div className="aspect-square">
          {video ? (
            // The video takes the photo corner too on a phone in a browser (PHONE_TILE's note): it is media, not a card.
            <div className="group relative h-full w-full overflow-hidden rounded-xl bg-black post-bar:rounded-media">
              <video src={video.url} muted loop autoPlay playsInline preload="metadata" className="h-full w-full object-cover" />
              <span className="pointer-events-none absolute left-1.5 top-1.5 flex items-center gap-1 rounded-lg bg-black/60 px-1.5 py-0.5 text-3xs font-bold text-white material backdrop-blur-[2px]">
                <Video className="h-3 w-3" /> {t('Video', 'Video')}
              </span>
              {/* Same 24px plate + 18px mark as the photo tile above — CloseButton `2xs` overlay. */}
              <CloseButton size="2xs" variant="overlay" label={t('Xóa video', 'Remove video')} onClick={removeVideo} className="absolute right-1 top-1" />
            </div>
          ) : (
            // Same busy guard as the camcorder tile: a second pick landing mid-probe hits
            // addVideo's early return and is dropped without a word. This tile keeps the
            // spinner — it is the slot the finished video appears in.
            <label
              aria-disabled={videoBusy || undefined}
              className={cn(
                'flex h-full w-full flex-col items-center justify-center gap-1 rounded-xl border border-dashed border-line-strong text-ink-4 transition-colors',
                videoBusy ? 'pointer-events-none' : 'cursor-pointer hover:border-brand hover:text-accent-foreground',
                PHONE_TILE,
              )}
            >
              {/* SquarePlay, not Video (R2, blind critic): lucide Video's artwork is a 20×12
                  box that reads a full step smaller than ImagePlus's 18×19 rounded square
                  beside it. SquarePlay IS ImagePlus's optical twin — the same 18-unit
                  rounded square (rx2, the canon's soft-corner tier) with the app's
                  established video mark inside (play triangle = video everywhere: card
                  badges, view toggles, the feed). The pair now reads at one optical size.
                  The Android camcorder tile keeps the camera-bodied Video glyph — record
                  vs pick is a real distinction there. */}
              {videoBusy ? <Loader2 className={cn('h-6 w-6 animate-spin', PHONE_TILE_GLYPH)} /> : <SquarePlay className={cn('h-6 w-6', PHONE_TILE_GLYPH)} />}
              {/* Relabelled when the camcorder tile is beside it, so the two tiles read as
                  "record" vs "pick" rather than two identical "Add video"s. */}
              <span className={cn('px-1 text-center text-sm font-bold leading-tight', PHONE_TILE_LABEL)}>{videoBusy ? t('Đang kiểm tra…', 'Checking…') : androidCamcorder ? t('Thư viện', 'Library') : t('Thêm video', 'Add video')}</span>
              <span className="px-1 text-center text-2xs leading-tight text-ink-4 post-bar:sr-only">{t('tùy chọn · 60 giây', 'optional · 60s')}</span>
              {/* disabled, not just pointer-events-none: the label can also be reached by
                  keyboard, and only a disabled input refuses to open the picker. */}
              <input type="file" accept="video/mp4,video/webm,video/quicktime,.mp4,.webm,.mov,.m4v" className="hidden" disabled={videoBusy} onClick={unlockCompressionAudio} onChange={(e) => { addVideo(e.target.files); e.currentTarget.value = '' }} />
            </label>
          )}
        </div>
      </div>
      {errPhoto && <p id="pw-photo-error" role="alert" className="mt-2 text-xs font-semibold text-destructive">{minPhotos === 1 ? t('Thêm ít nhất 1 ảnh', 'Add at least 1 photo') : t('Thêm ít nhất 3 ảnh từ các góc khác nhau', 'Add at least 3 photos from different angles')}</p>}
      {/* Media hint covers the video square in the grid above. No "on hover": the card clip
          autoplays once the card settles in view, on every device (listing-card's CardVideo). */}
      {/* The cover sentence lives in the section hint above; it was said twice (sell-15).
          ⛔ ON A PHONE IN A BROWSER (`post-bar`) THIS IS SR-ONLY AND HOLDS THE SECTION HINT TOO (owner-approved 2026-11-16,
          P4 — counterLine above): the grid's description keeps every word but the dropped "far more views" claim
          (phoneHint), and the one visible line is the counter after it, aria-hidden so the cover sentence is heard once.
          Everywhere else (sm up, the store apps) the hint shows under the heading as before, so its copy here is
          display:none there and is not read twice, and the counter is display:none. */}
      <p id="pw-photo-hint" className="mt-1.5 text-xs text-ink-4 post-bar:sr-only">
        <span className="hidden post-bar:inline">{phoneHint} </span>
        {t('Video (tùy chọn) tự phát trên thẻ tin đăng và trong mục Video.', 'A video (optional) plays on your listing card and in the Video tab.')}
      </p>
      <p data-photo-counter aria-hidden className="mt-2 hidden text-t-meta text-ink-4 post-bar:block">{counterLine}</p>
      {(() => {
        const shots = shotListFor(categorySlug, subcategorySlug, t)
        // Static pills (ui/badge), not buttons: a suggestion of what to photograph, never a checklist.
        return shots ? (
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <span className="text-xs font-semibold text-ink-4">{t('Gợi ý ảnh nên chụp', 'Shots buyers look for')}</span>
            {shots.map((s) => <Badge key={s}>{s}</Badge>)}
          </div>
        ) : null
      })()}
      {/* Only for a cover photo picked on this device: autofill sends the FILE (/api/ai/classify takes multipart only), and an
          edit's photos are already hosted (URL-only) — the button showed there and did nothing (sweep 2026-10-22). It
          appears once a new photo is the cover. */}
      {aiEnabled && !!photos[0]?.file && (
        <Button
          type="button"
          variant="bare"
          size="none"
          onClick={autofillFromPhoto}
          disabled={!!aiBusy}
          className="relative mt-3 gap-1.5 rounded-xl border border-line-strong px-3 py-1.5 text-xs font-bold text-accent-foreground transition-colors hover:bg-muted disabled:opacity-50 cursor-pointer tap-44"
        >
          {aiBusy === 'photo' ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Sparkles className="h-3.5 w-3.5" />}
          {t('Tự điền từ ảnh', 'Autofill from photo')}
          {/* The account gate, stated BEFORE the tap rather than discovered after it. */}
          {isGuest && <span className="font-semibold text-ink-4">{t('· miễn phí khi có tài khoản', '· free with an account')}</span>}
        </Button>
      )}
      <SquareCropDialog
        file={cropIndex != null ? photos[cropIndex]?.original ?? null : null}
        onApply={(square) => { if (cropIndex != null) applySquareCrop(cropIndex, square); setCropIndex(null) }}
        onKeepFull={() => { if (cropIndex != null) keepFullPhoto(cropIndex); setCropIndex(null) }}
        onCancel={() => setCropIndex(null)}
      />
    </Section>
  )
}

/* Price — amount + negotiable/fixed + urgent. `touch` is the wizard's on-blur
   validation marker; err flags/messages are computed in the wizard (they mirror
   the publish-blocking checks there). */
export function PriceSection({
  fixedPriceOnly,
  price,
  setPrice,
  touch,
  errPrice,
  priceErr,
  priceBand,
  priceUnit,
  negotiable,
  setNegotiable,
  urgent,
  setUrgent,
  priceHeading,
  priceHint,
  maxFactor,
  hideUrgent,
  t,
  mark,
}: {
  /** Services sell at a stated price: no offers, no urgency (owner, 2026-07-22). */
  fixedPriceOnly?: boolean
  /** No "Bán gấp" row — a RENTAL is not a sale in a hurry (sell-13). Offers stay. */
  hideUrgent?: boolean
  price: string
  setPrice: (v: string) => void
  touch: (k: string) => void
  errPrice: boolean
  priceErr?: string
  priceBand: { n: number; p25: number; median: number; p75: number } | null
  priceUnit: string
  negotiable: boolean
  setNegotiable: (v: boolean) => void
  urgent: boolean
  setUrgent: (v: boolean) => void
  /** The section heading. Supplied because only the wizard knows the INTENT, and a `wanted` post
   *  is asking for a budget rather than a price — see the note where these are derived. */
  priceHeading?: string
  /** One line under the field naming what the amount means, when the intent needs saying. */
  priceHint?: string
  /** The largest unit chip VndInput offers — ×1.000.000.000 (tỷ) only where billions are plausible. */
  maxFactor?: 1_000_000 | 1_000_000_000
  t: T
  /** The section's phone state (✓ / "Needed"), built by post-wizard.tsx from its publish steps — Section's `mark`. */
  mark?: React.ReactNode
}) {
  const heading = priceHeading ?? t('Giá', 'Price')
  return (
    <Section mark={mark} id="pw-price" title={heading}>
      <div onBlur={() => touch('price')}>
        {/* `post-bar:max-w-none`: the full-width price field on a phone in a browser (owner-approved 2026-11-16, P8 — PHONE_FIELD). */}
        <div className="flex max-w-xs items-center gap-2 post-bar:max-w-none">
          {/* VndInput renders a <div> (input + VND suffix + preset chips), so it is not a
              labelable control and cannot go inside a <FieldControl>. The Section's heading
              "Giá/Price" is a heading, not a label — so the name and the reason have to be
              handed to the inner <input> by hand, or a screen reader reads this as an
              "invalid, blank edit field" with no name and no reason, on the one control that
              blocks every publish. */}
          <div className="flex-1">
            <VndInput
              id="pw-price-input"
              value={price}
              onChange={setPrice}
              placeholder={t('Nhập giá', 'Enter price')}
              invalid={errPrice}
              aria-label={heading}
              aria-describedby={priceErr ? 'pw-price-error' : undefined}
              aria-required
              maxFactor={maxFactor}
              unit={priceUnit || undefined}
              fieldClassName={PHONE_FIELD_LINE}
            />
          </div>
        </div>
        {priceHint && <p className="mt-1 text-xs text-ink-4">{priceHint}</p>}
        {priceErr && <p id="pw-price-error" role="alert" className="mt-1.5 text-xs font-semibold text-destructive">{priceErr}</p>}
        {priceBand && Number(price) > 0 && <PriceGuidance price={Number(price)} band={priceBand} />}
        {/* Negotiable vs fixed — a fixed price hides the offer UI so buyers just
            ask availability and buy directly (seller's convenience). Fixed price
            also switches off Urgent: urgency promises flexibility. */}
        {/* Services are sold at the price stated — the negotiable/fixed choice and the
            Urgent toggle are both hidden for them (owner, 2026-07-22: "for services
            category all products non negotiable"). The server forces the same two values,
            so hiding the control is presentation, never the enforcement. */}
        {/* ⚠️ A PAIR, SO IT IS LAID OUT AS ONE: two equal columns. As wrapping pills they measured
            159px and 200px wide on two rows, which read as two unrelated buttons, not a choice.
            ⛔ ON A PHONE IN A BROWSER (`post-bar`) IT IS A SEGMENTED CONTROL, LABELS ONLY (owner-approved 2026-11-16 on the
            hub, Q22 with P5; cook r12 post-r12c, as the stills show it): the For sale / For rent pair's tint track with its
            4px inset (post-wizard.tsx), here 44px tall and full width; the pick a white segment with ui/segmented's lift and
            an ink label, the other label ink-3. The For sale / For rent radios themselves keep their own look — the owner
            never saw them changed. Each option's hint goes sr-only, so it is still read as part of the button's name. Still
            two aria-pressed toggles; from sm up, and in the store apps, the blue-filled two-line cells stand. */}
        {!fixedPriceOnly && (
        <div className="mt-3 grid max-w-md grid-cols-2 gap-2 post-bar:h-11 post-bar:max-w-none post-bar:gap-0 post-bar:rounded-xl post-bar:bg-tint post-bar:p-1" role="group" aria-label={t('Kiểu giá', 'Price type')}>
          {[
            { val: true, label: t('Có thể trả giá', 'Negotiable'), hint: t('Người mua có thể trả giá', 'Buyers can send offers') },
            { val: false, label: t('Giá cố định', 'Fixed price'), hint: t('Không nhận trả giá', 'No offers — ask & buy directly') },
          ].map((opt) => (
            <Button
              key={String(opt.val)}
              type="button"
              variant="bare"
              size="none"
              onClick={() => { setNegotiable(opt.val); if (!opt.val) setUrgent(false) }}
              aria-pressed={negotiable === opt.val}
              className={cn(
                // Stacked two-line label: `block` (the base is inline-flex) and
                // `whitespace-normal` (the base nowrap inherits into the hint line).
                // `h-full w-full`: both cells match the taller one when a hint wraps.
                // `relative tap-44`: the phone's 36px segment keeps a 44px target, inside the track's 4px. Not a look: where
                // the cell is its 52px self the pseudo is just the cell, so nothing changes outside `post-bar`.
                'relative block h-full w-full whitespace-normal rounded-xl px-3.5 py-2 text-left text-sm font-semibold transition-colors cursor-pointer tap-44',
                'post-bar:flex post-bar:items-center post-bar:justify-center post-bar:rounded-lg post-bar:py-0 post-bar:text-center post-bar:text-t-card',
                // The pick is the selected grey from sm up and in the apps, the track's white pill with its shadow on a phone in a browser
                // (owner, 2026-11-17: "Grey everywhere" → /post "Yes, follow it"; it was the blue fill outside `post-bar`).
                negotiable === opt.val ? 'bg-line-strong text-foreground post-bar:bg-background post-bar:shadow-sm' : 'bg-tint text-body hover:bg-muted post-bar:bg-transparent post-bar:text-ink-3',
              )}
            >
              {opt.label}
              {/* ⛔ DARK ON THE PICKED GREY: the hint stayed white when the pick went from blue to grey (2026-11-17) and read
                  1.45:1 on #d6d6d6 (measured 2026-12-14). `text-body` is 7.5:1 there, and 6.5:1 on the dark theme's #414141. */}
              <span className={cn('block text-xs font-medium post-bar:sr-only', negotiable === opt.val ? 'text-body' : 'text-ink-4')}>{opt.hint}</span>
            </Button>
          ))}
        </div>
        )}
        {/* Urgent sale ("Bán gấp", the UrgentRow below) — free, 7 days, auto-expires. Turning it on force-enables offers
            (the server enforces the same coupling), and choosing "Fixed price" turns it off.
            ⚠️ A SWITCH ROW, NOT A PRESSED PILL: it is an on/off setting beside a choice of two, and
            the canon's control for on/off is <Switch>. The pressed pill also inverted to a solid
            ink fill whose white/80 hint was near-invisible in dark mode (1.11:1 on #f0f0f0). Urgent
            is NOT an error, so no destructive red here either.
            The Zap goes Bold (and blue) when it is on through the app's icon grammar: a glyph is two
            sprite layers, and globals.css shows the Bold one under a control in a selected state —
            `data-state="checked"` on the row is that state (a `fill-current` class cannot reach
            inside the <use> shadow tree, so it drew nothing).
            ⚠️ THE WHOLE ROW IS THE <label>, SO THE WHOLE ROW IS THE TARGET — and not only for reach.
            The wrapper above touches `price` on ANY blur inside it, so with the price still empty,
            focus leaving "Fixed price" for the switch drops "Set a price" in above this row and shoves
            it 22px down between pointerdown and click. On the bare 44×24 switch that lost the click
            (measured: the click landed on the row, the switch stayed off); a 60px row still catches
            it. Phrasing content only inside a label, hence spans rather than <p>/<div>. */}
        {!fixedPriceOnly && !hideUrgent && (
          <UrgentRow
            checked={urgent}
            onChange={(next) => { setUrgent(next); if (next) setNegotiable(true) }}
            label={t('Bán gấp', 'Urgent sale')}
            hint={t('Nổi bật 7 ngày — cần bán nhanh, sẵn sàng nhận trả giá', 'Highlighted for 7 days — sell fast, open to offers')}
            phoneHint={t('Nổi bật 7 ngày.', 'Highlighted for 7 days.')}
          />
        )}
      </div>
    </Section>
  )
}

/* Salary — a JOB's pay section, standing where Price stands for everything else (owner, 2026-10-01:
   "if job selected it should be salary and urgent hire etc."). A job has NO price input, NO ×1,000
   chips and NO Negotiable/Fixed choice: the jobs Salary facet (`salaryM`, million ₫ / month) is the
   one pay field, the server derives the stored price from it and ignores any other (taxonomy.ts
   paysSalary), and a job never takes offers. Optional — empty is "Negotiable / Thỏa thuận", the job
   boards' own word for a salary agreed with the candidate.
   ⚠️ URGENT HERE IS "TUYỂN GẤP" AND IS NOT COUPLED TO OFFERS: on a sale, Urgent forces Negotiable on
   ("open to offers"); a job is never negotiable, so this switch only sets the flag. */
export function SalarySection({
  range,
  salary,
  setSalary,
  urgent,
  setUrgent,
  t,
}: {
  /** The jobs category's salary facet range (taxonomy.ts, column salaryM). */
  range: RangeMeta
  salary: number | null
  setSalary: (v: number | null) => void
  urgent: boolean
  setUrgent: (v: boolean) => void
  t: T
}) {
  const { lang } = useLanguage()
  const amount = salaryPriceFor(salary)
  return (
    <Section id="pw-salary" title={t('Mức lương', 'Salary')} hint={t('Không bắt buộc — để trống nếu lương thỏa thuận với ứng viên.', 'Optional — leave it empty if the pay is agreed with the candidate.')}>
      <RangeSpecInput
        range={range}
        value={salary}
        onChange={setSalary}
        // An example, not "Negotiable": the box sits beside its unit ("e.g. 25 million/month" reads; "Negotiable
        // million/month" did not), and the line below already states the empty, negotiable state.
        placeholder={t('VD: 25', 'e.g. 25')}
        unitLabel={t('triệu/tháng', 'million/month')}
        label={t('Mức lương, triệu đồng mỗi tháng', 'Salary, million dong per month')}
        // ⛔ NOT THE DIGITS-ONLY SPEC READ: it made "8,5" a 85 tr salary and "8.000.000" a 100 tr one.
        parse={(raw) => parseSalaryInput(raw, range.max)}
      />
      {/* What candidates will read as the pay — the exact figure the card and the PDP print, or the
          negotiable state. aria-live so a screen reader hears the slider's result, not just its value. */}
      <p aria-live="polite" className="mt-2 text-sm font-semibold text-foreground">
        {amount > 0
          ? <>{formatMoneyFull(amount, '₫', moneyLocale(lang))} <span className="font-normal text-ink-4">/ {t('tháng', 'month')}</span></>
          : <>{t('Thỏa thuận', 'Negotiable')} <span className="font-normal text-ink-4">· {t('trao đổi với ứng viên trong tin nhắn', 'agreed with the candidate in chat')}</span></>}
      </p>
      <UrgentRow
        checked={urgent}
        onChange={setUrgent}
        label={t('Tuyển gấp', 'Urgent hiring')}
        hint={t('Nổi bật 7 ngày — cho vị trí cần tuyển nhanh', 'Highlighted for 7 days — for roles you need to fill fast')}
        phoneHint={t('Nổi bật 7 ngày.', 'Highlighted for 7 days.')}
      />
    </Section>
  )
}

/* The urgent switch row — shared by PriceSection ("Bán gấp", Urgent SALE) and SalarySection ("Tuyển gấp",
   urgent HIRING). One flag, one server mechanism (src/lib/urgent.ts: 7 days, auto-expiry, 2 per seller);
   only the words and what it is coupled to differ, so the caller passes both.
   ⛔ `phoneHint` ON A PHONE IN A BROWSER (`post-bar`; owner-approved 2026-11-16 on the hub, Q22 with P5; cook r12
   post-r12c): one 13px line, "Highlighted for 7 days.", with no em dash; the longer hint stays from sm up and in the store
   apps. Both live inside #pw-urgent-hint, and the one that is display:none there is not part of the switch's description,
   so it is never read twice. */
function UrgentRow({ checked, onChange, label, hint, phoneHint }: { checked: boolean; onChange: (next: boolean) => void; label: string; hint: string; phoneHint: string }) {
  return (
    <label data-state={checked ? 'checked' : 'unchecked'} className="mt-3 flex max-w-md cursor-pointer items-center justify-between gap-3 rounded-xl bg-tint px-3.5 py-3 transition-colors hover:bg-muted">
      <span className="flex min-w-0 items-start gap-2">
        <Zap className="mt-0.5 h-4 w-4 shrink-0 text-ink-4" />
        <span>
          <span id="pw-urgent-label" className="block text-sm font-semibold text-foreground">{label}</span>
          <span id="pw-urgent-hint" className="block text-xs text-ink-4 post-bar:text-t-meta">
            <span className="post-bar:hidden">{hint}</span>
            <span className="hidden post-bar:inline">{phoneHint}</span>
          </span>
        </span>
      </span>
      {/* ⚠️ aria-labelledby IS LOAD-BEARING, NOT REDUNDANT WITH aria-label. With no explicit
          value, Base UI's Switch points aria-labelledby at the <label> wrapping it
          (useAriaLabelledBy → findAssociatedLabel), and aria-labelledby beats aria-label — so the
          name was the WHOLE ROW, hint included, and aria-describedby then read the hint again.
          Name = the title; description = the hint, once. */}
      <Switch
        checked={checked}
        onChange={onChange}
        aria-labelledby="pw-urgent-label"
        aria-describedby="pw-urgent-hint"
      />
    </label>
  )
}

/* Location — area-picker trigger (the AreaFilter popover itself stays in the
   wizard, anchored to areaBtnRef) + the quick geolocate button. */
export function LocationSection({
  errLocation,
  areaLabel,
  areaBtnRef,
  setAreaOpen,
  useMyLocation,
  locating,
  t,
  mark,
}: {
  errLocation: boolean
  areaLabel: string
  areaBtnRef: React.RefObject<HTMLButtonElement | null>
  setAreaOpen: React.Dispatch<React.SetStateAction<boolean>>
  useMyLocation: () => void
  locating: boolean
  t: T
  /** The section's phone state (✓ / "Needed"), built by post-wizard.tsx from its publish steps — Section's `mark`. */
  mark?: React.ReactNode
}) {
  return (
    <Section mark={mark} id="pw-location" title={t('Khu vực', 'Location')}>
      {/* A popover trigger + a geolocate button — no labelable control, so this is
          Field's contract by hand. The trigger carries it too: it is the focusable
          one, so it is what a screen reader actually lands on. */}
      <div
        role="group"
        aria-label={t('Khu vực', 'Location')}
        // aria-invalid is unsupported on role="group" (jsx-a11y flags it; SRs ignore it). The error
        // reaches AT through the focusable trigger + aria-describedby → the error message.
        aria-describedby={errLocation ? 'pw-location-error' : undefined}
        className="flex max-w-md items-center gap-2"
      >
        <Button
          variant="bare"
          size="none"
          type="button"
          ref={areaBtnRef}
          aria-invalid={errLocation ? true : undefined}
          aria-describedby={errLocation ? 'pw-location-error' : undefined}
          onClick={() => setAreaOpen((o) => !o)}
          className={cn(
            // POPOVER ANCHOR. AreaFilter's reposition() reads this button's
            // getBoundingClientRect() during the render that opens the panel, so three
            // base classes have to be cancelled here or the panel lands wrong / the
            // control changes weight:
            //   active:scale-100 — the base active:scale-[0.97] shrinks the rect mid-press,
            //     and the open-render happens while the button is still :active. Same
            //     load-bearing guard as price-range-filter's trigger.
            //   font-normal — the placeholder span below has NO weight of its own, so the
            //     base font-medium would inherit into it and bold it 400→500. (The
            //     picked-area span carries its own font-medium and is unaffected.)
            //   shrink — flex-1 and shrink-0 are different tailwind-merge groups, so the
            //     base's shrink-0 survives twMerge and beats flex-1's flex-shrink:1 on
            //     stylesheet order. `shrink` is the same group, so it wins and restores it.
            // duration-150 restores the default transition time the base's duration-100 cuts.
            'flex min-w-0 flex-1 shrink items-center justify-between gap-2 rounded-xl bg-tint px-3.5 py-3 text-sm font-normal text-left transition-colors duration-150 active:scale-100 hover:bg-muted',
            errLocation && 'ring-2 ring-destructive/60',
          )}
        >
          <span className={cn('flex min-w-0 items-center gap-2', areaLabel ? 'text-foreground font-medium' : 'text-ink-4')}>
            {/* h-5: the §4 input/list-lead step — this trigger is the wizard's one
                input-shaped control with a lead glyph, and its neighbour (LocateFixed)
                already sits on the same 20px step. */}
            <MapPin className="h-5 w-5 shrink-0 text-accent-foreground" />
            <span className="truncate">{areaLabel || t('Chọn khu vực', 'Set area')}</span>
          </span>
          <ChevronDown className="h-4 w-4 shrink-0 text-ink-4" />
        </Button>
        {/* Quick "use my current location" */}
        <IconButton
          size="lg"
          onClick={useMyLocation}
          disabled={locating}
          aria-label={t('Dùng vị trí hiện tại', 'Use my current location')}
          title={t('Dùng vị trí hiện tại', 'Use my current location')}
          className="h-[46px] w-[46px] rounded-xl bg-tint text-accent-foreground transition-colors hover:bg-muted active:scale-[0.96] disabled:opacity-60"
        >
          {locating ? <Loader2 className="h-5 w-5 animate-spin" /> : <LocateFixed className="h-5 w-5" />}
        </IconButton>
      </div>
      {errLocation && <p id="pw-location-error" role="alert" className="mt-1.5 text-xs font-semibold text-destructive">{t('Chọn khu vực', 'Set the area')}</p>}
    </Section>
  )
}

/* Contact — taken from your ACCOUNT (a number belongs to one account, so
   it isn't re-typed per post). Missing name/phone → add it in Settings. */
export function ContactSection({
  meLoaded,
  isGuest,
  postingAs,
  contactName,
  setContactName,
  contactPhone,
  setContactPhone,
  phoneOk,
  errContactName,
  errContactPhone,
  audience = 'buyers',
  resumePhonePrompt = false,
  t,
  mark,
}: {
  meLoaded: boolean
  isGuest: boolean
  postingAs: string | null
  contactName: string
  setContactName: (v: string) => void
  contactPhone: string
  setContactPhone: (v: string) => void
  phoneOk: boolean
  errContactName: boolean
  errContactPhone: boolean
  /** Who messages this poster: buyers, or — on a job — candidates (owner, 2026-10-01). */
  audience?: 'buyers' | 'candidates'
  /** Back from the sign-in Publish asked for, and the account has no phone: say that it is the last step. */
  resumePhonePrompt?: boolean
  t: T
  /** The section's phone state (✓ / "Needed"), built by post-wizard.tsx from its publish steps — Section's `mark`. */
  mark?: React.ReactNode
}) {
  const candidates = audience === 'candidates'
  /**
   * ⛔ AN INPUT THAT HAS BEEN FOCUSED STAYS AN INPUT (sweep 2026-10-22). Text-or-input used to follow the value BEING
   * TYPED: `phoneOk` (≥ 9 digits) turned true on the 9th key, the input unmounted under the seller's finger (keyboard
   * closed, the 10th digit lost) and "0901234567" was published — and stored as the storefront's phone — as
   * "090123456"; the name row cut "Nam" at "Na". Focus latches edit mode (the resume flow's jump to the phone focuses it
   * too), so only a value the ACCOUNT brought, never touched here, shows as text. The phone gate stays "≥ 9 digits" on
   * purpose: expats post with foreign numbers.
   */
  const [editingPhone, setEditingPhone] = useState(false) // quick-edit the contact number inline
  const [editingName, setEditingName] = useState(false)
  return (
    <Section mark={mark}
      id="pw-contact"
      title={t('Liên hệ', 'Contact')}
      hint={candidates
        ? t('Ứng viên nhắn tin cho bạn trong ứng dụng; số của bạn chỉ hiện sau khi bạn trả lời.', 'Candidates message you in-app; your number is revealed only after you reply.')
        : t('Số của bạn được giữ kín — người mua nhắn tin trong ứng dụng, chỉ hiện số sau khi bạn trả lời.', 'Your number stays private — buyers message you in-app; it’s revealed only after you reply.')}
      // ⛔ A GUEST ON A PHONE IN A BROWSER HEARS ALL OF THIS ONCE (owner-approved 2026-11-16 on the hub, Q22 with P5; cook
      // r12 post-r12c): there (`post-bar`) this hint and the guest paragraph below give way to one 13px muted line — when
      // to sign in, and that the number stays private until the seller replies — in the hint's own place, mt-0.5 under the
      // heading (Section's `phoneHint`), as the stills set it. It also carries the subtitle's "sign-in comes last", because
      // the subtitle is `post-bar:hidden` on the SAME variant (post-wizard.tsx). One variant on both sides, so they can
      // never show together: from sm up and in the store apps (html.native) the subtitle, this hint and the paragraph
      // stand and the line is display:none. Full stops, no em dashes.
      phoneHint={isGuest ? t('Đăng nhập khi bạn đăng tin. Số điện thoại của bạn được giữ kín cho đến khi bạn trả lời.', 'Sign in when you publish. Your number stays private until you reply.') : undefined}
    >
      {!meLoaded ? (
        <div className="h-5 w-56 rounded-lg shimmer" />
      ) : isGuest ? (
        // Draft-first guests: contact comes from the account they'll sign in
        // with at Publish — no fields to type here. It used to promise the NUMBER came from the account
        // too, and most new accounts have none, so the phone question arrived as a surprise after sign-in.
        // `post-bar:hidden`: on a phone in a browser the section's one line (`phoneHint`, above) says it instead.
        <p className="text-sm text-muted-foreground post-bar:hidden">
          {candidates
            ? t('Tên được lấy từ tài khoản của bạn khi đăng nhập lúc đăng tin. Nếu tài khoản chưa có số điện thoại, bạn sẽ thêm số ở đây — ứng viên chỉ thấy số này sau khi bạn trả lời.', 'Your name comes from your account when you sign in at publish. If the account has no phone number, you add one here — candidates only see it after you reply.')
            : t('Tên được lấy từ tài khoản của bạn khi đăng nhập lúc đăng tin. Nếu tài khoản chưa có số điện thoại, bạn sẽ thêm số ở đây — người mua chỉ thấy số này sau khi bạn trả lời.', 'Your name comes from your account when you sign in at publish. If the account has no phone number, you add one here — buyers only see it after you reply.')}
        </p>
      ) : (
        <div className="space-y-3">
          {postingAs && (
            <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
              {/* First-party verification moment ("posting as <registered business>") →
                  the eno seal replaces lucide ShieldCheck (icon-language §0b law). */}
              <ShieldCheck className="h-4 w-4 shrink-0 text-accent-foreground" />
              {t('Đăng với tư cách', 'Posting as')} <span className="font-semibold text-foreground">{postingAs}</span>
            </p>
          )}

          {/* Name — inline-editable if it's not set on the account yet (and kept an input once focused — see editingName). */}
          {!editingName && contactName.trim().length >= 2 ? (
            <p className="text-sm font-semibold text-foreground">{contactName}</p>
          ) : (
            <Field label={t('Tên của bạn', 'Your name')} error={errContactName ? t('Thêm tên của bạn', 'Add your name') : undefined}>
              <FieldControl
                render={
                  <Input
                    value={contactName}
                    maxLength={80}
                    // Same field as the profile editor's name — it deserves the same autofill
                    // token, so the seller taps their own name instead of retyping it.
                    autoComplete="name"
                    onFocus={() => setEditingName(true)}
                    onChange={(e) => setContactName(e.target.value)}
                    placeholder={candidates ? t('Tên hiển thị cho ứng viên', 'Name candidates will see') : t('Tên hiển thị cho người mua', 'Name buyers will see')}
                    className={cn('max-w-md', errContactName && 'ring-2 ring-destructive/60')}
                  />
                }
              />
            </Field>
          )}

          {/* Phone — quick-edit inline (no trip to Settings). Shows the saved number
              with a "Change" toggle; an input when it's missing or being edited — and once
              focused it stays one (editingPhone), never swapped out mid-number. */}
          {!editingPhone && phoneOk ? (
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <span className="tabular-nums text-muted-foreground">{contactPhone}</span>
              <Button variant="bare" size="none" type="button" onClick={() => setEditingPhone(true)} className="text-xs font-bold text-accent-foreground hover:underline">
                {t('Đổi số', 'Change number')}
              </Button>
            </div>
          ) : (
            <Field
              label={t('Số điện thoại', 'Phone number')}
              hint={resumePhonePrompt
                ? (candidates
                    ? t('Thêm số điện thoại để hoàn tất — ứng viên chỉ thấy số này sau khi bạn trả lời', 'Add a phone number to finish — candidates only see it after you reply')
                    : t('Thêm số điện thoại để hoàn tất — người mua chỉ thấy số này sau khi bạn trả lời', 'Add a phone number to finish — buyers only see it after you reply'))
                : candidates ? t('Ứng viên không thấy số cho đến khi bạn trả lời.', 'Candidates never see it until you reply.') : t('Người mua không thấy số cho đến khi bạn trả lời.', 'Buyers never see it until you reply.')}
              error={errContactPhone ? t('Thêm số điện thoại hợp lệ', 'Add a valid phone number') : undefined}
            >
              {/* id: the wizard's `pw-<key>` jump target (scrollToField('contactPhone')) — the resume
                  flow focuses this field when the account came back without a number. */}
              <FieldControl
                id="pw-contactPhone"
                render={
                  <Input
                    id="pw-contactPhone"
                    type="tel"
                    inputMode="tel"
                    // This is the seller's OWN number, exactly like profile-editor / business-profile-editor
                    // (both `autoComplete="tel"`). It was the only twin missing the token, so the one place
                    // the number is asked for mid-flow was also the one place autofill didn't offer it.
                    autoComplete="tel"
                    value={contactPhone}
                    onFocus={() => setEditingPhone(true)}
                    onChange={(e) => setContactPhone(e.target.value)}
                    placeholder="+84…"
                    className={cn('max-w-md', errContactPhone && 'ring-2 ring-destructive/60')}
                  />
                }
              />
              {/* Zalo OTP verification is BUILT but hidden until Zalo is live —
                  no dead "coming soon" buttons on the posting path. */}
            </Field>
          )}

          <Link href="/dashboard?tab=account" className="inline-block text-xs font-bold text-accent-foreground hover:underline">
            {t('Chỉnh sửa trong Cài đặt', 'Edit in Settings')}
          </Link>
        </div>
      )}
    </Section>
  )
}

/* Success screen — peak-motivation moment, never a dead end: view it, share it,
   then manage it. A first-ever publish gets its own (calm) celebration copy. */
/**
 * The one line a store-review seat's save gets — a new post's success screen (PostSuccess `held` 'not-public') and an
 * edit's toast (post-wizard.tsx, `unpublished` from PATCH) alike. It promises nothing: no check publishes a seat's
 * listing (src/lib/review-seat-accounts.ts REVIEW_SEAT_LISTING_COPY, whose sentences these are, with "Saved." in front).
 */
export function notPublicSavedLine(t: T): string {
  return t('Đã lưu. Tin đăng của tài khoản này không hiển thị công khai.', 'Saved. Listings from this account are not shown publicly.')
}

export function PostSuccess({
  firstListing,
  createdId,
  title,
  price,
  job = false,
  takesOffers = true,
  held = null,
  onPostAnother,
  t,
}: {
  firstListing: boolean
  createdId: string | null
  /** Stored UNPUBLISHED, waiting for eno's licence check — the aisle it waits in (e-Visa or Legal & permits, taxonomy.ts
   *  licenceCheckHold; owner 2026-10-14): the screen says what happens next, in that aisle's words
   *  (post-wizard-evisa.tsx licenceHeldSuccessBody), instead of "Your listing is live!", and offers nothing that needs a
   *  public page (Share). 'not-public': stored unpublished and never shown publicly, no licence asked and no check
   *  promised (a store-review seat's post, src/lib/review-seat-accounts.ts) — the same screen with one neutral line
   *  (notPublicSavedLine), never a licence request. */
  held?: LicenceSlot | 'not-public' | null
  title: string
  price: string
  /** A job post: candidates, not buyers, will message the poster. */
  job?: boolean
  /** Whether buyers may send offers (taxonomy.ts takesOffers) — the push card names offers only then. */
  takesOffers?: boolean
  /** "List another item" — the wizard keeps the area, contact, price type (and a moving sale) and
   *  clears the item itself. Absent → no button (an embedded wizard has its own next step). */
  onPostAnother?: () => void
  t: T
}) {
  return (
    <div className="bubble-in flex flex-col items-center gap-4 py-16 text-center">
      <Mascot name="success" className="h-52 w-52 animate-in fade-in zoom-in-90 duration-500 ease-bounce" />
      {held ? (
        <>
          {held === 'not-public' ? (
            <h1 className="h-title text-foreground">{notPublicSavedLine(t)}</h1>
          ) : (
            <>
              <h1 className="h-title text-foreground">{t('Đã gửi để kiểm tra giấy phép', 'Sent for a licence check')}</h1>
              <p className="max-w-md text-sm text-body">{licenceHeldSuccessBody(held, t)}</p>
            </>
          )}
          <Button asChild variant="cta" size="none">
            <Link href="/dashboard" className="px-6 py-2.5">{t('Tới bảng điều khiển', 'Go to dashboard')}</Link>
          </Button>
        </>
      ) : (
      <>
      <h1 className="h-title text-foreground">
        {firstListing ? t('Tin đầu tiên của bạn đã lên sóng! 🎉', 'Your first listing is live! 🎉') : job ? t('Tin tuyển dụng của bạn đã được đăng!', 'Your job post is live!') : t('Tin của bạn đã được đăng!', 'Your listing is live!')}
      </h1>
      <p className="max-w-md text-sm text-body">
        {job
          ? t('Tin tuyển dụng đã hiển thị công khai. Ứng viên sẽ nhắn tin cho bạn ngay trong ứng dụng — số điện thoại của bạn được giữ kín cho đến khi bạn trả lời.', 'It is now visible to candidates. They will message you in-app — your number stays private until you reply.')
          : t('Tin của bạn đã hiển thị công khai. Người mua sẽ nhắn tin cho bạn ngay trong ứng dụng — số điện thoại của bạn được giữ kín cho đến khi bạn trả lời.', 'It’s now visible to buyers. They’ll message you in-app — your number stays private until you reply.')}
      </p>
      <div className="mt-2 flex flex-wrap items-center justify-center gap-2">
        {createdId && (
          <Button asChild variant="cta" size="none">
            <Link href={`/listings/${createdId}`} className="px-6 py-2.5">
              {t('Xem tin của bạn', 'View your listing')}
            </Link>
          </Button>
        )}
        {createdId && (
          <ShareButton
            url={`${typeof window !== 'undefined' ? window.location.origin : 'https://eno.vn'}/listings/${createdId}`}
            title={title.trim()}
            price={Number(price) || undefined}
            currency="₫"
          />
        )}
        {/* The moving-sale seller has a houseful to list: the next item starts from where this one
            left off instead of from an empty form (research, step 1). */}
        {onPostAnother && (
          <Button variant="outline" size="none" type="button" onClick={onPostAnother} className="px-6 py-2.5">
            {job ? t('Đăng tin tiếp theo', 'Post another job') : t('Đăng món tiếp theo', 'List another item')}
          </Button>
        )}
      </div>
      <PushOptInCard surface={job ? 'job-post' : 'post'} offers={takesOffers} className="w-full max-w-md" />
      <Link href="/dashboard" className="text-sm font-semibold text-accent-foreground hover:underline">
        {t('Tới bảng điều khiển', 'Go to dashboard')}
      </Link>
      </>
      )}
    </div>
  )
}

// Quiet price-guidance box under the price input — where this ask sits vs the market
// band (P25–P75 of comparable listings, same data as the PDP's "Market price" module).
// Amber only when priced ABOVE the band (a nudge, never a blocker); a low ask is the
// seller's call, so it stays neutral. Renders only when a reliable band exists.
export function PriceGuidance({ price, band }: { price: number; band: { n: number; p25: number; p75: number; basis?: 'model' | 'similar' } }) {
  const { tr, lang } = useLanguage()
  const loc = moneyLocale(lang)
  // compactPrice matches the PDP MarketPrice module — same data, same voice
  // (and full VND pairs overflow the sentence on 320px screens).
  const range = `${compactPrice(band.p25, loc)} – ${compactPrice(band.p75, loc)}`
  const pos = price < band.p25 ? 'low' : price > band.p75 ? 'high' : 'typical'
  return (
    <div
      className={cn(
        'mt-2 flex max-w-md items-start gap-2 rounded-xl px-3 py-2 text-xs font-medium leading-relaxed',
        pos === 'high' ? 'bg-warning/10 text-warning' : 'bg-tint text-body',
      )}
    >
      {pos === 'typical' && <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-success" />}
      <span>
        {pos === 'high'
          ? fillTemplate(tr('Above the typical {range} range — fairly-priced listings sell faster', 'Cao hơn mặt bằng {range} — tin có giá hợp lý thường bán nhanh hơn'), 'Above the typical {range} range — fairly-priced listings sell faster', { range: String(range) })
          : pos === 'low' && band.basis === 'similar'
            // ⚠️ A SIMILAR-ITEMS band (price-fallback.ts) never shows the PDP's "good price" verdict — MarketPrice says only
            // "below similar listings", and only within 0.5×P25 — so the wizard must not promise buyers a good deal (gate, 2026-10-05).
            ? fillTemplate(tr('Below what similar listings ask ({range})', 'Thấp hơn giá đang rao của tin tương tự ({range})'), 'Below what similar listings ask ({range})', { range: String(range) })
          : pos === 'low'
            ? fillTemplate(tr('Below the typical {range} range — buyers will see a good deal', 'Thấp hơn mặt bằng {range} — người mua sẽ thấy đây là mức giá tốt'), 'Below the typical {range} range — buyers will see a good deal', { range: String(range) })
            : fillTemplate(tr('Similar listings go for {range} — yours is in range', 'Tin tương tự có giá {range} — giá của bạn hợp lý'), 'Similar listings go for {range} — yours is in range', { range: String(range) })}
      </span>
    </div>
  )
}
