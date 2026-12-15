import { SHARED_TITLE_HEADS } from '@/generated/shared-title-heads'

/** Does another article of this language folder open its title with the same words, up to the colon? (site-identity.ts `keepTail`) */
export function sharesTitleHead(folder: string, path: string): boolean {
  return SHARED_TITLE_HEADS[folder]?.includes(path) ?? false
}
