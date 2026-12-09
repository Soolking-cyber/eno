'use client'

import { useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Button } from '@/components/ui/button'
import { Check, Copy } from '@/components/ui/icons'
import { AI_MARKS, type AiMarkKey } from './ai-marks'

/**
 * "Add Vietnamese shopping to your agent in one line" (siml's terminal): the real, working ways in, one per client. eno's MCP
 * server (MCP Registry vn.eno/commerce) and its UCP discovery file are both live. Pick a client under the terminal and the line
 * changes; Copy copies it. Commands are code, never translated.
 */
export function Connect({ mcpUrl, ucpUrl, example }: { mcpUrl: string; ucpUrl: string; example: string }) {
  const { tr } = useLanguage()
  const ways: { id: string; label: string; mark: AiMarkKey | null; code: string }[] = [
    { id: 'claude', label: 'Claude Code', mark: 'claude', code: `claude mcp add --transport http eno ${mcpUrl}` },
    { id: 'cursor', label: 'Cursor', mark: 'cursor', code: `# ~/.cursor/mcp.json\n${JSON.stringify({ mcpServers: { eno: { url: mcpUrl } } })}` },
    { id: 'gemini', label: 'Gemini CLI', mark: 'googlegemini', code: `gemini mcp add --transport http eno ${mcpUrl}` },
    { id: 'vscode', label: tr('Copilot in VS Code', 'Copilot trong VS Code'), mark: 'githubcopilot', code: `code --add-mcp '${JSON.stringify({ name: 'eno', type: 'http', url: mcpUrl })}'` },
    { id: 'ucp', label: 'UCP', mark: null, code: `curl ${ucpUrl}` },
  ]
  const [tab, setTab] = useState('claude')
  const [copied, setCopied] = useState(false)
  const code = ways.find((w) => w.id === tab)?.code ?? ''
  const copy = async () => {
    try { await navigator.clipboard.writeText(code); setCopied(true); setTimeout(() => setCopied(false), 1600) } catch { /* the code stays selectable */ }
  }
  return (
    <div>
      <div className="ucp-terminal overflow-hidden">
        <div className="ucp-terminal-bar relative flex items-center justify-center px-3 py-2.5">
          <span className="ucp-terminal-dim ucp-mono text-t-meta">{SHELL}</span>
          <Button type="button" variant="ghost" size="sm" onClick={copy} className="ucp-terminal-dim absolute right-2 rounded-lg border border-primary-foreground/20 px-2.5 hover:bg-primary-foreground/10 hover:text-primary-foreground">
            {copied ? <Check className="size-3.5" aria-hidden /> : <Copy className="size-3.5" aria-hidden />}
            {copied ? tr('Copied', 'Đã chép') : tr('Copy', 'Chép')}
          </Button>
        </div>
        <div className="ucp-connect-command" aria-live="polite">
          {ways.map((w) => (
            <pre key={w.id} aria-hidden={w.id !== tab} className="ucp-mono px-4 py-4 text-sm leading-relaxed whitespace-pre-wrap sm:px-5"><span className="ucp-terminal-dim select-none">{PROMPT}</span>{w.code}</pre>
          ))}
        </div>
        {/* What a session looks like once connected (siml shows one): real tool names; the ask and the answer are drawn. */}
        <div className="ucp-connect-output ucp-mono mx-4 pb-5 text-t-meta leading-relaxed sm:mx-5" aria-label={tr('Example session', 'Phiên mẫu')}>
          <p><span className="text-primary-foreground">{ENO}</span> <span className="ucp-terminal-dim">{tr('connected', 'đã kết nối')}</span> <span className="ucp-terminal-dim">{ILLUSTRATION_DIVIDER} {tr('Illustration', 'Minh hoạ')}</span></p>
          <dl className="mt-3 grid gap-x-3 gap-y-1">
            {[
              [tr('FIND', 'TÌM'), 'search_listings', tr('Live listings, priced in đồng', 'Tin đang bán, giá bằng đồng')],
              [tr('READ', 'XEM'), 'get_listing_details', tr('One listing, in full', 'Một tin, đầy đủ')],
              [tr('ASK', 'HỎI'), 'contact_seller', tr('A message to the seller (sign-in)', 'Nhắn người bán (cần đăng nhập)')],
              [tr('OFFER', 'TRẢ GIÁ'), 'make_offer', tr('A price offer (sign-in)', 'Trả giá (cần đăng nhập)')],
              [tr('SELL', 'BÁN'), 'create_listing', tr('List a product (sign-in)', 'Đăng sản phẩm (cần đăng nhập)')],
            ].map(([verb, tool, what]) => (
              <div key={tool} className="contents">
                <dt className="ucp-terminal-dim">{verb}</dt>
                <dd className="ucp-terminal-tool">{tool}</dd>
                <dd className="ucp-terminal-dim max-sm:hidden">{what}</dd>
              </div>
            ))}
          </dl>
          <p className="mt-4"><span className="ucp-terminal-dim select-none">{ASK_MARK}</span>{tr('A scooter in Da Nang, under 4 million a month', 'Xe máy ở Đà Nẵng, dưới 4 triệu một tháng')}</p>
          <p className="ucp-terminal-value pl-4">{example}</p>
          <p className="mt-1"><span className="ucp-terminal-dim select-none">{ASK_MARK}</span><span className="ucp-caret ucp-loop" aria-hidden /></p>
        </div>
      </div>
      <p className="mt-6 text-sm text-muted-foreground">{tr('Works with', 'Dùng được với')}</p>
      <Tabs value={tab} onValueChange={(v) => { setTab(String(v)); setCopied(false) }}>
        <TabsList className="mt-3 h-auto flex-wrap justify-start gap-2 bg-transparent p-0" aria-label={tr('Ways to connect', 'Cách kết nối')}>
          {ways.map((w) => {
            const m = w.mark ? AI_MARKS[w.mark] : null
            return (
              <TabsTrigger key={w.id} value={w.id} className="ucp-pill ucp-pill-chip">
                {m?.path ? <svg viewBox="0 0 24 24" className="size-4" aria-hidden focusable="false"><path d={m.path} fill="currentColor" /></svg> : <span className="ucp-mono text-t-meta" aria-hidden>{BRACES}</span>}
                {w.label}
              </TabsTrigger>
            )
          })}
        </TabsList>
      </Tabs>
    </div>
  )
}

const ILLUSTRATION_DIVIDER = '·'
const SHELL = '~ zsh'
const PROMPT = '$ '
const BRACES = '{ }'
const ENO = 'eno'
const ASK_MARK = '> '
