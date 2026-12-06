import type { Metadata } from 'next'
import { SITE_NAME } from '@/lib/edition'
import { guideDates, marketplaceGuideAlternates } from '@/lib/expat-guides'
import { VehicleHub, VEHICLE_HUB_SLUGS } from '@/components/marketplace/vehicle-hub'
import { loadVehicleHub } from '@/lib/vehicle-hubs'
import { carHubDescription, carHubTitle } from '@/lib/vehicle-hub-meta'
import { withinResult } from '@/lib/site-identity'

/**
 * Thuê xe tự lái TP.HCM (Vietnamese half) — see src/components/marketplace/vehicle-hub.tsx for what this page is and why.
 * ⚠️ AN ORDINARY `page.tsx`, so it builds on both editions like every marketplace guide; the forum
 * build self-canonicalises and no forum surface links to it (footer + /c/rentals gate on IS_SERVICES).
 */
const SLUG = VEHICLE_HUB_SLUGS.car.vi

// Live counts and prices: an hour, like the other inventory-backed landing pages.
export const revalidate = 3600

export async function generateMetadata(): Promise<Metadata> {
  const data = await loadVehicleHub('car')
  return {
    // Within a result (withinResult: past 580 px, so its head — Seobility crawl 7 "title too long").
    // No word twice and every word in the page's text (Seobility crawl 10: "Thuê" and "Xe" twice; "4–7" nowhere on the page,
    // whose seat chips read 4, 5 and 7).
    title: withinResult(`${carHubTitle(data, 'vi', 'Thuê Xe Tự Lái TP.HCM: Giá Theo Ngày, 4, 5 Và 7 Chỗ')} | ${SITE_NAME}`, '').title,
    // Answer first: the day prices the page prints (src/lib/vehicle-hub-meta.ts), else the old wording.
    description: carHubDescription(data, 'vi', 'Xe ô tô tự lái cho thuê tại TP.HCM từ các cửa hàng cho thuê xe trên một trang — giá thuê theo ngày cho xe 4–5 chỗ và 7 chỗ, xe ở quận nào và cách đặt xe.'),
    alternates: marketplaceGuideAlternates(SLUG),
    // ⛔ NOTHING LIVE = NOTHING TO INDEX. Computed, so it lifts itself when stock returns.
    ...(data.total === 0 ? { robots: { index: false, follow: true } } : {}),
  }
}

export default async function Page() {
  return <VehicleHub data={await loadVehicleHub('car')} lang="vi" {...guideDates('thue-xe-tu-lai-tphcm')} />
}
