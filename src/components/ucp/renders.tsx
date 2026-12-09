import manifest from '../../../public/ucp/3d/manifest.json'

/**
 * The page's 3D pictures: modelled and rendered once, offline, in Blender (scripts/ucp/blender/, run by
 * scripts/ucp/blender-render.mjs), shipped as AVIF + WebP at the widths the manifest lists. The manifest carries each picture's
 * size, so every <img> reserves its box (no layout shift) — the page never loads a 3D library.
 */
export type RenderName = keyof typeof manifest
type Entry = { w: number; h: number; widths: number[] }

// A 1×1 transparent GIF: the source a hidden picture resolves to.
const BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'

const set = (name: string, m: Entry, ext: string) => m.widths.map((w) => `/ucp/3d/${name}-${w}.${ext} ${Math.min(w, m.w)}w`).join(', ')

/**
 * A decorative render (alt=""): the words around it carry the meaning. `cssWidth` is the `sizes` value (a CSS width, or media
 * conditions). `fit` contains the picture in its box instead of filling the width.
 * ⚠️ LAZY UNLESS `priority`: an eager <img> inside display:none still downloads. The hero's pictures are eager and each is
 * hidden at one screen size, so `skip` names the media query where it is hidden: there the browser picks a 1×1 blank instead of
 * fetching a picture it never shows (the desktop layers on a phone, the phone picture on a desktop).
 */
export function Render({ name, cssWidth, className, imgClassName, priority = false, fit = false, skip }: { name: RenderName; cssWidth: string; className?: string; imgClassName?: string; priority?: boolean; fit?: boolean; skip?: string }) {
  const m = manifest[name] as Entry
  return (
    <picture className={className}>
      {skip ? <source media={skip} srcSet={BLANK} /> : null}
      <source type="image/avif" srcSet={set(name, m, 'avif')} sizes={cssWidth} />
      <img
        src={`/ucp/3d/${name}-${m.widths[0]}.webp`}
        srcSet={set(name, m, 'webp')}
        sizes={cssWidth}
        width={m.w}
        height={m.h}
        alt=""
        draggable={false}
        loading={priority ? 'eager' : 'lazy'}
        decoding="async"
        className={imgClassName ?? (fit ? 'block size-full object-contain select-none' : 'block h-auto w-full select-none')}
      />
    </picture>
  )
}

export const renderSize = (name: RenderName) => manifest[name] as Entry
export const hasRender = (name: string): name is RenderName => name in manifest
