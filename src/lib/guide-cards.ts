import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { MARKETPLACE_GUIDES } from '@/lib/expat-guides'
import { PHONE_GUIDES } from '@/lib/phone-guides'
import { TEACH_CARD_ARTICLE, type TeachCardShape, type TeachCardText } from '@/lib/teach-guides/share-cards'

/**
 * THE HAND-WRITTEN GUIDES' CARDS (owner, 2026-12-11: the Library's Google check found their Article markup with no `image`, which
 * Google's Article guidance recommends — developers.google.com/search/docs/appearance/structured-data/article). The phone guides
 * (src/lib/phone-guides.ts) and the marketplace guides (src/lib/expat-guides.ts) had no picture of their own, and SeoArticle never
 * borrows the site's card. So each gets what the Teach in Vietnam guides got for the same reason (src/lib/teach-guides/share-cards.ts):
 * a typographic brand card with the guide's own name, drawn the same way (src/app/og/share-card-draw.tsx).
 *
 * - THE NAME IS THE REGISTRY'S `label`: the guide's short name, the link text its siblings already give it, in its own language.
 *   Never cut: a name that would not fit fails guide-cards.test.ts.
 * - THE SERIES LINE is the guides library's own name in the guide's language, as the /guides and /huong-dan hubs title it.
 * - ONLY THE ARTICLE SHAPES (16x9, 4x3, 1x1): this is the Article JSON-LD `image`. Their link preview (og:image) is unchanged.
 * - /og/guide/<slug>/<w>x<h>.png, outside `[lang]` (a picture has no language), rendered by src/app/og/guide/[...card]/route.tsx.
 * - ⛔ MARKETPLACE ONLY: eno.forum hands no card and its route answers 404.
 */
export const GUIDE_CARD_BASE = '/og/guide'
const SERIES = { en: 'Guides', vi: 'Hướng dẫn' } as const

/** Every guide with a card: its name and language. The two marketplace guides written before `lang` existed are English. */
const GUIDES: ReadonlyMap<string, { label: string; lang: 'en' | 'vi' }> = new Map(
  [...PHONE_GUIDES, ...MARKETPLACE_GUIDES].map((g) => [g.slug, { label: g.label, lang: g.lang ?? 'en' }] as const),
)

/** The slugs that have a card. */
export const GUIDE_CARD_SLUGS: readonly string[] = [...GUIDES.keys()]

export function guideCardPath(slug: string, shape: TeachCardShape): string {
  return `${GUIDE_CARD_BASE}/${slug}/${shape.name}.png`
}

/** What a card says: null for a slug no registry knows. */
export function guideCardText(slug: string): TeachCardText | null {
  const g = GUIDES.get(slug)
  return g ? { series: SERIES[g.lang], title: g.label, mark: SITE_NAME } : null
}

/** The Article JSON-LD `image` a guide hands SeoArticle: its card in Google's three shapes. None on eno.forum, none for an unknown slug. */
export function guideCardPaths(slug: string): string[] {
  if (IS_SERVICES || !GUIDES.has(slug)) return []
  return TEACH_CARD_ARTICLE.map((shape) => guideCardPath(slug, shape))
}

/** Every card the route renders at build, as its `[...card]` segments. */
export function guideCardParams(): { card: string[] }[] {
  return GUIDE_CARD_SLUGS.flatMap((slug) => TEACH_CARD_ARTICLE.map((shape) => ({ card: [slug, `${shape.name}.png`] })))
}

/** The route's segments back to a card: null (a 404) for anything `guideCardParams` does not list. */
export function parseGuideCard(card: readonly string[]): { slug: string; shape: TeachCardShape } | null {
  if (card.length !== 2 || !GUIDES.has(card[0])) return null
  const shape = TEACH_CARD_ARTICLE.find((s) => card[1] === `${s.name}.png`)
  return shape ? { slug: card[0], shape } : null
}
