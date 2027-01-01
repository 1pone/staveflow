import { tr } from './lang'

/** Downloads a file. With `bytes` any other size is an error, and `progress` gets 0...1. */
export async function download(url: string | URL, stop: AbortSignal, { bytes, progress, cache }: {
  bytes?: number; progress?: (done: number) => void; cache?: RequestCache
} = {}): Promise<Blob> {
  const r = await fetch(url, { signal: stop, cache }).catch((e) => {
    // The browser says no more than "Failed to fetch"
    throw e instanceof TypeError ? new Error(tr('cannot reach the server. Check the network', '连不上服务器，请检查网络')) : e
  })
  if (!r.ok) throw new Error(tr(`the server answered with error ${r.status}`, `服务器返回错误 ${r.status}`))
  const parts: Uint8Array<ArrayBuffer>[] = []
  let n = 0
  for (const reader = r.body!.getReader(); ;) {
    const { done, value } = await reader.read().catch((e) => {
      throw e instanceof TypeError ? new Error(tr('the connection broke off', '连接中断了')) : e
    })
    if (done) break
    parts.push(value as Uint8Array<ArrayBuffer>)
    n += value.length
    if (bytes) progress?.(Math.min(n / bytes, 1))
  }
  if (bytes !== undefined && n !== bytes) {
    throw new Error(tr(`the download is damaged (${n} of ${bytes} bytes)`, `下载的文件不完整（${n} / ${bytes} 字节）`))
  }
  return new Blob(parts)
}
