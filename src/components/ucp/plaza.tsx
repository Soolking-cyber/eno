'use client'

import { useRef, useState } from 'react'
import { usePicker, StableText } from './picker'
import { useLanguage } from '@/context/language-context'
import { MessageCircle } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import geometry from '../../../public/ucp/3d/plaza.json'
import { PlazaGround, type Ripple } from './plaza-ground'
import { asksOf } from './asks'
import { Render, type RenderName } from './renders'

/**
 * "How it works": siml's isometric plaza, in Vietnam — eight aisles around eno's shophouse, each a Blender tile rendered alone
 * from ONE orthographic camera (scripts/ucp/blender/), so tiles stack on a grid read from plaza.json. Picking an aisle (its tab,
 * or a tap on its tile) lifts the tile onto a lit slab and shows the question it stands for. The visible picker can also advance to the next example.
 */
// plaza.json (written by scripts/ucp/blender-render.mjs): tile (i, j)'s centre sits at tileCenter + i*stepI + j*stepJ, in px of
// the canvas every tile shares; +i runs right-and-down on screen, +j right-and-up, so a larger i - j is nearer the viewer.
type Geo = { canvas: [number, number]; stepI: [number, number]; stepJ: [number, number]; tileCenter: [number, number] }
const G = geometry as unknown as Geo

// Grid places: the shophouse in the middle, the aisles around it (the layout scripts/ucp/blender composited and checked).
const PLACES: Record<string, [number, number]> = {
  'pz-teach': [-1, -1], 'pz-cafe': [-1, 0], 'pz-van': [-1, 1],
  'pz-phone': [0, -1], 'pz-shop': [0, 0], 'pz-lantern': [0, 1],
  'pz-rent': [1, -1], 'pz-moto': [1, 0], 'pz-home': [1, 1],
}

// Each tile's box as percentages of the plaza's own box, computed once from the geometry.
const BOXES = (() => {
  const [w, h] = G.canvas
  const at = ([i, j]: [number, number]) => [i * G.stepI[0] + j * G.stepJ[0], i * G.stepI[1] + j * G.stepJ[1]]
  const tops = Object.values(PLACES).map(at)
  const minX = Math.min(...tops.map((p) => p[0])), minY = Math.min(...tops.map((p) => p[1]))
  const W = Math.max(...tops.map((p) => p[0])) + w - minX, H = Math.max(...tops.map((p) => p[1])) + h - minY
  const box = (name: string) => {
    const [x, y] = at(PLACES[name])
    return { left: `${((x - minX) / W) * 100}%`, top: `${((y - minY) / H) * 100}%`, width: `${(w / W) * 100}%`, depth: PLACES[name][0] - PLACES[name][1] }
  }
  return { ratio: `${W} / ${H}`, box }
})()

// Each tile's picture fills the whole shared canvas, mostly transparent, and neighbours overlap it: a click on the canvas box would
// land on whichever tile is on top, not the one under the pointer. So the box ignores the pointer and only the tile's own floor,
// a diamond around tileCenter reaching halfway to each neighbour, takes the click.
const HIT = (() => {
  const [w, h] = G.canvas
  const [cx, cy] = G.tileCenter
  const hx = (G.stepI[0] + G.stepJ[0]) / 2, hy = (G.stepI[1] - G.stepJ[1]) / 2
  return { left: `${((cx - hx) / w) * 100}%`, top: `${((cy - hy) / h) * 100}%`, width: `${((2 * hx) / w) * 100}%`, height: `${((2 * hy) / h) * 100}%` }
})()

export function Plaza() {
  const { tr } = useLanguage()
  const asks = asksOf(tr)
  const [on, setOn] = useState(0)
  const picker = usePicker(2800, () => setOn(i => (i + 1) % asks.length))
  const ripple = useRef<Ripple | null>(null)
  const pick = (i: number) => {
    if (i === on) ripple.current?.(asks[i].tile)
    setOn(i)
  }
  const a = asks[on]
  const tiles = Object.keys(PLACES).sort((x, y) => BOXES.box(x).depth - BOXES.box(y).depth)
  return (
    <div {...picker.props}>
      <div className="ucp-plaza-stage relative px-3 pt-5 pb-2 sm:px-6">
        <PlazaGround active={a.tile} trigger={ripple} />
        <div className="ucp-plaza mx-auto max-w-192" style={{ aspectRatio: BOXES.ratio }}>
          {tiles.map((name) => {
            const b = BOXES.box(name)
            const i = asks.findIndex((x) => x.tile === name)
            const isOn = i === on
            const pic = <Render name={name as RenderName} cssWidth="(min-width: 1024px) 200px, 34vw" />
            return i < 0 ? (
              <div key={name} className="ucp-tile pointer-events-none" style={{ left: b.left, top: b.top, width: b.width, zIndex: b.depth + 10 }} aria-hidden>
                {pic}
                <div key={a.key} className="ucp-bubble-hop ucp-loop absolute inset-0"><Render name="pz-shop-bubble" cssWidth="(min-width: 1024px) 200px, 34vw" className="block" /></div>
              </div>
            ) : (
              // A shortcut for the pointer only: the tab row below is the control (keyboard and screen readers use it).
              <Button key={name} type="button" variant="bare" size="none" tabIndex={-1} aria-hidden data-aisle={name} onClick={() => pick(i)} data-on={isOn ? '' : undefined} className="ucp-tile pointer-events-none" style={{ left: b.left, top: b.top, width: b.width, zIndex: b.depth + (isOn ? 11 : 10) }}>
                {pic}
                {isOn && <span className="ucp-tile-life ucp-loop" aria-hidden />}
                <span className="ucp-tile-hit" style={HIT} onPointerEnter={(e) => { if (e.pointerType === 'mouse' && matchMedia('(pointer: fine)').matches) ripple.current?.(name) }} />
              </Button>
            )
          })}
        </div>
      </div>
      <div className="ucp-plaza-caption ucp-rule border-t px-4 py-4 sm:px-7">
        <MessageCircle className="size-5" aria-hidden />
        <div>
          <p className="text-base text-ink sm:text-lg"><StableText values={asks.map(x => quoted(x.q))} active={on} /></p>
          <span className="ucp-sample">{tr('Illustration', 'Minh hoạ')}</span>
        </div>
      </div>
      <Tabs value={on} onValueChange={(v) => pick(Number(v))}>
        <TabsList variant="line" className="ucp-tabrow h-auto w-full justify-start rounded-none bg-transparent p-0" aria-label={tr('Example questions', 'Câu hỏi ví dụ')}>
          {asks.map((x, i) => <TabsTrigger key={x.key} value={i} onClick={() => { if (i === on) ripple.current?.(x.tile) }} className="ucp-tab">{x.catName}{picker.progress(i === on)}</TabsTrigger>)}
        </TabsList>
      </Tabs>
    </div>
  )
}

/** The question in typographic quotes, with its full stop inside them. */
const quoted = (q: string) => `“${q}.”`
