import manifest from '../../../public/ucp/3d/manifest.json'

/**
 * The page's 3D pictures: path traced once, offline (scripts/ucp/render-pt.mjs), shipped as AVIF + WebP at two widths. The
 * manifest carries each picture's trimmed size, so every <img> reserves its box (no layout shift) — the page never loads
 * a 3D library.
 */
export type RenderName = keyof typeof manifest
type Entry = { w: number; h: number; widths: number[] }

/**
 * A decorative render (alt=""): the words around it carry the meaning. `cssWidth` is the `sizes` value (a CSS width, or media
 * conditions). `fit` contains the picture in its box (a thumbnail) instead of filling the width.
 * ⚠️ LAZY UNLESS `priority`: an eager <img> inside display:none still downloads, so only the hero's picture, which shows at
 * every width, is eager. Not fetchPriority high: on a phone it sits under the form, and the heading is the LCP there.
 */
export function Render({ name, cssWidth, className, priority = false, fit = false }: { name: RenderName; cssWidth: string; className?: string; priority?: boolean; fit?: boolean }) {
  const m = manifest[name] as Entry
  const [small, large] = m.widths
  const src = (w: number, ext: string) => `/ucp/3d/${name}-${w}.${ext}`
  return (
    <picture className={className}>
      <source type="image/avif" srcSet={`${src(small, 'avif')} ${Math.min(small, m.w)}w, ${src(large, 'avif')} ${Math.min(large, m.w)}w`} sizes={cssWidth} />
      <img
        src={src(small, 'webp')}
        srcSet={`${src(small, 'webp')} ${Math.min(small, m.w)}w, ${src(large, 'webp')} ${Math.min(large, m.w)}w`}
        sizes={cssWidth}
        width={m.w}
        height={m.h}
        alt=""
        draggable={false}
        loading={priority ? 'eager' : 'lazy'}
        decoding="async"
        className={fit ? 'block size-full object-contain select-none' : 'block h-auto w-full select-none'}
      />
    </picture>
  )
}

export const renderSize = (name: RenderName) => manifest[name] as Entry
