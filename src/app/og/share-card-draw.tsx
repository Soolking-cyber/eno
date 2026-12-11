import { ImageResponse } from 'next/og'
import type { FontMetrics } from '@/lib/sfnt'
import {
  fitTitle,
  TEACH_CARD_COLORS as C,
  TEACH_CARD_SERIES_TRACKING,
  TEACH_CARD_TITLE_LEADING,
  TEACH_CARD_TITLE_TRACKING,
  type TeachCardShape,
  type TeachCardText,
} from '@/lib/teach-guides/share-cards'

/**
 * ONE DRAWING FOR EVERY TYPOGRAPHIC SHARE CARD: the Teach in Vietnam cards (src/app/og/teach-in-vietnam/[...card]/route.tsx)
 * and the hand-written guides' (src/app/og/guide/[...card]/route.tsx, src/lib/guide-cards.ts) — moved here unchanged from the
 * teach route on 2026-12-11 so both draw the same card. Each route reads the face itself, by its own literal path: the build's
 * file trace follows that read into the standalone bundle (share-cards.test.ts pins it per route).
 */
export const SHARE_CARD_CACHE_CONTROL = 'public, max-age=3600, s-maxage=2592000, stale-while-revalidate=86400'

export function drawShareCard(text: TeachCardText, shape: TeachCardShape, data: Buffer, metrics: FontMetrics): ImageResponse {
  const title = fitTitle(text.title, shape, metrics)
  return new ImageResponse(
    (
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          width: '100%',
          height: '100%',
          padding: `${shape.pad.top}px ${shape.pad.x}px ${shape.pad.bottom}px`,
          backgroundColor: C.brand,
          backgroundImage: `linear-gradient(150deg, ${C.brand} 45%, ${C.brandDark} 135%)`,
          color: C.ink,
          fontFamily: 'Open Runde',
          fontWeight: 700,
        }}
      >
        {/* The series line over the title, as the eyebrow sits over a guide's H1 — the pair centred in the room above the
            wordmark, so a one-line name and a five-line one sit the same way, and a centre crop keeps the title. */}
        <div style={{ display: 'flex', flexDirection: 'column', flexGrow: 1, justifyContent: 'center', paddingBottom: shape.gap }}>
          <div
            style={{
              display: 'flex',
              fontSize: shape.series,
              lineHeight: 1,
              letterSpacing: `${TEACH_CARD_SERIES_TRACKING}em`,
              textTransform: 'uppercase',
              color: C.brand100,
            }}
          >
            {text.series}
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', marginTop: shape.gap }}>
            {title.lines.map((line, i) => (
              <div
                key={i}
                style={{
                  display: 'flex',
                  fontSize: title.size,
                  lineHeight: TEACH_CARD_TITLE_LEADING,
                  letterSpacing: `${TEACH_CARD_TITLE_TRACKING}em`,
                }}
              >
                {line}
              </div>
            ))}
          </div>
        </div>
        <div style={{ display: 'flex', fontSize: shape.mark, lineHeight: 1 }}>{text.mark}</div>
      </div>
    ),
    {
      width: shape.width,
      height: shape.height,
      fonts: [{ name: 'Open Runde', data, weight: 700, style: 'normal' }],
      headers: { 'Cache-Control': SHARE_CARD_CACHE_CONTROL },
    },
  )
}
