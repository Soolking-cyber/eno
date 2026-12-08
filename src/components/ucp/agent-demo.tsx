'use client'

import { useEffect, useRef, useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ArrowRight, Search, Sparkles } from '@/components/ui/icons'
import { Render, type RenderName } from './renders'

/**
 * "Someone asks. Your shop answers." — questions people put to an AI assistant about Vietnam, and how an assistant connected to
 * eno answers: a neutral chat window (no assistant's own interface is imitated), labelled as an ILLUSTRATION on its face, with a
 * pre-rendered picture standing in for the listing and a link to the real category on eno.vn. It walks through the questions by
 * itself until someone points at it, focuses inside it or picks one (WCAG 2.2.2), only while on screen, never under reduced
 * motion, and the answer is announced only when a person picked it.
 */
type Ask = { pic: RenderName; q: string; cat: string; catName: string }

export function AgentDemo({ apex }: { apex: string }) {
  const { tr } = useLanguage()
  const asks: Ask[] = [
    { pic: 'flow-shop', q: tr('A shophouse to rent for a café in District 3', 'Nhà phố cho thuê mở quán cà phê ở Quận 3'), cat: 'rentals', catName: tr('Rentals', 'Cho thuê') },
    { pic: 'phone', q: tr('A used iPhone 15 in Hanoi, unlocked, under 15 million', 'iPhone 15 cũ ở Hà Nội, quốc tế, dưới 15 triệu'), cat: 'electronics', catName: tr('Electronics', 'Điện tử') },
    { pic: 'scooter', q: tr('A scooter to rent for a month in Da Nang', 'Thuê xe máy một tháng ở Đà Nẵng'), cat: 'vehicles', catName: tr('Vehicles', 'Xe cộ') },
    { pic: 'coffee', q: tr('Robusta beans wholesale, 60 kg bags, from Dak Lak', 'Cà phê Robusta sỉ, bao 60 kg, từ Đắk Lắk'), cat: 'food-drink', catName: tr('Food', 'Thực phẩm') },
    { pic: 'lantern', q: tr('Hội An silk lanterns for a shop in Hanoi', 'Đèn lồng lụa Hội An cho cửa hàng ở Hà Nội'), cat: 'furniture-appliances', catName: tr('Home', 'Nhà cửa') },
    { pic: 'laptop', q: tr('English teaching jobs in Ho Chi Minh City', 'Việc làm dạy tiếng Anh ở TP.HCM'), cat: 'jobs', catName: tr('Jobs', 'Việc làm') },
    { pic: 'parcel', q: tr('Moving sale: furniture leaving Saigon this month', 'Thanh lý đồ chuyển nhà ở Sài Gòn tháng này'), cat: 'moving-sale', catName: tr('Moving sales', 'Thanh lý chuyển nhà') },
    { pic: 'truck', q: tr('A van and driver to move house in District 7', 'Thuê xe tải và tài xế chuyển nhà ở Quận 7'), cat: 'services', catName: tr('Services', 'Dịch vụ') },
  ]
  const [active, setActive] = useState(0)
  const [auto, setAuto] = useState(true)
  const box = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!auto || typeof window === 'undefined' || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    let timer: ReturnType<typeof setInterval> | undefined
    const io = new IntersectionObserver(([e]) => {
      if (e.isIntersecting && !timer) timer = setInterval(() => setActive((a) => (a + 1) % asks.length), 4200)
      if (!e.isIntersecting && timer) { clearInterval(timer); timer = undefined }
    }, { threshold: 0.25 })
    if (box.current) io.observe(box.current)
    return () => { io.disconnect(); if (timer) clearInterval(timer) }
  }, [auto, asks.length])

  const pick = (v: unknown) => { setAuto(false); setActive(Number(v)) }
  const a = asks[active]
  // A translation that lost its {category} token still names the aisle.
  const seeTemplate = tr('See {category} on eno.vn', 'Xem {category} trên eno.vn')
  const seeLabel = seeTemplate.includes('{category}') ? seeTemplate.replace('{category}', a.catName) : [seeTemplate, a.catName].join(' · ')
  return (
    <div ref={box} onPointerEnter={() => setAuto(false)} onFocusCapture={() => setAuto(false)} className="grid items-start gap-8 lg:grid-cols-[0.9fr_1.1fr]">
      <Tabs value={active} onValueChange={pick} orientation="vertical">
        <TabsList variant="line" className="flex h-auto w-full flex-col items-stretch gap-1 bg-transparent p-0" aria-label={tr('Example questions', 'Câu hỏi ví dụ')}>
          {asks.map((x, i) => (
            <TabsTrigger
              key={x.cat}
              value={i}
              className="h-auto justify-start gap-3 rounded-xl px-3.5 py-3 text-left text-sm whitespace-normal text-body after:hidden hover:bg-card data-active:bg-card data-active:font-bold data-active:text-ink data-active:shadow-sm"
            >
              <Search className="size-4 shrink-0 text-brand" aria-hidden />
              <span className="min-w-0">{x.q}</span>
            </TabsTrigger>
          ))}
        </TabsList>
      </Tabs>

      <div className="overflow-hidden rounded-3xl border border-border bg-card shadow-xl" aria-live={auto ? 'off' : 'polite'}>
        <div className="flex items-center gap-2.5 border-b border-border px-5 py-3.5">
          <span className="flex size-8 items-center justify-center rounded-full bg-brand text-primary-foreground"><Sparkles className="size-4" aria-hidden /></span>
          <p className="text-sm font-bold text-ink">{tr('AI assistant, connected to eno', 'Trợ lý AI, kết nối với eno')}</p>
          <span className="ml-auto rounded-full bg-tint px-2.5 py-1 text-t-meta text-body">{tr('Illustration', 'Minh hoạ')}</span>
        </div>
        <div className="space-y-4 p-5 sm:p-6">
          <p className="ml-auto w-fit max-w-[85%] rounded-2xl rounded-br-md bg-brand px-4 py-2.5 text-sm text-primary-foreground">{a.q}</p>
          <div className="max-w-[92%] rounded-2xl rounded-tl-md bg-tint px-4 py-3 text-sm text-ink">
            {tr('Here is what local sellers on eno have. Each listing opens the seller’s page, where you can message them in your own language.', 'Đây là những gì người bán địa phương trên eno đang có. Mỗi tin mở trang người bán, nơi bạn nhắn tin bằng ngôn ngữ của mình.')}
          </div>
          <a href={`${apex}/c/${a.cat}`} className="group flex items-center gap-4 rounded-2xl border border-border bg-background p-3 transition-shadow hover:shadow-md">
            <span className="flex size-20 shrink-0 items-center justify-center rounded-xl bg-tint p-2 sm:size-24" aria-hidden>
              <Render key={a.pic} name={a.pic} cssWidth="88px" className="block size-full" fit />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-t-meta text-ink-4">{tr('Listings from local sellers', 'Tin đăng từ người bán địa phương')}</span>
              <span className="mt-0.5 block text-base font-bold text-ink">{a.catName}</span>
              <span className="mt-1 flex items-center gap-1 text-sm font-bold text-brand">
                {seeLabel}
                <ArrowRight className="size-4 transition-transform group-hover:translate-x-0.5" aria-hidden />
              </span>
            </span>
          </a>
        </div>
      </div>
    </div>
  )
}
