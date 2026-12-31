// @vitest-environment jsdom
import { cleanup, render } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { GuideFace } from './guide-face'

afterEach(cleanup)

describe('the mascot in the talk window', () => {
  it('never suggests it can hear a visitor while muted or disconnected', () => {
    const meter = { current: null }
    const { container, rerender } = render(<GuideFace phase="intro" canHear meter={meter} />)
    const mood = () => container.querySelector('[data-eno-mascot]')?.getAttribute('data-eno-mascot')
    expect(mood()).toBe('hello')
    rerender(<GuideFace phase="listening" canHear meter={meter} />)
    expect(mood()).toBe('listen')
    rerender(<GuideFace phase="hearing" canHear={false} meter={meter} />)
    expect(mood()).toBe('rest')
    rerender(<GuideFace phase="thinking" canHear meter={meter} />)
    expect(mood()).toBe('think')
    rerender(<GuideFace phase="speaking" canHear meter={meter} />)
    expect(mood()).toBe('talk')
  })
})
