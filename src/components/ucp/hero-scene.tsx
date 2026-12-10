import type { CSSProperties } from 'react'
import { Photo, Render, type PhotoName } from './renders'

const PRODUCTS: { name: PhotoName; sizes: string }[] = [
  { name: 'hat', sizes: '(max-width: 39.99rem) 30vw, 16vw' },
  { name: 'lantern', sizes: '(max-width: 39.99rem) 9.5vw, 6.6vw' },
  { name: 'parcel', sizes: '(max-width: 39.99rem) 14vw, 8.2vw' },
  { name: 'coffee', sizes: '(max-width: 39.99rem) 15vw, 9vw' },
  { name: 'phin', sizes: '(max-width: 39.99rem) 14vw, 8.8vw' },
  { name: 'stool', sizes: '8.4vw' },
  { name: 'helmet', sizes: '(max-width: 39.99rem) 27vw, 15vw' },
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
        {PRODUCTS.map(({ name, sizes }) => (
          <div key={name} data-item={name} className="ucp-object ucp-loop">
            <Photo name={name} cssWidth={sizes} priority skip={name === 'stool' ? '(max-width: 39.99rem)' : undefined} />
          </div>
        ))}
        {DEVICES.map(({ item, layer, crop: [x, y, w, h] }) => (
          <div key={item} data-item={item} className="ucp-object ucp-loop" style={{
            aspectRatio: `${w} / ${h}`,
            '--sheet-width': `${600 / w * 100}%`,
            '--sheet-left': `${-x / w * 100}%`,
            '--sheet-top': `${-y / h * 100}%`,
          } as CSSProperties}>
            <Render name={layer} className="ucp-object-sheet" cssWidth="(max-width: 39.99rem) 300vw, 150vw" priority />
          </div>
        ))}
      </div>
    </div>
  )
}
