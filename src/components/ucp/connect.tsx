'use client'

import { useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Button } from '@/components/ui/button'
import { Check, Copy } from '@/components/ui/icons'

/**
 * "Connect your agent in one line": the real, working ways in (MCP Registry vn.eno/commerce; /.well-known/ucp, both live).
 * A dark terminal panel on brand-deeper (fixed in both themes, so its light text is too), one tab per way, and the copy
 * button in the tab row, where it never covers the code. Commands are code, never translated.
 */
export function Connect({ mcpUrl, ucpUrl }: { mcpUrl: string; ucpUrl: string }) {
  const { tr } = useLanguage()
  const ways = [
    { id: 'claude', label: 'Claude Code', code: `claude mcp add --transport http eno ${mcpUrl}` },
    { id: 'json', label: 'MCP config', code: JSON.stringify({ mcpServers: { eno: { type: 'http', url: mcpUrl } } }, null, 2) },
    { id: 'ucp', label: 'UCP', code: `curl ${ucpUrl}` },
  ]
  const [tab, setTab] = useState('claude')
  const [copied, setCopied] = useState(false)
  const copy = async () => {
    const code = ways.find((w) => w.id === tab)?.code ?? ''
    try { await navigator.clipboard.writeText(code); setCopied(true); setTimeout(() => setCopied(false), 1600) } catch { /* the code stays selectable */ }
  }
  return (
    <Tabs value={tab} onValueChange={(v) => { setTab(String(v)); setCopied(false) }} className="gap-0 overflow-hidden rounded-2xl bg-brand-deeper text-primary-foreground shadow-xl">
      <div className="flex items-center gap-3 border-b border-brand-deep px-4 py-2">
        <span aria-hidden className="hidden gap-1.5 sm:flex"><i className="size-2.5 rounded-full bg-brand-deep" /><i className="size-2.5 rounded-full bg-brand-deep" /><i className="size-2.5 rounded-full bg-brand-deep" /></span>
        <TabsList variant="line" className="h-auto min-w-0 gap-1 overflow-x-auto bg-transparent p-0" aria-label={tr('Ways to connect', 'Cách kết nối')}>
          {ways.map((w) => (
            <TabsTrigger
              key={w.id}
              value={w.id}
              className="h-auto rounded-lg px-2.5 py-1 font-mono text-t-meta text-primary-foreground opacity-70 after:hidden hover:text-primary-foreground data-active:bg-brand-deep data-active:text-primary-foreground data-active:opacity-100 dark:data-active:bg-brand-deep dark:data-active:text-primary-foreground"
            >
              {w.label}
            </TabsTrigger>
          ))}
        </TabsList>
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={copy}
          aria-label={copied ? tr('Copied', 'Đã chép') : tr('Copy', 'Sao chép')}
          className="ml-auto text-primary-foreground hover:bg-brand-deep hover:text-primary-foreground"
        >
          {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
        </Button>
      </div>
      {ways.map((w) => (
        <TabsContent key={w.id} value={w.id}>
          <pre className="overflow-x-auto px-4 py-5 font-mono text-sm leading-relaxed text-primary-foreground"><code>{w.code}</code></pre>
        </TabsContent>
      ))}
    </Tabs>
  )
}
