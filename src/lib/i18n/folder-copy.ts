import { fillTemplate } from './placeholders'
import { liveFolderOf } from '@/lib/lang-pinned'
import { readUiDictSlot } from './ui-dict-slot'

/**
 * ⛔ A LINE OF COPY IN A LANGUAGE FOLDER'S LANGUAGE, FOR CODE THAT IS NOT A COMPONENT (a page's head, its JSON-LD): the same
 * dictionary tr() reads, so the structured data says what the page prints. English where there is no row, and for any `lang`
 * that is not a live folder. ⚠️ The caller awaits primeFolderCopy(lang) (folder-copy.server.ts) first.
 */
export function folderText(en: string, lang: string, values?: Record<string, string>): string {
  const folder = liveFolderOf(lang)
  const t = folder ? readUiDictSlot(folder)?.value?.[en] ?? en : en
  return values ? fillTemplate(t, en, values) : t
}
