import { gunzipSync } from 'node:zlib'

import { gzipped } from './wasm'

/**
 * The one way into the rules: the WebAssembly built from core/ (Rust), the same code Althar Cloud links. A call is a
 * JSON request with its op, and comes back as JSON; a request the rules can't read throws, which a caller typed by
 * this package never sends.
 *
 * The module starts on the first call. Should it ever fault, it is dropped and the next call starts a fresh one; the
 * lists indexed in the old one are indexed again when next asked of (`handles.ts`).
 */

interface Exports {
  readonly memory: { readonly buffer: ArrayBuffer }
  readonly access_alloc: (len: number) => number
  readonly access_call: (ptr: number, len: number) => number
  readonly access_answer_ptr: () => number
  readonly access_answer_len: () => number
}

/**
 * The WebAssembly every runtime Althar runs in has (Node, Bun, Electron), typed by what is used of it: the packages
 * that compile this file type it for ES2023, which names no WebAssembly.
 */
export const webAssembly = (globalThis as unknown as { readonly WebAssembly: WebAssemblyApi }).WebAssembly

export interface WebAssemblyApi {
  readonly Module: new (bytes: Uint8Array) => object
  readonly Instance: new (module: object, imports: object) => { readonly exports: object }
}

let module: object | undefined
let running: { readonly exports: Exports; readonly run: number } | undefined
let runs = 0

const start = () => {
  module ??= new webAssembly.Module(gunzipSync(Buffer.from(gzipped, 'base64')))
  runs += 1
  return { exports: new webAssembly.Instance(module, {}).exports as unknown as Exports, run: runs }
}

const encoder = new TextEncoder()
const decoder = new TextDecoder()

/** Drops the module, as a fault does: the next call starts a fresh one, and lists are indexed again as they are asked of. */
export const restart = (): void => {
  running = undefined
}

/** Which run of the module answers now. A handle from another run means nothing to it. */
export const currentRun = (): number => (running ??= start()).run

export const call = <T>(op: string, args: Readonly<Record<string, unknown>> = {}): T => {
  const { exports } = (running ??= start())
  const request = encoder.encode(JSON.stringify({ ...args, op }))
  let status: number
  try {
    const at = exports.access_alloc(request.length) >>> 0
    new Uint8Array(exports.memory.buffer, at, request.length).set(request)
    status = exports.access_call(at, request.length)
  } catch (fault) {
    // A trap leaves the module's state unknown: start again rather than ask it anything more.
    restart()
    throw fault
  }
  const answer = decoder.decode(new Uint8Array(exports.memory.buffer, exports.access_answer_ptr() >>> 0, exports.access_answer_len() >>> 0))
  if (status !== 0) throw new Error(`@althar/access couldn't read the request: ${answer}`)
  return JSON.parse(answer) as T
}
