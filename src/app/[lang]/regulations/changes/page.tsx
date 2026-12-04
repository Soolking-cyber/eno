/** Like /regulations: the page prints the version in force, so it is never frozen at build time. */
export const revalidate = 3600

import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import { SITE_NAME } from '@/lib/edition'
import { changeLogPath } from '../change-log'
import { ChangeLogPage } from '../change-log-page'

/** Article 17 of the Quy chế in full, oldest amendment first (change-log.ts says why it has its own page). */
export const metadata: Metadata = withShare({
  title: `Lịch sử sửa đổi Quy chế | Regulations change history | ${SITE_NAME}`,
  description: `Điều 17 Quy chế hoạt động ${SITE_NAME}: mọi lần sửa đổi, bổ sung. Every amendment of the operating regulations of ${SITE_NAME}.`,
  alternates: { canonical: changeLogPath(1) },
})

export default function RegulationsChangesPage() {
  return <ChangeLogPage n={1} />
}
