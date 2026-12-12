'use client'

import { useEffect, useId, useMemo, useState } from 'react'
import { useRouter } from 'next/navigation'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Radio, RadioDot, RadioGroup } from '@/components/ui/radio-group'
import { Textarea } from '@/components/ui/textarea'
import { SelectField } from '@/components/marketplace/rent-tool-fields'
import { localizedHref } from '@/lib/lang-pinned'
import { CONDITION_CHOICES } from '@/lib/listing-condition'
import { buildHandoff, saveHandoff, type HandoffError } from '@/lib/price-handoff'
import { MAX_ONE_OFF_VND, readMoney } from '@/lib/rent-tools/calc'
import { TAXONOMY, isPostableCategory } from '@/lib/taxonomy'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'

/**
 * "Sell it" beside the asking-price calculator (task 17): the seller may use a figure the calculator suggests or type their own,
 * CONFIRM it, and carry it to the post form, or skip straight to the form. Direct posting (/post) is never behind this.
 * What is carried is src/lib/price-handoff.ts: confirmed values only, kept on this device, nothing in the URL.
 * ⛔ The suggestion is arithmetic on what the seller typed, not a market price, and nothing here reads a photo or states that
 * the seller owns the item or that it is genuine: the form that follows asks for photos, area, defects and the contact.
 */
type Pick = 'asking' | 'lowest' | 'other'

/** The aisles a second-hand sale usually belongs to; electronics also offers the two most common kinds. */
const KINDS: readonly { value: string; category: string; sub?: string }[] = [
  { value: 'electronics/phones-tablets', category: 'electronics', sub: 'phones-tablets' },
  { value: 'electronics/laptops-pcs', category: 'electronics', sub: 'laptops-pcs' },
  { value: 'electronics', category: 'electronics' },
  { value: 'furniture-appliances', category: 'furniture-appliances' },
  { value: 'fashion-beauty', category: 'fashion-beauty' },
  { value: 'baby-kids', category: 'baby-kids' },
  { value: 'sports', category: 'sports' },
  { value: 'books-stationery', category: 'books-stationery' },
]

