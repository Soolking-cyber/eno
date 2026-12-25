import { describe, expect, it, vi } from 'vitest'

/**
 * ⛔ register_webhook NEVER HANDS ITS SIGNING SECRET TO A MODEL (owner 2026-12-01, Manufact policy review: OpenAI plugin
 * guidelines 4.2). It answers where the shop owner copies it (Settings › Developers), and its output schema has no secret.
 */
vi.mock('server-only', () => ({}))
const created: Record<string, unknown>[] = []
vi.mock('@/lib/db', () => {
  const db = {
    $executeRaw: async () => 1,
    $transaction: async (fn: (tx: unknown) => unknown) => fn(db),
    webhookEndpoint: {
      count: async () => 0,
      create: async ({ data }: { data: Record<string, unknown> }) => {
        created.push(data)
        return { id: 'w1', url: data.url, events: data.events, enabled: true, failureCount: 0, lastError: null, lastDeliveryAt: null, createdAt: new Date('2026-12-01T00:00:00Z') }
      },
    },
  }
  return { db }
})
vi.mock('@/lib/ssrf', () => ({ assertSafeUrl: async () => {} }))
vi.mock('next/server', () => ({ after: () => {} }))

import { TOOLS_BY_NAME, toolDescriptors } from './tools'

const AUTH = { keyId: 'k', sellerId: 's1', profileId: 'p1', scopes: new Set(['listings:write']) } as never

describe('register_webhook', () => {
  it('stores a secret but returns only where its owner finds it', async () => {
    const tool = TOOLS_BY_NAME.get('register_webhook')!
    const out = await tool.handler(AUTH, { url: 'https://x.example/h' }) as { webhook: Record<string, unknown> }
    const stored = String(created[0].secret)
    expect(stored.length).toBeGreaterThan(16)
    expect(out.webhook).not.toHaveProperty('secret')
    expect(JSON.stringify(out)).not.toContain(stored)
    expect(out.webhook.secret_page).toMatch(/\/dashboard\/settings\?tab=developers$/)
    expect(tool.output.safeParse(out).success).toBe(true)
  })

  it('is marked destructive (a delivery to an outside address cannot be recalled) and asks for the owner\'s confirmation', () => {
    const d = toolDescriptors().find((x) => x.name === 'register_webhook')!
    expect(d.annotations).toMatchObject({ destructiveHint: true, readOnlyHint: false })
    expect(d.description).toMatch(/Confirm the address and the events with the shop owner before calling/)
  })

  it('no webhook tool describes or returns a secret field', () => {
    for (const t of toolDescriptors().filter((d) => /webhook/.test(d.name))) {
      expect(JSON.stringify(t.outputSchema), t.name).not.toMatch(/"secret"/)
      expect(t.description, t.name).not.toMatch(/shown only this once|store it now/)
    }
  })
})
