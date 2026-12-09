'use client'

import { useId } from 'react'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from '@/components/ui/dialog'
import { cn } from '@/lib/utils'
import { IntakeForm } from './intake-form'

/**
 * The page's one call to action, "Add my shop": siml's "Get started" button, which on eno opens the intake form (a shop's link
 * and an email or phone; staff import the products by hand) in a dialog over the page instead of leaving it. Every CTA on the
 * page is this component, so the ask is identical wherever someone decides.
 */
export function AddShop({ privacyHref, size = 'lg', className }: { privacyHref: string; size?: 'lg' | 'sm'; className?: string }) {
  const { tr } = useLanguage()
  const id = useId().replace(/[^a-zA-Z0-9_-]/g, '')
  return (
    <Dialog>
      <DialogTrigger render={<Button type="button" variant="cta" className={cn('ucp-btn', size === 'sm' && 'ucp-btn-sm', className)} />}>
        {tr('Add my shop', 'Thêm cửa hàng')}
      </DialogTrigger>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle className="text-t-h2">{tr('Add your shop to eno', 'Đưa cửa hàng của bạn lên eno')}</DialogTitle>
          <DialogDescription className="text-base text-body">
            {tr('Send your website, Facebook page or online shop and how to reach you. We import your products for free and you approve them before they go live.', 'Gửi website, trang Facebook hoặc gian hàng online và cách liên hệ. Chúng tôi nhập sản phẩm miễn phí, bạn duyệt trước khi tin được đăng.')}
          </DialogDescription>
        </DialogHeader>
        <IntakeForm privacyHref={privacyHref} id={`start-${id}`} />
      </DialogContent>
    </Dialog>
  )
}
