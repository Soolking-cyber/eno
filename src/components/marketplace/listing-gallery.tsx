'use client'

import { useState, useRef, useEffect, useCallback } from 'react'
import Image from 'next/image'
import { ImageMark } from './image-mark'
import { openNativePhotos } from '@/components/native/ios-shell-bridge'
import { X, ChevronLeft, ChevronRight, Images, Play, Volume2, VolumeX } from '@/components/ui/icons'
import { STROKE_FLOAT } from '@/lib/icon-tokens'
import { cn } from '@/lib/utils'
import { internalize } from '@/lib/image-loader'
import { Button } from '@/components/ui/button'
import { Carousel, CarouselContent, CarouselItem, CarouselNext, CarouselPrevious } from '@/components/ui/carousel'
import { IconButton } from '@/components/ui/icon-button'
import { Tr, useLanguage } from '@/context/language-context'
import { fillBilingual } from './bilingual'
import { pushBlackStatusBar } from '@/components/native/native-bootstrap'
import { listingImageSource, isMockImageUrl } from '@/lib/listing-image'
import { autoplayAllowed } from '@/lib/autoplay'
import { whenVisitorEngaged } from '@/lib/visitor-engaged'
import { releaseVelocity, rubberBand, SWIPE_FLICK_MIN_PX, SWIPE_FLICK_VELOCITY } from '@/hooks/use-swipe-dismiss'
import { prefersReducedMotion } from '@/lib/reduced-motion'

/** The rental mosaic's row by its count: every row about as tall as four 5:4 tiles across. */
const MOSAIC_COLS: Record<number, string> = { 2: 'grid-cols-2', 3: 'grid-cols-3', 4: 'grid-cols-4' }
const MOSAIC_TILE: Record<number, string> = { 2: 'aspect-[5/2]', 3: 'aspect-[5/3]', 4: 'aspect-[5/4]' }
const MOSAIC_SIZES: Record<number, string> = { 2: '(max-width:1024px) 25vw, 30vw', 3: '(max-width:1024px) 17vw, 20vw', 4: '(max-width:1024px) 13vw, 15vw' }

type Props = {
  /** 'mobile'/'desktop' render just that branch (dual-mount pages); 'auto' = both, CSS-split. */
  variant?: 'auto' | 'mobile' | 'desktop'

  images: string[]
  title: string
  /** Optional listing video — becomes the FIRST gallery slide (poster = first photo,
   *  autoplays muted once loaded); the buyer swipes past it to the photos. */
  video?: string | null
  showAllLabel?: string
  /**
   * ⛔ THE RENTAL SHEET'S PHOTO, ON A PHONE (owner-approved 2026-11-14, cook r05 "rental-c": "after this cook round build all
   * best options and deploy"; src/lib/rental-sheet.ts). Passed on the MOBILE mount of a home-to-rent listing only. It reverses
   * there, as the shell did for cards (owner-approved 2026-11-14), BlurFillImage's "one hero slide that never crops": each
   * photo FILLS its square (`object-cover`) — no blurred backdrop, no flat edge fill, no watermark texture; the lightbox still
   * shows the whole photo. And the page lays a 16px white sheet edge over the photo's bottom, so the counter and the video's
   * mute toggle sit 28px up (`bottom-7`). The counter sat at the END (bottom-right) while the app-drawn eno.vn mark was off;
   * since 2026-11-23 the mark is drawn again in that corner (image-mark.tsx ON_SCREEN_MARK, 28px up here) and the counter is
   * back at the bottom-CENTRE.
   * ⚠️ UNTOUCHED: the sharp photo keeps `priority` + fetchPriority=high (it is the LCP element, now with no backdrop to
   * compete), and the cover video, its eager overlay and its no-`poster` rule are exactly as they were.
   */
  sheet?: boolean
  /**
   * ⛔ FIVE PHOTOS AT ONCE ON A HOME TO RENT, ON A COMPUTER (owner-approved 2026-12-24, hub question 75; blind score 7.2 → 8.2).
   * Passed on the DESKTOP mount of a rental sheet only. One wide photo and a row of up to four under it, every one FILLED
   * (`object-cover`): it reverses there "full-width square, nothing is cropped" (owner 2026-07-23, P-GALLERY-DESKTOP 2026-09-30),
   * as `sheet` did on a phone; a click opens the lightbox, which shows the photo whole. A listing with one or two photos keeps
   * the framed gallery. With a video the wide place is the video's, and "All n photos" opens the first photo.
   */
  mosaic?: boolean
  /**
   * ⛔ THE GOODS SHEET'S PHOTO, ON A PHONE (owner-approved 2026-11-14, cook r06 "item": "after this cook round build all best
   * options and deploy"; src/lib/goods-sheet.ts). Passed on the MOBILE mount of a goods or vehicle listing only. Each photo is
   * WHOLE on a plain white ground (`object-contain`, the frame `bg-background`): no blurred self-backdrop, no flat edge fill
   * and no watermark texture in the gutters — it reverses there BlurFillImage's blurred fill and I-MARK-DENSITY option B
   * (owner 2026-09-30, the 0.08 texture). A packshot on white then reads as one surface with the page. The page lays the
   * same 16px white sheet edge over the photo's bottom as the rental sheet, so the counter sits 28px up at the START
   * (bottom-left, the item mock's place) — it reverses "⚠️ BOTTOM-CENTRE since 2026-09-13" there — EXCEPT on a gallery with a
   * video, where bottom-left is the mute toggle's: there it stays bottom-centre, 28px up. The mute toggle lifts the same.
   * ⚠️ UNTOUCHED: the sharp photo keeps `priority` + fetchPriority=high (the LCP element, with no backdrop to compete), and
   * the cover video, its eager overlay and its no-`poster` rule are exactly as they were.
   * ⛔ ON THE FIELD GREY SINCE BUILD 7 (owner-approved 2026-11-15 (build 7), cook r07 "item"; it reverses r06's "a plain white
   * ground" here): the frame is the field (`bg-tint`, #f3f3f3) and the photo is multiplied onto it in light mode
   * (PLAIN_FRAME, `isolate` so the blend sees only the frame), so a white packshot sits on the field as on the shelves'
   * cards, and the 16px white sheet edge shows against it; a photo is a few percent darker at most. Dark mode keeps the
   * page's ground and no blend. The ratio and the size of the frame are unchanged, and nothing waits on JavaScript.
   * NOT BUILT: the mock's zoom to the object (item.js measured each packshot on a canvas after it loaded and scaled it up to
   * 1.8x) — measured in the browser it can only land after the LCP photo has painted, so it would jump on every packshot
   * page, and it upscales low-resolution photos; the object's box belongs to the photo's record, measured once when stored.
   */
  plain?: boolean
}

/** The goods sheet's photo frame (`plain`, the prop's note): the field grey, its own blend group; the page's ground in dark mode. */
const PLAIN_FRAME = 'isolate bg-tint dark:bg-background'

/** Autoplay is a cost + accessibility decision, not a given: skip it for reduced-motion
 *  users and metered/slow connections (Save-Data, 2g) — they get the poster + a play button.
 *  (Shared gate: src/lib/autoplay.ts — the card autoplay uses the same heuristics.) */

/** The video slide inside the gallery: the first photo is the poster (instant preview,
 *  optimizer-sized — the raw storage URL is ~20× the bytes and becomes the LCP). Autoplays
 *  muted + loops once it's the visible slide (IntersectionObserver → pauses when swiped
 *  away) and the visitor has stayed (visitor-engaged.ts, as on the cards), EXCEPT under
 *  reduced-motion/Save-Data/2g where it waits for a tap. Tap toggles
 *  play/pause (TikTok-conditioned reflex); a mute toggle restores sound. `preload` starts
 *  "none" and flips on first visibility — the mobile carousel and desktop mosaic BOTH mount
 *  (CSS-hidden per breakpoint), and this keeps the hidden twin from fetching anything. */
