'use client'

import { useEffect, useRef, type RefObject } from 'react'
import { useSceneCanvas } from './use-scene-canvas'

export type Ripple = (tile: string) => void
const LIFE = 1500

export function PlazaGround({ active, trigger }: { active: string; trigger: RefObject<Ripple | null> }) {
  const ring = useRef<{ x: number; y: number; start: number } | null>(null)
  const { ref, visible, still, redraw } = useSceneCanvas(({ ctx, width, height, ink, brand, moving, now }) => {
    const wave = ring.current
    const t = wave && moving ? Math.min(1, (now - wave.start) / LIFE) : 1
    const radius = Math.max(width, height) * 0.82 * (1 - (1 - t) ** 2)
    for (let row = 0, y = 4; y < height; y += 11, row++) {
      for (let x = row % 2 ? 11 : 4; x < width; x += 15) {
        const lift = wave && t < 1 ? Math.max(0, 1 - Math.abs(Math.hypot(x - wave.x, (y - wave.y) * 1.25) - radius) / 34) * (1 - t * 0.6) : 0
        ctx.fillStyle = lift > 0 ? brand : ink
        ctx.globalAlpha = 0.24 + 0.7 * lift
        ctx.beginPath()
        ctx.ellipse(x, y - lift * 6, 1.05 + lift * 1.2, 0.8 + lift * 0.8, 0, 0, Math.PI * 2)
        ctx.fill()
      }
    }
    return t < 1
  })

  useEffect(() => {
    const canvas = ref.current
    if (!canvas || !visible || still) { ring.current = null; return }
    const start: Ripple = (tile) => {
      const hit = canvas.parentElement?.querySelector(`[data-aisle="${tile}"] .ucp-tile-hit`)
      if (!hit) return
      const floor = hit.getBoundingClientRect()
      const ground = canvas.getBoundingClientRect()
      ring.current = { x: floor.left + floor.width / 2 - ground.left, y: floor.top + floor.height / 2 - ground.top, start: performance.now() }
      redraw.current?.()
    }
    trigger.current = start
    start(active)
    return () => { trigger.current = null; ring.current = null }
  }, [active, ref, trigger, visible, still, redraw])

  return <canvas ref={ref} aria-hidden className="ucp-plaza-ground ucp-loop pointer-events-none absolute inset-0 size-full" />
}
