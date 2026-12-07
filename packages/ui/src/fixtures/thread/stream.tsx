import { useEffect, useState } from 'react'

/** A stand-in for a model: the full reply, arriving in uneven bursts of a few tokens. */
export function useFakeStream(full: string, { start = true, delay = 0, random = Math.random } = {}) {
  const [n, setN] = useState(0)
  const [source, setSource] = useState(full)
  if (source !== full) {
    setSource(full)
    setN(0)
  }
  useEffect(() => {
    if (!start || n >= full.length) return
    const burst = 4 + Math.floor(random() * 22)
    const wait = n === 0 ? delay : 30 + random() * 150
    const t = window.setTimeout(() => setN((x) => Math.min(full.length, x + burst)), wait)
    return () => window.clearTimeout(t)
  }, [n, full, start, delay, random])
  return { text: full.slice(0, n), done: n >= full.length }
}
