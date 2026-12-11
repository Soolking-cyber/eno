import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { IS_SERVICES } from '@/lib/edition'
import { guideCardParams, guideCardText, parseGuideCard } from '@/lib/guide-cards'
import { drawShareCard } from '@/app/og/share-card-draw'
import { fontMetrics, woff2ToSfnt, type FontMetrics } from '@/lib/sfnt'

/**
 * /og/guide/<slug>/<w>x<h>.png: the hand-written guides' cards, the Article JSON-LD `image` of each (src/lib/guide-cards.ts says what
 * each says and why). Drawn as the Teach in Vietnam cards are (src/app/og/share-card-draw.tsx), and built the same way: static, every
 * card at build and any other path a 404 without running; the face read by a literal path the build traces (next.config.ts names it
 * for this route too); a failed read not kept. ⛔ MARKETPLACE ONLY: eno.forum renders none and answers 404.
 */
export const dynamic = 'force-static'
export const dynamicParams = false

export function generateStaticParams() {
  return IS_SERVICES ? [] : guideCardParams()
}

let face: Promise<{ data: Buffer; metrics: FontMetrics }> | undefined
function brandFace() {
  face ??= readFile(join(process.cwd(), 'src', 'fonts', 'open-runde-bold.woff2'))
    .then((woff2) => {
      const data = woff2ToSfnt(woff2)
      return { data, metrics: fontMetrics(data) }
    })
    .catch((e: unknown) => {
      face = undefined
      throw e
    })
  return face
}

export async function GET(_req: Request, { params }: { params: Promise<{ card: string[] }> }) {
  if (IS_SERVICES) return new Response('Not found', { status: 404 })
  const card = parseGuideCard((await params).card)
  const text = card && guideCardText(card.slug)
  if (!card || !text) return new Response('Not found', { status: 404 })
  const { data, metrics } = await brandFace()
  return drawShareCard(text, card.shape, data, metrics)
}
