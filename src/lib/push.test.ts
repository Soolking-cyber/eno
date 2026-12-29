import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => {
  process.env.NEXT_PUBLIC_VAPID_PUBLIC_KEY = 'public'
  process.env.VAPID_PRIVATE_KEY = 'private'
  return { send: vi.fn(), rows: [] as { endpoint: string; p256dh: string; auth: string }[], prune: vi.fn() }
})
vi.mock('server-only', () => ({}))
vi.mock('web-push', () => ({ setVapidDetails: vi.fn(), sendNotification: h.send }))
vi.mock('./db', () => ({ db: { pushSubscription: { findMany: async () => h.rows, deleteMany: h.prune } } }))
vi.mock('./native-push', () => ({ sendNativePushToProfile: async () => 0 }))
vi.mock('./unread', () => ({ badgeCountFor: async () => null }))

import { sendPushToProfile } from './push'

const row = (endpoint: string) => ({ endpoint, p256dh: 'p', auth: 'a' })
const asked = () => h.send.mock.calls.map(([s]) => s.endpoint)

describe('sendPushToProfile: which addresses are asked', () => {
  beforeEach(() => {
    h.send.mockReset().mockResolvedValue({ statusCode: 201 })
    h.prune.mockReset()
  })

  it('asks every known push service', async () => {
    const known = [
      'https://fcm.googleapis.com/fcm/send/x',
      'https://android.googleapis.com/gcm/send/x',
      'https://updates.push.services.mozilla.com/wpush/v2/x',
      'https://wns2-sg2p.notify.windows.com/w/?token=x',
      'https://web.push.apple.com/x',
    ]
    h.rows = known.map(row)
    expect(await sendPushToProfile('p1', { title: 't' })).toBe(known.length)
    expect(asked()).toEqual(known)
  })

  it('leaves out any other address, sends to the rest, and keeps the row', async () => {
    const good = 'https://web.push.apple.com/x'
    h.rows = ['https://127.0.0.1/x', 'http://fcm.googleapis.com/x', 'https://fcm.googleapis.com.example.test/x', 'no address', good].map(row)
    expect(await sendPushToProfile('p1', { title: 't' })).toBe(1)
    expect(asked()).toEqual([good])
    expect(h.prune).not.toHaveBeenCalled()
  })
})