export function SellFromPrice({ asking, lowest }: { asking: number | null; lowest: number | null }) {
  const { tr, lang } = useLanguage()
  const locale = moneyLocale(lang)
  const uid = useId()
  const router = useRouter()
  const [pick, setPick] = useState<Pick | ''>('')
  const [other, setOther] = useState('')
  const [title, setTitle] = useState('')
  const [kind, setKind] = useState('')
  const [condition, setCondition] = useState('')
  const [defects, setDefects] = useState('')
  const [confirmed, setConfirmed] = useState(false)
  const [error, setError] = useState<HandoffError | 'storage' | null>(null)
  // ⛔ A confirmation covers the values the seller saw when ticking: any change to one of them (or to the calculator's figures) un-ticks it.
  const edited = <T,>(set: (v: T) => void) => (v: T) => { set(v); setConfirmed(false) }
  useEffect(() => { setConfirmed(false) }, [asking, lowest])

  const kinds = useMemo(() => KINDS.flatMap((k) => {
    const cat = TAXONOMY.find((c) => c.slug === k.category)
    if (!cat || !isPostableCategory(cat.slug)) return []
    const sub = k.sub ? cat.subcategories.find((s) => s.slug === k.sub) : undefined
    if (k.sub && !sub) return []
    const name = (x: { name: string; nameVi: string }) => tr(x.name, x.nameVi)
    return [{ value: k.value, label: sub ? `${name(cat)} › ${name(sub)}` : name(cat) }]
  }), [tr])

  const otherRead = readMoney(other, { max: MAX_ONE_OFF_VND })
  const amount = pick === 'asking' ? asking : pick === 'lowest' ? lowest : pick === 'other' && otherRead.ok ? otherRead.value : null
  const chosenKind = KINDS.find((k) => k.value === kind)
  const ready = !!amount && amount > 0 && !!chosenKind && !!condition && title.trim().length >= 3 && confirmed

  const money = (n: number) => formatMoneyFull(n, '₫', locale)
  const dong = (n: number | null) => (n && n > 0 ? money(n) : tr('Cannot compute with these figures', 'Không tính được với các số này'))
  const postHref = localizedHref('/post', lang)

  const go = () => {
    const built = buildHandoff({ price: amount, condition, categorySlug: chosenKind?.category, subcategorySlug: chosenKind?.sub, title, defects, lang, confirmed }, Date.now())
    if (!built.ok) { setError(built.error); return }
    // No storage (a private window): say so rather than send them on with nothing carried.
    if (!saveHandoff(built.handoff)) { setError('storage'); return }
    router.push(`${postHref}${postHref.includes('?') ? '&' : '?'}from=price`)
  }

  const errText = error === 'storage'
    ? tr('This browser will not keep the price for the next page. Post directly and type it there.', 'Trình duyệt này không giữ được giá cho trang sau. Hãy đăng trực tiếp và nhập giá ở đó.')
    : error === 'bad_price' ? tr('Choose an amount, or type your own in whole đồng.', 'Hãy chọn một mức giá, hoặc nhập giá của bạn bằng đồng.')
    : error ? tr('Check the item name, kind and condition, then confirm.', 'Kiểm tra tên món đồ, loại và tình trạng, rồi xác nhận.')
    : null

  const radio = (id: Pick, label: string, value: number | null) => (
    <Radio key={id} value={id} disabled={id !== 'other' && !(value && value > 0)} className="justify-start gap-2 whitespace-normal rounded-lg py-1 text-base text-foreground">
      <RadioDot />
      <span>{label}{id !== 'other' ? `: ${dong(value)}` : ''}</span>
    </Radio>
  )

  return (
    <section className="mt-6 rounded-xl border border-line-strong p-4" aria-labelledby={`${uid}-h`}>
      <h2 id={`${uid}-h`} className="text-lg font-bold text-foreground">{tr('Ready to sell it?', 'Sẵn sàng bán món đồ này?')}</h2>
      <p className="mt-1 text-base text-body">
        {tr('Use a price from above or your own, confirm it, and carry it to the posting form. You can still change everything there, and you can skip this and post directly.',
          'Dùng một mức giá ở trên hoặc giá của bạn, xác nhận rồi chuyển sang biểu mẫu đăng tin. Bạn vẫn sửa được mọi thứ ở đó, và có thể bỏ qua bước này để đăng trực tiếp.')}
      </p>
      <p id={`${uid}-amount-label`} className="mt-4 text-sm font-bold text-foreground">{tr('Asking price (VND, ₫)', 'Giá rao bán (VND, ₫)')}</p>
      <RadioGroup value={pick} onValueChange={edited((v: string) => setPick(v as Pick))} aria-labelledby={`${uid}-amount-label`} className="mt-1 flex flex-col gap-2">
        {radio('asking', tr('Suggested asking price', 'Giá rao bán đề xuất'), asking)}
        {radio('lowest', tr('Lowest acceptable price', 'Giá thấp nhất nên nhận'), lowest)}
        {radio('other', tr('Another amount', 'Mức giá khác'), null)}
        {pick === 'other' && (
          <div className="ml-6">
            <Label htmlFor={`${uid}-other`} className="text-sm font-bold text-foreground">{tr('Your amount in đồng', 'Số tiền của bạn (đồng)')}</Label>
            <Input id={`${uid}-other`} inputMode="numeric" value={other} onChange={(e) => edited(setOther)(e.target.value)} className="mt-1 w-full" aria-invalid={!!other && !otherRead.ok} />
            {other && !otherRead.ok && <p role="alert" className="mt-1 text-t-meta text-body">{tr('Enter an amount in đồng, e.g. 7,500,000 or 7.5tr.', 'Nhập số tiền bằng đồng, ví dụ 7.500.000 hoặc 7,5tr.')}</p>}
          </div>
        )}
        <p className="text-t-meta text-body">{tr('The suggestion is arithmetic on the figures you typed, not a market price. Check similar listings before you post.', 'Mức đề xuất chỉ là phép tính từ số bạn nhập, không phải giá thị trường. Hãy xem các tin tương tự trước khi đăng.')}</p>
      </RadioGroup>
      <div className="mt-4 grid gap-4 sm:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-1.5 sm:col-span-2">
          <Label htmlFor={`${uid}-title`} className="text-sm font-bold text-foreground">{tr('What are you selling? (model and name)', 'Bạn bán gì? (tên và mẫu máy)')}</Label>
          <Input id={`${uid}-title`} value={title} maxLength={120} onChange={(e) => edited(setTitle)(e.target.value)} className="w-full" />
        </div>
        <SelectField id={`${uid}-kind`} label={tr('Kind of item', 'Loại món đồ')} value={kind} onChange={edited(setKind)} choices={kinds} />
        <SelectField id={`${uid}-cond`} label={tr('Condition', 'Tình trạng')} value={condition} onChange={edited(setCondition)} choices={CONDITION_CHOICES.map((c) => ({ value: c.value, label: tr(c.label, c.labelVi) }))} />
        <div className="flex min-w-0 flex-col gap-1.5 sm:col-span-2">
          <Label htmlFor={`${uid}-def`} className="text-sm font-bold text-foreground">{tr('Defects buyers should know about (optional)', 'Lỗi người mua nên biết (không bắt buộc)')}</Label>
          <Textarea id={`${uid}-def`} value={defects} maxLength={500} onChange={(e) => edited(setDefects)(e.target.value)} className="w-full" rows={3} />
        </div>
      </div>
      <p className="mt-3 text-t-meta text-body">{tr('Next page: photos, the area and your contact details. Only the figures you confirm here are kept on this device for that page; nothing is sent.', 'Trang sau: ảnh, khu vực và thông tin liên hệ. Chỉ những thông tin bạn xác nhận ở đây được giữ trên thiết bị này cho trang đó; không gửi đi đâu.')}</p>
      <label className="mt-3 flex items-start gap-2 text-base text-foreground">
        <Checkbox checked={confirmed} onChange={setConfirmed} />
        <span>{tr('I confirm the price, condition and defects are mine to state. I will check them again on the next page.', 'Tôi xác nhận giá, tình trạng và lỗi do tôi khai. Tôi sẽ kiểm tra lại ở trang sau.')}</span>
      </label>
      {errText && <p role="alert" className="mt-2 text-base font-semibold text-foreground">{errText}</p>}
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <Button type="button" variant="cta" onClick={go} disabled={!ready} className="h-auto cursor-pointer rounded-xl px-6 py-2.5">{tr('Continue to post with this price', 'Tiếp tục đăng với giá này')}</Button>
        <a href={postHref} className="text-base text-foreground underline underline-offset-2">{tr('Skip: post without the price helper', 'Bỏ qua: đăng không cần công cụ định giá')}</a>
      </div>
    </section>
  )
}
