import manifest from '../../../public/ucp/3d/manifest.json'

/**
 * The page's 3D pictures: rendered once, offline (scripts/ucp/render-3d.mjs), shipped as AVIF + WebP at two widths. The
 * manifest carries each picture's trimmed size, so every <img> reserves its box (no layout shift) — the page never loads
 * a 3D library.
 */
export type RenderName = keyof typeof manifest
type Entry = { w: number; h: number; widths: number[] }

/**
 * A decorative render (alt=""): the words around it carry the meaning. `cssWidth` is the displayed width in CSS px.
 * ⚠️ ALWAYS LAZY: the hero's sets hide by breakpoint, and an eager <img> inside display:none still downloads (8 desktop
 * pictures on every phone). A lazy one in view loads at layout; none is the LCP (the heading is).
 */
export function Render({ name, cssWidth, className }: { name: RenderName; cssWidth: string; className?: string }) {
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
        loading="lazy"
        decoding="async"
        className="block h-auto w-full select-none"
      />
    </picture>
  )
}

export const renderSize = (name: RenderName) => manifest[name] as Entry