function GalleryVideo({ src, poster, alt = '', className, sheet = false }: { src: string; poster?: string; /** The poster's alt: the listing's first photo's (it stays aria-hidden, like the backdrop copy). */ alt?: string; className?: string; /** The rental sheet's edge covers the slide's bottom 16px: the mute toggle sits above it (`bottom-7`). */ sheet?: boolean }) {
  const { tr } = useLanguage()
  const ref = useRef<HTMLVideoElement>(null)
  const [muted, setMuted] = useState(true)
  const [engaged, setEngaged] = useState(false) // visible at least once → allow preload
  const [paused, setPaused] = useState(false)
  const [needsTap, setNeedsTap] = useState(false)
  // Deliberate cover beat: the first photo holds the frame for ≥700ms after the slide
  // becomes visible, THEN the playing video crossfades in — instead of the poster being
  // snatched away the instant the first frame decodes. `revealed` is one-way (pausing
  // later keeps the frozen frame, not the cover).
  const [revealed, setRevealed] = useState(false)
  const visibleAt = useRef<number | null>(null)
  const revealTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  // Paused by the visitor's own tap: nothing below starts it again.
  const pausedByTap = useRef(false)
  useEffect(() => {
    const v = ref.current
    if (!v) return
    const canAuto = autoplayAllowed()
    if (!canAuto) setNeedsTap(true)
    let inView = false
    let stays = false
    // ⛔ NOT BEFORE THE VISITOR HAS DONE SOMETHING, as on the cards (card-video.tsx): PageSpeed's phone run of a rental downloaded
    // its whole 10.5 MB clip beside 1.3 MB of page (2026-12-23), and so did whoever left straight away. The first photo stays
    // until then; a tap on it plays at once (togglePlay does not wait).
    const autoplay = () => {
      // preload flips only for autoplay-eligible viewers — Save-Data/2g/reduced-motion
      // users must not buffer video bytes until THEY tap play (togglePlay sets engaged).
      if (inView && stays && canAuto && !pausedByTap.current) { setEngaged(true); v.play().catch(() => {}); setPaused(false) }
    }
    const obs = new IntersectionObserver(
      (entries) => {
        const e = entries[entries.length - 1] // queued entries: only the last reflects reality
        inView = e.isIntersecting && e.intersectionRatio >= 0.5
        if (inView) {
          visibleAt.current ??= Date.now()
          autoplay()
        } else {
          v.pause()
        }
      },
      { threshold: [0.5] },
    )
    obs.observe(v)
    const stopWaiting = whenVisitorEngaged(() => { stays = true; autoplay() })
    return () => { stopWaiting(); obs.disconnect(); if (revealTimer.current) clearTimeout(revealTimer.current) }
  }, [])
  useEffect(() => { if (ref.current) ref.current.muted = muted }, [muted])
  const onPlaying = () => {
    if (revealed || revealTimer.current) return
    const since = Date.now() - (visibleAt.current ?? Date.now())
    revealTimer.current = setTimeout(() => { revealTimer.current = null; setRevealed(true) }, Math.max(0, 700 - since))
  }
  const togglePlay = () => {
    const v = ref.current
    if (!v) return
    setNeedsTap(false)
    setEngaged(true) // an explicit tap is consent to buffer, even for gated viewers
    // While the photo still covers a clip that is loading, a tap asks for the video, never for a pause.
    if (v.paused || !revealed) { pausedByTap.current = false; v.play().catch(() => {}); setPaused(false) }
    else { pausedByTap.current = true; v.pause(); setPaused(true) }
  }
  const showPlayGlyph = needsTap || paused
  return (
    <div className={cn('relative h-full w-full overflow-hidden bg-black', className)}>
      <video
        ref={ref}
        src={src}
        // No poster attr: the cover overlay below owns the pre-reveal frame — a poster
        // would be a second fetch of the same photo at a different optimizer URL.
        muted
        loop
        playsInline
        preload={engaged ? 'auto' : 'none'}
        onClick={togglePlay}
        onPlaying={onPlaying}
        className="h-full w-full cursor-pointer object-cover"
      />
      {/* Cover overlay — the crisp first photo, fading out when the video reveals. Above the
          video, below the chips/controls; pointer-events-none so taps still hit the video.
          EAGER, not lazy: on a mobile video PDP this overlay IS the visible hero (the LCP) —
          lazy would defer it until after hydration. Not `priority` either: both CSS-hidden
          breakpoint twins mount it, and eager on identical URLs dedupes to one fetch while
          priority would emit competing preloads (same reasoning as the mosaic slides). */}
      {poster && (
        <div
          aria-hidden="true"
          className={cn(
            'pointer-events-none absolute inset-0 z-[5] transition-opacity duration-500',
            revealed ? 'opacity-0' : 'opacity-100',
          )}
        >
          {/* alt, not "" (Seobility crawl 4, 2026-11-25: 59 video listings "images without alt" — an empty alt counts as
              missing there); the overlay is aria-hidden, so a screen reader still hears the video, not the photo. */}
          <Image src={poster} alt={alt} fill sizes="(max-width:768px) 100vw, 60vw" quality={60} loading="eager" className="object-cover" unoptimized={isMockImageUrl(poster)} />
        </div>
      )}
      {/* z-10: the cover overlay is z-[5] and would otherwise paint over this z-auto chip
          (permanently, for needsTap viewers whose cover never reveals). */}
      {/* `data-video-chip`: on a phone's photo-first listing page Back sits in this corner, and the stylesheet moves the chip
          beside it (globals.css, the `[data-photo-first]` rules). ⛔ The white `.photo-badge` pill, ink, since 2026-11-14
          (owner-approved, cook r05: "over a photo: only white plates"); it was a black/55 chip. Same corner. */}
      <span data-video-chip="" className="pointer-events-none absolute left-2 top-2 z-10 photo-badge">
        <Play className="h-3 w-3 fill-current" /> {tr('Video', 'Video')}
      </span>
      {showPlayGlyph && (
        <Button
          variant="bare"
          size="none"
          type="button"
          onClick={togglePlay}
          aria-label={tr('Play video', 'Phát video')}
          className="absolute inset-0 z-10 flex items-center justify-center cursor-pointer active:scale-100"
        >
          <span className="flex h-14 w-14 items-center justify-center rounded-full bg-black/45 text-white material backdrop-blur-[2px]">
            <Play className="h-7 w-7 fill-current" />
          </span>
        </Button>
      )}
      <IconButton
        size="sm"
        aria-label={muted ? tr('Unmute', 'Bật tiếng') : tr('Mute', 'Tắt tiếng')}
        onClick={(e) => { e.stopPropagation(); setMuted((m) => !m) }}
        // ⛔ The white photo plate with an ink glyph since 2026-11-14 (owner-approved, cook r05: "every control over a photo …
        // one white plate, ink glyph"); it was black/50 with a white glyph. A plate on the BUTTON (a 32px disc round a 16px
        // glyph), not `.plate-host`: that would pad the glyph into a second disc. Same corner, same box.
        className={cn('absolute left-2 z-20 bg-plate-fill text-on-plate shadow-plate transition-transform active:scale-[0.96]', sheet ? 'bottom-7' : 'bottom-2')}
      >
        {muted ? <VolumeX className="h-4 w-4" /> : <Volume2 className="h-4 w-4" />}
      </IconButton>
    </div>
  )
}

// Lightbox double-tap zoom factor. Transform-only (compositor) — no library.
const ZOOM = 2.5

/**
 * THE PHOTO'S OWN EDGE COLOUR, WHEN ITS BORDER IS ONE FLAT COLOUR — a studio packshot on white — else null (UI climb
 * 2026-11-09, phone UX hunt). The blurred copy behind a contained photo is right for real photos, whose edges carry the
 * room; behind a white-background bike it painted a pink-grey smear above and a grey band below, meeting the white photo at
 * hard seams, so the first screen looked half-loaded. Read from the backdrop's own 64px source (already loaded, same-origin
 * /_next/image output): 16×16, the outer ring, every channel within 12 of the others → its mean.
 * ⚠️ A tainted canvas (a cross-origin mock image) throws on getImageData: caught → null → the blur stays. Any doubt keeps
 * the blur, which is what every photo had before.
 */
/**
 * Which edges of the photo meet a gutter in its box: 'x' = a photo narrower than the box (bars left and right), 'y' = a wider one.
 * Only those edges decide the fill (blind test, 25 Dec 2026): a phone that touches the photo's BOTTOM edge kept the blurred bars
 * beside a white studio shot, though nothing is drawn under it.
 */
export function gutterSides(el: HTMLImageElement): 'all' | 'x' | 'y' {
  const { naturalWidth: w, naturalHeight: h, clientWidth: bw, clientHeight: bh } = el
  if (!w || !h || !bw || !bh) return 'all'
  const photo = w / h, box = bw / bh
  return Math.abs(photo - box) < 0.01 ? 'all' : photo < box ? 'x' : 'y'
}

export function edgeColor(el: HTMLImageElement, sides: 'all' | 'x' | 'y' = 'all'): string | null {
  try {
    const n = 16
    const canvas = document.createElement('canvas')
    canvas.width = n
    canvas.height = n
    const ctx = canvas.getContext('2d', { willReadFrequently: true })
    if (!ctx) return null
    ctx.drawImage(el, 0, 0, n, n)
    const d = ctx.getImageData(0, 0, n, n).data
    const lo = [255, 255, 255], hi = [0, 0, 0], sum = [0, 0, 0]
    let count = 0
    for (let y = 0; y < n; y++) {
      for (let x = 0; x < n; x++) {
        const onX = x === 0 || x === n - 1, onY = y === 0 || y === n - 1
        if (!(sides === 'x' ? onX : sides === 'y' ? onY : onX || onY)) continue
        const i = (y * n + x) * 4
        // A transparent border (a cut-out PNG/WebP) is no colour at all: drawn, it reads as black — keep the blur (commit review).
        if (d[i + 3] < 250) return null
        for (let c = 0; c < 3; c++) { const v = d[i + c]; lo[c] = Math.min(lo[c], v); hi[c] = Math.max(hi[c], v); sum[c] += v }
        count++
      }
    }
    // 12, not 24 (commit review): a false "flat" leaves a visible step against a shaded studio sweep; a false "not flat" only
    // keeps the blur every photo had. When in doubt, the blur.
    if ([0, 1, 2].some((c) => hi[c] - lo[c] > 12)) return null
    // …AND THE MIDDLE MUST NOT BE FLAT TOO (commit review): a packshot has a subject. A whole image of one colour is a blank
    // frame — or a privacy browser's fake canvas data (Firefox resistFingerprinting), which would whiten every real photo's
    // gutters. Either way: the blur.
    let inner = 0
    for (let y = 4; y < n - 4; y++) {
      for (let x = 4; x < n - 4; x++) {
        const i = (y * n + x) * 4
        for (let c = 0; c < 3; c++) inner = Math.max(inner, Math.abs(d[i + c] - sum[c] / count))
      }
    }
    if (inner <= 12) return null
    const [r, g, b] = sum.map((v) => Math.round(v / count))
    return `rgb(${r}, ${g}, ${b})`
  } catch {
    return null
  }
}

/**
 * IS THIS <img> SHOWING `img`? A reused gallery instance can deliver the PREVIOUS photo's load event to the current handler
 * (commit review), so both load handlers in BlurFillImage check identity first. next/image serves the photo through
 * /_next/image?url=<src>&w=…; unoptimized (mocks), it is the URL itself. The comparison is exact on the normalized URL —
 * never a substring (`/p/a.jpg` must not match `/p/a.jpg?v=2`). Any doubt → false → nothing is stamped.
 */
export function isShowing(el: HTMLImageElement, img: string): boolean {
  try {
    const here = window.location.href
    const u = new URL(el.currentSrc || el.src, here)
    const shown = u.pathname === '/_next/image' ? u.searchParams.get('url') : u.href
    if (shown == null) return false
    // ⚠️ THROUGH THE LOADER'S OWN ORIGIN SWAP (commit review): on the box, src/lib/image-loader.ts hands the optimizer
    // `url=<internal origin>` for a public storage photo, so comparing with the public URL alone never matched in production
    // and the fill silently never ran. ⚠️ AND THROUGH /listing-images?key=… (the loader's own form since 2026-11-26): without it no
    // photo matched again, and the fill was off everywhere until 25 Dec 2026. Any of the three is this photo; nothing else is.
    const want = new Set([img, internalize(img), listingImageSource(img)].map((x) => new URL(x, here).href))
    return want.has(new URL(shown, here).href)
  } catch {
    return false
  }
}

/** One hero slide that never crops: the full photo (object-contain) over a blurred,
 *  scaled copy of ITSELF so portrait/pano shots fill the frame with their own colors
 *  instead of dead bars, plus a faint repeating eno.vn brand mark in the letterbox
 *  gutters (hidden behind the sharp photo, so only the empty edges are branded — and
 *  when the photo already fits the frame, nothing shows). Only the sharp foreground
 *  carries priority/eager and gates the LCP; the backdrop requests a tiny 64px source
 *  (invisible once blurred) so it's a cheap raster + negligible fetch, never competing
 *  with the hero.
 *  ⛔ `cover` — THE RENTAL SHEET'S PHONE PHOTO (owner-approved 2026-11-14, cook r05 "rental-c"; ListingGallery `sheet`): the
 *  sharp layer alone, `object-cover`, so that one photo CROPS to its square; its priority/fetchPriority are unchanged. */
/**
 * ⚠️ THE PHOTO DOES NOT SCALE ON HOVER, AND THERE IS NO `hover` PROP ANY MORE.
 * This carried `hover && 'transition-transform duration-300 group-hover:scale-[1.02]'` on the <Image>
 * below. It is the same treatment deleted from <ListingCard> on 2026-08-05 (the reason is written out
 * on that file's <Image>): scaling product imagery on hover is a recognisable generated-UI signature,
 * and on a marketplace where the buyer is judging condition from the photograph it works against the
 * one job the picture has. That decision was made for the feed and never reached the PDP, so the same
 * JPEG behaved differently in two frames of the same flow. The prop went with the class rather than
 * being left behind as a dead API.
 */
