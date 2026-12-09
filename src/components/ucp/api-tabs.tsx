'use client'

import { useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { InView } from './motion'
import { Render, type RenderName } from './renders'

/**
 * "Build Vietnamese commerce into any agent" (siml's API block): one tab per real tool on eno's MCP server (the names and
 * arguments are the live ones in src/app/api/mcp/search/tools.ts, src/lib/mcp/tools.ts and messaging-tools.ts), the JSON-RPC
 * call as an agent sends it, and a Blender picture with a one-line result. Code is code: never translated.
 */
type Way = { key: string; title: string; body: string; code: string; pic: RenderName; result: string }

export function ApiTabs({ mcpPath, prices }: { mcpPath: string; prices: { month: string; offer: string } }) {
  const { tr } = useLanguage()
  const ways: Way[] = [
    { key: 'search', pic: 'api-search', code: call('search_listings', { q: 'scooter', type: 'rent', province: 'Da Nang', price_max: 4000000 }), title: tr('Search', 'Tìm kiếm'), body: tr('Send the buyer’s words and limits. Get back live listings from shops across Vietnam, priced in đồng.', 'Gửi lời của người mua và giới hạn của họ. Nhận về tin đang bán của các cửa hàng khắp Việt Nam, giá bằng đồng.'), result: fillMonth(tr('{price} a month, Da Nang', '{price} một tháng, Đà Nẵng'), prices.month) },
    { key: 'details', pic: 'api-listing', code: call('get_listing_details', { id: 'cmh0q2x8f0001' }), title: tr('Details', 'Chi tiết'), body: tr('One listing in full: photos, the seller’s own words, the price, the place, and whether it is still for sale.', 'Một tin đầy đủ: ảnh, lời người bán, giá, địa điểm, và tin còn bán hay không.'), result: tr('8 photos, still for sale', '8 ảnh, vẫn đang bán') },
    { key: 'contact', pic: 'api-contact', code: call('contact_seller', { listing_id: 'cmh0q2x8f0001', message: 'Is it still available?' }), title: tr('Contact', 'Liên hệ'), body: tr('Message the seller for the person you act for. eno translates both ways.', 'Nhắn người bán thay cho người bạn đại diện. eno dịch cả hai chiều.'), result: tr('Sent, in the seller’s language', 'Đã gửi, bằng ngôn ngữ của người bán') },
    { key: 'offer', pic: 'api-offer', code: call('make_offer', { listing_id: 'cmh0q2x8f0001', amount: 3200000 }), title: tr('Offer', 'Trả giá'), body: tr('Make or counter an offer in đồng, only for an amount the person confirmed.', 'Trả giá hoặc trả giá lại bằng đồng, chỉ với số tiền người dùng đã xác nhận.'), result: fillMonth(tr('Offer sent: {price}', 'Đã gửi giá: {price}'), prices.offer) },
    { key: 'sell', pic: 'api-sell', code: call('update_listing', { id: 'cmh0q2x8f0001', price: 21500000 }), title: tr('Sell', 'Đăng bán'), body: tr('Shops list and update their own catalogue from your app, signed in with OAuth.', 'Cửa hàng đăng và cập nhật danh mục của mình ngay từ ứng dụng của bạn, đăng nhập bằng OAuth.'), result: tr('Price updated on eno.vn', 'Đã cập nhật giá trên eno.vn') },
    { key: 'webhooks', pic: 'api-webhook', code: call('register_webhook', { url: 'https://your.app/eno', events: ['listing.updated'] }), title: tr('Webhooks', 'Webhook'), body: tr('A signed event when a shop’s listing is created, updated, sold or removed.', 'Một sự kiện có chữ ký khi tin của cửa hàng được tạo, cập nhật, bán hoặc gỡ.'), result: EVENT },
  ]
  const [on, setOn] = useState(0)
  const w = ways[on]
  return (
    <Tabs className="min-w-0 gap-0" value={on} onValueChange={(v) => setOn(Number(v))}>
      <TabsList variant="line" className="ucp-tabrow ucp-tabrow-top h-auto w-full justify-start rounded-none bg-transparent p-0" aria-label={tr('Tools', 'Công cụ')}>
        {ways.map((x, i) => <TabsTrigger key={x.key} value={i} className="ucp-tab">{x.title}</TabsTrigger>)}
      </TabsList>
      <TabsContent key={w.key} value={on}>
        <div className="ucp-rule grid border-t lg:grid-cols-[0.82fr_1.18fr]">
          <div className="flex flex-col px-6 py-8 sm:px-8">
            <span className="ucp-sample mb-4">{tr('Illustration', 'Minh hoạ')}</span>
            <h3 className="ucp-h3 text-ink">{w.title}</h3>
            <p className="ucp-lead mt-3 text-body">{w.body}</p>
            <div className="ucp-terminal mt-8 overflow-hidden">
              <p className="ucp-terminal-bar ucp-terminal-dim ucp-mono relative flex items-center justify-center px-4 text-t-meta">{TOOLS_CALL}</p>
              <pre className="ucp-api-code ucp-mono"><code>{w.code.split(JSON_TOKENS).map((part, i) => (
                <span key={i} className={part.endsWith(':') ? 'ucp-terminal-tool' : part.startsWith('"') ? 'ucp-terminal-value' : undefined}>{part}</span>
              ))}</code></pre>
            </div>
            <p className="ucp-mono mt-3 text-t-meta text-brand">{POST} {mcpPath}</p>
          </div>
          <InView className="ucp-rule ucp-specimen relative flex flex-col items-center justify-center overflow-hidden border-t px-4 py-8 lg:border-t-0 lg:border-l">
            <div className="ucp-dots absolute inset-0" aria-hidden />
            <div className="ucp-seq ucp-specimen-art relative" aria-hidden>
              <Render name={w.pic} cssWidth="(min-width: 640px) 432px, 85vw" className="ucp-float-a ucp-loop block" />
            </div>
            <p className="ucp-result ucp-seq text-base text-ink" style={{ '--d': '100ms' } as React.CSSProperties}>{w.result}</p>
          </InView>
        </div>
      </TabsContent>
    </Tabs>
  )
}

// This pattern only colours tokens in JSON.stringify output. React escapes every span.
const JSON_TOKENS = /("(?:\\.|[^"\\])*":?)/g
const POST = 'POST'
const TOOLS_CALL = 'tools/call'
const EVENT = 'listing.updated'
/** The JSON-RPC body an agent sends to eno's MCP server for one tool. */
const call = (name: string, args: Record<string, unknown>) => JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }, null, 2)
/** `{price}` in a translated template, filled; a translation that dropped the token still shows the price. */
const fillMonth = (t: string, price: string) => (t.includes('{price}') ? t.replace('{price}', price) : `${t} ${price}`)
