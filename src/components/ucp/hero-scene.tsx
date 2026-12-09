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
const PHONE_ONLY = '(max-width: 39.99rem)'
const NOT_PHONE = '(min-width: 40rem)'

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
            <Render name={layer} className="ucp-object-sheet" cssWidth="150vw" priority skip={PHONE_ONLY} />
          </div>
        ))}
      </div>
      <Render name="hero-phone" className="ucp-hero-mobile ucp-loop" cssWidth="100vw" priority skip={NOT_PHONE} />
    </div>
  )
}