function BlurFillImage({ img, alt, sizes, mock, priority, eager, cover = false, plain = false }: {
  img: string; alt: string; sizes: string; mock?: boolean; priority?: boolean; eager?: boolean
  /** The rental sheet (ListingGallery `sheet`): the photo fills the frame — only the sharp layer renders. */
  /** `'flush'`: filled, with no sheet edge over its bottom (the computer's rental mosaic), so the mark keeps its own corner. */
  cover?: boolean | 'flush'
  /** The goods sheet (ListingGallery `plain`): the whole photo on the frame's own white — only the sharp layer renders. */
  plain?: boolean
}) {
  // No gutter treatment at all: a filled frame has no gutters (`cover`), a plain one shows the page's white (`plain`).
  const sharpOnly = cover || plain
  // A photo that failed to load takes its mark with it — never an eno.vn wordmark over an empty frame.
  // Keyed by the source, so a reused instance showing a different photo starts clean.
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  // A packshot's flat edge colour (edgeColor above), keyed by the source like failedSrc. When set, the blurred copy fades out
  // (opacity, NOT unmounted — it stays the eager-loaded backdrop the LCP note below is about) and the gutters take that colour.
  const [flat, setFlat] = useState<{ src: string; color: string } | null>(null)
  // ⚠️ ONLY ONCE THE SHARP PHOTO IS IN (commit review): the fill covers the frame, so applied on the 64px backdrop's load it
  // turned a slow connection's blurred preview into a blank white rectangle until the photo arrived. Keyed by source too.
  const [sharpSrc, setSharpSrc] = useState<string | null>(null)
  // A → B → A: neither "A's sharp photo is in" nor A's sampled colour survives the visit to B (commit review) — the
  // reset-during-render pattern, so the return samples and waits again (from cache both fire at once). A failed sharp photo
  // never gets the fill; one that loads after all clears its failure (its mark comes back too).
  const [sharpFor, setSharpFor] = useState(img)
  if (sharpFor !== img) { setSharpFor(img); setSharpSrc(null); setFlat(null) }
  // The colour was read beside THIS box's gutters: a turned phone or a resized window may put them on edges nobody checked, so the
  // blur comes back (width only: a phone's address bar changes the height all the time).
  const flatOn = flat !== null
  useEffect(() => {
    if (!flatOn) return
    const width = window.innerWidth
    const onResize = () => { if (window.innerWidth !== width) setFlat(null) }
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [flatOn])
  const flatFill = flat?.src === img && sharpSrc === img && failedSrc !== img ? flat.color : null
  return (
    <>
      {/* quality MUST be one of next.config `qualities: [60, 70]` — any other value (e.g. the
          old 40) makes the optimizer 400 and the blur backdrop silently vanish in prod. */}
      {/* ⚠️ BOTH PHOTO LAYERS DIM 8% IN DARK MODE (category-art.tsx's precedent, and the feed card's):
          a packshot lit for a white ground is the brightest thing on the dark canvas. The lightbox
          below is NOT dimmed — it is the explicit full view, where colour judgement happens. */}
      {/* ⚠️ EAGER ON THE LCP PHOTO (measured 2026-09-29, Lighthouse on a rental PDP): this scaled
          backdrop is the LARGEST painted image, so Chrome reported IT as the LCP element — and it was
          lazy, i.e. held until after hydration. It is a 64px source, so loading it eagerly costs ~1 KB
          and does not compete with the sharp layer's fetchPriority=high. */}
      {/* `cover` (the rental sheet): no backdrop, no gutter fill, no gutter texture — a filled frame has no gutters. */}
      {/* ⛔ alt={alt}, NOT "" (Seobility crawl 3, 2026-11-24: 1,262 listing pages "images without alt" — this copy is each one's
          only image without it; Seobility counts an empty alt as missing). `aria-hidden` keeps it out of the accessibility tree,
          so a screen reader still meets the photo's words once, on the sharp layer below. */}
      {!sharpOnly && (
      <Image
        src={img} alt={alt} fill sizes="64px" quality={60} unoptimized={mock || undefined} aria-hidden loading={priority || eager ? 'eager' : undefined}
        // A late load event from the PREVIOUS photo (a reused instance) must not stamp its colour on this one: isShowing.
        onLoad={(e) => {
          const el = e.currentTarget
          if (!isShowing(el, img)) return
          const c = edgeColor(el, gutterSides(el))
          if (c) setFlat({ src: img, color: c })
        }}
        className={cn('scale-110 object-cover blur-2xl transition-opacity duration-150 dark:brightness-[0.92]', flatFill && 'opacity-0')}
      />
      )}
      {/* The packshot's flat gutter (edgeColor): its own edge colour, dimmed in dark mode like the photo it continues. */}
      {flatFill && !sharpOnly && <span aria-hidden className="pointer-events-none absolute inset-0 animate-in fade-in duration-150 dark:brightness-[0.92]" style={{ backgroundColor: flatFill }} />}
      {/* ⚠️ 0.08, NOT 0.7 (owner, 2026-09-30, I-MARK-DENSITY option B). At 0.7 the repeating tile read
          as a pattern printed over the gutters — a dense field of wordmarks beside a photo that already
          carries its own ImageMark. At 0.08 it is a texture you notice only on a wide letterbox. The
          per-photo <ImageMark> below is unchanged: the brand mark on the image is the real one. */}
      {!sharpOnly && <span aria-hidden className="pointer-events-none absolute inset-0 bg-repeat opacity-[0.08] [background-image:url('/watermark.svg?v=6e37f5ef')] [background-size:116px_80px] md:[background-size:248px_171px]" />}
      <Image
        src={img}
        alt={alt}
        fill
        sizes={sizes}
        /**
           * ⛔ 60, NOT 70 — THE LAST TIER SPLIT IN THE APP, AND IT COST A SECOND ENCODE.
           * Every other <Image> asks for 60; this one asked for 70, so a photo that appears BOTH
           * here and somewhere sized the same (the video poster in this very file uses 60 at the
           * same `sizes`) was optimized TWICE — identical source, identical width, two cold sharp
           * encodes, two cache entries. Measured on the origin's 8h log 2026-09-20: 1,149 of 7,501
           * (master, width) pairs were encoded at BOTH qualities — 15% of all the work.
           * The tier cost bytes too: at w=1080, q70 = 36,302 B vs q60 = 28,471 B, so the LCP image
           * on every PDP was 28% heavier.
           * ⚠️ 70 STAYS IN `images.qualities` though nothing emits it now: Cloudflare holds cached
           * HTML and Meta's crawler holds URLs still carrying `q=70`, and Next 16 REJECTS an
           * unlisted quality rather than clamping. Dropping it from the allowlist would 400 them.
           */
          quality={60}
        unoptimized={mock || undefined}
        priority={priority}
        /* ⚠️ `priority` IN NEXT 16 IS THE PRELOAD ONLY; `fetchPriority` IS WHAT MAKES IT HIGH, on the
           <link> and the <img> both (see the note on ListingCard's LCP photo). Only this sharp layer —
           never the 64px backdrop above, which must not compete with it. */
        fetchPriority={priority ? 'high' : undefined}
        loading={eager && !priority ? 'eager' : undefined}
        // `plain` (the goods sheet, build 7): multiplied onto the frame's field grey in light mode — a packshot's white becomes
        // the field (PLAIN_FRAME); never in dark mode, where it would black the photo.
        className={cn(cover ? 'object-cover' : 'object-contain', 'dark:brightness-[0.92]', plain && 'mix-blend-multiply dark:mix-blend-normal')}
        onLoad={(e) => { if (isShowing(e.currentTarget, img)) { setSharpSrc(img); setFailedSrc((f) => (f === img ? null : f)) } }}
        onError={() => setFailedSrc(img)}
      />
      {/* Both phone sheets lay a 16px white edge over the photo's bottom: the mark rides above it — 28px up on the rental
          sheet (the counter's line; the counter moved to the centre for it), 16px up on the goods sheet's whole photo. */}
      {failedSrc !== img && <ImageMark src={img} fit={cover ? 'cover' : 'contain'} className={cover === true ? 'bottom-7' : plain ? '-translate-y-4' : undefined} />}
      <span className="img-watermark" aria-hidden />
    </>
  )
}

/** Photo gallery: full-width swipe carousel on mobile (buyers judge condition
 *  from photos — 45%-wide mosaic tiles were too small on a phone), Airbnb-style
 *  mosaic ≥md, and a full-screen lightbox with swipe nav + double-tap zoom. */
export function ListingGallery({ images, title, video, showAllLabel = 'Show all photos', variant = 'auto', sheet = false, plain = false, mosaic = false }: Props) {
  // The lightbox chrome (Close/Previous/Next) and the video thumb are icon-only, so their
  // aria-label IS their whole accessible name — it has to follow the viewer's language.
  // eslint's i18n rule is configured with ignoreProps:true / noAttributeStrings:false and
  // sees none of it, which is how these four sat in English for every locale.
  const { tr } = useLanguage()
  // The photo's accessible name: one template per shape, so "photo" / "of" are translated and the word
  // order is the translation's (the English "— photo 3" was read out in every language).
  const photoAlt = (n: number, total?: number) => total
    ? fillBilingual(tr('{title} — photo {n} of {total}', '{title} — ảnh {n}/{total}'), '{title} — photo {n} of {total}', { title, n: String(n), total: String(total) })
    : fillBilingual(tr('{title} — photo {n}', '{title} — ảnh {n}'), '{title} — photo {n}', { title, n: String(n) })
  const hasVideo = !!video && images.length > 0
  const mediaCount = images.length + (hasVideo ? 1 : 0)
  // The computer's rental mosaic (`mosaic`): the photos under the wide one — 2 to 4; with fewer the gallery is the framed one.
  const tiles = mosaic && variant !== 'mobile' && images.length >= 3 ? images.slice(1, 5) : []
  const [open, setOpen] = useState(false)
  /**
   * ⛔ THE LIGHTBOX HAD AN ENTRANCE AND NO EXIT, WHICH IS THE MOST JARRING THING ON THE PAGE. A
   * full-screen 92%-black scrim faded IN over 150ms and then vanished in a single frame, because
   * `{open && …}` unmounts the node in the same commit that closes it — so a declared
   * `animate-out` could never run. Emil's framework calls this out directly: elements disappearing
   * without transition feel broken, and this is the one overlay in the app that had no exit.
   * ⚠️ `closing` KEEPS THE NODE ALIVE FOR THE EXIT FRAME and `onAnimationEnd` unmounts it, so the
   * dialog is gone from the tree the moment the animation lands rather than lingering.
   * ⚠️ 100ms OUT AGAINST 150ms IN, per the house rule that overlays close faster than they open.
   */
  const [closing, setClosing] = useState(false)
  /** The scrim element, read only to ask whether an exit animation is actually running. */
  const scrimRef = useRef<HTMLDivElement | null>(null)
  /**
   * ⛔ THE EXIT MUST NOT DEPEND ON AN EVENT THAT CAN NEVER ARRIVE. A reviewer refuted the
   * animationend-only version: while `closing` is true this component keeps a `fixed inset-0`
   * scrim mounted and the body scroll locked, so any load where the exit animation is CANCELLED
   * (a class change mid-flight) or never runs at all (a user or accessibility stylesheet with
   * `animation: none`, a backgrounded tab that never ticks) left the lightbox stuck open over the
   * page with no way out. The repo's own reduced-motion rule happens to dodge it — it forces
   * `animation-duration: 0.01ms` rather than `none`, so the event still fires — but that is a rule
   * this component does not own and must not rely on.
   * ⚠️ REACT HAS NO `onAnimationCancel`, which is why this is a deadline rather than a second
   * handler: one timer covers cancel, never-started and never-ticked alike.
   * ⚠️ 400ms against a 100ms exit — long enough that it never pre-empts the real animation on a
   * slow frame, short enough that a stuck overlay clears before anyone reaches for the tab bar.
   * The cleanup cancels it the instant `animationend` wins, so the normal path costs nothing.
   */
  useEffect(() => {
    if (!closing) return
    /**
     * ⛔ LEAVING THE LIGHTBOX RETURNS YOU TO THE PHOTO YOU WERE LOOKING AT. The page gallery used to
     * stay wherever it was when the lightbox opened: open on photo 2, swipe to 4 inside, close — and
     * the carousel still read "2 / 5", so the reader lost their place at the moment they came back.
     * Synced HERE, as the exit STARTS, not in the unmount cleanup: the scrim is still ~92% black for
     * this frame, so the jump happens behind it and the fade reveals the right photo, instead of the
     * carousel visibly snapping sideways after the overlay has gone.
     * `instant`, not smooth: a smooth scroll would still be travelling when the scrim clears.
     * Mobile slot = photo index + 1 when the video is slot 0; the desktop viewport's `sel` counts the
     * same way. A `md:hidden` scroller has clientWidth 0 on desktop and is skipped.
     */
    const slot = idx + (hasVideo ? 1 : 0)
    const scroller = mobileScrollerRef.current
    if (scroller && scroller.clientWidth > 0) {
      scroller.scrollTo({ left: slot * scroller.clientWidth, behavior: 'instant' })
      setSlide(slot)
    }
    setSel(slot)
    // ⛔ ASK THE ELEMENT WHETHER AN EXIT ANIMATION EXISTS — the deadline alone made dismissal WORSE
    // for the readers it was meant to protect. With animations suppressed the old code closed
    // instantly; the deadline held a full-screen scrim with the scroll lock on for 400ms after
    // every Escape, back or tap. So the no-animation case has to be detected, not waited out.
    //
    // ⛔ `getComputedStyle`, NOT `getAnimations()`, AND THE DIFFERENCE IS THE WHOLE FIX. The first
    // version asked `el.getAnimations()` inside one `requestAnimationFrame`, and two reviewers
    // independently refuted it: WAAPI is populated after style recalc, which a single rAF does not
    // guarantee has run for a class applied in the same commit. An empty list there does not mean
    // "no animation", it means "not yet" — and acting on it tears the scrim down instantly, which
    // is precisely the missing-exit bug this code exists to remove. `getComputedStyle` FORCES the
    // recalc and answers about the cascade rather than about timing, so it cannot be early.
    // ⚠️ This runs in the effect body, after React has committed the `animate-out` class to the
    // DOM and before paint, which is why no rAF is needed at all.
    // ⚠️ An empty string (jsdom, and any engine that does not resolve the longhand) reads as no
    // animation and closes immediately — the safe direction: dismissal always works, and the worst
    // case is an exit that does not animate, never an overlay that will not go away.
    const el = scrimRef.current
    const anim = el ? getComputedStyle(el).animationName : ''
    if (!anim || anim === 'none') { setClosing(false); setOpen(false); return }
    // The remaining case is an animation that starts and is then CANCELLED — no `animationend`
    // ever arrives for it. 400ms against a 100ms exit is far enough clear not to pre-empt a slow
    // frame, and short enough that a stuck scrim clears before anyone reaches for the tab bar.
    const t = setTimeout(() => { setClosing(false); setOpen(false) }, 400)
    return () => clearTimeout(t)
  }, [closing])
  const closeLightbox = useCallback(() => { setClosing(true) }, [])
  const [idx, setIdx] = useState(0)
  const [slide, setSlide] = useState(0) // mobile carousel position (for the n/N chip)
  const [sel, setSel] = useState(0) // desktop viewport selection (video = slot 0 when present)
  /** The mobile scroll-snap strip, so closing the lightbox can bring it to the photo last shown. */
  const mobileScrollerRef = useRef<HTMLDivElement | null>(null)
  const startX = useRef<number | null>(null)

  // Double-tap zoom state: null = fit; {tx,ty} = zoomed at ZOOM, panned by (tx,ty).
  const [zoom, setZoom] = useState<{ tx: number; ty: number } | null>(null)
  // Lightbox photos that failed to load (by source), so their eno.vn mark is not left floating.
  const [lightboxFailed, setLightboxFailed] = useState<ReadonlySet<string>>(() => new Set())
  /**
   * ⛔ A DIRECTLY MANIPULATED ELEMENT MUST NOT CARRY A TRANSITION. The zoomed photo had
   * `transition-transform duration-200` permanently, while `onTouchMove` rewrote its transform on
   * every frame — so the browser restarted a 200ms ease on each one and the picture trailed the
   * finger by a fifth of a second. Apple's rule is that touch and content move together; a
   * transition on the thing you are holding is the most direct way to break that.
   * The transition still runs for the zoom TOGGLE, which is a state change and should animate.
   */
  const [panning, setPanning] = useState(false)
  /**
   * HOW FAR THE FINGER HAS CARRIED THE PHOTO, in px, while fit-to-screen.
   * ⛔ THE PHOTO USED TO NOT MOVE AT ALL: 200px of drag moved it 0px, because paging was decided
   * entirely in `onTouchEnd` and nothing rendered in between. A gesture with no continuous feedback
   * cannot tell you whether it has been understood, whether it is far enough, or which way it will
   * go — the reader is guessing until they let go. Direct manipulation is the whole point of a
   * photo viewer.
   * ⚠️ It is NOT a second source of truth for which photo is showing — `idx` still is. This is
   * offset only, and it returns to 0 on release either way.
   */
  const [dragX, setDragX] = useState(0)
  /**
   * SWIPE DOWN (OR UP) TO CLOSE — the photo viewer gesture every native gallery has (owner, 2026-09-14: "make sure all
   * pages panels are closed on swipe action use mobile native swiping all across the app properly"). The vertical axis
   * was locked out and ignored before, so the lightbox could only be left by its X, a tap on the scrim or the back key.
   * The photo follows the finger and fades; past 120px, or a flick, it closes through the same `closeLightbox` the X
   * uses. Never while zoomed (that drag pans) and never after a second finger joined (a pinch).
   * ⚠️ THE FLICK IS THE RELEASE VELOCITY, the house swipe grammar (use-swipe-dismiss): moving away from the start at
   * over SWIPE_FLICK_VELOCITY px/ms across the last 100ms, having travelled SWIPE_FLICK_MIN_PX. It was |dy| / the
   * WHOLE gesture's duration ≥ 0.5 over ≥ 40px — the dwell before the finger moves counts against it, so an ordinary
   * flick (0.16–0.18 px/ms averaged) snapped back and only a 120px drag closed the photo.
   */
  const [dragY, setDragY] = useState(0)
  /** A committed swipe's two-frame settle (the slide-in), so a new touch can FLUSH it rather than be overwritten by it. */
  const settle = useRef<{ frame: number; run: () => void } | null>(null)
  /** This gesture's vertical travel over time, for the release velocity. Reset on touchstart. */
  const ySamples = useRef<Array<{ t: number; p: number }>>([])
  const pinched = useRef(false)
  // After a BROWSER pinch-zoom (the `pinch-zoom` touch-action hands two fingers to the browser) a later one-finger drag is
  // a pan around the zoomed view, not a dismissal — `pinched` only covers the gesture the second finger joined (opus).
  const browserZoomed = () => typeof window !== 'undefined' && (window.visualViewport?.scale ?? 1) > 1.01
  /**
   * Which way this gesture was going when it declared itself: 'x' tracks, 'y' never will.
   * ⚠️ DECIDED ONCE PER GESTURE, NOT PER MOVE. Re-testing `|dx| < |dy|` on every touchmove let a
   * swipe that drifted vertically half-way through simply stop updating — the photo froze at
   * whatever offset it had reached and sat there until release, which looks like the app hanging.
   * A reviewer caught it. Locking the axis on the first move that is big enough to mean something
   * is also what a native pager does.
   */
  const dragAxis = useRef<'x' | 'y' | null>(null)
  /** Timestamp of touchstart, so a flick can be told from a slow drag. */
  const startT = useRef<number>(0)
  /** Start Y, so a flick can be told from a vertical gesture that happens to drift sideways. */
  const startY = useRef<number | null>(null)
  const lastTap = useRef<{ t: number; x: number; y: number } | null>(null)
  const panStart = useRef<{ x: number; y: number; tx: number; ty: number } | null>(null)
  const frameRef = useRef<HTMLDivElement>(null)

  const last = images.length - 1
  const goTo = (n: number) => setIdx(Math.max(0, Math.min(last, n)))
  /** ⚠️ `setClosing(false)` IS BELT AND BRACES, NOT A FIX FOR A LIVE BUG. Both close paths clear
   *  `closing` and `open` together, so a lightbox that is closing is still on screen and no
   *  thumbnail is reachable underneath it — a reviewer's "reopen mid-exit" case cannot be reached
   *  today. It costs one call to guarantee a fresh open never inherits `animate-out` plus an armed
   *  400ms timer, and removes the need to re-derive that argument next time this file changes. */
  // `setDragY(0)`: a swipe-down dismissal leaves the photo where the finger let go, so the next open must start centred.
  // iOS 1.3: the app's native photo viewer takes the tap when the shell draws photos (ios-shell-bridge openNativePhotos).
  const openWeb = (n: number) => { setClosing(false); setDragY(0); setIdx(n); setOpen(true) }
  const openAt = (n: number) => { if (openNativePhotos(images, n, title, () => openWeb(n))) return; openWeb(n) }

  // Leaving a photo (or the lightbox) always resets the zoom.
  useEffect(() => { setZoom(null) }, [idx, open])

  // While the lightbox is open, freeze the page behind it: lock body scroll + kill overscroll
  // so swipes (up/down/left/right) on the photo never move the background. Restore on close.
  // Escape closes; ←/→ navigate (the touch handlers below cover swipe nav on mobile). A synthetic
  // history entry makes the Android system back button (and browser Back) close the lightbox
  // rather than leaving the listing; the cleanup pops it back if the lightbox was closed some
  // other way (✕/backdrop/Escape), keeping the history stack balanced.
  useEffect(() => {
    if (!open) return
    const body = document.body
    const prevOverflow = body.style.overflow
    const prevOverscroll = body.style.overscrollBehavior
    body.style.overflow = 'hidden'
    body.style.overscrollBehavior = 'none'
    // Native status bar → light glyphs while this near-black overlay is up (a no-op on web).
    // Released in the cleanup below, which React runs on EVERY exit — ✕, backdrop, Escape, the
    // Android hardware back button, the iOS edge-swipe — so the bar can never be left with dark
    // glyphs sitting invisibly on black.
    const releaseStatusBar = pushBlackStatusBar()
    window.history.pushState({ lightbox: true }, '')
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') closeLightbox()
      else if (e.key === 'ArrowLeft') setIdx((n) => Math.max(0, n - 1))
      else if (e.key === 'ArrowRight') setIdx((n) => Math.min(last, n + 1))
      else if (e.key === 'Tab') {
        // ⚠️ TAB STAYS INSIDE. `aria-modal` promises the page behind is unreachable, and moving focus
        // in is only half of that: from Close, Tab used to walk straight out into the links and
        // buttons UNDER the scrim, where Enter would fire a control nobody can see. It wraps at both
        // ends instead. Every control in here renders only while visible (the arrows and the thumb
        // rail are conditional), so a plain query is the whole list.
        const root = scrimRef.current
        if (!root) return
        // `a[href]`, never a bare `[href]`: every icon's SVG <use href> matched it, so the "last control" was a glyph inside
        // Close and Tab walked out of the dialog (found 2026-10-26, testing the Video view's trap).
        // Shown controls only: a display:none one is never focused, so a trap ending on it let Tab walk out past it.
        const items = Array.from(root.querySelectorAll<HTMLElement>('button:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])'))
          .filter((el) => typeof el.checkVisibility !== 'function' || el.checkVisibility({ visibilityProperty: true }))
        if (!items.length) return
        const a = document.activeElement
        const outside = !(a instanceof Node) || !root.contains(a)
        if (e.shiftKey ? outside || a === root || a === items[0] : outside || a === items[items.length - 1]) {
          e.preventDefault()
          ;(e.shiftKey ? items[items.length - 1] : items[0]).focus()
        }
      }
    }
    const onPop = () => closeLightbox()
    window.addEventListener('keydown', onKey)
    window.addEventListener('popstate', onPop)
    return () => {
      body.style.overflow = prevOverflow
      body.style.overscrollBehavior = prevOverscroll
      releaseStatusBar()
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('popstate', onPop)
      if (window.history.state?.lightbox) window.history.back()
    }
  }, [open, last])

  // Focus in on open, back on close. ITS OWN EFFECT, keyed on `open` alone: the one above also re-runs
  // when `last` changes, and a restore there would pull focus out of a lightbox that is still open.
  useEffect(() => {
    if (!open) return
    /**
     * ⛔ A DIALOG MOVES FOCUS IN AND GIVES IT BACK. This one did neither: while it was open focus
     * stayed on the photo button UNDER the scrim (a screen reader was still reading the page, and
     * Tab walked the page behind a modal), and on close it fell to <body>, so a keyboard user was
     * thrown back to the top of the document.
     * ⚠️ WHERE IT GOES DEPENDS ON HOW THE LIGHTBOX WAS OPENED — Base UI's own rule for its dialogs.
     * From the keyboard (the opener is :focus-visible) it lands on Close, the one control that
     * matters, with its ring. From a tap it lands on the dialog itself (tabIndex -1): WebKit paints a
     * :focus-visible ring on programmatic focus, so focusing Close after a tap would draw a ring on
     * every iPhone open — globals.css excludes exactly the `[tabindex="-1"][role="dialog"]` shape
     * from the ring for that reason. Either way focus is inside and VoiceOver announces the dialog.
     * Tab is kept inside by the key handler below. ⚠️ Moving to the Base UI Dialog (an inert page
     * behind it, so a screen reader's virtual cursor cannot wander out either) is the complete fix and
     * a separate refactor: the gesture handlers below were tuned over many rounds and are left alone.
     */
    const opener = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null
    const fromKeyboard = !!opener && opener.matches(':focus-visible')
    const closeBtn = scrimRef.current?.querySelector<HTMLElement>('[data-lightbox-close]')
    ;(fromKeyboard && closeBtn ? closeBtn : scrimRef.current)?.focus({ preventScroll: true })
    return () => {
      // Give focus back to what opened it — the photo button, still in the page. preventScroll:
      // restoring focus must never move the page the reader is returning to. After a TAP on iOS
      // nothing held focus (WebKit does not focus a tapped button), so there is nothing to restore
      // and focusing the photo instead would paint WebKit's programmatic-focus ring on it.
      if (opener?.isConnected) opener.focus({ preventScroll: true })
    }
  }, [open])

  if (images.length === 0) {
    // Radius tracks the real gallery (square on mobile) so the empty state doesn't flash a
    // different shape than what replaces it.
    return <div className="h-[300px] w-full rounded-none md:rounded-2xl bg-tint" />
  }


  // Toggle zoom centered on the tapped/clicked point: with `translate(t) scale(S)`
  // (origin center) a point p from center maps to S·p + t, so keeping the tapped
  // point stationary needs t = p·(1−S). Pan is clamped so the photo edge never
  // crosses the frame center.
  const toggleZoom = (clientX: number, clientY: number) => {
    if (zoom) { setZoom(null); return }
    const rect = frameRef.current?.getBoundingClientRect()
    if (!rect) return
    const px = clientX - (rect.left + rect.width / 2)
    const py = clientY - (rect.top + rect.height / 2)
    setZoom({ tx: px * (1 - ZOOM), ty: py * (1 - ZOOM) })
  }
  const panBounds = () => {
    const rect = frameRef.current?.getBoundingClientRect()
    return { maxX: rect ? ((ZOOM - 1) * rect.width) / 2 : 0, maxY: rect ? ((ZOOM - 1) * rect.height) / 2 : 0 }
  }
  const clampPan = (tx: number, ty: number) => {
    const { maxX, maxY } = panBounds()
    return { tx: Math.max(-maxX, Math.min(maxX, tx)), ty: Math.max(-maxY, Math.min(maxY, ty)) }
  }
  /** Under the finger the zoomed photo's edge GIVES (rubber band) rather than stopping dead; release settles it to clampPan. */
  const rubberPan = (tx: number, ty: number) => {
    const { maxX, maxY } = panBounds()
    return { tx: rubberBand(tx, -maxX, maxX), ty: rubberBand(ty, -maxY, maxY) }
  }

  return (
    <>
      {images.length === 1 && !hasVideo ? (
        <Button
          variant="bare"
          size="none"
          onClick={() => openAt(0)}
          // Corners: SQUARE on mobile (owner 2026-07-24, screenshot of the mobile PDP: "no
          // corner roundings, make it straight square"), rounded from md up where the media
          // sits inside a card. This single-photo branch renders on BOTH breakpoints, so the
          // radius has to be the responsive pair, not a removal.
          className="group block w-full overflow-hidden rounded-none md:rounded-2xl cursor-pointer active:scale-100"
        >
          {/* SQUARE on every breakpoint (owner 2026-07-23: desktop first, then "in mobile
              web ios and android … square viewport for images and videos"). This file is
              also the Capacitor WebView the native apps load, so mobile-web square IS the
              iOS/Android square. */}
          {/* Same desktop height cap as the mosaic below (P-GALLERY-DESKTOP, see there); `md:` only — the
              phone keeps its full square. */}
          <div data-protected className={cn('relative aspect-square w-full overflow-hidden md:max-h-[max(24rem,calc(100dvh-19rem))]', plain ? PLAIN_FRAME : 'bg-tint')}>
            {/* `sheet` reaches this branch only from the phone mount (md:hidden), so the desktop single photo stays contained. */}
            <BlurFillImage img={images[0]} alt={title} sizes="(max-width:1024px) 100vw, 60vw" mock={isMockImageUrl(images[0])} priority cover={sheet} plain={plain} />
          </div>
        </Button>
      ) : (
        <>
          {variant !== 'desktop' && (<>
          {/* MOBILE: full-width swipeable carousel — each slide is a SQUARE viewport
              (owner 2026-07-23: "square viewport for images and videos" on mobile web =
              the iOS/Android Capacitor apps). n/N counter so buyers know more angles
              exist. Scroll-snap only, no JS animation; tap opens the lightbox at that photo. */}
          <div data-protected className="relative md:hidden">
            <div
              // Square corners (owner 2026-07-24). The radius lived on the SCROLLER, so it
              // clipped the whole strip rather than each slide — dropping it here is what
              // actually squares the mobile viewport.
              /* ⚠️ `overscroll-x-contain` matches every other horizontal strip in the app
                 (shelf.tsx's RAIL_SCROLLER, the ladder, the facet bar). Without it a sideways
                 flick that hits either end CHAINS out to the nearest scrollable ancestor — and in
                 the iOS WebView it hands the gesture to swipe-back navigation, so flicking past the
                 last photo leaves the listing entirely. */
              ref={mobileScrollerRef}
              className="scrollbar-none flex snap-x snap-mandatory overflow-x-auto overscroll-x-contain"
              onScroll={(e) => {
                const el = e.currentTarget
                setSlide(Math.round(el.scrollLeft / el.clientWidth))
              }}
            >
              {/* Video is slide 0 — poster = the first photo, autoplays once it's on-screen. */}
              {hasVideo && (
                <div className="relative aspect-square w-full shrink-0 snap-center snap-always overflow-hidden rounded-none">
                  <GalleryVideo src={video!} poster={images[0]} alt={photoAlt(1)} sheet={sheet || plain} />
                </div>
              )}
              {images.map((img, i) => (
                <Button key={i} variant="bare" size="none" onClick={() => openAt(i)} className={cn('relative block aspect-square w-full shrink-0 snap-center snap-always overflow-hidden rounded-none cursor-pointer active:scale-100', plain ? PLAIN_FRAME : 'bg-tint')}>
                  <BlurFillImage img={img} alt={photoAlt(i + 1)} sizes="100vw" mock={isMockImageUrl(img)} priority={i === 0 && !hasVideo} cover={sheet} plain={plain} />
                </Button>
              ))}
            </div>
            {/* ⛔ THE WHITE `.photo-badge` PILL SINCE 2026-11-14 (owner-approved, cook r05: "the photo counter as a white
                pill"): ink on 95% white is ≥ 15:1 over any photo (it was white on black/60, ~5.7:1 by axe). 26px, 700 13,
                tabular figures — "1 / 5" is digits only, so it reads the same in Vietnamese.
                ⚠️ BOTTOM-CENTRE since 2026-09-13: bottom-right belongs to the app-drawn eno.vn mark
                (image-mark.tsx, one corner on every image), and bottom-left is the video slide's
                mute toggle.
                ⛔ …UNDER THE RENTAL SHEET (`sheet`, owner-approved 2026-11-14, cook r05 "rental-c"): 28px up, above the sheet's
                16px edge (z-10 over its z 6) — bottom-CENTRE again since 2026-11-23, when the mark that owns bottom-right was
                drawn again (owner: "apply eno.vn watermark … for all products all images"); it was bottom-right while it was off.
                ⛔ …AND UNDER THE GOODS SHEET (`plain`, owner-approved 2026-11-14, cook r06 "item"): bottom-LEFT, 28px up — but
                bottom-centre (28px up) on a gallery with a video, whose mute toggle owns bottom-left. */}
            <span className={cn('pointer-events-none absolute photo-badge', sheet ? 'bottom-7 left-1/2 z-10 -translate-x-1/2' : plain ? (hasVideo ? 'bottom-7 left-1/2 z-10 -translate-x-1/2' : 'bottom-7 left-3 z-10') : 'bottom-3 left-1/2 -translate-x-1/2')}>
              {slide + 1} / {mediaCount}
            </span>
          </div>
          </>)}

          {variant !== 'mobile' && (<>
          {/* ≥md: Shopee-style — ONE large viewport + a synced thumbnail rail with
              paging arrows (user decision 2026-07-14; replaces the Airbnb mosaic).
              `sel` walks the media entries (video first when present); clicking a
              photo opens the lightbox at that photo. eager (NOT priority): both
              breakpoints mount CSS-hidden, priority would double-fetch on phones. */}
          {/* SQUARE viewport at FULL column width (owner 2026-07-23, second pass:
              "make sure image uses full available width" — overrides the 560px cap from
              the same morning; the tall square is the owner's accepted trade). Full width
              also re-seats the page's Share/Save overlay (absolute right-3 top-3 on the
              WRAPPER) onto the image's own corner — the centered cap left them floating
              beside the hero. */}
          {tiles.length > 0 ? (
          <div data-protected data-mosaic="" className="hidden w-full overflow-hidden rounded-2xl md:block">
            {/* The cap keeps the row of photos under it on a short window, as the square frame's does (P-GALLERY-DESKTOP, below). */}
            <div className="relative aspect-[8/5] max-h-[max(20rem,calc(100dvh-26rem))] w-full overflow-hidden bg-tint">
              {hasVideo ? (
                <GalleryVideo src={video!} poster={images[0]} alt={photoAlt(1)} className="rounded-none" />
              ) : (
                <Button variant="bare" size="none" onClick={() => openAt(0)} className="relative block h-full w-full overflow-hidden rounded-none cursor-pointer active:scale-100">
                  <BlurFillImage img={images[0]} alt={photoAlt(1)} sizes="(max-width:1024px) 100vw, 60vw" mock={isMockImageUrl(images[0])} eager cover="flush" />
                </Button>
              )}
            </div>
            <div className={cn('relative mt-2 grid gap-2', MOSAIC_COLS[tiles.length])}>
              {tiles.map((img, i) => (
                <Button key={i} variant="bare" size="none" onClick={() => openAt(i + 1)} className={cn('relative block w-full overflow-hidden rounded-none bg-tint cursor-pointer active:scale-100', MOSAIC_TILE[tiles.length])}>
                  {/* The gallery's own photo, so a tile carries the eno.vn mark and a photo that fails takes its mark with it. */}
                  <BlurFillImage img={img} alt={photoAlt(i + 2, images.length)} sizes={MOSAIC_SIZES[tiles.length]} mock={isMockImageUrl(img)} cover="flush" />
                </Button>
              ))}
              <Button variant="bare" size="none" onClick={() => openAt(0)} /* Below lg a tile is narrower than the label: there it sits bottom-centre on the wide photo, the framed gallery's place. */
                className="absolute bottom-2 right-2 max-lg:-top-12 max-lg:right-auto max-lg:bottom-auto max-lg:left-1/2 max-lg:-translate-x-1/2 flex min-h-8 items-center rounded-full bg-plate-fill px-3 text-t-meta font-semibold text-on-plate shadow-plate cursor-pointer active:scale-100">
                {fillBilingual(tr('All {n} photos', 'Tất cả {n} ảnh'), 'All {n} photos', { n: String(images.length) })}
              </Button>
            </div>
          </div>
          ) : (
          <div data-protected className="hidden w-full md:block">
            {/* ⚠️ CAPPED AT max(24rem, 100dvh − 19rem) (owner, 2026-09-30, P-GALLERY-DESKTOP). A full-width
                square in the col-7 column was ~720px tall at 1440x900, so the thumbnail rail and the
                description started below the fold. The cap only shortens the frame: the width stays
                full, so a clamped frame is wider than square and the photo layer (object-contain over
                its own blurred copy) shows the WHOLE photo with gutters — nothing is cropped. The
                24rem floor keeps a short landscape window from collapsing the hero. */}
            <div className="relative aspect-square max-h-[max(24rem,calc(100dvh-19rem))] w-full overflow-hidden rounded-2xl bg-tint">
              {hasVideo && sel === 0 ? (
                <GalleryVideo src={video!} poster={images[0]} alt={photoAlt(1)} className="rounded-none" />
              ) : (
                (() => {
                  const photoIdx = hasVideo ? sel - 1 : sel
                  return (
                    <Button variant="bare" size="none" onClick={() => openAt(photoIdx)} className="group relative block h-full w-full overflow-hidden rounded-none cursor-pointer active:scale-100">
                      <BlurFillImage img={images[photoIdx]} alt={photoAlt(photoIdx + 1)} sizes="(max-width:1024px) 100vw, 60vw" mock={isMockImageUrl(images[photoIdx])} eager={photoIdx === 0} />
                    </Button>
                  )
                })()
              )}
              <Button
                variant="bare"
                size="none"
                onClick={() => openAt(hasVideo ? Math.max(0, sel - 1) : sel)}
                /* ⛔ IT NEEDS ITS OWN GROUND, NOT A SHADOW. This is the desktop gallery's only
                   affordance for opening the lightbox, and it was 12px white text over whatever the
                   product photo happens to be — on a white-background shot (which most of this
                   catalogue is) a drop-shadow leaves it barely there, the same failure measured on
                   the icons: contrast 0 against white. Same translucent plate the over-media icons
                   now use, so the two read as one language.
                   ⚠️ BOTTOM-CENTRE since 2026-09-13: bottom-right is where the app-drawn eno.vn mark
                   sits on every image (image-mark.tsx), and the owner asked for that corner to be the
                   same everywhere — the chip moved rather than the mark. Not bottom-left: that is the
                   video slide's mute toggle (a reviewer caught the first move colliding with it).
                   ⛔ THE WHITE PHOTO PLATE, INK LABEL, SINCE 2026-11-14 (owner-approved, cook r05: "over a photo: only white
                   plates"); it was black/55 with white text. Same place, the meta role (13px, nothing under 13). */
                className="absolute bottom-3 left-1/2 -translate-x-1/2 flex items-center gap-1.5 min-h-8 rounded-full bg-plate-fill px-3 text-t-meta font-semibold text-on-plate shadow-plate cursor-pointer active:scale-100"
              >
                <Images className="h-4 w-4" /> <Tr text={showAllLabel} /> · {images.length}
              </Button>
            </div>

            {/* Thumbnail rail — embla carousel pages the strip when it overflows;
                the selected thumb carries the brand border. */}
            <Carousel opts={{ align: 'start', dragFree: true }} className="relative mt-2 px-0.5">
              <CarouselContent className="-ml-2">
                {hasVideo && (
                  <CarouselItem className="basis-auto pl-2">
                    <Button
                      variant="bare"
                      size="none"
                      onClick={() => setSel(0)}
                      aria-label={tr('Video', 'Video')}
                      className={cn('relative h-20 w-20 overflow-hidden rounded-lg border-2 transition-colors cursor-pointer active:scale-100', sel === 0 ? 'border-brand' : 'border-transparent hover:border-line-strong')}
                    >
                      <Image src={images[0]} alt={photoAlt(1, images.length)} fill sizes="80px" quality={60} unoptimized={isMockImageUrl(images[0]) || undefined} className="object-cover" />
                      <span className="absolute inset-0 flex items-center justify-center bg-black/25">
                        <Play className="h-6 w-6 fill-white text-white" />
                      </span>
                    </Button>
                  </CarouselItem>
                )}
                {images.map((img, i) => {
                  const s2 = hasVideo ? i + 1 : i
                  return (
                    <CarouselItem key={i} className="basis-auto pl-2">
                      <Button
                        variant="bare"
                        size="none"
                        onClick={() => setSel(s2)}
                        aria-label={tr('Photo {n} of {total}', 'Ảnh {n}/{total}').replace('{n}', String(i + 1)).replace('{total}', String(images.length))}
                        className={cn('relative h-20 w-20 overflow-hidden rounded-lg border-2 transition-colors cursor-pointer active:scale-100', sel === s2 ? 'border-brand' : 'border-transparent hover:border-line-strong')}
                      >
                        <Image src={img} alt={photoAlt(i + 1, images.length)} fill sizes="80px" quality={60} unoptimized={isMockImageUrl(img) || undefined} className="object-cover" />
                      </Button>
                    </CarouselItem>
                  )
                })}
              </CarouselContent>
              {mediaCount > 6 && (
                <>
                  {/* ⚠️ h-9, NOT h-8 — THE PLATE IS 34px AND 32 DOES NOT HOLD IT. ARROW_GLYPH is
                      28px plus 3px of content-box padding each side, so a 32px button let the disc
                      hang 1px past every edge. This is the third time that arithmetic has caught
                      something in this file; the rule is glyph + 6 ≤ button. */}
                  <CarouselPrevious className="-left-2 h-9 w-9" />
                  <CarouselNext className="-right-2 h-9 w-9" />
                </>
              )}
            </Carousel>
          </div>
          )}
          </>)}
        </>
      )}

      {/* Lightbox */}
      {open && (
        <div
          ref={scrimRef}
          role="dialog"
          aria-modal="true"
          aria-label={title}
          // Focus target for a TAP-opened lightbox — see the open effect. -1: reachable by script only.
          tabIndex={-1}
          /* ⛔ `[touch-action:pinch-zoom]`, NEVER `touch-none` — THIS WAS `touch-none` AND IT KILLED
             ZOOM ON THE ONE SURFACE BUILT FOR EXAMINING A PHOTO. `none` forbids every browser
             gesture including two-finger zoom, across the whole viewport (measured: 390x664, 100%
             of the screen). This repo has already ruled on the exact trade twice — globals.css
             calls a blanket `none` "a WCAG 1.4.4 failure" for the public site and uses
             `pinch-zoom` instead.
             ⚠️ THE JS PAN/SWIPE HANDLERS ARE UNAFFECTED: at scale 1.0 WebKit suppresses
             single-finger panning for `pinch-zoom` exactly as it does for `none`, so the
             onTouchStart/Move logic below still owns the one-finger gesture. What comes back is the
             two-finger one, which nothing here was handling anyway. */
          /** ⚠️ THE FAST PATH ONLY — the deadline beside `closing` is what guarantees the unmount.
           *  `e.target === e.currentTarget` drops animation events bubbling from the media and the
           *  controls inside, which would otherwise tear the lightbox down mid-open. */
          onAnimationEnd={(e) => { if (e.target === e.currentTarget && closing) { setClosing(false); setOpen(false) } }}
          className={cn(
            // ⚠️ SOLID BLACK BELOW sm, AND THE PHOTO EDGE TO EDGE (UI climb 2026-11-09, phone UX hunt): at 92% the listing page
            // showed through — the header, the hero's share and heart, and a ghost "Chat now" right under the photo that read as
            // part of the viewer — and 4% gutters each side shrank the one thing open. Desktop keeps its 92% scrim and inset.
            'fixed inset-0 z-[100] flex [touch-action:pinch-zoom] items-center justify-center overscroll-none bg-black outline-none sm:bg-black/92',
            // ⚠️ ONCE IT IS LEAVING IT MUST STOP TAKING TAPS. A reviewer caught it: the scrim keeps
            // `fixed inset-0` and a live onClick for the whole exit, so a tap-to-close followed
            // straight away by a tap on what is underneath ate the second one — 100ms of dead
            // input on the normal path, 400ms if the deadline is what finishes the job. The pixels
            // are still fading; the control is already gone, which is what the reader believes.
            closing && 'pointer-events-none',
            // ⚠️ `ease-out` ON THE WAY OUT TOO, AND `ease-in` WAS THE OBVIOUS WRONG CHOICE. A
            // reviewer measured it: `ease-in` holds the scrim at 68.5% opacity 50ms into a 100ms
            // exit, so a dismissal that IS fast still feels like it hesitates. An overlay leaving
            // should move the moment it is told to; the curve that does that is the same one the
            // entrance uses. The 100ms-out against 150ms-in is what makes closing feel quicker,
            // not the easing.
            closing ? 'animate-out fade-out duration-100 ease-out' : 'animate-in fade-in duration-150 ease-out',
          )}
          onClick={closeLightbox}
        >
          <IconButton
            size="lg"
            variant="overlay"
            onClick={closeLightbox}
            aria-label={tr('Close', 'Đóng')}
            data-lightbox-close
            // Safe-area term: the lightbox is a fullscreen overlay and the native WebView is
            // edge-to-edge, so a bare top-4 puts Close under the Dynamic Island. 0 on web.
            // `press` on the lightbox controls (Close, Previous, Next): tapped constantly, and with
            // no hover on a phone they otherwise showed nothing until the photo changed.
            // No `icon-shadow-brand` since 2026-11-14: the white photo plate brings its own shadow (--shadow-plate).
            className="press absolute right-4 top-[calc(env(safe-area-inset-top)+1rem)]"
          >
            {/* ⛔ 34px, AND 36 WAS STILL 2px TOO BIG BY MY OWN ARITHMETIC. `variant="overlay"`
                paints a disc behind the glyph with 3px of `box-content` padding, so the plate is
                the glyph box + 6px. `size="lg"` is `h-10` — 40px — so the glyph may be at most 34.
                The original 42px mark made a 48px plate: 8px of overflow on the one control that
                dismisses a fullscreen overlay. The first fix took it to 36 and wrote "inside the
                button with a hair to spare" directly under the sum 36+3+3=42; a reviewer read the
                sum rather than the sentence. 34 + 3 + 3 = 40, exactly the button.
                ⚠️ My own plate sweep missed all of this because it never opened the lightbox. */}
            <X className="h-[34px] w-[34px] shrink-0" />
          </IconButton>

          <div
            ref={frameRef}
            data-protected
            // max-h: on a notched phone (59/34 insets) 78vh put the photo UNDER both overlay controls —
            // Close (y75–115) overlapped the frame by 22px and the thumb rail by 13px. The cap reserves
            // the insets plus the two control bands (Close top, rail bottom), so the controls frame the
            // photo instead of covering it. Inert wherever 78vh already fits: at 0 insets on a 390x844
            // phone, and on a 1280x800 desktop, 78vh is the smaller of the two.
            className="relative h-[78vh] max-h-[calc(100dvh-env(safe-area-inset-top)-env(safe-area-inset-bottom)-9rem)] w-screen max-w-5xl [touch-action:pinch-zoom] overflow-hidden sm:w-[92vw]"
            onClick={(e) => e.stopPropagation()}
            onDoubleClick={(e) => toggleZoom(e.clientX, e.clientY)}
            // A zoomed photo follows the MOUSE (Emil audit, tier 3): on a desktop it showed a grab cursor and could not be
            // panned at all. The same mapping as the double-click zoom, so the point under the cursor is the one shown
            // there. Touch pans with the finger, above; its compatibility mouse events are not 'mouse' pointers.
            onPointerMove={(e) => {
              if (!zoom || e.pointerType !== 'mouse') return
              const rect = frameRef.current?.getBoundingClientRect()
              if (!rect) return
              setZoom(clampPan((e.clientX - (rect.left + rect.width / 2)) * (1 - ZOOM), (e.clientY - (rect.top + rect.height / 2)) * (1 - ZOOM)))
            }}
            onTouchStart={(e) => {
              // A touch inside the previous swipe's two settle frames: finish that settle NOW (the photo to the centre,
              // the transition back on) rather than have it land on this gesture's drag later (review).
              if (settle.current) { cancelAnimationFrame(settle.current.frame); settle.current.run(); settle.current = null }
              const t = e.touches[0]
              startX.current = t.clientX
              startY.current = t.clientY
              startT.current = Date.now()
              ySamples.current = [{ t: startT.current, p: 0 }]
              pinched.current = e.touches.length > 1
              if (zoom) { panStart.current = { x: t.clientX, y: t.clientY, tx: zoom.tx, ty: zoom.ty }; setPanning(true) }
            }}
            onTouchMove={(e) => {
              // Zoomed: single-finger drag pans the photo (transform-only).
              if (zoom) {
                if (!panStart.current) return
                const t = e.touches[0]
                setZoom(rubberPan(panStart.current.tx + (t.clientX - panStart.current.x), panStart.current.ty + (t.clientY - panStart.current.y)))
                return
              }
              /**
               * Fit-to-screen: the photo follows the finger 1:1.
               * ⚠️ AXIS-LOCKED, matching the release rule below. A predominantly VERTICAL drag is
               * not a page gesture and must not drag the photo sideways — otherwise a reader
               * starting a scroll or a dismiss sees the photo lurch.
               * ⚠️ `setPanning(true)` is what suppresses the transition, so the photo tracks the
               * finger instead of easing behind it. It is the same flag the zoom pan uses, and
               * `touchend`/`touchcancel` already clear it — including when the OS takes the touch
               * away, which is the case that once left it stuck true forever.
               */
              /**
               * ⛔ ONE FINGER ONLY. `e.touches[0]` moves during a PINCH too, so without this a
               * two-finger zoom dragged the photo sideways as it scaled — and `touch-action` is
               * `pinch-zoom` here precisely so that gesture belongs to the browser. A reviewer
               * caught it. Anything already dragged is returned before handing the gesture over.
               */
              if (e.touches.length > 1) { pinched.current = true; if (dragX !== 0) setDragX(0); if (dragY !== 0) setDragY(0); dragAxis.current = 'y'; return }
              if (startX.current == null) return
              const t = e.touches[0]
              const dx = t.clientX - startX.current
              const dy = startY.current == null ? 0 : t.clientY - startY.current
              if (dragAxis.current === null && Math.hypot(dx, dy) > 8) {
                dragAxis.current = Math.abs(dx) > Math.abs(dy) ? 'x' : 'y'
              }
              if (dragAxis.current === 'y') {
                if (!pinched.current && !browserZoomed()) { setPanning(true); setDragY(dy); ySamples.current.push({ t: Date.now(), p: dy }) }
                return
              }
              if (dragAxis.current !== 'x') return
              setPanning(true)
              // Past the first or the last photo there is nowhere to page, so the photo gives under the finger (rubber
              // band) instead of tracking it 1:1 as if it would page — and release eases it home as before.
              setDragX(rubberBand(dx, idx === last ? 0 : -Infinity, idx === 0 ? 0 : Infinity))
            }}
            /**
             * ⛔ `touchcancel` MUST RESET THE GESTURE, and only `touchend` did. The OS takes a touch
             * away routinely — an incoming call, an edge swipe, the scroller claiming the gesture —
             * and when it did, `panning` stayed true forever: the zoom transition was permanently
             * disabled for the rest of the session and `panStart` held a stale origin, so the next
             * pan jumped. Both reviewers found it; the fix is the same handler.
             */
            onTouchCancel={() => {
              startX.current = null
              startY.current = null
              panStart.current = null
              dragAxis.current = null
              if (zoom) setZoom((z) => (z ? clampPan(z.tx, z.ty) : z))
              setPanning(false)
              setDragX(0)
              setDragY(0)
            }}
            onTouchEnd={(e) => {
              // Set by the swipe branch below; decides whether the offset animates back or snaps.
              let committed = false
              const t = e.changedTouches[0]
              // Double-tap (two taps <300ms, <30px apart) toggles zoom.
              const prev = lastTap.current
              const now = Date.now()
              const moved = startX.current != null && Math.abs(t.clientX - startX.current) > 10
              if (!moved && prev && now - prev.t < 300 && Math.hypot(t.clientX - prev.x, t.clientY - prev.y) < 30) {
                lastTap.current = null
                toggleZoom(t.clientX, t.clientY)
                startX.current = null
                startY.current = null
                panStart.current = null
                /**
                 * ⚠️ THIS EARLY RETURN SKIPS THE CLEANUP AT THE BOTTOM, so it has to do its own —
                 * and it did not, which stranded a drag. Double-tapping after any horizontal
                 * movement left `dragX` at its last offset and `panning` true, i.e. a photo
                 * permanently displaced with its transition disabled. A reviewer found it.
                 */
                dragAxis.current = null
                setPanning(false)
                setDragX(0)
                return
              }
              lastTap.current = moved ? null : { t: now, x: t.clientX, y: t.clientY }
              // Swipe navigation — only while fit-to-screen (zoomed swipes pan instead).
              /**
               * ⛔ THE RELEASE MUST OBEY THE SAME AXIS LOCK THE DRAG DID, and it did not — all three
               * reviewers found the same hole. `onTouchMove` could classify a gesture as vertical
               * (or hand it to a pinch) and show no movement at all, then this branch paged anyway
               * on `|dx| > 40`, so a mostly-vertical drag flipped the photo while the photo itself
               * had never moved. The visual promise and the action have to agree.
               * ⚠️ `null` STILL PAGES, deliberately: a fast flick can end before any touchmove
               * crosses the 8px classification threshold, and that flick is exactly the gesture the
               * velocity rule below exists to serve. Only an explicit 'y' is refused.
               */
              let dismissed = false
              /** Where the dismissed photo is thrown, and where a committed swipe's NEW photo starts (Emil audit, tier 3). */
              let thrown = 0
              let slideFrom = 0
              if (!zoom && dragAxis.current === 'y' && !pinched.current && !browserZoomed() && startY.current != null) {
                const dy = t.clientY - startY.current
                const v = releaseVelocity(ySamples.current, Date.now())
                // Signed: the release must be moving AWAY from the start, the way the photo already went.
                const flick = Math.abs(dy) >= SWIPE_FLICK_MIN_PX && Math.sign(v) === Math.sign(dy) && Math.abs(v) > SWIPE_FLICK_VELOCITY
                if (Math.abs(dy) > 120 || flick) { dismissed = true; thrown = Math.sign(dy) * window.innerHeight; closeLightbox() }
              }
              // A dismissal THROWS the photo on the way the finger sent it — it eases off under the transition while the
              // lightbox fades, instead of stopping where it was let go. Anything else settles back.
              setDragY(dismissed ? thrown : 0)
              if (!zoom && startX.current != null && dragAxis.current !== 'y') {
                const dx = t.clientX - startX.current
                /**
                 * ⚠️ DISTANCE **OR** VELOCITY. Judging on distance alone made a fast flick behave
                 * exactly like a slow 41px drag: both had to cross 40px or nothing happened, so a
                 * quick decisive gesture — the one people actually make on a photo — did nothing.
                 * Apple's rule is that motion inherits the velocity of the gesture that caused it.
                 * 0.4 px/ms is a deliberate flick and nothing else; a scroll-adjacent graze is
                 * slower than that.
                 */
                const dy = startY.current == null ? 0 : t.clientY - startY.current
                const ms = Math.max(1, Date.now() - startT.current)
                /**
                 * ⚠️ AXIS-LOCKED, AND A REAL FLOOR. Velocity alone let a TAP whose finger rolls a
                 * few pixels in ~30ms page the photo — and on the second tap of a double-tap that
                 * zoomed into the wrong image. A fast vertical gesture with sideways drift did it
                 * too. So a flick must be predominantly horizontal and travel far enough to be a
                 * deliberate swipe rather than a wobble.
                 */
                const flick = Math.abs(dx) > 20 && Math.abs(dx) > Math.abs(dy) && Math.abs(dx) / ms > 0.4
                /**
                 * ⚠️ `committed` MEANS THE PHOTO ACTUALLY CHANGED, not that a swipe was intended.
                 * `goTo` CLAMPS, so a swipe past the last photo is a no-op — recording it as a
                 * commit would suppress the snap-back transition and the photo would jump home
                 * from its drag offset instead of easing. A reviewer caught the distinction.
                 */
                /**
                 * ⚠️ AN UNCLASSIFIED GESTURE MUST PROVE ITSELF HORIZONTAL HERE. `dragAxis` is null
                 * when the touch ended before any move crossed the 8px threshold — the fast-flick
                 * case — and the distance rule alone (`|dx| > 40`) would then page on a quick
                 * mostly-VERTICAL swipe that happened to drift 40px sideways. The velocity rule
                 * already demands `|dx| > |dy|`; this makes the distance rule demand it too,
                 * but only when the lock has nothing to say. A reviewer found the bypass.
                 */
                const axisOk = dragAxis.current === 'x' || Math.abs(dx) > Math.abs(dy)
                const target = idx + (dx < 0 ? 1 : -1)
                if (axisOk && (Math.abs(dx) > 40 || flick) && target >= 0 && target <= last) {
                  goTo(target)
                  committed = true
                  // The new photo starts beside the old one, on the side the finger came from.
                  slideFrom = dx + (dx < 0 ? 1 : -1) * (frameRef.current?.getBoundingClientRect().width || window.innerWidth)
                }
              }
              startX.current = null
              startY.current = null
              panStart.current = null
              dragAxis.current = null
              /**
               * ⛔ A COMMITTED SWIPE SNAPS; ONLY A CANCELLED ONE ANIMATES. The first version let the
               * transition run in both cases, and three reviewers pointed out the same consequence:
               * ONE div holds ONE photo, so on commit `idx` and `dragX` change together and the NEW
               * photo animates from the OLD photo's offset — after a left swipe it slid in from the
               * LEFT, the opposite of the direction the finger went. A backwards animation is worse
               * than none.
               * ✅ So a commit keeps `panning` true across the swap (transition suppressed, the new
               * photo simply appears centred) and a cancel clears it (the photo eases back under the
               * transition, which is the motion that IS correct). `panning` is released on the next
               * frame either way, so the layer is never left permanently un-transitioned.
               * ⚠️ A TRUE CAROUSEL — neighbours pre-rendered in a track, sliding in from the correct
               * side — is the better answer and is deliberately not built here. It restructures the
               * image rendering this file has accumulated several fixes around; this change is
               * scoped to the finding, which is that 200px of drag moved the photo 0px.
               */
              // A zoomed pan released past its bound settles back under the transition (panning clears just below).
              if (zoom) setZoom((z) => (z ? clampPan(z.tx, z.ty) : z))
              if (!committed) setPanning(false)
              /**
               * ✅ THE NEW PHOTO NOW SLIDES IN FROM THE CORRECT SIDE (Emil audit, tier 3) — the snap above was the safe
               * half. It is placed beside where the old one was let go, with the transition still suppressed, and
               * released to the centre two frames later (one frame can coalesce with the placement, and the slide would
               * then start from the wrong offset). Not under reduced motion: with no transition the placement would
               * only flash.
               */
              const slide = committed && slideFrom !== 0 && !prefersReducedMotion()
              // Placed with the transition OFF, also for a fast flick that ended before the axis lock set `panning` —
              // or the placement itself would animate, a wobble outward before the slide back (review).
              if (slide) setPanning(true)
              setDragX(slide ? slideFrom : 0)
              if (committed) {
                const run = () => { setPanning(false); if (slide) setDragX(0) }
                const frame = requestAnimationFrame(() => {
                  if (settle.current) settle.current.frame = requestAnimationFrame(() => { settle.current = null; run() })
                })
                settle.current = { frame, run }
              }
            }}
          >
            <div
              className={cn('relative h-full w-full motion-reduce:transition-none', !panning && 'transition-transform duration-200', zoom && 'cursor-zoom-out')}
              style={zoom
                ? { transform: `translate(${zoom.tx}px, ${zoom.ty}px) scale(${ZOOM})` }
                // ⚠️ `undefined` WHEN AT REST, not `translateX(0px)` — an always-present transform
                // would put this element on its own compositor layer for the whole session, and the
                // zoom branch above already owns that cost only while it is needed.
                : dragX !== 0 || dragY !== 0
                  ? { transform: `translate(${dragX}px, ${dragY}px)`, opacity: 1 - Math.min(0.6, Math.abs(dragY) / 500) }
                  : undefined}
            >
              <Image src={images[idx]} alt={photoAlt(idx + 1, images.length)} fill sizes="(max-width: 639px) 100vw, 92vw" quality={60} /* ⛔ MATCHES THE HERO'S TIER ON PURPOSE. 70 here looks like the right
                      call — the user has deliberately zoomed to inspect condition — but a different q is a guaranteed
                      cache MISS and a fresh sharp encode at the exact moment they are waiting. ⚠️ It only shares the
                      hero's actual variant where the two resolve to the SAME width rung: the hero is
                      `(max-width:1024px) 100vw, 60vw` against `(max-width: 639px) 100vw, 92vw` here (the photo runs edge to
                      edge on a phone since 2026-11-09), so they are the same 100vw on phones and diverge on desktop (a
                      reviewer's correction — the first version of this note claimed they always match).
                      Matching the tier costs nothing either way and removes one of the two encodes wherever they do. */ unoptimized={isMockImageUrl(images[idx]) || undefined} className="object-contain" onError={() => setLightboxFailed((prev) => new Set(prev).add(images[idx]))} />
              {/* Max-quality detail layer: on an explicit zoom (double-tap/-click) load the
                  ≤1600px stored master via `unoptimized` (the raw stored WebP, higher-res than
                  the ≤1080 fit variant that CSS-scale(2.5) would just upscale into blur). It
                  overlays the optimized image (which stays underneath, so there's never a blank
                  frame while the sharper bytes arrive). Only fetched when the buyer actually
                  zooms — the fit view stays lean. onError hides it so a failed fetch can't paint
                  a broken glyph over the good base. */}
              {zoom && (
                <Image
                  src={images[idx]}
                  alt=""
                  fill
                  unoptimized
                  aria-hidden
                  className="object-contain"
                  onError={(e) => { e.currentTarget.style.display = 'none' }}
                />
              )}
              {!lightboxFailed.has(images[idx]) && <ImageMark src={images[idx]} fit="contain" />}
              <span className="img-watermark" aria-hidden />
            </div>
          </div>

          {idx > 0 && !zoom && (
            <IconButton
              size="lg"
              variant="overlay"
              onClick={(e) => { e.stopPropagation(); goTo(idx - 1) }}
              aria-label={tr('Previous', 'Trước')}
              // No drop-shadow filter since 2026-11-14: an ink chevron on the white plate, whose own shadow is the edge.
              className="press absolute left-4 top-1/2 h-11 w-11 -translate-y-1/2"
            >
              {/* Floating-chevron tier (§2): bare chevrons over content, same as back-to-top. */}
              <ChevronLeft className="h-6 w-6" strokeWidth={STROKE_FLOAT} />
            </IconButton>
          )}
          {idx < last && !zoom && (
            <IconButton
              size="lg"
              variant="overlay"
              onClick={(e) => { e.stopPropagation(); goTo(idx + 1) }}
              aria-label={tr('Next', 'Sau')}
              className="press absolute right-4 top-1/2 h-11 w-11 -translate-y-1/2"
            >
              <ChevronRight className="h-6 w-6" strokeWidth={STROKE_FLOAT} />
            </IconButton>
          )}

          {/* Thumbnail strip — "look through" the whole set without leaving the lightbox (Shopee
              desktop quick-view pattern). Replaces the bare n/N counter: the highlighted thumb IS
              the position. Hidden while zoomed so it never fights the pan gesture; stops click
              propagation so tapping a thumb navigates instead of closing. Scrolls + centers when the
              set overflows. */}
          {images.length > 1 && !zoom && (
            <div
              // Safe-area term mirrors the Close button's top inset above: the lightbox is a
              // fullscreen edge-to-edge overlay on the native WebView, so a bare bottom-4 drops
              // the 48px thumb rail into the ~34px home-indicator band (crowding the pill + fighting
              // the OS home-swipe). Reserve env(safe-area-inset-bottom); 0 on web.
              className="absolute inset-x-0 bottom-[calc(env(safe-area-inset-bottom)+1rem)] flex justify-center px-4"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="scrollbar-none flex max-w-full gap-2 overflow-x-auto rounded-2xl bg-black/40 p-2 material backdrop-blur-sm">
                {images.map((img, i) => (
                  <Button
                    key={i}
                    variant="bare"
                    size="none"
                    onClick={(e) => { e.stopPropagation(); goTo(i) }}
                    aria-label={tr('Photo {n} of {total}', 'Ảnh {n}/{total}').replace('{n}', String(i + 1)).replace('{total}', String(images.length))}
                    aria-current={i === idx ? 'true' : undefined}
                    className={cn(
                      'relative h-12 w-12 shrink-0 overflow-hidden rounded-lg transition-opacity duration-150 cursor-pointer active:scale-100',
                      i === idx ? 'ring-2 ring-white' : 'opacity-60 hover:opacity-100',
                    )}
                  >
                    <Image src={img} alt="" fill sizes="48px" quality={60} unoptimized={isMockImageUrl(img) || undefined} className="object-cover" />
                  </Button>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </>
  )
}
