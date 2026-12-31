// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { partPlayer } from '@/components/classroom/session/voice'
import { animateGuide } from './mascot-motion'

afterEach(() => {
  document.body.replaceChildren()
  vi.useRealTimers()
})

function rig() {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const walker = document.createElement('div')
  walker.dataset.mascotWalk = ''
  const node = document.createElement('span')
  walker.append(node)
  document.body.append(walker)
  const image = document.createElement('img')
  image.src = '/avatar/eno-walk.avif'
  const engine = {
    roam: vi.fn(() => (84 << 24) | (52 << 8) | 12),
    sample: vi.fn(() => 37),
    speech: vi.fn(() => 43),
  }
  return { walker, node, engine, image }
}

describe('Blood motion in the browser', () => {
  it('walks in from the edge to its place, waves, and leaves it standing there', () => {
    const { walker, node, engine, image } = rig()
    engine.roam.mockReturnValueOnce((52 << 8) | 12).mockReturnValueOnce((40 << 24) | (52 << 8) | 13).mockReturnValueOnce((72 << 24) | 9)
    const stop = animateGuide(node, { engine, image }, 'roam', 72, null)
    expect(walker.style.getPropertyValue('--guide-x')).toBe('72px')
    vi.advanceTimersByTime(52)
    expect(walker.style.getPropertyValue('--guide-x')).toBe('32px')
    vi.advanceTimersByTime(52)
    expect(walker.style.getPropertyValue('--guide-x')).toBe('0px')
    expect(vi.getTimerCount()).toBe(0)
    stop()
    expect(walker.style.getPropertyValue('--guide-x')).toBe('')
  })

  it('does no extra painting for identical poses and stops scheduling when the trip ends', () => {
    const { node, image, engine } = rig()
    engine.roam.mockReturnValueOnce((52 << 8) | 12).mockReturnValueOnce((52 << 8) | 12).mockReturnValueOnce(12)
    const stop = animateGuide(node, { engine, image }, 'roam', 28, null)
    const observer = new MutationObserver(() => {})
    observer.observe(document.body, { attributes: true, subtree: true })
    vi.advanceTimersByTime(52)
    expect(engine.roam).toHaveBeenCalledTimes(2)
    expect(observer.takeRecords()).toHaveLength(0)
    vi.advanceTimersByTime(1500)
    expect(image.style.willChange).toBe('')
    expect(vi.getTimerCount()).toBe(0)
    observer.disconnect()
    stop()
  })

  it('attaches the decoded image directly and restores the fallback on cleanup', () => {
    const { node, image, engine } = rig()
    node.style.backgroundImage = 'url("/avatar/eno-still.webp")'
    const stop = animateGuide(node, { engine, image }, 'roam', 28, null)
    expect(node.firstElementChild).toBe(image)
    expect(node.style.backgroundImage).toBe('none')
    expect(image.style.willChange).toBe('transform')
    stop()
    expect(node.childElementCount).toBe(0)
    expect(image.style.willChange).toBe('')
    expect(node.style.backgroundImage).toContain('eno-still.webp')
  })

  it('keeps both guides visible during an overlapping mount', () => {
    const { node, image, engine } = rig()
    const other = document.createElement('span')
    const first = animateGuide(node, { engine, image }, 'hello', 0, null)
    const second = animateGuide(other, { engine, image }, 'hello', 0, null)
    expect(node.firstElementChild).toBe(image)
    expect(other.firstElementChild).not.toBe(image)
    expect(other.querySelector('img')?.src).toBe(image.src)
    second()
    expect(node.firstElementChild).toBe(image)
    first()
  })

  it('reads the outgoing level only in the talking pose', () => {
    const { node, engine, image } = rig()
    const read = vi.fn((samples: Float32Array) => { samples.fill(0.125) })
    const meter = { getFloatTimeDomainData: read, fftSize: 1024 } as unknown as AnalyserNode
    const stop = animateGuide(node, { engine, image }, 'listen', 0, meter)
    expect(read).not.toHaveBeenCalled()
    stop()
    const finish = animateGuide(node, { engine, image }, 'talk', 0, meter)
    expect(read).toHaveBeenCalledTimes(1)
    expect(engine.speech).toHaveBeenCalledWith(expect.any(Number), 125)
    finish()
  })

  it('lets the reply play once and finish even if the optional meter cannot connect', async () => {
    const speaker = {}
    const meter = {} as AnalyserNode
    const start = vi.fn()
    const connect = vi.fn((target: unknown) => { if (target === meter) throw new Error('unavailable') })
    const source = { connect, start, onended: null as (() => void) | null }
    const ctx = { currentTime: 12, destination: speaker, createBufferSource: () => source } as unknown as AudioContext
    const player = partPlayer(ctx, meter)
    const done = player.play({ duration: 0.5 } as AudioBuffer)
    expect(connect.mock.calls.map(([node]) => node)).toEqual([speaker, meter])
    expect(start).toHaveBeenCalledTimes(1)
    source.onended?.()
    await done
  })
})
