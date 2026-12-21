import { datesIn, words } from '@althar/words'

const text = words.app.connections.pairing

/** When a device paired, or was let approve, in words: Today, Yesterday, or the day. */
export const pairedWords = (createdAt: string, now: string) => {
  const day = (iso: string) => new Date(iso).toDateString()
  if (day(createdAt) === day(now)) return text.today
  if (day(createdAt) === day(new Date(Date.parse(now) - 86_400_000).toISOString())) return text.yesterday
  return new Date(createdAt).toLocaleDateString(datesIn, { day: 'numeric', month: 'short' })
}
