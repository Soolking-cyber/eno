'use client'

import { useEffect, useRef, useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ArrowRight, Bot, Search } from '@/components/ui/icons'
import { Render, type RenderName } from './renders'

/**
 * "Someone asks. A local shop answers." — eight questions people ask an AI assistant about Vietnam, each over an isometric
 * tile (pre-rendered, scripts/ucp/render-3d.mjs) that lifts when its question is picked, a ring spreading under it. The
 * answer panel is an ILLUSTRATION (it says so): it shows how an assistant connected to eno answers, and links the real
 * category on eno.vn. It walks through the questions by itself until someone picks one, only while it is on screen, and
 * never under reduced motion.
 */
type Ask = { tile: RenderName; q: string; cat: string; catName: string }

// Bottom-centre of tile i on a 4 × 2 isometric board, in units of the tile width (--w).
const COL = (i: number) => i % 4
const ROW = (i: number) => Math.floor(i / 4)

export function Plaza({ apex }: { apex: string }) {
  const { tr } = useLanguage()
  const asks: Ask[] = [
    { tile: 'tile-0', q: tr('A 2-bedroom apartment in Thao Dien under 20 million a month', 'Căn hộ 2 phòng ngủ ở Thảo Điền dưới 20 triệu/tháng'), cat: 'rentals', catName: tr('Rentals', 'Cho thuê') },
    { tile: 'tile-1', q: tr('A used iPhone 15 in Hanoi, unlocked, under 15 million', 'iPhone 15 cũ ở Hà Nội, quốc tế, dưới 15 triệu'), cat: 'electronics', catName: tr('Electronics', 'Điện tử') },
    { tile: 'tile-2', q: tr('A scooter to rent for a month in Da Nang', 'Thuê xe máy một tháng ở Đà Nẵng'), cat: 'vehicles', catName: tr('Vehicles', 'Xe cộ') },
    { tile: 'tile-3', q: tr('A second-hand sofa I can pick up in Thu Duc this weekend', 'Sofa cũ có thể lấy ở Thủ Đức cuối tuần này'), cat: 'furniture-appliances', catName: tr('Home', 'Nhà cửa') },
    { tile: 'tile-4', q: tr('English teaching jobs in Ho Chi Minh City', 'Việc làm dạy tiếng Anh ở TP.HCM'), cat: 'jobs', catName: tr('Jobs', 'Việc làm') },
    { tile: 'tile-5', q: tr('Robusta beans wholesale, 60 kg bags, from Dak Lak', 'Cà phê Robusta sỉ, bao 60 kg, từ Đắk Lắk'), cat: 'food-drink', catName: tr('Food', 'Thực phẩm') },
    { tile: 'tile-6', q: tr('Moving sale: furniture leaving Saigon this month', 'Thanh lý đồ chuyển nhà ở Sài Gòn tháng này'), cat: 'moving-sale', catName: tr('Moving sales', 'Thanh lý chuyển nhà') },
    { tile: 'tile-7', q: tr('Someone to clean my air conditioner in Binh Thanh', 'Thợ vệ sinh máy lạnh ở Bình Thạnh'), cat: 'services', catName: tr('Services', 'Dịch vụ') },
  ]
  const [active, setActive] = useState(0)
  const [auto, setAuto] = useState(true)
  const box = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!auto || typeof window === 'undefined' || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    let visible = false
    let timer: ReturnType<typeof setInterval> | undefined
    const io = new IntersectionObserver(([e]) => {
      visible = e.isIntersecting
      if (visible && !timer) timer = setInterval(() => setActive((a) => (a + 1) % 8), 4200)
      if (!visible && timer) { clearInterval(timer); timer = undefined }
    }, { threshold: 0.25 })
    if (box.current) io.observe(box.current)
    return () => { io.disconnect(); if (timer) clearInterval(timer) }
  }, [auto])

  const pick = (v: unknown) => { setAuto(false); setActive(Number(v)) }
  const a = asks[active]
  return (
    // Pointing at it or focusing inside it stops the tour for good (WCAG 2.2.2), as a pick does.
    <div ref={box} onPointerEnter={() => setAuto(false)} onFocusCapture={() => setAuto(false)} className="grid items-center gap-10 lg:grid-cols-[1.1fr_1fr]">
      <div className="relative mx-auto w-full [--w:clamp(92px,25vw,150px)]" style={{ height: 'calc(var(--w) * 2.4)', maxWidth: 'calc(var(--w) * 3.3)' }} aria-hidden>
        <div className="ucp-dots absolute inset-[-10%]" />
        <span className="ucp-ring" style={ringAt(active)} />
        <span className="ucp-ring" style={ringAt(active)} />
        {asks.map((x, i) => (
          <div
            key={x.tile}
            className="ucp-tile"
            data-active={i === active}
            style={{
              left: `calc(50% + ${COL(i) - ROW(i) - 1} * var(--w) * 0.54)`,
              top: `calc(var(--w) * 1.22 + ${COL(i) + ROW(i)} * var(--w) * 0.27)`,
              width: 'var(--w)',
              zIndex: 10 + COL(i) + ROW(i),
            }}
          >
            <Render name={x.tile} cssWidth="150px" />
          </div>
        ))}
      </div>

      <div>
        <Tabs value={active} onValueChange={pick} orientation="vertical" className="gap-4">
          <TabsList variant="line" className="flex h-auto w-full flex-col items-stretch gap-1 rounded-2xl bg-transparent p-0" aria-label={tr('Example questions', 'Câu hỏi ví dụ')}>
            {asks.map((x, i) => (
              <TabsTrigger
                key={x.tile}
                value={i}
                className="h-auto justify-start gap-2.5 rounded-xl px-3 py-2.5 text-left text-sm whitespace-normal text-body after:hidden data-active:font-bold data-active:text-brand"
              >
                <Search className="size-4 shrink-0 text-ink-4" aria-hidden />
                <span className="min-w-0">{x.q}</span>
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <div className="mt-4 rounded-2xl border border-border bg-card p-4 shadow-sm" aria-live={auto ? 'off' : 'polite'}>
          <p className="text-t-meta text-ink-4">{tr('Illustration: an AI assistant connected to eno', 'Minh hoạ: trợ lý AI kết nối với eno')}</p>
          <p className="mt-3 ml-auto w-fit max-w-[85%] rounded-2xl rounded-br-lg bg-brand px-3.5 py-2 text-sm text-primary-foreground">{a.q}</p>
          <div className="mt-3 flex items-start gap-2.5">
            <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-tint text-ink"><Bot className="size-4" aria-hidden /></span>
            <div className="min-w-0 rounded-2xl rounded-tl-lg bg-tint px-3.5 py-2.5 text-sm text-ink">
              {tr('I searched eno for listings from local sellers in Vietnam. Each result opens the seller’s page, where you can message them in your own language.', 'Tôi đã tìm trên eno các tin đăng từ người bán tại Việt Nam. Mỗi kết quả mở trang của người bán, nơi bạn nhắn tin bằng ngôn ngữ của mình.')}
              <a href={`${apex}/c/${a.cat}`} className="mt-2 flex items-center gap-1 font-bold text-brand">
                {tr('See {category} on eno.vn', 'Xem {category} trên eno.vn').replace('{category}', a.catName)}
                <ArrowRight className="size-4" aria-hidden />
              </a>
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

/** The ring sits on the ground under tile i's slab (a little above the tile's bottom point). */
function ringAt(i: number): React.CSSProperties {
  return {
    left: `calc(50% + ${COL(i) - ROW(i) - 1} * var(--w) * 0.54)`,
    top: `calc(var(--w) * 1.22 + ${COL(i) + ROW(i)} * var(--w) * 0.27 - var(--w) * 0.26)`,
    width: 'calc(var(--w) * 1.5)',
    height: 'calc(var(--w) * 1.5)',
    zIndex: 5,
  }
}
