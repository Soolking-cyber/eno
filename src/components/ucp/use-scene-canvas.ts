'use client'

import { useEffect, useEffectEvent, useRef } from 'react'
import { useOnScreen, useStillMotion } from './motion'

type Frame = {
  ctx: CanvasRenderingContext2D
  width: number
  height: number
  ink: string
  brand: string
  now: number
  moving: boolean
}

/** A painter requests its next frame by returning true. A resize or theme change also repaints a still canvas. */
export function useSceneCanvas(paint: (frame: Frame) => boolean) {
  const [ref, visible] = useOnScreen<HTMLCanvasElement>()
  const still = useStillMotion()
  const draw = useEffectEvent(paint)
  const redraw = useRef<(() => void) | null>(null)

  useEffect(() => {
    const canvas = ref.current
    const ctx = canvas?.getContext('2d')
    if (!canvas || !ctx || !visible) return
    let frame = 0
    let width = 0, height = 0, ink = '', brand = ''
    const render = (now: number) => {
      frame = 0
      ctx.clearRect(0, 0, width, height)
      ctx.save()
      const again = draw({ ctx, now, width, height, ink, brand, moving: !still })
      ctx.restore()
      if (again && !still) frame = requestAnimationFrame(render)
    }
    const repaint = () => {
      cancelAnimationFrame(frame)
      render(performance.now())
    }
    const measure = () => {
      width = canvas.clientWidth
      height = canvas.clientHeight
      if (!width || !height) return
      const dpr = Math.min(window.devicePixelRatio || 1, 2)
      canvas.width = Math.round(width * dpr)
      canvas.height = Math.round(height * dpr)
      ctx.setTransform(canvas.width / width, 0, 0, canvas.height / height, 0, 0)
      const style = getComputedStyle(canvas)
      brand = style.getPropertyValue('--color-brand').trim()
      ink = style.getPropertyValue('--color-ink').trim()
      repaint()
    }
    measure()
    redraw.current = repaint
    const size = new ResizeObserver(measure)
    size.observe(canvas)
    const theme = new MutationObserver(measure)
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-theme'] })
    return () => {
      redraw.current = null
      size.disconnect()
      theme.disconnect()
      cancelAnimationFrame(frame)
    }
  }, [ref, visible, still])
  return { ref, visible, still, redraw }
}
