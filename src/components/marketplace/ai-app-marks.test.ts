import { describe, expect, it } from 'vitest'
import { AI_MARKS } from '@/components/ucp/ai-marks'
import { CLAUDE_MARK_PATH } from './ai-app-marks'

describe('the strip\'s app marks', () => {
  it('Claude\'s is the same drawing as ucp.eno.vn\'s', () => {
    expect(CLAUDE_MARK_PATH).toBe(AI_MARKS.claude.path)
  })
})
