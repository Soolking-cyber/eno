'use client'

import { Fragment, type ReactNode } from 'react'
import { Bilingual } from './bilingual'
import { CountValue } from './rating-value'
import { HOME_FACT_LABELS as L, HOME_FACT_SEP, type HomeFacts } from '@/lib/home-facts'

/**
 * ⛔ THE WIDE RENTAL CARD'S FACTS LINE (owner-approved 2026-12-20, hub question 43 — src/lib/home-facts.ts has the rule): the
 * home's stored facts in the listing page's words and order — "2 bedrooms · 2 bathrooms · 70 m²", "Studio · 1 bathroom · 35 m²",
 * "1 bedroom · 20 m²" — the bedroom and bathroom templates through <Bilingual> (the nine machine-translated languages translate
 * the template, never one instance of it), the area grouped in the viewer's format (<CountValue>, as Details prints it).
 * Server-rendered with the card: nothing is fetched or measured in the browser. listing-card.tsx draws it in the title line's
 * place and says why.
 */
export function HomeFactsLine({ facts, className }: { facts: HomeFacts; className?: string }) {
  const parts: { key: string; node: ReactNode }[] = []
  if (facts.beds) {
    parts.push({ key: 'beds', node: facts.beds === '0'
      ? <Bilingual en={L.studio.label} vi={L.studio.labelVi} />
      : facts.beds === '1'
        ? <Bilingual en={L.bedroomOne.label} vi={L.bedroomOne.labelVi} />
        : <Bilingual en={L.bedroomsN.label} vi={L.bedroomsN.labelVi} values={{ n: facts.beds }} /> })
  }
  if (facts.baths) {
    parts.push({ key: 'baths', node: facts.baths === '1'
      ? <Bilingual en={L.bathroomOne.label} vi={L.bathroomOne.labelVi} />
      : <Bilingual en={L.bathroomsN.label} vi={L.bathroomsN.labelVi} values={{ n: facts.baths }} /> })
  }
  if (facts.area != null) parts.push({ key: 'area', node: <><CountValue value={facts.area} /> m²</> })
  return (
    <p data-home-facts="" className={className}>
      {parts.map((p, i) => <Fragment key={p.key}>{p.node}{i < parts.length - 1 ? HOME_FACT_SEP : null}</Fragment>)}
    </p>
  )
}
