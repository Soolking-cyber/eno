import type { CSSProperties } from 'react'
import { Render } from './renders'

// The two desktop renders share a 2400 × 1050 transparent canvas. Bounds are in
// quarter-size source pixels, with room around each silhouette for antialiasing.
type ObjectFrame = {
  item: string
  layer: 'hero-front' | 'hero-back'
  crop: [left: number, top: number, width: number, height: number]
}
const OBJECTS: ObjectFrame[] = [
  { item: 'hat', layer: 'hero-front', crop: [28, 60, 83, 53] },
  { item: 'lantern', layer: 'hero-front', crop: [514, 34, 39, 81] },
  { item: 'parcel', layer: 'hero-back', crop: [18, 133, 44, 36] },
  { item: 'phone', layer: 'hero-back', crop: [533, 129, 54, 66] },
  { item: 'laptop', layer: 'hero-front', crop: [69, 150, 98, 84] },
  { item: 'coffee', layer: 'hero-front', crop: [206, 180, 41, 55] },
  { item: 'phin', layer: 'hero-front', crop: [281, 182, 40, 58] },
  { item: 'stool', layer: 'hero-front', crop: [367, 195, 38, 40] },
  { item: 'helmet', layer: 'hero-front', crop: [451, 188, 54, 42] },
]

export function HeroScene() {
  return (
    <div className="ucp-hero-scene" aria-hidden>
      <div className="ucp-hero-objects">
        {OBJECTS.map(({ item, layer, crop: [x, y, w, h] }) => (
          <div key={item} data-item={item} className="ucp-object ucp-loop" style={{
            aspectRatio: `${w} / ${h}`,
            '--sheet-width': `${600 / w * 100}%`,
            '--sheet-left': `${-x / w * 100}%`,
            '--sheet-top': `${-y / h * 100}%`,
          } as CSSProperties}>
            {/* Phones show these same cut-outs behind the copy (ucp.css), so no screen size skips them. The layers are mostly
                transparent: both 2400 px WebPs come to ~70 KB. */}
            <Render name={layer} className="ucp-object-sheet" cssWidth="(max-width: 39.99rem) 300vw, 150vw" priority />
          </div>
        ))}
      </div>
    </div>
  )
}
