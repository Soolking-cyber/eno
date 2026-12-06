'use client'

import { useState } from 'react'
import { useRouter } from 'next/navigation'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'

/**
 * Signs this browser out and opens the sign-in page, which returns to `next` (a same-origin path; the sign-in page
 * sanitizes it again). For the consent screen, when the app asked for another account (src/lib/api/oauth-login-hint.ts).
 */
export function SwitchAccountButton({ next }: { next: string }) {
  const { signOut } = useAuth()
  const router = useRouter()
  const { tr } = useLanguage()
  const [busy, setBusy] = useState(false)
  return (
    <Button
      type="button"
      variant="cta"
      loading={busy}
      onClick={async () => {
        setBusy(true)
        // Only once signed out: a session that survived would send /signin straight back here, in a loop.
        try { await signOut({ scope: 'local' }) } catch { setBusy(false); return }
        router.replace(`/signin?next=${encodeURIComponent(next)}`)
      }}
    >
      {tr('Switch account', 'Đổi tài khoản')}
    </Button>
  )
}
