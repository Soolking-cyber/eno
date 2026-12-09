'use client'

import { useAdminCount } from './use-admin-count'

/**
 * Admin › Partner inbox's badge: the partner shops' unread chats (GET /api/admin/partner-inbox — admins only, counts only).
 * The polling rules (live, every minute while visible, in memory only) are useAdminCount's.
 */
export function usePartnerUnread(isAdmin: boolean): number {
  return useAdminCount(isAdmin, '/api/admin/partner-inbox', 'unreadChats')
}
