import { describe, expect, it } from 'vitest'
import { CHAT_APPS, ENO_GROK_CLIENT_ID, ENO_MCP_URL } from './ai-chat-connect'
import { MCP_RESOURCE } from '@/lib/api/oauth-grant'
import { GROK_CLIENT_ID } from '@/lib/api/oauth-hosted-clients'

describe('connect an AI chat app (Settings › Developers)', () => {
  it('⛔ the addresses the seller copies are the server\'s own on eno.vn (client code cannot import them)', () => {
    // Same paths as the server's constants (whose origin is this test run's edition), on eno.vn's origin.
    expect(new URL(ENO_MCP_URL).pathname).toBe(new URL(MCP_RESOURCE).pathname)
    expect(new URL(ENO_GROK_CLIENT_ID).pathname).toBe(new URL(GROK_CLIENT_ID).pathname)
    expect(new URL(ENO_MCP_URL).origin).toBe('https://eno.vn')
    expect(new URL(ENO_GROK_CLIENT_ID).origin).toBe('https://eno.vn')
  })
  it('Claude and ChatGPT one click into their eno.vn listings; Grok by pasting', () => {
    expect(CHAT_APPS).toEqual([
      { app: 'Claude', how: 'link', href: 'https://claude.ai/directory/eno-vn' },
      { app: 'ChatGPT', how: 'link', href: 'https://chatgpt.com/plugins/plugin_asdk_app_6af801513c608191b9422f24e65fa8b8' },
      { app: 'Grok', how: 'paste', open: 'https://grok.com/connectors', values: [{ label: 'URL', value: ENO_MCP_URL }, { label: 'Client ID', value: ENO_GROK_CLIENT_ID }] },
    ])
  })
})
