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
export function Connect({ mcpUrl, ucpUrl }: { mcpUrl: string; ucpUrl: string }) {
  const { tr } = useLanguage()
  const ways: { id: string; label: string; mark: AiMarkKey | null; code: string }[] = [
    { id: 'claude', label: 'Claude Code', mark: 'claude', code: `claude mcp add --transport http eno ${mcpUrl}` },
    { id: 'cursor', label: 'Cursor', mark: 'cursor', code: `# ~/.cursor/mcp.json\n${JSON.stringify({ mcpServers: { eno: { url: mcpUrl } } }, null, 2)}` },
    { id: 'gemini', label: 'Gemini CLI', mark: 'googlegemini', code: `gemini mcp add --transport http eno ${mcpUrl}` },
    { id: 'vscode', label: 'Copilot in VS Code', mark: 'githubcopilot', code: `code --add-mcp '${JSON.stringify({ name: 'eno', type: 'http', url: mcpUrl })}'` },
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
          <Button type="button" variant="ghost" size="sm" onClick={copy} className="ucp-terminal-dim absolute right-2 rounded-lg px-2.5 hover:bg-transparent hover:text-background">
            {copied ? <Check className="size-3.5" aria-hidden /> : <Copy className="size-3.5" aria-hidden />}
            {copied ? tr('Copied', 'Đã chép') : tr('Copy', 'Chép')}
          </Button>
        </div>
        <pre className="ucp-mono min-h-56 overflow-x-auto px-5 py-5 text-sm leading-relaxed whitespace-pre-wrap" aria-live="polite"><span className="ucp-terminal-dim select-none">{PROMPT}</span>{code}</pre>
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

const SHELL = '~ zsh'
const PROMPT = '$ '
const BRACES = '{ }'
