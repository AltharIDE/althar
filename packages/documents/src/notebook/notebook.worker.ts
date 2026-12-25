import type { Method } from '../worker/rpc'
import { serveWorker } from '../worker/rpc'
import { readNotebook, type Notebook } from './read'

export type NotebookMethods = { readonly read: Method<{ readonly bytes: ArrayBuffer }, Notebook> }

serveWorker<NotebookMethods>({ read: ({ bytes }) => readNotebook(new TextDecoder().decode(bytes)) })
