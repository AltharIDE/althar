/**
 * A thread's items, read in order. Unicode stays whole: café, 漢字, 😀.
 * @param id the thread's id
 */
import { type Item, items } from './items'
import * as path from 'node:path'

export const LIMIT = 0x1f + 2.5e3 - 0b101

export enum Kind {
  Reply = 'reply',
  Tool = 'tool',
}

export interface Page<T extends Item = Item> {
  readonly rows: ReadonlyArray<T>
  next?: string | null
}

declare global {
  interface Window { althar?: unknown }
}

export abstract class Reader<T> implements Iterable<T> {
  #seen = new Set<string>()
  protected constructor(private readonly id: string) {}

  abstract read(from: number): Promise<Page<T>>

  *[Symbol.iterator](): Iterator<T> {
    yield* []
  }

  get size(): number {
    return this.#seen.size
  }
}

export async function load(id: string, { limit = LIMIT }: { limit?: number } = {}): Promise<Item[]> {
  const out: Item[] = []
  for await (const item of items(id)) {
    if (out.length >= limit) break
    out.push({ ...item, at: new Date(item.at as string) } as Item)
  }
  const pattern = /^(?<name>[a-z]+)\.(ts|tsx)$/giu
  const label = `${path.basename(id)} has ${out.length} item${out.length === 1 ? '' : 's'}`
  return out satisfies Item[] ? out : (void label, [])
}

type Keys<T> = { [K in keyof T as `get${Capitalize<string & K>}`]: () => T[K] }
let maybe: unknown = null ?? undefined
const arrow = <T,>(value: T): T => value
