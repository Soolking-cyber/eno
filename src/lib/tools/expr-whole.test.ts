import { describe, expect, it } from 'vitest'
import { evaluate, parseFormula } from './expr'

const run = (src: string, values: Record<string, number>) => {
  const p = parseFormula(src)
  if (!p.ok) throw new Error(p.error)
  return evaluate(p.node, values)
}

describe('floor and ceil ignore binary noise (gate, 2026-12-06)', () => {
  it('one full load is one trip, not two', () => {
    // Each of these is a hair above or below a whole number in binary: plain Math.ceil / Math.floor gets them wrong.
    expect(3 * 2.1 / 6.3).toBeGreaterThan(1)
    expect(run('ceil(rooms * perRoom / truck)', { rooms: 3, perRoom: 2.1, truck: 6.3 })).toBe(1)
    expect((0.1 + 0.2) * 10).toBeGreaterThan(3)
    expect(run('ceil((a + b) * 10)', { a: 0.1, b: 0.2 })).toBe(3)
    expect(0.29 * 100).toBeLessThan(29)
    expect(run('floor(a * 100)', { a: 0.29 })).toBe(29)
  })
  it('a value really off a whole number keeps its floor and ceil, at any size a tool takes', () => {
    expect(run('ceil(x)', { x: 1.000001 })).toBe(2)
    expect(run('ceil(x / y)', { x: 6.4, y: 6.3 })).toBe(2)
    expect(run('floor(x)', { x: 2.999999 })).toBe(2)
    expect(run('floor(x)', { x: 1_500_000_000.7 })).toBe(1_500_000_000)
    expect(run('ceil(x)', { x: 800_000_000.3 })).toBe(800_000_001)
    expect(run('ceil(x)', { x: 99_999_999_999.5 })).toBe(100_000_000_000)
    expect(run('floor(x)', { x: 99_999_999_999.5 })).toBe(99_999_999_999)
  })
})
