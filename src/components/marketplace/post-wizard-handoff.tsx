'use client'

import { Button } from '@/components/ui/button'
import { Alert } from '@/components/ui/alert'
import { CONDITION_CHOICES } from '@/lib/listing-condition'
import { ASSISTANT_SOURCE, type PriceHandoff } from '@/lib/price-handoff'
import { formatMoneyFull, type MoneyLocale } from '@/lib/vnd'

/**
 * What the post form says about a price carried over from the asking-price calculator (src/lib/price-handoff.ts, task 17).
 *  · 'ask': the form restored the seller's own unfinished draft, so nothing was touched; the seller picks.
 *  · 'applied': the confirmed values are in the form; they are listed so the seller checks them (price, currency, condition,
 *    defects) — the area, photos and contact are still the form's own required steps.
 * Presentational: the wizard owns the state and the storage.
 */
export function PriceHandoffNotice({ mode, handoff, locale, onUse, onKeep, onDismiss, t }: {
  mode: 'ask' | 'applied'
  handoff: PriceHandoff
  locale: MoneyLocale
  onUse: () => void
  onKeep: () => void
  onDismiss: () => void
  t: (vi: string, en: string) => string
}) {
  const cond = CONDITION_CHOICES.find((c) => c.value === handoff.condition)
  const price = formatMoneyFull(handoff.price, '₫', locale)
  const byAssistant = handoff.source === ASSISTANT_SOURCE
  // Built as variables, outside t(): gen-ui-strings harvests literal pairs only.
  const line = `${price} · ${cond ? t(cond.labelVi, cond.label) : handoff.condition} · ${handoff.title}`
  return (
    <Alert role="status" appearance="flat" size="md" className="max-w-xl" title={byAssistant
      ? (mode === 'ask' ? t('Dùng nội dung trợ lý AI đã điền?', 'Use what your AI assistant filled in?') : t('Trợ lý AI của bạn đã điền', 'Filled in by your AI assistant'))
      : (mode === 'ask' ? t('Dùng giá từ công cụ định giá?', 'Use the price from the price helper?') : t('Đã điền từ công cụ định giá', 'Filled in from the price helper'))}>
      <span className="block text-sm">{line}</span>
      {mode === 'ask' ? (
        <>
          <span className="mt-1 block text-t-meta">{t('Bạn đang có bản nháp chưa đăng. Chọn dùng sẽ bắt đầu tin mới và thay toàn bộ bản nháp (mô tả, ảnh, giá, tình trạng, danh mục) bằng các giá trị này.', 'You have an unfinished draft. Using these starts a new listing and replaces the whole draft (description, photos, price, condition, category) with these values.')}</span>
          <span className="mt-1.5 flex flex-wrap items-center gap-x-6 gap-y-1">
            <Button variant="bare" size="none" type="button" onClick={onUse} className="relative text-sm font-bold text-accent-foreground hover:underline cursor-pointer tap-44">{byAssistant ? t('Dùng nội dung này', 'Use these details') : t('Dùng giá này', 'Use this price')}</Button>
            <Button variant="bare" size="none" type="button" onClick={onKeep} className="relative text-sm font-bold text-accent-foreground hover:underline cursor-pointer tap-44">{t('Giữ bản nháp của tôi', 'Keep my draft')}</Button>
          </span>
        </>
      ) : (
        <>
          <span className="mt-1 block text-t-meta">{byAssistant
            ? t('Hãy kiểm tra lại mọi thông tin, rồi thêm ảnh và khu vực.', 'Check every detail, then add photos and the area.')
            : handoff.defects?.trim()
            ? t('Hãy kiểm tra lại giá (VND), tình trạng và lỗi của món đồ (đã điền vào phần mô tả, bạn sửa được), rồi chọn khu vực. Giá chỉ là phép tính từ số bạn nhập, không phải giá thị trường.', 'Check the price (VND), the condition and the defects (placed in the description, where you can edit them), then set the area. The price is arithmetic on the figures you typed, not a market price.')
            : t('Hãy kiểm tra lại giá (VND) và tình trạng, ghi rõ lỗi của món đồ vào phần mô tả nếu có, rồi chọn khu vực. Giá chỉ là phép tính từ số bạn nhập, không phải giá thị trường.', 'Check the price (VND) and the condition, add any defects to the description, then set the area. The price is arithmetic on the figures you typed, not a market price.')}</span>
          <span className="mt-1.5 flex flex-wrap items-center gap-x-6 gap-y-1">
            <Button variant="bare" size="none" type="button" onClick={onDismiss} className="relative text-sm font-bold text-accent-foreground hover:underline cursor-pointer tap-44">{t('Đã hiểu', 'Got it')}</Button>
          </span>
        </>
      )}
    </Alert>
  )
}
