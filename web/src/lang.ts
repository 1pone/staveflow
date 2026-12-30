// Interface language, remembered in this browser. Both texts stand next to each other.

const KEY = 'staveflow.language'
let zh = false

export function startLanguage(): boolean {
  let saved: string | null = null
  try { saved = localStorage.getItem(KEY) } catch { /* storage is blocked */ }
  zh = saved ? saved === 'zh' : navigator.language.startsWith('zh')
  document.documentElement.lang = zh ? 'zh-CN' : 'en'
  return zh
}

/** Returns whether the choice could be saved. */
export function setLanguage(chinese: boolean): boolean {
  zh = chinese
  document.documentElement.lang = zh ? 'zh-CN' : 'en'
  try {
    localStorage.setItem(KEY, zh ? 'zh' : 'en')
    return true
  } catch {
    return false
  }
}

export const tr = (en: string, chinese: string) => (zh ? chinese : en)

export const mmss = (s: number) =>
  `${Math.floor(s / 60)}:${String(Math.floor(s) % 60).padStart(2, '0')}`
