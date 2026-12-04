export const revalidate = 3600
// Only the parts there are: /regulations/changes/1 is /regulations/changes, and any other number is a 404 (the page's own check). Not
// `dynamicParams = false`, which would also cut the `[lang]` variants a parent does not list.

import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import { SITE_NAME } from '@/lib/edition'
import { notFound } from 'next/navigation'
import { changeLogParts, changeLogPath } from '../../change-log'
import { ChangeLogPage } from '../../change-log-page'

type Props = { params: Promise<{ part: string }> }

/** 2 up to the number of pages, written plainly: '02', '2e0' and '1' are not addresses of a page. */
const validPart = (part: string) => /^[1-9]\d*$/.test(part) && Number(part) >= 2 && Number(part) <= changeLogParts().length

export function generateStaticParams() {
  return changeLogParts().slice(1).map((_, i) => ({ part: String(i + 2) }))
}

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { part } = await params
  if (!validPart(part)) return {}
  return withShare({
    title: `Lịch sử sửa đổi Quy chế, trang ${part} | Regulations change history, page ${part} | ${SITE_NAME}`,
    description: `Điều 17 Quy chế hoạt động ${SITE_NAME}, trang ${part}. Amendments of the operating regulations of ${SITE_NAME}, page ${part}.`,
    alternates: { canonical: changeLogPath(Number(part)) },
  })
}

export default async function RegulationsChangesPartPage({ params }: Props) {
  const { part } = await params
  if (!validPart(part)) notFound()
  return <ChangeLogPage n={Number(part)} />
}
