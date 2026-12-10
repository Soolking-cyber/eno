'use client'

import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { IconButton } from '@/components/ui/icon-button'
import { Rows3 } from '@/components/ui/icons'

/**
 * The header's ☰ below `lg`, where the section links do not fit (review 12-10: on a phone the page had no menu and no Sign in).
 * ui/dropdown-menu: a bottom sheet on a phone, a popup from `sm` up. Each row is a real link (a section on this page, or Sign in
 * on eno.vn), so a plain tap goes there and the sheet lets go of its Back step first (the primitive's own rule for links).
 */
export function UcpMenu({ links, label }: { links: [string, string][]; label: string }) {
  return (
    <div className="lg:hidden">
      <DropdownMenu>
        <DropdownMenuTrigger render={<IconButton aria-label={label} className="size-11 text-ink hover:bg-tint" />}>
          <Rows3 className="size-5" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" sheetTitle={label} className="min-w-52">
          {links.map(([href, text]) => (
            <DropdownMenuItem key={href} render={<a href={href} />} className="min-h-12 px-4 py-3 text-base font-normal last:font-bold focus-visible:outline-ring">{text}</DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  )
}
