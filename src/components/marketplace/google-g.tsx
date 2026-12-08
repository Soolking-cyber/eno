/**
 * Google's four-colour "G" — the mark on Google's own sign-in buttons. Its colours are Google's brand colours, so they are
 * literal fills, not theme tokens. Used where eno hands the reader to Google: "Continue with Google" (sign-in-form.tsx) and
 * "Remove ads: add eno.vn to Google favorites" (adsense-slot.tsx, google-favorites.tsx — owner, 2026-12-08: "change the remove ads
 * icon to googles icon so it looks credible and trustworthy like googles official button"; Google lets publishers design their
 * own preferred-source badge). ⛔ On a coloured surface it sits on a white disc (GoogleGDisc): its blue would vanish on eno's blue.
 */
export function GoogleG({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" aria-hidden="true"><path fill="#4285F4" d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.76h3.56c2.08-1.92 3.28-4.74 3.28-8.09Z"/><path fill="#34A853" d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.56-2.76c-.98.66-2.23 1.06-3.72 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84A11 11 0 0 0 12 23Z"/><path fill="#FBBC05" d="M5.84 14.1a6.6 6.6 0 0 1 0-4.2V7.06H2.18a11 11 0 0 0 0 9.88l3.66-2.84Z"/><path fill="#EA4335" d="M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1 7.7 1 3.99 3.47 2.18 7.06l3.66 2.84c.87-2.6 3.3-4.52 6.16-4.52Z"/></svg>
  )
}

/** The G on a white disc, for a brand-coloured button (the "Remove ads" pill, the favorites page's button). */
export function GoogleGDisc({ className }: { className?: string }) {
  return (
    <span aria-hidden="true" className={['flex size-5 shrink-0 items-center justify-center rounded-full bg-white', className].filter(Boolean).join(' ')}>
      <GoogleG className="size-3.5" />
    </span>
  )
}
