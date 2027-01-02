import { describe, expect, it } from 'vitest'
import { TOOL_CONTENT } from '@/lib/tools/content.generated'
import type { CalculatorSpec } from '@/lib/tools/spec'
import { ANSWERED_TOOLS, answerFirst } from './answer-first'

describe('a calculator leads with the figure people came for', () => {
  it.each(ANSWERED_TOOLS)('%s shows %s first and loses nothing', (slug, id) => {
    const spec = (TOOL_CONTENT as Record<string, unknown>)[slug] as CalculatorSpec
    const order = answerFirst(spec)
    expect(order[0].id).toBe(id)
    expect([...order].map((o) => o.id).sort()).toEqual(spec.outputs.map((o) => o.id).sort())
  })

  it('a tool with no named answer keeps its own order', () => {
    const outputs = [{ id: 'a' }, { id: 'b' }] as unknown as CalculatorSpec['outputs']
    expect(answerFirst({ slug: 'some-other-tool', outputs })).toBe(outputs)
  })
})
