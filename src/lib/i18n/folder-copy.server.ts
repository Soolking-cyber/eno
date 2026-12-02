import 'server-only'
import { liveFolderOf } from '@/lib/lang-pinned'
import { primeUiDict } from './ui-dict.server'

/** Load a live folder's dictionary before folderText() reads it; nothing on en|vi. A failure fails the render (ui-dict.server.ts). */
export async function primeFolderCopy(lang: string): Promise<void> {
  const folder = liveFolderOf(lang)
  if (folder) await primeUiDict(folder)
}
