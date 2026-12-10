import type { CSSProperties } from 'react'
import { Photo, Render, type PhotoName } from './renders'

const PHONE = '(max-width: 39.99rem)'

const PRODUCTS: { name: PhotoName; sizes: string; desktopOnly?: boolean }[] = [
  { name: 'hat', sizes: '(max-width: 39.99rem) min(25vw, 112px), 16vw' },
  { name: 'lantern', sizes: '(max-width: 39.99rem) min(8vw, 38.4px), 6.6vw' },
  { name: 'parcel', sizes: '8.2vw', desktopOnly: true },
  { name: 'coffee', sizes: '9vw', desktopOnly: true },
  { name: 'phin', sizes: '(max-width: 39.99rem) min(15vw, 72px), 8.8vw' },
  { name: 'stool', sizes: '8.4vw', desktopOnly: true },
  { name: 'helmet', sizes: '(max-width: 39.99rem) min(24vw, 120px), 15vw' },
]

// Keep the original quarter-scale crop coordinates for the two real eno.vn screens.
const DEVICES = [
  { item: 'phone', layer: 'hero-back', crop: [533, 129, 54, 66] },
  { item: 'laptop', layer: 'hero-front', crop: [69, 150, 98, 84] },
] as const

export function HeroScene() {
  return (
    <div className="ucp-hero-scene" aria-hidden>
      <div className="ucp-hero-objects">
        {PRODUCTS.map(({ name, sizes, desktopOnly }) => (
          <div key={name} data-item={name} className="ucp-object ucp-loop">
            <Photo name={name} cssWidth={sizes} priority skip={desktopOnly ? PHONE : undefined} />
          </div>
        ))}
        {DEVICES.map(({ item, layer, crop: [x, y, w, h] }) => (
          <div key={item} data-item={item} className="ucp-object ucp-loop" style={{
            aspectRatio: `${w} / ${h}`,
            '--sheet-width': `${600 / w * 100}%`,
            '--sheet-left': `${-x / w * 100}%`,
            '--sheet-top': `${-y / h * 100}%`,
          } as CSSProperties}>
            <Render name={layer} className="ucp-object-sheet" cssWidth="(max-width: 39.99rem) min(209vw, 980px), 150vw" skip={item === 'phone' ? PHONE : undefined} priority />
          </div>
        ))}
      </div>
    </div>
  )
}
