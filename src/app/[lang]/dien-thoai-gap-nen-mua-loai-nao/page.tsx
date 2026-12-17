import type { Metadata } from 'next'
import { PhoneGuidePage, phoneGuideMetadata } from '@/components/marketplace/phone-guide'

/**
 * ĐIỆN THOẠI GẬP NÊN MUA LOẠI NÀO — the Vietnamese half.
 *
 * ⛔ SAME CAUTION AS THE ENGLISH PAGE AND FOR THE SAME REASON: no durability claim can be made
 * truthfully about a phone that launched days ago, so none is made in either direction. ⚠️ What
 * differs is the frame — this reader is comparing against a Galaxy Fold they can already buy
 * discounted in any chain, and is asking about bảo hành rơi vỡ and giá thay màn, not about whether
 * to carry the phone home on a plane.
 *
 * THE WORDS ARE DATA SINCE 2026-12-17: src/content/phone-guides/dien-thoai-gap-nen-mua-loai-nao.json, rendered by
 * src/components/marketplace/phone-guide.tsx (step 1 of the phone-guides plan). The notes above are about those words; this file
 * keeps what is not words.
 */

const SLUG = 'dien-thoai-gap-nen-mua-loai-nao'

export const metadata: Metadata = phoneGuideMetadata(SLUG)

export default function DienThoaiGapNenMuaLoaiNaoPage() {
  return <PhoneGuidePage slug={SLUG} />
}
