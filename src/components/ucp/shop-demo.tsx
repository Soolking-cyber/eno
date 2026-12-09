'use client'

import { useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ArrowRight, Sparkles } from '@/components/ui/icons'
import { asksOf } from './asks'
import { AddShop } from './add-shop'
import { Render, type RenderName } from './renders'

/**
 * "Sell where AI does the shopping" (siml's businesses block): what one aisle looks like from both ends. Left, what the buyer
 * does; middle, a neutral AI chat (no assistant's own interface is imitated) labelled "Illustration" on its face; right, the
 * message as it lands in the seller's eno inbox, translated. Changes only when someone picks another aisle.
 */
const SHOWN = ['rent', 'moto', 'phone', 'cafe', 'teach', 'van']

export function ShopDemo({ apex, privacyHref }: { apex: string; privacyHref: string }) {
  const { tr } = useLanguage()
  const all = asksOf(tr)
  const asks = SHOWN.map((k) => all.find((a) => a.key === k)!)
  const how: Record<string, string> = {
    rent: tr('The renter gives a district and a budget. eno returns the listings that fit, and they message the landlord in the same chat.', 'Người thuê nêu quận và ngân sách. eno trả về các tin phù hợp, và họ nhắn chủ nhà ngay trong cuộc trò chuyện.'),
    moto: tr('The rider gives a city and how long. eno finds the scooters for rent, and they arrange it with the shop directly.', 'Người thuê nêu thành phố và thời gian. eno tìm xe máy cho thuê, và họ thoả thuận trực tiếp với cửa hàng.'),
    phone: tr('The buyer names the model, the city and a price. eno returns the phones that fit, and they ask the seller about it.', 'Người mua nêu mẫu máy, thành phố và mức giá. eno trả về các máy phù hợp, và họ hỏi trực tiếp người bán.'),
    cafe: tr('A café owner asks for beans by the bag. eno finds the wholesalers, and they ask for a price in their own language.', 'Chủ quán hỏi mua cà phê theo bao. eno tìm nhà bán sỉ, và họ hỏi giá bằng ngôn ngữ của mình.'),
    teach: tr('A teacher asks for work in a city. eno returns the job posts, and they write to the school directly.', 'Giáo viên tìm việc ở một thành phố. eno trả về các tin tuyển dụng, và họ viết thẳng cho trường.'),
    van: tr('Someone needs a van on a date. eno finds the movers, and they agree the price in the chat.', 'Ai đó cần xe tải vào một ngày. eno tìm đơn vị chuyển nhà, và hai bên thống nhất giá trong khung chat.'),
  }
  const [on, setOn] = useState(0)
  const a = asks[on]
  const seeTemplate = tr('See {category} on eno.vn', 'Xem {category} trên eno.vn')
  const seeLabel = seeTemplate.includes('{category}') ? seeTemplate.replace('{category}', a.catName) : [seeTemplate, a.catName].join(' · ')
  return (
    <div>
      <div className="ucp-rule grid border-t lg:grid-cols-[0.95fr_1.15fr_0.9fr]">
        <div className="flex flex-col px-6 py-8 sm:px-8 lg:min-h-136">
          <h3 className="ucp-h3 text-ink">{a.catName}</h3>
          <p className="ucp-lead mt-4 text-body">{how[a.key]}</p>
          <p className="mt-8 text-sm text-muted-foreground lg:mt-auto">{tr('No ad spend. Free until payments launch.', 'Không tốn tiền quảng cáo. Miễn phí cho đến khi có thanh toán.')}</p>
          <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-3">
            <AddShop privacyHref={privacyHref} />
            <a href="#how" className="inline-flex items-center gap-1 font-bold text-ink hover:underline">{tr('How it works', 'Cách hoạt động')}<ArrowRight className="size-4" aria-hidden /></a>
          </div>
        </div>

        <div key={a.key} className="ucp-rule flex flex-col border-t bg-tint lg:border-t-0 lg:border-l">
          <div className="ucp-rule flex items-center gap-2.5 border-b bg-card px-5 py-3.5">
            <span className="flex size-8 items-center justify-center rounded-full bg-brand text-primary-foreground"><Sparkles className="size-4" aria-hidden /></span>
            <p className="text-sm font-bold text-ink">{tr('AI assistant, connected to eno', 'Trợ lý AI, kết nối với eno')}</p>
            <span className="ml-auto rounded-full bg-tint px-2.5 py-1 text-t-meta text-body">{tr('Illustration', 'Minh hoạ')}</span>
          </div>
          <div className="flex flex-1 flex-col justify-end gap-3 p-5 sm:p-6">
            <p className="ucp-msg ml-auto w-fit max-w-[85%] rounded-2xl rounded-br-md bg-brand px-4 py-2.5 text-sm text-primary-foreground">{a.q}</p>
            <p className="ucp-msg ucp-msg-2 max-w-[92%] rounded-2xl rounded-tl-md bg-card px-4 py-3 text-sm text-ink">
              {tr('Here is what local sellers on eno have. Each listing opens the seller’s page, where you can message them in your own language.', 'Đây là những gì người bán địa phương trên eno đang có. Mỗi tin mở trang người bán, nơi bạn nhắn tin bằng ngôn ngữ của mình.')}
            </p>
            <a href={`${apex}/c/${a.cat}`} className="ucp-msg ucp-msg-3 group flex items-center gap-4 rounded-2xl border border-border bg-card p-3 transition-shadow hover:shadow-md">
              <span className="flex size-20 shrink-0 items-center justify-center rounded-xl bg-tint" aria-hidden>
                <Render name={a.tile as RenderName} cssWidth="80px" className="block size-full" fit />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block text-t-meta text-muted-foreground">{tr('Listings from local sellers', 'Tin đăng từ người bán địa phương')}</span>
                <span className="mt-0.5 block text-base font-bold text-ink">{a.catName}</span>
                <span className="mt-1 flex items-center gap-1 text-sm font-bold text-brand">
                  {seeLabel}
                  <ArrowRight className="size-4 transition-transform group-hover:translate-x-0.5" aria-hidden />
                </span>
              </span>
            </a>
          </div>
        </div>

        <div className="ucp-rule flex flex-col border-t lg:border-t-0 lg:border-l">
          <p className="ucp-rule flex items-center border-b px-5 py-4 text-sm font-bold text-ink">{tr('Your messages', 'Tin nhắn của bạn')}<span className="ml-auto rounded-full bg-tint px-2.5 py-1 text-t-meta font-normal text-body">{tr('Illustration', 'Minh hoạ')}</span></p>
          <div key={a.key} className="ucp-msg ucp-msg-4 m-4 rounded-2xl border border-border bg-card p-4">
            <div className="flex items-center gap-3">
              <span className="flex size-9 items-center justify-center rounded-full bg-brand-50 text-sm font-bold text-brand" aria-hidden>{BUYER_INITIAL}</span>
              <span className="min-w-0">
                <span className="block text-sm font-bold text-ink">{tr('New buyer, via an AI assistant', 'Người mua mới, qua trợ lý AI')}</span>
                <span className="block text-t-meta text-muted-foreground">{a.catName}</span>
              </span>
            </div>
            <p className="mt-3 text-base text-ink">{tr('Hello, is this still available?', 'Chào bạn, tin này còn không?')}</p>
            <p className="mt-2 text-t-meta text-muted-foreground">{tr('Translated by eno into your language', 'eno đã dịch sang ngôn ngữ của bạn')}</p>
          </div>
        </div>
      </div>
      <Tabs value={on} onValueChange={(v) => setOn(Number(v))}>
        <TabsList variant="line" className="ucp-tabrow h-auto w-full justify-start rounded-none bg-transparent p-0" aria-label={tr('Aisles', 'Danh mục')}>
          {asks.map((x, i) => <TabsTrigger key={x.key} value={i} className="ucp-tab">{x.catName}</TabsTrigger>)}
        </TabsList>
      </Tabs>
    </div>
  )
}

const BUYER_INITIAL = 'A'
