'use client'

import { useEffect, useState } from 'react'
import { usePicker, StableText } from './picker'
import { useLanguage } from '@/context/language-context'
import { Carousel, CarouselContent, CarouselItem, CarouselNext, CarouselPrevious, type CarouselApi } from '@/components/ui/carousel'
import { Button } from '@/components/ui/button'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Photo, type PhotoName } from './renders'

type Slide = { pic: PhotoName; name: string; line: string }

export function AskCarousel() {
  const { tr } = useLanguage()
  const slides: Slide[] = [
    { pic: 'buy-coffee', name: tr('Coffee', 'Cà phê'), line: tr('A café owner asks for Robusta by the 60 kg bag. eno finds wholesalers who list on eno, and the buyer asks them for a price.', 'Chủ quán hỏi mua Robusta theo bao 60 kg. eno tìm nhà bán sỉ đăng tin trên eno, và người mua hỏi giá trực tiếp.') },
    { pic: 'buy-crafts', name: tr('Crafts', 'Thủ công'), line: tr('Someone asks for silk lanterns and Bát Tràng vases for a new shop. eno finds the makers, and the buyer messages them.', 'Ai đó tìm đèn lồng lụa và bình gốm Bát Tràng cho cửa hàng mới. eno tìm người làm, và người mua nhắn tin cho họ.') },
    { pic: 'buy-moto', name: tr('Vehicles', 'Xe cộ'), line: tr('A visitor asks for a scooter and a helmet for a month in Da Nang. eno finds the rental shops, and they arrange it directly.', 'Du khách cần thuê xe máy và mũ bảo hiểm một tháng ở Đà Nẵng. eno tìm cửa hàng cho thuê, và hai bên thoả thuận trực tiếp.') },
    { pic: 'buy-phones', name: tr('Electronics', 'Điện tử'), line: tr('Someone asks for a used iPhone 15, unlocked, under 15 million. eno returns the phones that fit, and the buyer asks the seller.', 'Ai đó tìm iPhone 15 cũ, bản quốc tế, dưới 15 triệu. eno trả về các máy phù hợp, và người mua hỏi người bán.') },
    { pic: 'buy-home', name: tr('Rentals', 'Cho thuê'), line: tr('A family asks for two bedrooms near District 7. eno finds the listings, and they message the landlord in their own language.', 'Một gia đình tìm căn hai phòng ngủ gần Quận 7. eno tìm các tin phù hợp, và họ nhắn chủ nhà bằng ngôn ngữ của mình.') },
    { pic: 'buy-fashion', name: tr('Fashion', 'Thời trang'), line: tr('Someone asks for a silk áo dài made to measure. eno finds the tailors, and the buyer asks about sizes in their language.', 'Ai đó tìm áo dài lụa may đo. eno tìm thợ may, và người mua hỏi số đo bằng ngôn ngữ của mình.') },
  ]
  const [api, setApi] = useState<CarouselApi>()
  const [on, setOn] = useState(0)
  const picker = usePicker(2500, () => api?.scrollNext())
  useEffect(() => {
    if (!api) return
    const sync = () => setOn(api.selectedScrollSnap())
    sync()
    api.on('select', sync).on('reInit', sync)
    const viewport = api.rootNode()
    let last = 0, distance = 0, moved = false
    const wheel = (event: WheelEvent) => {
      if (event.ctrlKey || Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return
      event.preventDefault()
      if (event.timeStamp - last > 180) { distance = 0; moved = false }
      last = event.timeStamp
      distance += event.deltaX * (event.deltaMode === 1 ? 16 : 1)
      if (moved || Math.abs(distance) < 28) return
      moved = true
      if (distance > 0) api.scrollNext()
      else api.scrollPrev()
    }
    viewport.addEventListener('wheel', wheel, { passive: false })
    return () => {
      api.off('select', sync).off('reInit', sync)
      viewport.removeEventListener('wheel', wheel)
    }
  }, [api])
  return (
    <div {...picker.props}>
      <Tabs value={on} onValueChange={(v) => api?.scrollTo(Number(v))}>
        <TabsList className="h-auto flex-wrap justify-start gap-2 bg-transparent p-0" aria-label={tr('Aisles', 'Danh mục')}>
          {slides.map((x, i) => (
            <TabsTrigger key={x.pic} value={i} className="ucp-pill">{x.name}{picker.progress(i === on)}</TabsTrigger>
          ))}
        </TabsList>
      </Tabs>
      <Carousel setApi={setApi} opts={{ align: 'center', loop: true, duration: picker.still ? 0 : 28 }} className="mt-8">
        <CarouselContent className="-ml-4" viewportClassName="ucp-peek">
          {slides.map((x, i) => (
            <CarouselItem key={x.pic} className="basis-[86%] pl-4 lg:basis-[79%]">
              <Button type="button" variant="bare" size="none" tabIndex={-1} aria-label={x.name} onClick={() => api?.scrollTo(i)} className="ucp-aisle-art block w-full overflow-hidden">
                <Photo name={x.pic} cssWidth="(min-width: 1320px) 1040px, 82vw" />
              </Button>
            </CarouselItem>
          ))}
        </CarouselContent>
        <div className="mt-6 flex flex-col gap-4 sm:flex-row sm:items-start sm:gap-10">
          <div className="w-40 shrink-0">
            <p className="ucp-h4 text-ink"><StableText values={slides.map(x => x.name)} active={on} /></p>
            <span className="ucp-sample mt-2">{tr('Illustration', 'Minh hoạ')}</span>
          </div>
          <p className="max-w-xl flex-1 text-lg text-body"><StableText values={slides.map(x => x.line)} active={on} /></p>
          <div className="flex gap-2 sm:ml-auto">
            <CarouselPrevious variant="outline" size="icon" className="static size-11 translate-none rounded-full" />
            <CarouselNext variant="outline" size="icon" className="static size-11 translate-none rounded-full" />
          </div>
        </div>
      </Carousel>
    </div>
  )
}
