'use client'

import { useEffect } from 'react'
import { captureFirstTouch } from '@/lib/attribution'
import { beaconLanding, beaconRevoke } from '@/lib/outcome-beacon'
import { hasAnalyticsConsent } from '@/lib/consent'

// Captures first-touch acquisition attribution on the visitor's first landing.
// Runs in a mount effect (after paint): a few synchronous cookie reads/writes, no
// network, no third-party JS — so it never competes with hydration/LCP. Renders
// nothing. Pairs with <AnalyticsTags/> in the root layout.
export function AttributionCapture() {
  useEffect(() => {
    captureFirstTouch()
    beaconLanding() // outcome session (task 08): consent-gated inside, once per tab
    // Consent granted after landing → promote the sessionStorage-staged value; withdrawn → delete the outcome session.
    const onConsent = () => { captureFirstTouch(); if (hasAnalyticsConsent()) beaconLanding(); else beaconRevoke() }
    window.addEventListener('eno:consent', onConsent)
    return () => window.removeEventListener('eno:consent', onConsent)
  }, [])
  return null
}
