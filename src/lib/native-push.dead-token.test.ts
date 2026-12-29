import { describe, expect, it, vi } from 'vitest'

vi.mock('server-only', () => ({}))
vi.mock('./db', () => ({ db: {} }))
vi.mock('./unread', () => ({ badgeCountFor: vi.fn() }))

import { fcmTokenIsDead } from './native-push'

const about = (field: string) => ({ error: { status: 'INVALID_ARGUMENT', details: [
  { '@type': 'type.googleapis.com/google.firebase.fcm.v1.FcmError', errorCode: 'INVALID_ARGUMENT' },
  { '@type': 'type.googleapis.com/google.rpc.BadRequest', fieldViolations: [{ field, description: 'x' }] },
] } })

/** A device leaves the list only when its token is the fault, never because of what was sent to it. */
describe('fcmTokenIsDead', () => {
  it('a token nobody has any more, or that is none', () => {
    for (const status of ['NOT_FOUND', 'UNREGISTERED']) expect(fcmTokenIsDead({ error: { status } })).toBe(true)
    expect(fcmTokenIsDead(about('message.token'))).toBe(true)
  })
  it('⛔ not a message that is too long, or an answer without a reason', () => {
    for (const answer of [about('message.android.notification'), about('message'), { error: { status: 'INVALID_ARGUMENT' } },
      { error: { status: 'INVALID_ARGUMENT', details: [null, {}] } }, { error: { status: 'UNAVAILABLE' } }, null, 'x', {}]) {
      expect(fcmTokenIsDead(answer), JSON.stringify(answer)).toBe(false)
    }
  })
})
