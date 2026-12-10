'use client'

import { useEffect } from 'react'
import { markStaffBrowser } from '@/lib/analytics-exclude'

/** Rendered by the admin layout for a signed-in admin only: this browser stops counting in GA (src/lib/analytics-exclude.ts). */
export function StaffBrowserMark() {
  useEffect(() => {
    markStaffBrowser()
    window.dispatchEvent(new Event('eno:consent'))
  }, [])
  return null
}
